import Foundation

/// The toolbar's layout model: a port of `crates/axion-config/src/toolbar.rs` (`[toolbar]` in
/// `config.toml`), so the Mac toolbar means the same as the desktop's for the same file.
///
/// The toolbar has two zones around the address field, which is fixed (never an item): `left`
/// and `right`. A zone is a list of entries; an entry is one item (a standalone button) or a
/// pill (several items sharing one capsule). Spaces may repeat and never sit in a pill.
///
/// The edit mode works on `slots`: the whole toolbar as one sequence (left zone, then right
/// zone) in which every item knows whether it shares a pill with the one before it.

/// The zones' sides of the address field.
public enum ToolbarZone: String, Sendable, Equatable, CaseIterable {
    case left
    case right
}

/// One toolbar item. The raw value is the id in `config.toml`; the order of `allCases` is the
/// desktop's `ToolbarItem::ALL`.
public enum ToolbarItemID: String, Sendable, Equatable, Hashable, CaseIterable {
    case sidebar
    case tabGroups = "tab_groups"
    case back
    case forward
    case home
    case reload
    case shields
    case extensions
    case downloads
    case share
    case newTab = "new_tab"
    case tabOverview = "tab_overview"
    case reader
    case translate
    case zoomOut = "zoom_out"
    case zoomIn = "zoom_in"
    case addBookmark = "add_bookmark"
    case bookmarks
    case history
    case readingList = "reading_list"
    case playlist
    case print
    case screenshot
    case find
    case copyLink = "copy_link"
    case newWindow = "new_window"
    case privateWindow = "private_window"
    case pageMenu = "page_menu"
    case devtools
    case responsiveMode = "responsive_mode"
    case passwords
    case settings
    case fullscreen
    case mute
    case flexibleSpace = "flexible_space"
    case fixedSpace = "fixed_space"

    /// A flexible or fixed space: may repeat, never in a pill.
    public var isSpace: Bool { self == .flexibleSpace || self == .fixedSpace }
}

/// One entry of a zone: a standalone item or a pill of several.
public enum ToolbarEntry: Sendable, Equatable {
    case item(ToolbarItemID)
    case pill([ToolbarItemID])

    /// Its items, left to right.
    public var items: [ToolbarItemID] {
        switch self {
        case .item(let item): return [item]
        case .pill(let items): return items
        }
    }

    var isPill: Bool {
        if case .pill = self { return true }
        return false
    }
}

/// One place of the editor's sequence.
public struct ToolbarSlot: Sendable, Equatable {
    public var zone: ToolbarZone
    public var item: ToolbarItemID
    /// It shares a pill with the item before it (in the same zone).
    public var joined: Bool

    public init(zone: ToolbarZone, item: ToolbarItemID, joined: Bool) {
        self.zone = zone
        self.item = item
        self.joined = joined
    }
}

/// Where a dragged item lands. Indices count entries of a zone.
public enum ToolbarDropTarget: Sendable, Equatable {
    /// A standalone entry of its own before entry `index` (`index` = the zone's length: at its end).
    case between(zone: ToolbarZone, index: Int)
    /// Into entry `entry` (a pill, or a standalone button that becomes one) before its cell `at`.
    case into(zone: ToolbarZone, entry: Int, at: Int)
}

/// A place in the sequence: an item, or the address field between the zones.
private enum ToolbarPlace: Equatable {
    case item(ToolbarItemID, joined: Bool)
    case field
}

/// `[toolbar]`.
public struct ToolbarLayout: Sendable, Equatable {
    /// Left of the address field, from the window's edge.
    public var left: [ToolbarEntry]
    /// Right of the address field, towards the window's edge.
    public var right: [ToolbarEntry]
    /// The Downloads button shows also while there are no downloads.
    public var alwaysShowDownloads: Bool

    public init(left: [ToolbarEntry], right: [ToolbarEntry], alwaysShowDownloads: Bool = false) {
        self.left = left
        self.right = right
        self.alwaysShowDownloads = alwaysShowDownloads
    }

    /// The desktop's default toolbar (a test compares it with the core's).
    public static let standard = ToolbarLayout(
        left: [
            .pill([.sidebar, .tabGroups]),
            .pill([.back, .forward]),
            .item(.home),
            .item(.flexibleSpace),
            .item(.shields),
        ],
        right: [
            .item(.extensions),
            .pill([.downloads, .share, .newTab, .tabOverview]),
        ],
        alwaysShowDownloads: false)

