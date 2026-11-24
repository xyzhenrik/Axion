//! Chrome's `chrome://` addresses mapped onto Axion: the pages Axion has of its own (settings,
//! history, bookmarks, extensions, flags, about ...) open those, Chromium's diagnostic pages
//! that work in an off-screen browser (`chrome://gpu` ...) pass through, and the rest stays as
//! typed (Chromium answers it).

use axion_config::Internal;

use super::Page;

/// Chromium's own pages that work in an off-screen browser (each was opened in Axion and
/// checked: `chrome://inspect`, `quota-internals`, `net-internals` and Chromium's `flags` and
/// `settings` show nothing useful there). Everything else of `chrome://` is either mapped or
/// left to Chromium.
pub const DIAGNOSTIC_PAGES: &[&str] = &[
    "gpu",
    "net-export",
    "webrtc-internals",
    "media-internals",
    "histograms",
    "serviceworker-internals",
    "indexeddb-internals",
    "blob-internals",
    "process-internals",
    "tracing",
    "system",
    "chrome-urls",
];

/// Where a `chrome://settings/...` address goes in Axion's Settings.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SettingsPage {
    Account,
    General,
    Appearance,
    Tabs,
    Privacy,
    Data,
    Passwords,
    Hardware,
    About,
}

/// What an address means in Axion.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Target {
    /// Not a `chrome://` address (or mapping is off): use it as typed.
    Unchanged,
    /// One of Axion's own pages.
    Page(Page),
    Settings(SettingsPage),
    History,
    Downloads,
    /// The start page.
    NewTab,
    /// A Chromium page, as `chrome://host/path`.
    Chromium(String),
}

/// What `input` (an address as typed) opens.
pub fn map(input: &str, settings: &Internal) -> Target {
    if !settings.map_chrome_urls {
        return Target::Unchanged;
    }
    let text = input.trim();
    let lower = text.to_ascii_lowercase();
    let rest = if let Some(r) = lower.strip_prefix("chrome://").or_else(|| lower.strip_prefix("chrome:")) {
        r
    } else if let Some(r) = lower.strip_prefix("about:") {
        // `about:blank` and `about:srcdoc` are the engine's.
        if matches!(r.split(['/', '?', '#']).next(), Some("blank" | "srcdoc" | "")) {
            return Target::Unchanged;
        }
        r
    } else {
        return Target::Unchanged;
    };
    let rest = rest.trim_start_matches('/');
    let (path, _) = rest.split_once(['?', '#']).unwrap_or((rest, ""));
    let mut parts = path.split('/').filter(|p| !p.is_empty());
    let host = parts.next().unwrap_or_default();
    let sub = parts.next().unwrap_or_default();
    match host {
        "settings" => Target::Settings(settings_page(sub)),
        "history" => Target::History,
        "downloads" => Target::Downloads,
        "bookmarks" => Target::Page(Page::Bookmarks),
        "extensions" if sub == "shortcuts" => Target::Page(Page::Shortcuts),
        "extensions" => Target::Page(Page::Extensions),
        "flags" => Target::Page(Page::Flags),
        "version" | "about" | "help" | "chrome-urls-about" => Target::Page(Page::About),
        "components" => Target::Page(Page::Components),
        "newtab" | "new-tab-page" => Target::NewTab,
        "" => Target::Page(Page::About),
        diagnostic if DIAGNOSTIC_PAGES.contains(&diagnostic) => {
            if settings.allow_diagnostic_pages {
                Target::Chromium(format!("chrome://{path}"))
            } else {
                Target::Page(Page::About)
            }
        }
        _ => Target::Unchanged,
    }
}

fn settings_page(sub: &str) -> SettingsPage {
    match sub {
        "people" | "manageprofile" | "signout" | "syncsetup" => SettingsPage::Account,
        "privacy" | "security" | "content" | "cookies" | "sitedata" | "safetycheck" | "privacysandbox" => {
            SettingsPage::Privacy
        }
        "passwords" | "autofill" | "payments" | "addresses" => SettingsPage::Passwords,
        "appearance" | "accessibility" | "fonts" => SettingsPage::Appearance,
        "performance" | "tabs" => SettingsPage::Tabs,
        "downloads" | "clearbrowserdata" | "importdata" | "resetprofilesettings" => SettingsPage::Data,
        "system" | "reset" | "storage" => SettingsPage::Hardware,
        "about" | "help" => SettingsPage::About,
        _ => SettingsPage::General,
    }
}

