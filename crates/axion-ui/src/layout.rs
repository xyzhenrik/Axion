//! Layout, frames and clipped text.

use super::*;

impl Ui {
    // ---- layout ----

    pub fn layout(&mut self) {
        if !self.needs_layout {
            return;
        }
        self.needs_layout = false;
        self.refresh_stale_hoists();
        self.compute_layout();
        self.update_frames(self.root, Vec2::ZERO);
        self.rebind_knobs();
        self.sync_effects();
    }

    /// Debug aid for translations: every visible label whose text does not fit its box (cut by
    /// an ellipsis or the box's edge) and every text field whose placeholder is wider than the
    /// field, as `(text, box width, text width)` in logical px. Lays out first.
    pub fn clipped_texts(&mut self) -> Vec<(String, f32, f32)> {
        use glyphon::cosmic_text::{Ellipsize, EllipsizeHeightLimit};
        self.layout();
        let scale = self.scale;
        let mut out = Vec::new();
        let mut nodes = vec![self.root];
        let mut i = 0;
        while i < nodes.len() {
            let n = nodes[i];
            i += 1;
            if self.style(n).display == Display::None {
                continue;
            }
            nodes.extend(self.tree.children(n).unwrap_or_default());
            let fonts = self.fonts.get_mut();
            let Some(widget) = self.tree.get_node_context_mut(n) else { continue };
            let frame = widget.frame;
            if frame.size.x <= 0.0 || widget.opacity <= 0.0 {
                continue;
            }
            match &mut widget.kind {
                WidgetKind::Label(label) => {
                    if label.max_lines > 1 {
                        let family = self.theme.font_family();
                        let width = frame.size.x * scale + 1.0;
                        let (style, align) = (label.style, label.align);
                        let broken =
                            break_lines(&mut label.buffer, fonts, family, (&label.text, style, align), width);
                        if broken.len() > label.max_lines {
                            out.push((label.text.clone(), frame.size.x, frame.size.x * broken.len() as f32));
                        }
                        // Lines enough, but maybe a word wider than the box.
                        let ((w, _), _) = layout_wrapped(label, fonts, family, Some(width));
                        if w > width && broken.len() <= label.max_lines {
                            out.push((label.text.clone(), frame.size.x, w / scale));
                        }
                    } else {
                        label.buffer.set_ellipsize(Ellipsize::None);
                        label.buffer.set_size(None, None);
                        label.buffer.shape_until_scroll(fonts, false);
                        let (w, _) = measure(&label.buffer);
                        if w > frame.size.x * scale + 1.0 {
                            out.push((label.text.clone(), frame.size.x, w / scale));
                        }
                        label.buffer.set_ellipsize(Ellipsize::End(EllipsizeHeightLimit::Lines(1)));
                        label.buffer.set_size(Some(frame.size.x * scale + 1.0), Some(frame.size.y * scale));
                        label.buffer.shape_until_scroll(fonts, false);
                    }
                }
                WidgetKind::TextField(field)
                    if field.editor.text().is_empty() && !field.placeholder_text.is_empty() =>
                {
                    let (w, _) = measure(&field.placeholder);
                    if w / scale > frame.size.x + 1.0 {
                        out.push((field.placeholder_text.clone(), frame.size.x, w / scale));
                    }
                }
                _ => {}
            }
        }
        out
    }

    /// Taffy records the absolutely positioned boxes of a containing block while it lays that
    /// block out, but a hidden block (`display: none` itself or below a hidden node) is not laid
    /// out, so a box removed from it stays in its list and the next layout panics ("invalid
    /// SlotMap key"). Such blocks are shown for one layout pass so the list is rebuilt.
    /// A block left without children is laid out as a leaf, which keeps its old list too (even
    /// when shown): it gets a stand-in child for that pass.
    pub(crate) fn refresh_stale_hoists(&mut self) {
        let blocks = std::mem::take(&mut self.stale_hoists);
        let mut hidden = Vec::new();
        let mut stand_ins = Vec::new();
        for block in blocks {
            // Gone with the removed subtree (a shown block with children is refreshed by the
            // ordinary layout).
            if self.tree.get_node_context(block).is_none() {
                continue;
            }
            if self.tree.child_count(block) == 0 {
                stand_ins.push(self.add(block, Widget::container(), Style::default()));
            }
            let mut node = Some(block);
            while let Some(n) = node {
                if self.style(n).display == Display::None && !hidden.contains(&n) {
                    hidden.push(n);
                }
                node = self.tree.parent(n);
            }
        }
        // A shown block with children: the ordinary layout refreshes it.
        let shown_with_children = hidden.is_empty() && stand_ins.is_empty();
        if shown_with_children {
            return;
        }
        for &n in &hidden {
            let mut style = self.style(n);
            style.display = Display::Flex;
            self.set_style(n, style);
        }
        self.compute_layout();
        for &n in &hidden {
            let mut style = self.style(n);
            style.display = Display::None;
            self.set_style(n, style);
        }
        for n in stand_ins {
            self.remove(n);
        }
    }

