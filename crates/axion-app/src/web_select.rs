//! A web page's `<select>` list, drawn by Axion as a glass dropdown (see `dropdown`). Off-screen
//! Chromium shows no popup widgets, so `web_select.js` (injected into every frame) stops the
//! press, reports the options and the control's box, and applies the choice when the browser
//! sends it back. This module is both ends of that protocol on the browser's side.
//!
//! Page -> browser: a console message `"\u{1}axion:select:" + JSON` ([`Event`]).
//! Browser -> page: [`choose_script`], run in the top frame.

use axion_compositor::Rect as Frame;
use axion_ui::ActionId;

use crate::dropdown::DropdownItem;

/// Console messages starting with this come from `web_select.js`.
pub const MARKER: &str = "\u{1}axion:select:";
/// The rows of an open list (`ui.select_max_options` is at most this).
pub const BASE: u32 = 22_000;
pub const SPAN: u32 = 1000;

const SOURCE: &str = include_str!("web_select.js");

/// The script injected into every frame; `secret` keeps a page from faking a choice.
pub fn page_script(secret: &str, max_options: u32) -> String {
    SOURCE
        .replace("__AXION_NONCE__", &secret.chars().filter(char::is_ascii_alphanumeric).collect::<String>())
        .replace("__AXION_MAX__", &max_options.min(SPAN).to_string())
}

/// One entry of the page's list.
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    /// The option's index in the `<select>` (`None` for an `<optgroup>`'s caption).
    pub index: Option<usize>,
    pub label: String,
    pub disabled: bool,
}

/// An open request.
#[derive(Clone, Debug, PartialEq)]
pub struct Open {
    pub token: String,
    /// The control's box in CSS px of the page's viewport.
    pub rect: Frame,
    /// A frame above could not be measured: the box is not reliable.
    pub approximate: bool,
    pub entries: Vec<Entry>,
    pub selected: Option<usize>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    Open(Open),
    Close { token: String },
}

pub fn is_message(console_message: &str) -> bool {
    console_message.starts_with(MARKER)
}

/// Parses a report (`None` for other or malformed messages). A token is only letters and numbers.
pub fn parse(console_message: &str) -> Option<Event> {
    let wire: serde_json::Value = serde_json::from_str(console_message.strip_prefix(MARKER)?).ok()?;
    let token = wire.get("t")?.as_str()?;
    if token.is_empty() || !token.chars().all(|c| c.is_ascii_alphanumeric()) {
        return None;
    }
    let number = |key: &str| wire.get(key).and_then(serde_json::Value::as_f64).unwrap_or(0.0) as f32;
    match wire.get("e")?.as_str()? {
        "open" => {
            let entries: Vec<Entry> = wire
                .get("o")?
                .as_array()?
                .iter()
                .map(|e| Entry {
                    index: e
                        .get("g")
                        .is_none()
                        .then(|| e.get("i").and_then(|i| i.as_u64()).unwrap_or(0) as usize),
                    label: e.get("l").and_then(|l| l.as_str()).unwrap_or_default().to_owned(),
                    disabled: e.get("d").and_then(|d| d.as_bool()).unwrap_or(false),
                })
                .collect();
            let (x, y) = (number("x"), number("y"));
            if entries.is_empty() || !x.is_finite() || !y.is_finite() {
                return None;
            }
            Some(Event::Open(Open {
                token: token.to_owned(),
                rect: Frame::new(x, y, number("w").max(0.0), number("h").max(0.0)),
                approximate: wire.get("a").and_then(|a| a.as_bool()).unwrap_or(false),
                selected: wire.get("s").and_then(|s| s.as_u64()).map(|s| s as usize),
                entries,
            }))
        }
        "close" => Some(Event::Close { token: token.to_owned() }),
        _ => None,
    }
}

/// The script that makes the page apply option `index` of the list `token`.
pub fn choose_script(token: &str, index: usize) -> String {
    let token: String = token.chars().filter(char::is_ascii_alphanumeric).collect();
    format!("window.__axionSelectChoose&&window.__axionSelectChoose('{token}',{index});")
}

/// The dropdown's rows for `open`: row `k` has the action `BASE + k`.
pub fn items(open: &Open) -> Vec<DropdownItem> {
    open.entries
        .iter()
        .enumerate()
        .map(|(k, e)| DropdownItem {
            label: if e.label.is_empty() { " ".to_owned() } else { e.label.clone() },
            action: ActionId(BASE + k as u32),
            selected: e.index.is_some() && e.index == open.selected,
            disabled: e.disabled && e.index.is_some(),
            heading: e.index.is_none(),
        })
        .collect()
}

