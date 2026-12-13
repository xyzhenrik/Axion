//! Settings › Keyboard: every shortcut, grouped, rebound like a game's controls screen.
//!
//! Each row is an action and a key button showing its chord (`Ctrl+Shift+T`, `Strg+Umschalt+T`
//! in German). A click on the button makes it read "Press a key…" and the next key press
//! becomes the binding ([`axion_config::capture`]):
//!
//! - a key with any of Ctrl, Alt, Shift, Super, or a single key that doesn't type (F5); keys
//!   that type (letters, Space, arrows…) need Ctrl, Alt or Super, except for the fullscreen
//!   video's keys;
//! - Esc cancels, and so does releasing modifiers without a key; Backspace or Delete alone
//!   remove the shortcut;
//! - reserved chords (Alt+F4, Ctrl+C, Ctrl+Alt+F1…) are refused with a note under the row and
//!   the capture goes on.
//!
//! A chord another action already has asks first: "Swap" gives the other action this one's old
//! chord (or none). Rows that still share a chord (hand-edited `config.toml`) are red, with a
//! warning naming the other action. Each changed row has a reset button; "Reset All" asks
//! first. Every change applies at once and is saved in `config.toml`'s `[keymap]`.
//!
//! The capture state lives in the panel's drafts: [`CAPTURE`] holds the action's name while
//! the browser hands it key events ([`capture_key`]), before any widget sees them.

use std::collections::HashMap;

use axion_config::{Action, CaptureInput, Captured, Chord, Config, Keymap, default_chord, load_keymap};
use axion_i18n::{format_named, tr, tr_mark};
use axion_kit::controls::picker::Hue;
use axion_kit::{ColorRole, Icon, PaintOp, Ui};

use super::Msg;
use super::schema::{Ctx, Pane, PaneId, Section, bind, custom, popup, section, slider, switch};
use super::shared::{shortcut_actions, shortcut_source_group, shortcut_title};

/// The action waiting for a key (its name).
pub(super) const CAPTURE: &str = "keyboard/capture";
/// Why the last key was refused (shown under the capturing row).
const NOTICE: &str = "keyboard/notice";
/// A binding that needs confirming: `action|chord` of the row that wants a taken chord.
pub(super) const SWAP_SHEET: &str = "keyboard/swap";
const RESET_SHEET: &str = "keyboard/reset-all";
/// The text of the search field over the shortcuts: it filters them by name and keys.
pub(super) const SEARCH: &str = "keyboard/search";

/// More words search finds the pane's rows by (any language).
const WORDS: &str = "keyboard shortcuts keys hotkeys keybindings tastatur tastenkürzel kurzbefehle tasten";

pub fn pane() -> Pane {
    let mut sections = vec![
        section(
            "keys",
            tr_mark("Keyboard Shortcuts"),
            vec![custom("keymap-reset", tr_mark("All shortcuts"), reset_all).words(WORDS)],
        )
        .header_controls(search_field)
        .note(tr_mark(
            "Click a shortcut, then press the new keys. Esc cancels; Backspace removes the shortcut.",
        )),
    ];
    sections
        .extend(GROUPS.iter().map(|(key, title, draw, visible)| group_section(key, title, *draw, *visible)));
    sections.push(trackpad());
    Pane::new(PaneId::Keyboard, tr_mark("Keyboard"), Icon::Keyboard, Hue::Graphite, sections)
}

