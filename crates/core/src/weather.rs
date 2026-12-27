//! The weather for the desktop widget: what open-meteo.com answers and how it is
//! said. It asks for no account and no key.

use crate::json;

/// A place found by its name.
#[derive(Debug, Clone, PartialEq)]
pub struct Place {
    pub name: String,
    /// "Buenos Aires, Argentina".
    pub region: String,
    pub latitude: f64,
    pub longitude: f64,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Day {
    /// 0 is Sunday.
    pub weekday: u8,
    pub sky: Sky,
    pub low: f32,
    pub high: f32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Weather {
    pub now: f32,
    pub sky: Sky,
    pub daylight: bool,
    /// Today first.
    pub days: Vec<Day>,
}

/// The WMO codes, grouped by what is seen.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Sky {
    Clear,
    Partly,
    Cloudy,
    Fog,
    Drizzle,
    Rain,
    Snow,
    Storm,
}

impl Sky {
    fn from_code(code: u32) -> Self {
        match code {
            0 => Self::Clear,
            1 | 2 => Self::Partly,
            45 | 48 => Self::Fog,
            51..=57 => Self::Drizzle,
            61..=67 | 80..=82 => Self::Rain,
            71..=77 | 85 | 86 => Self::Snow,
            95..=99 => Self::Storm,
            _ => Self::Cloudy,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Clear => t!("Clear|sky"),
            Self::Partly => t!("Partly cloudy"),
            Self::Cloudy => t!("Cloudy"),
            Self::Fog => t!("Fog"),
            Self::Drizzle => t!("Drizzle"),
            Self::Rain => t!("Rain"),
            Self::Snow => t!("Snow"),
            Self::Storm => t!("Storm"),
        }
    }
}

/// The address that finds a place by its name (already encoded).
pub fn search_url(name: &str, language: &str) -> String {
    format!("https://geocoding-api.open-meteo.com/v1/search?name={name}&count=6&language={language}&format=json")
}

/// The address with the weather there. The place goes with two decimals, about
/// a kilometer: more isn't needed.
pub fn forecast_url(latitude: f64, longitude: f64, fahrenheit: bool) -> String {
    let unit = if fahrenheit { "&temperature_unit=fahrenheit" } else { "" };
    format!(
        "https://api.open-meteo.com/v1/forecast?latitude={latitude:.2}&longitude={longitude:.2}&current=temperature_2m,weather_code,is_day\
         &daily=weather_code,temperature_2m_max,temperature_2m_min&forecast_days=5&timezone=auto{unit}"
    )
}

pub fn places(body: &str) -> Vec<Place> {
    let Some(list) = json::get(body, "results") else { return Vec::new() };
    items(list)
        .into_iter()
        .filter_map(|place| {
            let text = |key| json::get(place, key).and_then(json::string);
            let number = |key| json::get(place, key)?.trim().parse::<f64>().ok();
            let name = text("name")?;
            let region: Vec<String> = [text("admin1"), text("country")].into_iter().flatten().filter(|r| *r != name).collect();
            Some(Place { name, region: region.join(", "), latitude: number("latitude")?, longitude: number("longitude")? })
        })
        .collect()
}

pub fn forecast(body: &str) -> Option<Weather> {
    let now = json::get(body, "current")?;
    let daily = json::get(body, "daily")?;
    let number = |key| json::get(now, key)?.trim().parse::<f32>().ok();
    let numbers = |key| -> Option<Vec<Option<f32>>> { Some(items(json::get(daily, key)?).into_iter().map(|v| v.trim().parse().ok()).collect()) };
    let (dates, codes) = (items(json::get(daily, "time")?), numbers("weather_code")?);
    let (highs, lows) = (numbers("temperature_2m_max")?, numbers("temperature_2m_min")?);
    let days = dates
        .into_iter()
        .enumerate()
        .filter_map(|(i, date)| {
            let at = |list: &[Option<f32>]| list.get(i).copied().flatten();
            Some(Day { weekday: weekday(&json::string(date)?)?, sky: Sky::from_code(at(&codes)? as u32), low: at(&lows)?, high: at(&highs)? })
        })
        .collect();
    Some(Weather { now: number("temperature_2m")?, sky: Sky::from_code(number("weather_code")? as u32), daylight: number("is_day") != Some(0.0), days })
}

/// The elements of a list, as they are written.
fn items(list: &str) -> Vec<&str> {
    let Some(inside) = list.trim().strip_prefix('[').and_then(|l| l.strip_suffix(']')) else { return Vec::new() };
    let (mut out, mut from, mut depth, mut quoted, mut escaped) = (Vec::new(), 0, 0, false, false);
    for (i, c) in inside.char_indices() {
        match c {
            _ if escaped => escaped = false,
            '\\' if quoted => escaped = true,
            '"' => quoted = !quoted,
            _ if quoted => {}
            '[' | '{' => depth += 1,
            ']' | '}' => depth -= 1,
            ',' if depth == 0 => {
                out.push(inside[from..i].trim());
                from = i + 1;
            }
            _ => {}
        }
    }
    let last = inside[from..].trim();
    if !last.is_empty() {
        out.push(last);
    }
    out
}

/// The day of the week of a "2026-12-28" (0 is Sunday), with Sakamoto's method.
fn weekday(date: &str) -> Option<u8> {
    let mut parts = date.splitn(3, '-').map(|p| p.parse::<i32>().ok());
    let (y, m, d) = (parts.next()??, parts.next()??, parts.next()??);
    let shift = [0, 3, 2, 5, 0, 3, 5, 1, 4, 6, 2, 4].get(usize::try_from(m - 1).ok()?)?;
    let y = if m < 3 { y - 1 } else { y };
    Some((y + y / 4 - y / 100 + y / 400 + shift + d).rem_euclid(7) as u8)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_forecast() {
        let body = r#"{"latitude":-34.6,"current_units":{"temperature_2m":"°C"},"current":{"time":"2026-12-28T09:00","interval":900,"temperature_2m":24.6,"weather_code":2,"is_day":1},"daily_units":{"time":"iso8601"},"daily":{"time":["2026-12-28","2026-12-29","2026-12-30"],"weather_code":[2,95,null],"temperature_2m_max":[31.2,28.0,27.5],"temperature_2m_min":[19.8,20.1,18.0]}}"#;
        let w = forecast(body).unwrap();
        assert_eq!((w.now, w.sky, w.daylight), (24.6, Sky::Partly, true));
        // The day without a code isn't shown.
        assert_eq!(w.days.len(), 2);
        assert_eq!(w.days[0], Day { weekday: 1, sky: Sky::Partly, low: 19.8, high: 31.2 });
        assert_eq!(w.days[1].sky, Sky::Storm);
        assert_eq!(forecast(r#"{"error":true,"reason":"x"}"#), None);
    }

    #[test]
    fn finds_places() {
        let body = r#"{"results":[{"id":1,"name":"Córdoba","latitude":-31.41,"longitude":-64.18,"country":"Argentina","admin1":"Córdoba","postcodes":["5000","5001"]},{"id":2,"name":"Córdoba","latitude":37.89,"longitude":-4.77,"country":"Spain","admin1":"Andalusia"}],"generationtime_ms":0.5}"#;
        let found = places(body);
        assert_eq!(found.len(), 2);
        assert_eq!((found[0].region.as_str(), found[1].region.as_str()), ("Argentina", "Andalusia, Spain"));
        assert_eq!((found[0].latitude, found[0].longitude), (-31.41, -64.18));
        assert!(places(r#"{"generationtime_ms":0.5}"#).is_empty());
    }

    #[test]
    fn weekdays() {
        assert_eq!(weekday("2026-12-27"), Some(0));
        assert_eq!(weekday("2024-02-29"), Some(4));
        assert_eq!(weekday("2026-13-01"), None);
        assert_eq!(weekday("soon"), None);
    }

    #[test]
    fn the_place_goes_out_rounded() {
        assert!(forecast_url(-34.603_722, -58.381_592, true).contains("latitude=-34.60&longitude=-58.38"));
    }
}
