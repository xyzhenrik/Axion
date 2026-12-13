//! One stable colour per page for the window around it (`appearance.tint_from_page`, Safari's
//! "colour in tab bar") and for flipping the chrome light or dark (`appearance.adapt_to_page`).
//!
//! In `top` mode (`appearance.tint_mode`, the default) the toolbar and tab bar take a soft,
//! blurred copy of what lies at the top of the page, like content scrolling under a frosted bar:
//! the page's top band is averaged on the GPU into a grid of cells whenever the page's frame
//! changes ([`band_grid`] blurs it into a soft 2D copy, [`band_mix`] mixes each
//! cell into the chrome's grey, [`BandFade`] glides between them).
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

    /// `view` moves to another window (`to`): its colours go with it.
    pub fn move_view(&mut self, view: ViewId, to: &mut Self) {
        if self.measuring == Some(view) {
            self.measuring = None;
        }
        if let Some(page) = self.pages.remove(&view) {
            to.pages.insert(view, page);
        }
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
            // `top` tints the bars, not the window (see `band_mix`).
            TintMode::Neutral | TintMode::Top => None,
            TintMode::Dominant => Some(in_scheme(theme.or(page.measured.map(|m| m.dominant))?, self.dark)),
            TintMode::Extreme => {
                let theme = theme.filter(|_| params.prefer_theme_color);
                Some(cap_saturation(theme.or(page.measured.map(|m| m.extreme))?))
            }
        }
    }
}

/// The frosted band never moves the chrome's lightness further than this (HSL), so icons and
/// text on it keep their contrast whatever scrolls under it.
const BAND_MAX_SHIFT: f32 = 0.16;

/// The chrome's surface colour (`chrome`, the neutral grey of the scheme, sRGB 0-1) with a
/// blurred page colour (`page`) showing through it, `strength` (0-1) of it, like content
/// scrolling under a frosted bar. White, black and grey show too (a dark gradient darkens the
/// bar, a bright thumbnail lights it), but the lightness never moves more than `BAND_MAX_SHIFT`.
pub fn band_mix(chrome: [f32; 3], page: [f32; 3], strength: f32) -> [f32; 3] {
    let weight = strength.clamp(0.0, 1.0);
    let mixed: [f32; 3] = std::array::from_fn(|i| chrome[i] + (page[i] - chrome[i]) * weight);
    let shift = lightness(mixed) - lightness(chrome);
    if shift.abs() <= BAND_MAX_SHIFT {
        return mixed;
    }
    let k = BAND_MAX_SHIFT / shift.abs();
    std::array::from_fn(|i| chrome[i] + (mixed[i] - chrome[i]) * k)
}

/// A page colour made fit for the band: dark but coloured cells (a black page with red shapes,
/// averaged with the black around them) are lifted toward `floor` (HSV value, 0-1) by their
/// saturation times `lift` (0-1), keeping hue and saturation, so they show as a faint glow
/// instead of vanishing next to the chrome's grey. Greys and black stay as they are: a uniform
/// dark page keeps a dark band.
pub fn band_lift(page: [f32; 3], lift: f32, floor: f32) -> [f32; 3] {
    let max = page[0].max(page[1]).max(page[2]);
    let min = page[0].min(page[1]).min(page[2]);
    if max <= 0.0 || max >= floor {
        return page;
    }
    let saturation = (max - min) / max;
    let value = max + (floor - max) * saturation * lift.clamp(0.0, 1.0);
    let k = value / max;
    page.map(|c| (c * k).clamp(0.0, 1.0))
}

/// The page's top band as a blurred `cols` x `rows` grid of colours (sRGB 0-1, row by row, top
/// first) from the probe's grid (`cells`, the same layout): a [1 2 1] blur `radius` times in
/// both directions (edges clamped), so the bars get a soft, frosted copy of what lies at the
/// page's top, with its shapes and colours in place.
pub fn band_grid(cells: &[[u8; 3]], cols: usize, radius: u32) -> Vec<[f32; 3]> {
    if cols == 0 || cells.len() < cols || !cells.len().is_multiple_of(cols) {
        return Vec::new();
    }
    let rows = cells.len() / cols;
    let mut out: Vec<[f32; 3]> = cells.iter().map(|c| c.map(|v| f32::from(v) / 255.0)).collect();
    for _ in 0..radius {
        let row = out.clone();
        for y in 0..rows {
            for x in 0..cols {
                let (l, r) = (row[y * cols + x.saturating_sub(1)], row[y * cols + (x + 1).min(cols - 1)]);
                out[y * cols + x] =
                    std::array::from_fn(|i| 0.25 * l[i] + 0.5 * row[y * cols + x][i] + 0.25 * r[i]);
            }
        }
        let col = out.clone();
        for y in 0..rows {
            for x in 0..cols {
                let (u, d) = (col[y.saturating_sub(1) * cols + x], col[(y + 1).min(rows - 1) * cols + x]);
                out[y * cols + x] =
                    std::array::from_fn(|i| 0.25 * u[i] + 0.5 * col[y * cols + x][i] + 0.25 * d[i]);
            }
        }
    }
    out
}