    // MARK: JSON (the core's `toolbar_json`)

    /// Reads the core's JSON (`{"left": [...], "right": [...], "always_show_downloads": false}`;
    /// an entry is an id or a list of ids). Unknown ids, a second use of an item and entries of
    /// another shape are skipped, like the core does when it reads the file. A zone that is
    /// missing stays empty.
    public init(json: String) throws {
        guard let root = try JSONSerialization.jsonObject(with: Data(json.utf8)) as? [String: Any] else {
            throw CoreError(message: "toolbar layout is not an object")
        }
        var seen = Set<ToolbarItemID>()
        func zone(_ name: String) -> [ToolbarEntry] {
            var out: [ToolbarEntry] = []
            for raw in (root[name] as? [Any]) ?? [] {
                let ids: [String]
                let pill: Bool
                if let one = raw as? String {
                    ids = [one]
                    pill = false
                } else if let many = raw as? [String] {
                    ids = many
                    pill = many.count > 1
                } else {
                    continue
                }
                var items: [ToolbarItemID] = []
                for id in ids {
                    guard let item = ToolbarItemID(rawValue: id) else { continue }
                    if !item.isSpace && seen.contains(item) { continue }
                    seen.insert(item)
                    items.append(item)
                }
                Self.pushGroup(&out, items, pill: pill)
            }
            return out
        }
        left = zone("left")
        right = zone("right")
        alwaysShowDownloads = (root["always_show_downloads"] as? Bool) ?? false
    }

    /// The JSON the core reads (`set_toolbar_json`).
    public var json: String {
        func entries(_ list: [ToolbarEntry]) -> [Any] {
            list.map { entry -> Any in
                switch entry {
                case .item(let item): return item.rawValue
                case .pill(let items): return items.map(\.rawValue)
                }
            }
        }
        let root: [String: Any] = [
            "left": entries(left), "right": entries(right), "always_show_downloads": alwaysShowDownloads,
        ]
        guard let data = try? JSONSerialization.data(withJSONObject: root, options: [.sortedKeys]) else {
            return "{}"
        }
        return String(decoding: data, as: UTF8.self)
    }

    // MARK: Reading

    /// The entries of `zone`.
    public func entries(_ zone: ToolbarZone) -> [ToolbarEntry] {
        zone == .left ? left : right
    }

    private mutating func setEntries(_ zone: ToolbarZone, _ entries: [ToolbarEntry]) {
        if zone == .left { left = entries } else { right = entries }
    }

    /// Whether `item` is on the toolbar.
    public func contains(_ item: ToolbarItemID) -> Bool {
        (left + right).contains { $0.items.contains(item) }
    }

    /// The items that can be added: those not on the toolbar, and the spaces.
    public var available: [ToolbarItemID] {
        ToolbarItemID.allCases.filter { $0.isSpace || !contains($0) }
    }

    /// Every item, left to right (left zone first).
    public var slots: [ToolbarSlot] {
        var out: [ToolbarSlot] = []
        for zone in ToolbarZone.allCases {
            for entry in entries(zone) {
                for (index, item) in entry.items.enumerated() {
                    out.append(ToolbarSlot(zone: zone, item: item, joined: index > 0))
                }
            }
        }
        return out
    }

    /// Where slot `index` is: its zone, its entry in the zone and its cell in the entry.
    public func position(ofSlot index: Int) -> (zone: ToolbarZone, entry: Int, cell: Int)? {
        var counter = 0
        for zone in ToolbarZone.allCases {
            for (entryIndex, entry) in entries(zone).enumerated() {
                for cell in entry.items.indices {
                    if counter == index { return (zone, entryIndex, cell) }
                    counter += 1
                }
            }
        }
        return nil
    }

    // MARK: Editing

    /// Appends `items` as entries: a pill (`pill`) split at spaces, one-item pills standalone.
    static func pushGroup(_ out: inout [ToolbarEntry], _ items: [ToolbarItemID], pill: Bool) {
        if !pill {
            out.append(contentsOf: items.map { ToolbarEntry.item($0) })
            return
        }
        var run: [ToolbarItemID] = []
        for item in items {
            if item.isSpace {
                flush(&run, into: &out)
                out.append(.item(item))
            } else {
                run.append(item)
            }
        }
        flush(&run, into: &out)
    }

