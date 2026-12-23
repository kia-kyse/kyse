//! Las notificaciones de Windows, también en la isla. Se le pregunta al
//! centro de notificaciones cada poco (el aviso de "hay una nueva" no llega a
//! los programas sin empaquetar) y solo se cuenta lo que no estaba antes.
//!
//! Lo que dicen no se guarda ni se apunta en el registro.

use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use windows::Win32::Foundation::E_ACCESSDENIED;
use windows::UI::Notifications::Management::{UserNotificationListener, UserNotificationListenerAccessStatus};
use windows::UI::Notifications::{NotificationKinds, ToastNotificationManager, ToastNotificationMode, UserNotification};

const EVERY: Duration = Duration::from_millis(1500);
/// Fallos seguidos antes de darlo por imposible (el Explorador puede estar
/// reiniciándose).
const PATIENCE: u32 = 40;
/// Si llegan muchas de golpe (al despertar el PC), solo las últimas.
const AT_ONCE: usize = 2;

pub struct Toast {
    pub app: String,
    /// Cómo la conoce Windows, para su icono.
    pub id: String,
    pub title: String,
    pub body: String,
}

impl Toast {
    /// Una línea para la isla: quién y qué.
    pub fn line(&self) -> String {
        let one = |t: &str| t.split_whitespace().collect::<Vec<_>>().join(" ");
        let (title, body) = (one(&self.title), one(&self.body));
        let text = match (title.is_empty(), body.is_empty()) {
            (false, false) => format!("{title}: {body}"),
            (false, true) => format!("{}: {title}", self.app),
            _ => format!("{}: {body}", self.app),
        };
        text.chars().take(120).collect()
    }

    pub fn icon(&self) -> kyse_ui::AppIcon {
        use kyse_ui::IconSource::{File, Named};
        [File(format!("shell:AppsFolder\\{}", self.id)), Named(self.app.clone())].into()
    }

    pub fn code(&self) -> Option<String> {
        code_in(&format!("{} {}", self.title, self.body))
    }
}

/// Cómo se le llama a un código en los avisos que los traen.
const CODE_WORDS: [&str; 20] = [
    "código", "codigo", "code", "clave", "pin", "otp", "passcode", "verific", "2fa", "senha", "kennwort", "codice", "код", "пароль", "验证码",
    "校验码", "動態碼", "認証", "確認", "コード",
];

/// El código de verificación que trae un aviso, si lo trae: de 4 a 8 cifras
/// ("123456", "123 456", "G-123456") cerca de una palabra que lo anuncie.
pub fn code_in(text: &str) -> Option<String> {
    let lower: Vec<char> = text.chars().flat_map(|c| c.to_lowercase().next()).collect();
    let words: Vec<usize> = CODE_WORDS
        .iter()
        .flat_map(|w| {
            let w: Vec<char> = w.chars().collect();
            let found: Vec<usize> = lower.windows(w.len()).enumerate().filter(|(_, x)| *x == w).map(|(i, _)| i).collect();
            // "pin" suelto, no dentro de "opinión"; las largas valen con cola.
            let whole = w.len() <= 4 && w[0].is_ascii();
            let edge = |at: Option<usize>| at.and_then(|i| lower.get(i)).is_none_or(|c| !c.is_alphabetic());
            let len = w.len();
            found.into_iter().filter(move |&i| !whole || (edge(i.checked_sub(1)) && edge(Some(i + len))))
        })
        .collect();
    let mut best: Option<(usize, String)> = None;
    let mut i = 0;
    while i < lower.len() {
        if !lower[i].is_ascii_digit() {
            i += 1;
            continue;
        }
        let start = i;
        let run = |mut at: usize| {
            while lower.get(at).is_some_and(char::is_ascii_digit) {
                at += 1;
            }
            at
        };
        i = run(i);
        // "123 456" o "123-456".
        if i - start == 3 && lower.get(i).is_some_and(|c| " -\u{a0}".contains(*c)) && run(i + 1) == i + 4 {
            i += 4;
        }
        let digits: String = lower[start..i].iter().filter(|c| c.is_ascii_digit()).collect();
        let before = start.checked_sub(1).map(|b| lower[b]);
        let after = |n: usize| lower.get(i + n).copied();
        // Ni precios, ni horas, ni teléfonos, ni trozos de algo más largo.
        let glued = before.is_some_and(|c| "+$€£¥#/.,:".contains(c) || c.is_alphanumeric())
            || after(0).is_some_and(|c| "%$€£¥/".contains(c) || c.is_alphanumeric())
            || (after(0).is_some_and(|c| ".,:-".contains(c)) && after(1).is_some_and(|c| c.is_ascii_digit()));
        // En chino y en japonés las letras van pegadas a las cifras.
        let glued = glued && !(before.is_none_or(cjk) || after(0).is_some_and(cjk)) || digits.len() < 4 || digits.len() > 8;
        if !glued {
            let far = words.iter().map(|w| w.abs_diff(start)).min().unwrap_or(usize::MAX);
            if far <= 80 && best.as_ref().is_none_or(|(b, _)| far < *b) {
                best = Some((far, digits));
            }
        }
    }
    best.map(|(_, code)| code)
}

fn cjk(c: char) -> bool {
    ('\u{3000}'..='\u{9fff}').contains(&c) || ('\u{ff00}'..='\u{ffef}').contains(&c)
}

/// "No molestar" de Windows (o una sesión de concentración) encendido.
fn quiet() -> bool {
    ToastNotificationManager::GetDefault().and_then(|m| m.NotificationMode()).is_ok_and(|m| m != ToastNotificationMode::Unrestricted)
}

