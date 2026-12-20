import CoreGraphics
import SwiftUI

/// Where the middle part of a row goes: centred in the row when there is room, else moved
/// aside just as far as its neighbours need, so the three parts never overlap (the iPad tab
/// overview's top bar: "..." | Tabs, Private | New Tab, search, Done).
public enum CentredRowPlacement {
    /// The width the trailing part may take: what the leading and middle parts and the two gaps
    /// leave of the row.
    public static func trailingRoom(width: CGFloat, leading: CGFloat, middle: CGFloat, gap: CGFloat) -> CGFloat {
        max(width - leading - middle - gap * 2, 0)
    }

    /// The middle part's left edge: centred, but at least `gap` after the leading part and
    /// `gap` before the trailing one (the leading side wins when the row is too narrow).
    public static func middleX(width: CGFloat, leading: CGFloat, middle: CGFloat, trailing: CGFloat, gap: CGFloat)
        -> CGFloat
    {
        let centred = (width - middle) / 2
        let low = leading + gap
        let high = width - trailing - gap - middle
        guard high >= low else { return low }
        return min(max(centred, low), high)
    }
}

/// A row of three views: the first at the leading edge, the last at the trailing edge (offered
/// only the room the others leave, so a flexible field in it shrinks instead of running into
/// the middle), the second centred between them (`CentredRowPlacement`).
public struct CentredRowLayout: Layout {
    let spacing: CGFloat

    public init(spacing: CGFloat) {
        self.spacing = spacing
    }

    public func sizeThatFits(proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) -> CGSize {
        let sizes = subviews.map { $0.sizeThatFits(.unspecified) }
        let height = sizes.map(\.height).max() ?? 0
        let natural = sizes.map(\.width).reduce(0, +) + spacing * CGFloat(max(subviews.count - 1, 0))
        guard let width = proposal.width, width.isFinite else { return CGSize(width: natural, height: height) }
        return CGSize(width: width, height: height)
    }

    public func placeSubviews(in bounds: CGRect, proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) {
        guard subviews.count == 3 else {
            // Not the three parts this layout is for: side by side.
            var x = bounds.minX
            for subview in subviews {
                let size = subview.sizeThatFits(.unspecified)
                subview.place(at: CGPoint(x: x, y: bounds.midY), anchor: .leading, proposal: ProposedViewSize(size))
                x += size.width + spacing
            }
            return
        }
        let leading = subviews[0].sizeThatFits(.unspecified)
        let middle = subviews[1].sizeThatFits(.unspecified)
        let room = CentredRowPlacement.trailingRoom(
            width: bounds.width, leading: leading.width, middle: middle.width, gap: spacing)
        let trailingProposal = ProposedViewSize(width: room, height: bounds.height)
        let trailing = subviews[2].sizeThatFits(trailingProposal)
        let trailingWidth = min(trailing.width, room)
        let middleX = CentredRowPlacement.middleX(
            width: bounds.width, leading: leading.width, middle: middle.width, trailing: trailingWidth, gap: spacing)
        subviews[0].place(
            at: CGPoint(x: bounds.minX, y: bounds.midY), anchor: .leading, proposal: ProposedViewSize(leading))
        subviews[1].place(
            at: CGPoint(x: bounds.minX + middleX, y: bounds.midY), anchor: .leading, proposal: ProposedViewSize(middle))
        subviews[2].place(
            at: CGPoint(x: bounds.maxX, y: bounds.midY), anchor: .trailing,
            proposal: ProposedViewSize(width: trailingWidth, height: trailing.height))
    }
}
