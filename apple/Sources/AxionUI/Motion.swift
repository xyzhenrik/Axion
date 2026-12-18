import SwiftUI

/// The Linux browser's motion tokens (`crates/axion-anim/src/motion.rs`) as SwiftUI animations.
/// A spring token is `(duration, bounce)`, which is exactly what `Animation.spring(duration:bounce:)`
/// takes, so the feel carries over. With Reduce Motion on, every token becomes a short fade
/// (the desktop's `reduce.crossfade`), and callers drop movement and scale.
public enum AxionMotion: Sendable, CaseIterable {
    /// Tab overview opening and closing (`Overview`).
    case overview
    /// A selection moving (the tab switch, `Selection`).
    case selection
    /// A sheet or menu appearing (`Sheet`).
    case sheet
    /// The address field growing while it is edited (`Layout`, a little quicker).
    case addressFocus
    /// The suggestion list appearing (`PopoverIn`).
    case popover
    /// A tab card or tab appearing and leaving (`Swap`).
    case swap
    /// Cards re-flowing after a close (`Reorder`).
    case reorder
    /// A tap's press and release (`BounceClick`).
    case bounce

    /// The token's duration and bounce, as in `axion-anim`.
    public var spec: (duration: Double, bounce: Double) {
        switch self {
        case .overview: (0.30, 0.03)
        case .selection: (0.35, 0.12)
        case .sheet: (0.40, 0.0)
        case .addressFocus: (0.30, 0.0)
        case .popover: (0.18, 0.0)
        case .swap: (0.32, 0.0)
        case .reorder: (0.28, 0.0)
        case .bounce: (0.26, 0.3)
        }
    }

    /// The length of the fade that replaces the spring under Reduce Motion.
    public static let reducedFade = 0.15

    /// The animation to use; pass `@Environment(\.accessibilityReduceMotion)` as `reduceMotion`.
    public func animation(reduceMotion: Bool) -> Animation {
        if reduceMotion { return .easeInOut(duration: Self.reducedFade) }
        return .spring(duration: spec.duration, bounce: spec.bounce)
    }
}

extension View {
    /// `animation(_:value:)` with a motion token that follows Reduce Motion.
    public func axionAnimation<V: Equatable>(_ motion: AxionMotion, value: V) -> some View {
        modifier(AxionAnimationModifier(motion: motion, value: value))
    }
}

extension View {
    /// A popover-like panel (the suggestion list) fades and grows a little from its top edge;
    /// with Reduce Motion only the fade stays. Pair with `axionAnimation(.popover, value:)` on
    /// the condition that shows it.
    public func axionPopoverTransition() -> some View {
        modifier(AxionPopoverTransition())
    }
}

private struct AxionPopoverTransition: ViewModifier {
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    func body(content: Content) -> some View {
        content.transition(
            reduceMotion ? .opacity : .opacity.combined(with: .scale(scale: 0.96, anchor: .top)))
    }
}

private struct AxionAnimationModifier<V: Equatable>: ViewModifier {
    let motion: AxionMotion
    let value: V
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    func body(content: Content) -> some View {
        content.animation(motion.animation(reduceMotion: reduceMotion), value: value)
    }
}