/// What the touchpad's swipes and pinches do (`[input]`).
fn trackpad() -> Section {
    section(
        "trackpad",
        tr_mark("Trackpad"),
        vec![
            switch(tr_mark("Swipe to go back and forward"), bind!(input.swipe_navigation))
                .words("gesture touchpad swipe history back forward wischen verlauf zurück vor"),
            popup(
                tr_mark("Swipe with"),
                bind!(input.swipe_fingers),
                vec![(2, tr_mark("Two Fingers")), (3, tr_mark("Three Fingers"))],
            )
            .words("fingers finger touchpad gesture zwei drei")
            .when(|c, _| c.input.swipe_navigation),
            slider(tr_mark("Swipe distance"), bind!(input.swipe_threshold), 0.1..=0.8, 0.05)
                .value(percent)
                .words("threshold swipe schwelle strecke")
                .when(|c, _| c.input.swipe_navigation),
            slider(tr_mark("Swipe speed"), bind!(input.swipe_velocity), 300.0..=3000.0, 100.0)
                .value(speed)
                .words("velocity flick schwung geschwindigkeit")
                .when(|c, _| c.input.swipe_navigation),
            switch(tr_mark("Pinch to zoom"), bind!(input.pinch_zoom))
                .words("gesture touchpad pinch zoom zoomen kneifen"),
            slider(tr_mark("Pinch speed"), bind!(input.pinch_sensitivity), 0.5..=2.0, 0.1)
                .value(times)
                .words("sensitivity pinch empfindlichkeit")
                .when(|c, _| c.input.pinch_zoom),
            switch(tr_mark("Zoom with Ctrl and the scroll wheel"), bind!(input.ctrl_scroll_zoom))
                .words("mouse wheel strg mausrad zoom"),
            switch(tr_mark("Let pages use Ctrl+scroll first"), bind!(input.ctrl_wheel_page_first))
                .words("chart map ctrl wheel pinch page diagramm karte strg mausrad seite zuerst")
                .when(|c, _| c.input.ctrl_scroll_zoom || c.input.pinch_zoom),
        ],
    )
    .note(tr_mark(
        "Pinching and three-finger swipes need a Wayland desktop that passes them on to apps. Two-finger swipes work wherever the touchpad scrolls sideways.",
    ))
}

fn percent(v: f32) -> String {
    format!("{} %", (v * 100.0).round())
}

fn speed(v: f32) -> String {
    format!("{} px/s", v.round())
}

fn times(v: f32) -> String {
    format!("{v:.1}x")
}

fn group_section(
    key: &'static str,
    title: &'static str,
    draw: super::schema::Draw,
    visible: super::schema::Visible,
) -> Section {
    section(title, title, vec![custom(key, "", draw).words(WORDS).visible(visible)])
}

/// The groups in the order of [`shortcut_actions`]: section key, heading, the rows' draw and
/// whether the search leaves any of its rows.
type Group = (&'static str, &'static str, super::schema::Draw, super::schema::Visible);
const GROUPS: [Group; 8] = [
    ("keys-tabs", tr_mark("Tabs"), |ui, ctx| rows(ui, ctx, "Tabs"), |ctx| any_found(ctx, "Tabs")),
    (
        "keys-navigation",
        tr_mark("Navigation"),
        |ui, ctx| rows(ui, ctx, "Navigation"),
        |ctx| any_found(ctx, "Navigation"),
    ),
    ("keys-page", tr_mark("Page"), |ui, ctx| rows(ui, ctx, "Page"), |ctx| any_found(ctx, "Page")),
    (
        "keys-bookmarks",
        tr_mark("Bookmarks & History"),
        |ui, ctx| rows(ui, ctx, "Bookmarks & History"),
        |ctx| any_found(ctx, "Bookmarks & History"),
    ),
    ("keys-windows", tr_mark("Windows"), |ui, ctx| rows(ui, ctx, "Windows"), |ctx| any_found(ctx, "Windows")),
    ("keys-privacy", tr_mark("Privacy"), |ui, ctx| rows(ui, ctx, "Privacy"), |ctx| any_found(ctx, "Privacy")),
    (
        "keys-developer",
        tr_mark("Developer"),
        |ui, ctx| rows(ui, ctx, "Developer"),
        |ctx| any_found(ctx, "Developer"),
    ),
    (
        "keys-media",
        tr_mark("Media (fullscreen video)"),
        |ui, ctx| rows(ui, ctx, "Media (fullscreen video)"),
        |ctx| any_found(ctx, "Media (fullscreen video)"),
    ),
];

