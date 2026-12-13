//! `axion://extensions/`: the extensions manager. Every installed extension with its
//! permissions, site access, keyboard shortcuts and problems; switch on and off, options,
//! remove, install an unpacked folder or a package, update check, relaunch.
//!
//! Unlike Chrome, Axion cannot rebind an extension's shortcuts: the page lists the keys the
//! extension suggests in its manifest.

use std::path::Path;

use axion_i18n::tr;

use crate::extensions::{ExtensionView, access_summary, api_label};

pub fn strings() -> Vec<(&'static str, String)> {
    let s = |k: &'static str, v: &str| (k, v.to_owned());
    vec![
        s("__title", tr("Extensions")),
        s("Extensions", tr("Extensions")),
        s("Load Unpacked\u{2026}", tr("Load Unpacked\u{2026}")),
        s("Install from File\u{2026}", tr("Install from File\u{2026}")),
        s("Check for Updates", tr("Check for Updates")),
        s("Open Chrome Web Store", tr("Open Chrome Web Store")),
        s("Extensions are switched off in Settings.", tr("Extensions are switched off in Settings.")),
        s(
            "Changes to extensions apply after Axion restarts.",
            tr("Changes to extensions apply after Axion restarts."),
        ),
        s("Relaunch", tr("Relaunch")),
        s("Installing\u{2026}", tr("Installing\u{2026}")),
        s("No extensions installed.", tr("No extensions installed.")),
        s("No Extensions", tr("No Extensions")),
        s("Extensions you install appear here.", tr("Extensions you install appear here.")),
        s("Broken", tr("Broken")),
        s("Starts after relaunch", tr("Starts after relaunch")),
        s("Web Store", tr("Web Store")),
        s("Remove \"{name}\"?", tr("Remove \"{name}\"?")),
        s("Remove", tr("Remove")),
        s("Cancel", tr("Cancel")),
        s("Options", tr("Options")),
        s("Details", tr("Details")),
        s("Hide details", tr("Hide details")),
        s("Enabled", tr("Enabled")),
        s("ID", tr("ID")),
        s("Version", tr("Version")),
        s("Source", tr("Source")),
        s("Chrome Web Store", tr("Chrome Web Store")),
        s("Installed from a file or folder", tr("Installed from a file or folder")),
        s("Permissions", tr("Permissions")),
        s("Site access", tr("Site access")),
        s("Keyboard shortcuts", tr("Keyboard shortcuts")),
        s("Location", tr("Location")),
        s("Errors", tr("Errors")),
        s("None", tr("None")),
        s("Not set", tr("Not set")),
        s(
            "The extension's folder or manifest is missing.",
            tr("The extension's folder or manifest is missing."),
        ),
        s("Not loaded yet: relaunch Axion.", tr("Not loaded yet: relaunch Axion.")),
    ]
}

/// A keyboard command an extension declares (`commands` in its manifest).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Command {
    pub name: String,
    pub description: String,
    /// The key it suggests for this platform (`Ctrl+Shift+Y`), empty if none.
    pub key: String,
}

/// The commands in a manifest's text.
pub fn parse_commands(manifest: &str) -> Vec<Command> {
    let Ok(v) = serde_json::from_str::<serde_json::Value>(manifest) else { return Vec::new() };
    let Some(commands) = v.get("commands").and_then(|c| c.as_object()) else { return Vec::new() };
    let mut out: Vec<Command> = commands
        .iter()
        .map(|(name, c)| {
            let key = c
                .get("suggested_key")
                .map(|k| {
                    k.get("linux")
                        .or_else(|| k.get("default"))
                        .and_then(|d| d.as_str())
                        .unwrap_or_default()
                        .to_owned()
                })
                .unwrap_or_default();
            let description = match c.get("description").and_then(|d| d.as_str()) {
                Some(d) if !d.starts_with("__MSG") => d.to_owned(),
                _ => match name.as_str() {
                    "_execute_action" | "_execute_browser_action" | "_execute_page_action" => {
                        tr("Activate the extension").to_owned()
                    }
                    _ => String::new(),
                },
            };
            Command { name: name.clone(), description, key }
        })
        .collect();
    out.sort_by(|a, b| a.name.cmp(&b.name));
    out
}

/// The commands of the extension installed in `dir` (none if its manifest cannot be read).
pub fn commands_of(dir: &Path) -> Vec<Command> {
    std::fs::read_to_string(dir.join("manifest.json")).map(|t| parse_commands(&t)).unwrap_or_default()
}

