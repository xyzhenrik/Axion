//! One stable colour per page for the window around it (`appearance.tint_from_page`, Safari's
//! "colour in tab bar") and for flipping the chrome light or dark (`appearance.adapt_to_page`).
//!
//! In `top` mode (`appearance.tint_mode`, the default) the toolbar and tab bar take a muted
//! colour of the page's top edge: the average of a thin strip measured on the GPU
//! ([`chrome_tint`] mixes it into the chrome's grey, [`TintFade`] fades between pages and
//! tabs). Grey, white and black pages leave the chrome neutral.
//!
//! In `neutral` mode (`appearance.tint_mode`, the default) the page's colour is never used.
//! In `extreme` mode the colour is the page's darkest
//! prominent colour on a dark page and its lightest on a light page, taken from the top region
//! of the page (next to the bar). In `dominant` mode it is the page's `theme-color` if it has
//! one, else the colour most of the page shows, evened out into a calm light or dark tone.
//! Both come from a histogram over a small grid of the frame measured on the GPU once the page
//! has loaded (`extreme` uses `theme-color` only with `tint_prefer_theme_color`). It is worked
//! out again only when the
//! page loads, its theme colours change or the colour scheme switches - never while scrolling -
//! and the window takes the colour at once.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use axion_config::{Appearance, TintMode};
use axion_engine::{ThemeColor, ViewId};

/// Bits kept per channel for the histogram (16 levels: near shades count as one colour).
const HISTOGRAM_BITS: u32 = 4;
/// The top quarter of the page (next to the bar) counts this much more.
const TOP_WEIGHT: f32 = 2.0;
/// A light colour is at least this light, a dark one at most this light (HSL lightness).
const LIGHT_MIN: f32 = 0.86;
const DARK_MAX: f32 = 0.20;
/// The colour's saturation is capped here, so the window never turns garish.
const MAX_SATURATION: f32 = 0.55;

/// The tint settings (`appearance.tint_*`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TintParams {
    pub mode: TintMode,
    pub top_region: f32,
    pub min_coverage: f32,
    pub prefer_theme_color: bool,
}

impl TintParams {
    pub fn from_config(a: &Appearance) -> Self {
        Self {
            mode: a.tint_mode,
            top_region: a.tint_top_region,
            min_coverage: a.tint_min_coverage,
            prefer_theme_color: a.tint_prefer_theme_color,
        }
    }
}

/// What a frame measurement found.
#[derive(Clone, Copy)]
struct Measured {
    /// The colour most of the page shows.
    dominant: [u8; 3],
    /// The page's darkest or lightest prominent colour (per the page's brightness side).
    extreme: [u8; 3],
}

#[derive(Default)]
struct PageColor {
    /// The page's theme colours (all of them, with their media queries).
    theme: Vec<ThemeColor>,
    /// The measured colours.
    measured: Option<Measured>,
    /// When to measure the page's frame.
    measure_at: Option<Instant>,
}

/// The page colours of all tabs, and the window tint moving between them.
pub struct PageTint {
    pages: HashMap<ViewId, PageColor>,
    /// The tab whose frame is being measured.
    measuring: Option<ViewId>,
    dark: bool,
}

impl PageTint {
    pub fn new(dark: bool) -> Self {
        Self { pages: HashMap::new(), measuring: None, dark }
    }

    /// A new page started loading in `view`: its theme colours are the old page's no more.
    pub fn page_started(&mut self, view: ViewId) {
        let page = self.pages.entry(view).or_default();
        page.theme.clear();
        page.measure_at = None;
    }

    /// The page finished loading: measure it once `delay` has passed (late styles are in).
    pub fn page_loaded(&mut self, view: ViewId, delay: Duration) {
        self.pages.entry(view).or_default().measure_at = Some(Instant::now() + delay);
    }

    /// The page reported its theme colours.
    /// The page reported its theme colours. When they change on a page that is already shown
    /// (a script restyled it), it is measured again after `delay`.
    pub fn theme_colors(&mut self, view: ViewId, colors: &[ThemeColor], delay: Duration) {
        let page = self.pages.entry(view).or_default();
        if page.theme != colors {
            if page.measured.is_some() {
                page.measure_at = Some(Instant::now() + delay);
            }
            page.theme = colors.to_vec();
        }
    }

