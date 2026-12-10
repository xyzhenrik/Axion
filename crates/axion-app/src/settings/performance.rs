//! Performance and Secure DNS: the Memory Saver exceptions and Energy Saver (a section of
//! Settings › Tabs & Memory), Secure DNS (a section of Settings › Privacy) and the reset of all
//! of these preferences (Settings › General).

use axion_config::{DNS_PROVIDERS, DnsMode, EnergySaver, SecureDns};

use super::prefs::PrefAction;
use super::site_settings::normalize_host;
use super::*;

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

impl SettingsSheet {
    /// Memory Saver exceptions and Energy Saver, below the Tabs & Memory page.
    pub(super) fn performance_section(&mut self, ui: &mut Ui, config: &Config) {
        let p = &config.preferences.performance;
        self.section(ui, tr("Memory Saver exceptions"));
        if p.memory_saver_exceptions.is_empty() {
            self.row(ui, tr("No exceptions"));
        }
        for (i, site) in p.memory_saver_exceptions.iter().enumerate() {
            let row_node = self.row_with_height(ui, site, 40.0);
            self.remove_button(ui, row_node, PrefAction::RemoveException(i));
        }
        if p.memory_saver_exceptions.len() < p.max_exceptions as usize {
            let row_node = self.row(ui, tr("Never freeze or unload a site"));
            self.prefs.fields.exception = Some(text_field(ui, row_node, "example.com", 200.0, false));
            pill_button(ui, row_node, tr("Add"), SettingsAction::Prefs(PrefAction::AddException), false);
        }
        self.pref_status(ui);
        self.note(
            ui,
            tr("Tabs of these sites (and their subdomains) stay as they are however long they sit in the background."),
        );

        self.section(ui, tr("Energy Saver"));
        let row_node = self.row(ui, tr("Lower the frame rate of pages"));
        let options = [
            (tr("Off"), SettingsAction::Prefs(PrefAction::EnergySaver(0)).id()),
            (tr("On battery"), SettingsAction::Prefs(PrefAction::EnergySaver(1)).id()),
            (tr("Always"), SettingsAction::Prefs(PrefAction::EnergySaver(2)).id()),
        ];
        let current = match p.energy_saver {
            EnergySaver::Off => 0,
            EnergySaver::OnBattery => 1,
            EnergySaver::Always => 2,
        };
        segmented(ui, row_node, &options, Some(current));
        self.note(
            ui,
            &tr_fmt!(
                "With Energy Saver on, pages draw at most {fps} frames a second. Videos you watch keep their own frame rate.",
                fps = p.energy_saver_fps
            ),
        );
    }

    /// Secure DNS, in the Privacy page.
    pub(super) fn secure_dns_section(&mut self, ui: &mut Ui, config: &Config) {
        let dns = &config.preferences.secure_dns;
        self.section(ui, tr("Secure DNS"));
        let row_node = self.row(ui, tr("Look up sites with"));
        let options = [
            (tr("Automatic"), SettingsAction::Prefs(PrefAction::DnsMode(0)).id()),
            (tr("Off"), SettingsAction::Prefs(PrefAction::DnsMode(1)).id()),
            (tr("A provider"), SettingsAction::Prefs(PrefAction::DnsMode(2)).id()),
        ];
        let current = match dns.mode {
            DnsMode::Automatic => 0,
            DnsMode::Off => 1,
            DnsMode::Custom => 2,
        };
        segmented(ui, row_node, &options, Some(current));
        if dns.mode == DnsMode::Custom {
            let pills = self.button_row(ui);
            for (i, (name, template)) in DNS_PROVIDERS.iter().enumerate() {
                let action = SettingsAction::Prefs(PrefAction::DnsProvider(i));
                if dns.template == *template {
                    pill_button(ui, pills, name, action, false);
                } else {
                    action_pill(ui, pills, name, action);
                }
            }
            let row_node = self.row(ui, tr("Provider address"));
            let field = text_field(ui, row_node, "https://", 300.0, false);
            ui.set_field_text(field, &dns.template);
            self.prefs.fields.dns_template = Some(field);
            pill_button(ui, row_node, tr("Save"), SettingsAction::Prefs(PrefAction::SaveDnsTemplate), false);
            self.pref_status(ui);
            if !valid_template(&dns.template) {
                self.warning_note(ui, tr("Pick a provider or enter an https:// address. Until then names are looked up automatically."));
            }
        }
        let routed = config.network.default_connection != axion_net::Target::Direct;
        if self.prefs.dns_unavailable {
            self.warning_note(
                ui,
                tr("This Chromium build has no setting for Secure DNS yet, so the choice is kept but has no effect."),
            );
        }
        if routed {
            self.note(ui, tr("A connection routes this account's tabs, so names are looked up through it: Secure DNS stays off."));
        } else {
            self.note(
                ui,
                tr("Encrypts the lookup of site names so your network can't read it. Automatic uses it where your DNS server offers it."),
            );
        }
    }

