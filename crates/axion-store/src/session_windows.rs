//! The session's windows besides the first (one process, several windows): each one is a JSON
//! document in `session_windows` (its tabs, groups, fold flag and place). The first window's
//! tabs stay in `session_tabs`/`session_groups`, so an older build still restores that one.

use rusqlite::params;
use serde_json::{Value, json};

use crate::{Result, SessionEntry, SessionGroup, SessionHistory, SessionTab, Store};

/// A window of the session besides the first: its tabs and groups (ids are the window's own)
/// and where it was.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SessionWindow {
    pub tabs: Vec<SessionTab>,
    /// Index into `tabs` of the active one.
    pub active: usize,
    pub groups: Vec<SessionGroup>,
    /// The tabs outside every group are folded in its sidebar.
    pub folded: bool,
    /// Where it was on the screen; `None`: unknown (the window cascades from the first).
    pub bounds: Option<WindowBounds>,
}

/// A window's place: outer position (physical px; `None` where the display server does not
/// tell it, Wayland) and inner size (logical px).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct WindowBounds {
    pub x: Option<i32>,
    pub y: Option<i32>,
    pub width: u32,
    pub height: u32,
    pub maximized: bool,
}

fn str_of(value: &Value, key: &str) -> String {
    value.get(key).and_then(Value::as_str).unwrap_or_default().to_owned()
}

fn bool_of(value: &Value, key: &str) -> bool {
    value.get(key).and_then(Value::as_bool).unwrap_or(false)
}

impl SessionTab {
    pub(crate) fn to_json(&self) -> Value {
        let mut value = json!({
            "url": self.url, "title": self.title, "last_viewed": self.last_viewed,
            "group": self.group, "pinned": self.pinned, "set_active": self.set_active,
        });
        if let (Some(history), Some(map)) = (&self.history, value.as_object_mut()) {
            map.insert("history".to_owned(), history.to_json());
        }
        value
    }

    fn from_json(value: &Value) -> Option<Self> {
        Some(Self {
            url: value.get("url")?.as_str()?.to_owned(),
            title: str_of(value, "title"),
            last_viewed: value.get("last_viewed").and_then(Value::as_i64).unwrap_or(0),
            group: value.get("group").and_then(Value::as_u64).and_then(|g| u32::try_from(g).ok()),
            pinned: bool_of(value, "pinned"),
            set_active: bool_of(value, "set_active"),
            history: value.get("history").and_then(SessionHistory::from_json),
        })
    }
}

impl SessionHistory {
    /// The list as JSON: `{"current": n, "entries": [[url, title], ...]}`.
    pub(crate) fn to_json(&self) -> Value {
        let entries: Vec<Value> = self.entries.iter().map(|e| json!([e.url, e.title])).collect();
        json!({ "current": self.current, "entries": entries })
    }

    /// A list read back from [`Self::to_json`]; `None` when it is not one or is empty.
    pub(crate) fn from_json(value: &Value) -> Option<Self> {
        let entries: Vec<SessionEntry> = value
            .get("entries")?
            .as_array()?
            .iter()
            .map(|e| {
                let pair = e.as_array()?;
                let url = pair.first()?.as_str()?.to_owned();
                let title = pair.get(1).and_then(Value::as_str).unwrap_or_default().to_owned();
                Some(SessionEntry { url, title })
            })
            .collect::<Option<_>>()?;
        let current = usize::try_from(value.get("current")?.as_u64()?).ok()?;
        (current < entries.len()).then_some(Self { entries, current })
    }

    /// A list from the `session_tabs.history` column (empty: none).
    pub(crate) fn parse(text: &str) -> Option<Self> {
        if text.is_empty() {
            return None;
        }
        serde_json::from_str::<Value>(text).ok().as_ref().and_then(Self::from_json)
    }
}

impl SessionGroup {
    pub(crate) fn to_json(&self) -> Value {
        json!({
            "id": self.id, "name": self.name, "color": self.color, "collapsed": self.collapsed,
            "position": self.position, "icon": self.icon,
        })
    }

    fn from_json(value: &Value) -> Option<Self> {
        let color = str_of(value, "color");
        Some(Self {
            id: u32::try_from(value.get("id")?.as_u64()?).ok()?,
            name: str_of(value, "name"),
            color: if color.is_empty() { "blue".to_owned() } else { color },
            collapsed: bool_of(value, "collapsed"),
            position: value.get("position").and_then(Value::as_i64).unwrap_or(0),
            icon: str_of(value, "icon"),
        })
    }
}

impl SessionWindow {
    /// The window as JSON (the `session_windows.state` column and recovery dumps).
    pub fn to_json(&self) -> Value {
        let tabs: Vec<_> = self.tabs.iter().map(SessionTab::to_json).collect();
        let groups: Vec<_> = self.groups.iter().map(SessionGroup::to_json).collect();
        let bounds = self.bounds.map(
            |b| json!({ "x": b.x, "y": b.y, "width": b.width, "height": b.height, "maximized": b.maximized }),
        );
        json!({ "active": self.active, "tabs": tabs, "groups": groups, "folded": self.folded, "bounds": bounds })
    }

