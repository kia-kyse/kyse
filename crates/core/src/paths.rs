use std::path::PathBuf;

use crate::APP_NAME;

/// Nombre anterior de la app: sus carpetas se mueven a las nuevas.
pub const LEGACY_NAME: &str = "Boris";

fn env_dir(var: &str) -> PathBuf {
    std::env::var_os(var)
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
        .join(APP_NAME)
}

/// La app se llamaba Boris: si sus carpetas existen y las de Kyse no, se
/// renombran (configuración, notas, entradas fijadas y log se conservan).
/// Llamar una vez al arrancar, antes de leer la configuración.
pub fn migrate_legacy() {
    for var in ["APPDATA", "LOCALAPPDATA"] {
        let Some(base) = std::env::var_os(var).map(PathBuf::from) else { continue };
        let (old, new) = (base.join(LEGACY_NAME), base.join(APP_NAME));
        if old.is_dir() && !new.exists() {
            if let Err(err) = std::fs::rename(&old, &new) {
                tracing_free_warn(&format!("no pude mover {} a {}: {err}", old.display(), new.display()));
            }
        }
    }
    let old_log = data_dir().join("boris.log");
    if old_log.exists() && !log_file().exists() {
        let _ = std::fs::rename(old_log, log_file());
    }
}

/// El núcleo no depende de `tracing`: el aviso va a la salida de errores.
fn tracing_free_warn(text: &str) {
    eprintln!("{text}");
}

/// Dónde está de verdad en el disco. Si a Kyse lo abrió una app empaquetada
/// (de la Tienda, MSIX), Windows le da una copia privada de AppData que el
/// Bloc de notas o el Explorador no ven con la ruta de siempre: con la ruta
/// real la encuentra cualquiera, también la copia de administrador.
pub fn real(path: PathBuf) -> PathBuf {
    let Ok(full) = path.canonicalize() else { return path };
    let text = full.to_string_lossy();
    match text.strip_prefix(r"\\?\") {
        Some(rest) if !rest.starts_with("UNC") => PathBuf::from(rest),
        _ => path,
    }
}

/// `%APPDATA%\Kyse`: configuración (se sincroniza con el perfil móvil).
pub fn config_dir() -> PathBuf {
    real(env_dir("APPDATA"))
}

/// `%LOCALAPPDATA%\Kyse`: logs y datos locales de la máquina.
pub fn data_dir() -> PathBuf {
    real(env_dir("LOCALAPPDATA"))
}

/// Escribe por un archivo temporal: un corte a medias deja el de antes, no
/// uno vacío.
pub fn write_atomic(path: &std::path::Path, bytes: impl AsRef<[u8]>) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(".tmp");
    std::fs::write(&tmp, bytes)?;
    std::fs::rename(&tmp, path)
}

pub fn config_file() -> PathBuf {
    config_dir().join("config.toml")
}

pub fn log_file() -> PathBuf {
    data_dir().join("kyse.log")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writing_replaces_the_whole_file() {
        let dir = std::env::temp_dir().join(format!("kyse-escribir-{}", std::process::id()));
        let file = dir.join("sub").join("a.txt");
        write_atomic(&file, "uno, largo").unwrap();
        write_atomic(&file, "dos").unwrap();
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "dos");
        assert_eq!(std::fs::read_dir(file.parent().unwrap()).unwrap().count(), 1, "sin temporales");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn real_paths_have_no_prefix() {
        let dir = std::env::temp_dir();
        let real = real(dir.clone());
        assert!(real.is_dir());
        assert!(!real.to_string_lossy().starts_with(r"\\?"));
        let missing = dir.join("esto-no-existe-kyse");
        assert_eq!(super::real(missing.clone()), missing);
    }
}
