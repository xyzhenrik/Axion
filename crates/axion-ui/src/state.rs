//! Stable identity for animation and gesture state across tree rebuilds.
//!
//! Pages are rebuilt from scratch on a change, so a `NodeId` lives only as long as one build.
//! State that must outlive a rebuild (a springing knob, a swelling press, a scroll offset, any
//! running spring) is kept in the [`StateStore`], keyed by [`StateKey`]: the key of the node
//! (its explicit [`Widget::id`], or its position among the siblings that have none) within the
//! path of its parent. A rebuilt node with the same key finds the running state again.
//!
//! Entries whose node is gone and which no rebuilt node picked up again within a couple of
//! frames are dropped (see `Ui::animate`), so nothing leaks.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};

use super::*;
use crate::effect::Effects;
use crate::motion::{Anim, Prop};

/// How many `Ui::animate` calls an entry whose node disappeared waits for a rebuilt node to take
/// it over (a rebuild, its layout and its first paint all happen between two frames' animates).
const ORPHAN_GRACE: u8 = 2;

/// The identity of a node's state: stable across rebuilds as long as the node keeps its place
/// (or its explicit [`Widget::id`]) in an unchanged parent path.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct StateKey {
    /// The path of the parent (hash of its own key and scope, up to the root).
    pub scope: u64,
    /// The node within that scope: its explicit id, or its index among the siblings without one.
    pub key: u64,
}

/// Everything that lives on across rebuilds for one [`StateKey`].
#[derive(Default)]
pub(crate) struct NodeState {
    pub(crate) knob: Option<Knob>,
    pub(crate) press: Option<Press>,
    /// A scrolled container's offset (logical px).
    pub(crate) scroll: Vec2,
    /// Any further running animation of the widget, by name.
    pub(crate) springs: HashMap<&'static str, Animated<f32>>,
    /// The node's animated effects (scale, offset, rotation, opacity, tint, frame).
    pub(crate) fx: Option<Effects>,
    /// How far a glass sheet has turned into a solid card under a popup (0 glass, 1 solid).
    pub(crate) cover: Option<Animated<f32>>,
    /// The node that used this entry last.
    node: Cell<Option<NodeId>>,
    /// `Ui::animate` calls since `node` vanished.
    orphan: Cell<u8>,
}

impl NodeState {
    fn is_empty(&self) -> bool {
        self.knob.is_none()
            && self.press.is_none()
            && self.scroll == Vec2::ZERO
            && self.springs.is_empty()
            && self.fx.is_none()
            && self.cover.is_none()
    }
}

#[derive(Default)]
pub(crate) struct StateStore {
    entries: HashMap<StateKey, NodeState>,
    /// Key and path of every node asked for, until the tree's structure changes.
    keys: RefCell<HashMap<NodeId, (StateKey, u64)>>,
}

impl StateStore {
    /// The tree's structure (parents, order, ids) changed: keys are computed anew.
    pub(crate) fn invalidate(&self) {
        self.keys.borrow_mut().clear();
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Whether any node has an effect record.
    pub(crate) fn has_effects(&self) -> bool {
        self.entries.values().any(|e| e.fx.is_some())
    }

    /// Whether any press, knob, effect, cover or named spring is still moving or held.
    pub(crate) fn is_moving(&self) -> bool {
        self.entries.values().any(|e| {
            e.press.is_some()
                || e.knob.is_some()
                || e.springs.values().any(|a| !a.is_settled())
                || e.fx.as_ref().is_some_and(Effects::is_moving)
                || e.cover.as_ref().is_some_and(|c| !c.is_settled())
        })
    }

    /// The nodes that have a cover state.
    pub(crate) fn cover_nodes(&self) -> Vec<NodeId> {
        self.entries.values().filter(|e| e.cover.is_some()).filter_map(|e| e.node.get()).collect()
    }

    /// Whether a glass sheet is still turning into a solid card or back.
    pub(crate) fn covers_moving(&self) -> bool {
        self.entries.values().any(|e| e.cover.as_ref().is_some_and(|c| !c.is_settled()))
    }
}

fn hash_of(value: impl Hash) -> u64 {
    let mut h = DefaultHasher::new();
    value.hash(&mut h);
    h.finish()
}

impl Ui {
    /// The key of `node`'s state (`None` for the root and for removed nodes).
    pub fn state_key(&self, node: NodeId) -> Option<StateKey> {
        self.widget(node)?;
        self.key_and_path(node).map(|(key, _)| key)
    }

