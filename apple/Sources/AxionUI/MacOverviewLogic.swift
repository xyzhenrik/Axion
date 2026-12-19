import AxionKit
import CoreGraphics
import Foundation
import SwiftUI

// The Mac's tab overview as the desktop draws it (`crates/axion-app/src/browser/screens/overview.rs`,
// tokens `controls.overview` in `axion-config`): the values and the pure rules, so XCTest covers
// them. The views are `AxionMac/MacTabOverview`.

/// The grid's numbers (the desktop's `controls.overview` defaults) and their arithmetic.
public struct MacOverviewGrid: Equatable, Sendable {
    /// The grid's room at the area's sides (at least), and between cards.
    public let margin: CGFloat = 40
    public let columnGap: CGFloat = 22
    public let rowGap: CGFloat = 14
    public let maxColumns: Int = 4
    /// A card's width stays within these (the grid is centred).
    public let cardMinWidth: CGFloat = 220
    public let cardMaxWidth: CGFloat = 360
    public let cardRadius: CGFloat = 18
    /// The thumbnail's width / height never goes outside these (it follows the page's).
    public let minAspect: CGFloat = 1.0
    public let maxAspect: CGFloat = 2.2
    /// The caption under a card and the gap above it.
    public let titleHeight: CGFloat = 24
    public let titleGap: CGFloat = 8
    public let faviconSize: CGFloat = 16
    public let faviconGap: CGFloat = 6
    /// The close button in a card's top-right corner: a small dark translucent circle.
    public let closeSize: CGFloat = 24
    public let closeGlyph: CGFloat = 11
    public let closeInset: CGFloat = 8
    public let closeOpacity: Double = 0.55
    /// The site's icon on a card without a picture.
    public let placeholderIcon: CGFloat = 32
    /// The header row's height and the gap between its buttons.
    public let headerHeight: CGFloat = 56
    public let buttonGap: CGFloat = 10
    /// The row of the Search Tabs field.
    public let searchHeight: CGFloat = 44
    /// The space under the last row.
    public let bottomPadding: CGFloat = 24

    public init() {}

    /// The thumbnail's width / height for a page `size` large (clamped; 1.6 when unknown).
    public func aspect(page size: CGSize) -> CGFloat {
        guard size.width > 1, size.height > 1 else { return 1.6 }
        return min(max(size.width / size.height, minAspect), max(maxAspect, minAspect))
    }

    public func columns(width: CGFloat) -> Int {
        let available = max(width - 2 * margin, cardMinWidth)
        let fits = Int(((available + columnGap) / (cardMinWidth + columnGap)).rounded(.down))
        return min(max(fits, 1), max(maxColumns, 1))
    }

    public func cardWidth(width: CGFloat) -> CGFloat {
        let available = max(width - 2 * margin, cardMinWidth)
        let count = CGFloat(columns(width: width))
        let each = (available - columnGap * (count - 1)) / count
        return max(min(each, cardMaxWidth), 1).rounded(.down)
    }

    public func thumbHeight(width: CGFloat, aspect: CGFloat) -> CGFloat {
        (cardWidth(width: width) / max(aspect, 0.1)).rounded()
    }

    /// The room left and right of the (centred) grid.
    public func side(width: CGFloat) -> CGFloat {
        let count = CGFloat(columns(width: width))
        let gridWidth = cardWidth(width: width) * count + columnGap * (count - 1)
        return max((width - gridWidth) / 2, 0).rounded(.down)
    }

    /// `items` cut into rows of `columns(width:)`.
    public func rows<Item>(_ items: [Item], width: CGFloat) -> [[Item]] {
        let size = columns(width: width)
        guard !items.isEmpty else { return [] }
        return stride(from: 0, to: items.count, by: size).map { start in
            Array(items[start..<min(start + size, items.count)])
        }
    }
}

/// One tab as the search sees it.
public struct MacOverviewEntry: Equatable, Sendable {
    public let id: UUID
    public let set: TabSet
    public let title: String
    public let address: String

    public init(id: UUID, set: TabSet, title: String, address: String) {
        self.id = id
        self.set = set
        self.title = title
        self.address = address
    }
}

/// The matches of another tab set (shown while searching), under the set's name.
public struct MacOverviewSection: Equatable, Sendable {
    public let set: TabSet
    public let tabs: [UUID]

    public init(set: TabSet, tabs: [UUID]) {
        self.set = set
        self.tabs = tabs
    }
}

/// What the grid shows: the shown set's cards, then the other sets' matches. Ids only: the
/// views look the tabs up, so a frozen content costs nothing and cannot go stale.
public struct MacOverviewContent: Equatable, Sendable {
    public var shownSet: TabSet
    public var query: String
    public var cards: [UUID]
    public var sections: [MacOverviewSection]
    /// The tab the page zooms out of and into (set when the overview leaves).
    public var focus: UUID?
    /// Leaving into a new tab: the page grows out of the "+" button.
    public var fromPlus: Bool

