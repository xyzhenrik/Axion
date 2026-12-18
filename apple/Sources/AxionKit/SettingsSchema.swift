import Foundation

/// A settings value: a key's default from the schema, or its current value from `config.toml`.
public indirect enum SchemaValue: Hashable, Sendable, Codable {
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

    public func encode(to encoder: Encoder) throws {
        var container = encoder.singleValueContainer()
        switch self {
        case .bool(let value): try container.encode(value)
        case .int(let value): try container.encode(value)
        case .float(let value): try container.encode(value)
        case .string(let value): try container.encode(value)
        case .list(let value): try container.encode(value)
        case .map(let value): try container.encode(value)
        case .null: try container.encodeNil()
        }
    }

    /// Decodes one JSON value (also a bare `null`, number or string).
    public static func decodeJSON(_ json: String) throws -> SchemaValue {
        // Wrapped in an array so that top-level fragments decode on every Foundation version.
        let list = try JSONDecoder().decode([SchemaValue].self, from: Data("[\(json)]".utf8))
        return list.first ?? .null
    }

    /// The value as JSON text.
    public var jsonText: String {
        let data = (try? JSONEncoder().encode([self])) ?? Data("[null]".utf8)
        let text = String(decoding: data, as: UTF8.self)
        return String(text.dropFirst().dropLast())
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

    /// Whether two values are the same setting value: `1` and `1.0` are, and a number is compared
    /// with a boolean as 0/1 (a decoder may read a JSON 0 or 1 as a boolean).
    public func sameValue(as other: SchemaValue) -> Bool {
        switch (self, other) {
        case (.int, .float), (.float, .int), (.float, .float), (.bool, .int), (.int, .bool), (.bool, .float),
            (.float, .bool):
            guard let a = doubleValue, let b = other.doubleValue else { return false }
            return abs(a - b) < 1e-9
        default:
            return self == other
        }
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

/// One value a picker offers.
public struct SettingChoice: Hashable, Sendable, Decodable {
    public let value: SchemaValue
    /// English; run it through a `Localizer`.
    public let label: String

    public init(value: SchemaValue, label: String) {
        self.value = value
        self.label = label
    }
}

/// Where a picker gets more choices at run time: a list of tables in the user's settings, such
/// as the user's own search engines (`preferences.search_engines.custom`, each with a `name`
/// and a `url`) next to Axion's.
public struct ChoicesSource: Hashable, Sendable, Decodable {
    /// The key that holds the list.
    public let key: String
    /// The field of each table that names the choice.
    public let label: String
    /// The field of each table that is the value to set.
    public let value: String

    public init(key: String, label: String, value: String) {
        self.key = key
        self.label = label
        self.value = value
    }
}

/// The editor a list key needs (the core says which: `editor` in the schema).
public enum SettingEditor: String, Hashable, Sendable, Decodable {
    /// A list of text lines (sites, languages, words).
    case strings
    /// The user's own search engines next to the built-in ones.
    case searchEngines = "search-engines"
}

/// A slider's range.
public struct SettingRange: Hashable, Sendable, Decodable {
    public let min: Double
    public let max: Double
    public let step: Double
}

/// One settings key.
public struct SettingEntry: Identifiable, Hashable, Sendable, Decodable {
    /// The dotted path in `config.toml` (`tabs.freeze_after_minutes`).
    public let key: String
    /// The first path segment.
    public let section: String
    public let kind: SettingKind
    public let defaultValue: SchemaValue
    /// English label (a catalog key when `labeled`); run it through a `Localizer`.
    public let label: String
    /// Whether the label is a written name (a row of a Settings pane), not the key's name.
    public let labeled: Bool
    /// The pane (`SettingCategory.id`); empty: rendering tokens and internals, not shown.
    public let category: String
    /// The English title of the box the row sits in; empty: the pane's first box.
    public let group: String
    public let choices: [SettingChoice]
    /// More choices, read from a list in the user's settings (after `choices`).
    public let choicesFrom: ChoicesSource?
    public let range: SettingRange?
    /// The editor of a list key; nil: the kind decides the control.
    public let editor: SettingEditor?
    /// Only matters to the Linux and Windows app or the Chromium engine.
    public let desktopOnly: Bool
    /// Only matters to the iPhone and iPad apps (the Mac app leaves it out).
    public let mobileOnly: Bool
    /// Not used by the iPhone and iPad apps (the Mac app shows it).
    public let notOnMobile: Bool

    enum CodingKeys: String, CodingKey {
        case key, section, kind, label, labeled, category, group, choices, range, editor
        case defaultValue = "default"
        case choicesFrom = "choices_from"
        case desktopOnly = "desktop_only"
        case mobileOnly = "mobile_only"
        case notOnMobile = "not_on_mobile"
    }

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        key = try c.decode(String.self, forKey: .key)
        section = try c.decode(String.self, forKey: .section)
        kind = try c.decode(SettingKind.self, forKey: .kind)
        defaultValue = try c.decodeIfPresent(SchemaValue.self, forKey: .defaultValue) ?? .null
        label = try c.decode(String.self, forKey: .label)
        labeled = try c.decodeIfPresent(Bool.self, forKey: .labeled) ?? false
        category = try c.decodeIfPresent(String.self, forKey: .category) ?? ""
        group = try c.decodeIfPresent(String.self, forKey: .group) ?? ""
        choices = try c.decodeIfPresent([SettingChoice].self, forKey: .choices) ?? []
        choicesFrom = try c.decodeIfPresent(ChoicesSource.self, forKey: .choicesFrom)
        range = try c.decodeIfPresent(SettingRange.self, forKey: .range)
        // An editor this app does not know falls back to the kind's control, not to a schema error.
        editor = (try? c.decodeIfPresent(SettingEditor.self, forKey: .editor)) ?? nil
        desktopOnly = try c.decodeIfPresent(Bool.self, forKey: .desktopOnly) ?? false
        mobileOnly = try c.decodeIfPresent(Bool.self, forKey: .mobileOnly) ?? false
        notOnMobile = try c.decodeIfPresent(Bool.self, forKey: .notOnMobile) ?? false
    }

    public var id: String { key }
}

/// A Settings pane (a sidebar row), from `configCategoriesJson()`.
public struct SettingCategory: Identifiable, Hashable, Sendable, Decodable {
    /// Stable id (`start-page`).
    public let id: String
    /// English title; run it through a `Localizer`.
    public let title: String

    public init(id: String, title: String) {
        self.id = id
        self.title = title
    }
}

/// A box of rows in a settings pane (System Settings' grouped boxes).
public struct SettingGroup: Identifiable, Hashable, Sendable {
    /// The English title (empty: the pane's first box, no header).
    public let title: String
    public let entries: [SettingEntry]
    /// Keys without a written label (the "All keys" part of Advanced).
    public let isRaw: Bool

    public var id: String { (isRaw ? "raw:" : "") + title }
}

/// A settings pane with its boxes.
public struct SettingSection: Identifiable, Hashable, Sendable {
    public let category: SettingCategory
    /// The rows with written labels, by box in the order the core lists them.
    public let groups: [SettingGroup]
    /// Keys without a written label (only Advanced has them), by `config.toml` section.
    public let rawGroups: [SettingGroup]

    public var id: String { category.id }
    public var title: String { category.title }
    public var entryCount: Int { groups.reduce(0) { $0 + $1.entries.count } }
}

/// The settings schema exported by the core, grouped into panes for display.
public struct SettingsSchema: Sendable {
    public let entries: [SettingEntry]
    public let categories: [SettingCategory]
    public let sections: [SettingSection]

    /// Whether this build is the iPhone and iPad app (it also lists the `mobileOnly` keys).
    public static var runsOnMobile: Bool {
        #if os(iOS)
            true
        #else
            false
        #endif
    }

    /// `includeDesktopOnly`: also list keys that only the Linux and Windows app uses (the Apple
    /// apps leave them out). `mobile`: the iPhone and iPad app, which lists `mobileOnly` keys
    /// that the Mac app leaves out.
    public init(
        entries: [SettingEntry], categories: [SettingCategory], includeDesktopOnly: Bool = false,
        mobile: Bool = SettingsSchema.runsOnMobile
    ) {
        self.entries = entries
        self.categories = categories
        let shown = entries.filter {
            !$0.category.isEmpty && (includeDesktopOnly || !$0.desktopOnly) && (mobile || !$0.mobileOnly)
                && (!mobile || !$0.notOnMobile)
        }
        sections = categories.compactMap { category in
            let rows = shown.filter { $0.category == category.id }
            let groups = Self.group(rows.filter(\.labeled), raw: false)
            let rawGroups = Self.group(rows.filter { !$0.labeled }, raw: true)
            if groups.isEmpty && rawGroups.isEmpty { return nil }
            return SettingSection(category: category, groups: groups, rawGroups: rawGroups)
        }
    }

    /// Rows by box: the untitled box first, then the boxes in the order they first appear.
    private static func group(_ rows: [SettingEntry], raw: Bool) -> [SettingGroup] {
        var order: [String] = []
        var byGroup: [String: [SettingEntry]] = [:]
        for row in rows {
            if byGroup[row.group] == nil { order.append(row.group) }
            byGroup[row.group, default: []].append(row)
        }
        if let untitled = order.firstIndex(of: ""), untitled != 0 {
            order.remove(at: untitled)
            order.insert("", at: 0)
        }
        return order.map { SettingGroup(title: $0, entries: byGroup[$0] ?? [], isRaw: raw) }
    }

    /// Decodes the JSON of `configSchemaJson()` and `configCategoriesJson()`.
    public init(
        json: String, categoriesJSON: String, includeDesktopOnly: Bool = false,
        mobile: Bool = SettingsSchema.runsOnMobile
    ) throws {
        let entries = try JSONDecoder().decode([SettingEntry].self, from: Data(json.utf8))
        let categories = try JSONDecoder().decode([SettingCategory].self, from: Data(categoriesJSON.utf8))
        self.init(entries: entries, categories: categories, includeDesktopOnly: includeDesktopOnly, mobile: mobile)
    }

    /// The core's schema.
    public static func load() throws -> SettingsSchema {
        try SettingsSchema(json: AxionCore.configSchemaJSON(), categoriesJSON: AxionCore.configCategoriesJSON())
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
