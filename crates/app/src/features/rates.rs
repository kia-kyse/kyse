//! The launcher's currency exchange: one table a day from open.er-api.com (free
//! and without an account). Only the whole table is requested: neither the
//! amounts nor the currencies typed leave the PC.

use std::collections::HashMap;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use kyse_core::convert::Money;
use kyse_core::json;

use super::calendar::now_utc;

const URL: &str = "https://open.er-api.com/v6/latest/USD";
/// The table changes once a day.
const FRESH: i64 = 12 * 3600;
/// Older than this isn't good even without a connection.
const STALE: i64 = 7 * 24 * 3600;
const RETRY: Duration = Duration::from_secs(120);

#[derive(Default)]
pub struct Rates {
    /// How many of each one a dollar gives.
    table: HashMap<String, f64>,
    at: i64,
    read: bool,
    tried: Option<Instant>,
}

fn file() -> PathBuf {
    kyse_core::paths::data_dir().join("cambio.txt")
}

fn parse(body: &str) -> Option<HashMap<String, f64>> {
    let rates = json::get(body, "rates")?;
    // `{"USD":1,"AED":3.67,…}`: flat and only with numbers.
    let table: HashMap<String, f64> = rates
        .trim()
        .trim_start_matches('{')
        .trim_end_matches('}')
        .split(',')
        .filter_map(|pair| {
            let (code, rate) = pair.split_once(':')?;
            Some((code.trim().trim_matches('"').to_string(), rate.trim().parse().ok().filter(|r| *r > 0.0)?))
        })
        .collect();
    (table.get("USD") == Some(&1.0)).then_some(table)
}

impl Rates {
    fn load(&mut self) {
        if std::mem::replace(&mut self.read, true) {
            return;
        }
        let Ok(text) = std::fs::read_to_string(file()) else { return };
        if let Some((at, body)) = text.split_once('\n') {
            if let (Ok(at), Some(table)) = (at.trim().parse(), parse(body)) {
                (self.at, self.table) = (at, table);
            }
        }
    }

    /// With what is already there, without waiting for anyone.
    pub fn known(&mut self, money: &Money) -> Option<f64> {
        self.load();
        if now_utc() - self.at > STALE {
            return None;
        }
        Some(money.amount / self.table.get(&money.from)? * self.table.get(&money.to)?)
    }

    /// It has to be requested (and wasn't just tried).
    pub fn outdated(&mut self) -> bool {
        self.load();
        now_utc() - self.at > FRESH && self.tried.is_none_or(|t| t.elapsed() > RETRY)
    }

    pub fn refresh(&mut self) {
        self.tried = Some(Instant::now());
        let body = match kyse_ui::http::get(URL, Duration::from_secs(4)) {
            Ok((200, body)) => String::from_utf8_lossy(&body).into_owned(),
            Ok((status, _)) => return tracing::info!("cambio de monedas: HTTP {status}"),
            Err(err) => return tracing::info!("cambio de monedas: {err:#}"),
        };
        let Some(table) = parse(&body) else { return tracing::warn!("cambio de monedas: respuesta que no se entiende") };
        (self.at, self.table) = (now_utc(), table);
        if let Err(err) = kyse_core::paths::write_atomic(&file(), format!("{}\n{body}", self.at)) {
            tracing::warn!("guardar el cambio: {err}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Requests the real table (uses the internet).
    #[test]
    #[ignore]
    fn the_real_table_still_reads() {
        let (status, body) = kyse_ui::http::get(URL, Duration::from_secs(8)).unwrap();
        let table = parse(&String::from_utf8_lossy(&body)).unwrap();
        assert!(status == 200 && table.len() > 100 && table["ARS"] > 1.0 && table["EUR"] < 5.0, "{}", table.len());
    }

    #[test]
    fn reads_the_table_and_crosses_currencies() {
        let table = parse(r#"{"result":"success","rates":{"USD":1,"ARS":1600,"EUR":0.8}}"#).unwrap();
        let mut rates = Rates { table, at: now_utc(), read: true, tried: None };
        let money = |from: &str, to: &str| Money { amount: 10.0, from: from.into(), to: to.into() };
        assert_eq!(rates.known(&money("EUR", "ARS")), Some(20_000.0));
        assert_eq!(rates.known(&money("EUR", "XXX")), None);
        assert!(!rates.outdated());
        rates.at -= STALE + 1;
        assert!(rates.outdated() && rates.known(&money("EUR", "ARS")).is_none());
        assert!(parse(r#"{"result":"error"}"#).is_none());
    }
}