/// The search field in the first section's caption: filters the rows while typing.
fn search_field(ui: &mut Ui<Msg>, ctx: &mut Ctx<'_>) {
    let width = ui.theme().theme.controls.settings.header_search_width;
    let draft = ctx.drafts.entry(SEARCH).or_default();
    ui.search_field("search", draft)
        .placeholder(tr("Search Shortcuts"))
        .width(width)
        .shrink(1.0)
        .min_width(0.5 * width);
}

/// Whether `action` (bound to `chord`) matches every word of `query`: by its name (translated
/// and English) or its keys (`ctrl+t`, `Strg+T`).
pub(super) fn matches(action: Action, chord: Option<&Chord>, query: &str) -> bool {
    let words: Vec<String> = query.to_lowercase().split_whitespace().map(str::to_owned).collect();
    if words.is_empty() {
        return true;
    }
    let mut texts = vec![shortcut_title(action).to_lowercase(), action.to_string().replace('_', " ")];
    if let Some(chord) = chord {
        texts.push(chord.label().to_lowercase());
        texts.push(chord.to_string().to_lowercase());
    }
    words.iter().all(|w| texts.iter().any(|t| t.contains(w.as_str())))
}

/// The actions of `group` the search leaves.
fn found(config: &Config, drafts: &HashMap<&'static str, String>, group: &str) -> Vec<Action> {
    let keymap = load_keymap(config);
    let query = drafts.get(SEARCH).map_or("", String::as_str);
    shortcut_actions()
        .into_iter()
        .filter(|a| shortcut_source_group(*a) == group && matches(*a, keymap.chord_for(*a), query))
        .collect()
}

fn any_found(ctx: &Ctx<'_>, group: &str) -> bool {
    !found(ctx.config, ctx.drafts, group).is_empty()
}

/// The rows of one group: the action, a conflict warning, the key button and its reset.
fn rows(ui: &mut Ui<Msg>, ctx: &mut Ctx<'_>, group: &'static str) {
    let keymap = load_keymap(ctx.config);
    let capturing: Option<Action> = ctx.drafts.get(CAPTURE).and_then(|n| n.parse().ok());
    let tokens = ui.theme().theme.controls.settings.clone();
    let mut clicked = None;
    let mut reset = None;
    for action in found(ctx.config, ctx.drafts, group) {
        let chord = keymap.chord_for(action);
        let others = chord.map(|c| other_actions(&keymap, c, action)).unwrap_or_default();
        let waiting = capturing == Some(action);
        let row = ui.form_row(
            ("key", super::privacy::key_of(&action.to_string())),
            &shortcut_title(action),
            |ui| {
                if !others.is_empty() && !waiting {
                    let tip = conflict_text(&others);
                    let side = tokens.key_warning;
                    let node = ui.element("warning").width(side).height(side).tooltip(&tip).node();
                    ui.paint(
                        node,
                        PaintOp::Icon {
                            icon: Icon::Warning,
                            weight: axion_kit::Weight::Regular,
                            size: tokens.key_warning,
                            color: ColorRole::Destructive.into(),
                        },
                    );
                }
                let text = if waiting {
                    tr("Press a key…").to_owned()
                } else {
                    chord.map_or_else(|| tr("None").to_owned(), Chord::label)
                };
                let mut button = ui.button("chord").label(&text).min_width(tokens.key_button_width);
                if waiting {
                    button = button.prominent();
                } else if !others.is_empty() {
                    button = button.destructive().tooltip(&conflict_text(&others));
                }
                if button.clicked() {
                    clicked = Some(action);
                }
                let changed = ctx.config.keymap.contains_key(&action.to_string());
                if ui
                    .button("reset")
                    .icon(Icon::Reload)
                    .borderless()
                    .enabled(changed)
                    .tooltip(tr("Reset to Default"))
                    .clicked()
                {
                    reset = Some(action);
                }
            },
        );
        match ctx.drafts.get(NOTICE).filter(|_| waiting) {
            Some(notice) => drop(row.subtitle(notice)),
            None => drop(row),
        }
    }
    if let Some(action) = clicked {
        ctx.drafts.remove(NOTICE);
        if capturing == Some(action) {
            ctx.drafts.remove(CAPTURE);
        } else {
            ctx.drafts.insert(CAPTURE, action.to_string());
        }
        ui.invalidate();
    }
    if let Some(action) = reset {
        ctx.drafts.remove(CAPTURE);
        if reset_action(ctx.config, ctx.drafts, action) {
            ui.mark_changed();
        }
        ui.invalidate();
    }
}

