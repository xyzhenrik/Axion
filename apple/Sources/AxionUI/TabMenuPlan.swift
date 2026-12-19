import Foundation

/// Which rows a tab's context menu has (the pure rules; `TabMenuItems` draws them). The desktop's
/// tab menu (crates/axion-app/src/context_menu.rs) leaves out the rows that do not apply: so does
/// this one.
public struct TabMenuPlan: Equatable, Sendable {
    /// A group the tab can move into.
    public struct GroupChoice: Equatable, Identifiable, Sendable {
        public let id: UUID
        public let name: String
        public let color: TabGroupColor
        /// The tab is in it already.
        public let isCurrent: Bool
    }

    /// The tab has a page (not the start page): Reload and Duplicate apply.
    public var hasPage: Bool
    public var isMuted: Bool
    public var canPin: Bool
    public var isPinned: Bool
    /// The tab can go into a group (not private, not pinned).
    public var canGroup: Bool
    public var inGroup: Bool
    /// The groups it can move to (all, the current one marked).
    public var groups: [GroupChoice]
    /// The address of a web page (http or https): Copy Link, Share and Add to Reading List.
    public var link: URL?
    public var canAddToReadingList: Bool
    /// Other unpinned tabs in its set (Close Other Tabs).
    public var hasOthers: Bool
    /// Unpinned tabs to its right in its set (Close Tabs to the Right).
    public var hasRight: Bool

    /// The unpinned tabs of `id`'s set other than `id`.
    public static func others(of id: UUID, in tabs: [BrowserTab]) -> [UUID] {
        guard let tab = tabs.first(where: { $0.id == id }) else { return [] }
        return tabs.filter { $0.tabSet == tab.tabSet && $0.id != id && !$0.isPinned }.map(\.id)
    }

    /// The unpinned tabs of `id`'s set after it, in the tab bar's order.
    public static func right(of id: UUID, in tabs: [BrowserTab]) -> [UUID] {
        guard let index = tabs.firstIndex(where: { $0.id == id }) else { return [] }
        let set = tabs[index].tabSet
        return tabs[(index + 1)...].filter { $0.tabSet == set && !$0.isPinned }.map(\.id)
    }

    public static func make(tab: BrowserTab, tabs: [BrowserTab], groups: [TabGroup], hasProfile: Bool) -> TabMenuPlan {
        let url = tab.page.url
        let isWeb = url.map { ["http", "https"].contains($0.scheme?.lowercased() ?? "") } ?? false
        var inGroup = false
        if case .group = tab.tabSet { inGroup = true }
        let canGroup = tab.canPin && !tab.isPinned
        return TabMenuPlan(
            hasPage: url != nil && !tab.showsHome,
            isMuted: tab.page.isMuted,
            canPin: tab.canPin,
            isPinned: tab.isPinned,
            canGroup: canGroup,
            inGroup: inGroup,
            groups: canGroup
                ? groups.map {
                    GroupChoice(id: $0.id, name: $0.name, color: $0.color, isCurrent: tab.tabSet == .group($0.id))
                } : [],
            link: isWeb ? url : nil,
            canAddToReadingList: hasProfile && isWeb,
            hasOthers: !others(of: tab.id, in: tabs).isEmpty,
            hasRight: !right(of: tab.id, in: tabs).isEmpty)
    }
}

/// Which rows the address field's context menu has (the desktop's address menu: the current
/// tab's own rows; here the ones that concern an address).
public struct AddressMenuPlan: Equatable, Sendable {
    /// Paste and Go: the pasteboard holds text.
    public var canPaste: Bool
    /// Copy Address: the field shows a web address.
    public var link: URL?

    public static func make(pasteboardText: String?, pageURL: URL?) -> AddressMenuPlan {
        let text = pasteboardText?.trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
        return make(hasPasteboardText: !text.isEmpty, pageURL: pageURL)
    }

    /// The same without reading the pasteboard: on iOS reading it shows the system's "Allow
    /// Paste" prompt, so the menu only asks whether it holds text (`UIPasteboard.hasStrings`
    /// does not prompt) and the text is read when the user taps Paste and Go.
    public static func make(hasPasteboardText: Bool, pageURL: URL?) -> AddressMenuPlan {
        let isWeb = pageURL.map { ["http", "https"].contains($0.scheme?.lowercased() ?? "") } ?? false
        return AddressMenuPlan(canPaste: hasPasteboardText, link: isWeb ? pageURL : nil)
    }
}

/// The rows of the menu of a saved address (a bookmark, a history entry, a reading list item, a
/// playlist entry, a start page tile): Open, Open in New Tab, Open in Private Tab, Copy Link,
/// Share. Pure so the tests can state which of them apply.
public struct LinkMenuPlan: Equatable, Sendable {
    public var url: URL?
    /// "Open in Private Tab" is offered (web addresses only).
    public var canOpenPrivately: Bool

    public static func make(address: String) -> LinkMenuPlan {
        let url = URL(string: address)
        let isWeb = url.map { ["http", "https"].contains($0.scheme?.lowercased() ?? "") } ?? false
        return LinkMenuPlan(url: url, canOpenPrivately: isWeb)
    }
}
