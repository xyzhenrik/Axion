//! City suggestions for the Weather widget: what is typed into the city field is looked up at
//! Open-Meteo's geocoder (https://open-meteo.com/en/docs/geocoding-api: free, no API key) a
//! moment after the last keystroke, and the matches are listed under the field.
//!
//! [`CitySearch`] is the pure state machine (no threads, no clock of its own): the browser
//! feeds it the field's text and the time, runs the [`Job`] it hands back on a thread and
//! passes the answer in. It
//!
//! - waits `home.weather_suggest_debounce_ms` after the last edit before asking,
//! - never asks for fewer than `home.weather_suggest_min_chars` characters,
//! - ignores answers for text that is no longer in the field (stale responses),
//! - remembers the last `home.weather_suggest_cache` answers in memory, and
//! - keeps the highlighted row for the arrow keys.
//!
//! The requests go through the user's network settings like the forecast does
//! ([`super::weather::http_get`]); typed text is sent to open-meteo.com, which Settings says.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use axion_net::AppRoute;

use super::weather::{self, Place};

/// What the list under the field says.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Status {
    /// Nothing typed (or the text was just chosen).
    #[default]
    Idle,
    /// Fewer characters than a search needs.
    TooShort,
    /// Typing: the search starts after the pause.
    Waiting,
    /// The search is under way.
    Searching,
    /// The matches are in `results`.
    Done,
    /// The search found nothing.
    Empty,
    /// The search failed (offline, blocked route, a bad answer): the message to show.
    Error(String),
}

/// A search to run on a thread ([`Job::run`]).
#[derive(Clone, Debug, PartialEq)]
pub struct Job {
    /// The text searched (trimmed; the key of the answer).
    pub query: String,
    pub count: u32,
    /// The UI language's code ("de"): the geocoder names places in it.
    pub language: String,
    pub url: String,
    pub route: AppRoute,
    pub timeout: Duration,
}

impl Job {
    /// Asks the geocoder (blocking).
    pub fn run(&self) -> Result<Vec<Place>, String> {
        let json = weather::http_get(
            &self.url,
            &[
                ("name", self.query.clone()),
                ("count", self.count.to_string()),
                ("language", self.language.clone()),
                ("format", "json".to_owned()),
            ],
            &self.route,
            self.timeout,
        )?;
        Ok(weather::parse_places(&json))
    }
}

/// What a search needs from the settings.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    pub debounce: Duration,
    pub min_chars: usize,
    pub cache: usize,
}

type Answer = Result<Vec<Place>, String>;

/// The search text of a field's text: trimmed, one space between words, lower case (the key of
/// the cache and of "is this answer still wanted").
pub fn normalize(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase()
}

/// The city field's state: its text, the matches under it and the highlighted one.
#[derive(Debug, Default)]
pub struct CitySearch {
    /// The field's text.
    text: String,
    pub results: Vec<Place>,
    pub selected: Option<usize>,
    pub status: Status,
    /// The last edit, while its search has not started.
    edited_at: Option<Instant>,
    /// The text the matches are for.
    shown_for: String,
    /// The query that is under way.
    asked: Option<String>,
    /// The text a choice put into the field: it is not searched again.
    chosen: Option<String>,
    cache: VecDeque<(String, Answer)>,
}

impl CitySearch {
    pub fn text(&self) -> &str {
        &self.text
    }

    /// The field's text changed (the user typed): a search follows after the pause.
    pub fn edit(&mut self, text: &str, now: Instant) {
        if text == self.text {
            return;
        }
        self.text = text.to_owned();
        self.selected = None;
        self.edited_at = Some(now);
        if self.chosen.as_deref() != Some(text) {
            self.chosen = None;
        }
        // The text a choice put there, or nothing, is not searched.
        self.status =
            if self.chosen.is_some() || normalize(text).is_empty() { Status::Idle } else { Status::Waiting };
        if self.status == Status::Idle {
            self.results.clear();
            self.edited_at = None;
        }
    }

    /// Puts `text` into the field without searching for it (the field shows the chosen place,
    /// or the saved one when the page opens).
    pub fn set_quiet(&mut self, text: &str) {
        self.text = text.to_owned();
        self.chosen = Some(text.to_owned());
        self.results.clear();
        self.selected = None;
        self.edited_at = None;
        self.asked = None;
        self.status = Status::Idle;
    }

    /// Whether the search for the current text is still to start, and when (so the caller
    /// looks again then).
    pub fn due_in(&self, now: Instant, limits: &Limits) -> Option<Duration> {
        self.edited_at.map(|t| limits.debounce.saturating_sub(now.saturating_duration_since(t)))
    }

