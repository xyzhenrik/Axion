//! The start page's Weather widget: a city typed in Settings is looked up by name and its
//! forecast fetched from Open-Meteo (https://open-meteo.com: free, no API key, no location
//! services), then kept for `home.weather_cache_minutes`.
//!
//! Nothing is requested unless the widget is on, a city is set and the page is not private
//! ([`wants_fetch`]). Temperatures are kept in degrees Celsius and converted when shown.

use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};

use axion_config::WeatherUnits;
use serde_json::Value;

/// What the sky looks like (the icon and the words), from a WMO weather code.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Clear,
    PartlyCloudy,
    Cloudy,
    Fog,
    Rain,
    Snow,
    Storm,
}

impl Kind {
    /// The WMO weather interpretation code Open-Meteo reports.
    pub fn from_wmo(code: i64) -> Self {
        match code {
            0 | 1 => Kind::Clear,
            2 => Kind::PartlyCloudy,
            3 => Kind::Cloudy,
            45 | 48 => Kind::Fog,
            51..=67 | 80..=82 => Kind::Rain,
            71..=77 | 85 | 86 => Kind::Snow,
            95..=99 => Kind::Storm,
            _ => Kind::Cloudy,
        }
    }

    pub fn name(self) -> &'static str {
        use axion_i18n::tr;
        match self {
            Kind::Clear => tr("Clear sky"),
            Kind::PartlyCloudy => tr("Partly cloudy"),
            Kind::Cloudy => tr("Cloudy"),
            Kind::Fog => tr("Fog"),
            Kind::Rain => tr("Rain"),
            Kind::Snow => tr("Snow"),
            Kind::Storm => tr("Thunderstorm"),
        }
    }
}

/// One day of the mini forecast (degrees Celsius).
#[derive(Clone, Debug, PartialEq)]
pub struct Day {
    /// `2026-12-14`.
    pub date: String,
    pub min: f32,
    pub max: f32,
    pub kind: Kind,
}

/// The weather of one place (degrees Celsius).
#[derive(Clone, Debug, PartialEq)]
pub struct Forecast {
    /// The place as the geocoder names it ("Berlin, Germany").
    pub place: String,
    pub now: f32,
    pub kind: Kind,
    /// The days after today.
    pub days: Vec<Day>,
}

/// A temperature in the units, rounded ("12", "54").
pub fn temperature(celsius: f32, units: WeatherUnits) -> i32 {
    let v = match units {
        WeatherUnits::Celsius => celsius,
        WeatherUnits::Fahrenheit => celsius * 9.0 / 5.0 + 32.0,
    };
    v.round() as i32
}

/// "12°" / "54°".
pub fn degrees(celsius: f32, units: WeatherUnits) -> String {
    format!("{}°", temperature(celsius, units))
}

// ---- parsing ----

/// A place found by name.
#[derive(Clone, Debug, PartialEq)]
pub struct Place {
    pub name: String,
    pub latitude: f64,
    pub longitude: f64,
}

/// The first place of a geocoding answer (`None`: nothing found or not an answer).
pub fn parse_place(json: &str) -> Option<Place> {
    let reply: Value = serde_json::from_str(json).ok()?;
    let p = reply.get("results")?.as_array()?.first()?;
    let name = p.get("name")?.as_str()?;
    let country = p.get("country").and_then(Value::as_str).unwrap_or_default();
    Some(Place {
        name: if country.is_empty() { name.to_owned() } else { format!("{name}, {country}") },
        latitude: p.get("latitude")?.as_f64()?,
        longitude: p.get("longitude")?.as_f64()?,
    })
}

/// A list of numbers in `daily` (`null` entries make the answer unusable).
fn numbers(daily: &Value, key: &str) -> Option<Vec<f64>> {
    daily.get(key)?.as_array()?.iter().map(Value::as_f64).collect()
}

/// The forecast of an Open-Meteo answer for `place`; `days` days after today at most. `None`
/// when the answer is not one (missing fields, uneven lists).
pub fn parse_forecast(json: &str, place: &str, days: usize) -> Option<Forecast> {
    let reply: Value = serde_json::from_str(json).ok()?;
    let current = reply.get("current")?;
    let now = current.get("temperature_2m")?.as_f64()? as f32;
    let code = current.get("weather_code")?.as_i64()?;
    let daily = reply.get("daily")?;
    let time: Vec<&str> = daily.get("time")?.as_array()?.iter().filter_map(Value::as_str).collect();
    let codes = numbers(daily, "weather_code")?;
    let max = numbers(daily, "temperature_2m_max")?;
    let min = numbers(daily, "temperature_2m_min")?;
    let n = time.len();
    if codes.len() != n || max.len() != n || min.len() != n {
        return None;
    }
    let days = (1..n)
        .take(days)
        .map(|i| Day {
            date: time[i].to_owned(),
            min: min[i] as f32,
            max: max[i] as f32,
            kind: Kind::from_wmo(codes[i] as i64),
        })
        .collect();
    Some(Forecast { place: place.to_owned(), now, kind: Kind::from_wmo(code), days })
}

// ---- fetching ----