    fn key_and_path(&self, node: NodeId) -> Option<(StateKey, u64)> {
        if let Some(found) = self.state.keys.borrow().get(&node) {
            return Some(*found);
        }
        let parent = self.tree.parent(node)?;
        let scope = match self.key_and_path(parent) {
            Some((_, path)) => path,
            None => 0,
        };
        let widget = self.widget(node)?;
        let key = match widget.state_id {
            Some(id) => hash_of((1u8, id)),
            None => {
                let index = self
                    .child_ids(parent)
                    .filter(|&c| self.widget(c).is_some_and(|w| w.state_id.is_none()))
                    .position(|c| c == node)
                    .unwrap_or(0);
                hash_of((0u8, index, std::mem::discriminant(&widget.kind)))
            }
        };
        let state_key = StateKey { scope, key };
        let found = (state_key, hash_of((scope, key)));
        self.state.keys.borrow_mut().insert(node, found);
        Some(found)
    }

    /// Declares `node`'s identity (see [`Widget::id`]) after the fact.
    pub fn set_id(&mut self, node: NodeId, id: impl Hash) {
        if let Some(widget) = self.widget_mut(node) {
            widget.state_id = Some(hash_of(id));
            self.state.invalidate();
        }
    }

    pub(crate) fn entry_of(&self, node: NodeId) -> Option<&NodeState> {
        if self.state.is_empty() {
            return None;
        }
        let key = self.state_key(node)?;
        let entry = self.state.entries.get(&key)?;
        entry.node.set(Some(node));
        entry.orphan.set(0);
        Some(entry)
    }

    pub(crate) fn entry_of_mut(&mut self, node: NodeId) -> Option<&mut NodeState> {
        if self.state.is_empty() {
            return None;
        }
        let key = self.state_key(node)?;
        let entry = self.state.entries.get_mut(&key)?;
        entry.node.set(Some(node));
        entry.orphan.set(0);
        Some(entry)
    }

    /// `node`'s entry, created empty if there is none yet.
    pub(crate) fn state_entry(&mut self, node: NodeId) -> &mut NodeState {
        let key = self.state_key(node).unwrap_or(StateKey { scope: 0, key: hash_of(node) });
        let entry = self.state.entries.entry(key).or_default();
        entry.node.set(Some(node));
        entry.orphan.set(0);
        entry
    }

    /// Whether any state is kept for `node`'s key.
    pub fn has_state(&self, node: NodeId) -> bool {
        self.entry_of(node).is_some()
    }

    /// A running animation of `node` by name (see [`NodeState::springs`]).
    pub fn spring_value(&self, node: NodeId, name: &'static str) -> Option<f32> {
        self.entry_of(node)?.springs.get(name).map(|a| a.value())
    }

    /// The scroll offset kept for `node`.
    pub fn scroll_offset(&self, node: NodeId) -> Vec2 {
        self.entry_of(node).map_or(Vec2::ZERO, |e| e.scroll)
    }

    pub fn set_scroll_offset(&mut self, node: NodeId, offset: Vec2) {
        if offset == Vec2::ZERO && self.entry_of(node).is_none() {
            return;
        }
        self.state_entry(node).scroll = offset;
    }

    pub(crate) fn knob_get(&self, node: NodeId) -> Option<&Knob> {
        self.entry_of(node)?.knob.as_ref()
    }

    pub(crate) fn knob_get_mut(&mut self, node: NodeId) -> Option<&mut Knob> {
        self.entry_of_mut(node)?.knob.as_mut()
    }

    pub(crate) fn press_get(&self, node: NodeId) -> Option<&Press> {
        self.entry_of(node)?.press.as_ref()
    }

    pub(crate) fn press_get_mut(&mut self, node: NodeId) -> Option<&mut Press> {
        self.entry_of_mut(node)?.press.as_mut()
    }