    /// Called every frame the field is shown: starts the search once the pause is over (the
    /// returned job runs on a thread; its answer goes to [`CitySearch::answer`]).
    pub fn tick(&mut self, now: Instant, limits: &Limits, job: impl FnOnce(String) -> Job) -> Option<Job> {
        let edited = self.edited_at?;
        if now.saturating_duration_since(edited) < limits.debounce {
            return None;
        }
        self.edited_at = None;
        let query = normalize(&self.text);
        if query.chars().count() < limits.min_chars.max(1) {
            self.results.clear();
            self.status = if query.is_empty() { Status::Idle } else { Status::TooShort };
            return None;
        }
        if let Some((_, answer)) = self.cache.iter().find(|(k, _)| *k == query) {
            let answer = answer.clone();
            self.apply(&query, answer);
            return None;
        }
        self.asked = Some(query.clone());
        self.status = Status::Searching;
        Some(job(query))
    }

    /// An answer for `query` arrived. It is remembered either way; it is shown only if the field
    /// still holds that text (a slower, older answer must not replace a newer one).
    pub fn answer(&mut self, query: &str, answer: Answer, limits: &Limits) {
        // Failures are not remembered: the next try may work.
        if answer.is_ok() {
            self.cache.retain(|(k, _)| k != query);
            self.cache.push_back((query.to_owned(), answer.clone()));
            while self.cache.len() > limits.cache.max(1) {
                self.cache.pop_front();
            }
        }
        if self.asked.as_deref() == Some(query) {
            self.asked = None;
        }
        // Still waiting for the pause to end for newer text, or for another answer: not this one.
        if normalize(&self.text) == query && self.edited_at.is_none() && self.chosen.is_none() {
            self.apply(query, answer);
        }
    }

    fn apply(&mut self, query: &str, answer: Answer) {
        self.shown_for = query.to_owned();
        self.selected = None;
        match answer {
            Ok(places) if places.is_empty() => {
                self.results.clear();
                self.status = Status::Empty;
            }
            Ok(places) => {
                self.results = places;
                self.status = Status::Done;
            }
            Err(message) => {
                self.results.clear();
                self.status = Status::Error(message);
            }
        }
    }

    /// Up (`-1`) and Down (`1`): the highlight moves, wrapping around; from nothing, Down
    /// takes the first row and Up the last.
    pub fn move_selection(&mut self, delta: i32) {
        let n = self.results.len();
        if n == 0 {
            return;
        }
        self.selected = Some(match (self.selected, delta.signum()) {
            (None, d) if d < 0 => n - 1,
            (None, _) => 0,
            (Some(i), d) if d < 0 => (i + n - 1) % n,
            (Some(i), _) => (i + 1) % n,
        });
    }

    /// Return: the highlighted match, or the first when none is highlighted (what the user
    /// most likely meant). `None`: nothing to choose.
    pub fn pick(&self) -> Option<Place> {
        self.results.get(self.selected.unwrap_or(0)).cloned()
    }

    /// A match was chosen: the field shows its label and the list closes.
    pub fn choose(&mut self, place: &Place) {
        let label = place.label();
        self.set_quiet(&label);
    }

    /// Esc: the list closes (the typed text stays).
    pub fn close(&mut self) {
        self.results.clear();
        self.selected = None;
        self.edited_at = None;
        self.status = Status::Idle;
        self.chosen = Some(self.text.clone());
    }

    /// Whether the list under the field has anything to say.
    pub fn is_open(&self) -> bool {
        self.status != Status::Idle
    }
}

/// The field's search together with the channel the search threads answer on.
pub struct CityField {
    pub search: CitySearch,
    tx: std::sync::mpsc::Sender<(String, Answer)>,
    rx: std::sync::mpsc::Receiver<(String, Answer)>,
    /// The config's city the field shows (a different one in the config puts it in the field).
    pub synced: Option<String>,
    /// What the views were last given.
    pub shown: CityView,
}

impl Default for CityField {
    fn default() -> Self {
        let (tx, rx) = std::sync::mpsc::channel();
        Self { search: CitySearch::default(), tx, rx, synced: None, shown: CityView::default() }
    }
}

impl CityField {
    /// Takes the answers that arrived.
    pub fn poll(&mut self, limits: &Limits) {
        while let Ok((query, answer)) = self.rx.try_recv() {
            self.search.answer(&query, answer, limits);
        }
    }

    /// Runs `job` on a thread; its answer arrives at [`CityField::poll`].
    pub fn spawn(&self, job: Job) {
        let tx = self.tx.clone();
        crate::downloads::spawn("city-search", move || {
            let answer = job.run();
            let _ = tx.send((job.query, answer));
        });
    }
}

/// One suggestion as the list shows it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CityRow {
    /// The place's name.
    pub title: String,
    /// Its region and country.
    pub detail: String,
}

