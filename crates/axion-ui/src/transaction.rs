//! Transactions: `withAnimation` and the implicit `.animation(_, value:)`.
//!
//! A change of an animatable property (see `effect.rs`) animates iff it happens in a transaction
//! that carries an animation; outside one it lands at once, exactly as in SwiftUI.
//!
//! - **Ambient**: `ui.with_animation(anim, |ui| { ... })` runs the closure with that transaction.
//!   Widgets that take part ([`Widget::animates`], or an implicit animation) and are added inside
//!   it remember it until the next layout; the effect setters (`set_opacity`, `set_scale_effect`,
//!   ...) use it at once.
//! - **Implicit**: `widget.animation(anim, value)`: when `value` differs from the one the node's
//!   state last saw, the node and the participants of its subtree animate with `anim`.
//!
//! The animations that run live in the node's [`Effects`] under its [`StateKey`], so a page that
//! is rebuilt in the middle of one retargets the running springs with their velocity.

use axion_motion::{Animated, Animation, Color as MColor, Rect as MRect, Transaction};

use super::*;
use crate::effect::{Effects, background_paint};
use crate::motion::{Anim, Prop};

impl Ui {
    /// The ambient transaction.
    pub fn transaction(&self) -> &Transaction {
        &self.transaction
    }

    /// Runs `f` with `tx` as the ambient transaction (`withTransaction`).
    pub fn with_transaction<R>(&mut self, tx: Transaction, f: impl FnOnce(&mut Ui) -> R) -> R {
        let outer = std::mem::replace(&mut self.transaction, tx);
        let out = f(self);
        self.transaction = outer;
        out
    }

    /// `withAnimation(animation) { f }`: changes made inside animate with `animation` (`None`
    /// lands them at once, like `withAnimation(nil)`). The animation is shaped per property by
    /// the motion policy (see [`Ui::resolve`]) when it is applied.
    pub fn with_animation<R>(
        &mut self,
        animation: impl Into<Option<Animation>>,
        f: impl FnOnce(&mut Ui) -> R,
    ) -> R {
        self.with_transaction(Transaction { animation: animation.into(), ..Transaction::default() }, f)
    }

    /// [`Ui::with_animation`] with a named animation (`motion.curves.*`).
    pub fn with_anim<R>(&mut self, token: Anim, f: impl FnOnce(&mut Ui) -> R) -> R {
        let animation = self.animation(token);
        self.with_animation(animation, f)
    }

    /// Runs `f` with animations disabled (`Transaction.disablesAnimations`).
    pub fn without_animation<R>(&mut self, f: impl FnOnce(&mut Ui) -> R) -> R {
        self.with_transaction(Transaction::disabled(), f)
    }

    /// A widget being added remembers the ambient transaction until the next layout applies it.
    pub(crate) fn stamp_transaction(&mut self, widget: &mut Widget) {
        if widget.participates() {
            self.fx_possible = true;
            if self.transaction.animation.is_some() || self.transaction.disables_animations {
                widget.tx = Some(self.transaction.clone());
            }
        }
    }

    /// `tx` with its animation shaped for `prop` by the policy.
    fn shaped(&self, tx: &Transaction, prop: Prop) -> Transaction {
        let animation = tx.animation.as_ref().and_then(|a| self.resolve(a, prop, tx));
        Transaction { animation, ..tx.clone() }
    }

    /// Moves `node`'s shown effect values towards the widget's declared ones under `tx`
    /// (creating the record, at rest, if the node has none yet).
    fn apply_effects(&mut self, node: NodeId, tx: &Transaction) {
        let Some(widget) = self.widget(node) else { return };
        let targets = (widget.opacity, widget.scale, widget.offset, widget.spin);
        let frame = widget.frame;
        let target_frame = MRect::new(frame.origin.x, frame.origin.y, frame.size.x, frame.size.y);
        let target_tint = background_paint(widget).map(|p| MColor::from_srgb(self.theme.color(p)));
        let hash = widget.implicit.as_ref().map(|(_, h)| *h);
        let fresh = Effects::new(widget);
        let (layout_tx, fade_tx) = (self.shaped(tx, Prop::Layout), self.shaped(tx, Prop::Opacity));
        let fx = self.state_entry(node).fx.get_or_insert(fresh);
        fx.opacity.set(targets.0, &fade_tx);
        fx.scale.set(targets.1, &layout_tx);
        fx.offset.set(targets.2, &layout_tx);
        fx.rotation.set(targets.3, &layout_tx);
        match (&mut fx.tint, target_tint) {
            (Some(shown), Some(target)) => shown.set(target, &fade_tx),
            (slot, target) => *slot = target.map(Animated::new),
        }
        match &mut fx.frame {
            Some(shown) => shown.set(target_frame, &layout_tx),
            None => fx.frame = Some(Animated::new(target_frame)),
        }
        fx.hash = hash;
    }

