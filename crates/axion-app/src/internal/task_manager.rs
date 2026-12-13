//! `axion://tasks/`: the task manager (Shift+Esc). One row per tab with the memory (PSS) and CPU
//! of the renderer process that shows it, then the browser's own and Chromium's helper
//! processes; "End process" ends a renderer.
//!
//! The processes come from `/proc` (`axion_tabs::ProcessMonitor`); the engine tells which
//! renderer shows which tab by a thread name the renderer sets (`axion_engine::cef::marker`).

use axion_config::Internal;
use axion_engine::ViewId;
use axion_i18n::tr;
use axion_tabs::{Lifecycle, ProcessInfo, ProcessKind};

pub fn strings() -> Vec<(&'static str, String)> {
    let s = |k: &'static str, v: &str| (k, v.to_owned());
    vec![
        s("__title", tr("Task Manager")),
        s("Task Manager", tr("Task Manager")),
        s("Task", tr("Task")),
        s("Memory", tr("Memory")),
        s("CPU", tr("CPU")),
        s("Process ID", tr("Process ID")),
        s("Tabs", tr("Tabs")),
        s("Private", tr("Private")),
        s("End process", tr("End process")),
        s("Cancel", tr("Cancel")),
        s("No tabs.", tr("No tabs.")),
        s("Total browser memory", tr("Total browser memory")),
        s(
            "Proportional memory of Axion and all its processes.",
            tr("Proportional memory of Axion and all its processes."),
        ),
        s("Not available here.", tr("Not available here.")),
        s("Browser and helper processes", tr("Browser and helper processes")),
        s("No processes found.", tr("No processes found.")),
        s(
            "Memory and CPU of every tab and process. Double-click a tab to switch to it.",
            tr("Memory and CPU of every tab and process. Double-click a tab to switch to it."),
        ),
        s(
            "End the process of \"{name}\"? Its page shows as crashed.",
            tr("End the process of \"{name}\"? Its page shows as crashed."),
        ),
        s("state.background", tr("Background")),
        s("state.frozen", tr("Frozen")),
        s("state.discarded", tr("Discarded")),
        s("state.media", tr("Playing media")),
        s("state.shared", tr("Shared process")),
    ]
}

/// What the tab list knows of a tab.
#[derive(Clone, Debug, PartialEq)]
pub struct TabRow {
    pub view: ViewId,
    pub title: String,
    pub url: String,
    pub private: bool,
    pub lifecycle: Lifecycle,
    pub playing_media: bool,
    /// The renderer's thread name for this tab's page (`None`: discarded).
    pub marker: Option<String>,
}

/// The state badge of a tab: nothing for the shown tab.
fn state(tab: &TabRow) -> &'static str {
    match tab.lifecycle {
        Lifecycle::Discarded => "discarded",
        Lifecycle::Frozen => "frozen",
        _ if tab.playing_media => "media",
        Lifecycle::Background => "background",
        Lifecycle::Active => "active",
    }
}

fn label(tab: &TabRow) -> String {
    if tab.private {
        return tr("Private tab").to_owned();
    }
    if !tab.title.trim().is_empty() {
        return tab.title.trim().to_owned();
    }
    let host = crate::url::display_host(&tab.url);
    if host.is_empty() { tr("New tab").to_owned() } else { host }
}

/// A helper's name.
fn helper_title(process: &ProcessInfo) -> String {
    match process.kind {
        ProcessKind::Browser => tr("Browser process").to_owned(),
        ProcessKind::Gpu => tr("GPU process").to_owned(),
        ProcessKind::Network => tr("Network service").to_owned(),
        ProcessKind::Renderer => tr("Renderer process").to_owned(),
        ProcessKind::Utility => {
            // "audio.mojom.AudioService" is "Audio Service" to a reader.
            let name = process.detail.rsplit('.').next().unwrap_or_default();
            if name.is_empty() {
                tr("Utility process").to_owned()
            } else {
                format!("{}: {name}", tr("Utility"))
            }
        }
        ProcessKind::Zygote | ProcessKind::Other => tr("Helper process").to_owned(),
    }
}

/// The process of a tab: the one whose main thread carries the tab's marker.
fn process_of<'a>(processes: &'a [ProcessInfo], tab: &TabRow) -> Option<&'a ProcessInfo> {
    let marker = tab.marker.as_deref()?;
    processes.iter().find(|p| p.comm == marker && p.kind != ProcessKind::Browser)
}

