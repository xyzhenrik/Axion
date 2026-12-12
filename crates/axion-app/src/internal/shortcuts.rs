//! `axion://shortcuts/`: every keyboard shortcut Axion has (from the live keymap, so remapped
//! keys show) and the keys the installed extensions suggest. Changing them is Settings'
//! Keyboard page; this page is the searchable reference.

use axion_config::{Action, Keymap};
use axion_i18n::tr;

use super::extensions_page::Command;

pub fn strings() -> Vec<(&'static str, String)> {
    let s = |k: &'static str, v: &str| (k, v.to_owned());
    vec![
        s("__title", tr("Keyboard Shortcuts")),
        s("Keyboard Shortcuts", tr("Keyboard Shortcuts")),
        s("Search shortcuts", tr("Search shortcuts")),
        s("Change in Settings", tr("Change in Settings")),
        s("Not set", tr("Not set")),
        s("No shortcuts match.", tr("No shortcuts match.")),
    ]
}

/// One group of the page.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Group {
    pub title: String,
    pub items: Vec<(String, Vec<String>)>,
}

/// The groups in the order of Settings' Keyboard page: each action under its heading with its
/// chords, then one group per extension that suggests keys.
pub fn groups(keymap: &Keymap, extensions: &[(String, Vec<Command>)]) -> Vec<Group> {
    let mut groups: Vec<Group> = Vec::new();
    // Selecting a tab by number is eight actions that share one row (added below).
    for action in
        crate::settings::shortcut_actions().into_iter().filter(|a| !matches!(a, Action::SelectTab(_)))
    {
        let title = crate::settings::shortcut_group(action).to_owned();
        let chords = keymap.chords_for(action).iter().map(axion_config::Chord::label).collect();
        let item = (crate::settings::shortcut_name(action).to_owned(), chords);
        match groups.last_mut().filter(|g| g.title == title) {
            Some(group) => group.items.push(item),
            None => groups.push(Group { title, items: vec![item] }),
        }
    }
    // Selecting a tab by number is eight actions that share one row.
    if let Some(tabs) = groups.iter_mut().find(|g| g.title == tr("Tabs")) {
        let numbers: Vec<String> = (1..=8u8)
            .filter_map(|n| keymap.chord_for(Action::SelectTab(n)).map(axion_config::Chord::label))
            .collect();
        if let (Some(first), Some(last)) = (numbers.first(), numbers.last()) {
            let range = if numbers.len() > 1 { format!("{first} \u{2026} {last}") } else { first.clone() };
            tabs.items.push((tr("Select tab 1\u{2013}8").to_owned(), vec![range]));
        }
    }
    for (name, commands) in extensions {
        let items: Vec<_> = commands
            .iter()
            .filter(|c| !c.key.is_empty())
            .map(|c| {
                let label = if c.description.is_empty() { c.name.clone() } else { c.description.clone() };
                (label, vec![c.key.clone()])
            })
            .collect();
        if !items.is_empty() {
            groups.push(Group { title: name.clone(), items });
        }
    }
    groups
}

pub fn data_json(groups: &[Group]) -> String {
    let groups: Vec<_> = groups
        .iter()
        .map(|g| {
            let items: Vec<_> = g
                .items
                .iter()
                .map(|(name, chords)| serde_json::json!({ "name": name, "chords": chords }))
                .collect();
            serde_json::json!({ "title": g.title, "items": items })
        })
        .collect();
    serde_json::json!({ "groups": groups }).to_string()
}

/// What the page asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Message {
    Load,
    /// Open Settings on the Keyboard page.
    Settings,
}

pub fn parse(message: &str) -> Option<Message> {
    let v: serde_json::Value = serde_json::from_str(message).ok()?;
    Some(match v.get("action")?.as_str()? {
        "load" => Message::Load,
        "settings" => Message::Settings,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lists_the_live_bindings_including_the_task_manager() {
        let groups = groups(&Keymap::default(), &[]);
        let find = |name: &str| groups.iter().flat_map(|g| g.items.iter()).find(|(n, _)| n == name).cloned();
        assert_eq!(find("New tab").map(|(_, c)| c), Some(vec!["Ctrl+T".to_owned()]));
        assert_eq!(find("Task manager").map(|(_, c)| c), Some(Vec::new()));
        assert_eq!(
            find("Select tab 1\u{2013}8").map(|(_, c)| c),
            Some(vec!["Ctrl+1 \u{2026} Ctrl+8".to_owned()])
        );
        assert!(find("Select tab 1\u{2013}8").is_some());
        // Media keys are listed too, under their own heading.
        assert!(groups.iter().any(|g| g.title == "Media (fullscreen video)"));
    }

    #[test]
    fn extension_keys_get_their_own_group() {
        let commands = vec![
            Command { name: "a".into(), description: "Toggle".into(), key: "Ctrl+Shift+Y".into() },
            Command { name: "b".into(), description: String::new(), key: String::new() },
        ];
        let groups =
            groups(&Keymap::default(), &[("Dark Reader".into(), commands), ("Empty".into(), Vec::new())]);
        let last = groups.last().expect("group");
        assert_eq!(last.title, "Dark Reader");
        assert_eq!(last.items, [("Toggle".to_owned(), vec!["Ctrl+Shift+Y".to_owned()])]);
        assert!(!groups.iter().any(|g| g.title == "Empty"));
        let json: serde_json::Value = serde_json::from_str(&data_json(&groups)).expect("json");
        assert!(json["groups"].as_array().expect("groups").len() > 3);
    }

    #[test]
    fn messages_parse() {
        assert_eq!(parse(r#"{"action":"settings"}"#), Some(Message::Settings));
        assert_eq!(parse(r#"{"action":"nope"}"#), None);
    }
}
