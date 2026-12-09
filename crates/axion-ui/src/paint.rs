//! Painting the tree into compositor layers.

use super::*;

impl Ui {
    // ---- painting ----

    /// Appends this UI's layers (content and glass, in stacking order) to `layers`.
    pub fn paint<'a>(&'a self, layers: &mut Vec<Layer<'a>>) {
        // Each child of the root is its own plane (sidebar, bar, overlays…), painted completely
        // before the next one, so later planes cover earlier ones — including their text.
        for plane in self.tree.children(self.root).unwrap_or_default() {
            let mut stacks: Vec<Stack<'a>> = Vec::new();
            self.painting.set(Scheme::Default);
            self.plane_forced.set(false);
            self.paint_node(plane, 0, 1.0, 1.0, &mut stacks);
            self.flush(stacks, layers);
            self.painting.set(Scheme::Default);
        }
    }

    pub(crate) fn flush<'a>(&'a self, stacks: Vec<Stack<'a>>, layers: &mut Vec<Layer<'a>>) {
        let s = self.scale;
        // Stack k holds the glass that has k-1 glass ancestors, and the content sitting on it.
        // Glass is drawn in one pass per (thickness, opacity) group; only shapes in the same
        // pass flow into each other.
        for stack in stacks {
            let mut groups: Vec<GlassPass> = Vec::new();
            for item in &stack.glass {
                let key = (item.level, item.fade, item.tint, item.scheme);
                if !groups.contains(&key) {
                    groups.push(key);
                }
            }
            groups.sort_by_key(|(level, fade, tint, scheme)| {
                (*level as u8, (fade * GLASS_FADE_STEPS) as u32, tint.is_some(), *scheme as u8)
            });
            for (level, fade, tint, scheme) in groups {
                let theme = self.theme_of(scheme);
                let shapes: Vec<GlassShape> = stack
                    .glass
                    .iter()
                    .filter(|g| g.level == level && g.fade == fade && g.tint == tint && g.scheme == scheme)
                    .map(|g| g.shape)
                    .collect();
                let mut params = theme.glass(level, s);
                if let Some(tint) = tint {
                    // The kit's `Glass.regular.tint(colour)`: the primary action, stained glass.
                    let glass = theme.tinted_glass(tint).0;
                    params.material = params.material.tint(axion_compositor::axion_liquid::Color {
                        r: glass[0],
                        g: glass[1],
                        b: glass[2],
                        a: theme.config().glass.tinted_opacity.clamp(0.0, 1.0),
                    });
                }
                // Fading glass loses lensing, tone, tint, light and shadow together.
                params.presence = fade;
                layers.push(Layer::Glass { shapes, params });
            }
            let have_glass = !stack.glass.is_empty();
            let Stack { mut content, light_ink, dark_ink, after, .. } = stack;
            // Vibrancy only over glass this stack really draws: elsewhere (a flat card, a sheet
            // gone solid) the ink is ordinary content.
            let inks = [(light_ink, Blend::PlusLighter), (dark_ink, Blend::PlusDarker)];
            if have_glass {
                if !content.is_empty() {
                    layers.push(Layer::Content(content));
                }
                for (mut ink, blend) in inks {
                    if !ink.is_empty() {
                        ink.blend = blend;
                        layers.push(Layer::Content(ink));
                    }
                }
            } else {
                for (ink, _) in inks {
                    content.icons.extend(ink.icons);
                    content.text.extend(ink.text);
                }
                if !content.is_empty() {
                    layers.push(Layer::Content(content));
                }
            }
            layers.extend(after);
        }
    }

    /// `depth` = number of glass ancestors. A glass node goes to stack `depth + 1`, where its
    /// content is drawn on top of it.
    pub(crate) fn paint_node<'a>(
        &'a self,
        node: NodeId,
        depth: usize,
        inherited_alpha: f32,
        inherited_fade: f32,
        stacks: &mut Vec<Stack<'a>>,
    ) {
        // A dark plane may also be nested (the Playlist's black video area): its whole subtree
        // paints in the dark scheme.
        let (outer, outer_forced) = (self.painting.get(), self.plane_forced.get());
        if self.dark_planes.contains(&node) {
            self.painting.set(Scheme::Dark);
            self.plane_forced.set(true);
        } else if let Some(scheme) = self.adaptive_scheme(node, depth) {
            // Adaptive glass over content of the other lightness: it shows the other face, and
            // its labels and icons are drawn in that face's scheme.
            self.painting.set(scheme);
        }
        // A glass sheet under a popup is turning into a solid card, and so is the glass in it;
        // a popup inside the sheet (a dropdown) is glass of its own again.
        let outer_cover = self.covering.get();
        if let Some(widget) = self.widget(node) {
            if widget.popup != Popup::None {
                self.covering.set(0.0);
            } else if widget.popup_cover && self.sheet_solid_under_popup() {
                self.covering.set(outer_cover.max(self.covers.amount(node)));
            }
        }
        self.paint_node_inner(node, depth, inherited_alpha, inherited_fade, stacks);
        self.covering.set(outer_cover);
        self.painting.set(outer);
        self.plane_forced.set(outer_forced);
    }

    /// `glass.sheet_under_popup` is `solid` and there is glass to turn (not flat mode).
    pub(crate) fn sheet_solid_under_popup(&self) -> bool {
        self.theme.config().glass.sheet_under_popup == axion_config::SheetUnderPopup::Solid
            && !self.paint_theme().flat()
    }

    pub(crate) fn paint_node_inner<'a>(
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
        // The background may be animated separately from the layout (see `visual_frame`).
        let (bg_px, bg_radius) = match widget.visual_frame {
            Some(v) => (
                Rect { origin: v.origin * s, size: v.size * s },
                widget.radius.min(v.size.min_element() / 2.0) * s,
            ),
            None => (px, radius),
        };
        // Disabled widgets dim themselves and everything inside them.
        let dim = inherited_alpha * if widget.enabled { 1.0 } else { DISABLED_ALPHA };
        let alpha = dim * fade;
        let faded = |mut c: [f32; 4]| {
            c[3] *= fade;
            c
        };

        // Held glass swells and leans toward the pointer; its content moves with it.
        let flat = theme.flat();
        let press_xf = self.press_scale.get(&node).filter(|_| !flat).map(|press| {
            let offset = Vec2::new(press.offset[0].value, press.offset[1].value) * s;
            // The stretch grows with the pointer's distance but resists more and more; its
            // limit is what a pull used to reach at most (and never more than the glass's
            // size allows: wide bars barely stretch).
            let glass = &self.theme.config().glass;
            let limit = glass
                .drag_stretch_max()
                .min(PULL_STRETCH * self.pull_limit() * s / bg_px.size.max_element().max(1.0));
            // UIScrollView's rubber band over the glass's own size, but at least
            // `glass.drag_range_min` (its "range"): small buttons need a long pull.
            let range = (bg_px.size.max_element() / s).max(glass.drag_range_min());
            let e = axion_physics::drag_stretch(press.distance.value, limit, range, glass.rubber_band_c());
            let (angle, lin) = stretch_matrix(press.dir, e, press.scale.value);
            // Everything inside the glass (icons, labels, nested glass, at any depth) is a
            // texture painted on it: it undergoes the glass's own transform about the glass's
            // centre (`lin`: swell and stretch) and moves with the glass's centre (`offset`).
            PressXf {
                scale: press.scale.value,
                offset,
                stretch: Vec2::new(1.0 + e, 1.0 / (1.0 + e)),
                angle,
                lin,
                text_scale: lin.x_axis.x.abs(),
                carry: Some(Carry { from: bg_px.center(), to: bg_px.center() + offset }),
            }
        });
        // How far a lens has formed (0 at rest, 1 held): it lightens with it.
        // Reduce Transparency: opaque glass has no clearer lens to show, so a pressed button
        // keeps its plain highlight (the lens still swells).
        let opaque = self.theme.config().glass.reduce_transparency || flat;
        let lens_glow = self.press_scale.get(&node).filter(|p| p.lens).map(|press| {
            let t = press.held.value.clamp(0.0, 1.0);
            if opaque { 0.0 } else { LENS_PRESS_GLOW[usize::from(theme.dark)] * t }
        });
        // A lens of a button without glass of its own is drawn in the pass of the glass it
        // lies on, so it flows out of it; inside a clipped list it would be a pass of its own,
        // so there the button keeps its plain highlight.
        let lens_on = match widget.background {
            Background::None if lens_glow.is_some() && self.painting_clipped.get() == 0 => {
                self.tree.parent(node).and_then(|p| self.glass_of(p)).and_then(|g| self.widget(g))
            }
            _ => None,
        };
        let lensed = lens_glow.is_some()
            && (lens_on.is_some()
                || matches!(widget.background, Background::Glass(_) | Background::TintedGlass(..)));
        let press_xf = press_xf.filter(|_| lensed || lens_glow.is_none());
        // Far outside a scrolled list's visible part: the row and everything in it is cut away
        // (nothing moves it in: not held, not animating its frame).
        if press_xf.is_none() && widget.visual_frame.is_none() && self.far_outside_clip(px) {
            return;
        }
        let mark = press_xf.as_ref().map(|_| marks(stacks));
        // An animated background carries its content along (mapped from the layout frame onto
        // it), and the content fades with the background's growth: both share one value.
        let (frame_xf, reveal) = match widget.visual_frame {
            Some(_) if px.size.min_element() > 0.0 => {
                let ratio = bg_px.size / px.size;
                let xf = PressXf {
                    scale: 1.0,
                    offset: Vec2::ZERO,
                    stretch: Vec2::ONE,
                    angle: 0.0,
                    lin: Mat2::from_diagonal(ratio),
                    text_scale: ratio.min_element(),
                    carry: Some(Carry { from: px.center(), to: bg_px.center() }),
                };
                let (from, to) =
                    (theme.config().motion.content_reveal_from, theme.config().motion.content_reveal_to);
                let t = ((ratio.min_element() - from) / (to - from).max(1e-3)).clamp(0.0, 1.0);
                (Some(xf), t * t * (3.0 - 2.0 * t))
            }
            _ => (None, 1.0),
        };
        let frame_mark = frame_xf.as_ref().map(|_| marks(stacks));
        let child_fade = fade * reveal;
        let mut child_depth = depth;
        let content = &mut stacks[depth].content;
        // Glass in a clipped subtree (a scrolled settings page) cannot be cut to the clip: where
        // it is not wholly inside it, it is a flat card (clipped like any content) or, wholly
        // outside, nothing.
        let glass_clipped = self.clip_stack.borrow().last().is_some_and(|c| !contains_rect(*c, bg_px));
        let glass_unseen = self.clip_stack.borrow().last().is_some_and(|c| {
            let hit = clip(bg_px, *c);
            hit.size.x <= 0.0 || hit.size.y <= 0.0
        });
        // How far the glass here has turned into a solid card (a sheet under a popup).
        let covering = self.covering.get();
        match widget.background {
            Background::Glass(_) | Background::TintedGlass(..) if glass_unseen => {
                child_depth = depth + 1;
            }
            Background::Glass(_) | Background::TintedGlass(..)
                if flat || glass_clipped || covering >= SOLID_AT =>
            {
                // No glass: the same surface as a plain card (see `Theme::flat_paint`).
                // A bare group draws nothing and is no surface for what lies in it.
                if widget.flat_role == FlatRole::Bare {
                    child_depth = depth;
                } else {
                    self.paint_flat_card(widget, theme, bg_px, bg_radius, fade, depth, stacks);
                    child_depth = depth + 1;
                }
            }
            Background::Glass(_) | Background::TintedGlass(..) => {
                let (level, tint) = match widget.background {
                    Background::TintedGlass(level, paint) => (level, Some(theme.color(paint))),
                    Background::Glass(level) => (level, None),
                    _ => unreachable!("matched above"),
                };
                let mut shape = GlassShape::rounded_rect(bg_px.center(), bg_px.size * 0.5, bg_radius);
                shape.shadow = glass_shadow(widget, theme);
                // Glass only connects with the members of its own merge group; every other
                // shape is a drop of its own, however close its neighbours are.
                shape.group = self.shape_group(widget);
                if widget.bridge {
                    shape.role = GlassRole::Bridge;
                }
                if let Some(xf) = &press_xf {
                    shape.center += xf.offset;
                    shape.half_size *= xf.scale;
                    shape.corner_radius *= xf.scale;
                    shape.stretch = xf.stretch;
                    shape.stretch_angle = xf.angle;
                }
                shape.glow = lens_glow.unwrap_or(0.0);
                // Turning solid: the glass fades (blur, tint, refraction and light together)
                // as the card comes in over it, then only the card is left.
                let glass_fade = fade * (1.0 - covering);
                if glass_fade > MIN_VISIBLE {
                    stacks[depth + 1].glass.push(GlassItem {
                        level,
                        fade: quantize_fade(glass_fade),
                        tint,
                        shape,
                        scheme: self.painting.get(),
                    });
                }
                // Everything this glass owns that sits behind its content (its backing plate, the
                // solid card it turns into under a popup, the veil) is painted here in its
                // layout space, inside the node's subtree: the carry below applies the glass's
                // own transform (swell, pull, stretch, drip growth) to all of it together with
                // the glass shape and the content, so no plate stays behind when glass moves.
                let (surface, surface_radius) = (bg_px, bg_radius);
                if let Some(backing) = widget.backing.filter(|_| glass_fade > MIN_VISIBLE) {
                    let (paint, opacity, softness) = match backing {
                        Backing::Soft { paint, opacity, blur } => (paint, opacity, blur),
                        Backing::Card { paint, opacity } => (paint, opacity, 0.0),
                    };
                    let mut color = theme.color(paint);
                    color[3] *= opacity * glass_fade;
                    stacks[depth + 1].content.quads.push(
                        Quad { softness: softness * s, ..Quad::fill(surface, surface_radius, color) }
                            .as_backing(),
                    );
                }
                if covering > MIN_VISIBLE && widget.flat_role != FlatRole::Bare {
                    let from = stacks[depth + 1].content.quads.len();
                    self.paint_flat_card(
                        widget,
                        theme,
                        surface,
                        surface_radius,
                        fade * covering,
                        depth,
                        stacks,
                    );
                    // The card's fill replaces the glass in place: it is the glass's backing.
                    for q in &mut stacks[depth + 1].content.quads[from..] {
                        q.backing = q.softness == 0.0 && q.ring == 0.0;
                    }
                }
                if widget.popup_cover
                    && self.theme.config().glass.sheet_under_popup == axion_config::SheetUnderPopup::Dim
                {
                    // A veil over the sheet's glass, under its content.
                    let veil = self.theme.config().glass.sheet_dim_opacity.clamp(0.0, 1.0)
                        * self.covers.amount(node)
                        * fade;
                    if veil > MIN_VISIBLE {
                        stacks[depth + 1]
                            .content
                            .quads
                            .push(Quad::fill(surface, surface_radius, [0.0, 0.0, 0.0, veil]).as_backing());
                    }
                }
                child_depth = depth + 1;
            }
            // A soft plate only helps text over glass; a flat card is solid already.
            Background::Soft(..) if flat => {}
            Background::Soft(paint, opacity, blur) => {
                let mut color = theme.color(paint);
                color[3] *= opacity * fade;
                content
                    .quads
                    .push(Quad { softness: blur * s, ..Quad::fill(bg_px, bg_radius, color) }.as_backing());
            }
            Background::Fill(paint, opacity) => {
                if let Some(shadow) = widget.shadow {
                    let (dy, blur, opacity) =
                        theme.flat_shadow_if_flat(shadow.offset_y, shadow.blur, shadow.opacity);
                    content.quads.push(Quad::shadow(
                        bg_px,
                        bg_radius,
                        dy * s,
                        blur * s,
                        [0.0, 0.0, 0.0, opacity * fade],
                    ));
                }
                let mut color = theme.color(paint);
                color[3] *= opacity * fade;
                content.quads.push(Quad::fill(bg_px, bg_radius, color));
            }
            Background::None => {
                if let (Some(glass), Some(xf)) = (lens_on, &press_xf)
                    && depth > 0
                {
                    let (level, tint) = match glass.background {
                        Background::TintedGlass(level, paint) => (level, Some(theme.color(paint))),
                        Background::Glass(level) => (level, None),
                        _ => unreachable!("glass_of returns glass"),
                    };
                    let mut shape = GlassShape::rounded_rect(
                        bg_px.center() + xf.offset,
                        bg_px.size * 0.5 * xf.scale,
                        bg_radius * xf.scale,
                    );
                    shape.stretch = xf.stretch;
                    shape.stretch_angle = xf.angle;
                    shape.shadow = glass_shadow(glass, theme);
                    shape.glow = lens_glow.unwrap_or(0.0);
                    stacks[depth].glass.push(GlassItem {
                        level,
                        fade: quantize_fade(fade),
                        tint,
                        shape,
                        scheme: self.painting.get(),
                    });
                }
            }
        }

        // Buttons: selected / hover / pressed feedback. Switches, segmented controls and sliders
        // have their own knob as feedback: no highlight plate behind them, even with an action.
        let content = &mut stacks[child_depth].content;
        let own_feedback = matches!(
            widget.kind,
            WidgetKind::Toggle { .. } | WidgetKind::Segmented { .. } | WidgetKind::Slider { .. }
        );
        if widget.action.is_some() && widget.enabled && !own_feedback {
            let label = theme.color(Paint::Label);
            if widget.selected {
                let surface = theme.color(Paint::Surface);
                content.quads.push(Quad::shadow(px, radius, 1.0 * s, 4.0 * s, [0.0, 0.0, 0.0, 0.08 * fade]));
                content.quads.push(Quad::fill(px, radius, faded([surface[0], surface[1], surface[2], 0.7])));
            }
            let feedback = if !widget.feedback {
                0.0
            } else if lensed && !opaque {
                // The button is glass: its lens is the feedback.
                0.0
            } else if !opaque
                && matches!(widget.background, Background::Glass(_) | Background::TintedGlass(..))
            {
                // A glass button at rest under the pointer (no lens yet): never a grey plate on
                // the glass (a 7 % white fill is +18 levels on black, a visible disc). Glass
                // reacts only through its lens when pressed.
                0.0
            } else if !opaque
                && self.pressed == Some(node)
                && self.press_target(node).is_some_and(|(glass, lens)| lens && glass != node)
            {
                // A button in glass that is pressed as a whole: the whole lens is the feedback.
                0.0
            } else if self.pressed == Some(node) {
                PRESS_ALPHA
            } else if self.hover == Some(node) && self.pressed.is_none() && widget.hover_fill {
                // While a button is held, others under the pointer don't light up.
                HOVER_ALPHA
            } else {
                0.0
            };
            if feedback > 0.0 {
                content.quads.push(Quad::fill(px, radius, faded([label[0], label[1], label[2], feedback])));
            }
        }

        match &widget.kind {
            WidgetKind::Container => {}
            WidgetKind::Label(label) => {
                let mut color = theme.color(label.paint);
                color[3] *= alpha;
                let (_, h) = measure(&label.buffer);
                let top = px.origin.y + ((px.size.y - h) / 2.0).max(0.0);
                let area = text_area(&label.buffer, px.origin.x, top, px, color);
                match self.ink_of(label.paint, child_depth) {
                    Some(Ink::Light) => stacks[child_depth].light_ink.text.push(area),
                    Some(Ink::Dark) => stacks[child_depth].dark_ink.text.push(area),
                    None => content.text.push(area),
                }
            }
            WidgetKind::Icon { icon, weight, size, paint } => {
                let mut color = theme.color(*paint);
                color[3] *= alpha;
                let side = size * s;
                let origin = (px.center() - Vec2::splat(side / 2.0)).round();
                let draw = IconDraw {
                    icon: *icon,
                    weight: theme.icon_weight(*weight),
                    rect: Rect { origin, size: Vec2::splat(side) },
                    color,
                    rotation: widget.rotation,
                };
                match self.ink_of(*paint, child_depth) {
                    Some(Ink::Light) => stacks[child_depth].light_ink.icons.push(draw),
                    Some(Ink::Dark) => stacks[child_depth].dark_ink.icons.push(draw),
                    None => content.icons.push(draw),
                }
            }
            WidgetKind::Progress { value, paint } => {
                if *value > 0.0 && *value < 1.0 {
                    let bar = Rect { origin: px.origin, size: Vec2::new(px.size.x * value, px.size.y) };
                    content.quads.push(Quad::fill(bar, px.size.y / 2.0, faded(theme.color(*paint))));
                }
            }
            WidgetKind::TextField(field) => {
                self.paint_field(node, field, px, &mut stacks[child_depth].content);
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
                let held = self.knobs.get(&node);
                let pos = held.map_or_else(|| self.segment_pos(node, *selected), |k| k.pos.value);
                let lens = held.map_or(0.0, |k| k.lens().clamp(0.0, 1.0));
                if let Some(pill) = self.segment_pill(node, pos) {
                    let surface = theme.color(Paint::Surface);
                    let rest = [surface[0], surface[1], surface[2], SEGMENT_PILL_OPACITY];
                    let rect = Rect { origin: pill.origin * s, size: pill.size * s };
                    let stretch = self.knob_stretch(held, px.size.x);
                    self.paint_pill(rect, rest, lens, stretch, glow_of(held), fade, depth, stacks);
                }
            }
            WidgetKind::Toggle { on } => {
                let held = self.knobs.get(&node);
                let pos = held.map_or(if *on { 1.0 } else { 0.0 }, |k| k.pos.value);
                let lens = held.map_or(0.0, |k| k.lens().clamp(0.0, 1.0));
                // The track blends from grey to the accent with the knob's position.
                let t = pos.clamp(0.0, 1.0);
                let off = theme.color(Paint::Label);
                let accent = SWITCH_ON;
                let mix = |a: f32, b: f32| a + (b - a) * t;
                let track = faded([
                    mix(off[0], accent[0]),
                    mix(off[1], accent[1]),
                    mix(off[2], accent[2]),
                    mix(0.16, 1.0),
                ]);
                let (track_size, knob_size) = Self::toggle_geometry();
                let size = track_size * s;
                let origin = px.origin + (px.size - size) / 2.0;
                content.quads.push(Quad::fill(Rect { origin, size }, size.y / 2.0, track));
                let knob = knob_size * s;
                let travel = size.x - 2.0 * TOGGLE_INSET * s - knob.x;
                let center = Vec2::new(
                    origin.x + TOGGLE_INSET * s + knob.x / 2.0 + travel * pos,
                    origin.y + size.y / 2.0,
                );
                let stretch = self.knob_stretch(held, travel);
                self.paint_knob(center, knob, lens, stretch, glow_of(held), fade, depth, true, stacks);
            }
            WidgetKind::Slider { value, line: true } => {
                let held = self.knobs.get(&node);
                let lens = held.map_or(0.0, |k| k.lens().clamp(0.0, 1.0));
                // Where the knob is (it springs to a clicked place), not only the value.
                let value = &held.map_or(*value, |k| k.pos.value.clamp(0.0, 1.0));
                let rest = widget.track.unwrap_or(LINE_SLIDER);
                let swollen = widget.track.map_or(LINE_SLIDER_HELD, |t| t * LINE_SLIDER_SWELL);
                let h = (rest + (swollen - rest) * lens) * s;
                let y = px.origin.y + px.size.y / 2.0;
                let track = Rect::new(px.origin.x, y - h / 2.0, px.size.x, h);
                let label = theme.color(Paint::Label);
                content.quads.push(Quad::fill(track, h / 2.0, faded([label[0], label[1], label[2], 0.28])));
                let filled = Rect { size: Vec2::new(px.size.x * value, h), ..track };
                content.quads.push(Quad::fill(filled, h / 2.0, faded([label[0], label[1], label[2], 0.95])));
                // A dragged slider's fill end is a glass lens (no knob at rest).
                if lens > MIN_VISIBLE {
                    let stretch = self.knob_stretch(held, px.size.x);
                    let center = Vec2::new(px.origin.x + px.size.x * value, y);
                    let side = rest.max(LINE_SLIDER) * LINE_LENS * s;
                    self.paint_knob(
                        center,
                        Vec2::splat(side),
                        lens,
                        stretch,
                        glow_of(held),
                        fade,
                        depth,
                        false,
                        stacks,
                    );
                }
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
                let held = self.knobs.get(&node);
                let lens = held.map_or(0.0, |k| k.lens().clamp(0.0, 1.0));
                // Where the knob is (it springs to a clicked place), not only the value.
                let value = &held.map_or(*value, |k| k.pos.value.clamp(0.0, 1.0));
                let filled = Rect { size: Vec2::new(width * value, track_h), ..track };
                content.quads.push(Quad::fill(filled, track_h / 2.0, faded(theme.color(Paint::Accent))));
                let stretch = self.knob_stretch(held, width);
                let center = Vec2::new(px.origin.x + inset + width * value, y);
                self.paint_knob(
                    center,
                    Vec2::splat(knob),
                    lens,
                    stretch,
                    glow_of(held),
                    fade,
                    depth,
                    true,
                    stacks,
                );
            }
        }

        // Glass shapes of the subtree start after this node's own (already placed).
        let glass_mark = (press_xf.is_some() || frame_xf.is_some()).then(|| marks(stacks));
        if widget.clip {
            // The subtree as its own layers, each cut to this widget's frame.
            let mut sub: Vec<Stack<'a>> = Vec::new();
            self.painting_clipped.set(self.painting_clipped.get() + 1);
            {
                let mut stack = self.clip_stack.borrow_mut();
                let cut = stack.last().map_or(px, |outer| clip(px, *outer));
                stack.push(cut);
            }
            for child in self.child_ids(node) {
                self.paint_node(child, child_depth, dim, child_fade, &mut sub);
            }
            self.painting_clipped.set(self.painting_clipped.get() - 1);
            self.clip_stack.borrow_mut().pop();
            let mut layers = Vec::new();
            self.flush(sub, &mut layers);
            for layer in &mut layers {
                if let Layer::Content(content) = layer {
                    // A clipped box inside a clipped page (release notes in Settings) keeps its
                    // own clip, cut to this one's.
                    content.clip = Some(content.clip.map_or(px, |inner| clip(inner, px)));
                }
            }
            stacks[child_depth].after.extend(layers);
            Self::carry_subtree(
                stacks,
                press_xf,
                mark,
                frame_xf,
                frame_mark,
                glass_mark.as_deref(),
                child_depth,
            );
            return;
        }
        for child in self.child_ids(node) {
            self.paint_node(child, child_depth, dim, child_fade, stacks);
        }
        Self::carry_subtree(stacks, press_xf, mark, frame_xf, frame_mark, glass_mark.as_deref(), child_depth);
    }

    /// Carries everything a subtree painted along with its root: the animated background
    /// (`visual_frame`: popover, menu, sheet opening) and then a held glass's swell and pull.
    /// Content, nested glass (any depth) and clipped lists all move together.
    pub(crate) fn carry_subtree(
        stacks: &mut [Stack<'_>],
        press_xf: Option<PressXf>,
        mark: Option<Vec<Mark>>,
        frame_xf: Option<PressXf>,
        frame_mark: Option<Vec<Mark>>,
        glass_mark: Option<&[Mark]>,
        child_depth: usize,
    ) {
        if let (Some(xf), Some(mark)) = (frame_xf, frame_mark) {
            transform_since(stacks, &mark, glass_mark, &xf, child_depth);
        }
        if let (Some(xf), Some(mark)) = (press_xf, mark) {
            transform_since(stacks, &mark, glass_mark, &xf, child_depth);
        }
    }

    /// A glass background painted without glass (flat mode): a solid card with a hairline border
    /// and a soft shadow, in the plane's content at the glass's stacking position (glass on glass
    /// is an inset instead, see `Theme::flat_paint`). Bridges between shapes aren't drawn.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn paint_flat_card(
        &self,
        widget: &Widget,
        theme: &Theme,
        rect: Rect,
        radius: f32,
        fade: f32,
        depth: usize,
        stacks: &mut [Stack<'_>],
    ) {
        if widget.bridge {
            return;
        }
        let nested = depth > 0;
        let (level, tint) = match widget.background {
            Background::TintedGlass(level, paint) => (level, Some(theme.color(paint))),
            Background::Glass(level) => (level, None),
            _ => return,
        };
        // A panel that carries text (a popover on the bar's thin glass) is as solid as its
        // density says: with no blur behind it, anything less would show the page through.
        let level = if level == GlassLevel::Lens { level } else { widget.glass_density.unwrap_or(level) };
        let s = self.scale;
        let paint = match (tint, widget.flat_role) {
            (Some(tint), _) => theme.flat_tinted(tint),
            (None, FlatRole::Field) => theme.flat_paint(level, true),
            (None, FlatRole::Raised) => theme.flat_raised(),
            (None, _) => theme.flat_paint(level, nested),
        };
        let faded = |mut c: [f32; 4]| {
            c[3] *= fade;
            c
        };
        let content = &mut stacks[depth + 1].content;
        if paint.shadow[3] > 0.0 && paint.shadow_blur > 0.0 {
            // A plain shadow, not `card_shadow`: a knockout trims the shadow where its own
            // (offset) shape lies, which leaves a bright crescent of the backdrop under a card
            // (very visible over video). A flat card is >= 94% opaque: nothing shows through it.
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
            content.quads.push(Quad::ring(rect, radius, (FLAT_BORDER * s).max(1.0), faded(paint.border)));
        }
    }

    /// How far a held knob's lens stretches along its travel (`travel_px`, physical px): the
    /// kit's own jelly (it stretches with the drag's velocity), and, on top, how far the pointer
    /// is pulled past the ends of the travel, on the saturating drag curve (up to
    /// `glass.drag_stretch_max`, a little more for a long lens).
    pub(crate) fn knob_stretch(&self, knob: Option<&knob::Knob>, travel_px: f32) -> f32 {
        let Some(k) = knob else { return 0.0 };
        let glass = &self.theme.config().glass;
        let over_px = k.over * travel_px / self.scale;
        let by_pull = axion_physics::drag_stretch(
            over_px,
            glass.drag_stretch_max() * LENS_SQUASH_RATIO,
            (travel_px / self.scale).max(glass.drag_range_min()),
            glass.rubber_band_c(),
        );
        k.stretch().max(by_pull)
    }

    /// A switch or slider knob (physical px): opaque white at rest (a line slider has
    /// none: `rest_knob` off), a clear glass lens while held (`lens` 0→1), stretched along fast
    /// motion.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn paint_knob(
        &self,
        center: Vec2,
        knob: Vec2,
        lens: f32,
        stretch: f32,
        glow: f32,
        fade: f32,
        depth: usize,
        rest_knob: bool,
        stacks: &mut [Stack<'_>],
    ) {
        let s = self.scale;
        // Flat mode: a plain knob that never swells into a lens.
        let lens = if self.theme.flat() { 0.0 } else { lens };
        let grow = Vec2::ONE + (LENS_GROWTH - Vec2::ONE) * lens;
        let stretch = stretch * lens;
        let size = knob * grow * Vec2::new(1.0 + stretch, 1.0 / (1.0 + stretch).sqrt());
        let rect = Rect { origin: center - size / 2.0, size };
        let radius = size.y / 2.0;
        // The opaque knob fades out as the lens forms, and back in as it frosts over.
        let opaque = if rest_knob { (1.0 - lens) * fade } else { 0.0 };
        if opaque > MIN_VISIBLE {
            let content = &mut stacks[depth].content;
            let (dy, blur, alpha) = self.paint_theme().flat_shadow_if_flat(2.0, 6.0, 0.18);
            content.quads.push(Quad::shadow(rect, radius, dy * s, blur * s, [0.0, 0.0, 0.0, alpha * opaque]));
            content.quads.push(Quad::fill(rect, radius, [1.0, 1.0, 1.0, opaque]));
        }
        let glass = lens * fade;
        if glass > MIN_VISIBLE {
            let shape = GlassShape { glow, ..GlassShape::rounded_rect(center, size / 2.0, radius) };
            stacks[depth + 1].glass.push(GlassItem {
                level: GlassLevel::Lens,
                fade: quantize_fade(glass),
                tint: None,
                shape,
                scheme: self.painting.get(),
            });
        }
    }

    /// A segmented control's selection pill (physical px): `rest` colour at rest, a glass lens
    /// (grown like a held switch knob) while held.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn paint_pill(
        &self,
        rect: Rect,
        rest: [f32; 4],
        lens: f32,
        stretch: f32,
        glow: f32,
        fade: f32,
        depth: usize,
        stacks: &mut [Stack<'_>],
    ) {
        let s = self.scale;
        let lens = if self.theme.flat() { 0.0 } else { lens };
        let grow = Vec2::ONE + (Vec2::new(1.12, 1.25) - Vec2::ONE) * lens;
        let size = rect.size * grow * Vec2::new(1.0 + stretch * lens, 1.0 / (1.0 + stretch * lens).sqrt());
        let center = rect.center();
        let radius = size.y / 2.0;
        let r = Rect { origin: center - size / 2.0, size };
        let opaque = (1.0 - lens) * fade;
        if opaque > MIN_VISIBLE {
            let content = &mut stacks[depth].content;
            let (dy, blur, alpha) = self.paint_theme().flat_shadow_if_flat(1.0, 4.0, 0.10);
            content.quads.push(Quad::shadow(r, radius, dy * s, blur * s, [0.0, 0.0, 0.0, alpha * opaque]));
            content.quads.push(Quad::fill(r, radius, [rest[0], rest[1], rest[2], rest[3] * opaque]));
        }
        let glass = lens * fade;
        if glass > MIN_VISIBLE {
            let shape = GlassShape { glow, ..GlassShape::rounded_rect(center, size / 2.0, radius) };
            stacks[depth + 1].glass.push(GlassItem {
                level: GlassLevel::Lens,
                fade: quantize_fade(glass),
                tint: None,
                shape,
                scheme: self.painting.get(),
            });
        }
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
    /// Labels and icons in the scheme's light ink on this stack's glass (drawn plus-lighter) and
    /// in its dark ink (plus-darker): vibrancy, see `glass.vibrancy`. Merged back into
    /// `content` when the stack has no glass of its own (a flat card, a solid sheet).
    pub(crate) light_ink: Content<'a>,
    pub(crate) dark_ink: Content<'a>,
    pub(crate) glass: Vec<GlassItem>,
    /// Layers of clipped subtrees on this stack, drawn after its content.
    pub(crate) after: Vec<Layer<'a>>,
}

pub(crate) fn quantize_fade(fade: f32) -> f32 {
    ((fade * GLASS_FADE_STEPS).round() / GLASS_FADE_STEPS).clamp(0.0, 1.0)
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

/// `inner` lies wholly inside `outer` (half a pixel of slack).
pub(crate) fn contains_rect(outer: Rect, inner: Rect) -> bool {
    let slack = 0.5;
    inner.origin.x >= outer.origin.x - slack
        && inner.origin.y >= outer.origin.y - slack
        && inner.origin.x + inner.size.x <= outer.origin.x + outer.size.x + slack
        && inner.origin.y + inner.size.y <= outer.origin.y + outer.size.y + slack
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
