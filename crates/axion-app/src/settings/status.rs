//! Inline status of a settings action: what a button did, shown in its own row (there are no
//! toasts). Relative times ("Updated 3 minutes ago") and the filter lists' update state.

use axion_i18n::{tr, tr_fmt, tr_n};
use axion_shields::UpdateStatus;

/// How long ago something was, in the units a row shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ago {
    JustNow,
    Minutes(u64),
    Hours(u64),
    Days(u64),
}

/// `then` as seen at `now` (both unix seconds; a time in the future counts as just now).
pub fn ago(now: u64, then: u64) -> Ago {
    let secs = now.saturating_sub(then);
    match secs {
        0..=44 => Ago::JustNow,
        45..=3_599 => Ago::Minutes((secs / 60).max(1)),
        3_600..=86_399 => Ago::Hours(secs / 3_600),
        _ => Ago::Days(secs / 86_400),
    }
}

impl Ago {
    /// "Updated just now", "Updated 3 minutes ago", ...
    pub fn updated(self) -> String {
        match self {
            Ago::JustNow => tr("Updated just now").to_owned(),
            Ago::Minutes(n) => tr_n("Updated {n} minute ago", "Updated {n} minutes ago", n as usize),
            Ago::Hours(n) => tr_n("Updated {n} hour ago", "Updated {n} hours ago", n as usize),
            Ago::Days(n) => tr_n("Updated {n} day ago", "Updated {n} days ago", n as usize),
        }
    }

    /// "Cleared just now", "Cleared 3 minutes ago", ...
    pub fn cleared(self) -> String {
        match self {
            Ago::JustNow => tr("Cleared just now").to_owned(),
            Ago::Minutes(n) => tr_n("Cleared {n} minute ago", "Cleared {n} minutes ago", n as usize),
            Ago::Hours(n) => tr_n("Cleared {n} hour ago", "Cleared {n} hours ago", n as usize),
            Ago::Days(n) => tr_n("Cleared {n} day ago", "Cleared {n} days ago", n as usize),
        }
    }

    /// "Reset just now", "Reset 3 minutes ago", ...
    pub fn reset(self) -> String {
        match self {
            Ago::JustNow => tr("Reset just now").to_owned(),
            Ago::Minutes(n) => tr_n("Reset {n} minute ago", "Reset {n} minutes ago", n as usize),
            Ago::Hours(n) => tr_n("Reset {n} hour ago", "Reset {n} hours ago", n as usize),
            Ago::Days(n) => tr_n("Reset {n} day ago", "Reset {n} days ago", n as usize),
        }
    }
}

/// What the filter lists row knows: the update's state, when the lists were last compiled
/// and when each configured list was last downloaded.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FilterListsView {
    pub status: UpdateStatus,
    pub updated_at: Option<u64>,
    pub list_times: Vec<Option<u64>>,
    /// The redirect resources and scriptlets Shields has.
    pub resources: axion_shields::ResourceInfo,
}

/// What the Safe Browsing rows know: the update's state, when the lists were last downloaded
/// and what is loaded of each list.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SafeListsView {
    pub status: axion_safebrowsing::UpdateStatus,
    pub updated_at: Option<u64>,
    pub lists: Vec<axion_safebrowsing::ListInfo>,
}

/// The update row's text and whether it is an error, for `now`.
pub fn safe_status_text(view: &SafeListsView, now: u64) -> (String, bool) {
    use axion_safebrowsing::UpdateStatus as S;
    match &view.status {
        S::Running => (tr("Updating…").to_owned(), false),
        S::Failed { failed } => (could_not_reach(failed), true),
        S::Done { failed, .. } if !failed.is_empty() => (could_not_reach(failed), true),
        S::Done { at, .. } => (ago(now, *at).updated(), false),
        S::Idle => match view.updated_at {
            Some(at) => (ago(now, at).updated(), false),
            None => (tr("Not updated yet").to_owned(), false),
        },
    }
}

