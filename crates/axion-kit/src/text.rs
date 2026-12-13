//! Text: shaping with glyphon (cosmic-text) in the bundled Inter (variable, OFL, see
//! `assets/fonts/`), the spec §3.11 styles and the tracking table.
//!
//! [`TextEngine`] owns the font system and a cache of shaped buffers. Layout measures through it
//! ([`SharedText`] implements [`TextMeasure`]) and the compositor draws the very same buffers, so
//! what was measured is what is drawn: buffers are shaped in pt and drawn with the display scale
//! (`TextArea::scale`), never re-wrapped at a different size.
//!
//! - Tracking comes from `theme.text.tracking` (pt by size, interpolated) plus
//!   `theme.text.body_extra_tracking` for the body style, applied as letter spacing.
//! - Weights come from the style (`weight`, `emphasized_weight`); Inter's `wght` axis gives every
//!   weight from one file.
//! - Inter Display (`theme.text.display_from`) is not applied: cosmic-text drives only the `wght`
//!   axis of a variable font, so large text uses Inter's text cut.

use std::cell::RefCell;
use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::rc::Rc;
use std::sync::Arc;

use axion_config::TextStyle;
use glyphon::{Attrs, Buffer, Family, FontSystem, Metrics, Shaping, Wrap, fontdb};

use crate::draw::Prim;
use crate::layout::TextMeasure;
use crate::node::TextAlign;
use crate::theme::{KitTheme, TextRole};

/// Inter 4.1, variable (`wght` 100–900, `opsz` 14–32), SIL Open Font License 1.1.
pub static INTER: &[u8] = include_bytes!("../../../assets/fonts/InterVariable.ttf");

/// Shaped buffers not drawn or measured for this many frames are dropped.
const BUFFER_TTL_FRAMES: u64 = 240;
/// The measure cache is cleared when it grows past this many entries.
const MEASURE_CACHE_LIMIT: usize = 8192;
/// Slack (pt) on a measured width when the same text is wrapped again for drawing.
const WRAP_SLACK: f32 = 0.01;

/// All roles, in [`TextRole`] order.
const ROLES: [TextRole; 19] = [
    TextRole::LargeTitle,
    TextRole::Title1,
    TextRole::Title2,
    TextRole::Title3,
    TextRole::Headline,
    TextRole::Body,
    TextRole::Callout,
    TextRole::Subheadline,
    TextRole::Footnote,
    TextRole::Caption1,
    TextRole::Caption2,
    TextRole::Chrome,
    TextRole::SettingsSidebar,
    TextRole::PaneTitle,
    TextRole::FormTitle,
    TextRole::FormValue,
    TextRole::FormCaption,
    TextRole::FormNote,
    TextRole::Clock,
];

/// What a shaped buffer depends on. Lengths in pt (bits of the f32).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct ShapeKey {
    text: u64,
    size: u32,
    leading: u32,
    weight: u16,
    tracking: u32,
    width: Option<u32>,
    align: u8,
}

struct Shaped {
    text: Box<str>,
    buffer: Buffer,
    size: [f32; 2],
    used: u64,
}

/// A shaped text ready to draw: look it up with [`TextEngine::buffer`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct TextHandle(u64);

/// How one [`Prim::Text`] is drawn, in px.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PlacedText {
    pub handle: TextHandle,
    /// Top-left of the buffer.
    pub left: f32,
    pub top: f32,
    /// px per pt of the buffer.
    pub scale: f32,
    /// The laid-out size (px).
    pub size: [f32; 2],
}

/// Fonts, styles and the shaped-text cache.
pub struct TextEngine {
    fonts: FontSystem,
    family: String,
    styles: [TextStyle; ROLES.len()],
    tracking: Vec<[f32; 2]>,
    body_extra: f32,
    min_size: f32,
    shaped: HashMap<u64, Shaped>,
    measured: HashMap<u64, [f32; 2]>,
    frame: u64,
}

impl Default for TextEngine {
    fn default() -> Self {
        Self::new()
    }
}