/// The bars' colours (one per band column) moving to new targets: each eases exponentially
/// toward its target, settling within about `seconds`, so a page or tab change never jumps
/// and scrolling content glides gently under the bar.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BandFade {
    shown: Vec<[f32; 3]>,
    target: Vec<[f32; 3]>,
}

/// Differences below this count as settled (half an 8-bit step).
const SETTLED: f32 = 1.0 / 512.0;

impl BandFade {
    /// The colours shown now.
    pub fn colors(&self) -> &[[f32; 3]] {
        &self.shown
    }

    /// Aims at `target`. A different number of columns starts there at once.
    pub fn aim(&mut self, target: Vec<[f32; 3]>) {
        if self.shown.len() != target.len() {
            self.shown.clone_from(&target);
        }
        self.target = target;
    }

    /// Advances by `dt` seconds toward the target; returns whether it is still moving.
    pub fn step(&mut self, dt: f32, seconds: f32) -> bool {
        // Three time constants: about 95 % of the way after `seconds`.
        let k = if seconds <= 0.0 { 1.0 } else { 1.0 - (-3.0 * dt.max(0.0) / seconds).exp() };
        let mut moving = false;
        for (shown, target) in self.shown.iter_mut().zip(&self.target) {
            for (s, t) in shown.iter_mut().zip(target) {
                *s += (t - *s) * k;
                if (t - *s).abs() < SETTLED {
                    *s = *t;
                } else {
                    moving = true;
                }
            }
        }
        moving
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
    fn coloured_pages_tint_the_chrome_softly() {
        let red = [0.85, 0.1, 0.1];
        for chrome in [LIGHT_CHROME, DARK_CHROME] {
            let tinted = band_mix(chrome, red, 0.1);
            // Reddish: red leads, the chrome keeps its side.
            assert!(tinted[0] > tinted[1] + 0.02 && tinted[0] > tinted[2], "{tinted:?}");
            assert!((lightness(tinted) - lightness(chrome)).abs() <= BAND_MAX_SHIFT + 1e-4, "{tinted:?}");
            assert_eq!(lightness(tinted) > 0.5, lightness(chrome) > 0.5);
            // Stronger: more of it; none: the chrome.
            let more = band_mix(chrome, red, 0.2);
            assert!(more[0] - more[1] > tinted[0] - tinted[1]);
            assert_eq!(band_mix(chrome, red, 0.0), chrome);
        }
        // Green stays green.
        for chrome in [LIGHT_CHROME, DARK_CHROME] {
            let green = band_mix(chrome, [0.1, 0.7, 0.2], 0.35);
            assert!(green[1] > green[0] && green[1] > green[2], "{green:?}");
        }
    }

    #[test]
    fn the_bar_colours_fade_to_a_new_page() {
        let fade_s = 0.25;
        let mut fade = BandFade::default();
        fade.aim(vec![LIGHT_CHROME; 3]);
        assert!(!fade.step(0.016, fade_s), "a first target is shown at once");
        let red = band_mix(LIGHT_CHROME, [0.85, 0.1, 0.1], 0.3);
        fade.aim(vec![red; 3]);
        assert_eq!(fade.colors()[0], LIGHT_CHROME, "starts where it was");
        assert!(fade.step(fade_s / 3.0, fade_s));
        let part = fade.colors()[0];
        // One time constant: about 63 % of the way.
        let k = (part[1] - LIGHT_CHROME[1]) / (red[1] - LIGHT_CHROME[1]);
        assert!((k - 0.632).abs() < 0.01, "{k}");
        // A new target mid-way goes on from the colour shown, no jump.
        let green = band_mix(LIGHT_CHROME, [0.1, 0.7, 0.2], 0.3);
        fade.aim(vec![green; 3]);
        assert_eq!(fade.colors()[0], part);
        let mut t = 0.0;
        while fade.step(0.016, fade_s) {
            t += 0.016;
            assert!(t < 4.0 * fade_s, "settles");
        }
        assert!(close(fade.colors()[2], green, 1e-6));
        // The same target again: nothing moves.
        fade.aim(vec![green; 3]);
        assert!(!fade.step(0.016, fade_s));
        // No fade time: at once.
        fade.aim(vec![LIGHT_CHROME; 3]);
        assert!(!fade.step(0.0, 0.0));
        assert_eq!(fade.colors()[1], LIGHT_CHROME);
    }

    /// A grid of `cols` x `rows` cells whose colour runs from `left` to `right`.
    fn ramp(cols: usize, rows: usize, left: [u8; 3], right: [u8; 3]) -> Vec<[u8; 3]> {
        let mut cells = Vec::new();
        for _ in 0..rows {
            for x in 0..cols {
                let t = x as f32 / (cols - 1) as f32;
                cells.push(std::array::from_fn(|i| {
                    (f32::from(left[i]) + (f32::from(right[i]) - f32::from(left[i])) * t).round() as u8
                }));
            }
        }
        cells
    }

    #[test]
    fn the_band_keeps_left_and_right_apart() {
        // A page whose top is red at the left and blue at the right.
        let cols = 12;
        let band = band_grid(&ramp(cols, 4, [220, 30, 30], [30, 60, 220]), cols, 2);
        assert_eq!(band.len(), cols * 4);
        assert!(band[0][0] > band[0][2] + 0.3, "left is red: {:?}", band[0]);
        assert!(band[cols - 1][2] > band[cols - 1][0] + 0.3, "right is blue: {:?}", band[cols - 1]);
        // In between it runs smoothly from one to the other.
        for pair in band[..cols].windows(2) {
            assert!(pair[1][0] <= pair[0][0] + 1e-5 && pair[1][2] >= pair[0][2] - 1e-5);
            assert!((pair[1][0] - pair[0][0]).abs() < 0.2);
        }
        // Mapped onto the chrome: reddish on the left, bluish on the right.
        for chrome in [LIGHT_CHROME, DARK_CHROME] {
            let l = band_mix(chrome, band[0], 0.3);
            let r = band_mix(chrome, band[cols - 1], 0.3);
            assert!(l[0] > l[2] && r[2] > r[0], "{l:?} {r:?}");
        }
        assert!(band_grid(&[], 12, 2).is_empty());
        assert!(band_grid(&[[0; 3]; 4], 0, 2).is_empty());
        assert!(band_grid(&[[0; 3]; 5], 2, 2).is_empty(), "a ragged grid is refused");
    }

    #[test]
    fn the_band_is_a_blurred_copy_in_two_directions() {
        // A single bright cell spreads to its neighbours, sideways and downwards.
        let (cols, rows) = (9, 5);
        let mut cells = vec![[0u8; 3]; cols * rows];
        cells[cols + 4] = [255, 255, 255];
        let at = |g: &[[f32; 3]], x: usize, y: usize| g[y * cols + x][0];
        let sharp = band_grid(&cells, cols, 0);
        assert_eq!(at(&sharp, 3, 1), 0.0, "radius 0 keeps it sharp");
        let band = band_grid(&cells, cols, 2);
        assert!(
            at(&band, 4, 1) > at(&band, 3, 1) && at(&band, 3, 1) > at(&band, 2, 1) && at(&band, 2, 1) > 0.0
        );
        assert!(
            at(&band, 4, 1) > at(&band, 4, 2) && at(&band, 4, 2) > at(&band, 4, 3) && at(&band, 4, 3) > 0.0
        );
        assert!(at(&band, 0, 4) < 1e-3);
        // More radius, more spread (the peak falls).
        assert!(at(&band_grid(&cells, cols, 3), 4, 1) < at(&band, 4, 1));
    }

    #[test]
    fn the_band_shows_grey_and_keeps_the_chromes_side() {
        // A black stripe darkens the light chrome, a white one lights the dark chrome, but the
        // lightness never moves far.
        let dark = band_mix(LIGHT_CHROME, [0.0; 3], 0.3);
        assert!(lightness(dark) < lightness(LIGHT_CHROME) - 0.05);
        let light = band_mix(DARK_CHROME, [1.0; 3], 0.3);
        assert!(lightness(light) > lightness(DARK_CHROME) + 0.05);
        for (chrome, page) in [(LIGHT_CHROME, [0.0; 3]), (DARK_CHROME, [1.0; 3])] {
            let m = band_mix(chrome, page, 1.0);
            assert!((lightness(m) - lightness(chrome)).abs() <= BAND_MAX_SHIFT + 1e-4, "{m:?}");
        }
        assert_eq!(band_mix(LIGHT_CHROME, [0.3, 0.2, 0.9], 0.0), LIGHT_CHROME);
    }

    #[test]
    fn dark_coloured_cells_are_lifted_and_greys_are_not() {
        let dim_red = [0.12, 0.0, 0.0];
        let lifted = band_lift(dim_red, 0.5, 0.5);
        assert!(lifted[0] > 0.25 && lifted[1] == 0.0, "{lifted:?}");
        // The lifted red shows on the dark chrome, the unlifted one hardly does.
        let shown = band_mix(DARK_CHROME, lifted, 0.3);
        let plain = band_mix(DARK_CHROME, dim_red, 0.3);
        assert!(shown[0] - shown[1] > 0.05 && shown[0] - shown[1] > 2.0 * (plain[0] - plain[1]).abs());
        // Black, grey and bright colours are left alone; no lift, no change.
        assert_eq!(band_lift([0.0; 3], 0.5, 0.5), [0.0; 3]);
        assert_eq!(band_lift([0.1; 3], 0.5, 0.5), [0.1; 3]);
        assert_eq!(band_lift([0.8, 0.1, 0.1], 0.5, 0.5), [0.8, 0.1, 0.1]);
        assert_eq!(band_lift(dim_red, 0.0, 0.5), dim_red);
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
