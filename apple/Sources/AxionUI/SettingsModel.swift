import AxionKit
import Foundation
import Observation

/// The settings window's state: the schema from the core and the values shown.
///
/// PREVIEW: values start at the schema defaults and edits stay in memory. Reading and writing
/// `config.toml` needs a core call that does not exist yet (follow-up in axion-ffi).
@MainActor
@Observable
public final class SettingsModel {
    public let schema: SettingsSchema?
    public let loadError: String?
    public var selectedSectionID: String? = nil
    public var searchText = ""
    private var edits: [String: SchemaValue] = [:]

    public init() {
        do {
            let schema = try SettingsSchema.load()
            self.schema = schema
            loadError = nil
            selectedSectionID = schema.sections.first { $0.id == "general" }?.id ?? schema.sections.first?.id
        } catch {
            schema = nil
            loadError = String(describing: error)
        }
    }

    public var sections: [SettingSection] { schema?.sections ?? [] }

    /// Sections whose title, key or label matches the search text.
    public func visibleSections(_ t: Localizer) -> [SettingSection] {
        let query = searchText.trimmingCharacters(in: .whitespaces)
        guard !query.isEmpty else { return sections }
        return sections.filter { section in
            t(section.title).localizedCaseInsensitiveContains(query)
                || section.groups.contains { group in
                    group.entries.contains {
                        $0.key.localizedCaseInsensitiveContains(query)
                            || t($0.label).localizedCaseInsensitiveContains(query)
                    }
                }
        }
    }

    public var selectedSection: SettingSection? {
        sections.first { $0.id == selectedSectionID }
    }

    public func value(_ entry: SettingEntry) -> SchemaValue {
        edits[entry.key] ?? entry.defaultValue
    }

    public func set(_ entry: SettingEntry, _ value: SchemaValue) {
        edits[entry.key] = value == entry.defaultValue ? nil : value
    }

    public func isEdited(_ entry: SettingEntry) -> Bool {
        edits[entry.key] != nil
    }

    public var hasEdits: Bool { !edits.isEmpty }

    public func resetAll() {
        edits.removeAll()
    }
}