/// "Resources: 51 scriptlets, 49 redirect resources (uBlock Origin 1.77.4)" (nothing before
/// the resources are loaded).
pub fn resources_status_text(info: &axion_shields::ResourceInfo) -> Option<String> {
    (info.scriptlets + info.redirects > 0).then(|| {
        tr_fmt!(
            "Resources: {scriptlets} scriptlets, {redirects} redirect resources ({version})",
            scriptlets = info.scriptlets,
            redirects = info.redirects,
            version = info.version
        )
    })
}

/// The row's text and whether it is an error, for `now`.
pub fn filter_status_text(view: &FilterListsView, now: u64) -> (String, bool) {
    match &view.status {
        UpdateStatus::Running => (tr("Updating…").to_owned(), false),
        UpdateStatus::Failed { failed } => (could_not_reach(failed), true),
        UpdateStatus::Done { failed, .. } if !failed.is_empty() => (could_not_reach(failed), true),
        UpdateStatus::Done { at, .. } => (ago(now, *at).updated(), false),
        UpdateStatus::Idle => match view.updated_at {
            Some(at) => (ago(now, at).updated(), false),
            None => (tr("Not updated yet").to_owned(), false),
        },
    }
}

/// "Could not reach easylist.to" (more lists: "... and 2 more").
fn could_not_reach(failed: &[String]) -> String {
    let host = failed.first().map(|u| crate::url::display_host(u)).filter(|h| !h.is_empty());
    match (host, failed.len()) {
        (Some(host), 1) => tr_fmt!("Could not reach {host}", host = host),
        (Some(host), n) => tr_fmt!("Could not reach {host} and {n} more", host = host, n = n - 1),
        (None, _) => tr("The filter lists could not be saved").to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn relative_time_buckets() {
        assert_eq!(ago(1000, 1000), Ago::JustNow);
        assert_eq!(ago(1000, 970), Ago::JustNow);
        assert_eq!(ago(1000, 2000), Ago::JustNow);
        assert_eq!(ago(1000, 1000 - 60), Ago::Minutes(1));
        assert_eq!(ago(10_000, 10_000 - 180), Ago::Minutes(3));
        assert_eq!(ago(10_000, 10_000 - 3_600), Ago::Hours(1));
        assert_eq!(ago(1_000_000, 1_000_000 - 2 * 86_400), Ago::Days(2));
    }

    #[test]
    fn relative_time_text() {
        assert_eq!(Ago::JustNow.updated(), "Updated just now");
        assert_eq!(Ago::Minutes(1).updated(), "Updated 1 minute ago");
        assert_eq!(Ago::Minutes(3).updated(), "Updated 3 minutes ago");
        assert_eq!(Ago::Hours(2).cleared(), "Cleared 2 hours ago");
    }

    #[test]
    fn the_resources_line_names_the_counts() {
        let mut info = axion_shields::ResourceInfo::default();
        assert_eq!(resources_status_text(&info), None);
        info = axion_shields::ResourceInfo {
            scriptlets: 51,
            redirects: 49,
            version: "uBlock Origin 1.77.4".into(),
        };
        assert_eq!(
            resources_status_text(&info).as_deref(),
            Some("Resources: 51 scriptlets, 49 redirect resources (uBlock Origin 1.77.4)")
        );
    }

    #[test]
    fn the_status_text_follows_the_state() {
        let mut view = FilterListsView::default();
        assert_eq!(filter_status_text(&view, 1000), ("Not updated yet".into(), false));
        view.updated_at = Some(1000 - 600);
        assert_eq!(filter_status_text(&view, 1000), ("Updated 10 minutes ago".into(), false));
        view.status = UpdateStatus::Running;
        assert_eq!(filter_status_text(&view, 1000), ("Updating…".into(), false));
        view.status = UpdateStatus::Done { at: 995, failed: Vec::new() };
        assert_eq!(filter_status_text(&view, 1000), ("Updated just now".into(), false));
        view.status =
            UpdateStatus::Failed { failed: vec!["https://easylist.to/easylist/easylist.txt".into()] };
        assert_eq!(filter_status_text(&view, 1000), ("Could not reach easylist.to".into(), true));
        view.status =
            UpdateStatus::Done { at: 995, failed: vec!["https://a.org/x".into(), "https://b.org/y".into()] };
        assert_eq!(filter_status_text(&view, 1000), ("Could not reach a.org and 1 more".into(), true));
    }
}
