import AxionKit
import SwiftUI

/// The Settings window, laid out like System Settings: a sidebar of panes with a search field,
/// and a grouped form per pane. Every row is generated from the core's schema (labels, boxes,
/// pickers and ranges come from `axion-config`); values are read from and saved to the account's
/// `config.toml` through the core.
public struct SettingsRootView: View {
    @Bindable var model: SettingsModel
    @Environment(\.localizer) private var t

    public init(model: SettingsModel) {
        self.model = model
    }

    public var body: some View {
        NavigationSplitView {
            List(model.visibleSections(t), selection: $model.selectedSectionID) { section in
                Label {
                    Text(t(section.title))
                } icon: {
                    SectionIcon(section: section.id)
                }
                .tag(section.id)
            }
            .listStyle(.sidebar)
            .scrollEdgeEffectStyle(.soft, for: .all)
            .searchable(text: $model.searchText, placement: .sidebar, prompt: t("Search"))
            .navigationSplitViewColumnWidth(min: 200, ideal: 232, max: 300)
            #if os(macOS)
                // System Settings keeps its sidebar: no toggle.
                .toolbar(removing: .sidebarToggle)
            #endif
        } detail: {
            if let section = model.selectedSection {
                SettingsPane(model: model, section: section)
            } else if let error = model.loadError {
                ContentUnavailableView(
                    t("Settings"), systemImage: "exclamationmark.triangle", description: Text(error))
            } else {
                ContentUnavailableView(t("Settings"), systemImage: "gearshape")
            }
        }
        #if os(macOS)
            .frame(minWidth: 760, minHeight: 520)
        #endif
        .onAppear { model.reloadFromDisk() }
    }
}

/// One pane: its boxes, the keyboard shortcuts on Keyboard, and on Advanced the keys without a
/// written label behind "Show All Keys". Shared by the macOS Settings window and the iOS/iPadOS
/// Settings sheet.
public struct SettingsPane: View {
    @Bindable var model: SettingsModel
    let section: SettingSection
    @Environment(\.localizer) private var t

    public init(model: SettingsModel, section: SettingSection) {
        self.model = model
        self.section = section
    }

    public var body: some View {
        ScrollViewReader { proxy in
            form
                .onAppear { scrollToFocus(proxy) }
                .onChange(of: model.focusKey) { scrollToFocus(proxy) }
        }
    }

    /// An in-app link named a key: scroll to its row (once the pane has laid out) and let the
    /// highlight fade after a moment.
    private func scrollToFocus(_ proxy: ScrollViewProxy) {
        guard let key = model.focusKey else { return }
        Task { @MainActor in
            try? await Task.sleep(nanoseconds: 300_000_000)
            withAnimation { proxy.scrollTo(key, anchor: .center) }
            try? await Task.sleep(nanoseconds: 2_200_000_000)
            if model.focusKey == key { withAnimation { model.focusKey = nil } }
        }
    }

    private var form: some View {
        Form {
            if let error = model.storeError {
                Section {
                    Label(t("The settings file could not be read. Changes are not saved."), systemImage: "exclamationmark.triangle")
                    Text(error).font(.caption).foregroundStyle(.secondary)
                }
            }
            if let error = model.lastError {
                Section {
                    Label(error, systemImage: "exclamationmark.circle")
                        .foregroundStyle(.red)
                }
            }
            if section.id == "account" {
                SyncSection(model: model)
            }
            ForEach(section.groups) { group in
                SettingsBox(model: model, group: group)
            }
            if section.id == "privacy" {
                BrowsingDataSection(model: model)
            }
            if section.id == "general" {
                ImportSection(model: model)
            }
            if section.id == "general", let grant = model.downloadFolder {
                DownloadLocationSection(grant: grant)
            }
            if section.id == "keyboard" {
                ShortcutList(model: model)
            }
            if !section.rawGroups.isEmpty {
                Section {
                    Toggle(t("Show All Keys"), isOn: $model.showAllKeys)
                } footer: {
                    Text(t("Every key of config.toml, by its name."))
                        .font(.caption)
                        .foregroundStyle(.secondary)
                }
                if model.showAllKeys {
                    ForEach(section.rawGroups) { group in
                        SettingsBox(model: model, group: group)
                    }
                }
            }
            if section.id == "advanced" && !model.removedKeys.isEmpty {
                Section(t("Removed settings")) {
                    Text(model.removedKeys.joined(separator: ", "))
                        .font(.caption)
                        .foregroundStyle(.secondary)
                }
            }
        }
        .formStyle(.grouped)
        .navigationTitle(t(section.title))
    }
}

/// iOS and iPadOS: the Files folder downloads are saved to (granted once at the first download),
/// with a button to choose another.
private struct DownloadLocationSection: View {
    let grant: DownloadFolderGrant
    @Environment(\.localizer) private var t

