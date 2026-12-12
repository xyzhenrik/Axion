//! The History panel: entries grouped by the day they were last visited (newest first), with
//! headings like Safari's ("Today", "Yesterday", "Saturday, 24 October").

use axion_i18n::tr;
use axion_store::HistoryEntry;
use jiff::Timestamp;
use jiff::civil::Date;
use jiff::tz::TimeZone;

use crate::chrome::PanelItem;
use crate::url::display_host;

/// The panel rows for `entries` (newest first), each day starting with its heading.
pub fn panel_items(entries: Vec<HistoryEntry>, now: i64) -> Vec<PanelItem> {
    let tz = TimeZone::system();
    let today = local_date(now, &tz);
    let mut current: Option<Date> = None;
    entries
        .into_iter()
        .map(|entry| {
            let day = local_date(entry.last_visit, &tz);
            let section = (current != day)
                .then(|| day.map_or_else(|| tr("Earlier").to_owned(), |d| day_label(d, today)));
            current = day;
            PanelItem {
                detail: display_host(&entry.url),
                title: entry.title,
                url: entry.url,
                section,
                deletable: true,
                ..PanelItem::default()
            }
        })
        .collect()
}

/// A number that is the same for every instant of one local day (and grows with the days).
pub(crate) fn day_key(unix: i64, tz: &TimeZone) -> i64 {
    local_date(unix, tz)
        .map_or(i64::MIN, |d| i64::from(d.year()) * 10_000 + i64::from(d.month()) * 100 + i64::from(d.day()))
}

pub(crate) fn local_date(unix: i64, tz: &TimeZone) -> Option<Date> {
    Some(Timestamp::from_second(unix).ok()?.to_zoned(tz.clone()).date())
}

/// "Today", "Yesterday", "Saturday, 24 October", or with the year when it isn't this year.
pub(crate) fn day_label(day: Date, today: Option<Date>) -> String {
    if let Some(today) = today {
        if day == today {
            return tr("Today").into();
        }
        if today.yesterday().ok() == Some(day) {
            return tr("Yesterday").into();
        }
        if day.year() == today.year() {
            return day.strftime("%A, %-d %B").to_string();
        }
    }
    day.strftime("%A, %-d %B %Y").to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use jiff::civil::date;

    #[test]
    fn labels_days() {
        let today = date(2026, 10, 25);
        assert_eq!(day_label(today, Some(today)), "Today");
        assert_eq!(day_label(date(2026, 10, 24), Some(today)), "Yesterday");
        assert_eq!(day_label(date(2026, 10, 23), Some(today)), "Friday, 23 October");
        assert_eq!(day_label(date(2025, 12, 31), Some(today)), "Wednesday, 31 December 2025");
    }

    /// Local noon of a day.
    fn noon_of(d: Date) -> i64 {
        d.at(12, 0, 0, 0).to_zoned(TimeZone::system()).map_or(0, |z| z.timestamp().as_second())
    }

    /// A seeded history: 60 days from 20 Nov 2026 back over a month and a year boundary, with days
    /// of no visit, days with one and with many, and pages that were visited again later.
    #[test]
    fn the_seeded_history_lists_every_day_once_newest_first() {
        use std::collections::BTreeSet;
        let tz = TimeZone::system();
        let today = date(2027, 1, 20);
        let now = noon_of(today) + 3_600;
        let store = axion_store::Store::in_memory().expect("store");
        let mut visited_days = BTreeSet::new();
        for back in 0..60i64 {
            let day = today.checked_add(jiff::Span::new().days(-back)).expect("date");
            // Every third day has no visit; the others have 1 to 40 visits.
            if back % 3 == 2 {
                continue;
            }
            visited_days.insert(day);
            let visits = if back % 5 == 0 { 40 } else { 1 + back % 4 };
            for v in 0..visits {
                // Page 0 is visited every day, the others are new each day.
                let page = if v == 0 { 0 } else { back * 100 + v };
                store
                    .record_visit(&format!("https://site.example/{page}"), "T", noon_of(day) - v * 60)
                    .expect("visit");
            }
        }
        let entries = store.history_by_day("", 100_000, &|at| day_key(at, &tz)).expect("list");
        let items = panel_items(entries.clone(), now);
        // Every day with visits has exactly one heading, and the headings descend.
        let headings: Vec<&str> = items.iter().filter_map(|i| i.section.as_deref()).collect();
        assert_eq!(headings.len(), visited_days.len(), "a heading per visited day, none for empty days");
        assert_eq!(headings[0], "Today");
        assert_eq!(headings[1], "Yesterday");
        let days: Vec<Date> = entries.iter().filter_map(|e| local_date(e.last_visit, &tz)).collect();
        assert!(days.windows(2).all(|w| w[0] >= w[1]), "newest first");
        let distinct: BTreeSet<Date> = days.iter().copied().collect();
        assert_eq!(distinct, visited_days);
        // The page seen every day shows under each day, once per day.
        for day in &visited_days {
            let n = entries
                .iter()
                .filter(|e| e.url.ends_with("/0") && local_date(e.last_visit, &tz) == Some(*day))
                .count();
            assert_eq!(n, 1, "{day}");
        }
        // A cut-off list ends on whole rows and agrees with the start of the full one.
        let cut = store.history_by_day("", 25, &|at| day_key(at, &tz)).expect("list");
        assert_eq!(cut, entries[..25]);
    }

    #[test]
    fn day_keys_follow_the_calendar_across_month_and_year_ends() {
        let tz = TimeZone::system();
        let key = |d: Date| day_key(noon_of(d), &tz);
        assert!(key(date(2026, 12, 31)) < key(date(2027, 1, 1)));
        assert!(key(date(2027, 1, 31)) < key(date(2027, 2, 1)));
        assert_eq!(
            day_key(noon_of(date(2027, 3, 5)) - 3_600, &tz),
            day_key(noon_of(date(2027, 3, 5)) + 3_600, &tz)
        );
        assert_ne!(day_key(noon_of(date(2027, 3, 5)) + 13 * 3_600, &tz), key(date(2027, 3, 5)));
    }

    #[test]
    fn groups_entries_by_day() {
        let entry = |url: &str, at: i64| HistoryEntry {
            url: url.into(),
            title: String::new(),
            visit_count: 1,
            last_visit: at,
        };
        let tz = TimeZone::system();
        // Noon of a fixed day in local time, so the test doesn't depend on the clock.
        let noon = date(2026, 10, 25).at(12, 0, 0, 0).to_zoned(tz).map_or(0, |z| z.timestamp().as_second());
        let items = panel_items(
            vec![
                entry("https://a/", noon),
                entry("https://b/", noon - 60),
                entry("https://c/", noon - 86_400),
            ],
            noon,
        );
        let sections: Vec<Option<&str>> = items.iter().map(|i| i.section.as_deref()).collect();
        assert_eq!(sections, [Some("Today"), None, Some("Yesterday")]);
        assert!(items.iter().all(|i| i.deletable));
    }
}
