import AxionKit
import Foundation

/// The Mac's tab overview: open, close and choose (the grid itself is `AxionMac/MacTabOverview`).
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
    /// and pictures the shown page now.
    public func openTabOverview() {
        guard !showsTabOverview else { return }
        capturesThumbnails = true
        prepareOverview()
        showsTabOverview = true
    }

    public func closeTabOverview() {
        showsTabOverview = false
    }

    /// A card was clicked: show its tab and leave the overview.
    public func chooseFromOverview(_ id: UUID) {
        select(id)
        closeTabOverview()
    }

    /// New Tab in the overview: opens it in the shown set and leaves the overview.
    public func newTabFromOverview() {
        newTab()
        closeTabOverview()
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
