//! Painting the tree into compositor layers.

use super::*;

impl Ui {
    // ---- painting ----

    /// Appends this UI's layers, in stacking order, to `layers`.
    pub fn paint<'a>(&'a self, layers: &mut Vec<Layer<'a>>) {
        // Each child of the root is its own plane (sidebar, bar, overlays…), painted completely
        // before the next one, so later planes cover earlier ones - including their text.
        for plane in self.tree.children(self.root).unwrap_or_default() {
            let mut stacks: Vec<Stack<'a>> = Vec::new();
            self.painting_dark.set(false);
            self.paint_node(plane, 0, 1.0, 1.0, &mut stacks);
            Self::flush(stacks, layers);
            self.painting_dark.set(false);
        }
    }

    /// [`Ui::paint`] in two parts around a layer drawn by someone else (the kit's chrome while
    /// screens move to `axion-kit`): every plane up to and including the last one in `anchors`
    /// (in stacking order) goes to `under`, the planes after it to `over`. Without an anchor
    /// among the root's children everything goes to `over`.
    pub fn paint_split<'a>(
        &'a self,
        anchors: &[NodeId],
        under: &mut Vec<Layer<'a>>,
        over: &mut Vec<Layer<'a>>,
    ) {
        let planes = self.tree.children(self.root).unwrap_or_default();
        let split = planes.iter().rposition(|p| anchors.contains(p)).map_or(0, |i| i + 1);
        for (i, plane) in planes.into_iter().enumerate() {
            let mut stacks: Vec<Stack<'a>> = Vec::new();
            self.painting_dark.set(false);
            self.paint_node(plane, 0, 1.0, 1.0, &mut stacks);
            Self::flush(stacks, if i < split { &mut *under } else { &mut *over });
            self.painting_dark.set(false);
        }
    }

    fn flush<'a>(stacks: Vec<Stack<'a>>, layers: &mut Vec<Layer<'a>>) {
        // Stack k holds the surfaces that have k-1 surface ancestors, and the content on them.
        for Stack { content, after } in stacks {
            if !content.is_empty() {
                layers.push(Layer::Content(content));
            }
            layers.extend(after);
        }
    }

    /// `depth` = number of surface ancestors. A surface goes to stack `depth + 1`, where its
    /// content is drawn on top of it.
    fn paint_node<'a>(
        &'a self,
        node: NodeId,
        depth: usize,
        inherited_alpha: f32,
        inherited_fade: f32,
        stacks: &mut Vec<Stack<'a>>,
    ) {
        // A dark plane may also be nested (the Playlist's black video area): its whole subtree
        // paints in the dark scheme.
        let outer = self.painting_dark.get();
        if self.dark_planes.contains(&node) {
            self.painting_dark.set(true);
        }
        self.paint_node_inner(node, depth, inherited_alpha, inherited_fade, stacks);
        self.painting_dark.set(outer);
    }

    fn paint_node_inner<'a>(
        &'a self,
        node: NodeId,
        depth: usize,
        inherited_alpha: f32,
        inherited_fade: f32,
        stacks: &mut Vec<Stack<'a>>,
    ) {
        if !self.is_visible(node) {
            return;
        }
        let Some(widget) = self.widget(node) else { return };
        // `fade` (opacity) applies to everything; `alpha` additionally dims disabled content.
        let fade = inherited_fade * widget.opacity;
        if fade <= MIN_VISIBLE {
            return;
        }
        while stacks.len() <= depth + 1 {
            stacks.push(Stack::default());
        }
        let s = self.scale;
        let theme = self.paint_theme();
        let frame = widget.frame;
        let px = Rect { origin: frame.origin * s, size: frame.size * s };
        let radius = widget.radius.min(frame.size.min_element() / 2.0) * s;
        // Far outside a scrolled list's visible part: the row and everything in it is cut away.
        if self.far_outside_clip(px) {
            return;
        }
        // Disabled widgets dim themselves and everything inside them.
        let dim = inherited_alpha * if widget.enabled { 1.0 } else { DISABLED_ALPHA };
        let alpha = dim * fade;
        let faded = |mut c: [f32; 4]| {
            c[3] *= fade;
            c
        };

        let mut child_depth = depth;
        match widget.background {
            // A bare group draws nothing and is no surface for what lies in it.
            Background::Surface(_) | Background::Tinted(..) if widget.role == SurfaceRole::Bare => {}
            Background::Surface(_) | Background::Tinted(..) => {
                self.paint_surface(widget, theme, px, radius, fade, depth, stacks);
                child_depth = depth + 1;
            }
            Background::Fill(paint, opacity) => {
                let content = &mut stacks[depth].content;
                if let Some(shadow) = widget.shadow {
                    let (dy, blur, opacity) =
                        theme.capped_shadow(shadow.offset_y, shadow.blur, shadow.opacity);
                    content.quads.push(Quad::shadow(
                        px,
                        radius,
                        dy * s,
                        blur * s,
                        [0.0, 0.0, 0.0, opacity * fade],
                    ));
                }
                let mut color = theme.color(paint);
                color[3] *= opacity * fade;
                content.quads.push(Quad::fill(px, radius, color));
            }
            Background::None => {}
        }

        let content = &mut stacks[child_depth].content;
        // Switches, segmented controls and sliders show their state with their own knob.
        let own_state = matches!(
            widget.kind,
            WidgetKind::Toggle { .. } | WidgetKind::Segmented { .. } | WidgetKind::Slider { .. }
        );
        if widget.action.is_some() && widget.enabled && widget.selected && !own_state {
            let surface = theme.color(Paint::Surface);
            content.quads.push(Quad::shadow(px, radius, 1.0 * s, 4.0 * s, [0.0, 0.0, 0.0, 0.08 * fade]));
            content.quads.push(Quad::fill(px, radius, faded([surface[0], surface[1], surface[2], 0.7])));
        }

        match &widget.kind {
            WidgetKind::Container => {}
            WidgetKind::Label(label) => {
                let mut color = theme.color(label.paint);
                color[3] *= alpha;
                let (_, h) = measure(&label.buffer);
                let top = px.origin.y + ((px.size.y - h) / 2.0).max(0.0);
                content.text.push(text_area(&label.buffer, px.origin.x, top, px, color));
            }
            WidgetKind::Icon { icon, weight, size, paint } => {
                let mut color = theme.color(*paint);
                color[3] *= alpha;
                let side = size * s;
                let origin = (px.center() - Vec2::splat(side / 2.0)).round();
                content.icons.push(IconDraw {
                    icon: *icon,
                    weight: theme.icon_weight(*weight),
                    rect: Rect { origin, size: Vec2::splat(side) },
                    color,
                    rotation: widget.rotation,
                });
            }
            WidgetKind::Progress { value, paint } => {
                if *value > 0.0 && *value < 1.0 {
                    let bar = Rect { origin: px.origin, size: Vec2::new(px.size.x * value, px.size.y) };
                    content.quads.push(Quad::fill(bar, px.size.y / 2.0, faded(theme.color(*paint))));
                }
            }
            WidgetKind::TextField(field) => {
                self.paint_field(node, field, px, content);
            }
            WidgetKind::Image { view: Some(view), size, crop } => {
                // Cover the frame, cropping the texture's bottom (or sides) if aspects differ.
                let tex = Vec2::new(size.0 as f32, size.1 as f32);
                let scale = (px.size / tex).max_element();
                let visible = (px.size / (tex * scale)).min(Vec2::ONE);
                let uv =
                    crop.unwrap_or(Rect { origin: Vec2::new((1.0 - visible.x) / 2.0, 0.0), size: visible });
                content.images.push(ImageDraw { texture: view, rect: px, uv, radius, opacity: alpha });
            }
            WidgetKind::Image { view: None, .. } => {}
            WidgetKind::Segmented { selected } => {
                let pos = self.held_pos(node).unwrap_or_else(|| self.segment_pos(node, *selected));
                if let Some(pill) = self.segment_pill(node, pos) {
                    let surface = theme.color(Paint::Surface);
                    let rect = Rect { origin: pill.origin * s, size: pill.size * s };
                    let radius = rect.size.y / 2.0;
                    let (dy, blur, shade) = theme.capped_shadow(1.0, 4.0, 0.10);
                    content.quads.push(Quad::shadow(
                        rect,
                        radius,
                        dy * s,
                        blur * s,
                        [0.0, 0.0, 0.0, shade * fade],
                    ));
                    content.quads.push(Quad::fill(
                        rect,
                        radius,
                        faded([surface[0], surface[1], surface[2], SEGMENT_PILL_OPACITY]),
                    ));
                }
            }
            WidgetKind::Toggle { on } => {
                let pos = self.held_pos(node).unwrap_or(if *on { 1.0 } else { 0.0 });
                // The track blends from grey to green with the knob's position.
                let off = theme.color(Paint::Label);
                let mix = |a: f32, b: f32| a + (b - a) * pos;
                let track = faded([
                    mix(off[0], SWITCH_ON[0]),
                    mix(off[1], SWITCH_ON[1]),
                    mix(off[2], SWITCH_ON[2]),
                    mix(0.16, 1.0),
                ]);
                let (track_size, knob_size) = toggle_geometry();
                let size = track_size * s;
                let origin = px.origin + (px.size - size) / 2.0;
                content.quads.push(Quad::fill(Rect { origin, size }, size.y / 2.0, track));
                let knob = knob_size * s;
                let travel = size.x - 2.0 * TOGGLE_INSET * s - knob.x;
                let center = Vec2::new(
                    origin.x + TOGGLE_INSET * s + knob.x / 2.0 + travel * pos,
                    origin.y + size.y / 2.0,
                );
                self.paint_knob(center, knob, fade, content);
            }
            WidgetKind::Slider { value, line: true } => {
                let h = widget.track.unwrap_or(LINE_SLIDER) * s;
                let y = px.origin.y + px.size.y / 2.0;
                let track = Rect::new(px.origin.x, y - h / 2.0, px.size.x, h);
                let label = theme.color(Paint::Label);
                content.quads.push(Quad::fill(track, h / 2.0, faded([label[0], label[1], label[2], 0.28])));
                let filled = Rect { size: Vec2::new(px.size.x * value, h), ..track };
                content.quads.push(Quad::fill(filled, h / 2.0, faded([label[0], label[1], label[2], 0.95])));
            }
            WidgetKind::Slider { value, line: false } => {
                let knob = SLIDER_KNOB * s;
                let inset = knob / 2.0;
                let y = px.origin.y + px.size.y / 2.0;
                let track_h = SLIDER_TRACK * s;
                let width = (px.size.x - 2.0 * inset).max(0.0);
                let track = Rect::new(px.origin.x + inset, y - track_h / 2.0, width, track_h);
                let label = theme.color(Paint::Label);
                content.quads.push(Quad::fill(
                    track,
                    track_h / 2.0,
                    faded([label[0], label[1], label[2], 0.15]),
                ));
                let filled = Rect { size: Vec2::new(width * value, track_h), ..track };
                content.quads.push(Quad::fill(filled, track_h / 2.0, faded(theme.color(Paint::Accent))));
                let center = Vec2::new(px.origin.x + inset + width * value, y);
                self.paint_knob(center, Vec2::splat(knob), fade, content);
            }
        }

        if widget.clip {
            // The subtree as its own layers, each cut to this widget's frame.
            let mut sub: Vec<Stack<'a>> = Vec::new();
            {
                let mut stack = self.clip_stack.borrow_mut();
                let cut = stack.last().map_or(px, |outer| clip(px, *outer));
                stack.push(cut);
            }
            for child in self.child_ids(node) {
                self.paint_node(child, child_depth, dim, fade, &mut sub);
            }
            self.clip_stack.borrow_mut().pop();
            let mut layers = Vec::new();
            Self::flush(sub, &mut layers);
            for layer in &mut layers {
                if let Layer::Content(content) = layer {
                    // A clipped box inside a clipped page (release notes in Settings) keeps its
                    // own clip, cut to this one's.
                    content.clip = Some(content.clip.map_or(px, |inner| clip(inner, px)));
                }
            }
            stacks[child_depth].after.extend(layers);
            return;
        }
        for child in self.child_ids(node) {
            self.paint_node(child, child_depth, dim, fade, stacks);
        }
    }

    /// A surface background: a solid card with a hairline border and a soft shadow, in the
    /// plane's content at its stacking position (a surface on a surface is an inset instead, see
    /// [`Theme::surface_paint`]).
    #[allow(clippy::too_many_arguments)]
    fn paint_surface(
        &self,
        widget: &Widget,
        theme: &Theme,
        rect: Rect,
        radius: f32,
        fade: f32,
        depth: usize,
        stacks: &mut [Stack<'_>],
    ) {
        let (level, tint) = match widget.background {
            Background::Tinted(level, paint) => (level, Some(theme.color(paint))),
            Background::Surface(level) => (level, None),
            _ => return,
        };
        // A panel that carries text (a popover) is as solid as its density says.
        let level = if level == SurfaceLevel::Highlight { level } else { widget.density.unwrap_or(level) };
        let s = self.scale;
        let paint = match (tint, widget.role) {
            (Some(tint), _) => theme.tinted_surface(tint),
            (None, SurfaceRole::Field) => theme.surface_paint(level, true),
            (None, SurfaceRole::Raised) => theme.raised_surface(),
            (None, _) => theme.surface_paint(level, depth > 0),
        };
        let faded = |mut c: [f32; 4]| {
            c[3] *= fade;
            c
        };
        let content = &mut stacks[depth + 1].content;
        if paint.shadow[3] > 0.0 && paint.shadow_blur > 0.0 {
            // A plain shadow, not `card_shadow`: a knockout trims the shadow where its own
            // (offset) shape lies, which leaves a bright crescent of the backdrop under a card
            // (very visible over video).
            content.quads.push(Quad::shadow(
                rect,
                radius,
                paint.shadow_dy * s,
                paint.shadow_blur * s,
                faded(paint.shadow),
            ));
        }
        content.quads.push(Quad::fill(rect, radius, faded(paint.fill)));
        if paint.border[3] > 0.0 {
            content.quads.push(Quad::ring(rect, radius, (BORDER * s).max(1.0), faded(paint.border)));
        }
    }

    /// A switch or slider knob (physical px): an opaque white pill.
    fn paint_knob(&self, center: Vec2, size: Vec2, fade: f32, content: &mut Content<'_>) {
        let s = self.scale;
        let rect = Rect { origin: center - size / 2.0, size };
        let radius = size.y / 2.0;
        let (dy, blur, alpha) = self.paint_theme().capped_shadow(2.0, 6.0, 0.18);
        content.quads.push(Quad::shadow(rect, radius, dy * s, blur * s, [0.0, 0.0, 0.0, alpha * fade]));
        content.quads.push(Quad::fill(rect, radius, [1.0, 1.0, 1.0, fade]));
    }

    pub(crate) fn paint_field<'a>(
        &'a self,
        node: NodeId,
        field: &'a widget::TextField,
        px: Rect,
        content: &mut Content<'a>,
    ) {
        let s = self.scale;
        let theme = self.paint_theme();
        let focused = self.focus == Some(node);
        let empty = field.editor.text().is_empty();
        let (_, h) = measure(&field.buffer);
        let top = px.origin.y + ((px.size.y - h) / 2.0).max(0.0);
        let left = px.origin.x - field.scroll_x * s;

        if focused && let Some(range) = field.editor.selection() {
            let x0 = caret_x(&field.buffer, field.display_index(range.start));
            let x1 = caret_x(&field.buffer, field.display_index(range.end));
            let mut color = theme.color(Paint::Accent);
            color[3] = 0.28;
            let rect = Rect::new(left + x0, top, x1 - x0, h);
            content.quads.push(Quad::fill(clip(rect, px), 3.0 * s, color));
        }
        if empty {
            let mut color = theme.color(Paint::Secondary);
            if field.paint != Paint::Label {
                // A recoloured field (e.g. light text on dark) gets a matching placeholder.
                color = theme.color(field.paint);
                color[3] *= 0.6;
            }
            content.text.push(text_area(&field.placeholder, left, top, px, color));
        } else {
            content.text.push(text_area(&field.buffer, left, top, px, theme.color(field.paint)));
        }
        let blink_on = (self.caret_epoch.elapsed().as_millis() / CARET_BLINK.as_millis()).is_multiple_of(2);
        if focused && field.editor.selection().is_none() && blink_on {
            let x = left + caret_x(&field.buffer, field.display_index(field.editor.cursor()));
            let caret = Rect::new(x.round(), top, CARET_WIDTH * s, h);
            content.quads.push(Quad::fill(caret, 0.0, theme.color(Paint::Accent)));
        }
    }
}

