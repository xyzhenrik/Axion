//! The Weather city field's side of the browser: the start page's gear panel and Settings both
//! show the same field ([`crate::city_picker`]); what is typed, the searching (debounced, in
//! [`crate::home::city`]), the keys (Up/Down move the highlight, Return chooses, Esc closes the
//! list) and the choice live here.
//!
//! Choosing a suggestion stores its name, coordinates and time zone in `home.weather_*` and the
//! forecast is fetched at once (the widget's request changes, see `start_widgets.rs`).

use std::time::{Duration, Instant};

use super::*;
use crate::home::city::{Job, Limits};
use crate::home::weather::Place;
use crate::settings::Outcome;

impl Browser {
    fn city_limits(&self) -> Limits {
        let h = &self.config.home;
        Limits {
            debounce: Duration::from_millis(u64::from(h.weather_suggest_debounce_ms)),
            min_chars: h.weather_suggest_min_chars as usize,
            cache: h.weather_suggest_cache as usize,
        }
    }

    /// Every frame: the city in the config shows in the field, answers are taken, a search
    /// starts once the typing paused, and the views get what changed.
    pub(super) fn update_city(&mut self) {
        let limits = self.city_limits();
        let now = Instant::now();
        let home = &self.config.home;
        let (url, timeout, count) = (
            home.weather_geocoding_url.clone(),
            Duration::from_secs(u64::from(home.weather_timeout_seconds.max(1))),
            home.weather_suggest_count.clamp(1, 20),
        );
        let route = match axion_net::host_of_url(&url) {
            Some(host) => self.net.borrow().manager.app_route(&host),
            None => axion_net::AppRoute::Blocked(format!("{url} has no host")),
        };
        let field = &mut self.start_ui.widgets.city;
        if field.synced.as_deref() != Some(home.weather_city.as_str()) {
            field.synced = Some(home.weather_city.clone());
            field.search.set_quiet(&home.weather_city);
        }
        field.poll(&limits);
        let language = axion_i18n::language().tag().split('-').next().unwrap_or("en").to_owned();
        let job =
            field.search.tick(now, &limits, |query| Job { query, count, language, url, route, timeout });
        if let Some(job) = job {
            field.spawn(job);
        }
        let wait = field.search.due_in(now, &limits).is_some() || field.search.view().searching;
        let view = field.search.view();
        if view != field.shown {
            field.shown = view.clone();
            self.settings.set_city(view);
            self.kit.invalidate();
        }
        if wait {
            // The pause ends, or the answer arrives on a thread: look again soon.
            self.request_redraw();
        }
    }

    /// The field's text (as the view edited it). Returns whether it changed.
    pub(super) fn city_edited(&mut self, text: &str) -> bool {
        let field = &mut self.start_ui.widgets.city;
        if field.search.text() == text {
            return false;
        }
        field.search.edit(text, Instant::now());
        true
    }

    /// A suggestion was clicked.
    pub(super) fn city_pick(&mut self, index: usize) {
        let Some(place) = self.start_ui.widgets.city.search.results.get(index).cloned() else { return };
        self.choose_city(&place);
    }

    /// Return in the field: the highlighted suggestion, or the first.
    pub(super) fn city_submit(&mut self) {
        if let Some(place) = self.start_ui.widgets.city.search.pick() {
            self.choose_city(&place);
        }
    }

    /// Stores the place and shows its weather.
    fn choose_city(&mut self, place: &Place) {
        let label = place.label();
        let home = &mut self.config.home;
        home.show_weather = true;
        home.weather_city.clone_from(&label);
        home.weather_latitude = Some(place.latitude);
        home.weather_longitude = Some(place.longitude);
        home.weather_timezone.clone_from(&place.timezone);
        let field = &mut self.start_ui.widgets.city;
        field.synced = Some(label);
        field.search.choose(place);
        self.settings_outcome(Outcome::Changed);
        self.kit.invalidate();
    }

    /// Up, Down and Esc while the keyboard is in a city field (a key its text field passed on).
    /// Returns whether it took the key.
    pub(super) fn city_key(&mut self, chord: &axion_config::Chord) -> bool {
        let ui = self.kit.ui_ref();
        let in_field =
            ui.focused().and_then(|k| ui.key_path(k)).is_some_and(|p| p.ends_with(crate::city_picker::FIELD));
        if !in_field || chord.modifiers != Default::default() {
            return false;
        }
        let axion_config::Key::Named(name) = &chord.key else { return false };
        let search = &mut self.start_ui.widgets.city.search;
        match name.as_str() {
            "Up" | "Down" if !search.results.is_empty() => {
                search.move_selection(if name == "Up" { -1 } else { 1 });
            }
            "Escape" if search.is_open() => search.close(),
            _ => return false,
        }
        let view = search.view();
        let field = &mut self.start_ui.widgets.city;
        field.shown = view.clone();
        self.settings.set_city(view);
        self.kit.invalidate();
        true
    }