    /// A window read back from [`Self::to_json`]; `None` when the document is not one.
    pub fn from_json(value: &Value) -> Option<Self> {
        let tabs =
            value.get("tabs")?.as_array()?.iter().map(SessionTab::from_json).collect::<Option<Vec<_>>>()?;
        let groups = value
            .get("groups")?
            .as_array()?
            .iter()
            .map(SessionGroup::from_json)
            .collect::<Option<Vec<_>>>()?;
        let bounds = value.get("bounds").filter(|b| !b.is_null()).and_then(|b| {
            let int = |k: &str| b.get(k).and_then(Value::as_i64).and_then(|v| i32::try_from(v).ok());
            let size = |k: &str| b.get(k).and_then(Value::as_u64).and_then(|v| u32::try_from(v).ok());
            Some(WindowBounds {
                x: int("x"),
                y: int("y"),
                width: size("width")?,
                height: size("height")?,
                maximized: bool_of(b, "maximized"),
            })
        });
        let active = value.get("active").and_then(Value::as_u64).and_then(|a| usize::try_from(a).ok());
        Some(Self { active: active.unwrap_or(0), tabs, groups, folded: bool_of(value, "folded"), bounds })
    }
}

impl Store {
    /// Replaces the saved other windows (inside the caller's transaction).
    pub(crate) fn write_session_windows(
        tx: &rusqlite::Transaction<'_>,
        windows: &[SessionWindow],
    ) -> Result<()> {
        tx.execute("DELETE FROM session_windows", [])?;
        let mut insert = tx.prepare("INSERT INTO session_windows (position, state) VALUES (?1, ?2)")?;
        for (i, window) in windows.iter().enumerate() {
            insert.execute(params![i as i64, window.to_json().to_string()])?;
        }
        Ok(())
    }

    /// The session's other windows, in the order they opened. A row that is not a window
    /// document is skipped (logged): it never makes the whole session unreadable.
    pub fn session_windows(&self) -> Result<Vec<SessionWindow>> {
        let mut stmt = self.conn.prepare("SELECT state FROM session_windows ORDER BY position")?;
        let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
        let mut out = Vec::new();
        for row in rows {
            let text = row?;
            let parsed = serde_json::from_str::<Value>(&text).ok();
            match parsed.as_ref().and_then(SessionWindow::from_json) {
                Some(window) => out.push(window),
                None => tracing::warn!("a saved window of the session could not be read; skipped"),
            }
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tab(url: &str, group: Option<u32>) -> SessionTab {
        SessionTab {
            url: url.into(),
            title: format!("T {url}"),
            last_viewed: 7,
            group,
            pinned: group.is_none(),
            set_active: true,
            history: group.map(|_| SessionHistory {
                entries: vec![
                    SessionEntry { url: "https://b.example/old".into(), title: "Old".into() },
                    SessionEntry { url: url.into(), title: String::new() },
                ],
                current: 1,
            }),
        }
    }

    fn window(n: u32) -> SessionWindow {
        SessionWindow {
            tabs: vec![tab(&format!("https://w{n}.example/a"), None), tab("https://b.example", Some(1))],
            active: 1,
            groups: vec![SessionGroup {
                id: 1,
                name: format!("G{n}"),
                color: "green".into(),
                collapsed: false,
                position: 3,
                icon: "star".into(),
            }],
            folded: n.is_multiple_of(2),
            bounds: (n != 2).then_some(WindowBounds {
                x: Some(10 * n as i32),
                y: None,
                width: 900,
                height: 700,
                maximized: n == 3,
            }),
        }
    }

    #[test]
    fn windows_round_trip_with_the_first_windows_tabs() {
        let s = Store::in_memory().unwrap();
        let first = [tab("https://first.example", None)];
        let windows = [window(1), window(2), window(3)];
        s.save_session_windows(&first, 0, &[], &[("k", Some("1"))], &windows).unwrap();
        let state = s.read_session_state(&["k"]).unwrap();
        assert_eq!(state.tabs, first);
        assert_eq!(state.windows, windows);
        assert_eq!(state.meta, [Some("1".to_owned())]);
        // A save without other windows removes them (the windows were closed).
        s.save_session_state(&first, 0, &[], &[]).unwrap();
        assert!(s.session_windows().unwrap().is_empty());
        assert!(!s.read_session_state(&[]).unwrap().is_empty());
    }

    #[test]
    fn a_damaged_window_row_is_skipped_not_fatal() {
        let s = Store::in_memory().unwrap();
        s.save_session_windows(&[], 0, &[], &[], &[window(1)]).unwrap();
        s.conn.execute("INSERT INTO session_windows (position, state) VALUES (5, 'not json')", []).unwrap();
        assert_eq!(s.session_windows().unwrap(), [window(1)]);
        // Only other windows saved: the session is not empty.
        assert!(!s.read_session_state(&[]).unwrap().is_empty());
    }
}