/// The page's data: tab rows (in tab order) and helper rows.
pub fn data_json(
    processes: &[ProcessInfo],
    tabs: &[TabRow],
    total_memory: Option<u64>,
    settings: &Internal,
    notice: Option<&str>,
) -> String {
    let mut rows = Vec::new();
    let mut used = Vec::new();
    let shown: Vec<Option<&ProcessInfo>> = tabs.iter().map(|t| process_of(processes, t)).collect();
    for (tab, process) in tabs.iter().zip(&shown) {
        let shared = process.is_some_and(|p| shown.iter().flatten().filter(|q| q.pid == p.pid).count() > 1);
        if let Some(p) = process {
            used.push(p.pid);
        }
        rows.push(serde_json::json!({
            "id": process.map_or(-i64::from(tab.view.0) - 1, |p| i64::from(p.pid)),
            "pid": process.map(|p| p.pid),
            "group": "tab",
            "title": label(tab),
            "private": tab.private,
            "state": state(tab),
            "shared": shared,
            "view": tab.view.0,
            "mem": process.map(|p| p.pss),
            "cpu": process.map(|p| p.cpu_percent),
            "killable": process.is_some_and(|p| p.kind == ProcessKind::Renderer),
        }));
    }
    if settings.task_manager_show_helpers {
        for p in processes
            .iter()
            .filter(|p| !used.contains(&p.pid) && !matches!(p.kind, ProcessKind::Zygote | ProcessKind::Other))
        {
            rows.push(serde_json::json!({
                "id": p.pid,
                "pid": p.pid,
                "group": "helper",
                "title": helper_title(p),
                "private": false,
                "state": "active",
                "shared": false,
                "view": serde_json::Value::Null,
                "mem": p.pss,
                "cpu": p.cpu_percent,
                // The browser is the window itself; the GPU process holds the graphics context
                // of every page; the other helpers Chromium restarts by itself.
                "killable": p.kind == ProcessKind::Renderer,
            }));
        }
    }
    serde_json::json!({
        "rows": rows,
        "total_memory": total_memory,
        // A line above the lists (translated): e.g. the session is not being saved.
        "notice": notice,
        "confirm": settings.task_manager_confirm_end,
        "show_helpers": settings.task_manager_show_helpers,
        "refresh_ms": settings.refresh_interval_ms(),
    })
    .to_string()
}

/// What the page asks for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Message {
    Load,
    /// End the process with this id.
    End(i64),
    /// Show the tab of this view.
    Activate(u32),
}

pub fn parse(message: &str) -> Option<Message> {
    let v: serde_json::Value = serde_json::from_str(message).ok()?;
    Some(match v.get("action")?.as_str()? {
        "load" => Message::Load,
        "end" => Message::End(v.get("id")?.as_i64()?),
        "activate" => Message::Activate(u32::try_from(v.get("view")?.as_u64()?).ok()?),
        _ => return None,
    })
}