    /// The colour scheme switched: pages may look different now, measure the shown one again.
    pub fn set_dark(&mut self, dark: bool, shown: Option<ViewId>, delay: Duration) {
        if dark == self.dark {
            return;
        }
        self.dark = dark;
        for page in self.pages.values_mut() {
            page.measured = None;
        }
        if let Some(view) = shown {
            self.pages.entry(view).or_default().measure_at = Some(Instant::now() + delay);
        }
    }

    /// `view` was shown: if it has no colour yet, measure it soon.
    pub fn shown(&mut self, view: ViewId, loading: bool, delay: Duration) {
        let page = self.pages.entry(view).or_default();
        if !loading && page.measured.is_none() && page.measure_at.is_none() {
            page.measure_at = Some(Instant::now() + delay);
        }
    }

    pub fn closed(&mut self, view: ViewId) {
        self.pages.remove(&view);
    }

    /// Whether `view`'s frame should be measured now (then call [`PageTint::measuring`]).
    pub fn wants_measure(&self, view: ViewId) -> bool {
        self.measuring.is_none()
            && self.pages.get(&view).and_then(|p| p.measure_at).is_some_and(|at| Instant::now() >= at)
    }

    /// A measurement of `view`'s frame started.
    pub fn measuring(&mut self, view: ViewId) {
        self.measuring = Some(view);
        if let Some(page) = self.pages.get_mut(&view) {
            page.measure_at = None;
        }
    }

    /// The measurement finished: the frame's colours, row by row (top first).
    pub fn measured(&mut self, cells: &[[u8; 3]], params: &TintParams) {
        let Some(view) = self.measuring.take() else { return };
        if let Some(dominant) = dominant_color(cells) {
            let extreme = extreme_color(cells, params.top_region, params.min_coverage).unwrap_or(dominant);
            self.pages.entry(view).or_default().measured = Some(Measured { dominant, extreme });
        }
    }

    /// The colour of `view`'s page (sRGB 0–1): in `extreme` mode the page's darkest/lightest
    /// prominent colour (saturation capped), in `dominant` mode a calm tone of the scheme.
    pub fn color(&self, view: ViewId, params: &TintParams) -> Option<[f32; 3]> {
        let page = self.pages.get(&view)?;
        let theme = theme_color(&page.theme, self.dark);
        match params.mode {
            // `top` tints the bars, not the window (see `chrome_tint`).
            TintMode::Neutral | TintMode::Top => None,
            TintMode::Dominant => Some(in_scheme(theme.or(page.measured.map(|m| m.dominant))?, self.dark)),
            TintMode::Extreme => {
                let theme = theme.filter(|_| params.prefer_theme_color);
                Some(cap_saturation(theme.or(page.measured.map(|m| m.extreme))?))
            }
        }
    }
}

/// Page colours with less chroma than this (max - min of sRGB) count as grey: no tint.
const GREY_CHROMA: f32 = 0.06;
/// From this chroma on the page's colour mixes in fully (`tint_strength`).
const FULL_CHROMA: f32 = 0.22;
/// The page's hue goes into the chrome at most this saturated (HSL), so it stays a dull tone.
const TINT_SATURATION: f32 = 0.5;
/// The page's colour is lightened to at least this (HSL lightness) before it goes into a light
/// chrome, darkened to at most `TINT_DARK_MAX` for a dark one: the chrome keeps its side.
const TINT_LIGHT_MIN: f32 = 0.75;
const TINT_DARK_MAX: f32 = 0.3;

