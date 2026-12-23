//! Shortcut cheat sheet: the most useful ones of the most common apps, in
//! groups. For the rest, Kyse reads the ones in the window's menu (if it has
//! one) and adds the Windows ones.

pub type Group = (&'static str, &'static [(&'static str, &'static str)]);

const BROWSER: &[Group] = &[
    (
        n!("Pestañas"),
        &[
            ("Ctrl+T", n!("Pestaña nueva")),
            ("Ctrl+W", n!("Cerrar pestaña")),
            ("Ctrl+Mayús+T", n!("Volver a abrir la cerrada")),
            ("Ctrl+Tab", n!("Pestaña siguiente")),
            ("Ctrl+1…8", n!("Ir a esa pestaña")),
            ("Ctrl+9", n!("Última pestaña")),
        ],
    ),
    (
        n!("Página"),
        &[
            ("Ctrl+L", n!("Ir a la barra de direcciones")),
            ("Ctrl+F", n!("Buscar en la página")),
            ("Ctrl+R", n!("Recargar")),
            ("Alt+←", n!("Atrás")),
            ("Ctrl+D", n!("Guardar en favoritos")),
            ("Ctrl+0", n!("Tamaño normal")),
        ],
    ),
    (
        n!("Ventanas"),
        &[
            ("Ctrl+N", n!("Ventana nueva")),
            ("Ctrl+Mayús+N", n!("Ventana privada")),
            ("Ctrl+H", n!("Historial")),
            ("Ctrl+J", n!("Descargas")),
            ("F12", n!("Herramientas de desarrollo")),
        ],
    ),
];

const EXPLORER: &[Group] = &[
    (
        n!("Moverse"),
        &[
            ("Alt+↑", n!("Carpeta de arriba")),
            ("Alt+←", n!("Atrás")),
            ("Ctrl+L", n!("Escribir una ruta")),
            ("Ctrl+F", n!("Buscar")),
            ("Ctrl+T", n!("Pestaña nueva")),
            ("Ctrl+W", n!("Cerrar pestaña")),
        ],
    ),
    (
        n!("Archivos"),
        &[
            ("F2", n!("Cambiar el nombre")),
            ("Ctrl+Mayús+N", n!("Carpeta nueva")),
            ("Alt+Intro", n!("Propiedades")),
            ("Ctrl+Mayús+C", n!("Copiar como ruta")),
            ("Mayús+Supr", n!("Borrar sin papelera")),
            ("Ctrl+Z", n!("Deshacer")),
        ],
    ),
    (
        n!("Vista"),
        &[("Alt+P", n!("Panel de vista previa")), ("Ctrl+Mayús+6", n!("Detalles")), ("Ctrl+rueda", n!("Tamaño de los iconos")), ("F11", n!("Pantalla completa"))],
    ),
];

const VSCODE: &[Group] = &[
    (
        "General",
        &[
            ("Ctrl+P", n!("Abrir archivo")),
            ("Ctrl+Mayús+P", n!("Paleta de comandos")),
            ("Ctrl+B", n!("Barra lateral")),
            ("Ctrl+ñ", "Terminal"),
            ("Ctrl+,", n!("Ajustes")),
        ],
    ),
    (
        n!("Editar"),
        &[
            ("Ctrl+D", n!("Siguiente coincidencia")),
            ("Alt+↑ ↓", n!("Mover la línea")),
            ("Mayús+Alt+↓", n!("Duplicar la línea")),
            ("Ctrl+Mayús+K", n!("Borrar la línea")),
            ("Ctrl+/", n!("Comentar")),
            ("Mayús+Alt+F", n!("Dar formato")),
        ],
    ),
    (
        n!("Código"),
        &[
            ("F12", n!("Ir a la definición")),
            ("Mayús+F12", n!("Referencias")),
            ("F2", n!("Cambiar el nombre")),
            ("Ctrl+.", n!("Arreglos rápidos")),
            ("Ctrl+Mayús+F", n!("Buscar en todo")),
        ],
    ),
];

const OFFICE: &[Group] = &[
    (
        n!("Texto"),
        &[
            ("Ctrl+N", n!("Negrita")),
            ("Ctrl+K", n!("Cursiva")),
            ("Ctrl+S", n!("Subrayado")),
            ("Ctrl+Mayús+V", n!("Pegar solo el texto")),
            ("Mayús+F3", n!("Mayúsculas y minúsculas")),
        ],
    ),
    (
        n!("Documento"),
        &[
            ("Ctrl+G", n!("Guardar")),
            ("F12", n!("Guardar como")),
            ("Ctrl+B", n!("Buscar")),
            ("Ctrl+L", n!("Reemplazar")),
            ("Ctrl+P", n!("Imprimir")),
            ("Ctrl+Z / Ctrl+Y", n!("Deshacer / rehacer")),
        ],
    ),
];

