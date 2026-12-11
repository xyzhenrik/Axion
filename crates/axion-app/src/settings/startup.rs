//! Settings › Startup & Search › On startup: the start page, the last session's tabs, or
//! specific pages.

use super::*;

/// What opens when Axion starts without addresses on its command line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StartupPlan {
    /// Reopen the last session's tabs (`[tabs] restore_session`).
    Restore,
    /// One tab with the homepage.
    StartPage,
    /// These pages, one tab each.
    Pages(Vec<String>),
}

pub fn startup_plan(config: &Config) -> StartupPlan {
    let startup = &config.preferences.startup;
    let pages: Vec<String> = startup.pages.iter().filter(|p| !p.trim().is_empty()).cloned().collect();
    if startup.open_pages && !pages.is_empty() {
        StartupPlan::Pages(pages)
    } else if config.tabs.restore_session {
        StartupPlan::Restore
    } else {
        StartupPlan::StartPage
    }
}

/// The address of a startup page from what was typed: `example.com` → `https://example.com`.
/// Only web pages and Axion's own pages are accepted.
pub fn clean_page(input: &str) -> Option<String> {
    let input = input.trim();
    if input.is_empty() || input.contains(char::is_whitespace) {
        return None;
    }
    let lower = input.to_ascii_lowercase();
    if lower.starts_with("axion://") || lower.starts_with("http://") || lower.starts_with("https://") {
        let rest = input.split_once("://")?.1;
        return (!rest.is_empty()).then(|| input.to_owned());
    }
    if input.contains("://") || !crate::url::is_address(input) {
        return None;
    }
    crate::url::resolve_input(input, "")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_plan_follows_the_settings() {
        let mut config = Config::default();
        config.tabs.restore_session = true;
        assert_eq!(startup_plan(&config), StartupPlan::Restore);
        config.tabs.restore_session = false;
        assert_eq!(startup_plan(&config), StartupPlan::StartPage);
        config.preferences.startup.open_pages = true;
        assert_eq!(startup_plan(&config), StartupPlan::StartPage, "no page yet");
        config.preferences.startup.pages = vec!["https://a.com/".into(), " ".into(), "https://b.com/".into()];
        assert_eq!(
            startup_plan(&config),
            StartupPlan::Pages(vec!["https://a.com/".into(), "https://b.com/".into()])
        );
    }

    #[test]
    fn pages_are_cleaned() {
        assert_eq!(clean_page("example.com").as_deref(), Some("https://example.com"));
        assert_eq!(clean_page(" https://example.com/a ").as_deref(), Some("https://example.com/a"));
        assert_eq!(clean_page("axion://history/").as_deref(), Some("axion://history/"));
        assert_eq!(clean_page("localhost:3000").as_deref(), Some("http://localhost:3000"));
        assert_eq!(clean_page("javascript:alert(1)"), None);
        assert_eq!(clean_page("file:///etc/passwd"), None);
        assert_eq!(clean_page("ftp://x.org"), None);
        assert_eq!(clean_page("two words"), None);
        assert_eq!(clean_page("https://"), None);
        assert_eq!(clean_page(""), None);
    }
}
