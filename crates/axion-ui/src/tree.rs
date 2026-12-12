//! Building and editing the widget tree: add/remove, content setters.

use super::*;

impl Ui {
    // ---- building ----

    pub fn add(&mut self, parent: NodeId, widget: Widget, style: Style) -> NodeId {
        let node = self.tree.new_leaf_with_context(style, widget).unwrap_or_else(|_| unreachable!());
        let _ = self.tree.add_child(parent, node);
        self.needs_layout = true;
        node
    }

    pub fn add_label(&mut self, parent: NodeId, text: &str, style: TextStyle, layout: Style) -> NodeId {
        let family = self.theme.font_family().to_owned();
        let text_scale = self.text_scale();
        let widget = Widget::label(self.fonts.get_mut(), &family, text_scale, text, style);
        self.add(parent, widget, layout)
    }

    pub fn add_text_field(
        &mut self,
        parent: NodeId,
        placeholder: &str,
        style: TextStyle,
        layout: Style,
    ) -> NodeId {
        let family = self.theme.font_family().to_owned();
        let text_scale = self.text_scale();
        let widget = Widget::text_field(self.fonts.get_mut(), &family, text_scale, placeholder, style);
        self.add(parent, widget, layout)
    }

    /// Removes `node` and everything below it.
    pub fn remove(&mut self, node: NodeId) {
        let doomed = self.descendants(node);
        // An absolutely positioned box stays in the list of its containing block (see
        // `refresh_stale_hoists`): remember the blocks that outlive it.
        for &n in &doomed {
            if self.tree.style(n).is_ok_and(|s| s.position == Position::Absolute) {
                let mut up = self.tree.parent(n);
                while let Some(u) = up {
                    if self.tree.hoisted_children(u).is_ok_and(|h| h.contains(&n))
                        && !doomed.contains(&u)
                        && !self.stale_hoists.contains(&u)
                    {
                        self.stale_hoists.push(u);
                    }
                    up = self.tree.parent(u);
                }
            }
        }
        for n in doomed.into_iter().rev() {
            if self.focus == Some(n) {
                self.focus = None;
            }
            if self.hover == Some(n) {
                self.hover = None;
            }
            if self.pressed == Some(n) {
                self.pressed = None;
            }
            if self.dragging == Some(n) {
                self.dragging = None;
                self.held = None;
            }
            if self.field_select.is_some_and(|(f, _)| f == n) {
                self.field_select = None;
            }
            let _ = self.tree.remove(n);
        }
        self.needs_layout = true;
    }

    /// Replaces `node`'s children with `children` (existing nodes, in this order). Nodes that
    /// are dropped from the list stay alive; remove them with [`Ui::remove`].
    pub fn set_children(&mut self, node: NodeId, children: &[NodeId]) {
        let _ = self.tree.set_children(node, children);
        self.needs_layout = true;
    }

    pub fn parent(&self, node: NodeId) -> Option<NodeId> {
        // taffy panics on a removed node's key: a stale node (the tree was rebuilt) has no parent.
        self.widget(node)?;
        self.tree.parent(node)
    }

    pub fn children(&self, node: NodeId) -> Vec<NodeId> {
        self.tree.children(node).unwrap_or_default()
    }

