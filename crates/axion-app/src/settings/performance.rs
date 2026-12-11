//! Settings › Advanced › Performance: Memory Saver (preset cards; Custom shows the tab rules
//! and the memory budget), the sites it leaves alone, and Energy Saver. Also the logic of
//! Energy Saver and Secure DNS (its rows are in Advanced › Network & VPN).

use axion_config::{Config, DnsMode, EnergySaver, MemorySaver, SecureDns};
use axion_i18n::{tr, tr_fmt, tr_mark};
use axion_kit::controls::picker::Picture;
use axion_kit::{Icon, Ui};

use super::Msg;
use super::advanced::PERFORMANCE;
use super::schema::{Bind, Ctx, Section, bind, custom, pictures, popup, section, slider, switch};

/// The sections of the Performance page.
pub fn sections() -> Vec<Section> {
    vec![
        section(
            "memory-saver",
            "",
            vec![
                pictures(
                    tr_mark("Memory Saver"),
                    MEMORY_SAVER,
                    vec![
                        (MemorySaver::Off, tr_mark("Off"), Picture::Glyph(Icon::X)),
                        (MemorySaver::Balanced, tr_mark("Balanced"), Picture::Glyph(Icon::Gauge)),
                        (MemorySaver::Maximum, tr_mark("Maximum"), Picture::Glyph(Icon::Moon)),
                        (MemorySaver::Custom, tr_mark("Custom"), Picture::Glyph(Icon::Settings)),
                    ],
                )
                .words("memory ram freeze unload discard tabs speicher"),
                slider(
                    tr_mark("Freeze background tabs after"),
                    bind!(tabs.freeze_after_minutes),
                    0.0..=FREEZE_MAX_MINUTES,
                    1.0,
                )
                .value(minutes)
                .when(custom_rules),
                slider(
                    tr_mark("Unload background tabs after"),
                    bind!(tabs.discard_after_minutes),
                    0.0..=DISCARD_MAX_MINUTES,
                    DISCARD_STEP_MINUTES,
                )
                .value(minutes)
                .help(tr_mark("An unloaded tab keeps its page's address and loads again when you show it."))
                .when(custom_rules),
                switch(tr_mark("Unload tabs when memory runs over the budget"), bind!(tabs.limit_memory))
                    .when(custom_rules),
                slider(tr_mark("Memory budget"), BUDGET, 0.0..=budget_max_mb(), BUDGET_STEP_MB)
                    .value(budget_text)
                    .help(tr_mark("Automatic is 40 % of this computer's memory."))
                    .when(|c, d| custom_rules(c, d) && c.tabs.limit_memory),
                custom("memory-use", tr_mark("Memory in use"), memory_use),
            ],
        )
        .note(tr_mark(
            "Memory Saver freezes tabs you have not looked at for a while and unloads them later. \
             Tabs playing audio or video are never frozen.",
        ))
        .page(PERFORMANCE),
        section(
            "memory-exceptions",
            tr_mark("Always Keep These Sites Active"),
            vec![custom("memory-saver-exceptions", "", exceptions).words("memory saver exceptions sites")],
        )
        .note(tr_mark("Tabs of these sites (and their subdomains) are never frozen or unloaded."))
        .page(PERFORMANCE),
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
                .help(tr_mark("Pages draw fewer frames a second. Videos keep their own frame rate."))
                .words("battery power fps akku"),
            ],
        )
        .page(PERFORMANCE),
    ]
}

/// The rules show one by one only for Custom.
fn custom_rules(c: &Config, _: &super::SettingsData) -> bool {
    (MEMORY_SAVER.get)(c) == MemorySaver::Custom
}

/// The sliders' ends and steps.
const FREEZE_MAX_MINUTES: f32 = 60.0;
const DISCARD_MAX_MINUTES: f32 = 480.0;
const DISCARD_STEP_MINUTES: f32 = 5.0;
const BUDGET_STEP_MB: f32 = 256.0;
/// The budget slider ends at the computer's memory (this, where it is unknown).
const BUDGET_FALLBACK_MAX_MB: f32 = 16384.0;
const MIB: f64 = 1024.0 * 1024.0;