/// "Also used by “New tab”." for the actions that share a row's chord.
fn conflict_text(others: &[Action]) -> String {
    let names: Vec<String> = others.iter().map(|a| format!("“{}”", shortcut_title(*a))).collect();
    format_named(tr("Also used by {actions}."), &[("actions", &names.join(", "))])
}

/// The actions other than `action` bound to `chord`.
fn other_actions(keymap: &Keymap, chord: &Chord, action: Action) -> Vec<Action> {
    keymap.actions_with(chord).into_iter().filter(|a| *a != action).collect()
}

/// The header row: Reset All (asks first), and the sheets of the pane (swap, reset).
fn reset_all(ui: &mut Ui<Msg>, ctx: &mut Ctx<'_>) {
    let any = !ctx.config.keymap.is_empty();
    if ui.button("reset-all").label(tr("Reset All…")).enabled(any).clicked() {
        ctx.drafts.remove(CAPTURE);
        super::privacy::open_sheet(ui, ctx, RESET_SHEET, String::new());
    }
    super::privacy::draft_sheet(ui, ctx, RESET_SHEET, |ui, ctx| {
        super::privacy::sheet_title(
            ui,
            tr("Reset all keyboard shortcuts?"),
            tr("Every shortcut goes back to its default. Your own shortcuts are removed."),
        );
        let mut close = false;
        ui.row("buttons", |ui| {
            ui.spacer();
            close = ui.button("cancel").label(tr("Cancel")).clicked();
            if ui.button("reset").label(tr("Reset All")).destructive().default_button().clicked() {
                ctx.config.keymap.clear();
                ui.mark_changed();
                close = true;
            }
        })
        .align(axion_kit::Align::Center);
        close
    });
    swap_sheet(ui, ctx);
}

/// The question when a chord is taken: swap, or keep things as they were.
fn swap_sheet(ui: &mut Ui<Msg>, ctx: &mut Ctx<'_>) {
    let Some((action, chord)) = ctx.drafts.get(SWAP_SHEET).and_then(|p| parse_pending(p)) else {
        ctx.drafts.remove(SWAP_SHEET);
        return;
    };
    let keymap = load_keymap(ctx.config);
    let others = other_actions(&keymap, &chord, action);
    let old = keymap.chord_for(action).cloned();
    super::privacy::draft_sheet(ui, ctx, SWAP_SHEET, |ui, ctx| {
        let names: Vec<String> = others.iter().map(|a| shortcut_title(*a)).collect();
        let title = format_named(
            tr("{keys} is already used by “{action}”."),
            &[("keys", &chord.label()), ("action", &names.join(", "))],
        );
        let message = match &old {
            Some(old) => format_named(
                tr("Swap: “{other}” gets {keys} instead."),
                &[("other", &names.join(", ")), ("keys", &old.label())],
            ),
            None => {
                format_named(tr("Swap: “{other}” will have no shortcut."), &[("other", &names.join(", "))])
            }
        };
        super::privacy::sheet_title(ui, &title, &message);
        let mut close = false;
        ui.row("buttons", |ui| {
            ui.spacer();
            close = ui.button("cancel").label(tr("Cancel")).clicked();
            if ui.button("swap").label(tr("Swap")).default_button().clicked() {
                swap(ctx.config, action, &chord);
                ui.mark_changed();
                close = true;
            }
        })
        .align(axion_kit::Align::Center);
        close
    });
}

