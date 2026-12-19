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
    /// The pane an in-app link asked for; the iPhone's and iPad's Settings push it and set this
    /// to nil (the Mac's window selects it in the sidebar).
    public var requestedPaneID: String? = nil
    /// The key an in-app link asked for: its row is scrolled to and highlighted, then this is
    /// cleared (`SettingsPane`).
    public var focusKey: String? = nil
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
    /// "Clear Browsing Data" (Settings › Privacy); nil hides the button.
    @ObservationIgnored public var browsingData: BrowsingDataCleaner? = nil
    /// Settings › Account › Sync (the Mac); nil hides the controls.
    @ObservationIgnored public var sync: SyncController? = nil
    /// "Import from Another Browser" (Settings › General, the Mac's File menu); nil hides it.
    @ObservationIgnored public var importer: BrowserImporter? = nil
    /// The websites' stored data (Settings › Privacy › Manage Website Data); nil hides the list.
    @ObservationIgnored public var websiteData: WebsiteDataManager? = nil
    /// iOS and iPadOS: the download folder (Settings > General > Download Location); nil hides the row.
    @ObservationIgnored public var downloadFolder: DownloadFolderGrant? = nil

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

    /// The choices of a picker now (the user's own search engines are part of the search engine
    /// picker).
    public func choices(for entry: SettingEntry) -> [SettingChoice] {
        entry.allChoices(values: values)
    }

    // MARK: List editors

    /// The lines of a text list key.
    public func lines(_ entry: SettingEntry) -> [String] {
        StringList.lines(in: value(entry))
    }

    /// Sets and saves the lines of a text list key.
    public func setLines(_ entry: SettingEntry, _ lines: [String]) {
        set(entry, StringList.value(of: lines))
    }

    /// The user's own search engines.
    public var customSearchEngines: [SearchEngine] {
        SearchEngines.engines(in: value(SearchEngines.customKey))
    }

    /// The most own engines the user can keep.
    public var maxCustomSearchEngines: Int {
        Int(value(SearchEngines.maxKey)?.intValue ?? 20)
    }

    /// Adds an engine the user typed. Returns the English reason when the core refuses it (run it
    /// through the localizer), nil when it was added and saved.
    @discardableResult
    public func addSearchEngine(name: String, keyword: String, url: String) -> String? {
        guard let entry = schema?.entry(SearchEngines.customKey) else { return nil }
        let existing = customSearchEngines
        let verdict = SearchEngines.check(
            name: name, keyword: keyword, url: url, existing: existing, max: maxCustomSearchEngines)
        if let problem = verdict.problem { return problem }
        set(entry, SearchEngines.value(of: existing + [verdict.engine]))
        return nil
    }

    /// Removes the user's engine at `index`; when it was the search engine in use, the default
    /// one takes over (the desktop's rule).
    public func removeSearchEngine(at index: Int) {
        guard let entry = schema?.entry(SearchEngines.customKey) else { return }
        let existing = customSearchEngines
        guard existing.indices.contains(index) else { return }
        let removed = existing[index]
        set(entry, SearchEngines.value(of: SearchEngines.removing(at: index, from: existing)))
        if let search = schema?.entry("general.search_url") {
            let current = value(search).stringValue ?? ""
            let next = SearchEngines.searchURL(
                afterRemoving: removed, current: current, default: search.defaultValue.stringValue ?? current)
            if next != current { set(search, .string(next)) }
        }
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

    /// Sets and saves a key by name (a key the schema does not know is ignored).
    public func set(_ key: String, _ value: SchemaValue) {
        guard let entry = schema?.entry(key) else { return }
        set(entry, value)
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

    // MARK: Recording a shortcut

    /// The action whose new shortcut is being recorded (its row waits for a key).
    public private(set) var recordingAction: String? = nil
    /// Why the last key was refused, or whose shortcut it took over.
    public private(set) var shortcutNotice: ShortcutNotice? = nil

    /// What the Keyboard settings tell after a key.
    public enum ShortcutNotice: Equatable, Sendable {
        /// The core's own words (already translated) for a chord that cannot be bound.
        case refused(String)
        /// The chord was another action's; that action has none now (its English name).
        case tookOver(String)
    }

    public func beginRecording(_ action: String) {
        recordingAction = action
        shortcutNotice = nil
    }

    public func endRecording() {
        recordingAction = nil
    }

    /// A key went down while a shortcut is recorded. True: the key was used (the row listens
    /// until a chord is bound, Escape or Delete ends it).
    @discardableResult
    public func recordKey(key: String, command: Bool, option: Bool, control: Bool, shift: Bool) -> Bool {
        guard let action = recordingAction, let store else { return false }
        do {
            switch try store.captureShortcut(
                action: action, key: key, command: command, option: option, control: control, shift: shift)
            {
            case .cancel:
                endRecording()
            case .clear:
                try store.clearShortcut(action: action)
                finishRecording(store)
            case .refused(let message):
                shortcutNotice = .refused(message)
            case .bind(let chord):
                var notice: ShortcutNotice? = nil
                if let other = store.shortcutConflict(action: action, chord: chord) {
                    // The chord moves: the other action loses it (two actions never share one).
                    try store.clearShortcut(action: other)
                    notice = .tookOver(shortcuts.first { $0.action == other }.map { $0.name } ?? other)
                }
                try store.setShortcut(action: action, chord: chord)
                finishRecording(store)
                shortcutNotice = notice
            }
        } catch {
            lastError = error.localizedDescription
            try? store.reload()
            endRecording()
        }
        return true
    }

    private func finishRecording(_ store: AxionSettings) {
        do {
            try store.save()
            lastError = nil
        } catch {
            lastError = error.localizedDescription
        }
        shortcutNotice = nil
        recordingAction = nil
        refresh()
        onChange?()
    }

    /// Puts the Mac default of `action` back.
    public func resetShortcut(_ action: String) {
        guard let store else { return }
        store.resetShortcut(action: action)
        finishRecording(store)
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