    private static func flush(_ run: inout [ToolbarItemID], into out: inout [ToolbarEntry]) {
        switch run.count {
        case 0: break
        case 1: out.append(.item(run[0]))
        default: out.append(.pill(run))
        }
        run = []
    }

    private var places: [ToolbarPlace] {
        var out: [ToolbarPlace] = []
        let all = slots
        for slot in all where slot.zone == .left {
            out.append(.item(slot.item, joined: slot.joined))
        }
        out.append(.field)
        for slot in all where slot.zone == .right {
            out.append(.item(slot.item, joined: slot.joined))
        }
        return out
    }

    private static func zone(from part: [ToolbarPlace]) -> [ToolbarEntry] {
        var out: [ToolbarEntry] = []
        var run: [ToolbarItemID] = []
        for place in part {
            guard case .item(let item, let joined) = place else { continue }
            let previousIsItem = run.last.map { !$0.isSpace } ?? false
            let joins = joined && !item.isSpace && previousIsItem
            if !joins && !run.isEmpty {
                pushGroup(&out, run, pill: true)
                run = []
            }
            run.append(item)
        }
        pushGroup(&out, run, pill: true)
        return out
    }

    /// Rebuilds the zones from the sequence (joins only where allowed).
    private mutating func setPlaces(_ places: [ToolbarPlace]) {
        let field = places.firstIndex(of: .field) ?? places.count
        left = Self.zone(from: Array(places[..<field]))
        right = field + 1 <= places.count ? Self.zone(from: Array(places[(field + 1)...])) : []
    }

    private mutating func setSlots(_ slots: [ToolbarSlot]) {
        var places: [ToolbarPlace] = []
        for slot in slots where slot.zone == .left { places.append(.item(slot.item, joined: slot.joined)) }
        places.append(.field)
        for slot in slots where slot.zone == .right { places.append(.item(slot.item, joined: slot.joined)) }
        setPlaces(places)
    }

    /// Moves slot `index` one place left (`up`) or right; past the field it changes zones. It
    /// takes the place's pill membership (moving inside a pill reorders the pill). Returns
    /// whether something moved.
    @discardableResult
    public mutating func moveSlot(_ index: Int, up: Bool) -> Bool {
        var places = self.places
        let all = slots
        guard index >= 0, index < all.count else { return false }
        let at = all[index].zone == .left ? index : index + 1
        let to = up ? at - 1 : at + 1
        guard to >= 0, to < places.count else { return false }
        guard case .item(let moved, let movedJoined) = places[at] else { return false }
        switch places[to] {
        case .field:
            places.swapAt(at, to)
            // Arriving next to the field: no pill with the field's other side.
            places[to] = .item(moved, joined: false)
        case .item(let other, let otherJoined):
            places[at] = .item(other, joined: movedJoined)
            places[to] = .item(moved, joined: otherJoined)
        }
        setPlaces(places)
        return true
    }

    /// Whether slot `index` can join or leave a pill: not a space, and with a neighbour (not a
    /// space) in its zone to share one with.
    public func canTogglePill(_ index: Int) -> Bool {
        let all = slots
        guard index >= 0, index < all.count else { return false }
        let slot = all[index]
        if slot.item.isSpace { return false }
        if slot.joined || (index + 1 < all.count && all[index + 1].joined) { return true }
        func ok(_ other: ToolbarSlot?) -> Bool {
            guard let other else { return false }
            return other.zone == slot.zone && !other.item.isSpace
        }
        return ok(index > 0 ? all[index - 1] : nil) || ok(index + 1 < all.count ? all[index + 1] : nil)
    }

    /// Slot `index` in a pill: makes it standalone (the pill splits around it). Standalone: it
    /// joins the pill (or item) before it, or, first in its zone, the one after it.
    @discardableResult
    public mutating func togglePill(_ index: Int) -> Bool {
        guard canTogglePill(index) else { return false }
        var all = slots
        let inPill = all[index].joined || (index + 1 < all.count && all[index + 1].joined)
        if inPill {
            all[index].joined = false
            if index + 1 < all.count { all[index + 1].joined = false }
        } else {
            let zone = all[index].zone
            let before = index > 0 && all[index - 1].zone == zone ? all[index - 1] : nil
            if let before, !before.item.isSpace {
                all[index].joined = true
            } else if index + 1 < all.count {
                all[index + 1].joined = true
            }
        }
        setSlots(all)
        return true
    }