/// The Memory Saver choice: the preset whose rules are set, else Custom.
const MEMORY_SAVER: Bind<MemorySaver> = Bind {
    key: "tabs.memory_saver",
    get: |c| {
        let tabs = &c.tabs;
        match tabs.memory_saver.preset() {
            Some(p)
                if p.freeze_after_minutes == tabs.freeze_after_minutes
                    && p.discard_after_minutes == tabs.discard_after_minutes
                    && p.limit_memory == tabs.limit_memory =>
            {
                tabs.memory_saver
            }
            _ => MemorySaver::Custom,
        }
    },
    set: |c, v| {
        c.tabs.memory_saver = v;
        if let Some(p) = v.preset() {
            c.tabs.freeze_after_minutes = p.freeze_after_minutes;
            c.tabs.discard_after_minutes = p.discard_after_minutes;
            c.tabs.limit_memory = p.limit_memory;
        }
    },
};

/// The budget in MB as the slider moves it (0: automatic).
const BUDGET: Bind<f32> = Bind {
    key: "tabs.memory_budget_mb",
    get: |c| c.tabs.memory_budget_mb as f32,
    set: |c, v| c.tabs.memory_budget_mb = ((v / BUDGET_STEP_MB).round() * BUDGET_STEP_MB).max(0.0) as u32,
};

fn budget_max_mb() -> f32 {
    axion_tabs::system_memory().map_or(BUDGET_FALLBACK_MAX_MB, |b| (b as f64 / MIB) as f32)
}

fn minutes(m: f32) -> String {
    if m <= 0.0 {
        return tr("Never").to_owned();
    }
    tr_fmt!("{minutes} min", minutes = format!("{m:.0}"))
}

fn budget_text(mb: f32) -> String {
    if mb <= 0.0 { tr("Automatic").to_owned() } else { format_bytes((f64::from(mb) * MIB) as u64) }
}

/// 1536 MiB → "1.5 GB".
pub fn format_bytes(bytes: u64) -> String {
    let mb = bytes as f64 / MIB;
    if mb >= 1024.0 { format!("{:.1} GB", mb / 1024.0) } else { format!("{mb:.0} MB") }
}

/// What the browser uses now, against the budget.
fn memory_use(ui: &mut Ui<Msg>, ctx: &mut Ctx<'_>) {
    let used = ctx.data.memory_used.map_or_else(|| tr("Not measured yet").to_owned(), format_bytes);
    let text = match crate::lifecycle::memory_budget(ctx.config) {
        Some(budget) => tr_fmt!("{used} of {budget}", used = used, budget = format_bytes(budget)),
        None => used,
    };
    ui.label(&text).secondary();
}

/// The text typed for a new exception.
const EXCEPTION_DRAFT: &str = "memory-exception";

/// The sites Memory Saver leaves alone, each with a remove button, then a field to add one.
fn exceptions(ui: &mut Ui<Msg>, ctx: &mut Ctx<'_>) {
    let mut remove = None;
    let list = &ctx.config.preferences.performance.memory_saver_exceptions;
    if list.is_empty() {
        ui.form_row("none", tr("No sites"), |_| {});
    }
    for (i, site) in list.iter().enumerate() {
        ui.form_row(("site", i), site, |ui| {
            if ui.button("remove").label(tr("Remove")).clicked() {
                remove = Some(i);
            }
        });
    }
    let p = &mut ctx.config.preferences.performance;
    if let Some(i) = remove {
        p.memory_saver_exceptions.remove(i);
        ui.mark_changed();
    }
    if p.memory_saver_exceptions.len() >= p.max_exceptions as usize {
        return;
    }
    let field_width = ui.theme().theme.controls.settings.field_width;
    let draft = ctx.drafts.entry(EXCEPTION_DRAFT).or_default();
    let mut add = false;
    ui.form_row("add", tr("Add a site"), |ui| {
        ui.text_field("field", draft)
            .placeholder("example.com")
            .width(field_width)
            .on_submit(Msg::Submit(EXCEPTION_DRAFT));
        add = ui.button("add").label(tr("Add")).clicked();
    });
    if add || ctx.submitted == Some(EXCEPTION_DRAFT) {
        let text = ctx.drafts.remove(EXCEPTION_DRAFT).unwrap_or_default();
        match super::site_settings::normalize_host(&text) {
            Some(host) => {
                let host = host.rsplit_once(':').map_or(host.clone(), |(name, _)| name.to_owned());
                if !p.memory_saver_exceptions.contains(&host) {
                    p.memory_saver_exceptions.push(host);
                    ui.mark_changed();
                }
            }
            // Not a site name: it stays in the field.
            None => {
                ctx.drafts.insert(EXCEPTION_DRAFT, text);
            }
        }
    }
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