    /// Reset, at the end of the General page.
    pub(super) fn reset_section(&mut self, ui: &mut Ui) {
        self.section(ui, tr("Reset"));
        let row_node = self.row(ui, tr("Reset site settings, languages, fonts, startup and search"));
        let confirming = self.prefs.confirm_reset_all;
        destructive_button(
            ui,
            row_node,
            if confirming { tr("Click Again to Reset") } else { tr("Reset Preferences…") },
            SettingsAction::Prefs(PrefAction::ResetPreferences),
            confirming,
        );
        self.note(
            ui,
            tr("Puts these pages back to their defaults and forgets what sites have of their own. Shields, appearance, passwords and your accounts are not touched."),
        );
    }

    pub(super) fn performance_action(
        &mut self,
        ui: &mut Ui,
        action: PrefAction,
        config: &mut Config,
    ) -> Outcome {
        let p = &mut config.preferences;
        match action {
            PrefAction::EnergySaver(mode) => {
                p.performance.energy_saver = match mode {
                    0 => EnergySaver::Off,
                    1 => EnergySaver::OnBattery,
                    _ => EnergySaver::Always,
                };
                Outcome::Changed
            }
            PrefAction::AddException => {
                let text = self.pref_text(ui, self.prefs.fields.exception);
                let host = normalize_host(&text)
                    .map(|h| h.rsplit_once(':').map_or(h.clone(), |(n, _)| n.to_owned()));
                match host {
                    Some(host) if !p.performance.memory_saver_exceptions.contains(&host) => {
                        p.performance.memory_saver_exceptions.push(host);
                        Outcome::Changed
                    }
                    Some(_) => Outcome::Nothing,
                    None => {
                        self.prefs.status =
                            Some(tr("That is not a site name. Enter something like example.com.").to_owned());
                        Outcome::Nothing
                    }
                }
            }
            PrefAction::RemoveException(i) => {
                if i < p.performance.memory_saver_exceptions.len() {
                    p.performance.memory_saver_exceptions.remove(i);
                }
                Outcome::Changed
            }
            PrefAction::DnsMode(mode) => {
                p.secure_dns.mode = match mode {
                    0 => DnsMode::Automatic,
                    1 => DnsMode::Off,
                    _ => DnsMode::Custom,
                };
                Outcome::Changed
            }
            PrefAction::DnsProvider(i) => match DNS_PROVIDERS.get(i) {
                Some((_, template)) => {
                    p.secure_dns.template = (*template).to_owned();
                    Outcome::Changed
                }
                None => Outcome::Nothing,
            },
            PrefAction::SaveDnsTemplate => {
                let text = self.pref_text(ui, self.prefs.fields.dns_template);
                if valid_template(&text) {
                    p.secure_dns.template = text;
                    Outcome::Changed
                } else {
                    self.prefs.status =
                        Some(tr("A resolver address starts with https:// and has no spaces.").to_owned());
                    Outcome::Nothing
                }
            }
            _ => Outcome::Nothing,
        }
    }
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
        for (_, template) in DNS_PROVIDERS {
            assert!(valid_template(template));
        }
        assert!(!valid_template("https://"));
        assert!(!valid_template("https://a b/"));
    }
}
