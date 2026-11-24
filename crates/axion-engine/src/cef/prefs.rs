//! Content settings (what pages may do) and Chromium preferences of the request contexts.
//!
//! The normal profile is the global request context; private tabs share an in-memory context
//! that is created on first use, so what was set is remembered here and replayed into it.

use cef::sys::{cef_content_setting_types_t as setting, cef_content_setting_values_t as value};
use cef::*;

use super::netprefs::set_pref;
use crate::{ContentKind, ContentValue};

fn content_type(kind: ContentKind) -> setting {
    match kind {
        ContentKind::Javascript => setting::CEF_CONTENT_SETTING_TYPE_JAVASCRIPT,
        ContentKind::Images => setting::CEF_CONTENT_SETTING_TYPE_IMAGES,
        ContentKind::Popups => setting::CEF_CONTENT_SETTING_TYPE_POPUPS,
        ContentKind::Autoplay => setting::CEF_CONTENT_SETTING_TYPE_AUTOPLAY,
        ContentKind::InsecureContent => setting::CEF_CONTENT_SETTING_TYPE_MIXEDSCRIPT,
        ContentKind::Cookies => setting::CEF_CONTENT_SETTING_TYPE_COOKIES,
    }
}

fn content_value(value: ContentValue) -> value {
    match value {
        ContentValue::Allow => value::CEF_CONTENT_SETTING_VALUE_ALLOW,
        ContentValue::Block => value::CEF_CONTENT_SETTING_VALUE_BLOCK,
        ContentValue::Default => value::CEF_CONTENT_SETTING_VALUE_DEFAULT,
    }
}

/// Sets one content setting in `context`: for the site's origin, or (no origin) as the default.
pub(super) fn set_content(
    context: &RequestContext,
    origin: Option<&str>,
    kind: ContentKind,
    v: ContentValue,
) {
    let url = origin.map(CefString::from);
    context.set_content_setting(
        url.as_ref(),
        url.as_ref(),
        content_type(kind).into(),
        content_value(v).into(),
    );
}

/// What was set so far, for the private context that is created later.
#[derive(Default)]
pub(super) struct Applied {
    prefs: Vec<(String, String)>,
    content: Vec<(Option<String>, ContentKind, ContentValue)>,
}

impl Applied {
    pub fn remember_pref(&mut self, name: &str, json: &str) {
        match self.prefs.iter_mut().find(|(n, _)| n == name) {
            Some(entry) => entry.1 = json.to_owned(),
            None => self.prefs.push((name.to_owned(), json.to_owned())),
        }
    }

    pub fn remember_content(&mut self, origin: Option<&str>, kind: ContentKind, v: ContentValue) {
        let origin = origin.map(str::to_owned);
        self.content.retain(|(o, k, _)| !(*o == origin && *k == kind));
        if v != ContentValue::Default {
            self.content.push((origin, kind, v));
        }
    }

    /// Gives a new context everything that was set on the normal one.
    pub fn replay(&self, context: &RequestContext) {
        for (name, json) in &self.prefs {
            set_pref(context, name, json);
        }
        for (origin, kind, v) in &self.content {
            set_content(context, origin.as_deref(), *kind, *v);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn remembers_the_latest_value_per_target() {
        let mut a = Applied::default();
        a.remember_pref("intl.accept_languages", "\"de\"");
        a.remember_pref("intl.accept_languages", "\"en\"");
        assert_eq!(a.prefs.len(), 1);
        assert_eq!(a.prefs[0].1, "\"en\"");
        a.remember_content(Some("https://a.com"), ContentKind::Images, ContentValue::Block);
        a.remember_content(Some("https://a.com"), ContentKind::Images, ContentValue::Allow);
        a.remember_content(None, ContentKind::Images, ContentValue::Block);
        assert_eq!(a.content.len(), 2);
        a.remember_content(Some("https://a.com"), ContentKind::Images, ContentValue::Default);
        assert_eq!(a.content.len(), 1);
    }
}
