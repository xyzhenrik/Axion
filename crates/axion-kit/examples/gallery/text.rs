//! Gallery page `text` (WP-C4): address, text, secure and search fields.
//!
//! The default page shows the address field idle, hovered, focused (URL all selected),
//! loading and on the start page, plus the panel fields. Variants (`--variant`):
//!
//! - `editing`: the address field focused, "rust lang" typed: clear button and suggestions.
//! - `select`: a drag selects part of the filled text field.
//! - `ime`: an input method composes in the empty text field (underlined, own caret).
//! - `secure`: the secure field focused with the caret in it.
//! - `search`: the panel search field focused with text and its clear button.
//! - `undo`: the filled text field edited, then undone once (back to the original).

use axion_kit::{Align, ColorRole, Icon, InputEvent, PointerButton, TextRole, Ui};

use super::{Msg, State};

/// What this page binds its controls to (`state.text`).
#[derive(Debug)]
pub struct PageState {
    /// Edit text of the address fields (idle, hover, focus, loading, start, insecure).
    pub address: [String; 6],
    pub name: String,
    pub filled: String,
    pub password: String,
    pub disabled: String,
    pub search: String,
    pub search_filled: String,
    pub toolbar_search: String,
}

impl Default for PageState {
    fn default() -> Self {
        Self {
            address: Default::default(),
            name: String::new(),
            filled: "Axion Browser".into(),
            password: "hunter2".into(),
            disabled: "Read only".into(),
            search: String::new(),
            search_filled: "privacy".into(),
            toolbar_search: String::new(),
        }
    }
}

const URL: &str = "https://www.rust-lang.org/learn/get-started";

fn heading(ui: &mut Ui<Msg>, text: &str) {
    ui.label(text).text_role(TextRole::Headline);
}

fn suggestions(ui: &mut Ui<Msg>) {
    ui.column("rows", |ui| {
        for (key, icon, title, detail) in [
            ("top", Icon::Globe, "rust-lang.org", "Top Hit"),
            ("search", Icon::MagnifyingGlass, "rust lang", "Search"),
            ("book", Icon::BookmarkSimple, "Learn Rust", "rust-lang.org/learn"),
        ] {
            ui.row(key, |ui| {
                ui.icon(icon).color(ColorRole::SecondaryLabel);
                ui.label(title);
                ui.label(detail).secondary().text_role(TextRole::Subheadline);
            })
            .gap(8.0)
            .height(28.0)
            .padding_x(10.0)
            .align(Align::Center);
        }
    })
    .padding(6.0);
}

pub fn page(ui: &mut Ui<Msg>, state: &mut State) {
    let t = &mut state.text;
    let editing = state.variant == "editing";
    ui.column("page", |ui| {
        heading(ui, "Address field");
        let [idle, hover, focus, loading, start, insecure] = &mut t.address;
        let rows: [(&str, &str, &mut String); 6] = [
            ("idle", "Idle", idle),
            ("hover", "Hover", hover),
            ("focus", "Focus", focus),
            ("loading", "Loading", loading),
            ("start", "Start page", start),
            ("insecure", "Not secure", insecure),
        ];
        for (key, title, text) in rows {
            ui.row(key, |ui| {
                ui.label(title).secondary().width(90.0);
                let url = match key {
                    "start" => "",
                    "insecure" => "http://neverssl.com/",
                    _ => URL,
                };
                let mut field = ui
                    .address_field("field", text)
                    .url(url)
                    .placeholder("Search or enter website name")
                    .on_page_menu(Msg::Clicked("page-menu"))
                    .on_reload(Msg::Clicked("reload"))
                    .on_submit(Msg::Clicked("go"))
                    .width(560.0);
                if key == "loading" {
                    field = field.progress(Some(0.45)).on_stop(Msg::Clicked("stop"));
                }
                if key == "idle" {
                    field = field.translate(true).reader(false);
                }
                if key == "insecure" {
                    field = field.not_secure("Not Secure");
                }
                if key == "focus" && editing {
                    field = field.suggestions(suggestions);
                }
                drop(field);
            })
            .gap(12.0)
            .align(Align::Center);
        }

        heading(ui, "Text fields");
        ui.row("fields", |ui| {
            ui.text_field("name", &mut t.name).placeholder("Name");
            ui.text_field("filled", &mut t.filled);
            ui.secure_field("password", &mut t.password).placeholder("Password");
            ui.text_field("disabled", &mut t.disabled).enabled(false);
        })
        .gap(16.0);

        heading(ui, "Search fields");
        ui.row("search", |ui| {
            ui.search_field("empty", &mut t.search).placeholder("Search");
            ui.search_field("filled", &mut t.search_filled).placeholder("Search");
            ui.search_field("toolbar", &mut t.toolbar_search).placeholder("Search Tabs").toolbar();
        })
        .gap(16.0)
        .align(Align::Center);
    })
    .padding(24.0)
    .gap(12.0)
    .grow(1.0)
    .fill(ColorRole::WindowBackground);
}