/// The address of one of Chromium's diagnostic pages by its name, if it is one.
pub fn diagnostic_url(name: &str) -> Option<String> {
    DIAGNOSTIC_PAGES.contains(&name).then(|| format!("chrome://{name}/"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn map_default(s: &str) -> Target {
        map(s, &Internal::default())
    }

    #[test]
    fn chrome_pages_become_axion_pages() {
        assert_eq!(map_default("chrome://flags"), Target::Page(Page::Flags));
        assert_eq!(map_default("chrome://flags/#enable-x"), Target::Page(Page::Flags));
        assert_eq!(map_default("CHROME://Extensions/"), Target::Page(Page::Extensions));
        assert_eq!(map_default("chrome://extensions/shortcuts"), Target::Page(Page::Shortcuts));
        assert_eq!(map_default("chrome://bookmarks/?id=3"), Target::Page(Page::Bookmarks));
        assert_eq!(map_default("chrome://version"), Target::Page(Page::About));
        assert_eq!(map_default("about:version"), Target::Page(Page::About));
        assert_eq!(map_default("chrome:components"), Target::Page(Page::Components));
        assert_eq!(map_default("chrome://history"), Target::History);
        assert_eq!(map_default("chrome://downloads/"), Target::Downloads);
        assert_eq!(map_default("chrome://newtab"), Target::NewTab);
        assert_eq!(map_default("chrome://"), Target::Page(Page::About));
    }

    #[test]
    fn settings_sub_pages_pick_a_settings_page() {
        assert_eq!(map_default("chrome://settings"), Target::Settings(SettingsPage::General));
        assert_eq!(map_default("chrome://settings/privacy"), Target::Settings(SettingsPage::Privacy));
        assert_eq!(map_default("chrome://settings/passwords"), Target::Settings(SettingsPage::Passwords));
        assert_eq!(map_default("chrome://settings/clearBrowserData"), Target::Settings(SettingsPage::Data));
        assert_eq!(map_default("chrome://settings/system"), Target::Settings(SettingsPage::Hardware));
        assert_eq!(map_default("chrome://settings/help"), Target::Settings(SettingsPage::About));
        assert_eq!(map_default("chrome://settings/somethingNew"), Target::Settings(SettingsPage::General));
    }

    #[test]
    fn diagnostic_pages_pass_through_while_allowed() {
        assert_eq!(map_default("chrome://gpu"), Target::Chromium("chrome://gpu".into()));
        assert_eq!(map_default("chrome://net-export/"), Target::Chromium("chrome://net-export/".into()));
        let off = Internal { allow_diagnostic_pages: false, ..Internal::default() };
        assert_eq!(map("chrome://gpu", &off), Target::Page(Page::About));
    }

    #[test]
    fn everything_else_is_left_alone() {
        assert_eq!(map_default("https://example.com/chrome://flags"), Target::Unchanged);
        assert_eq!(map_default("about:blank"), Target::Unchanged);
        assert_eq!(map_default("about:"), Target::Unchanged);
        assert_eq!(map_default("axion://home/"), Target::Unchanged);
        assert_eq!(map_default("chrome://dino"), Target::Unchanged);
        assert_eq!(map_default("example.com"), Target::Unchanged);
        let off = Internal { map_chrome_urls: false, ..Internal::default() };
        assert_eq!(map("chrome://flags", &off), Target::Unchanged);
    }

    #[test]
    fn diagnostics_are_looked_up_by_name() {
        assert_eq!(diagnostic_url("gpu").as_deref(), Some("chrome://gpu/"));
        assert_eq!(diagnostic_url("settings"), None);
        assert_eq!(diagnostic_url("../x"), None);
    }
}