fn parse_pending(pending: &str) -> Option<(Action, Chord)> {
    let (action, chord) = pending.split_once('|')?;
    Some((action.parse().ok()?, chord.parse().ok()?))
}

/// Gives `action` the chord `chord` and the actions that had it `action`'s old chord (or none).
pub(super) fn swap(config: &mut Config, action: Action, chord: &Chord) {
    let keymap = load_keymap(config);
    let old = keymap.chord_for(action).cloned();
    for other in other_actions(&keymap, chord, action) {
        set_binding(config, other, old.as_ref());
    }
    set_binding(config, action, Some(chord));
}

/// Writes `action`'s chord (`None`: no shortcut) into `config.keymap`, leaving the entry out
/// when it is the default and nothing else holds that chord.
pub(super) fn set_binding(config: &mut Config, action: Action, chord: Option<&Chord>) {
    let name = action.to_string();
    config.keymap.remove(&name);
    // Without an entry the action has its default, unless another action's chord took it.
    if load_keymap(config).chord_for(action) == chord {
        return;
    }
    config.keymap.insert(name, chord.map(ToString::to_string).unwrap_or_default());
}

/// A row's reset: back to the default chord, asking to swap when another action holds it.
/// Returns whether the config changed.
fn reset_action(config: &mut Config, drafts: &mut HashMap<&'static str, String>, action: Action) -> bool {
    let Some(default) = default_chord(action) else {
        set_binding(config, action, None);
        return true;
    };
    let keymap = load_keymap(config);
    if !other_actions(&keymap, &default, action).is_empty() {
        drafts.insert(SWAP_SHEET, format!("{action}|{default}"));
        return false;
    }
    set_binding(config, action, Some(&default));
    true
}

