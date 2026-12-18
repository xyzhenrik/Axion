import AxionKit
import Foundation

/// Tab search and swipe switching: pure logic over `BrowserModel`, so XCTest covers it.
extension BrowserModel {
    /// The shown set's tabs whose title or address contains every word of `query` (case and
    /// diacritics ignored); an empty query keeps all of them, in order.
    public func visibleTabs(matching query: String) -> [BrowserTab] {
        Self.filter(visibleTabs, matching: query)
    }

    /// The matching rule on its own.
    public static func filter(_ tabs: [BrowserTab], matching query: String) -> [BrowserTab] {
        let words = query.split(whereSeparator: \.isWhitespace).map(String.init)
        guard !words.isEmpty else { return tabs }
        return tabs.filter { tab in
            let haystack = [tab.page.title, tab.page.url?.absoluteString ?? ""].joined(separator: "\n")
            return words.allSatisfy {
                haystack.range(of: $0, options: [.caseInsensitive, .diacriticInsensitive]) != nil
            }
        }
    }

    /// Selects the neighbour of the selected tab in the shown set (`step` is 1 for the next, -1
    /// for the previous). Unlike `selectNextTab` it does not wrap, as Safari's bar swipe.
    /// Returns whether a tab was switched to.
    @discardableResult
    public func selectNeighbourTab(step: Int) -> Bool {
        let shown = visibleTabs
        guard let index = shown.firstIndex(where: { $0.id == selectedTabID }) else { return false }
        let target = index + step
        guard shown.indices.contains(target) else { return false }
        select(shown[target].id)
        return true
    }
}

/// What a horizontal swipe on the iPhone's bottom bar means.
public enum BarSwipe: Equatable, Sendable {
    case previousTab
    case nextTab

    /// Decides from the drag's translation and predicted end: it must be mostly horizontal and
    /// either long enough or fast enough. Swiping to the right shows the previous tab (the page
    /// slides in from the left), to the left the next one.
    public static func decide(
        translation: CGSize, velocityX: CGFloat, minimumDistance: CGFloat = 60, minimumVelocity: CGFloat = 500
    ) -> BarSwipe? {
        guard abs(translation.width) > abs(translation.height) * 1.5 else { return nil }
        let far = abs(translation.width) >= minimumDistance
        let fast = abs(velocityX) >= minimumVelocity && abs(translation.width) >= 20
        guard far || fast else { return nil }
        return translation.width > 0 ? .previousTab : .nextTab
    }

    /// The tab step: -1 or 1.
    public var step: Int { self == .previousTab ? -1 : 1 }
}
