import AxionKit
import Foundation
import Observation

/// The Settings window's state: the schema from the core and the values of the account's
/// `config.toml`, read and written through the core. Every change is saved at once (merged onto
/// the file, so the desktop browser's or another window's changes stay) and shown at once.
@MainActor
@Observable
public final class SettingsModel {
    public let schema: SettingsSchema?
    /// Why the schema could not be read (nothing to show then).
    public let loadError: String?
    /// Why `config.toml` could not be read: the panes then show the defaults, read-only.
    public private(set) var storeError: String? = nil
    /// The last refused or failed change.
    public var lastError: String? = nil
    public var selectedSectionID: String? = nil
    public var searchText = ""
    /// Advanced also lists the keys without a written label (`config.toml` names).
    public var showAllKeys = false
    public private(set) var values: [String: SchemaValue] = [:]
    public private(set) var shortcuts: [Shortcut] = []
    /// Settings the file had that no longer exist (dropped on load, not written again).
    public private(set) var removedKeys: [String] = []

    @ObservationIgnored private var store: AxionSettings? = nil
    /// Called after a change was saved or the file was read again, so the rest of the app picks
    /// up the new values (search limits, shortcuts, the search engine).
    @ObservationIgnored public var onChange: (() -> Void)? = nil

    /// `configDirectory`: the account's settings directory (nil: defaults only, read-only).
    public init(configDirectory: URL?) {
        do {
            let schema = try SettingsSchema.load()
            self.schema = schema
            loadError = nil
            selectedSectionID = schema.sections.first { $0.id == "general" }?.id ?? schema.sections.first?.id
        } catch {
            schema = nil
            loadError = String(describing: error)
        }
        shortcuts = AxionCore.defaultShortcuts()
        guard let configDirectory else {
            storeError = "no settings directory"
            return
        }
        do {
            store = try AxionSettings(configDirectory: configDirectory)
            storeError = nil
            refresh()
        } catch {
            storeError = error.localizedDescription
        }
    }

    /// Whether changes can be saved.
    public var isWritable: Bool { store != nil }

    public var sections: [SettingSection] { schema?.sections ?? [] }

    /// Panes whose title, a label or a key matches the search text.
    public func visibleSections(_ t: Localizer) -> [SettingSection] {
        let query = searchText.trimmingCharacters(in: .whitespaces)
        guard !query.isEmpty else { return sections }
        return sections.filter { section in
            t(section.title).localizedCaseInsensitiveContains(query)
                || (section.groups + section.rawGroups).contains { group in
                    group.entries.contains { matches($0, query, t) }
                }
        }
    }

    private func matches(_ entry: SettingEntry, _ query: String, _ t: Localizer) -> Bool {
        entry.key.localizedCaseInsensitiveContains(query)
            || t(entry.label).localizedCaseInsensitiveContains(query)
    }

    public var selectedSection: SettingSection? {
        sections.first { $0.id == selectedSectionID }
    }

    // MARK: Values

    public func value(_ entry: SettingEntry) -> SchemaValue {
        values[entry.key] ?? entry.defaultValue
    }

    /// Any key's current value (the default when the file could not be read).
    public func value(_ key: String) -> SchemaValue? {
        values[key] ?? schema?.entry(key)?.defaultValue
    }

    public func isEdited(_ entry: SettingEntry) -> Bool {
        !value(entry).sameValue(as: entry.defaultValue)
    }

    /// Sets and saves `entry`. A refused value leaves everything as it was (`lastError` says why).
    public func set(_ entry: SettingEntry, _ value: SchemaValue) {
        guard let store else { return }
        guard !self.value(entry).sameValue(as: value) else { return }
        // Numbers in the key's own kind (a choice's 0/1 may have been read as a boolean).
        var value = value
        switch entry.kind {
        case .int: if let number = value.doubleValue { value = .int(Int64(number.rounded())) }
        case .float: if let number = value.doubleValue { value = .float(number) }
        default: break
        }
        do {
            try store.set(entry.key, value)
            try store.save()
            lastError = nil
        } catch {
            lastError = error.localizedDescription
            try? store.reload()
        }
        refresh()
        onChange?()
    }

    /// Puts `entry` back to its default and saves.
    public func reset(_ entry: SettingEntry) {
        guard let store else { return }
        do {
            try store.reset(entry.key)
            try store.save()
            lastError = nil
        } catch {
            lastError = error.localizedDescription
        }
        refresh()
        onChange?()
    }

    /// Reads `config.toml` again (an edit by the desktop browser or by hand) and shows it.
    public func reloadFromDisk() {
        guard let store else { return }
        do {
            if try store.reload() {
                refresh()
                onChange?()
            }
            storeError = nil
        } catch {
            storeError = error.localizedDescription
        }
    }

    private func refresh() {
        guard let store else { return }
        values = store.values()
        shortcuts = store.shortcuts()
        removedKeys = store.removedKeys
    }

    // MARK: Shortcuts

    /// The shortcut of `action` (`new_tab`).
    public func shortcut(_ action: String) -> Shortcut? {
        shortcuts.first { $0.action == action }
    }

    /// The shortcuts grouped by their heading, in Settings › Keyboard order.
    public var shortcutGroups: [(title: String, shortcuts: [Shortcut])] {
        var out: [(title: String, shortcuts: [Shortcut])] = []
        for shortcut in shortcuts {
            if let last = out.indices.last, out[last].title == shortcut.group {
                out[last].shortcuts.append(shortcut)
            } else {
                out.append((title: shortcut.group, shortcuts: [shortcut]))
            }
        }
        return out
    }
}
