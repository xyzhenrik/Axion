import Foundation

/// The toolbar's rendering plan and the editor's drag payload: pure, so they are tested without
/// a window (the layout model itself is `ToolbarLayout`).

/// One thing the toolbar draws: a capsule (or a standalone button) of items, or a space.
public struct ToolbarRenderEntry: Identifiable, Sendable, Equatable {
    /// Unique inside the zone for as long as the layout does not change.
    public let id: Int
    public let items: [ToolbarItemID]
    /// The slot (of `ToolbarLayout.slots`) of each item, for the edit mode's remove badges.
    public let slots: [Int]

    public var isSpace: Bool { items.count == 1 && items[0].isSpace }
    public var isFlexibleSpace: Bool { items == [.flexibleSpace] }

    /// The items with their slots, for `ForEach`.
    public var cells: [ToolbarRenderCell] {
        zip(items, slots).map { ToolbarRenderCell(slot: $0.1, item: $0.0) }
    }
}

/// One item of a `ToolbarRenderEntry` with its slot (its `id`: slots are unique).
public struct ToolbarRenderCell: Identifiable, Sendable, Equatable {
    public let slot: Int
    public let item: ToolbarItemID
    public var id: Int { slot }
}

extension ToolbarLayout {
    /// The entries of `zone` the Mac toolbar draws: items it cannot run are left out (they stay
    /// in the file), Downloads only while `showsDownloads` or `alwaysShowDownloads` (always
    /// while `editing`), and entries that end up empty are dropped.
    public func rendered(_ zone: ToolbarZone, showsDownloads: Bool, editing: Bool) -> [ToolbarRenderEntry] {
        var out: [ToolbarRenderEntry] = []
        var slot = zone == .left ? 0 : left.reduce(0) { $0 + $1.items.count }
        for (index, entry) in entries(zone).enumerated() {
            var items: [ToolbarItemID] = []
            var slots: [Int] = []
            for item in entry.items {
                defer { slot += 1 }
                guard item.isAvailableOnMac else { continue }
                if item == .downloads && !(editing || showsDownloads || alwaysShowDownloads) { continue }
                items.append(item)
                slots.append(slot)
            }
            if !items.isEmpty { out.append(ToolbarRenderEntry(id: index, items: items, slots: slots)) }
        }
        return out
    }
}

/// One entry of the editor's layout row: every item of the file, also the ones the Mac cannot run.
public struct ToolbarEditorEntry: Identifiable, Sendable, Equatable {
    public let id: Int
    public let zone: ToolbarZone
    public let isPill: Bool
    public let cells: [ToolbarRenderCell]
}

extension ToolbarLayout {
    /// The entries of `zone` for the editor's layout row, with the slot of each item.
    public func editorEntries(_ zone: ToolbarZone) -> [ToolbarEditorEntry] {
        var slot = zone == .left ? 0 : left.reduce(0) { $0 + $1.items.count }
        var out: [ToolbarEditorEntry] = []
        for (index, entry) in entries(zone).enumerated() {
            var cells: [ToolbarRenderCell] = []
            for item in entry.items {
                cells.append(ToolbarRenderCell(slot: slot, item: item))
                slot += 1
            }
            out.append(
                ToolbarEditorEntry(id: index, zone: zone, isPill: cells.count > 1, cells: cells))
        }
        return out
    }
}

/// What a drag in the toolbar editor carries, as the string the drag and drop APIs move.
public enum ToolbarDrag: Sendable, Equatable {
    /// Slot `index` of the toolbar.
    case slot(Int)
    /// A palette entry to add.
    case add(ToolbarEntry)

    private static let slotPrefix = "axion-toolbar-slot:"
    private static let addPrefix = "axion-toolbar-add:"

    public var text: String {
        switch self {
        case .slot(let index):
            return Self.slotPrefix + String(index)
        case .add(let entry):
            return Self.addPrefix + entry.items.map { $0.rawValue }.joined(separator: ",")
        }
    }

    public init?(text: String) {
        if text.hasPrefix(Self.slotPrefix) {
            guard let index = Int(text.dropFirst(Self.slotPrefix.count)) else { return nil }
            self = .slot(index)
            return
        }
        guard text.hasPrefix(Self.addPrefix) else { return nil }
        let ids = text.dropFirst(Self.addPrefix.count).split(separator: ",").map { String($0) }
        let items = ids.compactMap { ToolbarItemID(rawValue: $0) }
        guard !items.isEmpty, items.count == ids.count else { return nil }
        self = .add(items.count > 1 ? .pill(items) : .item(items[0]))
    }
}