/// What the page shows besides the extensions.
pub struct Status {
    pub enabled: bool,
    pub needs_restart: bool,
    pub installing: bool,
    pub checking: bool,
    pub has_store_extensions: bool,
    pub web_store: bool,
}

pub fn data_json(views: &[ExtensionView], status: &Status) -> String {
    let extensions: Vec<_> = views
        .iter()
        .map(|e| {
            let commands: Vec<_> = commands_of(&e.dir)
                .into_iter()
                .map(|c| serde_json::json!({ "name": c.name, "description": c.description, "key": c.key }))
                .collect();
            serde_json::json!({
                "id": e.id,
                "name": e.name,
                "version": e.version,
                "description": e.description,
                "enabled": e.enabled,
                "broken": e.broken,
                "running": e.running,
                "store": e.store,
                "options": e.options_page.is_some() && !e.broken,
                "apis": e.permissions.apis.iter().map(|a| api_label(a)).collect::<Vec<_>>(),
                "hosts": e.permissions.hosts,
                "access": access_summary(&e.permissions),
                "commands": commands,
                "dir": e.dir.to_string_lossy(),
            })
        })
        .collect();
    serde_json::json!({
        "extensions": extensions,
        "enabled": status.enabled,
        "needs_restart": status.needs_restart,
        "installing": status.installing,
        "checking": status.checking,
        "has_store": status.has_store_extensions,
        "web_store": status.web_store && status.enabled,
    })
    .to_string()
}

/// What the page asks for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Message {
    Load,
    Toggle { id: String, on: bool },
    Remove(String),
    Options(String),
    InstallFolder,
    InstallPackage,
    CheckUpdates,
    OpenStore,
    Relaunch,
}

pub fn parse(message: &str) -> Option<Message> {
    let v: serde_json::Value = serde_json::from_str(message).ok()?;
    let id = || {
        let id = v.get("id")?.as_str()?;
        axion_extensions::is_extension_id(id).then(|| id.to_owned())
    };
    Some(match v.get("action")?.as_str()? {
        "load" => Message::Load,
        "toggle" => Message::Toggle { id: id()?, on: v.get("on")?.as_bool()? },
        "remove" => Message::Remove(id()?),
        "options" => Message::Options(id()?),
        "install_folder" => Message::InstallFolder,
        "install_package" => Message::InstallPackage,
        "updates" => Message::CheckUpdates,
        "store" => Message::OpenStore,
        "relaunch" => Message::Relaunch,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const ID: &str = "dhdgffkkebhmkfjojejmpbldmpobfkfo";

    #[test]
    fn reads_manifest_commands() {
        let commands = parse_commands(
            r#"{"name":"x","commands":{
                "toggle":{"suggested_key":{"default":"Ctrl+Shift+Y","mac":"Command+Shift+Y"},"description":"Toggle it"},
                "_execute_action":{"suggested_key":{"linux":"Alt+X","default":"Ctrl+X"}},
                "bare":{"description":"__MSG_desc__"}}}"#,
        );
        assert_eq!(commands.len(), 3);
        let toggle = commands.iter().find(|c| c.name == "toggle").expect("toggle");
        assert_eq!((toggle.key.as_str(), toggle.description.as_str()), ("Ctrl+Shift+Y", "Toggle it"));
        let action = commands.iter().find(|c| c.name == "_execute_action").expect("action");
        assert_eq!(action.key, "Alt+X");
        assert_eq!(action.description, "Activate the extension");
        let bare = commands.iter().find(|c| c.name == "bare").expect("bare");
        assert!(bare.key.is_empty() && bare.description.is_empty());
        assert!(parse_commands("{}").is_empty());
        assert!(parse_commands("not json").is_empty());
    }

    #[test]
    fn messages_need_real_extension_ids() {
        assert_eq!(
            parse(&format!(r#"{{"action":"toggle","id":"{ID}","on":false}}"#)),
            Some(Message::Toggle { id: ID.into(), on: false })
        );
        assert_eq!(parse(&format!(r#"{{"action":"remove","id":"{ID}"}}"#)), Some(Message::Remove(ID.into())));
        assert_eq!(parse(r#"{"action":"remove","id":"../../home"}"#), None);
        assert_eq!(parse(r#"{"action":"toggle","id":"x"}"#), None);
        assert_eq!(parse(r#"{"action":"install_folder"}"#), Some(Message::InstallFolder));
        assert_eq!(parse(r#"{"action":"updates"}"#), Some(Message::CheckUpdates));
        assert_eq!(parse(r#"{"action":"rm -rf"}"#), None);
    }
}
