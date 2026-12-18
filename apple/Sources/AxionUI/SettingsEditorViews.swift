import AxionKit
import SwiftUI

// The editors of the list keys the core marks with an `editor` in the schema: the text lines
// (sites, languages, words) and the search engines. The rules (which engine is accepted, how
// lines are cleaned up) are in `AxionKit/SettingsEditors.swift`; these views only show them.

/// A list of text lines: a fold-out of the lines, each with Remove, and a field to add one.
struct StringListRow: View {
    let model: SettingsModel
    let entry: SettingEntry
    let label: String
    @State private var draft = ""
    @State private var expanded = false
    @Environment(\.localizer) private var t

    var body: some View {
        let lines = model.lines(entry)
        DisclosureGroup(isExpanded: $expanded) {
            ForEach(Array(lines.enumerated()), id: \.offset) { index, line in
                HStack {
                    Text(line)
                        .lineLimit(1)
                        .truncationMode(.middle)
                    Spacer()
                    Button {
                        model.setLines(entry, StringList.removing(at: index, from: lines))
                    } label: {
                        Image(systemName: "minus.circle")
                    }
                    .buttonStyle(.borderless)
                    .accessibilityLabel(t("Remove"))
                }
            }
            HStack {
                TextField(t("Add"), text: $draft)
                    .autocorrectionDisabled()
                    #if os(iOS)
                        .textInputAutocapitalization(.never)
                    #endif
                    .onSubmit(add)
                Button(t("Add"), action: add)
                    .disabled(draft.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
            }
        } label: {
            LabeledContent(label) {
                Text(lines.isEmpty ? t("None") : String(lines.count))
                    .foregroundStyle(.secondary)
            }
        }
    }

    private func add() {
        model.setLines(entry, StringList.adding(draft, to: model.lines(entry)))
        draft = ""
    }
}

/// The search engines: Axion's own with their keywords, the user's own with Remove, and Add
/// Search Engine. (The engine in use is picked in the row above.)
struct SearchEnginesRow: View {
    let model: SettingsModel
    @State private var adding = false
    @Environment(\.localizer) private var t

    var body: some View {
        ForEach(SearchEngines.builtin()) { engine in
            LabeledContent(engine.name) {
                Text(engine.keyword)
                    .monospaced()
                    .foregroundStyle(.secondary)
            }
        }
        ForEach(Array(model.customSearchEngines.enumerated()), id: \.offset) { index, engine in
            LabeledContent {
                HStack(spacing: 10) {
                    Text(engine.keyword)
                        .monospaced()
                        .foregroundStyle(.secondary)
                    Button {
                        model.removeSearchEngine(at: index)
                    } label: {
                        Image(systemName: "minus.circle")
                    }
                    .buttonStyle(.borderless)
                    .accessibilityLabel(t("Remove"))
                }
            } label: {
                VStack(alignment: .leading, spacing: 2) {
                    Text(engine.name)
                    Text(engine.url)
                        .font(.caption)
                        .foregroundStyle(.secondary)
                        .lineLimit(1)
                        .truncationMode(.middle)
                }
            }
        }
        if model.customSearchEngines.count < model.maxCustomSearchEngines {
            Button(t("Add Search Engine…")) { adding = true }
                .sheet(isPresented: $adding) {
                    AddSearchEngineSheet(model: model)
                }
        }
    }
}

/// The sheet that adds an engine: name, keyword and address; the core says why one is refused.
struct AddSearchEngineSheet: View {
    let model: SettingsModel
    @Environment(\.dismiss) private var dismiss
    @Environment(\.localizer) private var t
    @State private var name = ""
    @State private var keyword = ""
    @State private var url = ""
    @State private var problem: String? = nil

    var body: some View {
        NavigationStack {
            Form {
                Section {
                    TextField(t("Name"), text: $name)
                    TextField(t("Keyword"), text: $keyword)
                        .autocorrectionDisabled()
                        #if os(iOS)
                            .textInputAutocapitalization(.never)
                        #endif
                    TextField(t("Address"), text: $url)
                        .autocorrectionDisabled()
                        #if os(iOS)
                            .textInputAutocapitalization(.never)
                            .keyboardType(.URL)
                        #endif
                } footer: {
                    Text(t("Use %s in the address where the search words go."))
                }
                if let problem {
                    Section {
                        Label(t(problem), systemImage: "exclamationmark.circle")
                            .foregroundStyle(.red)
                    }
                }
            }
            .formStyle(.grouped)
            .navigationTitle(t("Add Search Engine"))
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button(t("Cancel")) { dismiss() }
                }
                ToolbarItem(placement: .confirmationAction) {
                    Button(t("Add"), action: submit)
                }
            }
        }
        #if os(macOS)
            .frame(minWidth: 440, minHeight: 320)
        #endif
    }

    private func submit() {
        problem = model.addSearchEngine(name: name, keyword: keyword, url: url)
        if problem == nil { dismiss() }
    }
}
