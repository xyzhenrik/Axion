//! Axion's own pages besides the start page: the task manager, bookmark manager, flags,
//! extensions manager, keyboard shortcuts, About and Components (`axion://tasks/`,
//! `axion://bookmarks/` ...), and the mapping of Chrome's `chrome://` addresses onto them.
//!
//! The pages are small HTML apps served by [`Hub`] through the engine's internal-pages
//! mechanism (see `axion_engine::internal` for the security model). A page pulls its data as
//! JSON from `/api/data`, which the browser keeps current (see `browser/internal_pages.rs`),
//! and posts its actions to `/api/message`. Everything the pages show is translated here, in
//! Rust, and handed to the page as a table of strings.

use std::collections::HashMap;
use std::sync::{Arc, PoisonError, RwLock};

use axion_engine::{InternalPages, InternalRequest, InternalResponse};

pub mod about;
pub mod bookmark_manager;
pub mod chrome_urls;
pub mod crashed;
pub mod error_page;
pub mod extensions_page;
pub mod flags;
pub mod shortcuts;
pub mod task_manager;
pub mod warning;

const CSS: &str = include_str!("internal.css");
const SHARED_JS: &str = include_str!("internal.js");

/// A page of Axion's own.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Page {
    Tasks,
    Bookmarks,
    Flags,
    Extensions,
    Shortcuts,
    About,
    Components,
    Drm,
    /// The Safe Browsing warning (see `warning.rs`).
    Warning,
    /// "This page crashed" (see `crashed.rs`).
    Crashed,
    /// "Can't open page" (see `error_page.rs`).
    Error,
}

impl Page {
    pub const ALL: [Page; 11] = [
        Page::Tasks,
        Page::Bookmarks,
        Page::Flags,
        Page::Extensions,
        Page::Shortcuts,
        Page::About,
        Page::Components,
        Page::Drm,
        Page::Warning,
        Page::Crashed,
        Page::Error,
    ];

    /// The `axion://<host>/` host.
    pub fn host(self) -> &'static str {
        match self {
            Page::Tasks => "tasks",
            Page::Bookmarks => "bookmarks",
            Page::Flags => "flags",
            Page::Extensions => "extensions",
            Page::Shortcuts => "shortcuts",
            Page::About => "about",
            Page::Components => "components",
            Page::Drm => "drm",
            Page::Warning => axion_safebrowsing::page::HOST,
            Page::Crashed => crashed::HOST,
            Page::Error => error_page::HOST,
        }
    }

    pub fn from_host(host: &str) -> Option<Page> {
        Page::ALL.into_iter().find(|p| p.host().eq_ignore_ascii_case(host))
    }

    pub fn url(self) -> String {
        format!("axion://{}/", self.host())
    }

    /// Pages that show or change the account's data are not served to private tabs.
    pub fn private_allowed(self) -> bool {
        matches!(
            self,
            Page::Tasks | Page::Shortcuts | Page::About | Page::Warning | Page::Crashed | Page::Error
        )
    }

    fn script(self) -> &'static str {
        match self {
            Page::Tasks => include_str!("tasks.js"),
            Page::Bookmarks => include_str!("bookmarks.js"),
            Page::Flags => include_str!("flags.js"),
            Page::Extensions => include_str!("extensions.js"),
            Page::Shortcuts => include_str!("shortcuts.js"),
            Page::About | Page::Components => include_str!("info.js"),
            Page::Drm => concat!(include_str!("info.js"), "\n", include_str!("drm.js")),
            Page::Warning => include_str!("warning.js"),
            Page::Crashed => include_str!("crashed.js"),
            Page::Error => error_page::SCRIPT,
        }
    }

    /// The page's title and the texts its script uses (key, translation).
    pub fn strings(self) -> Vec<(&'static str, String)> {
        match self {
            Page::Tasks => task_manager::strings(),
            Page::Bookmarks => bookmark_manager::strings(),
            Page::Flags => flags::strings(),
            Page::Extensions => extensions_page::strings(),
            Page::Shortcuts => shortcuts::strings(),
            Page::About => about::strings(Page::About),
            Page::Components => about::strings(Page::Components),
            Page::Drm => about::strings(Page::Drm),
            Page::Warning => warning::strings(),
            Page::Crashed => crashed::strings(),
            Page::Error => error_page::strings(),
        }
    }
}