    /// One frame of the state store: steps the knobs, presses, effects and covers, follows
    /// sliders, forgets what has settled and what lost its node.
    pub(crate) fn step_states(&mut self, dt: f32) {
        let hold = self.theme.config().motion.tap_hold.max(0.0);
        let out = self.tx(Anim::PressRelease, Prop::Feedback);
        let jelly = self.tx(Anim::Jelly, Prop::Feedback);
        let snap = self.theme.config().glass.reduce_motion;
        // A slider's knob is under the pointer while dragged; after a click on the track (or a
        // value set from outside) it springs to the value (snapping under Reduce Motion).
        let sliders: Vec<(StateKey, f32)> = self
            .state
            .entries
            .iter()
            .filter_map(|(key, e)| {
                let node = e.node.get().filter(|&n| self.widget(n).is_some())?;
                e.knob.as_ref()?;
                Some((*key, self.slider_value(node)?))
            })
            .collect();
        for (key, value) in sliders {
            if let Some(knob) = self.state.entries.get_mut(&key).and_then(|e| e.knob.as_mut()) {
                if knob.follow || snap {
                    knob.pos.snap(value);
                } else {
                    knob.go(value);
                }
            }
        }
        let tree = &self.tree;
        self.state.entries.retain(|_, entry| {
            if let Some(press) = &mut entry.press {
                press.held_for += dt;
                if press.releasing && press.held_for >= hold {
                    press.release(&out, &jelly);
                }
                let moving = [
                    press.scale.step(dt),
                    press.held.step(dt),
                    press.offset.step(dt),
                    press.distance.step(dt),
                ];
                let resting = press.scale.target() == 1.0
                    && press.held.target() == 0.0
                    && press.offset.target() == Vec2::ZERO
                    && press.distance.target() == 0.0;
                if resting && !moving.contains(&true) {
                    entry.press = None;
                }
            }
            if let Some(knob) = &mut entry.knob {
                knob.step(dt);
                if knob.is_settled() {
                    entry.knob = None;
                }
            }
            entry.springs.retain(|_, a| a.step(dt) || !a.is_settled());
            if let Some(fx) = &mut entry.fx {
                fx.step(dt);
                // The node no longer takes part (rebuilt as a plain widget): it is drawn at its
                // declared values again, so the record goes.
                let node = entry.node.get().and_then(|n| tree.get_node_context(n));
                if node.is_some_and(|w| !w.participates()) {
                    entry.fx = None;
                }
            }
            if let Some(cover) = &mut entry.cover {
                cover.step(dt);
                if cover.is_settled() && cover.target() <= 0.0 {
                    entry.cover = None;
                }
            }
            if entry.is_empty() {
                return false;
            }
            // Its node is gone: it gets a short grace for a rebuilt twin to pick it up.
            if !entry.node.get().is_some_and(|n| tree.get_node_context(n).is_some()) {
                let n = entry.orphan.get().saturating_add(1);
                entry.orphan.set(n);
                return n < ORPHAN_GRACE;
            }
            true
        });
    }

    /// After a rebuild: a control whose key matches a knob that is still moving takes it over; the
    /// knob now springs to the new value from where it was.
    pub(crate) fn rebind_knobs(&mut self) {
        let orphaned = self.state.entries.values().any(|e| {
            e.knob.is_some() && !e.node.get().is_some_and(|n| self.tree.get_node_context(n).is_some())
        });
        if !orphaned {
            return;
        }
        let mut stack = vec![self.root];
        while let Some(node) = stack.pop() {
            stack.extend(self.tree.children(node).unwrap_or_default());
            if self.knob_kind(node).is_none() {
                continue;
            }
            let Some(key) = self.state_key(node) else { continue };
            let rest = self.knob_rest(node);
            let tree = &self.tree;
            let Some(entry) = self.state.entries.get_mut(&key) else { continue };
            let Some(knob) = entry.knob.as_mut() else { continue };
            if entry.node.get().is_some_and(|n| n == node || tree.get_node_context(n).is_some()) {
                continue;
            }
            entry.node.set(Some(node));
            entry.orphan.set(0);
            if knob.is_held() {
                knob.release(rest);
            } else {
                knob.go(rest);
            }
        }
    }
}