    pub(crate) fn compute_layout(&mut self) {
        let scale = self.scale;
        let available = Size {
            width: AvailableSpace::Definite(self.size.x),
            height: AvailableSpace::Definite(self.size.y),
        };
        let family = self.theme.font_family().to_owned();
        let fonts = self.fonts.get_mut();
        let _ =
            self.tree.compute_layout_with_measure(self.root, available, |input, _node, widget, _style| {
                let known = input.known_dimensions;
                let size = match widget.map(|w| &mut w.kind) {
                    Some(WidgetKind::Label(label)) => {
                        // Measure the natural size; the last layout may have squeezed the buffer
                        // (e.g. to 0 while hidden).
                        label.buffer.set_size(None, None);
                        label.buffer.shape_until_scroll(fonts, false);
                        let (mut w, mut h) = measure(&label.buffer);
                        if label.max_lines > 1 {
                            // A wrapping label takes the width it is given (or that is left) and
                            // grows taller instead of wider.
                            let limit = known.width.or(match input.available_space.width {
                                AvailableSpace::Definite(a) => Some(a),
                                _ => None,
                            });
                            ((w, h), _) = layout_wrapped(label, fonts, &family, limit.map(|l| l * scale));
                        }
                        Size {
                            width: known.width.unwrap_or(w / scale),
                            height: known.height.unwrap_or(h / scale),
                        }
                    }
                    Some(WidgetKind::TextField(field)) => {
                        let (_, h) = measure(&field.buffer);
                        Size { width: known.width.unwrap_or(0.0), height: known.height.unwrap_or(h / scale) }
                    }
                    Some(WidgetKind::Toggle { .. }) => Size {
                        width: known.width.unwrap_or(TOGGLE_SIZE.x),
                        height: known.height.unwrap_or(TOGGLE_SIZE.y),
                    },
                    Some(WidgetKind::Slider { .. }) => Size {
                        width: known.width.unwrap_or(0.0),
                        height: known.height.unwrap_or(SLIDER_KNOB + 4.0),
                    },
                    Some(WidgetKind::Icon { size, .. }) => {
                        Size { width: known.width.unwrap_or(*size), height: known.height.unwrap_or(*size) }
                    }
                    _ => Size { width: known.width.unwrap_or(0.0), height: known.height.unwrap_or(0.0) },
                };
                taffy::LayoutOutput::from_outer_size(size)
            });
    }

    /// Stores absolute frames and sizes text buffers to their final widths.
    pub(crate) fn update_frames(&mut self, node: NodeId, parent_origin: Vec2) {
        let Ok(layout) = self.tree.layout(node).copied() else { return };
        let origin = parent_origin + Vec2::new(layout.location.x, layout.location.y);
        let frame = Rect { origin, size: Vec2::new(layout.size.width, layout.size.height) };
        let scale = self.scale;
        let focused = self.focus == Some(node);
        if let Some(widget) = self.tree.get_node_context_mut(node) {
            widget.frame = frame;
            match &mut widget.kind {
                // A label that has no room (hidden: taffy gives it no box) has nothing to shape;
                // shaping a wrapped one at a width of one pixel costs about a millisecond each,
                // on every layout. It is measured and sized again when it is shown.
                WidgetKind::Label(_) if frame.size.x <= 0.0 && frame.size.y <= 0.0 => {}
                WidgetKind::Label(label) => {
                    // A little slack so rounding never ellipsizes a label that fits.
                    if label.max_lines > 1 {
                        let family = self.theme.font_family();
                        layout_wrapped(label, self.fonts.get_mut(), family, Some(frame.size.x * scale + 1.0));
                    }
                    let height = (label.max_lines <= 1).then_some(frame.size.y * scale);
                    label.buffer.set_size(Some(frame.size.x * scale + 1.0), height);
                    label.buffer.shape_until_scroll(self.fonts.get_mut(), false);
                }
                WidgetKind::TextField(field) => {
                    field.buffer.set_size(None, Some(frame.size.y * scale));
                    field.buffer.shape_until_scroll(self.fonts.get_mut(), false);
                    // Keep the caret in view.
                    let caret = caret_x(&field.buffer, field.display_index(field.editor.cursor())) / scale;
                    let width = frame.size.x;
                    if !focused || caret < field.scroll_x {
                        field.scroll_x = 0.0f32.max(caret - width).min(caret);
                    }
                    if caret > field.scroll_x + width - CARET_WIDTH {
                        field.scroll_x = caret - width + CARET_WIDTH;
                    }
                    if !focused || caret + CARET_WIDTH <= width {
                        // Unfocused, or the field grew until the caret fits again (the compact
                        // address expands while it is edited): back to the start.
                        field.scroll_x = 0.0;
                    }
                }
                _ => {}
            }
        }
        for child in self.tree.children(node).unwrap_or_default() {
            self.update_frames(child, origin);
        }
    }

    /// Absolute frame of `node` in logical pixels (after [`Ui::layout`]).
    pub fn frame(&self, node: NodeId) -> Rect {
        self.widget(node).map(Widget::frame).unwrap_or_default()
    }

    pub(crate) fn descendants(&self, node: NodeId) -> Vec<NodeId> {
        let mut out = vec![node];
        let mut i = 0;
        while i < out.len() {
            out.extend(self.tree.children(out[i]).unwrap_or_default());
            i += 1;
        }
        out
    }
}
