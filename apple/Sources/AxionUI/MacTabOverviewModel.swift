import AxionKit
import Foundation

/// The Mac's tab overview: open, close and choose (the views are `AxionMac/MacTabOverview`, the
/// rules `MacOverviewLogic`). Leaving freezes what the grid showed (`overviewPhase`) before the
/// tabs change, so the page can grow back out of its card while the overview looks unchanged.
extension BrowserModel {
    /// Opens the Mac's tab overview, or closes it.
    public func toggleTabOverview() {
        if showsTabOverview {
            closeTabOverview()
        } else {
            openTabOverview()
        }
    }

    /// Opening makes the thumbnails on first use (the Mac window spends nothing on them before)
    /// and pictures the shown page now. Locked private tabs are never shown: the overview does
    /// not open over the lock screen.
    public func openTabOverview() {
        guard !showsTabOverview else { return }
        if shownSet == .privateTabs && privateLock.isCovering { return }
        capturesThumbnails = true
        prepareOverview()
        overviewQuery = ""
        overviewPhase.open()
        showsTabOverview = true
    }

    /// Leaves into the shown tab (Done, Escape, the toolbar button).
    public func closeTabOverview() {
        leaveOverview(fromPlus: false) {}
    }

    /// A card was clicked: show its tab and leave the overview (the page grows out of the card).
    public func chooseFromOverview(_ id: UUID) {
        leaveOverview(fromPlus: false) { select(id) }
    }

    /// New Tab in the overview: opens it in the shown set and leaves the overview (the new
    /// page grows out of the "+" button).
    public func newTabFromOverview() {
        leaveOverview(fromPlus: true) { newTab() }
    }

    /// What the grid shows now: the shown set's tabs matching the search, then the other
    /// sets' matches while searching.
    public var overviewContent: MacOverviewContent {
        let entries = tabs.map { tab in
            MacOverviewEntry(
                id: tab.id, set: tab.tabSet, title: tab.page.title, address: tab.page.url?.absoluteString ?? "")
        }
        let named = groups.map { (id: $0.id, name: $0.name) }
        return MacOverviewSearch.content(
            query: overviewQuery, entries: entries, shownSet: shownSet, groups: named,
            hidesPrivate: privateLock.isCovering)
    }

    /// What the overview draws: the frozen content while it leaves, else the live one.
    public var overviewDisplayed: MacOverviewContent {
        overviewPhase.displayed(live: overviewContent)
    }

    /// The zoom is back in the page: the overview is gone.
    public func overviewSettled() {
        overviewPhase.settled()
    }

    /// Freezes what the grid shows, makes the change (select a tab, add one), and leaves with
    /// the page growing into the then shown tab.
    private func leaveOverview(fromPlus: Bool, change: () -> Void) {
        guard showsTabOverview else { return }
        let frozen = overviewContent
        change()
        overviewPhase.leave(freezing: frozen, focus: selectedTabID, fromPlus: fromPlus)
        showsTabOverview = false
    }
}

/// The overview's Tabs | Private titles and the tab groups menu (pure, so XCTest covers them).
public enum OverviewTitles {
    /// "N Tabs" (or "1 Tab"), "Private", or the group's name; `t` translates a key.
    public static func title(
        of set: TabSet, normalCount: Int, groups: [TabGroup], t: (String) -> String
    ) -> String {
        switch set {
        case .normal:
            let format = normalCount == 1 ? t("{n} Tab") : t("{n} Tabs")
            return format.replacingOccurrences(of: "{n}", with: String(normalCount))
        case .privateTabs:
            return t("Private")
        case .group(let id):
            let name = groups.first { $0.id == id }?.name ?? ""
            return name.isEmpty ? t("Untitled Group") : name
        }
    }
}