/// The chrome's surface colour (`chrome`, the neutral grey of the scheme, sRGB 0-1) with a
/// muted version of the page's top colour (`page`) mixed in, `strength` (0-1) of it: the
/// page's colour desaturated and lightened (light chrome) or darkened (dark chrome) toward the
/// chrome's side, so light stays light and dark stays dark.
/// Grey, white and black pages leave the chrome as it is; weakly coloured ones tint it less.
pub fn chrome_tint(chrome: [f32; 3], page: [f32; 3], strength: f32) -> [f32; 3] {
    let chroma = page.iter().copied().fold(0.0f32, f32::max) - page.iter().copied().fold(1.0f32, f32::min);
    let t = ((chroma - GREY_CHROMA) / (FULL_CHROMA - GREY_CHROMA)).clamp(0.0, 1.0);
    let weight = strength.clamp(0.0, 1.0) * t * t * (3.0 - 2.0 * t);
    if weight <= 0.0 {
        return chrome;
    }
    let (h, s, l) = to_hsl(page);
    let light_chrome = lightness(chrome) >= 0.5;
    let l = if light_chrome { l.max(TINT_LIGHT_MIN) } else { l.min(TINT_DARK_MAX) };
    let muted = from_hsl(h, s.min(TINT_SATURATION), l);
    std::array::from_fn(|i| chrome[i] + (muted[i] - chrome[i]) * weight)
}

/// The bars' colour moving to a new target: a fade of `seconds` (eased) from wherever it is,
/// so a page or tab change never jumps.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TintFade {
    from: [f32; 3],
    to: [f32; 3],
    /// Seconds into the fade.
    t: f32,
}

impl TintFade {
    pub fn new(color: [f32; 3]) -> Self {
        Self { from: color, to: color, t: 0.0 }
    }

    /// The colour now, `seconds` being the fade's length.
    pub fn value(&self, seconds: f32) -> [f32; 3] {
        let k = if seconds <= 0.0 { 1.0 } else { (self.t / seconds).clamp(0.0, 1.0) };
        let k = k * k * (3.0 - 2.0 * k);
        std::array::from_fn(|i| self.from[i] + (self.to[i] - self.from[i]) * k)
    }

    /// Aims at `target`: a new target starts a fade from the colour shown now.
    pub fn aim(&mut self, target: [f32; 3], seconds: f32) {
        let close = self.to.iter().zip(&target).all(|(a, b)| (a - b).abs() < 1.0 / 512.0);
        if !close {
            self.from = self.value(seconds);
            self.to = target;
            self.t = 0.0;
        }
    }

    /// Advances by `dt` seconds; returns whether it is still moving.
    pub fn step(&mut self, dt: f32, seconds: f32) -> bool {
        self.t += dt.max(0.0);
        self.t < seconds && self.from != self.to
    }
}

/// The theme colour for the scheme: one whose media query names it, else one without a query.
fn theme_color(colors: &[ThemeColor], dark: bool) -> Option<[u8; 3]> {
    let scheme = |media: &str| {
        let m: String = media.to_ascii_lowercase().chars().filter(|c| !c.is_whitespace()).collect();
        if m.contains("prefers-color-scheme:dark") {
            Some(true)
        } else if m.contains("prefers-color-scheme:light") {
            Some(false)
        } else {
            None
        }
    };
    colors
        .iter()
        .find(|c| scheme(&c.media) == Some(dark))
        .or_else(|| colors.iter().find(|c| scheme(&c.media).is_none()))
        .map(|c| c.rgb)
}

/// The colour most of the frame shows: the fullest bin of a coarse colour histogram (the
/// page's top quarter weighs more), as the average of the colours in it.
pub fn dominant_color(cells: &[[u8; 3]]) -> Option<[u8; 3]> {
    if cells.is_empty() {
        return None;
    }
    let side = (cells.len() as f32).sqrt().max(1.0) as usize;
    let shift = 8 - HISTOGRAM_BITS;
    let mut bins: HashMap<u32, (f32, [f32; 3])> = HashMap::new();
    for (i, c) in cells.iter().enumerate() {
        let weight = if i / side < side / 4 { TOP_WEIGHT } else { 1.0 };
        let key = (u32::from(c[0]) >> shift) << (2 * HISTOGRAM_BITS)
            | (u32::from(c[1]) >> shift) << HISTOGRAM_BITS
            | u32::from(c[2]) >> shift;
        let bin = bins.entry(key).or_insert((0.0, [0.0; 3]));
        bin.0 += weight;
        for (sum, channel) in bin.1.iter_mut().zip(c) {
            *sum += weight * f32::from(*channel);
        }
    }
    let (_, (weight, sum)) = bins.into_iter().max_by(|a, b| a.1.0.total_cmp(&b.1.0).then(b.0.cmp(&a.0)))?;
    Some(sum.map(|s| (s / weight).round().clamp(0.0, 255.0) as u8))
}

