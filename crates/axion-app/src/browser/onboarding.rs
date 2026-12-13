//! The browser's side of the welcome tour (`crate::onboarding`): deciding whether to show it,
//! the icon and shortcuts it shows, what its outcomes do, and what happens when it ends.

use super::*;
use crate::onboarding::{
    Ending, FirstRun, ImportChoice, Launch, Outcome as TourOutcome, Shortcuts, decide, mark_done,
};

/// The store's note that a tour was begun and not ended (so it comes back).
const STARTED_META: &str = "onboarding_started";

/// The app icon's id in the window's kit.
const ICON_IMAGE: u64 = 0x5E77_0000_0000_0003;

impl Browser {
    /// Decides at the start whether this is a first run, and shows the tour if so.
    pub(super) fn start_onboarding(&mut self, options: &Options, accounts_file: bool, config_file: bool) {
        let browsing_data = self.store.as_ref().is_some_and(|store| {
            store.recent_history(1).is_ok_and(|h| !h.is_empty())
                || store.bookmarks().is_ok_and(|b| !b.is_empty())
                || store.session().is_ok_and(|(tabs, _)| !tabs.is_empty())
        });
        let started = self.store.as_ref().and_then(|store| store.meta(STARTED_META).ok().flatten()).is_some();
        let first_run = FirstRun {
            forced: options.onboarding,
            done: self.config.general.onboarding_done,
            started,
            accounts_file,
            config_file,
            browsing_data,
            capture: options.capture.is_some(),
        };
        match decide(&first_run) {
            Launch::Show => {
                if !first_run.forced
                    && let Some(store) = self.store.as_ref()
                    && let Err(e) = store.set_meta(STARTED_META, Some("1"))
                {
                    tracing::warn!("noting the welcome tour failed: {e}");
                }
                tracing::info!("showing the welcome tour");
                self.open_onboarding(0);
            }
            Launch::MarkDone => {
                // Somebody who used Axion before the tour existed.
                mark_done(&mut self.config);
                self.config_dirty_since.get_or_insert(Instant::now());
            }
            Launch::Skip => {}
        }
    }

    /// Shows the tour from `step` (counting from 0).
    pub(super) fn open_onboarding(&mut self, step: usize) {
        if self.settings.is_open() {
            self.close_settings();
        }
        self.close_passwords();
        self.close_popovers();
        self.context_menus.close_for(crate::menu::MenuOwner::Account);
        self.close_downloads_popover();
        if let Some(view) = self.active_view() {
            self.engine.set_focus(view, false);
        }
        if self.ui.focused().is_some() {
            let events = self.ui.blur();
            self.handle_ui_events(events);
        }
        self.register_tour_icon();
        // The import step lists the browsers found on this computer.
        let choices =
            if self.importer.borrow().available() { self.onboarding_import_choices() } else { Vec::new() };
        self.onboarding.set_sources(choices);
        let label = |action| {
            self.keymap
                .chord_for(action)
                .map_or_else(|| tr("its shortcut").to_owned(), axion_config::Chord::label)
        };
        let shortcuts =
            Shortcuts { address: label(Action::FocusAddressBar), sidebar: label(Action::ToggleSidebar) };
        self.onboarding.set_shortcuts(shortcuts);
        self.onboarding.open(step);
        self.kit.invalidate();
        self.idle_redraw_at = None;
    }

    /// Hands the kit the app icon's picture (the first step shows it).
    pub(super) fn register_tour_icon(&mut self) {
        let Some(icon) = crate::app_icon::image(self.app_icon) else {
            self.onboarding.set_icon(None);
            return;
        };
        let (view, _) = self.avatars.upload(&icon);
        let srgb = view.texture().format().is_srgb();
        self.kit.set_image(ICON_IMAGE, view, srgb);
        self.onboarding.set_icon(Some(ICON_IMAGE));
    }

    /// What the tour asks of the browser.
    pub(super) fn onboarding_outcome(&mut self, outcome: TourOutcome) {
        match outcome {
            // The usual path of a changed setting: apply, save a moment later.
            TourOutcome::ConfigChanged => self.settings_outcome(Outcome::Changed),
            TourOutcome::End(ending) => self.finish_onboarding(ending),
            TourOutcome::Import(picks) => self.onboarding_import(picks),
            TourOutcome::ImportFile => self.importer.borrow().choose_file(),
        }
    }

    /// The tour ended (finished or skipped): remember that it is done.
    fn finish_onboarding(&mut self, ending: Ending) {
        self.onboarding.close();
        mark_done(&mut self.config);
        self.config_dirty_since.get_or_insert(Instant::now());
        if let Some(store) = self.store.as_ref()
            && let Err(e) = store.set_meta(STARTED_META, None)
        {
            tracing::warn!("noting the end of the welcome tour failed: {e}");
        }
        tracing::info!(?ending, "welcome tour over");
        if let Some(view) = self.active_view() {
            self.engine.set_focus(view, true);
        }
        self.kit.invalidate();
        self.idle_redraw_at = None;
    }

    /// The browsers the tour offers, found without reading their databases.
    pub(super) fn onboarding_import_choices(&mut self) -> Vec<ImportChoice> {
        self.importer
            .borrow_mut()
            .offer()
            .iter()
            .map(|s| ImportChoice {
                label: s.label(),
                detail: match (s.has_bookmarks, s.has_history) {
                    (true, true) => tr("Bookmarks and history").to_owned(),
                    (true, false) => tr("Bookmarks").to_owned(),
                    _ => tr("History").to_owned(),
                },
                selected: s.primary,
            })
            .collect()
    }

    /// Capture aids of the tour (`--open=welcome`, `welcome:N` for step N counting from 1,
    /// `welcome-next`, `welcome-back`, `welcome-skip`); returns whether `what` was one.
    pub(super) fn onboarding_capture_step(&mut self, what: &str) -> bool {
        let Some(rest) = what.strip_prefix("welcome") else { return false };
        let (name, value) = rest.split_once(':').unwrap_or((rest, ""));
        let open = |this: &mut Self, index: usize| {
            if this.onboarding.is_open() {
                this.onboarding.goto(index);
            } else {
                this.open_onboarding(index);
            }
        };
        match name {
            "" => open(self, value.parse::<usize>().unwrap_or(1).saturating_sub(1)),
            "-next" => self.onboarding_message(crate::onboarding::Msg::Continue),
            "-back" => self.onboarding_message(crate::onboarding::Msg::Back),
            "-skip" => self.onboarding_message(crate::onboarding::Msg::Skip),
            other => {
                tracing::warn!("--open=welcome{other} is not a known step");
                return false;
            }
        }
        self.kit.invalidate();
        true
    }

    fn onboarding_message(&mut self, msg: crate::onboarding::Msg) {
        for outcome in self.onboarding.message(msg) {
            self.onboarding_outcome(outcome);
        }
    }
}