    public init(
        shownSet: TabSet = .normal, query: String = "", cards: [UUID] = [], sections: [MacOverviewSection] = [],
        focus: UUID? = nil, fromPlus: Bool = false
    ) {
        self.shownSet = shownSet
        self.query = query
        self.cards = cards
        self.sections = sections
        self.focus = focus
        self.fromPlus = fromPlus
    }

    /// Nothing to show.
    public var isEmpty: Bool { cards.isEmpty && sections.isEmpty }
}

/// The search over the sets: the shown set's matches, and (while searching) the other sets'.
public enum MacOverviewSearch {
    /// `groups` are the tab groups in order with their names. A group's name counts as a match
    /// word for its tabs (as on the desktop). Private tabs are never listed under another
    /// set, and `hidesPrivate` (the lock covers them) drops them from the shown set too.
    public static func content(
        query: String, entries: [MacOverviewEntry], shownSet: TabSet, groups: [(id: UUID, name: String)],
        hidesPrivate: Bool
    ) -> MacOverviewContent {
        var names: [UUID: String] = [:]
        for group in groups where names[group.id] == nil { names[group.id] = group.name }
        func wanted(_ entry: MacOverviewEntry) -> Bool {
            var fields = [entry.title, entry.address]
            if case .group(let id) = entry.set, let name = names[id] { fields.append(name) }
            return ListFilter.matches(query, in: fields)
        }
        let hidden = hidesPrivate && shownSet == .privateTabs
        let shown = hidden ? [] : entries.filter { $0.set == shownSet && wanted($0) }
        var content = MacOverviewContent(shownSet: shownSet, query: query, cards: shown.map(\.id))
        guard ListFilter.isSearching(query), shownSet != .privateTabs else { return content }
        var others: [TabSet] = [.normal]
        for group in groups { others.append(.group(group.id)) }
        for set in others where set != shownSet {
            let ids = entries.filter { $0.set == set && wanted($0) }.map(\.id)
            if !ids.isEmpty { content.sections.append(MacOverviewSection(set: set, tabs: ids)) }
        }
        return content
    }
}

/// Open, leaving (frozen) or gone: the overview keeps showing what it showed while the page
/// grows back out of the chosen card, whatever the tabs do meanwhile (a new tab, a tab group
/// switched by a click on a match).
public struct MacOverviewPhase: Equatable, Sendable {
    /// The zoom's target: the grid (true) or the page.
    public private(set) var isOpen = false
    /// What was shown when it began to leave.
    public private(set) var frozen: MacOverviewContent?

    public init() {}

    /// Drawn at all (open, or zooming back into the page).
    public var isShown: Bool { isOpen || frozen != nil }

    public var isLeaving: Bool { frozen != nil }

    public mutating func open() {
        isOpen = true
        frozen = nil
    }

    /// Begins leaving: `content` (taken before the tabs changed) is frozen with the tab the
    /// page grows into. Only the first call counts.
    public mutating func leave(freezing content: MacOverviewContent, focus: UUID?, fromPlus: Bool) {
        guard isOpen else { return }
        isOpen = false
        var held = content
        held.focus = focus
        held.fromPlus = fromPlus
        frozen = held
    }

    /// The zoom is back in the page.
    public mutating func settled() {
        frozen = nil
    }

    /// What to draw: the frozen content while leaving, else the live one.
    public func displayed(live: MacOverviewContent) -> MacOverviewContent {
        frozen ?? live
    }
}

/// The page's picture drawn in a frame that morphs from the page's to the card's: one value
/// animates, the frame, corner radius and offset follow from it every frame (as the iPad's).
public struct OverviewHeroFrame: ViewModifier, Animatable {
    public var progress: CGFloat
    let from: CGRect
    let to: CGRect
    let cornerRadius: CGFloat

    public init(progress: CGFloat, from: CGRect, to: CGRect, cornerRadius: CGFloat) {
        self.progress = progress
        self.from = from
        self.to = to
        self.cornerRadius = cornerRadius
    }

    public var animatableData: CGFloat {
        get { progress }
        set { progress = newValue }
    }

    public func body(content: Content) -> some View {
        let rect = OverviewZoom.rect(from: from, to: to, progress: progress)
        let radius = cornerRadius * min(max(progress, 0), 1)
        content
            .frame(width: max(rect.width, 1), height: max(rect.height, 1), alignment: .topLeading)
            .clipShape(RoundedRectangle(cornerRadius: radius, style: .continuous))
            .offset(x: rect.minX, y: rect.minY)
    }
}
