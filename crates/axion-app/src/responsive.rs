//! Responsive Design Mode (like Safari's): a tab shows its page at the size of a phone, tablet
//! or desktop screen, centred on a neutral canvas below a toolbar of its own, optionally inside
//! a device frame. The page is told it is that device through the DevTools protocol (the
//! viewport, device pixel ratio, mobile and touch, user agent, network and CPU throttling).
//!
//! This module holds the data and the arithmetic: the device table ([`DEVICES`]), a tab's
//! settings ([`Responsive`]), where the device lies in the page area ([`place`]) and the
//! protocol commands that emulate it ([`Responsive::commands`], [`clear_commands`]). The
//! browser keeps one [`Responsive`] per tab while the mode is on (`browser/responsive.rs`);
//! its toolbar is drawn by the kit (`browser/screens/responsive.rs`).
//!
//! Scaling: the page view is made exactly as large as the device appears on screen (its CSS
//! size times the scale) and Chromium is told the CSS size and that scale, so it lays the page
//! out at the device's size and draws it scaled into the view. Input in view coordinates is
//! mapped back by Chromium (as for DevTools' own device mode), so for the browser the page
//! rectangle is simply the device's rectangle on screen.

use axion_compositor::Rect;
use glam::Vec2;

/// The device frame drawn around the screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shape {
    Phone,
    Tablet,
    /// A desktop screen: no frame.
    Desktop,
}

/// The user agent a device sends (its browser: Safari on iOS / iPadOS, Chrome on Android).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Agent {
    Iphone,
    Ipad,
    Android,
    /// The browser's own (desktop) user agent.
    Desktop,
}

/// One entry of the device table.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Device {
    /// Stable id (`devtools.responsive_mode_default_preset`).
    pub id: &'static str,
    /// Product name (not translated).
    pub name: &'static str,
    /// CSS pixels, in the device's natural orientation (portrait for phones and tablets).
    pub width: u32,
    pub height: u32,
    /// Device pixel ratio.
    pub dpr: f32,
    pub agent: Agent,
    /// Has a touch screen (touch events, `pointer: coarse`, `hover: none`).
    pub touch: bool,
    /// Mobile viewport: `<meta name=viewport>` is honoured, scrollbars overlay.
    pub mobile: bool,
    pub shape: Shape,
}

const fn phone(
    id: &'static str,
    name: &'static str,
    width: u32,
    height: u32,
    dpr: f32,
    agent: Agent,
) -> Device {
    Device { id, name, width, height, dpr, agent, touch: true, mobile: true, shape: Shape::Phone }
}

const fn tablet(id: &'static str, name: &'static str, width: u32, height: u32, dpr: f32) -> Device {
    Device {
        id,
        name,
        width,
        height,
        dpr,
        agent: Agent::Ipad,
        touch: true,
        mobile: true,
        shape: Shape::Tablet,
    }
}

const fn desktop(id: &'static str, name: &'static str, width: u32, height: u32) -> Device {
    Device {
        id,
        name,
        width,
        height,
        dpr: 1.0,
        agent: Agent::Desktop,
        touch: false,
        mobile: false,
        shape: Shape::Desktop,
    }
}

/// The devices offered, in menu order.
pub const DEVICES: &[Device] = &[
    phone("iphone-se", "iPhone SE", 375, 667, 2.0, Agent::Iphone),
    phone("iphone-15", "iPhone 15", 393, 852, 3.0, Agent::Iphone),
    phone("iphone-15-pro-max", "iPhone 15 Pro Max", 430, 932, 3.0, Agent::Iphone),
    phone("pixel-8", "Pixel 8", 412, 915, 2.625, Agent::Android),
    phone("galaxy-s23", "Galaxy S23", 360, 780, 3.0, Agent::Android),
    tablet("ipad-mini", "iPad mini", 744, 1133, 2.0),
    tablet("ipad-pro-11", "iPad Pro 11", 834, 1194, 2.0),
    desktop("desktop-1366", "Desktop 1366 × 768", 1366, 768),
    desktop("desktop-1920", "Desktop 1920 × 1080", 1920, 1080),
];