/// What a fetch needs.
#[derive(Clone, Debug, PartialEq)]
pub struct Request {
    pub city: String,
    pub days: u32,
    pub geocoding_url: String,
    pub forecast_url: String,
    pub timeout: Duration,
}

fn agent(timeout: Duration) -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_global(Some(timeout))
        .user_agent(concat!("Axion/", env!("CARGO_PKG_VERSION")))
        .build()
        .into()
}

/// Looks the city up and fetches its forecast (blocking: run it on a thread).
pub fn fetch(request: &Request) -> Result<Forecast, String> {
    let agent = agent(request.timeout);
    let geo = agent
        .get(&request.geocoding_url)
        .query("name", request.city.as_str())
        .query("count", "1")
        .query("format", "json")
        .call()
        .map_err(|e| e.to_string())?
        .body_mut()
        .read_to_string()
        .map_err(|e| e.to_string())?;
    let place = parse_place(&geo).ok_or_else(|| axion_i18n::tr("City not found.").to_owned())?;
    let json = agent
        .get(&request.forecast_url)
        .query("latitude", place.latitude.to_string())
        .query("longitude", place.longitude.to_string())
        .query("current", "temperature_2m,weather_code")
        .query("daily", "weather_code,temperature_2m_max,temperature_2m_min")
        .query("timezone", "auto")
        .query("forecast_days", (request.days + 1).to_string())
        .call()
        .map_err(|e| e.to_string())?
        .body_mut()
        .read_to_string()
        .map_err(|e| e.to_string())?;
    parse_forecast(&json, &place.name, request.days as usize)
        .ok_or_else(|| axion_i18n::tr("The weather service sent something unexpected.").to_owned())
}

/// Whether anything may be requested at all: the widget is on, a city is set, and the page is
/// not private (private pages never reach out for their own sake).
pub fn wants_fetch(enabled: bool, private: bool, city: &str) -> bool {
    enabled && !private && !city.trim().is_empty()
}

/// What the widget shows.
#[derive(Clone, Debug, PartialEq)]
pub enum View {
    /// Nothing to show (off, private, or no city yet: the card says to set one).
    NeedsCity,
    Loading,
    Ready(Forecast),
    Error(String),
}

struct Cached {
    request: Request,
    at: Instant,
    result: Result<Forecast, String>,
}

/// The widget's state: the last answer, and the fetch under way.
pub struct Weather {
    cached: Option<Cached>,
    pending: Option<Request>,
    tx: Sender<(Request, Result<Forecast, String>)>,
    rx: Receiver<(Request, Result<Forecast, String>)>,
}

impl Default for Weather {
    fn default() -> Self {
        let (tx, rx) = channel();
        Self { cached: None, pending: None, tx, rx }
    }
}

impl Weather {
    /// Takes an answer that arrived.
    fn poll(&mut self) {
        while let Ok((request, result)) = self.rx.try_recv() {
            if self.pending.as_ref() == Some(&request) {
                self.pending = None;
            }
            self.cached = Some(Cached { request, at: Instant::now(), result });
        }
    }

    /// Called every frame the page shows: starts a fetch when the answer is missing or older
    /// than `ttl` (a failure is retried after the same time), and says what to show. `request`
    /// is `None` while nothing may be requested (see [`wants_fetch`]).
    pub fn update(&mut self, request: Option<Request>, ttl: Duration) -> View {
        self.poll();
        let Some(request) = request else { return View::NeedsCity };
        let fresh = self.cached.as_ref().is_some_and(|c| c.request == request && c.at.elapsed() < ttl);
        if !fresh && self.pending.as_ref() != Some(&request) {
            self.pending = Some(request.clone());
            let tx = self.tx.clone();
            let job = request.clone();
            crate::downloads::spawn("start-weather", move || {
                let result = fetch(&job);
                let _ = tx.send((job, result));
            });
        }
        match &self.cached {
            Some(c) if c.request == request => match &c.result {
                Ok(forecast) => View::Ready(forecast.clone()),
                Err(_) if self.pending.is_some() => View::Loading,
                Err(e) => View::Error(e.clone()),
            },
            _ => View::Loading,
        }
    }

    /// Shows `result` for `request` as if it had been fetched (capture aid and tests).
    #[cfg(test)]
    pub fn seed(&mut self, request: Request, result: Result<Forecast, String>) {
        self.cached = Some(Cached { request, at: Instant::now(), result });
    }

    /// Whether a fetch is under way.
    #[cfg(test)]
    pub fn fetching(&self) -> bool {
        self.pending.is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const GEO: &str = r#"{"results":[{"id":2950159,"name":"Berlin","latitude":52.52437,"longitude":13.41053,"country":"Germany","admin1":"Berlin"},{"name":"Berlin","latitude":44.4,"longitude":-71.2,"country":"United States"}],"generationtime_ms":0.7}"#;
    const FORECAST: &str = r#"{
        "latitude":52.52,"longitude":13.41,"timezone":"Europe/Berlin",
        "current":{"time":"2026-12-13T14:00","interval":900,"temperature_2m":3.4,"weather_code":61},
        "daily":{"time":["2026-12-13","2026-12-14","2026-12-15","2026-12-16"],
                 "weather_code":[61,3,71,0],
                 "temperature_2m_max":[4.1,5.0,-0.4,8.6],
                 "temperature_2m_min":[1.0,2.2,-3.1,0.5]}
    }"#;

