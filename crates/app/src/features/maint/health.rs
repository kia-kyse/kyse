//! Salud del PC: estado de los discos, desgaste de la batería y
//! temperaturas. Lo pregunta a Windows con PowerShell; el desgaste y la
//! temperatura de los discos solo los da con permiso de administrador.

use kyse_ui::{fmt_bytes, glyph, HealthRow};

/// Lo que se puede leer sin permiso.
const BASIC: &str = r#"
$ErrorActionPreference = 'SilentlyContinue'
[Console]::OutputEncoding = [Text.Encoding]::UTF8
Get-PhysicalDisk | ForEach-Object { "disk`t$($_.DeviceId)`t$($_.FriendlyName)`t$($_.MediaType)`t$($_.HealthStatus)`t$($_.Size)`t$($_.BusType)" }
$s = Get-CimInstance -Namespace root\wmi -ClassName BatteryStaticData | Select-Object -First 1
$f = Get-CimInstance -Namespace root\wmi -ClassName BatteryFullChargedCapacity | Select-Object -First 1
$c = Get-CimInstance -Namespace root\wmi -ClassName BatteryCycleCount | Select-Object -First 1
if ($s) { "battery`t$($s.DesignedCapacity)`t$($f.FullChargedCapacity)`t$($c.CycleCount)" }
"#;

/// Lo que pide administrador (lo corre la copia elevada de Kyse).
const DETAILS: &str = r#"
$ErrorActionPreference = 'SilentlyContinue'
[Console]::OutputEncoding = [Text.Encoding]::UTF8
Get-PhysicalDisk | ForEach-Object { $r = $_ | Get-StorageReliabilityCounter; "wear`t$($_.DeviceId)`t$($r.Wear)`t$($r.Temperature)`t$($r.PowerOnHours)`t$($r.ReadErrorsUncorrected)" }
Get-CimInstance -Namespace root\wmi -ClassName MSAcpi_ThermalZoneTemperature | ForEach-Object { "thermal`t$($_.InstanceName)`t$($_.CurrentTemperature)" }
"#;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Disk {
    id: String,
    name: String,
    media: String,
    health: String,
    size: u64,
    bus: String,
    wear: Option<u32>,
    temp: Option<u32>,
    hours: Option<u64>,
    errors: Option<u64>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Report {
    disks: Vec<Disk>,
    /// Capacidad de fábrica, la de ahora (mWh) y ciclos.
    battery: Option<(u64, u64, Option<u64>)>,
    /// Grados.
    thermal: Vec<f32>,
    /// Ya se leyeron los detalles de administrador.
    pub detailed: bool,
}

/// Lo básico. Bloquea unos segundos: llamar desde un hilo.
pub fn read() -> Result<Report, String> {
    let lines = powershell(BASIC)?;
    let mut report = Report::default();
    report.apply(&lines);
    if report.disks.is_empty() && report.battery.is_none() {
        return Err(t!("Windows no contestó. Prueba otra vez en un momento.").into());
    }
    Ok(report)
}

/// Lo de administrador, como líneas para [`Report::apply`].
pub fn details() -> Vec<String> {
    powershell(DETAILS).unwrap_or_default()
}

impl Report {
    pub fn apply(&mut self, lines: &[String]) {
        let num = |s: &str| s.trim().parse::<u64>().ok();
        for line in lines {
            let p: Vec<&str> = line.trim_end_matches('\r').split('\t').collect();
            match p.as_slice() {
                ["disk", id, name, media, health, size, bus] => self.disks.push(Disk {
                    id: id.to_string(),
                    name: name.trim().to_string(),
                    media: media.to_string(),
                    health: health.to_string(),
                    size: num(size).unwrap_or(0),
                    bus: bus.to_string(),
                    ..Default::default()
                }),
                ["battery", design, full, cycles] => {
                    if let (Some(d), Some(f)) = (num(design), num(full)) {
                        if d > 0 {
                            self.battery = Some((d, f, num(cycles).filter(|&c| c > 0)));
                        }
                    }
                }
                ["wear", id, wear, temp, hours, errors] => {
                    self.detailed = true;
                    if let Some(d) = self.disks.iter_mut().find(|d| d.id == *id) {
                        d.wear = num(wear).map(|w| w as u32);
                        d.temp = num(temp).filter(|&t| t > 0).map(|t| t as u32);
                        d.hours = num(hours);
                        d.errors = num(errors);
                    }
                }
                ["thermal", _, tenths] => {
                    self.detailed = true;
                    if let Some(t) = num(tenths) {
                        let c = t as f32 / 10.0 - 273.15;
                        if (1.0..130.0).contains(&c) {
                            self.thermal.push(c);
                        }
                    }
                }
                _ => {}
            }
        }
    }