#[derive(Default)]
pub(crate) struct Stack<'a> {
    pub(crate) content: Content<'a>,
    /// Layers of clipped subtrees on this stack, drawn after its content.
    pub(crate) after: Vec<Layer<'a>>,
}

pub(crate) fn text_area(
    buffer: &glyphon::Buffer,
    left: f32,
    top: f32,
    clip: Rect,
    color: [f32; 4],
) -> glyphon::TextArea<'_> {
    let [r, g, b, a] = color.map(|v| (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8);
    glyphon::TextArea {
        buffer,
        left,
        top,
        scale: 1.0,
        bounds: glyphon::TextBounds {
            left: clip.origin.x.floor() as i32,
            top: clip.origin.y.floor() as i32,
            right: (clip.origin.x + clip.size.x).ceil() as i32,
            bottom: (clip.origin.y + clip.size.y).ceil() as i32,
        },
        default_color: glyphon::Color::rgba(r, g, b, a),
        custom_glyphs: &[],
    }
}

pub(crate) fn clip(rect: Rect, to: Rect) -> Rect {
    let min = rect.origin.max(to.origin);
    let max = (rect.origin + rect.size).min(to.origin + to.size);
    Rect { origin: min, size: (max - min).max(Vec2::ZERO) }
}

pub(crate) fn rounded_contains(frame: Rect, radius: f32, p: Vec2) -> bool {
    if !frame.contains(p) {
        return false;
    }
    let r = radius.min(frame.size.min_element() / 2.0);
    if r <= 0.0 {
        return true;
    }
    let half = frame.size / 2.0;
    let q = (p - frame.center()).abs() - half + Vec2::splat(r);
    q.max(Vec2::ZERO).length() + q.max_element().min(0.0) - r <= 0.0
}