/// The darkest prominent colour of the page's top region if the page is dark overall (its
/// dominant colour is darker than mid grey), else the lightest. A colour is prominent when its
/// histogram bin holds at least `min_coverage` of the region's cells, so a few stray pixels
/// (a logo, an antialiased edge) never decide it. `top_region` is the share of the page's
/// height, from the top, that is looked at.
pub fn extreme_color(cells: &[[u8; 3]], top_region: f32, min_coverage: f32) -> Option<[u8; 3]> {
    if cells.is_empty() {
        return None;
    }
    let side = (cells.len() as f32).sqrt().max(1.0) as usize;
    let rows = ((side as f32 * top_region.clamp(0.0, 1.0)).ceil() as usize).clamp(1, side);
    let region = &cells[..(rows * side).min(cells.len())];
    let dark_page = lightness(dominant_color(cells)?.map(|c| f32::from(c) / 255.0)) < 0.5;
    let shift = 8 - HISTOGRAM_BITS;
    let mut bins: HashMap<u32, (usize, [u32; 3])> = HashMap::new();
    for c in region {
        let key = (u32::from(c[0]) >> shift) << (2 * HISTOGRAM_BITS)
            | (u32::from(c[1]) >> shift) << HISTOGRAM_BITS
            | u32::from(c[2]) >> shift;
        let bin = bins.entry(key).or_insert((0, [0; 3]));
        bin.0 += 1;
        for (sum, channel) in bin.1.iter_mut().zip(c) {
            *sum += u32::from(*channel);
        }
    }
    let needed = ((region.len() as f32 * min_coverage.clamp(0.0, 1.0)).ceil() as usize).max(1);
    let luma = |c: &[u8; 3]| lightness(c.map(|v| f32::from(v) / 255.0));
    let prominent = bins
        .into_iter()
        .filter(|(_, (count, _))| *count >= needed)
        .map(|(key, (count, sum))| (key, sum.map(|s| (s as f32 / count as f32).round() as u8)));
    let best = if dark_page {
        prominent.min_by(|a, b| luma(&a.1).total_cmp(&luma(&b.1)).then(a.0.cmp(&b.0)))
    } else {
        prominent.max_by(|a, b| luma(&a.1).total_cmp(&luma(&b.1)).then(b.0.cmp(&a.0)))
    };
    best.map(|(_, color)| color)
}

/// `rgb` with its saturation capped, so the window never turns garish.
pub fn cap_saturation(rgb: [u8; 3]) -> [f32; 3] {
    let (h, s, l) = to_hsl(rgb.map(|c| f32::from(c) / 255.0));
    from_hsl(h, s.min(MAX_SATURATION), l)
}

/// `rgb` as a calm tone of the current scheme: the page's hue, light in light mode and dark
/// in dark mode, so switching the mode switches the tint with it.
pub fn in_scheme(rgb: [u8; 3], dark: bool) -> [f32; 3] {
    let color = rgb.map(|c| f32::from(c) / 255.0);
    let (h, s, l) = to_hsl(color);
    let l = if dark { l.min(DARK_MAX) } else { l.max(LIGHT_MIN) };
    from_hsl(h, s.min(MAX_SATURATION), l)
}

/// Rec. 709 luma of an sRGB colour (what the eye judges as light or dark).
pub fn lightness(c: [f32; 3]) -> f32 {
    0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2]
}

fn to_hsl([r, g, b]: [f32; 3]) -> (f32, f32, f32) {
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let l = (max + min) / 2.0;
    let d = max - min;
    if d <= f32::EPSILON {
        return (0.0, 0.0, l);
    }
    let s = d / (1.0 - (2.0 * l - 1.0).abs()).max(f32::EPSILON);
    let h = if max == r {
        ((g - b) / d).rem_euclid(6.0)
    } else if max == g {
        (b - r) / d + 2.0
    } else {
        (r - g) / d + 4.0
    } * 60.0;
    (h, s.min(1.0), l)
}

