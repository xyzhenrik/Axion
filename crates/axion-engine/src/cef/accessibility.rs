//! Chromium's accessibility tree of an off-screen page ([`crate::Engine::set_page_accessibility`]).
//!
//! Windowless browsers have no platform accessibility objects: with accessibility on, Chromium
//! computes the page's tree and CEF hands every change to the render handler's
//! `CefAccessibilityHandler` as a `CefValue` (an `AXTreeUpdate` bundle, or location changes).
//! They are passed on as JSON ([`EngineEvent::PageAccessibility`]); the browser builds its own
//! accessibility tree from them. Nothing is computed while accessibility is off for the view
//! (the default).

use cef::*;

use super::client::ViewContext;
use crate::{EngineEvent, PageAccessibilityKind};

wrap_accessibility_handler! {
    pub(super) struct AccessibilityHandlerBuilder {
        ctx: ViewContext,
    }

    impl AccessibilityHandler {
        fn on_accessibility_tree_change(&self, value: Option<&mut Value>) {
            self.report(value, PageAccessibilityKind::Tree);
        }

        fn on_accessibility_location_change(&self, value: Option<&mut Value>) {
            self.report(value, PageAccessibilityKind::Locations);
        }
    }
}

impl AccessibilityHandlerBuilder {
    fn report(&self, value: Option<&mut Value>, kind: PageAccessibilityKind) {
        if self.ctx.devtools {
            return;
        }
        let Some(value) = value else { return };
        // Page text: never logged.
        let data = json(value);
        let event = EngineEvent::PageAccessibility { view: self.ctx.view, kind, data };
        self.ctx.shared.events.borrow_mut().push((-1, event));
    }
}

/// Deepest nesting converted (Chromium's updates are a few levels deep; this only guards
/// against a malformed value).
const MAX_DEPTH: usize = 16;

/// A `CefValue` as JSON (binary values become `null`).
fn json(value: &Value) -> serde_json::Value {
    from_value(value, 0)
}

fn from_value(value: &Value, depth: usize) -> serde_json::Value {
    use cef::sys::cef_value_type_t as T;
    use serde_json::Value as J;
    match value.get_type().as_ref() {
        T::VTYPE_BOOL => J::Bool(value.bool() != 0),
        T::VTYPE_INT => J::from(value.int()),
        T::VTYPE_DOUBLE => J::from(value.double()),
        T::VTYPE_STRING => J::String(CefString::from(&value.string()).to_string()),
        T::VTYPE_DICTIONARY => value.dictionary().map_or(J::Null, |d| from_dictionary(&d, depth + 1)),
        T::VTYPE_LIST => value.list().map_or(J::Null, |l| from_list(&l, depth + 1)),
        _ => J::Null,
    }
}

fn from_dictionary(dict: &DictionaryValue, depth: usize) -> serde_json::Value {
    if depth > MAX_DEPTH {
        return serde_json::Value::Null;
    }
    let mut keys = CefStringList::new();
    dict.keys(Some(&mut keys));
    let mut map = serde_json::Map::new();
    for key in super::client::string_list(&mut keys) {
        let cef_key = CefString::from(key.as_str());
        if let Some(v) = dict.value(Some(&cef_key)) {
            map.insert(key, from_value(&v, depth));
        }
    }
    serde_json::Value::Object(map)
}

fn from_list(list: &ListValue, depth: usize) -> serde_json::Value {
    if depth > MAX_DEPTH {
        return serde_json::Value::Null;
    }
    serde_json::Value::Array(
        (0..list.size())
            .map(|i| list.value(i).map_or(serde_json::Value::Null, |v| from_value(&v, depth)))
            .collect(),
    )
}

/// Turns Chromium's accessibility for the page on or off (`TreeOnly` mode for windowless
/// browsers: the tree is computed and reported, no platform objects are made).
pub(super) fn set_state(host: &BrowserHost, on: bool) {
    use cef::sys::cef_state_t as S;
    let state = if on { S::STATE_ENABLED } else { S::STATE_DISABLED };
    host.set_accessibility_state(State::from(state));
}