/// The index of the device with `id` (the first one if there is none).
pub fn device_index(id: &str) -> usize {
    DEVICES.iter().position(|d| d.id == id).unwrap_or(0)
}

/// Device pixel ratios offered besides the device's own.
pub const DPRS: &[f32] = &[1.0, 1.5, 2.0, 3.0];

/// Smallest and largest width or height that can be typed (CSS px).
pub const MIN_SIZE: u32 = 50;
pub const MAX_SIZE: u32 = 4096;

/// How large the device is shown.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scale {
    /// As large as fits (never larger than 100 %).
    Fit,
    /// This percentage (scaled down further when it does not fit).
    Percent(u32),
}

pub const SCALES: &[Scale] = &[Scale::Fit, Scale::Percent(100), Scale::Percent(75), Scale::Percent(50)];

/// The user agent choice of the toolbar's menu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AgentChoice {
    /// The device's own.
    Device,
    /// The browser's normal (desktop) one.
    Desktop,
    /// What the user typed.
    Custom,
}

/// Network throttling.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Network {
    Online,
    Fast4G,
    Slow4G,
    ThreeG,
    Offline,
}

pub const NETWORKS: &[Network] =
    &[Network::Online, Network::Fast4G, Network::Slow4G, Network::ThreeG, Network::Offline];

/// Network conditions: round-trip latency (ms), download and upload throughput (bytes/s; -1:
/// not limited). Chromium DevTools' presets.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Conditions {
    pub offline: bool,
    pub latency: f64,
    pub download: f64,
    pub upload: f64,
}

impl Network {
    pub fn conditions(self) -> Conditions {
        // Bits per second to bytes per second, at the 90 % goodput DevTools assumes.
        let bps = |bits: f64| bits * 0.9 / 8.0;
        let (offline, latency, download, upload) = match self {
            Network::Online => (false, 0.0, -1.0, -1.0),
            Network::Fast4G => (false, 165.0, bps(9_000_000.0), bps(1_500_000.0)),
            Network::Slow4G => (false, 562.5, bps(1_600_000.0), bps(750_000.0)),
            Network::ThreeG => (false, 2_000.0, bps(500_000.0), bps(500_000.0)),
            Network::Offline => (true, 0.0, 0.0, 0.0),
        };
        Conditions { offline, latency, download, upload }
    }
}

/// CPU slow-down rates offered.
pub const CPU_RATES: &[u32] = &[1, 4, 6];

/// A tab's Responsive Design Mode settings.
#[derive(Clone, Debug, PartialEq)]
pub struct Responsive {
    /// The device of the table, or `None` once the size was typed.
    pub preset: Option<usize>,
    /// CSS px in the natural orientation (see [`Self::size`]).
    pub width: u32,
    pub height: u32,
    /// Turned a quarter: width and height swap.
    pub rotated: bool,
    pub dpr: f32,
    pub scale: Scale,
    pub touch: bool,
    pub mobile: bool,
    pub agent: AgentChoice,
    /// The user agent of [`AgentChoice::Custom`].
    pub custom_agent: String,
    pub network: Network,
    /// CPU slow-down (1 = none).
    pub cpu_rate: u32,
    /// Draw the device frame (phones and tablets).
    pub frame: bool,
}

impl Responsive {
    /// Starts with the device at `index` of [`DEVICES`].
    pub fn new(index: usize, frame: bool) -> Self {
        let mut r = Self {
            preset: None,
            width: 0,
            height: 0,
            rotated: false,
            dpr: 1.0,
            scale: Scale::Fit,
            touch: false,
            mobile: false,
            agent: AgentChoice::Device,
            custom_agent: String::new(),
            network: Network::Online,
            cpu_rate: 1,
            frame,
        };
        r.set_device(index);
        r
    }