    var body: some View {
        Section {
            LabeledContent(t("Download Location")) {
                Text(currentName)
                    .foregroundStyle(.secondary)
                    .lineLimit(1)
                    .truncationMode(.middle)
            }
            Button(t("Change…")) {
                grant.chooseFolder { _ in }
            }
        } footer: {
            Text(t("Downloads are saved to this folder in the Files app. Until you choose one, they stay in Axion's own folder."))
                .font(.caption)
                .foregroundStyle(.secondary)
        }
    }

    private var currentName: String {
        grant.folderName ?? t("Axion's own folder")
    }
}

/// A box of rows with its header.
private struct SettingsBox: View {
    let model: SettingsModel
    let group: SettingGroup
    @Environment(\.localizer) private var t

    var body: some View {
        Section {
            ForEach(group.entries) { entry in
                SettingRow(model: model, entry: entry)
            }
        } header: {
            if !group.title.isEmpty {
                Text(t(group.title))
            }
        }
    }
}

/// The app's keyboard shortcuts from the core's keymap (Settings › Keyboard). On the Mac a click
/// on a shortcut records a new one (saved to `config.toml`'s `[keymap]`, as the desktop's
/// recorder does); the other platforms list them.
private struct ShortcutList: View {
    let model: SettingsModel
    @Environment(\.localizer) private var t

    var body: some View {
        #if os(macOS)
            if let notice = model.shortcutNotice {
                Section { ShortcutNoticeRow(notice: notice) }
            }
        #endif
        ForEach(Array(model.shortcutGroups.enumerated()), id: \.offset) { _, group in
            Section(t(group.title)) {
                ForEach(group.shortcuts) { shortcut in
                    row(shortcut)
                }
            }
        }
    }

    @ViewBuilder
    private func row(_ shortcut: Shortcut) -> some View {
        #if os(macOS)
            ShortcutRow(model: model, shortcut: shortcut)
        #else
            LabeledContent(shortcut.title(t)) {
                Text(shortcut.chord?.symbols ?? "-")
                    .monospaced()
                    .foregroundStyle(.secondary)
            }
            .help(shortcut.action)
        #endif
    }
}

/// A row generated from a schema entry: a picker, switch, slider, number or text field, or a
/// read-only value.
struct SettingRow: View {
    let model: SettingsModel
    let entry: SettingEntry
    @Environment(\.localizer) private var t

    var body: some View {
        let highlight: Color? = model.focusKey == entry.key ? Color.accentColor.opacity(0.18) : nil
        row
            .id(entry.key)
            .listRowBackground(highlight)
            .disabled(!model.isWritable)
            .help(entry.key)
            .contextMenu {
                Button(t("Reset")) { model.reset(entry) }
                    .disabled(!model.isEdited(entry) || !model.isWritable)
            }
    }

    private var label: String {
        #if os(macOS)
            // The schema's label names Face ID; the Mac asks for Touch ID or the account password.
            if entry.key == "privacy.lock_private_with_device" {
                return t("Lock Private Tabs with Touch ID or Password")
            }
        #endif
        return entry.labeled ? t(entry.label) : entry.label
    }

    @ViewBuilder
    private var row: some View {
        switch entry.editor {
        case .searchEngines:
            SearchEnginesRow(model: model)
        case .strings:
            StringListRow(model: model, entry: entry, label: label)
        case nil:
            valueRow
        }
    }

    /// The row of a key without a list editor: its kind (or its choices) decides the control.
    @ViewBuilder
    private var valueRow: some View {
        if !model.choices(for: entry).isEmpty {
            ChoiceRow(model: model, entry: entry, label: label)
        } else {
            switch entry.kind {
            case .bool:
                Toggle(label, isOn: boolBinding)
            case .int, .float:
                if let range = entry.range {
                    SliderRow(model: model, entry: entry, label: label, range: range)
                } else {
                    NumberRow(model: model, entry: entry, label: label)
                }
            case .string:
                TextRow(model: model, entry: entry, label: label)
            case .list, .map, .optional:
                LabeledContent(label) {
                    Text(summary)
                        .foregroundStyle(.secondary)
                        .lineLimit(1)
                        .truncationMode(.middle)
                }
            }
        }
    }

    private var summary: String {
        let text = model.value(entry).summary
        return text.isEmpty ? "-" : text
    }

    private var boolBinding: Binding<Bool> {
        Binding(
            get: { model.value(entry).boolValue ?? false },
            set: { model.set(entry, .bool($0)) })
    }
}

/// A pop-up of the values the core lists for the key (a value outside them shows as itself).
private struct ChoiceRow: View {
    let model: SettingsModel
    let entry: SettingEntry
    let label: String
    @Environment(\.localizer) private var t

    var body: some View {
        Picker(label, selection: selection) {
            ForEach(Array(choices.enumerated()), id: \.offset) { index, choice in
                Text(t(choice.label)).tag(index)
            }
            if current == nil {
                Text(model.value(entry).summary).tag(-1)
            }
        }
        .pickerStyle(.menu)
    }

    /// The fixed choices and, for the search engine, the user's own engines.
    private var choices: [SettingChoice] { model.choices(for: entry) }