/// The option a row's action stands for.
pub fn option_of(open: &Open, action: ActionId) -> Option<usize> {
    let k = action.0.checked_sub(BASE)? as usize;
    open.entries.get(k)?.index
}

/// Where the control is in the window (logical px): `rect` in CSS px scaled by the page zoom
/// (`factor`) and moved to the page's origin. A control that could not be measured is placed
/// at `pointer` instead.
pub fn anchor(open: &Open, origin: glam::Vec2, factor: f32, pointer: Option<glam::Vec2>) -> Frame {
    match pointer.filter(|_| open.approximate) {
        Some(p) => Frame::new(p.x, p.y, 0.0, 0.0),
        None => Frame::new(
            origin.x + open.rect.origin.x * factor,
            origin.y + open.rect.origin.y * factor,
            open.rect.size.x * factor,
            open.rect.size.y * factor,
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const OPEN: &str = r#"{"e":"open","t":"a1b2","x":10,"y":20,"w":200,"h":30,"a":false,"s":1,
        "o":[{"g":1,"l":"Fruit"},{"i":0,"l":"Apple"},{"i":1,"l":"Pear"},{"i":2,"l":"Plum","d":true}]}"#;

    fn open() -> Open {
        match parse(&format!("{MARKER}{OPEN}")) {
            Some(Event::Open(open)) => open,
            other => panic!("not an open request: {other:?}"),
        }
    }

    #[test]
    fn parses_options_groups_and_the_selection() {
        let open = open();
        assert_eq!(open.entries.len(), 4);
        assert_eq!(open.entries[0].index, None);
        assert_eq!(open.entries[2].index, Some(1));
        assert!(open.entries[3].disabled);
        assert_eq!(open.selected, Some(1));
        assert_eq!(open.rect, Frame::new(10.0, 20.0, 200.0, 30.0));
    }

    #[test]
    fn rejects_malformed_and_unsafe_messages() {
        assert_eq!(parse("other"), None);
        assert_eq!(parse(&format!("{MARKER}not json")), None);
        assert_eq!(parse(&format!("{MARKER}{{\"e\":\"open\",\"t\":\"x'y\",\"o\":[{{\"l\":\"a\"}}]}}")), None);
        assert_eq!(parse(&format!("{MARKER}{{\"e\":\"open\",\"t\":\"ab\",\"o\":[]}}")), None);
        assert_eq!(
            parse(&format!("{MARKER}{{\"e\":\"close\",\"t\":\"ab\"}}")),
            Some(Event::Close { token: "ab".into() })
        );
    }

    #[test]
    fn rows_map_back_to_options() {
        let open = open();
        let items = items(&open);
        assert!(items[0].heading && !items[0].selectable());
        assert!(items[2].selected && items[2].selectable());
        assert!(items[3].disabled && !items[3].selectable());
        assert_eq!(option_of(&open, items[1].action), Some(0));
        assert_eq!(option_of(&open, items[0].action), None);
        assert_eq!(option_of(&open, ActionId(5)), None);
    }

    #[test]
    fn the_anchor_follows_zoom_and_origin() {
        let open = open();
        let a = anchor(&open, glam::Vec2::new(100.0, 50.0), 1.2, None);
        let near = |x: f32, y: f32| (x - y).abs() < 1e-3;
        assert!(
            near(a.origin.x, 112.0)
                && near(a.origin.y, 74.0)
                && near(a.size.x, 240.0)
                && near(a.size.y, 36.0)
        );
        let mut approx = open.clone();
        approx.approximate = true;
        let a = anchor(&approx, glam::Vec2::ZERO, 1.0, Some(glam::Vec2::new(5.0, 6.0)));
        assert_eq!(a, Frame::new(5.0, 6.0, 0.0, 0.0));
    }

    #[test]
    fn the_script_carries_the_secret_and_the_limit() {
        let script = page_script("ab-12", 5000);
        assert!(script.contains("'ab12'") && script.contains("MAX = 1000;"));
        assert!(!script.contains("__AXION_"));
        assert_eq!(
            choose_script("a'b", 3),
            "window.__axionSelectChoose&&window.__axionSelectChoose('ab',3);"
        );
    }
}