/// In English (and in the languages that use its shortcuts).
const OFFICE_EN: &[Group] = &[
    (
        n!("Texto"),
        &[
            ("Ctrl+B", n!("Negrita")),
            ("Ctrl+I", n!("Cursiva")),
            ("Ctrl+U", n!("Subrayado")),
            ("Ctrl+Mayús+V", n!("Pegar solo el texto")),
            ("Mayús+F3", n!("Mayúsculas y minúsculas")),
        ],
    ),
    (
        n!("Documento"),
        &[
            ("Ctrl+S", n!("Guardar")),
            ("F12", n!("Guardar como")),
            ("Ctrl+F", n!("Buscar")),
            ("Ctrl+H", n!("Reemplazar")),
            ("Ctrl+P", n!("Imprimir")),
            ("Ctrl+Z / Ctrl+Y", n!("Deshacer / rehacer")),
        ],
    ),
];

/// Office changes its shortcuts with the language: where they aren't known,
/// only the ones that are the same in all.
const OFFICE_ANY: &[Group] = &[(
    n!("Documento"),
    &[
        ("Ctrl+Mayús+V", n!("Pegar solo el texto")),
        ("Mayús+F3", n!("Mayúsculas y minúsculas")),
        ("F12", n!("Guardar como")),
        ("Ctrl+P", n!("Imprimir")),
        ("Ctrl+Z / Ctrl+Y", n!("Deshacer / rehacer")),
    ],
)];

const EXCEL: &[Group] = &[
    (
        n!("Celdas"),
        &[
            ("F2", n!("Editar la celda")),
            ("Alt+Intro", n!("Salto de línea en la celda")),
            ("Ctrl+;", n!("Fecha de hoy")),
            ("Ctrl+1", n!("Formato de celdas")),
            ("Alt+=", n!("Autosuma")),
            ("F4", n!("Fijar la referencia ($)")),
        ],
    ),
    (
        n!("Moverse"),
        &[
            ("Ctrl+flechas", n!("Hasta el final de los datos")),
            ("Ctrl+Inicio", n!("Celda A1")),
            ("Ctrl+Av Pág", n!("Hoja siguiente")),
            (n!("Ctrl+Espacio"), n!("Columna entera")),
            ("Mayús+Espacio", n!("Fila entera")),
        ],
    ),
    (
        n!("Datos"),
        &[("Ctrl+Mayús+L", n!("Filtros")), ("Ctrl+T", n!("Convertir en tabla")), ("Ctrl+E", n!("Relleno rápido"))],
    ),
];

const TERMINAL: &[Group] = &[
    (
        n!("Pestañas"),
        &[
            ("Ctrl+Mayús+T", n!("Pestaña nueva")),
            ("Ctrl+Mayús+W", n!("Cerrar pestaña")),
            ("Ctrl+Tab", n!("Pestaña siguiente")),
            ("Alt+Mayús+D", n!("Dividir el panel")),
        ],
    ),
    (
        n!("Texto"),
        &[
            ("Ctrl+Mayús+C", n!("Copiar")),
            ("Ctrl+Mayús+V", n!("Pegar")),
            ("Ctrl+Mayús+F", n!("Buscar")),
            ("Ctrl+rueda", n!("Tamaño del texto")),
            ("Ctrl+,", n!("Ajustes")),
        ],
    ),
];

const NOTEPAD: &[Group] = &[
    (
        n!("Archivo"),
        &[("Ctrl+N", n!("Pestaña nueva")), ("Ctrl+S", n!("Guardar")), ("Ctrl+Mayús+S", n!("Guardar como")), ("Ctrl+W", n!("Cerrar pestaña"))],
    ),
    (
        n!("Editar"),
        &[("Ctrl+F", n!("Buscar")), ("Ctrl+H", n!("Reemplazar")), ("Ctrl+G", n!("Ir a la línea")), ("F5", n!("Fecha y hora")), ("Ctrl+rueda", "Zoom")],
    ),
];

const CHAT: &[Group] = &[
    (
        "Chats",
        &[
            ("Ctrl+K", n!("Buscar o saltar a un chat")),
            ("Alt+↑ ↓", n!("Chat anterior o siguiente")),
            ("Mayús+Intro", n!("Salto de línea")),
            ("Ctrl+Mayús+M", n!("Silenciar el micrófono")),
            ("Esc", n!("Marcar como leído")),
        ],
    ),
];

