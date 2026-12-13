//! Safe Browsing (`[safe_browsing]`): warnings before known phishing, malware and
//! unwanted-software sites, matched on this computer against downloaded lists. No address
//! ever leaves the device.

use serde::{Deserialize, Serialize};

/// What a list's entries are.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SafeKind {
    /// Pages that imitate another site to steal logins ("Deceptive site ahead").
    #[default]
    Phishing,
    /// Sites that spread malware ("Malware site ahead").
    Malware,
    /// Sites that push unwanted software ("Unwanted software ahead").
    Unwanted,
}

/// One list of bad hosts and addresses: a plain text file with one entry per line (host names,
/// hosts-file lines or URLs; `#` and `!` start comments).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct SafeList {
    /// Shown on the warning page and in Settings.
    pub name: String,
    pub url: String,
    pub kind: SafeKind,
    pub enabled: bool,
    /// Where "Report a false positive" opens (the list's issue tracker; just a link).
    pub report_url: String,
}

impl Default for SafeList {
    fn default() -> Self {
        Self {
            name: String::new(),
            url: String::new(),
            kind: SafeKind::Phishing,
            enabled: true,
            report_url: String::new(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct SafeBrowsing {
    /// Warn before known bad sites (Settings › Privacy & Shields › Safe Browsing).
    pub enabled: bool,
    /// Also keep known-bad hosts out of frames (and known malware hosts out of the other
    /// requests) of the pages you visit.
    pub check_subframes: bool,
    /// Local, list-free checks: addresses that hide their real host behind credentials
    /// (`https://paypal.com@evil.example`) and names made to look like another site (mixed
    /// scripts, look-alike letters). They only ever show a gentle warning you can click through.
    pub heuristics: bool,
    /// The lists, matched in this order.
    pub lists: Vec<SafeList>,
    /// Download the lists again after this many hours.
    pub update_hours: f32,
    /// The lists' tables (8 bytes an entry) together stay within this many megabytes; lists
    /// that do not fit are left out.
    pub max_memory_mb: u32,
    /// Hosts you chose to visit anyway (one per host; the warning page's "Visit this site
    /// anyway" with "Remember" adds them).
    pub exceptions: Vec<String>,
}

impl Default for SafeBrowsing {
    fn default() -> Self {
        Self {
            enabled: true,
            check_subframes: true,
            heuristics: true,
            lists: vec![SafeList {
                name: "Phishing.Database".into(),
                url: "https://raw.githubusercontent.com/mitchellkrogza/Phishing.Database/master/phishing-domains-ACTIVE.txt"
                    .into(),
                kind: SafeKind::Phishing,
                enabled: true,
                report_url: "https://github.com/mitchellkrogza/Phishing.Database/issues".into(),
            }],
            update_hours: 24.0,
            max_memory_mb: 32,
            exceptions: Vec::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn partial_toml_keeps_defaults() {
        let s: SafeBrowsing = toml::from_str(
            "heuristics = false\n[[lists]]\nname = \"x\"\nurl = \"http://a/b\"\nkind = \"malware\"",
        )
        .unwrap();
        assert!(!s.heuristics && s.enabled && s.check_subframes);
        assert_eq!(s.lists.len(), 1, "an explicit list replaces the default ones");
        assert_eq!((s.lists[0].kind, s.lists[0].enabled), (SafeKind::Malware, true));
    }

    #[test]
    fn unknown_keys_are_refused() {
        assert!(toml::from_str::<SafeBrowsing>("nope = 1").is_err());
        assert!(toml::from_str::<SafeBrowsing>("[[lists]]\nnope = 1").is_err());
    }

    #[test]
    fn the_default_lists_survive_a_round_trip() {
        let d = SafeBrowsing::default();
        let text = toml::to_string(&d).unwrap();
        assert_eq!(toml::from_str::<SafeBrowsing>(&text).unwrap(), d);
    }
}
