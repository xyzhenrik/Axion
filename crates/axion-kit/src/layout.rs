//! Layout with taffy (flexbox). Each key keeps its taffy node across builds; a build only
//! touches taffy where a style, a text or the children changed, and layout is skipped entirely
//! when nothing did. Units are pt.

use axion_config::TextStyle;
use axion_glass::Rect;
use taffy::{AvailableSpace, NodeId as TaffyId, Size, TaffyTree, TraversePartialTree};

use crate::node::{Arena, Measure, NIL};
use crate::store::{StateStore, WidgetState};
use crate::theme::KitTheme;

/// Measures text for layout (pt). WP-B2 implements it with glyphon; until then
/// [`EstimateMeasure`] stands in.
pub trait TextMeasure {
    /// The size of `text` in `style`, wrapped at `max_width` when given.
    fn measure(&mut self, text: &str, style: TextStyle, emphasized: bool, max_width: Option<f32>)
    -> [f32; 2];
}

/// A rough measure without fonts: every character is `advance` × the font size wide.
#[derive(Clone, Copy, Debug)]
pub struct EstimateMeasure {
    /// Average advance as a share of the font size.
    pub advance: f32,
}

impl Default for EstimateMeasure {
    fn default() -> Self {
        // Inter's average advance for mixed-case text.
        Self { advance: 0.55 }
    }
}

impl TextMeasure for EstimateMeasure {
    fn measure(
        &mut self,
        text: &str,
        style: TextStyle,
        _emphasized: bool,
        max_width: Option<f32>,
    ) -> [f32; 2] {
        let width = text.chars().count() as f32 * style.size * self.advance;
        match max_width {
            Some(max) if max > 0.0 && width > max => [max, (width / max).ceil() * style.leading],
            _ => [width, style.leading],
        }
    }
}

/// What a taffy leaf points back to.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct LeafCtx {
    /// Arena index in the current build.
    node: u32,
    /// Hash of what is measured (text, style): a change marks the leaf dirty.
    hash: u64,
}

pub(crate) struct LayoutEngine {
    tree: TaffyTree<LeafCtx>,
    root: Option<TaffyId>,
    dirty: bool,
    viewport: [f32; 2],
    /// Arena index → taffy node, for this build.
    ids: Vec<TaffyId>,
    children: Vec<TaffyId>,
    /// Arena indices of floating nodes.
    floats: Vec<u32>,
    /// Scratch: each node's scroll shift while the absolute rects are computed.
    shifts: Vec<[f32; 2]>,
    pub(crate) computed: u64,
    /// The text sizes the leaves were measured with (see [`text_sizes`]).
    text: [f32; 4],
}

/// What text measures depend on besides its content and role: the text scale and the type
/// scale. A change measures every text leaf again (taffy keeps leaf sizes until then).
fn text_sizes(theme: &KitTheme) -> [f32; 4] {
    use crate::theme::TextRole;
    [
        theme.text_scale,
        theme.text_style(TextRole::Body).size,
        theme.text_style(TextRole::Title2).size,
        theme.text_style(TextRole::Chrome).size,
    ]
}

impl Default for LayoutEngine {
    fn default() -> Self {
        let mut tree = TaffyTree::new();
        tree.disable_rounding();
        Self {
            tree,
            root: None,
            dirty: true,
            viewport: [0.0, 0.0],
            ids: Vec::new(),
            children: Vec::new(),
            floats: Vec::new(),
            shifts: Vec::new(),
            computed: 0,
            text: [0.0; 4],
        }
    }
}

impl LayoutEngine {
    /// Drops a key's taffy node (the key left the build).
    pub fn remove(&mut self, id: TaffyId) {
        if self.tree.remove(id).is_ok() {
            self.dirty = true;
        }
    }