fn key(path: &str) -> axion_kit::KeyId {
    Ui::<Msg>::key_for(path)
}

fn rect(ui: &Ui<Msg>, path: &str) -> Option<axion_kit::Rect> {
    ui.rect_of(key(path)).filter(|r| r.w > 0.0)
}

fn chord(s: &str) -> InputEvent {
    InputEvent::Key { chord: s.parse().expect("chord"), pressed: true }
}

fn press(ui: &mut Ui<Msg>, at: [f32; 2], down: bool) {
    ui.push_input(InputEvent::PointerMoved(at));
    ui.push_input(InputEvent::PointerButton { button: PointerButton::Primary, pressed: down });
}

/// Runs before frame `frame` (120 Hz).
pub fn script(ui: &mut Ui<Msg>, state: &mut State, frame: usize) {
    // Every variant shows the hovered address field.
    if frame == 4
        && let Some(r) = rect(ui, "page/hover/field")
    {
        ui.push_input(InputEvent::PointerMoved([r.x + 0.3 * r.w, r.y + 0.5 * r.h]));
    }
    match (state.variant.as_str(), frame) {
        ("" | "default" | "editing", 6) => ui.set_focus(Some(key("page/focus/field"))),
        ("editing", 10) => ui.push_input(InputEvent::Text("rust lang".into())),
        ("select", 6) => {
            if let Some(r) = rect(ui, "page/fields/filled") {
                press(ui, [r.x + 12.0, r.y + 0.5 * r.h], true);
            }
        }
        ("select", 7..=20) => {
            if let Some(r) = rect(ui, "page/fields/filled") {
                let t = (frame - 6) as f32 / 14.0;
                ui.push_input(InputEvent::PointerMoved([r.x + 12.0 + 50.0 * t, r.y + 0.5 * r.h]));
            }
        }
        ("select", 21) => {
            ui.push_input(InputEvent::PointerButton { button: PointerButton::Primary, pressed: false })
        }
        ("ime", 6) => {
            if let Some(r) = rect(ui, "page/fields/name") {
                press(ui, r.center(), true);
            }
        }
        ("ime", 7) => {
            ui.push_input(InputEvent::PointerButton { button: PointerButton::Primary, pressed: false })
        }
        ("ime", 8) => ui.push_input(InputEvent::Text("Tokyo ".into())),
        ("ime", 10) => {
            ui.push_input(InputEvent::Preedit { text: "とうきょう".into(), cursor: Some((9, 9)) })
        }
        ("secure" | "undo", 6) => {
            let path = if state.variant == "secure" { "page/fields/password" } else { "page/fields/filled" };
            if let Some(r) = rect(ui, path) {
                press(ui, [r.right() - 4.0, r.y + 0.5 * r.h], true);
            }
        }
        ("secure" | "undo", 7) => {
            ui.push_input(InputEvent::PointerButton { button: PointerButton::Primary, pressed: false })
        }
        ("undo", 8) => ui.push_input(InputEvent::Text(" 2".into())),
        ("undo", 9) => ui.push_input(chord("Ctrl+A")),
        ("undo", 10) => ui.push_input(chord("Backspace")),
        ("undo", 11) => ui.push_input(chord("Ctrl+Z")),
        ("search", 6) => ui.set_focus(Some(key("page/search/filled"))),
        ("search", 8) => ui.push_input(chord("End")),
        _ => {}
    }
}
