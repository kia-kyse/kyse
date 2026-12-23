//! Pegar como texto plano: deja en el portapapeles solo el texto (sin
//! formato, colores ni imágenes), opcionalmente transformado (mayúsculas,
//! minúsculas, una línea), y simula Ctrl+V.

use std::thread;
use std::time::{Duration, Instant};

use anyhow::Result;
use kyse_core::text::Transform;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYBD_EVENT_FLAGS,
    KEYEVENTF_KEYUP, VIRTUAL_KEY, VK_CONTROL, VK_LWIN, VK_MENU, VK_RWIN, VK_SHIFT,
};

/// Se ejecuta en un hilo aparte para no congelar la UI mientras esperamos
/// a que el usuario suelte las teclas del atajo.
pub fn trigger(transform: Transform) {
    thread::spawn(move || {
        if let Err(err) = run(transform) {
            tracing::warn!("pegar como texto plano falló: {err:#}");
        }
    });
}

/// Pega `text` en la ventana activa (historial del portapapeles). Lo deja
/// en el portapapeles, como si se hubiera copiado.
pub fn paste_text(text: String) {
    thread::spawn(move || {
        wait_for_modifiers_released(Duration::from_millis(1500));
        // La ventana anterior tarda un momento en recuperar el foco.
        thread::sleep(Duration::from_millis(60));
        match arboard::Clipboard::new().and_then(|mut c| c.set_text(text)) {
            Ok(()) => {
                thread::sleep(Duration::from_millis(30));
                send_ctrl_v();
            }
            Err(err) => tracing::warn!("no pude pegar del historial: {err}"),
        }
    });
}

/// Igual, con una imagen.
pub fn paste_image(image: std::sync::Arc<super::clipboard_image::Image>) {
    use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_MULTITHREADED};
    thread::spawn(move || {
        let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        wait_for_modifiers_released(Duration::from_millis(1500));
        thread::sleep(Duration::from_millis(60));
        match super::clipboard_image::write(&image.png) {
            Ok(()) => {
                thread::sleep(Duration::from_millis(30));
                send_ctrl_v();
            }
            Err(err) => tracing::warn!("no pude pegar la imagen: {err}"),
        }
        unsafe { CoUninitialize() };
    });
}

fn run(transform: Transform) -> Result<()> {
    wait_for_modifiers_released(Duration::from_millis(1500));

    let mut clipboard = arboard::Clipboard::new()?;
    let Ok(text) = clipboard.get_text() else {
        return Ok(()); // no hay texto en el portapapeles
    };
    if transform != Transform::Plain {
        // Lo transformado solo pasa por aquí: que no quede en el historial.
        super::clipboard_watch::quiet_for(1000);
    }
    // `set_text` vacía el portapapeles antes de escribir: se pierde el formato.
    clipboard.set_text(transform.apply(&text))?;

    thread::sleep(Duration::from_millis(30));
    send_ctrl_v();
    // Las transformaciones no deben cambiar lo que el usuario copió: tras
    // pegar, el portapapeles vuelve a tener su texto (ya sin formato).
    if transform != Transform::Plain {
        thread::sleep(Duration::from_millis(400));
        clipboard.set_text(text)?;
    }
    Ok(())
}

/// Si mandamos Ctrl+V con Win o Alt aún pulsadas, la app recibiría otra
/// combinación. Esperamos a que se suelten (con un límite).
pub(crate) fn wait_for_modifiers_released(limit: Duration) {
    let start = Instant::now();
    let held = || {
        [VK_LWIN, VK_RWIN, VK_MENU, VK_SHIFT, VK_CONTROL]
            .iter()
            .any(|vk| unsafe { GetAsyncKeyState(vk.0 as i32) } as u16 & 0x8000 != 0)
    };
    while held() && start.elapsed() < limit {
        thread::sleep(Duration::from_millis(10));
    }
}

pub(crate) fn key(vk: VIRTUAL_KEY, up: bool) -> INPUT {
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: vk,
                wScan: 0,
                dwFlags: if up { KEYEVENTF_KEYUP } else { KEYBD_EVENT_FLAGS(0) },
                time: 0,
                dwExtraInfo: 0,
            },
        },
    }
}

/// Pulsa a la vez estas teclas y las suelta al revés.
pub(crate) fn press(keys: &[VIRTUAL_KEY]) {
    let inputs: Vec<INPUT> = keys.iter().map(|&k| key(k, false)).chain(keys.iter().rev().map(|&k| key(k, true))).collect();
    let sent = unsafe { SendInput(&inputs, std::mem::size_of::<INPUT>() as i32) };
    if sent as usize != inputs.len() {
        tracing::warn!("SendInput solo envió {sent} de {} eventos", inputs.len());
    }
}

pub(crate) fn send_ctrl_v() {
    let v = VIRTUAL_KEY(b'V' as u16);
    let inputs = [key(VK_CONTROL, false), key(v, false), key(v, true), key(VK_CONTROL, true)];
    let sent = unsafe { SendInput(&inputs, std::mem::size_of::<INPUT>() as i32) };
    if sent as usize != inputs.len() {
        tracing::warn!("SendInput solo envió {sent} de {} eventos", inputs.len());
    }
}