    #[test]
    fn the_geocoder_answer_gives_the_first_place() {
        let p = parse_place(GEO).unwrap();
        assert_eq!(p.name, "Berlin, Germany");
        assert!((p.latitude - 52.52437).abs() < 1e-9 && (p.longitude - 13.41053).abs() < 1e-9);
        assert_eq!(parse_place(r#"{"generationtime_ms":0.2}"#), None);
        assert_eq!(parse_place(r#"{"results":[]}"#), None);
        assert_eq!(parse_place("not json"), None);
    }

    #[test]
    fn the_forecast_reads_now_and_the_days_after_today() {
        let f = parse_forecast(FORECAST, "Berlin, Germany", 3).unwrap();
        assert_eq!(f.place, "Berlin, Germany");
        assert_eq!((f.now, f.kind), (3.4, Kind::Rain));
        assert_eq!(f.days.len(), 3);
        assert_eq!(f.days[0], Day { date: "2026-12-14".into(), min: 2.2, max: 5.0, kind: Kind::Cloudy });
        assert_eq!(f.days[1].kind, Kind::Snow);
        assert_eq!(f.days[2].kind, Kind::Clear);
        // Fewer days are asked for.
        assert_eq!(parse_forecast(FORECAST, "x", 1).unwrap().days.len(), 1);
    }

    #[test]
    fn broken_answers_are_refused() {
        assert_eq!(parse_forecast("{}", "x", 3), None);
        let uneven = FORECAST.replace("[61,3,71,0]", "[61,3]");
        assert_eq!(parse_forecast(&uneven, "x", 3), None);
        assert_eq!(parse_forecast("[", "x", 3), None);
    }

    #[test]
    fn units_convert_and_round() {
        assert_eq!(temperature(3.4, WeatherUnits::Celsius), 3);
        assert_eq!(temperature(3.5, WeatherUnits::Celsius), 4);
        assert_eq!(temperature(0.0, WeatherUnits::Fahrenheit), 32);
        assert_eq!(temperature(100.0, WeatherUnits::Fahrenheit), 212);
        assert_eq!(temperature(-40.0, WeatherUnits::Fahrenheit), -40);
        assert_eq!(temperature(20.0, WeatherUnits::Fahrenheit), 68);
        assert_eq!(degrees(-0.4, WeatherUnits::Celsius), "0°");
        assert_eq!(degrees(21.0, WeatherUnits::Fahrenheit), "70°");
    }

    #[test]
    fn weather_codes_map_to_kinds() {
        for (code, kind) in [
            (0, Kind::Clear),
            (2, Kind::PartlyCloudy),
            (3, Kind::Cloudy),
            (45, Kind::Fog),
            (53, Kind::Rain),
            (81, Kind::Rain),
            (73, Kind::Snow),
            (86, Kind::Snow),
            (96, Kind::Storm),
            (1234, Kind::Cloudy),
        ] {
            assert_eq!(Kind::from_wmo(code), kind, "{code}");
        }
    }

    #[test]
    fn nothing_is_requested_unless_on_and_not_private() {
        assert!(wants_fetch(true, false, "Berlin"));
        assert!(!wants_fetch(false, false, "Berlin"));
        assert!(!wants_fetch(true, true, "Berlin"), "private pages never fetch");
        assert!(!wants_fetch(true, false, "  "));
        assert!(!wants_fetch(true, false, ""));
    }

    fn request(city: &str) -> Request {
        Request {
            city: city.into(),
            days: 3,
            // Nothing listens here: a fetch that starts fails at once.
            geocoding_url: "http://127.0.0.1:9/geo".into(),
            forecast_url: "http://127.0.0.1:9/forecast".into(),
            timeout: Duration::from_secs(2),
        }
    }

    #[test]
    fn without_a_request_no_thread_starts() {
        let mut w = Weather::default();
        assert_eq!(w.update(None, Duration::from_secs(60)), View::NeedsCity);
        assert!(!w.fetching());
    }

    #[test]
    fn a_fresh_answer_is_shown_without_fetching_and_a_stale_one_fetches_again() {
        let mut w = Weather::default();
        let f = parse_forecast(FORECAST, "Berlin, Germany", 3).unwrap();
        w.seed(request("Berlin"), Ok(f.clone()));
        assert_eq!(w.update(Some(request("Berlin")), Duration::from_secs(1800)), View::Ready(f));
        assert!(!w.fetching(), "the cache serves it");
        // Another city: nothing cached for it, a fetch starts.
        assert_eq!(w.update(Some(request("Paris")), Duration::from_secs(1800)), View::Loading);
        assert!(w.fetching());
        // A zero lifetime makes every answer stale.
        let mut w = Weather::default();
        w.seed(request("Berlin"), Err("x".into()));
        let _ = w.update(Some(request("Berlin")), Duration::ZERO);
        assert!(w.fetching());
    }
}