    pub fn rows(&self) -> Vec<HealthRow> {
        let mut rows = Vec::new();
        for d in &self.disks {
            let (value, mut warn) = match d.health.as_str() {
                "Healthy" => (t!("Bien").to_string(), false),
                "Warning" => (t!("Con avisos").to_string(), true),
                "Unhealthy" => (t!("Mal: copia tus archivos").to_string(), true),
                other => (other.to_string(), false),
            };
            let kind = match d.media.as_str() {
                "SSD" => "SSD",
                "HDD" => t!("Disco duro"),
                _ => t!("Disco"),
            };
            let mut sub = tf!("{kind} {} de {}", d.bus, fmt_bytes(d.size));
            if let Some(w) = d.wear {
                sub.push_str(&tf!(", gastado un {w} %"));
                warn |= w >= 80;
            }
            if let Some(t) = d.temp {
                sub.push_str(&tf!(", a {t} °C"));
            }
            if let Some(h) = d.hours.filter(|&h| h > 0) {
                sub.push_str(&tf!(", {h} horas encendido"));
            }
            match d.errors {
                Some(0) => sub.push_str(t!(", sin errores de lectura")),
                Some(e) => {
                    sub.push_str(&tf!(", {e} errores de lectura"));
                    warn = true;
                }
                None => {}
            }
            rows.push(HealthRow { icon: glyph::DRIVE, label: d.name.clone(), value, sub, warn });
        }
        if let Some((design, full, cycles)) = self.battery {
            let pct = (full as f64 / design as f64 * 100.0).round().min(100.0) as u32;
            let mut sub = tf!("Le caben {} Wh de los {} Wh que traía", kyse_core::i18n::decimal(full as f64 / 1000.0, 1), kyse_core::i18n::decimal(design as f64 / 1000.0, 1));
            if let Some(c) = cycles {
                sub.push_str(&tf!("; {c} ciclos de carga"));
            }
            rows.push(HealthRow { icon: glyph::BATTERY_FULL, label: t!("Batería").into(), value: tf!("{pct} % de capacidad"), sub, warn: pct < 70 });
        }
        for (i, c) in self.thermal.iter().enumerate() {
            let label = if self.thermal.len() == 1 { t!("Temperatura").to_string() } else { tf!("Temperatura, zona {}", i + 1) };
            let hot = *c >= 90.0;
            let sub = if hot { t!("Muy alta: revisa que no tenga el aire tapado").into() } else { t!("Lo que mide la placa base").into() };
            rows.push(HealthRow { icon: if hot { glyph::WARNING } else { glyph::SPEED }, label, value: tf!("{c:.0} °C"), sub, warn: hot });
        }
        rows
    }
}

/// Corre un script de PowerShell sin ventana y devuelve sus líneas.
fn powershell(script: &str) -> Result<Vec<String>, String> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let out = std::process::Command::new("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-EncodedCommand", &encode(script)])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|e| tf!("No se pudo abrir PowerShell: {e}"))?;
    Ok(String::from_utf8_lossy(&out.stdout).lines().map(str::to_string).filter(|l| !l.trim().is_empty()).collect())
}

/// Base64 de UTF-16LE, lo que espera `-EncodedCommand`.
fn encode(script: &str) -> String {
    const ABC: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let bytes: Vec<u8> = script.encode_utf16().flat_map(u16::to_le_bytes).collect();
    let mut out = String::with_capacity(bytes.len() * 4 / 3 + 4);
    for chunk in bytes.chunks(3) {
        let n = (chunk[0] as u32) << 16 | (*chunk.get(1).unwrap_or(&0) as u32) << 8 | *chunk.get(2).unwrap_or(&0) as u32;
        for i in 0..4 {
            if i <= chunk.len() {
                out.push(ABC[(n >> (18 - 6 * i) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_matches_powershell() {
        // [Convert]::ToBase64String([Text.Encoding]::Unicode.GetBytes('dir'))
        assert_eq!(encode("dir"), "ZABpAHIA");
        assert_eq!(encode("ab"), "YQBiAA==");
    }

    #[test]
    fn report_reads_lines() {
        let mut r = Report::default();
        let lines: Vec<String> = [
            "disk\t0\tSamsung SSD 980\tSSD\tHealthy\t1000204886016\tNVMe",
            "battery\t57000\t45600\t312",
            "wear\t0\t3\t41\t5120\t0",
            "thermal\tTZ0\t3132",
        ]
        .map(String::from)
        .to_vec();
        r.apply(&lines);
        let rows = r.rows();
        assert_eq!(rows.len(), 3);
        assert_eq!(rows[0].value, "Bien");
        assert!(rows[0].sub.contains("gastado un 3 %") && rows[0].sub.contains("41 °C"));
        assert_eq!(rows[1].value, "80 % de capacidad");
        assert_eq!(rows[2].value, "40 °C");
        assert!(r.detailed);
    }
}