    /// Capture aids for the weather (`--open=start-weather:TOKEN[:TOKEN…]`, only with a throwaway
    /// profile). Tokens: `ready`, `long` (a long place name), `loading`, `error`, `blocked`,
    /// `needs-city` (the state of the pill and its card), `open` (the card stays open), `settings` (Settings > Start Page opens),
    /// `top-left`, `top-right`, `bottom-left`, `bottom-right` (the corner), and
    /// `suggest=TEXT` (the gear panel opens with TEXT in the city field and a canned geocoder
    /// answer; with `empty` no match, with `offline` the offline message, with `net` the real
    /// geocoder is asked).
    pub(super) fn weather_aid(&mut self, aid: &str) -> bool {
        use crate::home::weather::{Day, Forecast, Kind, View};
        use axion_config::WeatherPosition;
        let home = &mut self.config.home;
        home.show_weather = true;
        if home.weather_city.is_empty() {
            home.weather_city = "Berlin, Germany".into();
        }
        let tokens: Vec<&str> = aid.split(':').collect();
        let has = |t: &str| tokens.contains(&t);
        for token in &tokens {
            let view = match *token {
                "ready" | "long" => {
                    let day = |date: &str, kind, min, max| Day { date: date.into(), min, max, kind };
                    let place = if *token == "long" {
                        "Sankt Andreasberg im Harz, Lower Saxony, Germany"
                    } else {
                        "Berlin, Germany"
                    };
                    Some(View::Ready(Forecast {
                        place: place.into(),
                        now: 4.2,
                        feels: 2.1,
                        low: -1.0,
                        high: 5.0,
                        kind: Kind::PartlyCloudy,
                        days: vec![
                            day("2026-12-14", Kind::Rain, 1.0, 5.0),
                            day("2026-12-15", Kind::Snow, -2.0, 1.0),
                            day("2026-12-16", Kind::Clear, -3.0, 4.0),
                            day("2026-12-17", Kind::Fog, -1.0, 3.0),
                            day("2026-12-18", Kind::Cloudy, 0.0, 6.0),
                        ],
                    }))
                }
                "loading" => Some(View::Loading),
                "error" => Some(View::Error(axion_i18n::tr("Can't reach the weather service.").to_owned())),
                "blocked" => Some(View::Error(axion_i18n::tr("Weather unavailable").to_owned())),
                "needs-city" => Some(View::NeedsCity),
                _ => None,
            };
            if let Some(view) = view {
                self.start_ui.widgets.force(view);
            }
            let position = match *token {
                "top-right" => Some(WeatherPosition::TopRight),
                "top-left" => Some(WeatherPosition::TopLeft),
                "bottom-left" => Some(WeatherPosition::BottomLeft),
                "bottom-right" => Some(WeatherPosition::BottomRight),
                _ => None,
            };
            if let Some(position) = position {
                self.config.home.weather_position = position;
            }
        }
        if has("open") {
            self.start_ui.weather_pinned = true;
        }
        // The same field in Settings > Start Page.
        if has("settings") {
            self.settings.select_page(crate::settings::schema::PaneId::StartPage, None);
            self.open_settings();
        }
        if let Some(text) = tokens.iter().find_map(|t| t.strip_prefix("suggest=")) {
            let limits = self.city_limits();
            self.start_ui.panel = !has("settings");
            let field = &mut self.start_ui.widgets.city;
            field.synced = Some(self.config.home.weather_city.clone());
            let long_ago = Instant::now().checked_sub(Duration::from_secs(10)).unwrap_or_else(Instant::now);
            field.search.edit(text, long_ago);
            if !has("net") {
                let job = |query: String| Job {
                    query,
                    count: 8,
                    language: "en".into(),
                    url: String::new(),
                    route: axion_net::AppRoute::Direct,
                    timeout: Duration::from_secs(1),
                };
                if let Some(job) = field.search.tick(Instant::now(), &limits, job) {
                    let answer = if has("empty") {
                        Ok(Vec::new())
                    } else if has("offline") {
                        Err(axion_i18n::tr("Can't reach the weather service.").to_owned())
                    } else {
                        Ok(crate::home::weather::parse_places(include_str!(
                            "../../tests/fixtures/geocoding_kref.json"
                        )))
                    };
                    field.search.answer(&job.query, answer, &limits);
                }
            }
            let view = field.search.view();
            field.shown = view.clone();
            self.settings.set_city(view);
        }
        self.start_ui.stale = true;
        true
    }
}