/// What the city field and the list under it show (the views only read this).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CityView {
    pub text: String,
    pub rows: Vec<CityRow>,
    pub selected: Option<usize>,
    /// A short line instead of (or under) the rows: "No matching city found.", an error.
    pub message: Option<String>,
    /// A search is waiting or under way.
    pub searching: bool,
}

impl CitySearch {
    /// What the views show.
    pub fn view(&self) -> CityView {
        use axion_i18n::tr;
        let rows = self
            .results
            .iter()
            .map(|p| CityRow {
                title: p.name.clone(),
                detail: [p.region.as_str(), p.country.as_str()]
                    .into_iter()
                    .filter(|s| !s.is_empty() && *s != p.name)
                    .collect::<Vec<_>>()
                    .join(", "),
            })
            .collect();
        let message = match &self.status {
            Status::Idle | Status::Done | Status::Waiting | Status::Searching => None,
            Status::TooShort => Some(tr("Keep typing to search.").to_owned()),
            Status::Empty => Some(tr("No matching city found.").to_owned()),
            Status::Error(m) => Some(m.clone()),
        };
        CityView {
            text: self.text.clone(),
            rows,
            selected: self.selected,
            message,
            searching: matches!(self.status, Status::Waiting | Status::Searching),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const KREF: &str = include_str!("../../tests/fixtures/geocoding_kref.json");

    fn limits() -> Limits {
        Limits { debounce: Duration::from_millis(250), min_chars: 2, cache: 2 }
    }

    fn job(query: String) -> Job {
        Job {
            query,
            count: 8,
            language: "en".into(),
            url: "http://127.0.0.1:9/".into(),
            route: AppRoute::Direct,
            timeout: Duration::from_secs(1),
        }
    }

    fn places() -> Vec<Place> {
        weather::parse_places(KREF)
    }

    #[test]
    fn the_geocoder_answer_lists_places_with_region_and_country() {
        let p = places();
        assert_eq!(p.len(), 3);
        assert_eq!(p[0].label(), "Krefeld, North Rhine-Westphalia, Germany");
        assert_eq!(p[0].timezone, "Europe/Berlin");
        assert!((p[0].latitude - 51.33).abs() < 1e-9 && (p[0].longitude - 6.5623).abs() < 1e-9);
        assert_eq!(p[0].population, 227_417);
        // The region is left out when it repeats the name, the country when unknown.
        assert_eq!(p[1].label(), "Krefeld, Missouri, United States");
        assert_eq!(p[2].label(), "Krefeld");
        assert_eq!(p[2].population, 0);
        // Not answers.
        assert!(weather::parse_places("{}").is_empty());
        assert!(weather::parse_places("nope").is_empty());
        assert!(weather::parse_places(r#"{"results":[{"name":"x"}]}"#).is_empty(), "no coordinates");
    }

    #[test]
    fn a_search_starts_only_after_the_pause_and_two_characters() {
        let t0 = Instant::now();
        let mut s = CitySearch::default();
        s.edit("k", t0);
        assert_eq!(s.status, Status::Waiting);
        assert!(s.tick(t0 + Duration::from_millis(100), &limits(), job).is_none(), "still typing");
        assert!(s.tick(t0 + Duration::from_millis(250), &limits(), job).is_none(), "one character");
        assert_eq!(s.status, Status::TooShort);
        s.edit("kr", t0 + Duration::from_millis(300));
        assert!(s.tick(t0 + Duration::from_millis(400), &limits(), job).is_none());
        let j = s.tick(t0 + Duration::from_millis(550), &limits(), job).expect("the pause is over");
        assert_eq!(j.query, "kr");
        assert_eq!(s.status, Status::Searching);
        // Every keystroke moves the pause.
        s.edit("kre", t0 + Duration::from_millis(600));
        s.edit("kref", t0 + Duration::from_millis(800));
        assert!(s.tick(t0 + Duration::from_millis(900), &limits(), job).is_none());
        assert_eq!(s.due_in(t0 + Duration::from_millis(900), &limits()), Some(Duration::from_millis(150)));
        assert_eq!(s.tick(t0 + Duration::from_millis(1050), &limits(), job).unwrap().query, "kref");
        // Spaces and case do not matter.
        assert_eq!(normalize("  KRE   Feld "), "kre feld");
    }

    #[test]
    fn a_stale_answer_never_replaces_a_newer_one() {
        let t0 = Instant::now();
        let l = limits();
        let mut s = CitySearch::default();
        s.edit("kr", t0);
        let first = s.tick(t0 + l.debounce, &l, job).unwrap();
        s.edit("kref", t0 + Duration::from_millis(300));
        let second = s.tick(t0 + Duration::from_millis(600), &l, job).unwrap();
        // The newer answer arrives first, the older one afterwards.
        s.answer(&second.query, Ok(places()), &l);
        assert_eq!((s.status.clone(), s.results.len()), (Status::Done, 3));
        s.answer(&first.query, Ok(vec![]), &l);
        assert_eq!((s.status.clone(), s.results.len()), (Status::Done, 3), "ignored");
        // An answer that comes while the user types again is not shown either.
        s.edit("krefe", t0 + Duration::from_millis(900));
        s.answer("kref", Ok(vec![]), &l);
        assert_eq!(s.status, Status::Waiting);
    }

    #[test]
    fn answers_are_cached_and_failures_are_not() {
        let t0 = Instant::now();
        let l = limits();
        let mut s = CitySearch::default();
        s.edit("kref", t0);
        let j = s.tick(t0 + l.debounce, &l, job).unwrap();
        s.answer(&j.query, Ok(places()), &l);
        // The same text again (any case) is served from memory: no job.
        s.edit("KREF", t0 + Duration::from_secs(5));
        assert!(s.tick(t0 + Duration::from_secs(6), &l, job).is_none());
        assert_eq!((s.status.clone(), s.results.len()), (Status::Done, 3));
        // An error is shown but asked again next time.
        s.edit("xyz", t0 + Duration::from_secs(7));
        let j = s.tick(t0 + Duration::from_secs(8), &l, job).unwrap();
        s.answer(&j.query, Err("Can't reach the weather service.".into()), &l);
        assert_eq!(s.status, Status::Error("Can't reach the weather service.".into()));
        s.edit("xyzz", t0 + Duration::from_secs(9));
        s.edit("xyz", t0 + Duration::from_secs(10));
        assert!(s.tick(t0 + Duration::from_secs(11), &l, job).is_some(), "retried");
        // The cache holds at most `limits.cache` answers: the oldest goes.
        let mut s = CitySearch::default();
        for (i, q) in ["aa", "bb", "cc"].into_iter().enumerate() {
            s.answer(q, Ok(places()), &l);
            assert!(s.cache.len() <= 2, "{i}");
        }
        assert!(s.cache.iter().all(|(k, _)| k != "aa"));
    }

    #[test]
    fn nothing_found_and_cleared_text_have_their_states() {
        let t0 = Instant::now();
        let l = limits();
        let mut s = CitySearch::default();
        s.edit("qqqq", t0);
        let j = s.tick(t0 + l.debounce, &l, job).unwrap();
        s.answer(&j.query, Ok(vec![]), &l);
        assert_eq!(s.status, Status::Empty);
        s.edit("", t0 + Duration::from_secs(1));
        assert_eq!(s.status, Status::Idle);
        assert!(!s.is_open());
    }

    #[test]
    fn the_arrow_keys_move_the_highlight_and_return_picks() {
        let t0 = Instant::now();
        let l = limits();
        let mut s = CitySearch::default();
        assert_eq!(s.pick(), None);
        s.move_selection(1);
        assert_eq!(s.selected, None, "nothing to move over");
        s.edit("kref", t0);
        let j = s.tick(t0 + l.debounce, &l, job).unwrap();
        s.answer(&j.query, Ok(places()), &l);
        s.move_selection(1);
        assert_eq!(s.selected, Some(0));
        s.move_selection(1);
        s.move_selection(1);
        s.move_selection(1);
        assert_eq!(s.selected, Some(0), "wraps around");
        s.move_selection(-1);
        assert_eq!(s.selected, Some(2));
        assert_eq!(s.pick().unwrap().label(), "Krefeld");
        // With no highlight Return takes the first match.
        s.selected = None;
        assert_eq!(s.pick().unwrap().label(), "Krefeld, North Rhine-Westphalia, Germany");
        // Choosing puts the label in the field and closes the list without searching again.
        let p = s.pick().unwrap();
        s.choose(&p);
        assert_eq!(s.text(), "Krefeld, North Rhine-Westphalia, Germany");
        assert!(!s.is_open());
        assert!(s.tick(t0 + Duration::from_secs(9), &l, job).is_none());
        // Typing on does search again.
        s.edit("Krefeld, North Rhine-Westphalia, German", t0 + Duration::from_secs(10));
        assert_eq!(s.status, Status::Waiting);
        // Esc closes the list and keeps the text.
        s.close();
        assert_eq!((s.is_open(), s.text()), (false, "Krefeld, North Rhine-Westphalia, German"));
    }

    #[test]
    fn a_blocked_route_sends_nothing_and_says_so() {
        let j = Job { route: AppRoute::Blocked("down".into()), ..job("kref".into()) };
        assert_eq!(j.run(), Err(axion_i18n::tr("Weather unavailable").to_owned()));
    }

    #[test]
    fn an_unreachable_service_is_an_error_not_a_hang() {
        // Nothing listens on port 9: the connection is refused at once.
        let j = job("kref".into());
        assert_eq!(j.run(), Err(axion_i18n::tr("Can't reach the weather service.").to_owned()));
    }
}