/// The page an `axion://` address shows.
pub fn page_of_url(url: &str) -> Option<Page> {
    let (host, _, _) = axion_engine::internal::split_internal_url(url)?;
    Page::from_host(host)
}

/// How the pages look: Axion's accent and language.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Theme {
    pub accent: String,
    pub language: String,
}

impl Default for Theme {
    fn default() -> Self {
        Self { accent: "#0A84FF".to_owned(), language: "en".to_owned() }
    }
}

/// Serves the pages and holds the data the browser last published for them.
#[derive(Default)]
pub struct Hub {
    data: RwLock<HashMap<&'static str, String>>,
    theme: RwLock<Theme>,
}

impl Hub {
    /// Stores a page's data; whether it differs from what was there.
    pub fn publish(&self, page: Page, json: String) -> bool {
        let mut data = self.data.write().unwrap_or_else(PoisonError::into_inner);
        if data.get(page.host()) == Some(&json) {
            return false;
        }
        data.insert(page.host(), json);
        true
    }

    pub fn set_theme(&self, theme: Theme) {
        *self.theme.write().unwrap_or_else(PoisonError::into_inner) = theme;
    }

    fn theme(&self) -> Theme {
        self.theme.read().unwrap_or_else(PoisonError::into_inner).clone()
    }

    fn shell(&self, page: Page) -> String {
        let theme = self.theme();
        let mut strings: serde_json::Map<String, serde_json::Value> =
            page.strings().into_iter().map(|(k, v)| (k.to_owned(), serde_json::Value::String(v))).collect();
        let title = strings.get("__title").and_then(|v| v.as_str()).unwrap_or("Axion").to_owned();
        strings.entry("__title".to_owned()).or_insert_with(|| serde_json::Value::String(title.clone()));
        // `<` never appears raw inside the script element.
        let json = serde_json::Value::Object(strings).to_string().replace('<', "\\u003c");
        format!(
            "<!doctype html><html lang=\"{lang}\"><head><meta charset=\"utf-8\">\
<meta name=\"color-scheme\" content=\"light dark\"><title>{title}</title>\
<link rel=\"stylesheet\" href=\"/internal.css\"></head><body>\
<script type=\"application/json\" id=\"i18n\">{json}</script><script src=\"/internal.js\"></script></body></html>",
            lang = escape(&theme.language),
            title = escape(&title),
        )
    }

    fn css(&self) -> String {
        page_css(&self.theme().accent)
    }
}

/// The stylesheet of the pages with `accent` (a `#RRGGBB[AA]` colour from the settings; anything
/// else is dropped for the default).
pub fn page_css(accent: &str) -> String {
    let accent = if accent.starts_with('#') && accent[1..].chars().all(|c| c.is_ascii_hexdigit()) {
        accent.to_owned()
    } else {
        Theme::default().accent
    };
    format!(":root{{--accent:{accent}}}\n{CSS}")
}

fn escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

impl InternalPages for Hub {
    fn serve(&self, request: &InternalRequest<'_>) -> Option<InternalResponse> {
        let page = Page::from_host(request.host)?;
        if request.private && !page.private_allowed() {
            return None;
        }
        Some(match request.path {
            "/" | "/index.html" => InternalResponse::ok("text/html", self.shell(page)),
            "/internal.css" => InternalResponse::ok("text/css", self.css()),
            "/internal.js" => InternalResponse::ok("text/javascript", SHARED_JS),
            "/page.js" => InternalResponse::ok("text/javascript", page.script()),
            "/api/data" => {
                let data = self.data.read().unwrap_or_else(PoisonError::into_inner);
                InternalResponse::ok("application/json", data.get(page.host())?.clone())
            }
            _ => return None,
        })
    }
}

/// What the browser keeps for the pages between frames.
pub struct State {
    pub hub: Arc<Hub>,
    /// The flags settings this run started with (changes apply after a restart).
    pub started_flags: axion_config::Internal,
    /// Reads the processes while a task manager is open.
    pub processes: axion_tabs::ProcessMonitor,
}

