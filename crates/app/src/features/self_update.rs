//! Kyse se pone al día sola: pregunta a GitHub una vez al día si hay una
//! versión nueva, la descarga y cambia sus archivos por los nuevos.
//!
//! La suma SHA-256 solo dice que la descarga llegó entera, no quién la hizo.

use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{anyhow, bail, Context, Result};
use kyse_core::{json, paths};

/// Dónde se publican las versiones. Es lo único que hay que cambiar si el
/// repositorio se llama de otra forma.
const REPO: &str = "kia-kyse/kyse";
/// Entre una pregunta y la siguiente, en segundos.
const EVERY: i64 = 24 * 3600;
/// Lo que se cambia: sin estos dos no hay versión que instalar.
pub const PROGRAM: [&str; 2] = ["kyse.exe", "kyse_taskbar.dll"];
/// Los que los acompañan.
pub const EXTRAS: [&str; 3] = ["README.md", "LICENSE", "licencias-de-terceros.txt"];
/// Argumento con el que la versión nueva espera a que se cierre la vieja.
const ARG: &str = "--tras";

/// La descarga de este procesador.
fn package() -> &'static str {
    if cfg!(target_arch = "aarch64") { "Kyse-arm64.zip" } else { "Kyse-x64.zip" }
}

fn stamp() -> PathBuf {
    paths::data_dir().join("actualizacion.txt")
}

/// ¿Pasó un día desde la última pregunta? Un reloj atrasado también cuenta.
pub fn due(now: i64) -> bool {
    let last = std::fs::read_to_string(stamp()).ok().and_then(|t| t.trim().parse::<i64>().ok());
    last.is_none_or(|at| !(0..EVERY).contains(&(now - at)))
}

/// La versión publicada, si es más nueva que esta. Tarda: en un hilo.
pub fn check(now: i64) -> Result<Option<String>> {
    // Se apunta antes: sin conexión tampoco hay que insistir.
    let _ = std::fs::write(stamp(), now.to_string());
    let url = format!("https://api.github.com/repos/{REPO}/releases/latest");
    let (status, body) = kyse_ui::http::get(&url, Duration::from_secs(20))?;
    match status {
        200 => {}
        // Aún no hay ninguna publicada.
        404 => return Ok(None),
        other => bail!("GitHub contestó {other}"),
    }
    let body = String::from_utf8_lossy(&body);
    let tag = json::get(&body, "tag_name").and_then(json::string).context("respuesta sin versión")?;
    Ok(newer(&tag, kyse_core::APP_VERSION))
}

fn parts(version: &str) -> Option<[u32; 3]> {
    let mut numbers = version.trim().trim_start_matches('v').split('.').map(|n| n.parse().ok());
    let found = [numbers.next()??, numbers.next()??, numbers.next()??];
    numbers.next().is_none().then_some(found)
}

/// `tag` sin la «v», si va por delante de `current`. Solo vale `v1.2.3`: así
/// lo que se pone en la dirección de descarga son números y puntos.
fn newer(tag: &str, current: &str) -> Option<String> {
    let (new, old) = (parts(tag)?, parts(current)?);
    (new > old).then(|| new.map(|n| n.to_string()).join("."))
}

/// Descarga esa versión y la deja puesta: se usa al volver a abrir Kyse.
pub fn install(version: &str) -> Result<()> {
    let folder = std::env::current_exe()?.parent().context("sin carpeta")?.to_path_buf();
    let base = format!("https://github.com/{REPO}/releases/download/v{version}/{}", package());
    let fetch = |url: &str| -> Result<Vec<u8>> {
        let (status, body) = kyse_ui::http::get_up_to(url, Duration::from_secs(60), 200 * 1024 * 1024)?;
        if status != 200 {
            bail!("{url} contestó {status}");
        }
        Ok(body)
    };
    let sum = fetch(&format!("{base}.sha256"))?;
    let zip = fetch(&base)?;
    if !same_sum(&String::from_utf8_lossy(&sum), &sha256(&zip)?) {
        bail!("la descarga no llegó entera");
    }
    let work = paths::data_dir().join("actualizacion");
    let _ = std::fs::remove_dir_all(&work);
    std::fs::create_dir_all(&work)?;
    let done = unpack(&zip, &work).and_then(|()| swap(&work.join("Kyse"), &folder));
    let _ = std::fs::remove_dir_all(&work);
    done
}