/// `LANG=de_DE.UTF-8` → `de-DE`.
fn locale() -> String {
    std::env::var("LC_ALL")
        .ok()
        .filter(|l| !l.is_empty())
        .or_else(|| std::env::var("LANG").ok())
        .and_then(|l| l.split('.').next().map(|l| l.replace('_', "-")))
        .filter(|l| !l.is_empty() && l != "C" && l != "POSIX")
        .unwrap_or_else(|| "en-US".into())
}

impl TextEngine {
    /// Inter plus the system's fonts (for scripts Inter lacks). Loading the system fonts takes
    /// a while: make one engine and share it ([`SharedText`]).
    pub fn new() -> Self {
        Self::with_system_fonts(true)
    }

    /// Inter only: fast and the same on every machine (tests, reference captures).
    pub fn bundled() -> Self {
        Self::with_system_fonts(false)
    }

    fn with_system_fonts(system: bool) -> Self {
        // Loading the system fonts (scanning the font folders) is the slow part: it is done
        // once per process; every later engine (another window's) starts from a copy.
        static LOADED: std::sync::OnceLock<(fontdb::Database, String)> = std::sync::OnceLock::new();
        let load = || {
            let mut db = fontdb::Database::new();
            let ids = db.load_font_source(fontdb::Source::Binary(Arc::new(INTER)));
            let family = ids
                .first()
                .and_then(|id| db.face(*id))
                .and_then(|face| face.families.first().map(|(name, _)| name.clone()))
                .unwrap_or_else(|| "Inter Variable".into());
            if system {
                db.load_system_fonts();
            }
            db.set_sans_serif_family(family.clone());
            (db, family)
        };
        let (db, family) = if system { LOADED.get_or_init(load).clone() } else { load() };
        let fonts = FontSystem::new_with_locale_and_db(locale(), db);
        let defaults = axion_config::TextStyles::default();
        let mut engine = Self {
            fonts,
            family,
            styles: [TextStyle::default(); ROLES.len()],
            tracking: defaults.tracking.clone(),
            body_extra: defaults.body_extra_tracking,
            min_size: defaults.min_size,
            shaped: HashMap::new(),
            measured: HashMap::new(),
            frame: 0,
        };
        engine.set_styles(|role| {
            let t = &defaults;
            match role {
                TextRole::LargeTitle => t.large_title,
                TextRole::Title1 => t.title1,
                TextRole::Title2 => t.title2,
                TextRole::Title3 => t.title3,
                TextRole::Headline => t.headline,
                TextRole::Body => t.body,
                TextRole::Callout => t.callout,
                TextRole::Subheadline => t.subheadline,
                TextRole::Footnote => t.footnote,
                TextRole::Caption1 => t.caption1,
                TextRole::Caption2 => t.caption2,
                TextRole::Chrome => t.chrome,
                TextRole::SettingsSidebar => t.settings_sidebar,
                TextRole::PaneTitle => t.pane_title,
                TextRole::FormTitle => t.form_title,
                TextRole::FormValue => t.form_value,
                TextRole::FormCaption => t.form_caption,
                TextRole::FormNote => t.form_note,
                TextRole::Clock => t.clock,
            }
        });
        engine
    }

    fn set_styles(&mut self, style: impl Fn(TextRole) -> TextStyle) {
        for (i, role) in ROLES.iter().enumerate() {
            self.styles[i] = style(*role);
        }
    }

    /// Takes the styles (with `appearance.text_scale`) and the tracking table from the theme.
    pub fn set_theme(&mut self, theme: &KitTheme) {
        self.set_styles(|role| theme.text_style(role));
        let text = &theme.theme.text;
        if self.tracking != text.tracking || self.body_extra != text.body_extra_tracking {
            self.tracking = text.tracking.clone();
            self.body_extra = text.body_extra_tracking;
            self.shaped.clear();
            self.measured.clear();
        }
        self.min_size = text.min_size;
    }

    /// The family name text is set in.
    pub fn family(&self) -> &str {
        &self.family
    }

    pub fn font_system(&mut self) -> &mut FontSystem {
        &mut self.fonts
    }