pub enum Event {
    Arrived(Toast),
    /// Windows no deja leerlas.
    Denied,
}

/// `enabled` se puede encender y apagar en marcha.
pub fn spawn(enabled: Arc<AtomicBool>, send: impl Fn(Event) -> bool + Send + 'static) {
    let _ = std::thread::Builder::new().name("notificaciones".into()).spawn(move || {
        let mut seen: Option<HashSet<u32>> = None;
        let mut denied = false;
        let mut failures = 0;
        loop {
            std::thread::sleep(EVERY);
            if !enabled.load(Ordering::Relaxed) {
                (seen, denied, failures) = (None, false, 0);
                continue;
            }
            if denied {
                continue;
            }
            match poll(&mut seen) {
                Ok(new) => {
                    failures = 0;
                    // Con "No molestar", solo lo que se está esperando: un código.
                    let quiet = !new.is_empty() && quiet();
                    let new: Vec<Toast> = new.into_iter().filter(|t| !quiet || t.code().is_some()).collect();
                    let skip = new.len().saturating_sub(AT_ONCE);
                    for toast in new.into_iter().skip(skip) {
                        if !send(Event::Arrived(toast)) {
                            return;
                        }
                    }
                }
                Err(err) if err.code() != E_ACCESSDENIED && failures < PATIENCE => {
                    if failures == 0 {
                        tracing::info!("notificaciones de Windows: {err}; se vuelve a probar");
                    }
                    failures += 1;
                }
                Err(err) => {
                    tracing::warn!("notificaciones de Windows: {err}");
                    denied = true;
                    if !send(Event::Denied) {
                        return;
                    }
                }
            }
        }
    });
}

/// Las que no estaban la última vez, la más vieja primero.
fn poll(seen: &mut Option<HashSet<u32>>) -> windows::core::Result<Vec<Toast>> {
    let listener = UserNotificationListener::Current()?;
    if seen.is_none() && listener.GetAccessStatus()? != UserNotificationListenerAccessStatus::Allowed {
        let access = listener.RequestAccessAsync()?.get()?;
        if access != UserNotificationListenerAccessStatus::Allowed {
            return Err(E_ACCESSDENIED.into());
        }
    }
    let all: Vec<UserNotification> = listener.GetNotificationsAsync(NotificationKinds::Toast)?.get()?.into_iter().collect();
    let ids: HashSet<u32> = all.iter().filter_map(|n| n.Id().ok()).collect();
    let Some(before) = seen.replace(ids) else { return Ok(Vec::new()) };
    let mut new: Vec<&UserNotification> = all.iter().filter(|n| n.Id().is_ok_and(|id| !before.contains(&id))).collect();
    new.sort_by_key(|n| n.CreationTime().map(|t| t.UniversalTime).unwrap_or(0));
    Ok(new.into_iter().filter_map(|n| read(n).ok()).collect())
}

fn read(n: &UserNotification) -> windows::core::Result<Toast> {
    let app = n.AppInfo().and_then(|a| a.DisplayInfo()).and_then(|d| d.DisplayName()).map(|n| n.to_string()).unwrap_or_default();
    let id = n.AppInfo().and_then(|a| a.AppUserModelId()).map(|n| n.to_string()).unwrap_or_default();
    let mut texts = Vec::new();
    for binding in n.Notification()?.Visual()?.Bindings()? {
        for text in binding.GetTextElements()? {
            texts.push(text.Text()?.to_string());
        }
    }
    let mut texts = texts.into_iter();
    Ok(Toast { app, id, title: texts.next().unwrap_or_default(), body: texts.collect::<Vec<_>>().join(" ") })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_says_who_and_what() {
        let line = |title: &str, body: &str| Toast { app: "Correo".into(), id: String::new(), title: title.into(), body: body.into() }.line();
        assert_eq!(line("Ana", "¿Venís\n hoy?"), "Ana: ¿Venís hoy?");
        assert_eq!(line("Copia lista", ""), "Correo: Copia lista");
        assert_eq!(line("", "Copia lista"), "Correo: Copia lista");
    }

    #[test]
    fn codes_are_told_from_other_numbers() {
        for (text, code) in [
            ("Tu código de verificación es 482913", "482913"),
            ("482 913 is your Acme code", "482913"),
            ("G-482913 is your Google verification code.", "482913"),
            ("Your code: 4829. Expires at 10:30, 2026", "4829"),
            ("PIN 0042", "0042"),
            ("您的验证码是482913，5分钟内有效", "482913"),
            ("Ihr Code lautet 48291357.", "48291357"),
            ("Код: 482-913", "482913"),
        ] {
            assert_eq!(code_in(text).as_deref(), Some(code), "{text}");
        }
        for text in [
            "Pagaste $482913 con tu tarjeta",
            "Reunión en la sala 4829",
            "Te llamó +5491144448888, código postal perdido",
            "Una opinión de 2026",
            "code review: 1.234,50 € y 12:30",
            "código 123",
        ] {
            assert_eq!(code_in(text), None, "{text}");
        }
    }

    /// Con las de este PC: la primera vez solo aprende, y no se enseña nada.
    #[test]
    fn the_first_look_only_learns() {
        let status = UserNotificationListener::Current().and_then(|l| l.GetAccessStatus());
        println!("permiso: {status:?}");
        let allowed = status.is_ok_and(|s| s == UserNotificationListenerAccessStatus::Allowed);
        if allowed {
            let mut seen = None;
            assert!(poll(&mut seen).unwrap().is_empty());
            assert!(seen.is_some());
        }
    }
}
