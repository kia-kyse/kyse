//! Actualizar apps con winget (el gestor de paquetes de Windows).
//!
//! `winget upgrade` escribe una tabla en el idioma del sistema; se lee por
//! columnas usando dónde empieza cada palabra de la cabecera (la línea de
//! encima de los guiones). Solo se usa el origen `winget`: la Tienda pide
//! aceptar sus condiciones aparte.

use std::os::windows::process::CommandExt;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Update {
    pub name: String,
    pub id: String,
    pub version: String,
    pub available: String,
    pub icon: kyse_ui::AppIcon,
}

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

fn winget(args: &[&str]) -> Option<(i32, String)> {
    let out = std::process::Command::new("winget.exe").args(args).creation_flags(CREATE_NO_WINDOW).output().ok()?;
    Some((out.status.code().unwrap_or(-1), String::from_utf8_lossy(&out.stdout).into_owned()))
}

/// Las apps con versión nueva. `Err` si winget no está o falló.
pub fn check() -> Result<Vec<Update>, String> {
    // «Nada que actualizar» también es un código de error.
    const NOTHING: [i32; 3] = [0, 0x8A15_0014_u32 as i32, 0x8A15_002B_u32 as i32];
    let (code, text) = winget(&["upgrade", "--source", "winget", "--accept-source-agreements", "--disable-interactivity"])
        .ok_or_else(|| t!("winget no está instalado (viene con el Instalador de aplicación de la Tienda)").to_string())?;
    let mut found = parse(&text);
    if found.is_empty() && !NOTHING.contains(&code) {
        tracing::warn!("winget upgrade: {code:#x}");
        return Err(t!("winget no pudo buscar versiones nuevas. ¿Hay conexión?").into());
    }
    // Los iconos, los de las apps instaladas que se llaman igual.
    let apps = if found.is_empty() { Vec::new() } else { super::uninstall::list() };
    for update in &mut found {
        update.icon = super::uninstall::icon_of(&apps, &update.name);
    }
    Ok(found)
}

/// Actualiza una app sin preguntar nada (los instaladores que necesitan
/// permiso de administrador hacen que Windows lo pida).
pub fn upgrade(id: &str) -> bool {
    // Un id cortado por winget ("Microsoft.VCRedist.2015…") se busca por su
    // principio, sin --exact.
    let (id, exact) = match id.strip_suffix('…') {
        Some(prefix) => (prefix, false),
        None => (id, true),
    };
    let mut args = vec!["upgrade", "--id", id];
    if exact {
        args.push("--exact");
    }
    args.extend([
        "--source",
        "winget",
        "--silent",
        "--accept-package-agreements",
        "--accept-source-agreements",
        "--disable-interactivity",
    ]);
    winget(&args).is_some_and(|(code, _)| code == 0)
}

/// Una línea en columnas de pantalla: las letras chinas, japonesas y coreanas
/// ocupan dos, y winget alinea la tabla contándolas así.
fn cells(line: &str) -> Vec<char> {
    let wide = |c: char| matches!(c as u32, 0x1100..=0x115F | 0x2E80..=0xA4CF | 0xAC00..=0xD7A3 | 0xF900..=0xFAFF | 0xFE30..=0xFE6F | 0xFF00..=0xFF60 | 0xFFE0..=0xFFE6 | 0x20000..=0x3FFFD);
    line.chars().flat_map(|c| std::iter::once(c).chain(wide(c).then_some('\0'))).collect()
}

/// Lee la tabla de `winget upgrade`.
pub fn parse(text: &str) -> Vec<Update> {
    // La barra de progreso reescribe la línea con \r: vale lo último.
    let lines: Vec<&str> = text.lines().map(|l| l.rsplit('\r').next().unwrap_or(l)).collect();
    let Some(dash) = lines.iter().position(|l| l.trim().len() > 10 && l.trim().chars().all(|c| c == '-')) else {
        return Vec::new();
    };
    let Some(header) = dash.checked_sub(1).map(|i| lines[i]) else { return Vec::new() };
    let header = cells(header);
    // Dónde empieza cada columna: cada palabra precedida de espacio.
    let mut starts = Vec::new();
    for (i, c) in header.iter().enumerate() {
        if !c.is_whitespace() && (i == 0 || header[i - 1].is_whitespace()) {
            starts.push(i);
        }
    }
    if starts.len() < 4 {
        return Vec::new();
    }
    let mut out = Vec::new();
    for line in &lines[dash + 1..] {
        let chars = cells(line);
        // Acaba la tabla: línea vacía o la del total ("37 actualizaciones…").
        if chars.len() <= starts[3] || line.trim().is_empty() {
            break;
        }
        let col = |n: usize| -> String {
            let from = starts[n].min(chars.len());
            let to = starts.get(n + 1).copied().unwrap_or(chars.len()).min(chars.len());
            chars[from..to].iter().filter(|c| **c != '\0').collect::<String>().trim().to_string()
        };
        let u = Update { name: col(0), id: col(1), version: col(2), available: col(3), icon: Default::default() };
        if u.id.is_empty() || u.available.is_empty() || u.id.contains(' ') {
            continue;
        }
        out.push(u);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = "\r   - \r   \\ \rNombre                         Id                       Versión     Disponible
---------------------------------------------------------------------------------
Node.js                        OpenJS.NodeJS.24         24.13.0     24.22.3
Python Launcher                Python.Launcher          < 3.14.7    3.15.3
Microsoft Visual C++ v14 Re…   Microsoft.VCRedist.2015… 14.51.3624… 14.52.37029.0
37 actualizaciones disponibles.
2 paquete(s) tienen números de versión que no se pueden determinar.
";

    #[test]
    fn the_table_is_read_by_columns() {
        let u = parse(SAMPLE);
        assert_eq!(u.len(), 3);
        assert_eq!(u[0], Update { name: "Node.js".into(), id: "OpenJS.NodeJS.24".into(), version: "24.13.0".into(), available: "24.22.3".into(), icon: Default::default() });
        assert_eq!(u[1].version, "< 3.14.7");
        assert_eq!(u[2].id, "Microsoft.VCRedist.2015…");
        assert!(parse("No se encontró ninguna actualización disponible.").is_empty());
    }

    #[test]
    fn wide_letters_keep_the_columns() {
        let text = "名称      ID           版本   可用   源\n----------------------------------------\n微信      Tencent.Chat 3.9.0  4.0.1  winget\n7-Zip     7zip.7zip    23.01  24.09  winget\n";
        let u = parse(text);
        assert_eq!(u.len(), 2);
        assert_eq!(u[0], Update { name: "微信".into(), id: "Tencent.Chat".into(), version: "3.9.0".into(), available: "4.0.1".into(), icon: Default::default() });
        assert_eq!((u[1].id.as_str(), u[1].available.as_str()), ("7zip.7zip", "24.09"));
    }

    #[test]
    fn with_a_source_column_too() {
        let text = "Name Id           Version Available Source\n------------------------------------------\nVLC  VideoLAN.VLC 3.0.21  3.0.24    winget\n";
        let u = parse(text);
        assert_eq!(u.len(), 1);
        assert_eq!((u[0].name.as_str(), u[0].id.as_str(), u[0].available.as_str()), ("VLC", "VideoLAN.VLC", "3.0.24"));
    }
}