    /// The style of a role (text scale applied).
    pub fn style(&self, role: TextRole) -> TextStyle {
        self.styles[role as usize]
    }

    /// Letter spacing (pt) at `size` pt: the tracking table, interpolated and held at its ends,
    /// plus the body extra for body text.
    pub fn tracking(&self, size: f32, body: bool) -> f32 {
        let t = &self.tracking;
        let base = match (t.first(), t.last()) {
            (None, _) | (_, None) => 0.0,
            (Some(first), _) if size <= first[0] => first[1],
            (_, Some(last)) if size >= last[0] => last[1],
            _ => t.windows(2).find(|w| size >= w[0][0] && size <= w[1][0]).map_or(0.0, |w| {
                let span = (w[1][0] - w[0][0]).max(f32::EPSILON);
                w[0][1] + (w[1][1] - w[0][1]) * (size - w[0][0]) / span
            }),
        };
        base + if body { self.body_extra } else { 0.0 }
    }

    /// Whether `style` is the body style (which gets the extra tracking).
    fn is_body(&self, style: TextStyle) -> bool {
        style == self.style(TextRole::Body)
    }

    /// Starts a frame: buffers unused for a while are dropped.
    pub fn begin_frame(&mut self) {
        self.frame += 1;
        let frame = self.frame;
        self.shaped.retain(|_, s| frame.saturating_sub(s.used) < BUFFER_TTL_FRAMES);
    }

    /// Shapes `text` (cached) and returns its handle and laid-out size in pt.
    #[allow(clippy::too_many_arguments)]
    fn shape(
        &mut self,
        text: &str,
        size: f32,
        leading: f32,
        weight: u16,
        tracking: f32,
        width: Option<f32>,
        align: TextAlign,
    ) -> (TextHandle, [f32; 2]) {
        let mut h = std::hash::DefaultHasher::new();
        text.hash(&mut h);
        let key = ShapeKey {
            text: h.finish(),
            size: size.to_bits(),
            leading: leading.to_bits(),
            weight,
            tracking: tracking.to_bits(),
            width: width.map(f32::to_bits),
            align: align as u8,
        };
        let mut h = std::hash::DefaultHasher::new();
        key.hash(&mut h);
        let id = h.finish();
        let frame = self.frame;
        if let Some(s) = self.shaped.get_mut(&id)
            && &*s.text == text
        {
            s.used = frame;
            return (TextHandle(id), s.size);
        }
        let size = size.max(1.0);
        let mut buffer = Buffer::new(&mut self.fonts, Metrics::new(size, leading.max(size * 0.5)));
        buffer.set_wrap(if width.is_some() { Wrap::WordOrGlyph } else { Wrap::None });
        buffer.set_size(width, None);
        let attrs = Attrs::new()
            .family(Family::Name(&self.family))
            .weight(glyphon::Weight(weight))
            .letter_spacing(tracking / size);
        let cosmic_align = match align {
            TextAlign::Start => None,
            TextAlign::Center => Some(glyphon::cosmic_text::Align::Center),
            TextAlign::End => Some(glyphon::cosmic_text::Align::End),
        };
        buffer.set_text(text, &attrs, Shaping::Advanced, cosmic_align);
        buffer.shape_until_scroll(&mut self.fonts, false);
        let mut w: f32 = 0.0;
        let mut lines = 0;
        for run in buffer.layout_runs() {
            w = w.max(run.line_w);
            lines += 1;
        }
        let laid = [w, lines.max(1) as f32 * buffer.metrics().line_height];
        self.shaped.insert(id, Shaped { text: text.into(), buffer, size: laid, used: frame });
        (TextHandle(id), laid)
    }

