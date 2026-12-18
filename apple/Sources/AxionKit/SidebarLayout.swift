import Foundation

/// A row of the sidebar's Quick Access section. The raw value is the id in `sidebar.quick_access`.
public enum QuickAccessRow: String, CaseIterable, Sendable, Hashable {
    case bookmarks
    case readingList = "reading_list"
    case history
    case playlist
    case downloads
    case passwords
    case settings
}

/// Which Quick Access rows the sidebar shows, and in what order (`sidebar.quick_access` of
/// `config.toml`). The sidebar's edit mode changes it: rows are reordered, hidden and brought back.
/// Unknown ids and repeats in the file are dropped; a missing key means every row.
public struct SidebarLayout: Equatable, Sendable {
    public static let key = "sidebar.quick_access"
    public static let standard = SidebarLayout(shown: QuickAccessRow.allCases)

    /// The rows on the sidebar, top to bottom.
    public private(set) var shown: [QuickAccessRow]

    public init(shown: [QuickAccessRow]) {
        var seen = Set<QuickAccessRow>()
        self.shown = shown.filter { seen.insert($0).inserted }
    }

    /// From the settings' values; the key missing or mistyped gives every row.
    public init(values: [String: SchemaValue]) {
        guard case .list(let items)? = values[Self.key] else {
            self = .standard
            return
        }
        self.init(shown: items.compactMap { $0.stringValue.flatMap(QuickAccessRow.init(rawValue:)) })
    }

    /// The rows that are not on the sidebar, in their usual order.
    public var hidden: [QuickAccessRow] {
        QuickAccessRow.allCases.filter { !shown.contains($0) }
    }

    /// The value to save.
    public var value: SchemaValue {
        .list(shown.map { .string($0.rawValue) })
    }

    /// Takes a row off the sidebar.
    public mutating func remove(_ row: QuickAccessRow) {
        shown.removeAll { $0 == row }
    }

    /// Puts a row back, at the end.
    public mutating func add(_ row: QuickAccessRow) {
        if !shown.contains(row) { shown.append(row) }
    }

    /// Moves `row` to the place `target` has (the others make room); a row that is not shown, or
    /// the same row, changes nothing.
    public mutating func move(_ row: QuickAccessRow, to target: QuickAccessRow) {
        guard row != target, let from = shown.firstIndex(of: row), let to = shown.firstIndex(of: target) else {
            return
        }
        let moved = shown.remove(at: from)
        shown.insert(moved, at: to)
    }

    /// One place up (`delta` -1) or down (+1); the ends stay.
    public mutating func shift(_ row: QuickAccessRow, by delta: Int) {
        guard let from = shown.firstIndex(of: row) else { return }
        let to = from + delta
        guard shown.indices.contains(to) else { return }
        shown.swapAt(from, to)
    }
}