const SPOTIFY: &[Group] = &[
    (
        n!("Música"),
        &[
            ("Espacio", n!("Reproducir o pausar")),
            ("Ctrl+→", n!("Siguiente")),
            ("Ctrl+←", n!("Anterior")),
            ("Ctrl+↑ ↓", n!("Volumen")),
            ("Ctrl+S", n!("Aleatorio")),
            ("Ctrl+R", n!("Repetir")),
            ("Ctrl+K", n!("Buscar")),
        ],
    ),
];

/// The Windows ones, which work in any app.
pub const WINDOWS: &[Group] = &[
    (
        "Windows",
        &[
            ("Win+V", n!("Historial del portapapeles")),
            ("Win+Mayús+S", n!("Captura de una zona")),
            ("Win+.", n!("Emojis y símbolos")),
            ("Win+D", n!("Ver el escritorio")),
            ("Win+←→↑", n!("Colocar la ventana")),
            ("Win+Mayús+←→", n!("Ventana a la otra pantalla")),
            ("Alt+F4", n!("Cerrar la ventana")),
            ("Win+Tab", n!("Vista de tareas")),
            ("Ctrl+Win+←→", n!("Escritorio virtual")),
        ],
    ),
];

/// Nice name and shortcuts of an app, by the name of its executable.
pub fn for_app(exe_stem: &str) -> Option<(&'static str, &'static [Group])> {
    let found = match exe_stem.to_ascii_lowercase().as_str() {
        "chrome" => ("Chrome", BROWSER),
        "msedge" => ("Edge", BROWSER),
        "firefox" => ("Firefox", BROWSER),
        "brave" => ("Brave", BROWSER),
        "opera" | "opera_gx" => ("Opera", BROWSER),
        "vivaldi" => ("Vivaldi", BROWSER),
        "explorer" => (t!("el Explorador"), EXPLORER),
        "code" | "code - insiders" | "cursor" | "windsurf" => ("VS Code", VSCODE),
        "winword" => ("Word", office()),
        "powerpnt" => ("PowerPoint", office()),
        "excel" => ("Excel", EXCEL),
        "windowsterminal" | "wt" => ("Terminal", TERMINAL),
        "notepad" => (t!("el Bloc de notas"), NOTEPAD),
        "discord" => ("Discord", CHAT),
        "slack" => ("Slack", CHAT),
        "ms-teams" | "teams" => ("Teams", CHAT),
        "whatsapp" | "whatsapp.root" => ("WhatsApp", CHAT),
        "spotify" => ("Spotify", SPOTIFY),
        _ => return None,
    };
    Some(found)
}

/// The Office ones, which depend on its language: Kyse's is assumed.
fn office() -> &'static [Group] {
    use crate::Language::*;
    match crate::i18n::language() {
        Spanish => OFFICE,
        English | Russian | Chinese | Japanese => OFFICE_EN,
        Portuguese | French | German | Italian => OFFICE_ANY,
    }
}

/// The keys of a shortcut in the tables, with their names in the chosen
/// language.
pub fn keys(text: &str) -> String {
    let mut out = text.to_string();
    if crate::i18n::language() != crate::Language::Spanish {
        for (from, to) in [("Mayús", "Shift"), ("Supr", "Del"), ("Intro", "Enter"), ("Inicio", "Home"), ("Av Pág", "PgDn"), ("ñ", "`")] {
            out = out.replace(from, to);
        }
    }
    out.replace("Espacio", t!("Espacio")).replace("flechas", t!("flechas")).replace("rueda", t!("rueda"))
}

/// The shortcut in a Win32 menu line ("&Save\tCtrl+S" → "Ctrl+S") and its text
/// without the `&`.
pub fn from_menu_item(text: &str) -> Option<(String, String)> {
    let (label, keys) = text.split_once('\t')?;
    let keys = keys.trim();
    if keys.is_empty() {
        return None;
    }
    let label = label.replace("&&", "\u{1}").replace('&', "").replace('\u{1}', "&");
    let label = label.trim().trim_end_matches("...").trim_end_matches('…').trim().to_string();
    (!label.is_empty()).then(|| (keys.to_string(), label))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_apps_have_sheets() {
        assert_eq!(for_app("CHROME").unwrap().0, "Chrome");
        assert!(for_app("explorer").unwrap().1.len() >= 2);
        assert!(for_app("unknown").is_none());
    }

    #[test]
    fn menu_items_give_their_accelerator() {
        assert_eq!(from_menu_item("&Guardar\tCtrl+G"), Some(("Ctrl+G".into(), "Guardar".into())));
        assert_eq!(from_menu_item("Buscar &y reemplazar...\tCtrl+H"), Some(("Ctrl+H".into(), "Buscar y reemplazar".into())));
        assert_eq!(from_menu_item("Copiar && pegar\tCtrl+C"), Some(("Ctrl+C".into(), "Copiar & pegar".into())));
        assert_eq!(from_menu_item("&Salir"), None);
    }
}