fn from_hsl(h: f32, s: f32, l: f32) -> [f32; 3] {
    let c = (1.0 - (2.0 * l - 1.0).abs()) * s;
    let x = c * (1.0 - ((h / 60.0).rem_euclid(2.0) - 1.0).abs());
    let m = l - c / 2.0;
    let (r, g, b) = match h {
        h if h < 60.0 => (c, x, 0.0),
        h if h < 120.0 => (x, c, 0.0),
        h if h < 180.0 => (0.0, c, x),
        h if h < 240.0 => (0.0, x, c),
        h if h < 300.0 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    [r + m, g + m, b + m].map(|v| v.clamp(0.0, 1.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    const DOM: TintParams = TintParams {
        mode: TintMode::Dominant,
        top_region: 0.25,
        min_coverage: 0.03,
        prefer_theme_color: false,
    };
    const EXT: TintParams = TintParams { mode: TintMode::Extreme, ..DOM };

    /// A 32x32 frame of `body`, its top `rows` rows `top`, with `n` cells of `accent` in the body.
    fn frame(body: [u8; 3], top: [u8; 3], rows: usize, accent: [u8; 3], n: usize) -> Vec<[u8; 3]> {
        let mut cells = vec![body; 32 * 32];
        cells[..rows * 32].fill(top);
        for c in cells.iter_mut().skip(32 * 20).take(n) {
            *c = accent;
        }
        cells
    }

    #[test]
    fn dark_page_gives_its_darkest_prominent_colour() {
        // Dark grey body, a slightly lighter header band across the top, a few near-black specks.
        let mut cells = frame([30, 32, 36], [48, 50, 56], 8, [255, 255, 255], 100);
        cells[2] = [0, 0, 0];
        cells[40] = [0, 0, 0];
        // The top region is mostly the header band; the black specks are not prominent.
        let c = extreme_color(&cells, 0.25, 0.03).unwrap();
        assert!(c.iter().zip([48, 50, 56]).all(|(a, b)| a.abs_diff(b) <= 8), "{c:?}");
        // With the whole page as region the darker body colour wins.
        let c = extreme_color(&cells, 1.0, 0.03).unwrap();
        assert!(c.iter().zip([30, 32, 36]).all(|(a, b)| a.abs_diff(b) <= 8), "{c:?}");
    }

    #[test]
    fn light_page_gives_its_lightest_prominent_colour() {
        // Light grey body with a pure white header band and a dark text strip.
        let cells = frame([236, 236, 240], [255, 255, 255], 5, [20, 20, 20], 300);
        let c = extreme_color(&cells, 0.25, 0.03).unwrap();
        assert!(c.iter().all(|&v| v >= 250), "{c:?}");
    }

    #[test]
    fn colourful_page_ignores_the_accent() {
        // A white page with a big saturated hero below the header: the tint is white, not the hero.
        let cells = frame([250, 250, 250], [250, 250, 250], 4, [230, 40, 90], 300);
        let c = extreme_color(&cells, 0.25, 0.03).unwrap();
        assert!(c.iter().all(|&v| v >= 240), "{c:?}");
        // A single tiny accent in the top region is not prominent either.
        let mut cells = cells;
        cells[5] = [0, 0, 0];
        assert!(extreme_color(&cells, 0.25, 0.03).unwrap().iter().all(|&v| v >= 240));
        assert_eq!(extreme_color(&[], 0.25, 0.03), None);
    }

    #[test]
    fn extreme_mode_keeps_the_page_colour_and_theme_is_opt_in() {
        let view = ViewId(2);
        let mut tint = PageTint::new(false);
        tint.page_loaded(view, Duration::ZERO);
        tint.measuring(view);
        tint.measured(&frame([20, 24, 40], [20, 24, 40], 8, [255, 255, 255], 50), &EXT);
        let c = tint.color(view, &EXT).unwrap();
        // Dark page, light scheme: still dark (the chrome flips instead of the tint).
        assert!(lightness(c) < 0.2, "{c:?}");
        tint.theme_colors(view, &[ThemeColor { rgb: [200, 30, 30], media: String::new() }], Duration::ZERO);
        assert_eq!(tint.color(view, &EXT), Some(c), "theme-color ignored by default");
        let themed = tint.color(view, &TintParams { prefer_theme_color: true, ..EXT }).unwrap();
        assert!(themed[0] > 0.6, "{themed:?}");
    }

    #[test]
    fn the_prevalent_colour_wins_over_a_brighter_minority() {
        // A dark page (GitHub-like) with some white text and a blue button.
        let mut cells = vec![[13, 17, 23]; 32 * 32];
        for c in cells.iter_mut().skip(300).step_by(5) {
            *c = [255, 255, 255];
        }
        cells[900] = [46, 107, 255];
        let color = dominant_color(&cells).unwrap();
        assert!(color.iter().zip([13, 17, 23]).all(|(a, b)| a.abs_diff(b) <= 2), "{color:?}");
        assert_eq!(dominant_color(&[]), None);
    }

    #[test]
    fn colours_become_calm_tones_of_the_scheme() {
        let white = in_scheme([255, 255, 255], false);
        assert!(white.iter().all(|c| (c - 1.0).abs() < 1e-3));
        let mid_blue = in_scheme([60, 110, 200], true);
        assert!(lightness(mid_blue) < 0.25, "{mid_blue:?}");
        let pale = in_scheme([200, 210, 230], false);
        assert!(lightness(pale) > 0.8, "{pale:?}");
        let neon = in_scheme([255, 0, 255], false);
        let (_, s, _) = to_hsl(neon);
        assert!(s <= MAX_SATURATION + 1e-3);
    }

    const LIGHT_CHROME: [f32; 3] = [0.949, 0.949, 0.969];
    const DARK_CHROME: [f32; 3] = [0.110, 0.110, 0.118];

    fn close(a: [f32; 3], b: [f32; 3], eps: f32) -> bool {
        a.iter().zip(&b).all(|(x, y)| (x - y).abs() <= eps)
    }

    #[test]
    fn grey_pages_leave_the_chrome_neutral() {
        for page in [[1.0, 1.0, 1.0], [0.0, 0.0, 0.0], [0.5, 0.5, 0.52], [0.13, 0.13, 0.14]] {
            for chrome in [LIGHT_CHROME, DARK_CHROME] {
                assert_eq!(chrome_tint(chrome, page, 0.35), chrome, "{page:?}");
            }
        }
    }

    #[test]
    fn coloured_pages_tint_the_chrome_a_muted_third() {
        let red = [0.85, 0.1, 0.1];
        for chrome in [LIGHT_CHROME, DARK_CHROME] {
            let tinted = chrome_tint(chrome, red, 0.35);
            // Reddish, but a dull tone of the chrome: red leads, the chrome keeps its side.
            assert!(tinted[0] > tinted[1] + 0.03 && tinted[0] > tinted[2], "{tinted:?}");
            assert!((lightness(tinted) - lightness(chrome)).abs() < 0.12, "{tinted:?}");
            assert_eq!(lightness(tinted) > 0.5, lightness(chrome) > 0.5);
            let (_, s, _) = to_hsl(tinted);
            assert!(s <= TINT_SATURATION, "muted: {s}");
            // Stronger: more of it; none: the chrome.
            let more = chrome_tint(chrome, red, 0.7);
            assert!(more[0] - more[1] > tinted[0] - tinted[1]);
            assert_eq!(chrome_tint(chrome, red, 0.0), chrome);
        }
        // Green stays green.
        for chrome in [LIGHT_CHROME, DARK_CHROME] {
            let green = chrome_tint(chrome, [0.1, 0.7, 0.2], 0.35);
            assert!(green[1] > green[0] && green[1] > green[2], "{green:?}");
        }
        // A faint colour tints less than a strong one.
        let faint = chrome_tint(LIGHT_CHROME, [0.9, 0.82, 0.82], 0.35);
        let strong = chrome_tint(LIGHT_CHROME, red, 0.35);
        assert!(faint[0] - faint[1] < strong[0] - strong[1]);
    }

    #[test]
    fn the_bar_colour_fades_to_a_new_page() {
        let fade_s = 0.25;
        let mut fade = TintFade::new(LIGHT_CHROME);
        assert!(!fade.step(0.0, fade_s));
        let red = chrome_tint(LIGHT_CHROME, [0.85, 0.1, 0.1], 0.35);
        fade.aim(red, fade_s);
        assert_eq!(fade.value(fade_s), LIGHT_CHROME, "starts where it was");
        assert!(fade.step(0.125, fade_s));
        let half = fade.value(fade_s);
        assert!(close(half, std::array::from_fn(|i| 0.5 * (LIGHT_CHROME[i] + red[i])), 1e-4), "{half:?}");
        // A new target mid-way fades on from the colour shown, no jump.
        let green = chrome_tint(LIGHT_CHROME, [0.1, 0.7, 0.2], 0.35);
        fade.aim(green, fade_s);
        assert!(close(fade.value(fade_s), half, 1e-5));
        assert!(!fade.step(0.3, fade_s));
        assert!(close(fade.value(fade_s), green, 1e-6));
        // The same target again changes nothing.
        fade.aim(green, fade_s);
        assert!(!fade.step(0.0, fade_s));
        // No fade time: at once.
        fade.aim(LIGHT_CHROME, 0.0);
        assert_eq!(fade.value(0.0), LIGHT_CHROME);
    }

    #[test]
    fn the_tint_follows_the_mode() {
        let blue = [99, 124, 249];
        assert!(lightness(in_scheme(blue, true)) < 0.25);
        assert!(lightness(in_scheme(blue, false)) > 0.8);
    }

    #[test]
    fn neutral_mode_never_uses_the_page() {
        let view = ViewId(1);
        let mut tint = PageTint::new(false);
        tint.page_loaded(view, Duration::ZERO);
        tint.measuring(view);
        tint.measured(&[[200, 30, 30]; 4], &DOM);
        tint.theme_colors(view, &[ThemeColor { rgb: [200, 30, 30], media: String::new() }], Duration::ZERO);
        let neutral = TintParams { mode: TintMode::Neutral, ..DOM };
        assert_eq!(tint.color(view, &neutral), None);
        assert!(tint.color(view, &DOM).is_some());
    }

    #[test]
    fn theme_colour_for_the_scheme() {
        let colors = [
            ThemeColor { rgb: [1, 1, 1], media: "(prefers-color-scheme: dark)".into() },
            ThemeColor { rgb: [250, 250, 250], media: String::new() },
        ];
        assert_eq!(theme_color(&colors, true), Some([1, 1, 1]));
        assert_eq!(theme_color(&colors, false), Some([250, 250, 250]));
        assert_eq!(theme_color(&[], false), None);
    }

    #[test]
    fn measured_once_per_load_not_per_frame() {
        let view = ViewId(1);
        let mut tint = PageTint::new(false);
        assert!(!tint.wants_measure(view));
        tint.page_loaded(view, Duration::ZERO);
        assert!(tint.wants_measure(view));
        tint.measuring(view);
        assert!(!tint.wants_measure(view), "no second measurement while one runs");
        tint.measured(&[[255, 255, 255]; 4], &DOM);
        assert!(!tint.wants_measure(view), "and none after it: scrolling changes nothing");
        let measured = tint.color(view, &DOM).unwrap();
        // A theme colour takes precedence (its hue, in the light scheme's tone).
        tint.theme_colors(view, &[ThemeColor { rgb: [200, 30, 30], media: String::new() }], Duration::ZERO);
        let themed = tint.color(view, &DOM).unwrap();
        assert!(themed[0] > themed[2] && themed != measured, "{themed:?}");
        // The scheme switch measures again.
        tint.set_dark(true, Some(view), Duration::ZERO);
        assert!(tint.wants_measure(view));
    }
}