    /// Brings taffy in line with the build, lays out if anything changed and writes absolute
    /// rects into the arena and the store.
    pub fn run(
        &mut self,
        arena: &mut Arena,
        store: &mut StateStore,
        theme: &KitTheme,
        measure: &mut dyn TextMeasure,
        viewport: [f32; 2],
    ) {
        if arena.nodes.is_empty() {
            return;
        }
        if self.viewport != viewport {
            self.viewport = viewport;
            self.dirty = true;
        }
        // The root fills the window.
        arena.nodes[0].style.size = Size {
            width: taffy::Dimension::length(viewport[0]),
            height: taffy::Dimension::length(viewport[1]),
        };

        // A new text size: every text leaf is measured again.
        let text = text_sizes(theme);
        let remeasure = text != self.text;
        if remeasure {
            self.text = text;
            self.dirty = true;
        }

        // Nodes and styles (the arena is in build order: parents before children).
        self.ids.clear();
        self.floats.clear();
        for (index, node) in arena.nodes.iter().enumerate() {
            // Every built node has state already (the build touched it).
            let state = store.map.entry(node.key).or_insert_with(|| WidgetState::new(0));
            let ctx = match node.measure {
                Measure::None => None,
                Measure::Text { hash, .. } => Some(LeafCtx { node: index as u32, hash }),
            };
            let id = match state.taffy {
                Some(id) => {
                    if self.tree.style(id).is_ok_and(|s| *s != node.style) {
                        let _ = self.tree.set_style(id, node.style.clone());
                        self.dirty = true;
                    }
                    let old = self.tree.get_node_context_mut(id).map(|c| *c);
                    match (old, ctx) {
                        (Some(old), Some(new)) if old.hash == new.hash && !remeasure => {
                            // Same content, maybe another arena index: no relayout.
                            if let Some(c) = self.tree.get_node_context_mut(id) {
                                c.node = new.node;
                            }
                        }
                        (None, None) => {}
                        _ => {
                            let _ = self.tree.set_node_context(id, ctx);
                            self.dirty = true;
                        }
                    }
                    id
                }
                None => {
                    self.dirty = true;
                    let made = match ctx {
                        Some(ctx) => self.tree.new_leaf_with_context(node.style.clone(), ctx),
                        None => self.tree.new_leaf(node.style.clone()),
                    };
                    match made {
                        Ok(id) => {
                            state.taffy = Some(id);
                            id
                        }
                        Err(err) => {
                            tracing::warn!(%err, "taffy refused a node");
                            TaffyId::from(0u64)
                        }
                    }
                }
            };
            self.ids.push(id);
            if node.floating.is_some() && index != 0 {
                self.floats.push(index as u32);
            }
        }

        // Children.
        for index in 0..arena.nodes.len() {
            let id = self.ids[index];
            self.children.clear();
            for child in arena.children(index as u32) {
                if arena.node(child).floating.is_none() {
                    self.children.push(self.ids[child as usize]);
                }
            }
            let count = self.tree.child_count(id);
            let same = count == self.children.len()
                && self
                    .children
                    .iter()
                    .enumerate()
                    .all(|(i, c)| self.tree.child_at_index(id, i).ok() == Some(*c));
            if !same {
                let _ = self.tree.set_children(id, &self.children);
                self.dirty = true;
            }
        }

        let root = self.ids[0];
        if self.root != Some(root) {
            self.root = Some(root);
            self.dirty = true;
        }

        if self.dirty {
            self.dirty = false;
            self.computed += 1;
            let available = Size {
                width: AvailableSpace::Definite(viewport[0]),
                height: AvailableSpace::Definite(viewport[1]),
            };
            let nodes = &arena.nodes;
            let text = &arena.text;
            let mut measure_fn = |inputs: taffy::LayoutInput,
                                  _id: TaffyId,
                                  ctx: Option<&mut LeafCtx>,
                                  style: &taffy::Style| {
                let measured = ctx.and_then(|c| match nodes.get(c.node as usize).map(|n| n.measure) {
                    Some(Measure::Text { start, end, role, emphasized, .. }) => {
                        Some((text.get(start as usize..end as usize).unwrap_or(""), role, emphasized))
                    }
                    _ => None,
                });
                taffy::compute_leaf_layout(
                    inputs,
                    style,
                    |_, _| 0.0,
                    |known, avail| match measured {
                        Some((s, role, emphasized)) => {
                            let max = known.width.or(match avail.width {
                                AvailableSpace::Definite(w) => Some(w),
                                _ => None,
                            });
                            let [w, h] = measure.measure(s, theme.text_style(role), emphasized, max);
                            Size { width: known.width.unwrap_or(w), height: known.height.unwrap_or(h) }
                        }
                        None => Size::ZERO,
                    },
                )
            };
            if let Err(err) = self.tree.compute_layout_with_measure(root, available, &mut measure_fn) {
                tracing::warn!(%err, "layout failed");
            }
            for &f in &self.floats {
                let id = self.ids[f as usize];
                if let Err(err) = self.tree.compute_layout_with_measure(id, available, &mut measure_fn) {
                    tracing::warn!(%err, "layout of a floating node failed");
                }
            }
        }

        // Absolute rects (parents come first in the arena). `shifts`: how far the scroll views
        // above a node move it (a floating node starts afresh: it is placed in window pt).
        self.shifts.clear();
        for index in 0..arena.nodes.len() {
            let layout = self.tree.layout(self.ids[index]).copied().unwrap_or_default();
            let node = &arena.nodes[index];
            let origin = match (node.floating, node.parent) {
                (Some([x, y]), _) => [x, y],
                (None, NIL) => [0.0, 0.0],
                (None, parent) => {
                    let p = arena.nodes[parent as usize].rect;
                    [p.x + layout.location.x, p.y + layout.location.y]
                }
            };
            let rect = Rect::new(origin[0], origin[1], layout.size.width, layout.size.height);
            let shift = match (node.floating, node.parent) {
                (Some(_), _) | (None, NIL) => [0.0, 0.0],
                (None, parent) => {
                    let above = self.shifts[parent as usize];
                    let own = arena.nodes[parent as usize].content_offset;
                    [above[0] + own[0], above[1] + own[1]]
                }
            };
            arena.nodes[index].rect = rect;
            self.shifts.push(shift);
            if let Some(state) = store.map.get_mut(&arena.nodes[index].key) {
                state.rect = rect;
                state.shift = shift;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn estimate_wraps() {
        let style = TextStyle { size: 10.0, leading: 12.0, weight: 400, emphasized_weight: 600 };
        let mut m = EstimateMeasure::default();
        assert_eq!(m.measure("abcd", style, false, None), [22.0, 12.0]);
        assert_eq!(m.measure("abcdefghij", style, false, Some(20.0)), [20.0, 36.0]);
    }
}
