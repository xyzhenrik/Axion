//! The browser's side of the start page's widgets and background rotation: the note (loaded
//! from the store, saved a moment after the last keystroke), the weather (fetched only while the
//! widget is on, the page is not private and a city is set), and the clock and tab number the
//! background rotation picks by.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use super::screens::start_widgets::NoteEdit;
use super::*;
use crate::home::weather::{self, Weather};

/// The one note the Notes card keeps.
const NOTE_ID: i64 = 1;

#[derive(Default)]
pub(super) struct Widgets {
    pub note: NoteEdit,
    /// The store was read for the note since the page was last shown.
    loaded: bool,
    /// The note changed this long ago and is not saved yet.
    dirty_since: Option<Instant>,
    weather: Weather,
    /// The city field (the gear panel's and Settings'): see `browser/city.rs`.
    pub city: crate::home::city::CityField,
    pub weather_view: Option<weather::View>,
    /// The number of each start tab (the order they were first shown in).
    slots: HashMap<ViewId, u64>,
    next_slot: u64,
    /// Capture aid (`start-widgets`): a forecast shown instead of fetching one.
    seeded: Option<weather::Forecast>,
    /// Capture aid (`weather-state:…`): a state shown instead of the real one.
    forced: Option<weather::View>,
}

impl Widgets {
    /// The page is shown again: the note is read anew (unless edits wait to be saved).
    pub fn reopen(&mut self) {
        if self.dirty_since.is_none() {
            self.loaded = false;
        }
    }

    /// A note edit came back from the view. Returns whether it changed anything.
    pub fn edited(&mut self, note: &NoteEdit) -> bool {
        if self.note.title == note.title && self.note.lines == note.lines {
            return false;
        }
        self.note.title.clone_from(&note.title);
        self.note.lines.clone_from(&note.lines);
        self.dirty_since = Some(Instant::now());
        true
    }

    /// Return in a line of the note.
    pub fn note_enter(&mut self, i: usize, max: usize) {
        self.note.enter(i, max);
        self.dirty_since = Some(Instant::now());
    }

    /// The note's Clear: everything goes.
    pub fn note_clear(&mut self) {
        self.note = NoteEdit::from_text("", "");
        self.note.focus = Some(0);
        self.dirty_since = Some(Instant::now());
    }

    /// Capture aid: shows `forecast` as the weather and reads the note again.
    pub fn seed(&mut self, forecast: weather::Forecast) {
        self.seeded = Some(forecast);
        self.loaded = false;
    }

    /// Capture aid: shows `view` whatever the weather is doing.
    pub fn force(&mut self, view: weather::View) {
        self.forced = Some(view);
    }

    /// The number of `view`'s start page among the tabs (for rotation per new tab).
    fn slot(&mut self, view: ViewId) -> u64 {
        let next = &mut self.next_slot;
        *self.slots.entry(view).or_insert_with(|| {
            let n = *next;
            *next += 1;
            n
        })
    }
}

/// The time as seconds since the epoch in the user's time zone.
fn local_seconds() -> i64 {
    let now = jiff::Zoned::now();
    now.timestamp().as_second() + i64::from(now.offset().seconds())
}

impl Browser {
    /// Every frame the start page shows: the rotation's clock and tab, the note, the weather.
    pub(super) fn update_start_widgets(&mut self, view: Option<ViewId>) {
        let private = self.tabs.active().is_some_and(|t| t.private);
        // Background rotation.
        let slot = view.map_or(0, |v| self.start_ui.widgets.slot(v));
        self.home.set_rotation_clock(&self.config, local_seconds(), slot);
        let reduce = self.config.preferences.accessibility.reduce_motion;
        self.start_ui.wallpaper_fade(if reduce { 0 } else { self.config.home.background_fade_ms });

        // The note.
        if !private && let Some(store) = self.store.as_ref() {
            let w = &mut self.start_ui.widgets;
            if !w.loaded {
                w.loaded = true;
                let note = store.note(NOTE_ID).ok().flatten().unwrap_or_default();
                w.note = NoteEdit::from_text(&note.title, &note.body);
            }
            if let Some(since) = w.dirty_since {
                let wait = Duration::from_millis(u64::from(self.config.home.notes_autosave_ms));
                if since.elapsed() >= wait {
                    w.dirty_since = None;
                    let now = unix_now();
                    if let Err(e) = store.set_note(NOTE_ID, &w.note.title, &w.note.body(), now) {
                        tracing::warn!("saving the note failed: {e}");
                    }
                } else {
                    self.request_redraw();
                }
            }
        }

        // The weather: nothing is requested unless the widget is on and the page is not private.
        let home = &self.config.home;
        // Every request goes where the user's network settings send its host.
        let route = |url: &str| match axion_net::host_of_url(url) {
            Some(host) => self.net.borrow().manager.app_route(&host),
            None => axion_net::AppRoute::Blocked(format!("{url} has no host")),
        };
        let request =
            weather::wants_fetch(home.show_weather, private, &home.weather_city).then(|| weather::Request {
                city: home.weather_city.trim().to_owned(),
                place: home
                    .weather_latitude
                    .zip(home.weather_longitude)
                    .map(|(lat, lon)| (lat, lon, home.weather_timezone.clone())),
                days: home.weather_forecast_days.clamp(1, 7),
                geocoding_url: home.weather_geocoding_url.clone(),
                forecast_url: home.weather_forecast_url.clone(),
                timeout: Duration::from_secs(u64::from(home.weather_timeout_seconds.max(1))),
                geocoding_route: route(&home.weather_geocoding_url),
                forecast_route: route(&home.weather_forecast_url),
            });
        let ttl = Duration::from_secs(u64::from(home.weather_cache_minutes) * 60);
        let retry = Duration::from_secs(u64::from(home.weather_retry_seconds.max(1)));
        let shown = home.show_weather && !private;
        let seeded = self.start_ui.widgets.seeded.clone().filter(|_| shown);
        let forced = self.start_ui.widgets.forced.clone().filter(|_| shown);
        let new = match (forced, seeded) {
            (Some(view), _) => Some(view),
            (None, Some(forecast)) => Some(weather::View::Ready(forecast)),
            (None, None) => shown.then(|| self.start_ui.widgets.weather.update(request, ttl, retry)),
        };
        if new != self.start_ui.widgets.weather_view {
            self.start_ui.widgets.weather_view = new;
            self.kit.invalidate();
        }
        if matches!(self.start_ui.widgets.weather_view, Some(weather::View::Loading)) {
            // The answer arrives on a thread: look again soon.
            self.request_redraw();
        }
    }

    /// Saves a note that waits for its autosave (before the window closes).
    pub(super) fn flush_start_note(&mut self) {
        let w = &mut self.start_ui.widgets;
        if w.dirty_since.take().is_some()
            && let Some(store) = self.store.as_ref()
            && let Err(e) = store.set_note(NOTE_ID, &w.note.title, &w.note.body(), unix_now())
        {
            tracing::warn!("saving the note failed: {e}");
        }
    }
}
