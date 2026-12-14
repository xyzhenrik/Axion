import AxionFFI
import Foundation

/// One entry of a saved tab's back/forward list.
public struct SessionHistoryEntry: Hashable, Sendable {
    public var url: String
    public var title: String

    public init(url: String, title: String) {
        self.url = url
        self.title = title
    }
}

/// A saved tab, as the core's session tables hold it (the same rows the desktop browser
/// restores).
public struct SessionTabState: Hashable, Sendable {
    /// The page's address; empty for the start page.
    public var url: String
    public var title: String
    /// When it was last shown.
    public var lastViewed: Date
    /// The group it belongs to (`SessionGroupState.id` of its window); nil: outside every group.
    public var groupID: UInt32?
    public var isPinned: Bool
    /// The selected tab of its set (the tabs outside every group, or its group).
    public var isSelectedInSet: Bool
    /// Its back/forward list, oldest first; empty: only `url`.
    public var history: [SessionHistoryEntry]
    /// Index into `history` of the page shown.
    public var historyIndex: Int
    /// Private tabs are never written (the core drops them).
    public var isPrivate: Bool

    public init(
        url: String, title: String, lastViewed: Date = Date(), groupID: UInt32? = nil, isPinned: Bool = false,
        isSelectedInSet: Bool = false, history: [SessionHistoryEntry] = [], historyIndex: Int = 0,
        isPrivate: Bool = false
    ) {
        self.url = url
        self.title = title
        self.lastViewed = lastViewed
        self.groupID = groupID
        self.isPinned = isPinned
        self.isSelectedInSet = isSelectedInSet
        self.history = history
        self.historyIndex = historyIndex
        self.isPrivate = isPrivate
    }
}

/// A saved tab group.
public struct SessionGroupState: Hashable, Sendable {
    /// Unique within its window.
    public var id: UInt32
    public var name: String
    /// The colour's stable key (`blue`, `red`, `orange`, `yellow`, `green`, `purple`, `pink`,
    /// `grey`: the desktop's).
    public var color: String
    public var position: Int64
    /// The desktop's icon key and old fold flag: the Apple apps do not show them yet but write
    /// them back unchanged.
    public var icon: String
    public var isCollapsed: Bool

    public init(id: UInt32, name: String, color: String, position: Int64, icon: String = "", isCollapsed: Bool = false) {
        self.id = id
        self.name = name
        self.color = color
        self.position = position
        self.icon = icon
        self.isCollapsed = isCollapsed
    }
}

/// A saved window: its tabs (the tabs outside every group first, then each group's).
public struct SessionWindowState: Hashable, Sendable {
    public var tabs: [SessionTabState]
    /// Index into `tabs` of the selected tab.
    public var activeIndex: Int
    public var groups: [SessionGroupState]
    /// The tabs outside every group are folded in the sidebar.
    public var isUngroupedFolded: Bool

    public init(
        tabs: [SessionTabState], activeIndex: Int, groups: [SessionGroupState] = [], isUngroupedFolded: Bool = false
    ) {
        self.tabs = tabs
        self.activeIndex = activeIndex
        self.groups = groups
        self.isUngroupedFolded = isUngroupedFolded
    }
}

extension AxionProfile {
    /// Whether a launch reopens the last session's tabs (`tabs.restore_session`, unless
    /// `preferences.startup.open_pages` names pages to open instead: the desktop's rule).
    public var restoresSessionAtLaunch: Bool { profile.restoresSessionAtLaunch() }

    /// Whether every saved window comes back as a window of its own (`window.restore_windows`);
    /// off, the other windows' tabs come back in the first window.
    public var restoresWindows: Bool { profile.restoresWindows() }

    /// The saved session's windows, the first one first (empty for a fresh profile). Call it
    /// once at launch even when the tabs are not restored: until it was read, `saveSession`
    /// writes nothing (the desktop's guard). Throws when the session could not be read; saving
    /// then stays paused for this launch.
    public func loadSession() throws -> [SessionWindowState] {
        try core { try profile.loadSession() }.map(Self.windowState)
    }

    /// Replaces the saved session with these windows (private tabs are left out by the core).
    /// Returns false when nothing was written because the session was never read (the tabs went
    /// to a recovery file next to the database instead).
    @discardableResult
    public func saveSession(_ windows: [SessionWindowState]) throws -> Bool {
        let records = windows.map(Self.windowRecord)
        return try core { try profile.saveSession(windows: records) }
    }

    private static func windowState(_ record: SessionWindowRecord) -> SessionWindowState {
        SessionWindowState(
            tabs: record.tabs.map { tab in
                SessionTabState(
                    url: tab.url, title: tab.title, lastViewed: Date(timeIntervalSince1970: TimeInterval(tab.lastViewed)),
                    groupID: tab.groupId, isPinned: tab.pinned, isSelectedInSet: tab.selectedInSet,
                    history: tab.history.map { SessionHistoryEntry(url: $0.url, title: $0.title) },
                    historyIndex: Int(tab.historyIndex), isPrivate: tab.isPrivate)
            },
            activeIndex: Int(record.active),
            groups: record.groups.map {
                SessionGroupState(
                    id: $0.id, name: $0.name, color: $0.color, position: $0.position, icon: $0.icon,
                    isCollapsed: $0.collapsed)
            },
            isUngroupedFolded: record.ungroupedFolded)
    }

    private static func windowRecord(_ window: SessionWindowState) -> SessionWindowRecord {
        SessionWindowRecord(
            tabs: window.tabs.map { tab in
                SessionTabRecord(
                    url: tab.url, title: tab.title, lastViewed: Int64(tab.lastViewed.timeIntervalSince1970),
                    groupId: tab.groupID, pinned: tab.isPinned, selectedInSet: tab.isSelectedInSet,
                    history: tab.history.map { SessionEntryRecord(url: $0.url, title: $0.title) },
                    historyIndex: UInt32(clamping: max(0, tab.historyIndex)), isPrivate: tab.isPrivate)
            },
            active: UInt32(clamping: max(0, window.activeIndex)),
            groups: window.groups.map {
                SessionGroupRecord(
                    id: $0.id, name: $0.name, color: $0.color, collapsed: $0.isCollapsed, position: $0.position,
                    icon: $0.icon)
            },
            ungroupedFolded: window.isUngroupedFolded)
    }
}