    private var current: Int? {
        let value = model.value(entry)
        return choices.firstIndex { $0.value.sameValue(as: value) }
    }

    private var selection: Binding<Int> {
        Binding(
            get: { current ?? -1 },
            set: { index in
                let choices = self.choices
                guard choices.indices.contains(index) else { return }
                model.set(entry, choices[index].value)
            })
    }
}

/// A slider over the core's range; the value is saved when the drag ends.
private struct SliderRow: View {
    let model: SettingsModel
    let entry: SettingEntry
    let label: String
    let range: SettingRange
    @State private var draft: Double? = nil

    var body: some View {
        let shown = draft ?? model.value(entry).doubleValue ?? range.min
        LabeledContent(label) {
            HStack(spacing: 10) {
                Slider(
                    value: Binding(get: { shown }, set: { draft = $0 }),
                    in: range.min...max(range.max, range.min + range.step),
                    step: range.step,
                    onEditingChanged: { editing in
                        if !editing, let value = draft {
                            commit(value)
                            draft = nil
                        }
                    }
                )
                .frame(minWidth: 140, maxWidth: 220)
                Text(Self.format(shown, step: range.step))
                    .monospacedDigit()
                    .foregroundStyle(.secondary)
                    .frame(minWidth: 44, alignment: .trailing)
            }
        }
    }

    private func commit(_ value: Double) {
        if entry.kind == .int {
            model.set(entry, .int(Int64(value.rounded())))
        } else {
            model.set(entry, .float(value))
        }
    }

    static func format(_ value: Double, step: Double) -> String {
        let digits = step >= 1 ? 0 : (step >= 0.1 ? 1 : 2)
        return String(format: "%.\(digits)f", value)
    }
}

/// A number field; the value is saved when editing ends (Return or leaving the field).
private struct NumberRow: View {
    let model: SettingsModel
    let entry: SettingEntry
    let label: String

    var body: some View {
        LabeledContent(label) {
            if entry.kind == .int {
                TextField(label, value: intBinding, format: .number)
                    .labelsHidden()
                    .multilineTextAlignment(.trailing)
                    .frame(width: 110)
            } else {
                TextField(label, value: doubleBinding, format: .number.precision(.fractionLength(0...3)))
                    .labelsHidden()
                    .multilineTextAlignment(.trailing)
                    .frame(width: 110)
            }
        }
    }

    private var intBinding: Binding<Int> {
        Binding(
            get: { Int(model.value(entry).intValue ?? 0) },
            set: { model.set(entry, .int(Int64($0))) })
    }

    private var doubleBinding: Binding<Double> {
        Binding(
            get: { model.value(entry).doubleValue ?? 0 },
            set: { model.set(entry, .float($0)) })
    }
}

/// A text field; the text is saved on Return or when the field loses focus.
private struct TextRow: View {
    let model: SettingsModel
    let entry: SettingEntry
    let label: String
    @State private var draft = ""
    @FocusState private var focused: Bool

    var body: some View {
        LabeledContent(label) {
            TextField(label, text: $draft)
                .labelsHidden()
                .multilineTextAlignment(.trailing)
                .frame(minWidth: 160, maxWidth: 320)
                .focused($focused)
                .onSubmit(commit)
                .onChange(of: focused) {
                    if !focused { commit() }
                }
        }
        .onAppear { draft = stored }
        .onChange(of: stored) {
            if !focused { draft = stored }
        }
    }

    private var stored: String { model.value(entry).stringValue ?? "" }

    private func commit() {
        guard draft != stored else { return }
        model.set(entry, .string(draft))
        draft = stored
    }
}

/// A coloured squircle with a system symbol, as in System Settings' sidebar.
public struct SectionIcon: View {
    let section: String

    public init(section: String) {
        self.section = section
    }

    public var body: some View {
        let style = Self.style(section)
        Image(systemName: style.symbol)
            .font(.system(size: 11, weight: .semibold))
            .foregroundStyle(.white)
            .frame(width: 20, height: 20)
            .background(style.color.gradient, in: RoundedRectangle(cornerRadius: 5, style: .continuous))
    }

    /// Per pane (`SettingCategory.id`).
    static func style(_ section: String) -> (symbol: String, color: Color) {
        switch section {
        case "general": return ("gearshape", .gray)
        case "appearance": return ("paintbrush", .indigo)
        case "tabs": return ("square.on.square", .teal)
        case "start-page": return ("house", .blue)
        case "privacy": return ("hand.raised", .blue)
        case "passwords": return ("key", .gray)
        case "websites": return ("globe", .green)
        case "media": return ("play.rectangle", .pink)
        case "search": return ("magnifyingglass", .gray)
        case "keyboard": return ("keyboard", .gray)
        case "account": return ("person.crop.circle", .blue)
        case "about": return ("info.circle", .gray)
        case "advanced": return ("slider.horizontal.3", .gray)
        default: return ("slider.horizontal.3", .gray)
        }
    }
}
