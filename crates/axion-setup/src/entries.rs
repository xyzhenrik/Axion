//! What Axion writes into `HKEY_CURRENT_USER`: the URL and HTML ProgIds, the "Start menu
//! internet client" with its capabilities (what Windows' Default apps page lists), the
//! `RegisteredApplications` value that points there, Open With entries for the file types, and
//! the uninstall entry. All per user: nothing here needs administrator rights.

/// The application's name in the registry (and in `ms-settings:defaultapps?registeredAppUser=`).
pub const APP_NAME: &str = "Axion";
/// The ProgId links open with.
pub const URL_PROGID: &str = "AxionURL";
/// The ProgId web files open with.
pub const HTML_PROGID: &str = "AxionHTML";
/// The browser's client key; its `Capabilities` subkey is what `RegisteredApplications` names.
pub const CLIENT_KEY: &str = r"Software\Clients\StartMenuInternet\Axion";
pub const CAPABILITIES_KEY: &str = r"Software\Clients\StartMenuInternet\Axion\Capabilities";
pub const REGISTERED_APPLICATIONS_KEY: &str = r"Software\RegisteredApplications";
pub const UNINSTALL_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\Axion";
/// Where Windows keeps the user's choice of handler for a URL scheme (`{scheme}`).
pub const USER_CHOICE_KEY: &str =
    r"Software\Microsoft\Windows\Shell\Associations\UrlAssociations\{scheme}\UserChoice";
/// The link schemes Axion handles.
pub const URL_SCHEMES: [&str; 2] = ["http", "https"];
/// The file types Axion opens.
pub const FILE_TYPES: [&str; 8] = [".htm", ".html", ".shtml", ".xht", ".xhtml", ".svg", ".webp", ".pdf"];

/// A registry value's data.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Data {
    Str(String),
    Dword(u32),
}

/// One value to write: `key` (below HKCU), `name` (`None`: the key's default value), `data`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Value {
    pub key: String,
    pub name: Option<&'static str>,
    pub data: Data,
}

fn value(key: impl Into<String>, name: Option<&'static str>, data: impl Into<String>) -> Value {
    Value { key: key.into(), name, data: Data::Str(data.into()) }
}

/// The command that opens a link or file in Axion: `"<exe>" "%1"`.
pub fn open_command(exe: &str) -> String {
    format!("\"{exe}\" \"%1\"")
}

/// The handler registration: ProgIds, the client with its capabilities, the
/// `RegisteredApplications` value and Open With entries. `exe` is the full path of `axion.exe`,
/// `icon` an icon location (`C:\...\axion.ico` or `C:\...\axion.exe,0`).
pub fn registration(exe: &str, icon: &str) -> Vec<Value> {
    let open = open_command(exe);
    let mut out = Vec::new();
    for (progid, name) in [(URL_PROGID, "Axion URL"), (HTML_PROGID, "Axion HTML Document")] {
        let key = format!(r"Software\Classes\{progid}");
        out.push(value(&key, None, name));
        out.push(value(&key, Some("FriendlyTypeName"), name));
        if progid == URL_PROGID {
            // Marks the ProgId as a URL protocol handler (empty string, by convention).
            out.push(value(&key, Some("URL Protocol"), ""));
        }
        out.push(value(format!(r"{key}\DefaultIcon"), None, icon));
        out.push(value(format!(r"{key}\shell\open\command"), None, &open));
        out.push(value(format!(r"{key}\Application"), Some("ApplicationName"), APP_NAME));
        out.push(value(format!(r"{key}\Application"), Some("ApplicationIcon"), icon));
    }
    out.push(value(CLIENT_KEY, None, APP_NAME));
    out.push(value(format!(r"{CLIENT_KEY}\DefaultIcon"), None, icon));
    out.push(value(format!(r"{CLIENT_KEY}\shell\open\command"), None, format!("\"{exe}\"")));
    out.push(value(CAPABILITIES_KEY, Some("ApplicationName"), APP_NAME));
    out.push(value(CAPABILITIES_KEY, Some("ApplicationIcon"), icon));
    out.push(value(CAPABILITIES_KEY, Some("ApplicationDescription"), "A private, customizable web browser."));
    out.push(value(format!(r"{CAPABILITIES_KEY}\StartMenu"), Some("StartMenuInternet"), APP_NAME));
    for scheme in URL_SCHEMES {
        out.push(Value {
            key: format!(r"{CAPABILITIES_KEY}\URLAssociations"),
            name: Some(scheme),
            data: Data::Str(URL_PROGID.into()),
        });
    }
    for ext in FILE_TYPES {
        out.push(Value {
            key: format!(r"{CAPABILITIES_KEY}\FileAssociations"),
            name: Some(ext),
            data: Data::Str(HTML_PROGID.into()),
        });
        // "Open with" lists Axion for the type (an empty value named after the ProgId).
        out.push(Value {
            key: format!(r"Software\Classes\{ext}\OpenWithProgids"),
            name: Some(HTML_PROGID),
            data: Data::Str(String::new()),
        });
    }
    out.push(Value {
        key: REGISTERED_APPLICATIONS_KEY.into(),
        name: Some(APP_NAME),
        data: Data::Str(CAPABILITIES_KEY.into()),
    });
    out
}