    /// The size of `text` in `style` (pt), wrapped at `max_width` when given.
    pub fn measure_style(
        &mut self,
        text: &str,
        style: TextStyle,
        emphasized: bool,
        max_width: Option<f32>,
    ) -> [f32; 2] {
        let mut h = std::hash::DefaultHasher::new();
        text.hash(&mut h);
        style.size.to_bits().hash(&mut h);
        style.leading.to_bits().hash(&mut h);
        style.weight.hash(&mut h);
        style.emphasized_weight.hash(&mut h);
        emphasized.hash(&mut h);
        max_width.map(f32::to_bits).hash(&mut h);
        let id = h.finish();
        if let Some(size) = self.measured.get(&id) {
            return *size;
        }
        let weight = if emphasized { style.emphasized_weight } else { style.weight };
        let tracking = self.tracking(style.size, self.is_body(style));
        let width = max_width.filter(|w| w.is_finite() && *w > 0.0);
        let (_, size) =
            self.shape(text, style.size, style.leading, weight, tracking, width, TextAlign::Start);
        if self.measured.len() >= MEASURE_CACHE_LIMIT {
            self.measured.clear();
        }
        self.measured.insert(id, size);
        size
    }

    /// Shapes a [`Prim::Text`] of a list drawn at `scale` px per pt (cached) and places it in
    /// its rectangle: aligned horizontally by the prim, centred vertically. `None` for other
    /// prims and empty text.
    pub fn place(&mut self, prim: &Prim, text: &str, scale: f32) -> Option<PlacedText> {
        let Prim::Text { rect, role, emphasized, size, line_height, align, .. } = *prim else {
            return None;
        };
        if text.is_empty() || scale <= 0.0 || size <= 0.0 {
            return None;
        }
        let style = self.style(role);
        let weight = if emphasized { style.emphasized_weight } else { style.weight };
        // Back to pt: the same shaping as layout measured. Text in a scale transition (a popover
        // popping in) is shaped at its own size and drawn scaled, so it wraps exactly as it
        // will at rest instead of reflowing while it grows.
        let k = size / scale / style.size;
        let k = if (k - 1.0).abs() > 1e-4 && k > 0.0 { k } else { 1.0 };
        let scale = scale * k;
        let size_pt = size / scale;
        let leading_pt = line_height / scale;
        let tracking = self.tracking(size_pt, role == TextRole::Body);
        let width = rect.w / scale + WRAP_SLACK;
        let (handle, laid) = self.shape(text, size_pt, leading_pt, weight, tracking, Some(width), align);
        let height = laid[1] * scale;
        let top = if height < rect.h { rect.y + 0.5 * (rect.h - height) } else { rect.y };
        // The slack shifts aligned text by its share.
        let shift = match align {
            TextAlign::Start => 0.0,
            TextAlign::Center => 0.5 * WRAP_SLACK * scale,
            TextAlign::End => WRAP_SLACK * scale,
        };
        Some(PlacedText { handle, left: rect.x - shift, top, scale, size: [laid[0] * scale, height] })
    }

    /// The font system and the shaped buffers, borrowed together (for glyphon's `prepare`).
    pub fn parts(&mut self) -> (&mut FontSystem, TextBuffers<'_>) {
        (&mut self.fonts, TextBuffers { shaped: &self.shaped })
    }

    /// A shaped buffer.
    pub fn buffer(&self, handle: TextHandle) -> Option<&Buffer> {
        self.shaped.get(&handle.0).map(|s| &s.buffer)
    }

    /// Shaped buffers held.
    pub fn cached(&self) -> usize {
        self.shaped.len()
    }

    /// The smallest size text may be set in (`theme.text.min_size`).
    pub fn min_size(&self) -> f32 {
        self.min_size
    }
}

/// The shaped buffers, borrowed next to the font system.
#[derive(Clone, Copy)]
pub struct TextBuffers<'a> {
    shaped: &'a HashMap<u64, Shaped>,
}

impl<'a> TextBuffers<'a> {
    pub fn get(&self, handle: TextHandle) -> Option<&'a Buffer> {
        self.shaped.get(&handle.0).map(|s| &s.buffer)
    }
}

/// A [`TextEngine`] shared between the [`crate::Ui`] (measuring) and the compositor (drawing).
#[derive(Clone, Default)]
pub struct SharedText(pub Rc<RefCell<TextEngine>>);

impl SharedText {
    pub fn new(engine: TextEngine) -> Self {
        Self(Rc::new(RefCell::new(engine)))
    }