/// `tar.exe` viene con Windows desde la 1803 y sabe abrir un .zip.
fn unpack(zip: &[u8], work: &Path) -> Result<()> {
    let file = work.join("kyse.zip");
    std::fs::write(&file, zip)?;
    let tar = PathBuf::from(std::env::var_os("SystemRoot").context("sin SystemRoot")?).join(r"System32\tar.exe");
    if !super::maint::clean::run_hidden(&tar.to_string_lossy(), &["-xf", &file.to_string_lossy(), "-C", &work.to_string_lossy()]) {
        bail!("no se pudo abrir el .zip");
    }
    Ok(())
}

pub fn aside(file: &Path) -> PathBuf {
    let mut name = file.as_os_str().to_owned();
    name.push(".viejo");
    name.into()
}

/// Cambia los archivos de `to` por los de `from`. Un programa abierto no se
/// puede sobrescribir, pero sí apartar con otro nombre. Si algo falla, todo
/// vuelve a su sitio.
pub fn swap(from: &Path, to: &Path) -> Result<()> {
    if let Some(missing) = PROGRAM.iter().find(|name| !from.join(name).is_file()) {
        bail!("la descarga no trae {missing}");
    }
    let mut moved = Vec::new();
    let result = PROGRAM.iter().try_for_each(|name| {
        let place = to.join(name);
        let old = aside(&place);
        let _ = std::fs::remove_file(&old);
        if place.exists() {
            std::fs::rename(&place, &old)?;
            moved.push((old, place.clone()));
        }
        std::fs::copy(from.join(name), &place).map(|_| ())
    });
    if let Err(err) = result {
        for (old, place) in moved.into_iter().rev() {
            let _ = std::fs::remove_file(&place);
            let _ = std::fs::rename(&old, &place);
        }
        return Err(anyhow!("no se pudo escribir en {}: {err}", to.display()));
    }
    for name in EXTRAS {
        if from.join(name).is_file() {
            let _ = std::fs::copy(from.join(name), to.join(name));
        }
    }
    Ok(())
}

/// Abre la versión recién puesta, que espera a que esta se cierre.
pub fn reopen(version: &str) -> Result<()> {
    std::process::Command::new(std::env::current_exe()?).args([ARG, &std::process::id().to_string(), version]).spawn()?;
    Ok(())
}

/// Al arrancar tras actualizarse: espera a la versión vieja y devuelve el
/// número de la nueva.
pub fn wait_for_old() -> Option<String> {
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Threading::{OpenProcess, WaitForSingleObject, PROCESS_SYNCHRONIZE};
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [arg, pid, version] = args.as_slice() else { return None };
    let pid = pid.parse().ok().filter(|_| arg == ARG)?;
    unsafe {
        if let Ok(old) = OpenProcess(PROCESS_SYNCHRONIZE, false, pid) {
            WaitForSingleObject(old, 20_000);
            let _ = CloseHandle(old);
        }
    }
    Some(version.clone())
}

/// Borra lo que se apartó en la última actualización.
pub fn clean_up() {
    let Some(folder) = std::env::current_exe().ok().and_then(|exe| Some(exe.parent()?.to_path_buf())) else { return };
    for name in PROGRAM {
        let _ = std::fs::remove_file(aside(&folder.join(name)));
    }
}

/// La línea del .sha256: la suma, dos espacios y el nombre del .zip.
fn same_sum(line: &str, sum: &str) -> bool {
    line.split_whitespace().next().is_some_and(|told| told.len() == 64 && told.eq_ignore_ascii_case(sum))
}