impl State {
    pub fn new(config: &axion_config::Config) -> Self {
        Self {
            hub: Arc::new(Hub::default()),
            started_flags: config.internal.clone(),
            processes: axion_tabs::ProcessMonitor::start(std::time::Duration::from_millis(u64::from(
                config.internal.refresh_interval_ms(),
            ))),
        }
    }
}

/// A short, valid page for tests.
#[cfg(test)]
fn request<'a>(host: &'a str, path: &'a str, private: bool) -> InternalRequest<'a> {
    InternalRequest { host, path, query: "", private, from_own_page: true }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hosts_map_to_pages_and_back() {
        for page in Page::ALL {
            assert_eq!(Page::from_host(page.host()), Some(page));
            assert_eq!(page_of_url(&page.url()), Some(page));
        }
        assert_eq!(Page::from_host("home"), None);
        assert_eq!(Page::from_host("TASKS"), Some(Page::Tasks));
        assert_eq!(page_of_url("axion://tasks/#x"), Some(Page::Tasks));
        assert_eq!(page_of_url("https://tasks/"), None);
    }

    #[test]
    fn serves_every_page_with_its_script_and_strings() {
        let hub = Hub::default();
        for page in Page::ALL {
            let html = hub.serve(&request(page.host(), "/", false)).expect("html");
            let text = String::from_utf8(html.body).expect("utf-8");
            assert!(text.contains("id=\"i18n\"") && text.contains("/internal.js"), "{page:?}");
            assert_eq!(html.mime, "text/html");
            let script = hub.serve(&request(page.host(), "/page.js", false)).expect("script");
            assert!(String::from_utf8(script.body).expect("utf-8").contains("axionPage"), "{page:?}");
            assert!(hub.serve(&request(page.host(), "/api/data", false)).is_none(), "no data yet");
            // Every page names itself.
            assert!(
                !page
                    .strings()
                    .iter()
                    .find(|(k, _)| *k == "__title")
                    .map_or("", |(_, v)| v.as_str())
                    .is_empty()
            );
        }
        assert!(hub.serve(&request("home", "/", false)).is_none());
        assert!(hub.serve(&request("tasks", "/secret", false)).is_none());
    }

    #[test]
    fn data_is_served_after_it_is_published() {
        let hub = Hub::default();
        assert!(hub.publish(Page::Flags, "{\"a\":1}".into()));
        assert!(!hub.publish(Page::Flags, "{\"a\":1}".into()), "unchanged data is not news");
        let response = hub.serve(&request("flags", "/api/data", false)).expect("data");
        assert_eq!(response.mime, "application/json");
        assert_eq!(response.body, b"{\"a\":1}");
        assert!(hub.publish(Page::Flags, "{\"a\":2}".into()));
    }

    #[test]
    fn private_tabs_only_get_the_pages_without_account_data() {
        let hub = Hub::default();
        assert!(hub.serve(&request("tasks", "/", true)).is_some());
        assert!(hub.serve(&request("bookmarks", "/", true)).is_none());
        assert!(hub.serve(&request("extensions", "/", true)).is_none());
        assert!(hub.serve(&request("flags", "/", true)).is_none());
    }

    #[test]
    fn the_theme_reaches_the_pages_and_bad_accents_do_not() {
        let hub = Hub::default();
        hub.set_theme(Theme { accent: "#FF3B30".into(), language: "de".into() });
        let html =
            String::from_utf8(hub.serve(&request("about", "/", false)).expect("html").body).expect("utf-8");
        assert!(html.contains("lang=\"de\""));
        let css = String::from_utf8(hub.serve(&request("about", "/internal.css", false)).expect("css").body)
            .expect("utf-8");
        assert!(css.starts_with(":root{--accent:#FF3B30}"));
        hub.set_theme(Theme { accent: "red;}body{display:none".into(), ..Theme::default() });
        let css = String::from_utf8(hub.serve(&request("about", "/internal.css", false)).expect("css").body)
            .expect("utf-8");
        assert!(css.starts_with(":root{--accent:#0A84FF}"));
    }
}