    /// Takes the device at `index` of [`DEVICES`]: its size, ratio, touch and mobile flags and
    /// user agent; the scale, throttling and frame stay.
    pub fn set_device(&mut self, index: usize) {
        let index = index.min(DEVICES.len() - 1);
        let d = &DEVICES[index];
        self.preset = Some(index);
        self.width = d.width;
        self.height = d.height;
        self.rotated = false;
        self.dpr = d.dpr;
        self.touch = d.touch;
        self.mobile = d.mobile;
        self.agent = AgentChoice::Device;
    }

    pub fn device(&self) -> Option<&'static Device> {
        self.preset.and_then(|i| DEVICES.get(i))
    }

    /// Width and height as the page sees them (CSS px), turned if rotated.
    pub fn size(&self) -> (u32, u32) {
        if self.rotated { (self.height, self.width) } else { (self.width, self.height) }
    }

    /// Sets the size as shown (after rotation): a typed size, no longer a device of the table
    /// unless it is that device's size.
    pub fn set_size(&mut self, width: u32, height: u32) {
        let (width, height) = (width.clamp(MIN_SIZE, MAX_SIZE), height.clamp(MIN_SIZE, MAX_SIZE));
        if self.size() == (width, height) {
            return;
        }
        (self.width, self.height) = if self.rotated { (height, width) } else { (width, height) };
        if self.device().is_some_and(|d| (d.width, d.height) != (self.width, self.height)) {
            self.preset = None;
        }
    }

    pub fn rotate(&mut self) {
        self.rotated = !self.rotated;
    }

    /// The frame drawn around the screen: the device's, or for a typed size the one that
    /// suits it.
    pub fn shape(&self) -> Shape {
        if let Some(d) = self.device() {
            return d.shape;
        }
        let short = self.width.min(self.height);
        if !self.mobile {
            Shape::Desktop
        } else if short < 600 {
            Shape::Phone
        } else {
            Shape::Tablet
        }
    }

    /// The user agent to send, `None` for the browser's own. `browser`: the browser's own,
    /// whose Chrome version the Android agent takes.
    pub fn user_agent(&self, browser: &str) -> Option<String> {
        match self.agent {
            AgentChoice::Desktop => None,
            AgentChoice::Custom => Some(self.custom_agent.trim().to_owned()).filter(|a| !a.is_empty()),
            AgentChoice::Device => {
                let agent = self
                    .device()
                    .map_or(if self.mobile { Agent::Android } else { Agent::Desktop }, |d| d.agent);
                device_agent(agent, browser)
            }
        }
    }

    /// The DevTools commands (method, JSON parameters) that make the page see this device,
    /// shown at `scale`.
    pub fn commands(&self, scale: f32, browser_agent: &str) -> Vec<(&'static str, String)> {
        let (width, height) = self.size();
        let orientation = if self.rotated == (self.width <= self.height) {
            r#"{"type":"landscapePrimary","angle":90}"#
        } else {
            r#"{"type":"portraitPrimary","angle":0}"#
        };
        let metrics = format!(
            r#"{{"width":{width},"height":{height},"deviceScaleFactor":{dpr},"mobile":{mobile},"scale":{scale},"screenWidth":{width},"screenHeight":{height},"positionX":0,"positionY":0,"dontSetVisibleSize":true,"screenOrientation":{orientation}}}"#,
            dpr = self.dpr,
            mobile = self.mobile,
        );
        let agent = self.user_agent(browser_agent).unwrap_or_default();
        let c = self.network.conditions();
        vec![
            ("Emulation.setDeviceMetricsOverride", metrics),
            (
                "Emulation.setTouchEmulationEnabled",
                format!(r#"{{"enabled":{},"maxTouchPoints":5}}"#, self.touch),
            ),
            (
                "Emulation.setEmitTouchEventsForMouse",
                format!(
                    r#"{{"enabled":{},"configuration":"{}"}}"#,
                    self.touch,
                    if self.mobile { "mobile" } else { "desktop" }
                ),
            ),
            ("Emulation.setUserAgentOverride", format!(r#"{{"userAgent":{}}}"#, json_string(&agent))),
            (
                "Network.emulateNetworkConditions",
                format!(
                    r#"{{"offline":{},"latency":{},"downloadThroughput":{},"uploadThroughput":{}}}"#,
                    c.offline, c.latency, c.download, c.upload
                ),
            ),
            ("Emulation.setCPUThrottlingRate", format!(r#"{{"rate":{}}}"#, self.cpu_rate.max(1))),
        ]
    }
}

/// The commands that take every override of [`Responsive::commands`] away again.
pub fn clear_commands() -> Vec<(&'static str, String)> {
    let online = Network::Online.conditions();
    vec![
        ("Emulation.clearDeviceMetricsOverride", String::new()),
        ("Emulation.setTouchEmulationEnabled", r#"{"enabled":false}"#.to_owned()),
        ("Emulation.setEmitTouchEventsForMouse", r#"{"enabled":false}"#.to_owned()),
        ("Emulation.setUserAgentOverride", r#"{"userAgent":""}"#.to_owned()),
        (
            "Network.emulateNetworkConditions",
            format!(
                r#"{{"offline":false,"latency":{},"downloadThroughput":{},"uploadThroughput":{}}}"#,
                online.latency, online.download, online.upload
            ),
        ),
        ("Emulation.setCPUThrottlingRate", r#"{"rate":1}"#.to_owned()),
    ]
}

/// The Chrome major version in a user agent (`Chrome/131.0.0.0`).
fn chrome_version(agent: &str) -> &str {
    agent
        .split("Chrome/")
        .nth(1)
        .and_then(|rest| rest.split('.').next())
        .filter(|v| !v.is_empty() && v.bytes().all(|b| b.is_ascii_digit()))
        .unwrap_or("0")
}

/// The user agent of a device's browser (reduced forms, as the real browsers send them).
fn device_agent(agent: Agent, browser: &str) -> Option<String> {
    const IOS: &str = "18_0";
    const SAFARI: &str = "18.0";
    Some(match agent {
        Agent::Iphone => format!(
            "Mozilla/5.0 (iPhone; CPU iPhone OS {IOS} like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/{SAFARI} Mobile/15E148 Safari/604.1"
        ),
        Agent::Ipad => format!(
            "Mozilla/5.0 (iPad; CPU OS {IOS} like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/{SAFARI} Mobile/15E148 Safari/604.1"
        ),
        Agent::Android => format!(
            "Mozilla/5.0 (Linux; Android 10; K) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/{}.0.0.0 Mobile Safari/537.36",
            chrome_version(browser)
        ),
        Agent::Desktop => return None,
    })
}

/// `text` as a JSON string literal.
fn json_string(text: &str) -> String {
    serde_json::Value::String(text.to_owned()).to_string()
}

/// Sizes of the layout (`[layout] responsive_*`, logical px).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Metrics {
    pub bar_height: f32,
    pub margin: f32,
    pub bezel: f32,
    pub phone_radius: f32,
    pub tablet_radius: f32,
    pub label_gap: f32,
    /// Height of the size label's line.
    pub label_height: f32,
}

impl Metrics {
    pub fn from_config(l: &axion_config::Layout, label_height: f32) -> Self {
        Self {
            bar_height: l.responsive_bar_height.max(0.0),
            margin: l.responsive_margin.max(0.0),
            bezel: l.responsive_bezel.max(0.0),
            phone_radius: l.responsive_phone_radius.max(0.0),
            tablet_radius: l.responsive_tablet_radius.max(0.0),
            label_gap: l.responsive_label_gap.max(0.0),
            label_height,
        }
    }
}

/// The device frame: its outer rectangle and corner radius, and the screen's corner radius.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bezel {
    pub rect: Rect,
    pub radius: f32,
    pub screen_radius: f32,
}

/// Where everything of the mode lies (logical px).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Placement {
    /// The toolbar, along the top of the page area.
    pub bar: Rect,
    /// The page: the device's screen as shown (whole logical px).
    pub screen: Rect,
    /// Shown size / CSS size.
    pub scale: f32,
    pub bezel: Option<Bezel>,
    /// The size label's line, under the device.
    pub label: Rect,
}

#[cfg(test)]
impl Placement {
    /// The page's CSS point under the window point `p`.
    pub fn page_point(&self, p: Vec2) -> Vec2 {
        (p - self.screen.origin) / self.scale.max(f32::EPSILON)
    }

    /// The window point of the page's CSS point `css`.
    pub fn window_point(&self, css: Vec2) -> Vec2 {
        self.screen.origin + css * self.scale
    }
}

/// Lays the mode out in the page area `card`: the toolbar along its top (`bar`: false leaves
/// it out, F11), the device centred in the rest, scaled down to fit (with its frame and the
/// label under it).
pub fn place(card: Rect, bar: bool, r: &Responsive, m: &Metrics, show_frame: bool) -> Placement {
    let bar_height = if bar { m.bar_height.min(card.size.y) } else { 0.0 };
    let bar_rect = Rect { origin: card.origin, size: Vec2::new(card.size.x, bar_height) };
    let area = Rect {
        origin: card.origin + Vec2::new(0.0, bar_height),
        size: Vec2::new(card.size.x, (card.size.y - bar_height).max(1.0)),
    };
    let shape = r.shape();
    let framed = show_frame && r.frame && shape != Shape::Desktop;
    let bezel = if framed { m.bezel } else { 0.0 };
    let (w, h) = r.size();
    let css = Vec2::new(w.max(1) as f32, h.max(1) as f32);
    // The room for the screen: the area less the margins, the frame and the label's line.
    let label_room = m.label_height + m.label_gap;
    let room = Vec2::new(
        area.size.x - 2.0 * (m.margin + bezel),
        area.size.y - 2.0 * (m.margin + bezel) - label_room,
    )
    .max(Vec2::ONE);
    let fit = (room / css).min_element().min(1.0);
    let wanted = match r.scale {
        Scale::Fit => fit,
        Scale::Percent(p) => (p as f32 / 100.0).min(fit),
    };
    // Whole pixels on screen (the view's size is whole logical px); the scale follows them.
    let shown = (css * wanted).round().max(Vec2::ONE);
    let scale = shown.x / css.x;
    // Centred in the area, the label's line under the device included.
    let block = Vec2::new(shown.x + 2.0 * bezel, shown.y + 2.0 * bezel + label_room);
    let top_left = (area.origin + (area.size - block) * 0.5).max(area.origin).round();
    let screen = Rect { origin: top_left + Vec2::splat(bezel), size: shown };
    let bezel_info = framed.then(|| {
        let radius = match shape {
            Shape::Phone => m.phone_radius,
            _ => m.tablet_radius,
        } * scale.max(0.25);
        let rect = Rect { origin: top_left, size: shown + Vec2::splat(2.0 * bezel) };
        Bezel { rect, radius, screen_radius: (radius - bezel).max(0.0) }
    });
    let label = Rect {
        origin: Vec2::new(area.origin.x, top_left.y + shown.y + 2.0 * bezel + m.label_gap),
        size: Vec2::new(area.size.x, m.label_height),
    };
    Placement { bar: bar_rect, screen, scale, bezel: bezel_info, label }
}

/// The label under the device: "iPhone 15 · 393 × 852 · 75 %" (the name only for devices of
/// the table).
pub fn size_label(r: &Responsive, scale: f32) -> String {
    let (w, h) = r.size();
    let percent = (scale * 100.0).round() as u32;
    match r.device() {
        Some(d) => format!("{} · {w} × {h} · {percent} %", d.name),
        None => format!("{w} × {h} · {percent} %"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn metrics() -> Metrics {
        Metrics {
            bar_height: 52.0,
            margin: 24.0,
            bezel: 12.0,
            phone_radius: 52.0,
            tablet_radius: 30.0,
            label_gap: 8.0,
            label_height: 16.0,
        }
    }

    fn card() -> Rect {
        Rect { origin: Vec2::new(0.0, 100.0), size: Vec2::new(1400.0, 800.0) }
    }

    #[test]
    fn the_table_is_sane() {
        let mut ids = std::collections::HashSet::new();
        for d in DEVICES {
            assert!(ids.insert(d.id), "{} twice", d.id);
            assert!(
                d.width >= MIN_SIZE && d.height >= MIN_SIZE && d.width <= MAX_SIZE && d.height <= MAX_SIZE
            );
            assert!(d.dpr >= 1.0);
            assert_eq!(d.touch, d.mobile, "{}: phones and tablets touch, desktops don't", d.id);
            match d.shape {
                Shape::Desktop => assert!(d.width > d.height && d.agent == Agent::Desktop),
                _ => assert!(d.width < d.height, "{}: portrait", d.id),
            }
        }
        for id in [
            "iphone-se",
            "iphone-15",
            "iphone-15-pro-max",
            "pixel-8",
            "galaxy-s23",
            "ipad-mini",
            "ipad-pro-11",
        ] {
            assert!(DEVICES.iter().any(|d| d.id == id), "{id}");
        }
        let iphone = &DEVICES[device_index("iphone-15")];
        assert_eq!((iphone.width, iphone.height, iphone.dpr), (393, 852, 3.0));
        assert_eq!(device_index("no-such-device"), 0);
        assert_eq!(device_index(&axion_config::Config::default().devtools.responsive_mode_default_preset), 1);
    }

    #[test]
    fn a_tall_phone_is_scaled_to_fit_and_centred() {
        let r = Responsive::new(device_index("iphone-15"), true);
        let p = place(card(), true, &r, &metrics(), true);
        assert!(p.scale < 1.0);
        assert_eq!(p.bar, Rect { origin: Vec2::new(0.0, 100.0), size: Vec2::new(1400.0, 52.0) });
        // 852 + 2·(24 + 12) + 24 > 748: it is scaled down to fit the height.
        let room = 800.0 - 52.0 - 2.0 * 36.0 - 24.0;
        assert!(p.screen.size.y <= room && p.screen.size.y >= room - 1.0, "{:?}", p.screen);
        let bezel = p.bezel.expect("a phone has a frame");
        let centre = bezel.rect.center().x;
        assert!((centre - 700.0).abs() <= 1.0, "centred: {centre}");
        assert_eq!(bezel.rect.origin + Vec2::splat(12.0), p.screen.origin);
        assert!(p.label.origin.y >= bezel.rect.origin.y + bezel.rect.size.y);
    }

    #[test]
    fn small_devices_stay_at_full_size() {
        let mut r = Responsive::new(device_index("iphone-se"), false);
        let big = Rect { origin: Vec2::ZERO, size: Vec2::new(2000.0, 1400.0) };
        let p = place(big, true, &r, &metrics(), true);
        assert_eq!((p.scale, p.screen.size), (1.0, Vec2::new(375.0, 667.0)));
        assert!(p.bezel.is_none(), "the tab's frame is off");
        r.scale = Scale::Percent(50);
        let p = place(big, true, &r, &metrics(), true);
        assert_eq!(p.screen.size, Vec2::new(188.0, 334.0));
        assert!((p.scale - 188.0 / 375.0).abs() < 1e-6);
        // Centred in the area under the bar (with the label's line under the device).
        let area_mid = (52.0 + 1400.0) / 2.0;
        let mid = p.screen.center().y + (16.0 + 8.0) / 2.0;
        assert!((mid - area_mid).abs() <= 1.0, "{mid} vs {area_mid}");
    }

    #[test]
    fn large_devices_scale_down_and_percentages_are_capped() {
        let mut r = Responsive::new(device_index("desktop-1920"), true);
        let p = place(card(), true, &r, &metrics(), true);
        assert!(p.bezel.is_none(), "desktops have no frame");
        assert!(p.scale < 1.0);
        assert!(p.screen.size.x <= 1400.0 - 48.0 && p.screen.size.y <= 800.0 - 52.0 - 48.0 - 24.0);
        r.scale = Scale::Percent(100);
        assert_eq!(place(card(), true, &r, &metrics(), true), p, "100 % does not fit: as Fit");
    }

    #[test]
    fn mapping_goes_both_ways() {
        let r = Responsive::new(device_index("desktop-1920"), true);
        let p = place(card(), true, &r, &metrics(), true);
        let css = Vec2::new(960.0, 540.0);
        let w = p.window_point(css);
        assert!((p.page_point(w) - css).length() < 1e-3);
        assert_eq!(p.page_point(p.screen.origin), Vec2::ZERO);
        let corner = p.screen.origin + p.screen.size;
        assert!((p.page_point(corner) - Vec2::new(1920.0, 1080.0)).length() < 0.5);
    }

    #[test]
    fn rotating_swaps_and_typing_leaves_the_device() {
        let mut r = Responsive::new(device_index("pixel-8"), true);
        r.rotate();
        assert_eq!(r.size(), (915, 412));
        r.set_size(915, 412);
        assert_eq!(r.preset, Some(device_index("pixel-8")), "the same size is still the device");
        r.set_size(800, 400);
        assert_eq!((r.size(), r.preset), ((800, 400), None));
        r.set_size(1, 99_999);
        assert_eq!(r.size(), (MIN_SIZE, MAX_SIZE));
        assert_eq!(r.shape(), Shape::Phone);
    }

    #[test]
    fn commands_describe_the_device() {
        let browser = "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/156.0.0.0 Safari/537.36";
        let mut r = Responsive::new(device_index("pixel-8"), true);
        r.network = Network::Offline;
        r.cpu_rate = 4;
        let commands = r.commands(0.5, browser);
        let get = |m: &str| -> serde_json::Value {
            let (_, p) = commands.iter().find(|(x, _)| *x == m).expect(m);
            serde_json::from_str(p).expect("JSON")
        };
        let metrics = get("Emulation.setDeviceMetricsOverride");
        assert_eq!(metrics["width"], 412);
        assert_eq!(metrics["height"], 915);
        assert_eq!(metrics["deviceScaleFactor"], 2.625);
        assert_eq!(metrics["mobile"], true);
        assert_eq!(metrics["scale"], 0.5);
        assert_eq!(metrics["screenOrientation"]["type"], "portraitPrimary");
        assert_eq!(get("Emulation.setTouchEmulationEnabled")["enabled"], true);
        assert_eq!(get("Emulation.setEmitTouchEventsForMouse")["enabled"], true);
        let agent =
            get("Emulation.setUserAgentOverride")["userAgent"].as_str().unwrap_or_default().to_owned();
        assert!(agent.contains("Android") && agent.contains("Chrome/156.0.0.0 Mobile"), "{agent}");
        assert_eq!(get("Network.emulateNetworkConditions")["offline"], true);
        assert_eq!(get("Emulation.setCPUThrottlingRate")["rate"], 4);

        r.rotate();
        r.agent = AgentChoice::Custom;
        r.custom_agent = "Test \"Agent\"".into();
        let commands = r.commands(1.0, browser);
        let (_, p) = commands.iter().find(|(m, _)| *m == "Emulation.setUserAgentOverride").expect("agent");
        let v: serde_json::Value = serde_json::from_str(p).expect("JSON");
        assert_eq!(v["userAgent"], "Test \"Agent\"");
        let (_, p) =
            commands.iter().find(|(m, _)| *m == "Emulation.setDeviceMetricsOverride").expect("metrics");
        let v: serde_json::Value = serde_json::from_str(p).expect("JSON");
        assert_eq!(
            (v["width"].as_u64(), v["screenOrientation"]["type"].as_str()),
            (Some(915), Some("landscapePrimary"))
        );

        let desktop = Responsive::new(device_index("desktop-1366"), true);
        assert_eq!(desktop.user_agent(browser), None, "a desktop keeps the browser's agent");
        for (m, p) in clear_commands() {
            assert!(p.is_empty() || serde_json::from_str::<serde_json::Value>(&p).is_ok(), "{m}");
        }
    }

    #[test]
    fn the_label_names_the_device_and_the_scale() {
        let mut r = Responsive::new(device_index("iphone-15"), true);
        assert_eq!(size_label(&r, 0.75), "iPhone 15 · 393 × 852 · 75 %");
        r.set_size(500, 700);
        assert_eq!(size_label(&r, 1.0), "500 × 700 · 100 %");
    }
}
