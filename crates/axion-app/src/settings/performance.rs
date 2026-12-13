//! Settings › Advanced › Performance: Energy Saver, and the way to Memory Saver (it is in
//! Settings › Tabs). Also the logic of Energy Saver and Secure DNS (its rows are in Advanced ›
//! Network & VPN).

use axion_config::{DnsMode, EnergySaver, SecureDns};
use axion_i18n::{tr, tr_mark};
use axion_kit::Ui;

use super::Msg;
use super::advanced::PERFORMANCE;
use super::schema::{Ctx, PaneId, Section, bind, custom, popup, section, switch};

/// The sections of the Performance page.
pub fn sections() -> Vec<Section> {
    vec![
        section(
            "energy",
            "",
            vec![
                popup(
                    tr_mark("Energy Saver"),
                    bind!(preferences.performance.energy_saver),
                    vec![
                        (EnergySaver::Off, tr_mark("Off")),
                        (EnergySaver::OnBattery, tr_mark("On Battery")),
                        (EnergySaver::Always, tr_mark("Always")),
                    ],
                )
                .words("battery power fps akku"),
                custom("memory-saver-link", tr_mark("Memory Saver"), memory_saver)
                    .rows()
                    .words("memory freeze unload ram"),
                switch(tr_mark("Open windows in the same process (faster)"), bind!(window.in_process))
                    .words("window process fenster prozess speed schnell"),
            ],
        )
        .page(PERFORMANCE),
    ]
}

/// Memory Saver lives with the tabs: a button leads there.
fn memory_saver(ui: &mut Ui<Msg>, _ctx: &mut Ctx<'_>) {
    ui.form_nav_row("memory-saver-link", tr("Memory Saver"), Some(tr("Tabs")))
        .on_click(Msg::Select(PaneId::Tabs));
}

/// Whether Energy Saver is working now. `on_battery` is `None` where the computer has no
/// battery information (a desktop): "on battery" is then never true.
pub fn energy_saver_active(mode: EnergySaver, on_battery: Option<bool>) -> bool {
    match mode {
        EnergySaver::Off => false,
        EnergySaver::Always => true,
        EnergySaver::OnBattery => on_battery == Some(true),
    }
}

/// The page frame rate with Energy Saver: never above `cap`, never raised.
pub fn capped_rate(rate: u32, cap: u32, active: bool) -> u32 {
    if active { rate.min(cap.max(1)) } else { rate }
}

/// One power supply as the kernel lists it (`/sys/class/power_supply/*`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Supply {
    /// `Battery`, `Mains`, `USB`...
    pub kind: String,
    /// A battery's `status` (`Discharging`, `Charging`, `Full`).
    pub status: String,
    /// A mains supply's `online` (`1`: plugged in).
    pub online: bool,
}

/// Whether the computer runs on battery: a battery that discharges while no mains supply is
/// online. `None` without a battery.
pub fn on_battery(supplies: &[Supply]) -> Option<bool> {
    let battery = supplies.iter().find(|s| s.kind.eq_ignore_ascii_case("battery"))?;
    let plugged = supplies.iter().any(|s| !s.kind.eq_ignore_ascii_case("battery") && s.online);
    Some(battery.status.eq_ignore_ascii_case("discharging") && !plugged)
}

/// Reads the power supplies from sysfs.
pub fn read_supplies(dir: &std::path::Path) -> Vec<Supply> {
    let Ok(entries) = std::fs::read_dir(dir) else { return Vec::new() };
    let read = |path: std::path::PathBuf| {
        std::fs::read_to_string(path).map(|t| t.trim().to_owned()).unwrap_or_default()
    };
    entries
        .flatten()
        .map(|e| {
            let path = e.path();
            Supply {
                kind: read(path.join("type")),
                status: read(path.join("status")),
                online: read(path.join("online")) == "1",
            }
        })
        .filter(|s| !s.kind.is_empty())
        .collect()
}

/// Whether a resolver address can be used: an https URL without spaces (Chromium takes
/// several, separated by spaces; one is offered here).
pub fn valid_template(template: &str) -> bool {
    let t = template.trim();
    t.len() > 8 && t.starts_with("https://") && !t.contains(char::is_whitespace)
}

