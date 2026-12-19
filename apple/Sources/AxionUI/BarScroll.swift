import AxionKit
import CoreGraphics
import Foundation

/// The settings of the iPhone bottom bar's scroll behaviour (`layout.phone_bar_*`); the defaults
/// are the schema's.
public struct BarScrollOptions: Equatable, Sendable {
    /// `layout.phone_bar_minimize_distance`: how far (pt) a page scrolls down before the bar shrinks.
    public var minimizeDistance: CGFloat = 24
    /// `layout.phone_bar_restore_distance`: how far (pt) it scrolls back up before the bar expands.
    public var restoreDistance: CGFloat = 16
    /// `layout.phone_bar_top_zone`: within this many points of the top the bar is always expanded.
    public var topZone: CGFloat = 44
    /// `layout.phone_surface_fade`: seconds the surface behind the bar takes to cross-fade to a
    /// new page colour.
    public var surfaceFade: Double = 0.25
    /// `layout.phone_surface_sample_ms` (here in seconds): the page's bottom edge colour is
    /// sampled at most this often while the page scrolls.
    public var surfaceSampleInterval: Double = 0.3

    public init() {}

    /// Reads the keys through `value`; a missing, mistyped or negative key keeps its default.
    public init(value: (String) -> SchemaValue?) {
        if let points = value("layout.phone_bar_minimize_distance")?.doubleValue, points >= 0 {
            minimizeDistance = CGFloat(points)
        }
        if let points = value("layout.phone_bar_restore_distance")?.doubleValue, points >= 0 {
            restoreDistance = CGFloat(points)
        }
        if let points = value("layout.phone_bar_top_zone")?.doubleValue, points >= 0 {
            topZone = CGFloat(points)
        }
        if let seconds = value("layout.phone_surface_fade")?.doubleValue, seconds >= 0 {
            surfaceFade = seconds
        }
        if let millis = value("layout.phone_surface_sample_ms")?.doubleValue, millis >= 0 {
            surfaceSampleInterval = millis / 1000
        }
    }
}

/// Decides when the bottom bar shrinks to its small capsule and when it expands again, from the
/// page's scroll offset alone (points from the top, already clamped to the scrollable range so a
/// rubber band at either end is not a direction). Safari's rule with hysteresis: shrink after
/// `minimizeDistance` of scrolling down, expand after `restoreDistance` of scrolling up, always
/// expanded near the top; a change of direction inside the distance changes nothing.
public struct BarScrollTracker: Equatable, Sendable {
    public private(set) var isMinimized = false
    /// The turning point of the current direction: the lowest offset since the bar last expanded,
    /// or the highest one since it shrank.
    private var anchor: CGFloat = 0
    private var lastOffset: CGFloat = 0

    public init() {}

    /// Feeds the next offset; true when `isMinimized` changed.
    @discardableResult
    public mutating func update(offset rawOffset: CGFloat, options: BarScrollOptions) -> Bool {
        let offset = max(rawOffset, 0)
        let before = isMinimized
        lastOffset = offset
        if offset <= options.topZone {
            isMinimized = false
            anchor = offset
        } else if isMinimized {
            if anchor - offset > options.restoreDistance {
                isMinimized = false
                anchor = offset
            } else {
                anchor = max(anchor, offset)
            }
        } else {
            if offset - anchor > options.minimizeDistance {
                isMinimized = true
                anchor = offset
            } else {
                anchor = min(anchor, offset)
            }
        }
        return isMinimized != before
    }

    /// The page's area changed size and its offset moved by itself (the bar shrank, the viewport
    /// grew): the next direction counts from `offset`, the state stays.
    public mutating func rebase(offset: CGFloat) {
        anchor = max(offset, 0)
        lastOffset = anchor
    }

    /// The bar was expanded from outside (a tap on the capsule, the field being edited): the next
    /// direction counts from where the page is now.
    public mutating func expand() {
        isMinimized = false
        anchor = lastOffset
    }

    /// A new page or tab: expanded, counting from the top.
    public mutating func reset() {
        isMinimized = false
        anchor = 0
        lastOffset = 0
    }
}