    /// Removes slot `index`.
    public mutating func removeSlot(_ index: Int) {
        var all = slots
        guard index >= 0, index < all.count else { return }
        let removed = all.remove(at: index)
        // The next item stays in the pill only if the removed one was not its pill's first.
        if index < all.count, all[index].zone == removed.zone {
            all[index].joined = all[index].joined && removed.joined
        }
        setSlots(all)
    }

    /// Removes `item` wherever it is (the toolbar button's "Hide Button").
    public mutating func remove(_ item: ToolbarItemID) {
        if let index = slots.firstIndex(where: { $0.item == item }) {
            removeSlot(index)
        }
    }

    /// The toolbar without slot `index` (what the others look like while it is dragged: the
    /// indices of a drop target for `moveSlot(_:to:)` count in this one).
    public func without(slot index: Int) -> ToolbarLayout {
        var copy = self
        copy.removeSlot(index)
        return copy
    }

    private static func rebuild(_ items: [ToolbarItemID], pill: Bool) -> ToolbarEntry {
        pill && items.count > 1 ? .pill(items) : .item(items[0])
    }

    /// Puts `entry` at `target` (items already on the toolbar are left out; spaces never join a
    /// pill: dropped into one, they land beside it). Returns whether something was added.
    @discardableResult
    public mutating func insert(_ entry: ToolbarEntry, at target: ToolbarDropTarget) -> Bool {
        let items = entry.items.filter { $0.isSpace || !contains($0) }
        if items.isEmpty { return false }
        let pill = entry.isPill
        switch target {
        case .between(let zone, let index):
            var entries = self.entries(zone)
            var group: [ToolbarEntry] = []
            Self.pushGroup(&group, items, pill: pill)
            entries.insert(contentsOf: group, at: min(max(index, 0), entries.count))
            setEntries(zone, entries)
        case .into(let zone, let entryIndex, let at):
            var entries = self.entries(zone)
            guard entryIndex >= 0, entryIndex < entries.count else {
                return insert(Self.rebuild(items, pill: pill), at: .between(zone: zone, index: entries.count))
            }
            let old = entries[entryIndex]
            let joins = !items.contains(where: \.isSpace) && !old.items.contains(where: \.isSpace)
            if !joins {
                let index = at == 0 ? entryIndex : entryIndex + 1
                return insert(Self.rebuild(items, pill: pill), at: .between(zone: zone, index: index))
            }
            var cells = old.items
            cells.insert(contentsOf: items, at: min(max(at, 0), cells.count))
            entries[entryIndex] = .pill(cells)
            setEntries(zone, entries)
        }
        return true
    }

    /// Moves slot `index` to `target` (whose indices count in `without(slot:)`). Returns
    /// whether the toolbar changed.
    @discardableResult
    public mutating func moveSlot(_ index: Int, to target: ToolbarDropTarget) -> Bool {
        let all = slots
        guard index >= 0, index < all.count else { return false }
        var moved = without(slot: index)
        moved.insert(.item(all[index].item), at: target)
        if moved == self { return false }
        self = moved
        return true
    }

    /// Adds `entry` at the end of `zone` (items already on the toolbar are left out).
    public mutating func add(_ entry: ToolbarEntry, to zone: ToolbarZone) {
        insert(entry, at: .between(zone: zone, index: entries(zone).count))
    }

    /// The drop target that puts a dragged item right before slot `index` of this layout: inside
    /// its pill when it is in one (not its first cell: then before the pill), else as an entry of
    /// its own before it. `nil`: no such slot.
    public func dropTarget(beforeSlot index: Int) -> ToolbarDropTarget? {
        guard let place = position(ofSlot: index) else { return nil }
        if place.cell == 0 {
            return .between(zone: place.zone, index: place.entry)
        }
        return .into(zone: place.zone, entry: place.entry, at: place.cell)
    }

    /// The drop target at the end of `zone`.
    public func endTarget(of zone: ToolbarZone) -> ToolbarDropTarget {
        .between(zone: zone, index: entries(zone).count)
    }
}