    /// After a layout: every participating node's shown values follow the targets the rebuilt tree
    /// declares, on the transaction the change happened in: the node's own implicit animation if
    /// its value changed, else the ambient transaction its widget was added in, else the implicit
    /// one of an ancestor that changed. Nodes seen for the first time start at their targets.
    pub(crate) fn sync_effects(&mut self) {
        if !self.fx_possible {
            return;
        }
        let mut jobs: Vec<(NodeId, Transaction)> = Vec::new();
        let mut stack = vec![(self.root, None::<Transaction>)];
        while let Some((node, inherited)) = stack.pop() {
            let Some(widget) = self.widget(node) else { continue };
            let mut pass = inherited.clone();
            if widget.participates() {
                let seen = self.fx(node).map(|f| f.hash);
                let own = match (&widget.implicit, seen) {
                    (Some((animation, hash)), Some(last)) if last != Some(*hash) => {
                        Some(Transaction::animated(animation.clone()))
                    }
                    _ => None,
                };
                if own.is_some() {
                    pass = own.clone();
                }
                let tx = own.or_else(|| widget.tx.clone()).or(inherited).unwrap_or_default();
                jobs.push((node, tx));
            }
            for child in self.child_ids(node) {
                stack.push((child, pass.clone()));
            }
        }
        let any = !jobs.is_empty();
        for (node, tx) in jobs {
            self.apply_effects(node, &tx);
            if let Some(widget) = self.widget_mut(node) {
                widget.tx = None;
            }
        }
        self.fx_possible = any || self.state.has_effects();
    }

    /// Edits a declared effect of `node` and animates the shown value to it on the ambient
    /// transaction. A node that does not take part yet starts to when there is an animation to
    /// follow (else the edit simply lands, as before).
    fn set_effect(&mut self, node: NodeId, edit: impl FnOnce(&mut Widget)) {
        let Some(widget) = self.widget(node) else { return };
        let animated = self.transaction.animation.is_some();
        if !widget.participates() && !animated {
            if let Some(widget) = self.widget_mut(node) {
                edit(widget);
            }
            return;
        }
        // The record starts at the values the widget had before this edit.
        if self.fx(node).is_none() {
            let fresh = Effects::new(widget);
            self.state_entry(node).fx = Some(fresh);
        }
        if let Some(widget) = self.widget_mut(node) {
            widget.animates = true;
            edit(widget);
        }
        self.fx_possible = true;
        let tx = self.transaction.clone();
        self.apply_effects(node, &tx);
    }

    /// Fades `node` and everything in it (0-1), animated if there is an ambient animation.
    pub fn set_opacity(&mut self, node: NodeId, opacity: f32) {
        self.set_effect(node, |w| w.opacity = opacity.clamp(0.0, 1.0));
    }

    /// Scales `node` and everything in it about its centre (SwiftUI `scaleEffect`).
    pub fn set_scale_effect(&mut self, node: NodeId, scale: f32) {
        self.set_effect(node, |w| w.scale = scale);
    }

    /// Moves `node` and everything in it by `offset` logical px (SwiftUI `offset`).
    pub fn set_offset_effect(&mut self, node: NodeId, offset: Vec2) {
        self.set_effect(node, |w| w.offset = offset);
    }

    /// Turns the positions of everything in `node` about its centre (SwiftUI `rotationEffect`).
    pub fn set_rotation_effect(&mut self, node: NodeId, degrees: f32) {
        self.set_effect(node, |w| w.spin = degrees);
    }

    /// The opacity, scale, offset and rotation `node` is drawn at right now (declared values for a
    /// node that does not take part).
    pub fn shown_effects(&self, node: NodeId) -> Option<(f32, f32, Vec2, f32)> {
        let widget = self.widget(node)?;
        Some(match self.fx(node).filter(|_| widget.participates()) {
            Some(f) => (f.opacity.value(), f.scale.value(), f.offset.value(), f.rotation.value()),
            None => (widget.opacity, widget.scale, widget.offset, widget.spin),
        })
    }
}