    /// `node`'s children without collecting them (hit testing and painting walk every node,
    /// every frame: a list copied per node added up in long lists).
    pub(crate) fn child_ids(&self, node: NodeId) -> impl DoubleEndedIterator<Item = NodeId> + '_ {
        let count = self.tree.child_count(node);
        (0..count).filter_map(move |i| self.tree.child_at_index(node, i).ok())
    }

    /// Whether `px` (physical px) lies so far outside the clip of the clipped subtree being
    /// painted that nothing of it can show: more than the clip's own size away, which leaves
    /// room for anything a widget draws beyond its frame (shadows, lenses). A long scrolled list
    /// then paints only the rows near its visible part.
    pub(crate) fn far_outside_clip(&self, px: Rect) -> bool {
        let stack = self.clip_stack.borrow();
        let Some(c) = stack.last() else { return false };
        let margin = c.size.max_element();
        let (min, max) = (c.origin - Vec2::splat(margin), c.origin + c.size + Vec2::splat(margin));
        px.origin.x > max.x
            || px.origin.y > max.y
            || px.origin.x + px.size.x < min.x
            || px.origin.y + px.size.y < min.y
    }

    pub fn clear_children(&mut self, node: NodeId) {
        for child in self.tree.children(node).unwrap_or_default() {
            self.remove(child);
        }
    }

    pub fn widget(&self, node: NodeId) -> Option<&Widget> {
        self.tree.get_node_context(node)
    }

    /// Changes appearance (paint, selected, enabled…). Changing the kind's size needs `relayout`.
    pub fn widget_mut(&mut self, node: NodeId) -> Option<&mut Widget> {
        self.tree.get_node_context_mut(node)
    }

    pub fn set_style(&mut self, node: NodeId, style: Style) {
        // Callers re-apply styles every frame (positions that follow other boxes); an unchanged
        // one must not dirty the tree, or every frame lays everything out again.
        if self.tree.style(node).is_ok_and(|s| *s == style) {
            return;
        }
        let _ = self.tree.set_style(node, style);
        self.needs_layout = true;
    }

    pub fn style(&self, node: NodeId) -> Style {
        self.tree.style(node).cloned().unwrap_or_default()
    }

    pub fn set_visible(&mut self, node: NodeId, visible: bool) {
        let mut style = self.style(node);
        let display = if visible { Display::Flex } else { Display::None };
        if style.display != display {
            style.display = display;
            self.set_style(node, style);
            if !visible && self.is_holding() {
                // A hidden control can't receive its button-up: it lets go now.
                let below = self.descendants(node);
                let held = self.dragging.into_iter().chain(self.pressed);
                if held.into_iter().any(|h| below.contains(&h)) {
                    self.end_interaction();
                }
            }
        }
    }

    pub fn is_visible(&self, node: NodeId) -> bool {
        // Borrowed, not `style()`: hit testing and painting ask this of every node, and a copy
        // of the whole style each time added up in long lists. (A missing node has the default
        // style, which is shown.)
        self.tree.style(node).map_or(true, |s| s.display != Display::None)
    }

    pub fn set_text(&mut self, node: NodeId, text: &str) {
        let family = self.theme.font_family().to_owned();
        let Some(widget) = self.tree.get_node_context_mut(node) else { return };
        if let WidgetKind::Label(label) = &mut widget.kind
            && label.text != text
        {
            label.text = text.to_owned();
            set_buffer_text(&mut label.buffer, self.fonts.get_mut(), &family, text, label.style, label.align);
            let _ = self.tree.mark_dirty(node);
            self.needs_layout = true;
        }
    }

    /// Changes a text field's placeholder (the hint shown while it is empty).
    pub fn set_placeholder(&mut self, node: NodeId, text: &str) {
        let family = self.theme.font_family().to_owned();
        let Some(widget) = self.tree.get_node_context_mut(node) else { return };
        if let WidgetKind::TextField(field) = &mut widget.kind
            && field.placeholder_text != text
        {
            field.placeholder_text = text.to_owned();
            set_buffer_text(
                &mut field.placeholder,
                self.fonts.get_mut(),
                &family,
                text,
                field.style,
                Align::Start,
            );
            let _ = self.tree.mark_dirty(node);
            self.needs_layout = true;
        }
    }

    /// Lets a label wrap onto up to `lines` lines (ellipsis after the last) instead of staying
    /// on one line. The label should be allowed to shrink (`min_size.width: 0`).
    pub fn set_label_lines(&mut self, node: NodeId, lines: usize) {
        let lines = lines.max(1);
        if let Some(Widget { kind: WidgetKind::Label(label), .. }) = self.tree.get_node_context_mut(node)
            && label.max_lines != lines
        {
            label.max_lines = lines;
            label.buffer.set_ellipsize(glyphon::cosmic_text::Ellipsize::None);
            let _ = self.tree.mark_dirty(node);
            self.needs_layout = true;
        }
    }

    /// Sets a label's font size and line height (logical px, before the text scale), instead of
    /// its [`TextStyle`]'s: for text whose size is a setting (captions).
    pub fn set_label_size(&mut self, node: NodeId, size: f32, line: f32) {
        let family = self.theme.font_family().to_owned();
        let scale = self.text_scale();
        let metrics = glyphon::Metrics::new(size * scale, line * scale);
        let Some(Widget { kind: WidgetKind::Label(label), .. }) = self.tree.get_node_context_mut(node) else {
            return;
        };
        if label.buffer.metrics() == metrics {
            return;
        }
        label.buffer.set_metrics(metrics);
        let text = label.text.clone();
        set_buffer_text(&mut label.buffer, self.fonts.get_mut(), &family, &text, label.style, label.align);
        let _ = self.tree.mark_dirty(node);
        self.needs_layout = true;
    }

    pub fn set_label_align(&mut self, node: NodeId, align: Align) {
        let family = self.theme.font_family().to_owned();
        if let Some(Widget { kind: WidgetKind::Label(label), .. }) = self.tree.get_node_context_mut(node)
            && label.align != align
        {
            label.align = align;
            let text = label.text.clone();
            set_buffer_text(&mut label.buffer, self.fonts.get_mut(), &family, &text, label.style, align);
        }
    }

    /// Shows `view` (a texture of `size` pixels) in an image widget, or nothing.
    pub fn set_image(&mut self, node: NodeId, image: Option<(wgpu::TextureView, (u32, u32))>) {
        if let Some(Widget { kind: WidgetKind::Image { view, size, .. }, .. }) =
            self.tree.get_node_context_mut(node)
        {
            match image {
                Some((v, s)) => {
                    *view = Some(v);
                    *size = (s.0.max(1), s.1.max(1));
                }
                None => *view = None,
            }
        }
    }

    /// Shows only part of an image's texture (0–1 coordinates), stretched over its frame.
    pub fn set_image_crop(&mut self, node: NodeId, uv: Option<Rect>) {
        if let Some(Widget { kind: WidgetKind::Image { crop, .. }, .. }) =
            self.tree.get_node_context_mut(node)
        {
            *crop = uv;
        }
    }

    /// Registers `node` as occupying screen space: whenever it is shown, floating things that
    /// place themselves (the link preview) keep clear of it. Popovers, menus and sheets claim their card
    /// when they are built, so a new one needs no special case anywhere else.
    pub fn claim_space(&mut self, node: NodeId) {
        if !self.space_claims.contains(&node) {
            self.space_claims.push(node);
        }
    }

    /// The frames (as drawn now, logical px) of every shown node that claimed space, except
    /// `except` and their descendants' owners.
    pub fn claimed_areas(&self, except: &[NodeId]) -> Vec<Rect> {
        self.space_claims
            .iter()
            .filter(|n| !except.contains(n) && self.is_visible(**n))
            .filter_map(|&n| {
                let w = self.widget(n)?;
                let r = w.frame;
                (r.size.x > 1.0 && r.size.y > 1.0 && w.opacity > 0.01).then_some(r)
            })
            .collect()
    }

    pub fn set_opacity(&mut self, node: NodeId, opacity: f32) {
        if let Some(w) = self.tree.get_node_context_mut(node) {
            w.opacity = opacity.clamp(0.0, 1.0);
        }
    }

    /// Lets the pointer pass through `node` and everything inside it.
    pub fn set_passthrough(&mut self, node: NodeId, passthrough: bool) {
        if let Some(w) = self.tree.get_node_context_mut(node) {
            w.passthrough = passthrough;
        }
    }

    pub fn set_progress(&mut self, node: NodeId, value: f32) {
        if let Some(Widget { kind: WidgetKind::Progress { value: v, .. }, .. }) =
            self.tree.get_node_context_mut(node)
        {
            *v = value.clamp(0.0, 1.0);
        }
    }
}
