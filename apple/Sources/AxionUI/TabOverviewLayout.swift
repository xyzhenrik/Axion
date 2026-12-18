import CoreGraphics

/// The tab overview's grid as Safari draws it: on the iPad (regular width) landscape cards with
/// the page's own aspect ratio, on the iPhone (compact width) portrait cards; how many columns
/// fit; the card under its picture keeps a title row. Pure values, so XCTest covers them.
public struct TabOverviewLayout: Equatable, Sendable {
    public let isRegular: Bool

    public init(isRegular: Bool) {
        self.isRegular = isRegular
    }

    /// The margin around the grid.
    public var padding: CGFloat { isRegular ? 24 : 16 }
    /// The gap between cards, across and down.
    public var spacing: CGFloat { isRegular ? 24 : 14 }
    /// The narrowest a card gets before a column is dropped.
    public var minimumCardWidth: CGFloat { isRegular ? 280 : 150 }
    /// At least two columns, at most this many.
    public var maximumColumns: Int { isRegular ? 5 : 4 }
    /// The title row under a card's picture.
    public var titleHeight: CGFloat { 22 }
    /// The gap between a card's picture and its title.
    public var titleGap: CGFloat { 6 }
    /// The picture's corner radius (the zoom ends at it).
    public var cornerRadius: CGFloat { isRegular ? 12 : 14 }

    /// Columns for a grid `width` points wide.
    public func columns(width: CGFloat) -> Int {
        let usable = width - 2 * padding + spacing
        let fit = Int((usable / (minimumCardWidth + spacing)).rounded(.down))
        return min(max(fit, 2), maximumColumns)
    }

    /// A card's width in a grid `width` points wide.
    public func cardWidth(width: CGFloat) -> CGFloat {
        let count = CGFloat(columns(width: width))
        return max(0, (width - 2 * padding - (count - 1) * spacing) / count)
    }

    /// Height / width of a card's picture for a page shown `pageSize` large: the page's own
    /// aspect on the iPad, kept landscape; a portrait card on the iPhone (Safari). Unknown:
    /// a typical landscape page on the iPad, Safari's card on the iPhone.
    public func pictureAspect(pageSize: CGSize?) -> CGFloat {
        guard let pageSize, pageSize.width > 1, pageSize.height > 1 else { return isRegular ? 0.7 : 1.25 }
        let page = pageSize.height / pageSize.width
        return isRegular ? min(max(page, 0.5), 0.75) : min(max(page, 0.6), 1.25)
    }

    /// The picture's height for a card `cardWidth` wide.
    public func pictureHeight(cardWidth: CGFloat, pageSize: CGSize?) -> CGFloat {
        (cardWidth * pictureAspect(pageSize: pageSize)).rounded()
    }
}

/// The overview's zoom: where the picture is at `progress` (0: the page's rect, 1: the card's).
/// One frame from one value, so the picture never takes a second path (no scale on top of a
/// frame change) and never grows past either end.
public enum OverviewZoom {
    public static func rect(from page: CGRect, to card: CGRect, progress: CGFloat) -> CGRect {
        let p = min(max(progress, 0), 1)
        func mix(_ a: CGFloat, _ b: CGFloat) -> CGFloat { a + (b - a) * p }
        return CGRect(
            x: mix(page.minX, card.minX), y: mix(page.minY, card.minY),
            width: mix(page.width, card.width), height: mix(page.height, card.height))
    }

    /// The height of a picture `imageSize` large drawn `width` wide (its aspect kept): the zoom
    /// and the cards show the top of the page at the frame's width and crop what is below,
    /// never stretched, never scaled past the frame's width.
    public static func fittedHeight(imageSize: CGSize, width: CGFloat) -> CGFloat {
        guard imageSize.width > 0 else { return 0 }
        return width * imageSize.height / imageSize.width
    }

    /// Safari's timing (frame by frame from a recording): the zoom out of the page, the way
    /// back (a little quicker), and when the other cards and the titles join in.
    public static let openDuration = 0.28
    public static let closeDuration = 0.2
    public static let chromeFade = 0.1
    public static let cardsDelay = 0.1
    public static let titlesDelay = 0.18
    /// The other cards grow from this scale to 1 as they fade in.
    public static let cardsStartScale: CGFloat = 0.9
}

/// The Tabs | Private switch of the tab overview.
public enum OverviewSegment: Hashable, Sendable, CaseIterable {
    case tabs
    case privateTabs
}

/// Which set each segment shows, their order, and a horizontal swipe on the grid.
public enum OverviewSets {
    /// iPad: "Tabs | Private" ... as Safari on the iPad orders them left to right; iPhone:
    /// "Private | N Tabs".
    public static func order(isRegular: Bool) -> [OverviewSegment] {
        isRegular ? [.tabs, .privateTabs] : [.privateTabs, .tabs]
    }

    public static func segment(of set: TabSet) -> OverviewSegment {
        set == .privateTabs ? .privateTabs : .tabs
    }

    /// The set a segment shows: Tabs keeps a shown tab group.
    public static func set(for segment: OverviewSegment, current: TabSet) -> TabSet {
        switch segment {
        case .privateTabs: return .privateTabs
        case .tabs: return current == .privateTabs ? .normal : current
        }
    }

    /// Whether `to` lies after `from` in `order` (the new grid comes in from the trailing edge).
    public static func isForward(from: OverviewSegment, to: OverviewSegment, order: [OverviewSegment]) -> Bool {
        guard let a = order.firstIndex(of: from), let b = order.firstIndex(of: to) else { return true }
        return b > a
    }

    /// The segment a swipe on the grid goes to: to the left the next one in `order`, to the right
    /// the previous one; nil at the ends.
    public static func segment(after swipe: BarSwipe, from current: OverviewSegment, order: [OverviewSegment])
        -> OverviewSegment?
    {
        guard let index = order.firstIndex(of: current) else { return nil }
        let target = index + swipe.step
        return order.indices.contains(target) ? order[target] : nil
    }
}