    pub fn borrow_mut(&self) -> std::cell::RefMut<'_, TextEngine> {
        self.0.borrow_mut()
    }
}

impl TextMeasure for SharedText {
    fn measure(
        &mut self,
        text: &str,
        style: TextStyle,
        emphasized: bool,
        max_width: Option<f32>,
    ) -> [f32; 2] {
        self.0.borrow_mut().measure_style(text, style, emphasized, max_width)
    }
}

impl TextMeasure for TextEngine {
    fn measure(
        &mut self,
        text: &str,
        style: TextStyle,
        emphasized: bool,
        max_width: Option<f32>,
    ) -> [f32; 2] {
        self.measure_style(text, style, emphasized, max_width)
    }
}

#[cfg(test)]
mod tests {
    use axion_config::{Config, Scheme};

    use super::*;
    use crate::Rect;

    #[test]
    fn inter_is_bundled_and_found() {
        let mut engine = TextEngine::bundled();
        assert!(engine.family().starts_with("Inter"), "{}", engine.family());
        let body = engine.style(TextRole::Body);
        let [w, h] = engine.measure_style("Axion", body, false, None);
        assert!(w > 20.0 && w < 60.0, "{w}");
        assert_eq!(h, body.leading);
        // Bold is wider than regular (the wght axis works).
        let [bold, _] = engine.measure_style("Axion", body, true, None);
        assert!(bold > w, "{bold} {w}");
    }

    #[test]
    fn tracking_follows_the_table() {
        let engine = TextEngine::bundled();
        assert_eq!(engine.tracking(13.0, false), -0.08);
        assert!((engine.tracking(13.0, true) - (-0.28)).abs() < 1e-6);
        assert_eq!(engine.tracking(8.0, false), 0.12);
        assert_eq!(engine.tracking(40.0, false), 0.22);
        assert!((engine.tracking(16.0, false) - (-0.33)).abs() < 1e-6);
        // Wider tracking, wider text.
        let mut engine = TextEngine::bundled();
        let style = engine.style(TextRole::Caption1);
        let small = engine.measure_style("tracking", style, false, None)[0];
        let mut config = Config::default();
        config.theme.text.tracking = vec![[10.0, 2.0]];
        engine.set_theme(&KitTheme::from_config(&config, Scheme::Light));
        let wide = engine.measure_style("tracking", style, false, None)[0];
        assert!(wide > small + 10.0, "{wide} {small}");
    }

    #[test]
    fn wraps_at_max_width_and_draws_what_was_measured() {
        let mut engine = TextEngine::bundled();
        let body = engine.style(TextRole::Body);
        let text = "The quick brown fox jumps over the lazy dog again and again";
        let [w, h] = engine.measure_style(text, body, false, Some(120.0));
        assert!(w <= 120.0 && h >= 3.0 * body.leading, "{w} {h}");
        // Drawn at 2× in the measured box: the same lines.
        let prim = Prim::Text {
            rect: Rect::new(10.0, 20.0, w * 2.0, h * 2.0),
            text: crate::TextRef::default(),
            role: TextRole::Body,
            emphasized: false,
            size: body.size * 2.0,
            line_height: body.leading * 2.0,
            color: [0.0, 0.0, 0.0, 1.0],
            align: TextAlign::Start,
        };
        let placed = engine.place(&prim, text, 2.0).unwrap();
        assert!((placed.size[1] - h * 2.0).abs() < 0.01, "{:?} {h}", placed.size);
        assert_eq!((placed.left, placed.top, placed.scale), (10.0, 20.0, 2.0));
        assert!(engine.buffer(placed.handle).is_some());
    }

    #[test]
    fn unused_buffers_are_dropped() {
        let mut engine = TextEngine::bundled();
        let body = engine.style(TextRole::Body);
        engine.measure_style("gone soon", body, false, None);
        assert_eq!(engine.cached(), 1);
        for _ in 0..BUFFER_TTL_FRAMES + 1 {
            engine.begin_frame();
        }
        assert_eq!(engine.cached(), 0);
    }
}