/// The process the browser may end for `id`: it must be in the current reading and a renderer
/// (never the browser, the GPU process or a service Chromium cannot do without). Negative ids
/// (tabs without a process) are never endable.
pub fn endable(processes: &[ProcessInfo], id: i64) -> Option<u32> {
    let pid = u32::try_from(id).ok()?;
    processes.iter().find(|p| p.pid == pid && p.kind == ProcessKind::Renderer).map(|p| p.pid)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn process(pid: u32, kind: ProcessKind, comm: &str, pss: u64) -> ProcessInfo {
        ProcessInfo {
            pid,
            parent: 1,
            kind,
            detail: String::new(),
            comm: comm.into(),
            pss,
            cpu_percent: 1.5,
            threads: 4,
        }
    }

    fn tab(view: u32, lifecycle: Lifecycle, marker: Option<&str>) -> TabRow {
        TabRow {
            view: ViewId(view),
            title: format!("Tab {view}"),
            url: "https://example.com/".into(),
            private: false,
            lifecycle,
            playing_media: false,
            marker: marker.map(str::to_owned),
        }
    }

    fn rows(json: &str) -> Vec<serde_json::Value> {
        serde_json::from_str::<serde_json::Value>(json).expect("json")["rows"]
            .as_array()
            .expect("rows")
            .clone()
    }

    #[test]
    fn tabs_come_first_with_their_renderers_numbers() {
        let processes = [
            process(10, ProcessKind::Browser, "axion", 100),
            process(11, ProcessKind::Gpu, "axion", 50),
            process(12, ProcessKind::Renderer, "axt-7", 300),
            process(13, ProcessKind::Renderer, "axion", 40),
        ];
        let tabs = [tab(1, Lifecycle::Active, Some("axt-7")), tab(2, Lifecycle::Discarded, None)];
        let json = data_json(&processes, &tabs, Some(999), &Internal::default(), None);
        let rows = rows(&json);
        assert_eq!(rows.len(), 5);
        assert_eq!(rows[0]["group"], "tab");
        assert_eq!(
            (rows[0]["id"].as_i64(), rows[0]["mem"].as_u64(), rows[0]["killable"].as_bool()),
            (Some(12), Some(300), Some(true))
        );
        // A discarded tab has no process: no memory, nothing to end.
        assert_eq!(rows[1]["state"], "discarded");
        assert!(rows[1]["mem"].is_null());
        assert_eq!(rows[1]["killable"], false);
        // The helpers: browser, GPU and the spare renderer; the tab's renderer is not listed twice.
        let helpers: Vec<_> = rows[2..].iter().map(|r| r["id"].as_i64().expect("id")).collect();
        assert_eq!(helpers, [10, 11, 13]);
        assert_eq!(rows[2]["killable"], false, "the browser stays");
        assert_eq!(rows[3]["killable"], false, "the GPU process stays");
        assert_eq!(rows[4]["killable"], true, "a spare renderer may go");
        assert_eq!(serde_json::from_str::<serde_json::Value>(&json).expect("json")["total_memory"], 999);
    }

    #[test]
    fn tabs_that_share_a_process_say_so() {
        let processes = [process(12, ProcessKind::Renderer, "axt-7", 300)];
        let tabs = [tab(1, Lifecycle::Active, Some("axt-7")), tab(2, Lifecycle::Background, Some("axt-7"))];
        let rows = rows(&data_json(&processes, &tabs, None, &Internal::default(), None));
        assert_eq!((rows[0]["shared"].as_bool(), rows[1]["shared"].as_bool()), (Some(true), Some(true)));
        assert_eq!(rows.len(), 2);
    }

    #[test]
    fn a_notice_goes_to_the_page_only_when_there_is_one() {
        let json = |n| {
            serde_json::from_str::<serde_json::Value>(&data_json(&[], &[], None, &Internal::default(), n))
                .unwrap()
        };
        assert!(json(None)["notice"].is_null());
        assert_eq!(json(Some("Session paused"))["notice"], "Session paused");
    }

    #[test]
    fn helpers_can_be_hidden_and_private_tabs_keep_their_titles_to_themselves() {
        let settings = Internal { task_manager_show_helpers: false, ..Internal::default() };
        let mut secret = tab(1, Lifecycle::Background, None);
        secret.private = true;
        secret.title = "Secret bank".into();
        let json =
            data_json(&[process(9, ProcessKind::Utility, "axion", 1)], &[secret], None, &settings, None);
        assert!(!json.contains("Secret bank"));
        let rows = rows(&json);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0]["private"], true);
    }

    #[test]
    fn utilities_are_named_after_their_service() {
        let mut audio = process(5, ProcessKind::Utility, "axion", 1);
        audio.detail = "audio.mojom.AudioService".into();
        assert_eq!(helper_title(&audio), "Utility: AudioService");
        assert_eq!(helper_title(&process(6, ProcessKind::Network, "axion", 1)), "Network service");
    }

    #[test]
    fn titles_fall_back_to_the_host() {
        let mut t = tab(1, Lifecycle::Active, None);
        t.title = "  ".into();
        assert_eq!(label(&t), "example.com");
        t.url.clear();
        assert_eq!(label(&t), "New tab");
    }

    #[test]
    fn messages_parse() {
        assert_eq!(parse(r#"{"action":"load"}"#), Some(Message::Load));
        assert_eq!(parse(r#"{"action":"end","id":42}"#), Some(Message::End(42)));
        assert_eq!(parse(r#"{"action":"activate","view":3}"#), Some(Message::Activate(3)));
        assert_eq!(parse(r#"{"action":"activate","view":-3}"#), None);
        assert_eq!(parse(r#"{"action":"end"}"#), None);
        assert_eq!(parse(r#"{"action":"explode"}"#), None);
        assert_eq!(parse("nope"), None);
    }

    #[test]
    fn only_listed_renderers_end() {
        let processes = [
            process(1, ProcessKind::Browser, "axion", 1),
            process(2, ProcessKind::Gpu, "axion", 1),
            process(3, ProcessKind::Renderer, "axt-1", 1),
            process(4, ProcessKind::Network, "axion", 1),
        ];
        assert_eq!(endable(&processes, 3), Some(3));
        assert_eq!(endable(&processes, 1), None);
        assert_eq!(endable(&processes, 2), None);
        assert_eq!(endable(&processes, 4), None);
        assert_eq!(endable(&processes, 77), None);
        assert_eq!(endable(&processes, -3), None);
    }
}
