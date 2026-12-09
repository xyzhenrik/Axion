# axion-ui

Retained widget tree, layout (taffy), text (glyphon), hit-testing and focus for Axion.

Planned direction (design only; see the local `docs/swiftui-layer.md`): animation, physics and
glass move to a SwiftUI-equivalent layer. A new leaf crate `axion-motion` (Spring, Animation,
`Animated<T>`, Transaction, gestures) replaces `axion-physics`; glass nodes are keyed and driven
into a persistent `axion_liquid::Scene`; transitions, matched geometry and `glassEffectID`-style
morphs live in this crate. Work packages WP0-WP8 are listed in that document.