fn sha256(data: &[u8]) -> Result<String> {
    use windows::Win32::Security::Cryptography::{BCryptHash, BCRYPT_SHA256_ALG_HANDLE};
    let mut out = [0u8; 32];
    unsafe { BCryptHash(BCRYPT_SHA256_ALG_HANDLE, None, data, &mut out) }.ok()?;
    Ok(out.iter().map(|b| format!("{b:02x}")).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_later_version_counts() {
        assert_eq!(newer("v0.2.0", "0.1.0").as_deref(), Some("0.2.0"));
        assert_eq!(newer("v0.10.0", "0.9.9").as_deref(), Some("0.10.0"));
        assert_eq!(newer("1.0.0", "0.9.9").as_deref(), Some("1.0.0"));
        for same_or_odd in ["v0.1.0", "v0.0.9", "", "v1", "v2.0.0-beta", "v1.2.3.4", "../../otro/v9.9.9", "v9.9.9/../x"] {
            assert_eq!(newer(same_or_odd, "0.1.0"), None, "{same_or_odd}");
        }
        assert!(parts(kyse_core::APP_VERSION).is_some(), "la versión de Cargo.toml");
    }

    #[test]
    fn the_checksum_has_to_match() {
        let sum = sha256(b"abc").unwrap();
        assert_eq!(sum, "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
        assert!(same_sum(&format!("{sum}  Kyse-x64.zip\n"), &sum));
        assert!(same_sum(&sum.to_uppercase(), &sum));
        assert!(!same_sum("", &sum) && !same_sum("<html>", &sum) && !same_sum(&sum[..10], &sum));
        assert!(!same_sum(&sum, &sha256(b"abd").unwrap()));
    }

    fn scratch(name: &str) -> (PathBuf, PathBuf) {
        let root = std::env::temp_dir().join(format!("kyse-prueba-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let (from, to) = (root.join("nueva"), root.join("puesta"));
        std::fs::create_dir_all(&from).unwrap();
        std::fs::create_dir_all(&to).unwrap();
        for file in PROGRAM {
            std::fs::write(from.join(file), "nueva").unwrap();
            std::fs::write(to.join(file), "vieja").unwrap();
        }
        (from, to)
    }

    #[test]
    fn the_new_files_take_the_place_of_the_old() {
        let (from, to) = scratch("cambio");
        std::fs::write(from.join("LICENSE"), "MIT").unwrap();
        std::fs::write(to.join("mio.txt"), "mío").unwrap();
        swap(&from, &to).unwrap();
        for file in PROGRAM {
            assert_eq!(std::fs::read_to_string(to.join(file)).unwrap(), "nueva");
            assert_eq!(std::fs::read_to_string(aside(&to.join(file))).unwrap(), "vieja");
        }
        assert!(to.join("LICENSE").is_file() && to.join("mio.txt").is_file());
        // Otra vez, con lo apartado de antes todavía ahí.
        swap(&from, &to).unwrap();
        std::fs::remove_dir_all(to.parent().unwrap()).unwrap();
    }

    #[test]
    fn a_failed_change_leaves_everything_as_it_was() {
        let (from, to) = scratch("fallo");
        // El segundo no se puede apartar: hay una carpeta llena con ese nombre.
        let wall = aside(&to.join(PROGRAM[1]));
        std::fs::create_dir_all(wall.join("dentro")).unwrap();
        assert!(swap(&from, &to).is_err());
        for file in PROGRAM {
            assert_eq!(std::fs::read_to_string(to.join(file)).unwrap(), "vieja", "{file}");
        }
        // Y si a la descarga le falta algo, ni se empieza.
        std::fs::remove_file(from.join(PROGRAM[1])).unwrap();
        assert!(swap(&from, &to).is_err());
        assert!(!aside(&to.join(PROGRAM[0])).exists());
        std::fs::remove_dir_all(to.parent().unwrap()).unwrap();
    }

    #[test]
    fn windows_can_open_the_zip() {
        let (from, to) = scratch("zip");
        let root = to.parent().unwrap();
        std::fs::rename(&from, root.join("Kyse")).unwrap();
        let tar = PathBuf::from(std::env::var_os("SystemRoot").unwrap()).join(r"System32\tar.exe");
        let zip = root.join("Kyse-x64.zip");
        let made = std::process::Command::new(&tar).args(["-a", "-cf"]).arg(&zip).arg("-C").arg(root).arg("Kyse").status().unwrap();
        assert!(made.success());
        let work = root.join("trabajo");
        std::fs::create_dir_all(&work).unwrap();
        unpack(&std::fs::read(&zip).unwrap(), &work).unwrap();
        swap(&work.join("Kyse"), &to).unwrap();
        assert_eq!(std::fs::read_to_string(to.join(PROGRAM[0])).unwrap(), "nueva");
        std::fs::remove_dir_all(root).unwrap();
    }
}
