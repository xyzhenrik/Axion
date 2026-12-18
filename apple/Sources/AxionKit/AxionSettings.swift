import AxionFFI
import Foundation

/// An account's `config.toml`, read and written through the core (`axion-config`): the same
/// file, keys, validation and merge as the desktop browser. Wraps the core's `Settings`.
///
/// Changes are made in memory with `set` / `reset` and written with `save`, which merges them
/// key by key onto what the file holds then, so another writer's changes are kept.
public final class AxionSettings: @unchecked Sendable {
    private let settings: AxionFFI.Settings
    public let configDirectory: URL

    /// Reads `configDirectory/config.toml` (missing: the defaults). Throws `CoreError` when the
    /// file is not valid or has keys Axion does not know (the message lists them).
    public init(configDirectory: URL) throws {
        try FileManager.default.createDirectory(at: configDirectory, withIntermediateDirectories: true)
        self.configDirectory = configDirectory
        settings = try core { try AxionFFI.Settings.open(configDir: configDirectory.path) }
    }

    /// The current value of `key`.
    public func value(_ key: String) throws -> SchemaValue {
        try Self.schemaValue(core { try settings.get(key: key) })
    }

    /// Every key with its current value.
    public func values() -> [String: SchemaValue] {
        var out: [String: SchemaValue] = [:]
        for pair in settings.values() {
            out[pair.key] = (try? Self.schemaValue(pair.value)) ?? .null
        }
        return out
    }

    /// Sets `key` in memory. Throws when the core refuses the value (wrong type, unknown name).
    public func set(_ key: String, _ value: SchemaValue) throws {
        try core { try settings.set(key: key, value: Self.settingValue(value)) }
    }

    /// The `[toolbar]` layout (not a flat key, so it has its own accessors).
    public func toolbarLayout() throws -> ToolbarLayout {
        try ToolbarLayout(json: core { try settings.toolbarJson() })
    }

    /// The desktop's default toolbar, as the core has it (what "Reset to Default" restores).
    public func defaultToolbarLayout() throws -> ToolbarLayout {
        try ToolbarLayout(json: core { try settings.defaultToolbarJson() })
    }

    /// Sets the `[toolbar]` layout in memory (`save` writes it).
    public func setToolbarLayout(_ layout: ToolbarLayout) throws {
        try core { try settings.setToolbarJson(json: layout.json) }
    }

    /// Puts `key` back to its default (in memory).
    public func reset(_ key: String) throws {
        try core { try settings.reset(key: key) }
    }

    public func isDefault(_ key: String) -> Bool {
        settings.isDefault(key: key)
    }

    public var hasChanges: Bool { settings.hasChanges() }

    /// Writes the changes to `config.toml` (atomically, merged onto the file's current content).
    public func save() throws {
        try core { try settings.save() }
    }

    /// Reads the file again (keeps unsaved changes on top); true when a value changed.
    @discardableResult
    public func reload() throws -> Bool {
        try core { try settings.reload() }
    }

    /// Settings the file had that no longer exist (dropped when it was read).
    public var removedKeys: [String] { settings.loadIssues().removed }

    /// Unknown keys of the token sections (dropped when the file was read).
    public var ignoredKeys: [String] { settings.loadIssues().ignored }

    /// The app's keyboard shortcuts with this file's `[keymap]`.
    public func shortcuts() -> [Shortcut] {
        settings.shortcuts().map(Shortcut.init(record:))
    }

    static func schemaValue(_ value: SettingValue) throws -> SchemaValue {
        switch value {
        case .bool(let value): return .bool(value)
        case .int(let value): return .int(value)
        case .float(let value): return .float(value)
        case .text(let value): return .string(value)
        case .json(let json): return try SchemaValue.decodeJSON(json)
        }
    }

    static func settingValue(_ value: SchemaValue) -> SettingValue {
        switch value {
        case .bool(let value): return .bool(value: value)
        case .int(let value): return .int(value: value)
        case .float(let value): return .float(value: value)
        case .string(let value): return .text(value: value)
        case .list, .map, .null: return .json(json: value.jsonText)
        }
    }
}

/// A key and its modifiers in the Mac form (Command, Option, Control, Shift).
public struct KeyChord: Hashable, Sendable {
    /// A lower-case character (`t`, `[`) or a key name (`Left`, `Tab`, `Escape`, `Space`,
    /// `Enter`, `Backspace`, `Delete`, `Home`, `End`, `PageUp`, `PageDown`, `F1`...`F24`).
    public let key: String
    public let command: Bool
    public let option: Bool
    public let control: Bool
    public let shift: Bool
    /// How menus show it (`⇧⌘T`).
    public let symbols: String

    public init(key: String, command: Bool, option: Bool, control: Bool, shift: Bool, symbols: String) {
        self.key = key
        self.command = command
        self.option = option
        self.control = control
        self.shift = shift
        self.symbols = symbols
    }

    init(record: MacChordRecord) {
        self.init(
            key: record.key, command: record.command, option: record.option, control: record.control,
            shift: record.shift, symbols: record.symbols)
    }
}

/// One action of the keymap (`axion-config`), with its chord on the Mac.
public struct Shortcut: Identifiable, Hashable, Sendable {
    /// The action id (`new_tab`, `select_tab_3`), as in `[keymap]`.
    public let action: String
    /// English name, a catalog key (`Select tab {n}` with `number` for the tab numbers).
    public let name: String
    public let number: Int
    /// English heading (a catalog key).
    public let group: String
    public let chord: KeyChord?
    public let defaultChord: KeyChord?
    /// Only while a video plays fullscreen (plain keys such as Space): never a menu shortcut.
    public let mediaOnly: Bool

    public var id: String { action }

    init(record: ShortcutRecord) {
        action = record.action
        name = record.name
        number = Int(record.number)
        group = record.group
        chord = record.chord.map(KeyChord.init(record:))
        defaultChord = record.defaultChord.map(KeyChord.init(record:))
        mediaOnly = record.mediaOnly
    }

    /// The name in the interface language.
    public func title(_ t: Localizer) -> String {
        let text = t(name)
        return number > 0 ? text.replacingOccurrences(of: "{n}", with: String(number)) : text
    }
}

extension AxionCore {
    /// The Settings panes as JSON (`[{id, title}]`, English titles).
    public static func configCategoriesJSON() -> String {
        AxionFFI.configCategoriesJson()
    }

    /// The app's default shortcuts (no `config.toml` read).
    public static func defaultShortcuts() -> [Shortcut] {
        AxionFFI.defaultShortcuts().map(Shortcut.init(record:))
    }
}