/// What the uninstall entry (Settings > Apps) knows.
pub struct UninstallInfo<'a> {
    pub version: &'a str,
    pub dir: &'a str,
    pub uninstaller: &'a str,
    pub icon: &'a str,
    pub size_kib: u32,
}

/// The uninstall entry.
pub fn uninstall_entry(info: &UninstallInfo<'_>) -> Vec<Value> {
    let key = UNINSTALL_KEY;
    let dword = |name, n| Value { key: key.into(), name: Some(name), data: Data::Dword(n) };
    vec![
        value(key, Some("DisplayName"), APP_NAME),
        value(key, Some("DisplayVersion"), info.version),
        value(key, Some("Publisher"), "Axion"),
        value(key, Some("InstallLocation"), info.dir),
        value(key, Some("DisplayIcon"), info.icon),
        value(key, Some("UninstallString"), format!("\"{}\" --uninstall", info.uninstaller)),
        value(key, Some("QuietUninstallString"), format!("\"{}\" --uninstall --silent", info.uninstaller)),
        dword("NoModify", 1),
        dword("NoRepair", 1),
        dword("EstimatedSize", info.size_kib),
    ]
}

/// What uninstalling removes: whole keys, and single values in keys shared with others.
pub struct Removal {
    pub trees: Vec<String>,
    pub values: Vec<(String, &'static str)>,
}

/// Everything [`registration`] and [`uninstall_entry`] wrote.
pub fn removal() -> Removal {
    let mut trees: Vec<String> =
        [URL_PROGID, HTML_PROGID].iter().map(|p| format!(r"Software\Classes\{p}")).collect();
    trees.push(CLIENT_KEY.into());
    trees.push(UNINSTALL_KEY.into());
    let mut values: Vec<(String, &'static str)> = FILE_TYPES
        .iter()
        .map(|ext| (format!(r"Software\Classes\{ext}\OpenWithProgids"), HTML_PROGID))
        .collect();
    values.push((REGISTERED_APPLICATIONS_KEY.into(), APP_NAME));
    Removal { trees, values }
}

/// The key of the user's handler choice for `scheme`.
pub fn user_choice_key(scheme: &str) -> String {
    USER_CHOICE_KEY.replace("{scheme}", scheme)
}

/// The `ms-settings:` page where the user picks Axion as the default browser (Windows 11
/// opens Axion's own page there; Windows 10 the Default apps page).
pub fn default_apps_uri() -> String {
    format!("ms-settings:defaultapps?registeredAppUser={APP_NAME}")
}

/// A path for registry values: Windows separators.
pub fn windows_path(path: &std::path::Path) -> String {
    path.to_string_lossy().replace('/', "\\")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn find<'a>(values: &'a [Value], key: &str, name: Option<&str>) -> Option<&'a Data> {
        values.iter().find(|v| v.key == key && v.name == name).map(|v| &v.data)
    }

