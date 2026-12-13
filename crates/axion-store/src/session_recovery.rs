//! Recovery dumps of a session that could not be written: `session-recovery-<unix time>.json`
//! next to the database. Only the newest few stay.

use std::path::{Path, PathBuf};

use crate::SessionState;

const PREFIX: &str = "session-recovery-";
const SUFFIX: &str = ".json";

/// Writes `state` as JSON into `dir` (named by `now`, unix seconds) and removes all but the
/// newest `keep` dumps. Returns the file written.
pub fn write_recovery_dump(
    dir: &Path,
    now: i64,
    state: &SessionState,
    keep: usize,
) -> std::io::Result<PathBuf> {
    let tabs: Vec<_> = state
        .tabs
        .iter()
        .map(|t| {
            serde_json::json!({
                "url": t.url, "title": t.title, "last_viewed": t.last_viewed,
                "group": t.group, "pinned": t.pinned, "set_active": t.set_active,
            })
        })
        .collect();
    let groups: Vec<_> = state
        .groups
        .iter()
        .map(|g| {
            serde_json::json!({
                "id": g.id, "name": g.name, "color": g.color, "collapsed": g.collapsed,
                "position": g.position, "icon": g.icon,
            })
        })
        .collect();
    let doc = serde_json::json!({
        "saved_at": now, "active": state.active, "tabs": tabs, "groups": groups, "meta": state.meta,
    });
    let path = dir.join(format!("{PREFIX}{now}{SUFFIX}"));
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, serde_json::to_vec_pretty(&doc).map_err(std::io::Error::other)?)?;
    std::fs::rename(&tmp, &path)?;
    prune(dir, keep.max(1));
    Ok(path)
}

/// The dumps in `dir`, oldest first.
pub fn recovery_dumps(dir: &Path) -> Vec<PathBuf> {
    let mut found: Vec<(i64, PathBuf)> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().into_string().ok()?;
            let at = name.strip_prefix(PREFIX)?.strip_suffix(SUFFIX)?.parse().ok()?;
            Some((at, e.path()))
        })
        .collect();
    found.sort();
    found.into_iter().map(|(_, p)| p).collect()
}

fn prune(dir: &Path, keep: usize) {
    let dumps = recovery_dumps(dir);
    for old in dumps.iter().take(dumps.len().saturating_sub(keep)) {
        if let Err(e) = std::fs::remove_file(old) {
            tracing::warn!("removing an old session recovery dump failed: {e}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{SessionGroup, SessionTab};

    fn state() -> SessionState {
        SessionState {
            tabs: vec![SessionTab {
                url: "https://a.example".into(),
                title: "A".into(),
                last_viewed: 5,
                group: Some(2),
                pinned: false,
                set_active: true,
            }],
            active: 0,
            groups: vec![SessionGroup {
                id: 2,
                name: "Work".into(),
                color: "blue".into(),
                collapsed: false,
                position: 0,
                icon: String::new(),
            }],
            meta: vec![Some("1".into()), None],
        }
    }

    #[test]
    fn a_dump_holds_the_session_and_only_the_newest_stay() {
        let dir = std::env::temp_dir().join(format!("axion-recovery-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        for now in [100, 200, 300, 400, 500] {
            write_recovery_dump(&dir, now, &state(), 3).unwrap();
        }
        let names: Vec<String> = recovery_dumps(&dir)
            .iter()
            .map(|p| p.file_name().unwrap().to_string_lossy().into_owned())
            .collect();
        assert_eq!(
            names,
            ["session-recovery-300.json", "session-recovery-400.json", "session-recovery-500.json"]
        );
        let text = std::fs::read_to_string(dir.join("session-recovery-500.json")).unwrap();
        let doc: serde_json::Value = serde_json::from_str(&text).unwrap();
        assert_eq!(doc["tabs"][0]["url"], "https://a.example");
        assert_eq!(doc["groups"][0]["name"], "Work");
        assert_eq!(doc["meta"][0], "1");
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