/// The Chromium preferences for Secure DNS. While a connection routes the traffic (`routed`)
/// it is off: names would otherwise be resolved outside the route. A custom resolver without
/// a usable address is left on automatic.
pub fn dns_prefs(dns: &SecureDns, routed: bool) -> Vec<(String, String)> {
    let (mode, templates) = match dns.mode {
        _ if routed => ("off", String::new()),
        DnsMode::Off => ("off", String::new()),
        DnsMode::Custom if valid_template(&dns.template) => ("secure", dns.template.trim().to_owned()),
        DnsMode::Custom | DnsMode::Automatic => ("automatic", String::new()),
    };
    vec![
        ("dns_over_https.mode".to_owned(), serde_json::Value::from(mode).to_string()),
        ("dns_over_https.templates".to_owned(), serde_json::Value::from(templates).to_string()),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn supply(kind: &str, status: &str, online: bool) -> Supply {
        Supply { kind: kind.into(), status: status.into(), online }
    }

    #[test]
    fn energy_saver_follows_the_mode_and_the_power() {
        assert!(!energy_saver_active(EnergySaver::Off, Some(true)));
        assert!(energy_saver_active(EnergySaver::Always, None));
        assert!(energy_saver_active(EnergySaver::OnBattery, Some(true)));
        assert!(!energy_saver_active(EnergySaver::OnBattery, Some(false)));
        assert!(!energy_saver_active(EnergySaver::OnBattery, None));
    }

    #[test]
    fn the_cap_never_raises_the_rate() {
        assert_eq!(capped_rate(120, 30, true), 30);
        assert_eq!(capped_rate(24, 30, true), 24);
        assert_eq!(capped_rate(120, 30, false), 120);
        assert_eq!(capped_rate(60, 0, true), 1);
    }

    #[test]
    fn battery_state_from_the_supplies() {
        assert_eq!(on_battery(&[]), None);
        assert_eq!(on_battery(&[supply("Mains", "", true)]), None);
        assert_eq!(on_battery(&[supply("Battery", "Discharging", false)]), Some(true));
        assert_eq!(
            on_battery(&[supply("Battery", "Discharging", false), supply("Mains", "", true)]),
            Some(false)
        );
        assert_eq!(
            on_battery(&[supply("Battery", "Charging", false), supply("Mains", "", false)]),
            Some(false)
        );
        assert_eq!(on_battery(&[supply("Battery", "Full", false)]), Some(false));
    }

    #[test]
    fn secure_dns_prefs() {
        let dns = |mode, template: &str| SecureDns { mode, template: template.into() };
        let get =
            |prefs: &[(String, String)], name: &str| prefs.iter().find(|(n, _)| n == name).unwrap().1.clone();
        let p = dns_prefs(&dns(DnsMode::Automatic, ""), false);
        assert_eq!(get(&p, "dns_over_https.mode"), "\"automatic\"");
        let p = dns_prefs(&dns(DnsMode::Custom, " https://dns.example/q "), false);
        assert_eq!(get(&p, "dns_over_https.mode"), "\"secure\"");
        assert_eq!(get(&p, "dns_over_https.templates"), "\"https://dns.example/q\"");
        let p = dns_prefs(&dns(DnsMode::Custom, "http://insecure/q"), false);
        assert_eq!(get(&p, "dns_over_https.mode"), "\"automatic\"");
        let p = dns_prefs(&dns(DnsMode::Custom, "https://dns.example/q"), true);
        assert_eq!(get(&p, "dns_over_https.mode"), "\"off\"", "a route turns it off");
        assert_eq!(get(&dns_prefs(&dns(DnsMode::Off, ""), false), "dns_over_https.mode"), "\"off\"");
    }

    #[test]
    fn providers_are_usable() {
        for (_, template) in axion_config::DNS_PROVIDERS {
            assert!(valid_template(template));
        }
        assert!(!valid_template("https://"));
        assert!(!valid_template("https://a b/"));
    }
}
