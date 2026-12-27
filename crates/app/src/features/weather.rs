//! The weather for the desktop widget, from open-meteo.com (free and without an
//! account). It is only asked for with the widget on and a city chosen, every
//! half hour, and the only thing that goes out is the city's place.

use std::time::{Duration, Instant};

use kyse_core::weather::{self, Place, Weather};
use kyse_core::WidgetsConfig;

const FRESH: Duration = Duration::from_secs(30 * 60);
/// Without a connection, sooner.
const RETRY: Duration = Duration::from_secs(3 * 60);

/// Which weather is wanted: latitude, longitude and whether in Fahrenheit.
type Wanted = (f64, f64, bool);

#[derive(Default)]
pub struct Watch {
    wanted: Option<Wanted>,
    asked: Option<Instant>,
    failed: bool,
}

impl Watch {
    /// What has to be asked for now, if it is time. The second value says that
    /// what was shown is no longer good.
    pub fn due(&mut self, cfg: Option<&WidgetsConfig>) -> (Option<Wanted>, bool) {
        let wanted = cfg.filter(|c| c.weather && !c.city.is_empty()).map(|c| (c.latitude, c.longitude, c.fahrenheit));
        let changed = wanted != self.wanted;
        if changed {
            (self.wanted, self.asked, self.failed) = (wanted, None, false);
        }
        let every = if self.failed { RETRY } else { FRESH };
        if self.asked.is_some_and(|t| t.elapsed() < every) {
            return (None, changed);
        }
        self.asked = wanted.map(|_| Instant::now());
        (wanted, changed)
    }

    /// The answer arrived. `None` if it is for a place that is no longer the one.
    pub fn answered(&mut self, asked: Wanted, answer: Option<Weather>) -> Option<Weather> {
        if self.wanted != Some(asked) {
            return None;
        }
        self.failed = answer.is_none();
        answer
    }
}

pub fn ask((latitude, longitude, fahrenheit): Wanted) -> Option<Weather> {
    let body = get(&weather::forecast_url(latitude, longitude, fahrenheit))?;
    let read = weather::forecast(&body);
    if read.is_none() {
        tracing::warn!("weather: unreadable answer");
    }
    read
}

/// The places with that name.
pub fn find(name: &str) -> Vec<Place> {
    let url = weather::search_url(&kyse_ui::http::encode(name), kyse_core::i18n::language().code());
    get(&url).map(|body| weather::places(&body)).unwrap_or_default()
}

fn get(url: &str) -> Option<String> {
    match kyse_ui::http::get(url, Duration::from_secs(8)) {
        Ok((200, body)) => Some(String::from_utf8_lossy(&body).into_owned()),
        Ok((status, _)) => {
            tracing::info!("weather: HTTP {status}");
            None
        }
        Err(err) => {
            tracing::info!("weather: {err:#}");
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_only_asks_when_it_has_to() {
        let mut watch = Watch::default();
        let mut cfg = WidgetsConfig { weather: true, ..Default::default() };
        assert_eq!(watch.due(None), (None, false));
        // Without a city, nothing goes out.
        assert_eq!(watch.due(Some(&cfg)), (None, false));
        (cfg.city, cfg.latitude) = ("Rosario".into(), -32.95);
        assert_eq!(watch.due(Some(&cfg)), (Some((-32.95, 0.0, false)), true));
        assert_eq!(watch.due(Some(&cfg)), (None, false));
        // Another unit is asked for at once, and the old answer is dropped.
        cfg.fahrenheit = true;
        assert_eq!(watch.due(Some(&cfg)), (Some((-32.95, 0.0, true)), true));
        let answer = Weather { now: 20.0, sky: weather::Sky::Clear, daylight: true, days: Vec::new() };
        assert_eq!(watch.answered((-32.95, 0.0, false), Some(answer.clone())), None);
        assert_eq!(watch.answered((-32.95, 0.0, true), Some(answer.clone())), Some(answer));
        assert_eq!(watch.due(None), (None, true));
    }
}
