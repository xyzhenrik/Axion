import Foundation

/// A JSON value from the settings schema (a key's default).
public indirect enum SchemaValue: Hashable, Sendable, Decodable {
    case bool(Bool)
    case int(Int64)
    case float(Double)
    case string(String)
    case list([SchemaValue])
    case map([String: SchemaValue])
    case null

    public init(from decoder: Decoder) throws {
        let container = try decoder.singleValueContainer()
        if container.decodeNil() {
            self = .null
        } else if let value = try? container.decode(Bool.self) {
            self = .bool(value)
        } else if let value = try? container.decode(Int64.self) {
            self = .int(value)
        } else if let value = try? container.decode(Double.self) {
            self = .float(value)
        } else if let value = try? container.decode(String.self) {
            self = .string(value)
        } else if let value = try? container.decode([SchemaValue].self) {
            self = .list(value)
        } else {
            self = .map(try container.decode([String: SchemaValue].self))
        }
    }

    public var boolValue: Bool? {
        if case .bool(let value) = self { return value }
        return nil
    }

    public var intValue: Int64? {
        switch self {
        case .int(let value): return value
        case .float(let value): return Int64(exactly: value.rounded())
        // A decoder that reads a 0/1 number as a boolean.
        case .bool(let value): return value ? 1 : 0
        default: return nil
        }
    }

    public var doubleValue: Double? {
        switch self {
        case .int(let value): return Double(value)
        case .float(let value): return value
        case .bool(let value): return value ? 1 : 0
        default: return nil
        }
    }

    public var stringValue: String? {
        if case .string(let value) = self { return value }
        return nil
    }

    /// A short text for values without their own control (lists, maps, unset keys).
    public var summary: String {
        switch self {
        case .bool(let value): return value ? "true" : "false"
        case .int(let value): return String(value)
        case .float(let value): return String(value)
        case .string(let value): return value
        case .list(let items): return items.map(\.summary).joined(separator: ", ")
        case .map(let entries): return entries.keys.sorted().joined(separator: ", ")
        case .null: return ""
        }
    }
}

/// The kind of value a key holds (`ValueKind` in `axion-config/src/export.rs`).
public enum SettingKind: String, Hashable, Sendable, Decodable {
    case bool, int, float, string, list, map, optional
}

/// One settings key.
public struct SettingEntry: Identifiable, Hashable, Sendable, Decodable {
    /// The dotted path in `config.toml` (`tabs.freeze_after_minutes`).
    public let key: String
    /// The first path segment.
    public let section: String
    public let kind: SettingKind
    public let defaultValue: SchemaValue
    /// The English label made from the key's last segment; run it through a `Localizer`.
    public let label: String

    enum CodingKeys: String, CodingKey {
        case key, section, kind, label
        case defaultValue = "default"
    }

    public var id: String { key }

    /// The middle of the path (`shields.lists.x` -> `lists`); empty for `section.name` keys.
    public var group: String {
        let parts = key.split(separator: ".")
        return parts.count > 2 ? parts[1...(parts.count - 2)].joined(separator: ".") : ""
    }
}

/// A box of rows in a settings pane (System Settings' grouped boxes).
public struct SettingGroup: Identifiable, Hashable, Sendable {
    /// The path below the section (`lists`); empty for the section's own keys.
    public let id: String
    public let title: String
    public let entries: [SettingEntry]
}

/// A settings category (a sidebar row).
public struct SettingSection: Identifiable, Hashable, Sendable {
    /// The first path segment (`tabs`).
    public let id: String
    /// The English title (`Search everything`).
    public let title: String
    public let groups: [SettingGroup]

    public var entryCount: Int { groups.reduce(0) { $0 + $1.entries.count } }
}

/// The settings schema exported by the core, grouped for display.
public struct SettingsSchema: Sendable {
    public let entries: [SettingEntry]
    public let sections: [SettingSection]

    /// Sections that are rendering tokens or internals of the Linux and Windows UI, not settings
    /// a macOS user changes; their keys stay in the schema but get no pane.
    public static let hiddenSections: Set<String> = [
        "colors", "controls", "glass", "internal", "keymap", "layout", "motion", "radii", "theme",
    ]

    public init(entries: [SettingEntry], hidden: Set<String> = SettingsSchema.hiddenSections) {
        self.entries = entries
        var order: [String] = []
        var bySection: [String: [SettingEntry]] = [:]
        for entry in entries where !hidden.contains(entry.section) {
            if bySection[entry.section] == nil { order.append(entry.section) }
            bySection[entry.section, default: []].append(entry)
        }
        sections = order.map { name in
            let rows = bySection[name] ?? []
            var groupOrder: [String] = []
            var byGroup: [String: [SettingEntry]] = [:]
            for row in rows {
                if byGroup[row.group] == nil { groupOrder.append(row.group) }
                byGroup[row.group, default: []].append(row)
            }
            // The section's own keys come first, then the nested tables.
            groupOrder.sort { ($0.isEmpty ? 0 : 1, $0) < ($1.isEmpty ? 0 : 1, $1) }
            let groups = groupOrder.map { group in
                SettingGroup(
                    id: group,
                    title: group.split(separator: ".").map { Self.humanize(String($0)) }
                        .joined(separator: " › "),
                    entries: byGroup[group] ?? [])
            }
            return SettingSection(id: name, title: Self.humanize(name), groups: groups)
        }
    }

    /// Decodes the JSON of `configSchemaJson()`.
    public init(json: String) throws {
        let entries = try JSONDecoder().decode([SettingEntry].self, from: Data(json.utf8))
        self.init(entries: entries)
    }

    /// The core's schema.
    public static func load() throws -> SettingsSchema {
        try SettingsSchema(json: AxionCore.configSchemaJSON())
    }

    public func entry(_ key: String) -> SettingEntry? {
        entries.first { $0.key == key }
    }

    /// `search_everything` becomes `Search everything` (as `humanize` in axion-config).
    public static func humanize(_ segment: String) -> String {
        let text = segment.replacingOccurrences(of: "_", with: " ")
        guard let first = text.first else { return text }
        return first.uppercased() + text.dropFirst()
    }
}
