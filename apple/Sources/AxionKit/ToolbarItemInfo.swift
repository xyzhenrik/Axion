import Foundation

/// The groups of the toolbar editor's palette, in its order (the desktop's `toolbar_items::Group`).
public enum ToolbarPaletteGroup: CaseIterable, Sendable, Equatable {
    case navigation
    case tabs
    case page
    case library
    case tools
    case spaces

    /// Its heading (English; translate it with `t`).
    public var title: String {
        switch self {
        case .navigation: return "Navigation"
        case .tabs: return "Tabs & Windows"
        case .page: return "This Page"
        case .library: return "Library"
        case .tools: return "Tools"
        case .spaces: return "Spaces"
        }
    }
}

/// What the editor needs to draw an item: its SF Symbol, name, a short description and group.
/// The English texts are the desktop's, so `t(...)` finds the same translations.
public struct ToolbarItemInfo: Sendable, Equatable {
    public let symbol: String
    public let label: String
    public let description: String
    public let group: ToolbarPaletteGroup
}

extension ToolbarItemID {
    /// Whether the Mac toolbar can show and run this item. The others stay in the layout (the
    /// file is shared with the desktop) and are drawn dimmed in the editor.
    public var isAvailableOnMac: Bool {
        switch self {
        // Left: extensions (WebKit has no extension host for these), the tab grid, translation and
        // responsive design mode (docs-parity.md has a work package for each).
        case .extensions, .tabOverview, .translate, .responsiveMode:
            return false
        default:
            return true
        }
    }

    public var info: ToolbarItemInfo {
        let (symbol, label, description, group) = Self.table(self)
        return ToolbarItemInfo(symbol: symbol, label: label, description: description, group: group)
    }

    private static func table(_ item: ToolbarItemID) -> (String, String, String, ToolbarPaletteGroup) {
        switch item {
        case .sidebar: return ("sidebar.leading", "Sidebar", "Shows or hides the sidebar.", .navigation)
        case .tabGroups:
            return ("square.on.square", "Tab Groups", "The shown tab group, or a menu to make one.", .tabs)
        case .back: return ("chevron.backward", "Back", "The previous page.", .navigation)
        case .forward: return ("chevron.forward", "Forward", "The next page.", .navigation)
        case .home: return ("house", "Home", "Opens your homepage.", .navigation)
        case .reload:
            return ("arrow.clockwise", "Reload", "Reloads the page; stops it while it loads.", .navigation)
        case .shields:
            return (
                "shield.lefthalf.filled", "Shields",
                "What was blocked on this site, and the site's protection.", .page
            )
        case .extensions: return ("puzzlepiece.extension", "Extensions", "Your extensions.", .tools)
        case .downloads:
            return ("arrow.down.circle", "Downloads", "Your downloads, while there are any.", .library)
        case .share: return ("square.and.arrow.up", "Share", "Shares the page's address.", .page)
        case .newTab: return ("plus", "New Tab", "Opens a new tab.", .tabs)
        case .tabOverview:
            return ("square.grid.2x2", "Tab Overview", "All tabs of the window at a glance.", .tabs)
        case .reader: return ("doc.text", "Reader", "Shows the article without clutter.", .page)
        case .translate:
            return ("translate", "Translate", "Translates the page on this device.", .page)
        case .zoomOut: return ("minus.magnifyingglass", "Zoom Out", "Makes the page smaller.", .page)
        case .zoomIn: return ("plus.magnifyingglass", "Zoom In", "Makes the page larger.", .page)
        case .addBookmark: return ("book", "Add Bookmark", "Bookmarks the page.", .library)
        case .bookmarks: return ("books.vertical", "Bookmarks", "Shows your bookmarks.", .library)
        case .history:
            return ("clock.arrow.circlepath", "History", "Shows the pages you visited.", .library)
        case .readingList: return ("eyeglasses", "Reading List", "Pages saved to read later.", .library)
        case .playlist:
            return ("play.square.stack", "Playlist", "Videos and audio saved to play later.", .library)
        case .print: return ("printer", "Print", "Prints the page or saves it as PDF.", .page)
        case .screenshot: return ("camera.viewfinder", "Screenshot", "Takes a picture of the page.", .tools)
        case .find: return ("magnifyingglass", "Find on Page", "Searches the page's text.", .page)
        case .copyLink: return ("link", "Copy Link", "Copies the page's address.", .page)
        case .newWindow: return ("macwindow.badge.plus", "New Window", "Opens a new window.", .tabs)
        case .privateWindow:
            return ("hand.raised", "New Private Window", "A window that leaves no history.", .tabs)
        case .pageMenu:
            return ("ellipsis.circle", "Page Menu", "Reader, zoom, translation and more.", .page)
        case .devtools:
            return (
                "chevron.left.forwardslash.chevron.right", "Developer Tools",
                "Inspects the page's code and network.", .tools
            )
        case .responsiveMode:
            return (
                "iphone", "Responsive Design Mode",
                "Shows the page at the size of a phone, tablet or desktop.", .tools
            )
        case .passwords: return ("key", "Passwords", "Your saved passwords.", .library)
        case .settings: return ("gearshape", "Settings", "Opens Settings.", .tools)
        case .fullscreen:
            return (
                "arrow.up.left.and.arrow.down.right", "Full Screen",
                "Fills the screen with the window.", .tools
            )
        case .mute: return ("speaker.slash", "Mute Tab", "Silences or unmutes the shown tab.", .page)
        case .flexibleSpace:
            return (
                "arrow.left.and.right", "Flexible Space", "Takes the free room, pushing items apart.",
                .spaces
            )
        case .fixedSpace: return ("square.dashed", "Space", "A gap one button wide.", .spaces)
        }
    }
}

/// One choice of the palette: an item, or a pill of items added together.
public struct ToolbarChoice: Sendable, Equatable {
    public let entry: ToolbarEntry
    public let symbol: String
    public let label: String
    public let description: String
    public let group: ToolbarPaletteGroup

    /// What the palette offers for `layout`: every item that is not on the toolbar and that the
    /// Mac can run (spaces always), and Back/Forward as a pair while both are missing, grouped
    /// in `ToolbarPaletteGroup.allCases` order.
    public static func choices(for layout: ToolbarLayout) -> [ToolbarChoice] {
        let free = layout.available.filter(\.isAvailableOnMac)
        var all: [ToolbarChoice] = []
        if free.contains(.back) && free.contains(.forward) {
            all.append(
                ToolbarChoice(
                    entry: .pill([.back, .forward]), symbol: "chevron.backward", label: "Back/Forward",
                    description: "Back and Forward in one capsule.", group: .navigation))
        }
        for item in free {
            let info = item.info
            all.append(
                ToolbarChoice(
                    entry: .item(item), symbol: info.symbol, label: info.label,
                    description: info.description, group: info.group))
        }
        // A stable sort: the order inside a group stays the item order.
        let order = ToolbarPaletteGroup.allCases
        let ranked = all.enumerated().sorted { a, b in
            let ia = order.firstIndex(of: a.element.group) ?? 0
            let ib = order.firstIndex(of: b.element.group) ?? 0
            return ia == ib ? a.offset < b.offset : ia < ib
        }
        return ranked.map { $0.element }
    }
}
