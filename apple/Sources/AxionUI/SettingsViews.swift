import AxionKit
import SwiftUI

/// The Settings window, laid out like System Settings: a sidebar of categories with a search
/// field, and a grouped form per category. Every row is generated from the core's schema.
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
            .searchable(text: $model.searchText, placement: .sidebar, prompt: t("Search"))
            .navigationSplitViewColumnWidth(min: 200, ideal: 232, max: 300)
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
        .frame(minWidth: 760, minHeight: 520)
    }
}

/// One category: the section's own keys first, then a box per nested table.
struct SettingsPane: View {
    let model: SettingsModel
    let section: SettingSection
    @Environment(\.localizer) private var t

    var body: some View {
        Form {
            Section {
                Text("PREVIEW: values are the defaults from the core schema; changes are not saved yet.")
                    .font(.caption)
                    .foregroundStyle(.secondary)
            }
            ForEach(section.groups) { group in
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
        .formStyle(.grouped)
        .navigationTitle(t(section.title))
    }
}

/// A row generated from a schema entry: a switch, a number or text field, or a read-only value.
struct SettingRow: View {
    let model: SettingsModel
    let entry: SettingEntry
    @Environment(\.localizer) private var t

    var body: some View {
        row
            .help(entry.key)
            .contextMenu {
                Button(t("Reset")) { model.set(entry, entry.defaultValue) }
                    .disabled(!model.isEdited(entry))
            }
    }

    @ViewBuilder
    private var row: some View {
        let label = t(entry.label)
        switch entry.kind {
        case .bool:
            Toggle(label, isOn: boolBinding)
        case .int:
            LabeledContent(label) {
                TextField(label, value: intBinding, format: .number)
                    .labelsHidden()
                    .multilineTextAlignment(.trailing)
                    .frame(width: 110)
            }
        case .float:
            LabeledContent(label) {
                TextField(label, value: doubleBinding, format: .number.precision(.fractionLength(0...3)))
                    .labelsHidden()
                    .multilineTextAlignment(.trailing)
                    .frame(width: 110)
            }
        case .string:
            LabeledContent(label) {
                TextField(label, text: stringBinding)
                    .labelsHidden()
                    .multilineTextAlignment(.trailing)
                    .frame(minWidth: 160, maxWidth: 320)
            }
        case .list, .map, .optional:
            LabeledContent(label) {
                Text(summary)
                    .foregroundStyle(.secondary)
                    .lineLimit(1)
                    .truncationMode(.middle)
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

    private var stringBinding: Binding<String> {
        Binding(
            get: { model.value(entry).stringValue ?? "" },
            set: { model.set(entry, .string($0)) })
    }
}

/// A coloured squircle with a system symbol, as in System Settings' sidebar.
struct SectionIcon: View {
    let section: String

    var body: some View {
        let style = Self.style(section)
        Image(systemName: style.symbol)
            .font(.system(size: 11, weight: .semibold))
            .foregroundStyle(.white)
            .frame(width: 20, height: 20)
            .background(style.color.gradient, in: RoundedRectangle(cornerRadius: 5, style: .continuous))
    }

    static func style(_ section: String) -> (symbol: String, color: Color) {
        switch section {
        case "general": return ("gearshape", .gray)
        case "home": return ("house", .blue)
        case "appearance", "ui", "toolbar", "window", "sidebar": return ("paintbrush", .indigo)
        case "privacy", "permissions", "security", "safe_browsing": return ("hand.raised", .blue)
        case "shields": return ("shield", .orange)
        case "network": return ("network", .blue)
        case "tabs": return ("square.on.square", .teal)
        case "media", "playlist": return ("play.rectangle", .pink)
        case "downloads": return ("arrow.down.circle", .blue)
        case "passwords", "passkeys", "autofill": return ("key", .gray)
        case "accounts", "sync": return ("person.crop.circle", .blue)
        case "history", "data", "import": return ("clock", .gray)
        case "search_everything", "address", "find", "command_palette": return ("magnifyingglass", .gray)
        case "reader", "translation", "pdf", "print": return ("doc.text", .brown)
        case "hardware": return ("cpu", .gray)
        case "updates": return ("arrow.triangle.2.circlepath", .green)
        case "extensions": return ("puzzlepiece.extension", .purple)
        case "input", "zoom", "clipboard": return ("keyboard", .gray)
        default: return ("slider.horizontal.3", .gray)
        }
    }
}