    #[test]
    fn the_capabilities_name_the_progids_and_registered_applications_names_them() {
        let exe = r"C:\Users\a\AppData\Local\Programs\Axion\axion.exe";
        let v = registration(exe, r"C:\x\axion.ico");
        let caps = CAPABILITIES_KEY;
        assert_eq!(
            find(&v, &format!(r"{caps}\URLAssociations"), Some("https")),
            Some(&Data::Str(URL_PROGID.into()))
        );
        assert_eq!(
            find(&v, &format!(r"{caps}\FileAssociations"), Some(".html")),
            Some(&Data::Str(HTML_PROGID.into()))
        );
        assert_eq!(find(&v, REGISTERED_APPLICATIONS_KEY, Some("Axion")), Some(&Data::Str(caps.into())));
        let cmd = format!("\"{exe}\" \"%1\"");
        assert_eq!(
            find(&v, r"Software\Classes\AxionURL\shell\open\command", None),
            Some(&Data::Str(cmd.clone()))
        );
        assert_eq!(find(&v, r"Software\Classes\AxionHTML\shell\open\command", None), Some(&Data::Str(cmd)));
        assert_eq!(
            find(&v, r"Software\Classes\AxionURL", Some("URL Protocol")),
            Some(&Data::Str(String::new()))
        );
        assert!(
            find(&v, r"Software\Classes\AxionHTML", Some("URL Protocol")).is_none(),
            "files are no protocol"
        );
        // Everything stays below the user's own classes and keys (no HKLM, no other app's ProgId).
        for value in &v {
            assert!(value.key.starts_with("Software\\"), "{}", value.key);
        }
    }

    #[test]
    fn uninstalling_removes_what_was_written_and_nothing_shared() {
        let mut written = registration(r"C:\a\axion.exe", r"C:\a\axion.ico");
        written.extend(uninstall_entry(&UninstallInfo {
            version: "1.0.0",
            dir: r"C:\a",
            uninstaller: r"C:\a\uninstall.exe",
            icon: r"C:\a\axion.ico",
            size_kib: 1,
        }));
        let r = removal();
        for value in &written {
            let in_tree = r.trees.iter().any(|t| value.key == *t || value.key.starts_with(&format!("{t}\\")));
            let single =
                value.name.is_some_and(|n| r.values.iter().any(|(k, vn)| *k == value.key && *vn == n));
            assert!(in_tree || single, "{} {:?} would be left behind", value.key, value.name);
        }
        // Shared keys are never removed as a whole.
        for shared in [
            REGISTERED_APPLICATIONS_KEY,
            r"Software\Classes\.html",
            r"Software\Classes\.html\OpenWithProgids",
        ] {
            assert!(!r.trees.iter().any(|t| t == shared), "{shared}");
        }
    }

    #[test]
    fn uninstall_entry_runs_the_uninstaller() {
        let v = uninstall_entry(&UninstallInfo {
            version: "0.8.0",
            dir: r"C:\p\Axion",
            uninstaller: r"C:\p\Axion\uninstall.exe",
            icon: r"C:\p\Axion\axion.ico",
            size_kib: 500_000,
        });
        assert_eq!(
            find(&v, UNINSTALL_KEY, Some("UninstallString")),
            Some(&Data::Str(r#""C:\p\Axion\uninstall.exe" --uninstall"#.into()))
        );
        assert_eq!(find(&v, UNINSTALL_KEY, Some("EstimatedSize")), Some(&Data::Dword(500_000)));
        assert_eq!(find(&v, UNINSTALL_KEY, Some("DisplayVersion")), Some(&Data::Str("0.8.0".into())));
    }

    #[test]
    fn small_helpers() {
        assert_eq!(
            user_choice_key("https"),
            r"Software\Microsoft\Windows\Shell\Associations\UrlAssociations\https\UserChoice"
        );
        assert_eq!(default_apps_uri(), "ms-settings:defaultapps?registeredAppUser=Axion");
        assert_eq!(windows_path(std::path::Path::new("C:/a/b")), r"C:\a\b");
    }
}