/// A key event while a row waits for keys (see the module docs). Returns whether the config
/// changed.
pub(super) fn capture_key(
    config: &mut Config,
    drafts: &mut HashMap<&'static str, String>,
    input: &CaptureInput,
) -> bool {
    let Some(action) = drafts.get(CAPTURE).and_then(|n| n.parse::<Action>().ok()) else {
        drafts.remove(CAPTURE);
        return false;
    };
    match axion_config::capture(action, input) {
        Captured::Waiting => false,
        Captured::Cancel => {
            drafts.remove(CAPTURE);
            drafts.remove(NOTICE);
            false
        }
        Captured::Refused(refusal) => {
            drafts.insert(NOTICE, refusal.message().to_owned());
            false
        }
        Captured::Clear => {
            drafts.remove(CAPTURE);
            drafts.remove(NOTICE);
            set_binding(config, action, None);
            true
        }
        Captured::Bind(chord) => {
            drafts.remove(CAPTURE);
            drafts.remove(NOTICE);
            let keymap = load_keymap(config);
            if keymap.chord_for(action) == Some(&chord) {
                return false;
            }
            if other_actions(&keymap, &chord, action).is_empty() {
                set_binding(config, action, Some(&chord));
                true
            } else {
                drafts.insert(SWAP_SHEET, format!("{action}|{chord}"));
                false
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chord(s: &str) -> Chord {
        s.parse().expect("chord")
    }

    fn key(s: &str) -> CaptureInput {
        CaptureInput::Key(chord(s))
    }

    fn capturing(action: Action) -> HashMap<&'static str, String> {
        HashMap::from([(CAPTURE, action.to_string())])
    }

    #[test]
    fn a_free_chord_binds_at_once_and_is_saved_as_text() {
        let mut config = Config::default();
        let mut drafts = capturing(Action::PinTab);
        assert!(!capture_key(&mut config, &mut drafts, &CaptureInput::ModifierDown));
        assert!(capture_key(&mut config, &mut drafts, &key("Ctrl+Alt+P")));
        assert_eq!(config.keymap.get("pin_tab").map(String::as_str), Some("Ctrl+Alt+P"));
        assert!(!drafts.contains_key(CAPTURE));
        assert_eq!(load_keymap(&config).action_for(&chord("Ctrl+Alt+P")), Some(Action::PinTab));
    }

    #[test]
    fn a_taken_chord_asks_and_swap_trades_the_chords() {
        let mut config = Config::default();
        let mut drafts = capturing(Action::NewTab);
        assert!(!capture_key(&mut config, &mut drafts, &key("Ctrl+W")));
        assert_eq!(drafts.get(SWAP_SHEET).map(String::as_str), Some("new_tab|Ctrl+W"));
        assert!(config.keymap.is_empty());
        swap(&mut config, Action::NewTab, &chord("Ctrl+W"));
        let keymap = load_keymap(&config);
        assert_eq!(keymap.chord_for(Action::NewTab), Some(&chord("Ctrl+W")));
        assert_eq!(keymap.chord_for(Action::CloseTab), Some(&chord("Ctrl+T")));
        assert!(keymap.conflicts().is_empty());
    }

    #[test]
    fn esc_cancels_backspace_clears_and_refusals_keep_waiting() {
        let mut config = Config::default();
        let mut drafts = capturing(Action::Reload);
        assert!(!capture_key(&mut config, &mut drafts, &key("K")));
        assert!(drafts.contains_key(CAPTURE) && drafts.contains_key(NOTICE));
        assert!(!capture_key(&mut config, &mut drafts, &key("Escape")));
        assert!(!drafts.contains_key(CAPTURE) && config.keymap.is_empty());
        let mut drafts = capturing(Action::Reload);
        assert!(capture_key(&mut config, &mut drafts, &key("Backspace")));
        assert_eq!(config.keymap.get("reload").map(String::as_str), Some(""));
        assert!(load_keymap(&config).chords_for(Action::Reload).is_empty());
        let mut drafts = capturing(Action::Reload);
        assert!(!capture_key(&mut config, &mut drafts, &CaptureInput::ModifierUp { others_held: false }));
        assert!(!drafts.contains_key(CAPTURE));
    }

    #[test]
    fn reset_removes_the_entry_or_asks_when_the_default_is_taken() {
        let mut config = Config::default();
        set_binding(&mut config, Action::Reload, Some(&chord("F5")));
        let mut drafts = HashMap::new();
        assert!(reset_action(&mut config, &mut drafts, Action::Reload));
        assert!(config.keymap.is_empty());
        // Find took Ctrl+T: resetting New tab asks to swap.
        set_binding(&mut config, Action::Find, Some(&chord("Ctrl+T")));
        assert!(load_keymap(&config).chords_for(Action::NewTab).is_empty());
        assert!(!reset_action(&mut config, &mut drafts, Action::NewTab));
        assert_eq!(drafts.get(SWAP_SHEET).map(String::as_str), Some("new_tab|Ctrl+T"));
    }

    #[test]
    fn every_action_is_listed_once_with_a_name_and_a_group() {
        let actions = shortcut_actions();
        for action in Action::every() {
            assert_eq!(actions.iter().filter(|a| **a == action).count(), 1, "{action}");
            assert!(!shortcut_title(action).is_empty(), "{action}");
            let group = shortcut_source_group(action);
            assert!(GROUPS.iter().any(|(_, title, _, _)| *title == group), "{action}: {group}");
        }
        // Groups are contiguous, in the order of GROUPS.
        let mut order: Vec<&str> = actions.iter().map(|a| shortcut_source_group(*a)).collect();
        order.dedup();
        let titles: Vec<&str> = GROUPS.iter().map(|(_, t, _, _)| *t).collect();
        assert_eq!(order, titles);
    }
}
