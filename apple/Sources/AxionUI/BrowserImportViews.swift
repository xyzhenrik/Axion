import AxionKit
import SwiftUI

#if os(macOS)
    import AppKit
#endif

/// The result lines of an import (pure, so XCTest covers them).
public enum ImportSummary {
    /// "Imported 12 bookmarks.", "Imported 300 history entries.", ... or, when nothing was new,
    /// "Nothing new to import; N already existed." `t` translates a key.
    public static func lines(_ counts: ImportCounts, t: (String) -> String) -> [String] {
        var out: [String] = []
        if counts.bookmarksAdded > 0 {
            out.append(
                fill(counts.bookmarksAdded == 1 ? t("Imported {n} bookmark.") : t("Imported {n} bookmarks."), counts.bookmarksAdded)
            )
        }
        if counts.historyAdded > 0 {
            out.append(
                fill(
                    counts.historyAdded == 1 ? t("Imported {n} history entry.") : t("Imported {n} history entries."),
                    counts.historyAdded))
        }
        if counts.readingAdded > 0 {
            out.append(
                fill(
                    counts.readingAdded == 1
                        ? t("Added {n} page to the Reading List.") : t("Added {n} pages to the Reading List."),
                    counts.readingAdded))
        }
        if out.isEmpty && !counts.needsFullDiskAccess {
            out.append(fill(t("Nothing new to import; {n} already existed."), counts.existingTotal))
        }
        return out
    }

    /// "1,200 bookmarks, 5,000 history entries" for a source row; nil when neither is known.
    public static func holdings(of source: ImportSource, t: (String) -> String) -> String? {
        var parts: [String] = []
        if let n = source.bookmarkCount, source.hasBookmarks {
            parts.append(fill(n == 1 ? t("{n} bookmark") : t("{n} bookmarks"), n))
        }
        if let n = source.historyCount, source.hasHistory {
            parts.append(fill(n == 1 ? t("{n} history entry") : t("{n} history entries"), n))
        }
        return parts.isEmpty ? nil : parts.joined(separator: ", ")
    }

    private static func fill(_ format: String, _ n: Int) -> String {
        format.replacingOccurrences(of: "{n}", with: String(n))
    }
}

/// Settings › General: the button that opens the import sheet. Shown when the app gave the
/// settings an importer (`SettingsModel.importer`).
struct ImportSection: View {
    let model: SettingsModel
    @State private var showsImport = false
    @Environment(\.localizer) private var t

    var body: some View {
        if let importer = model.importer {
            Section {
                Button(t("Import from Another Browser…")) { showsImport = true }
            } header: {
                Text(t("Import"))
            } footer: {
                Text(t("Brings bookmarks, history and the Reading List from Safari, Chrome, Firefox and other browsers."))
                    .font(.caption)
                    .foregroundStyle(.secondary)
            }
            .sheet(isPresented: $showsImport) {
                ImportSheet(importer: importer)
            }
        }
    }
}

/// "Import from Another Browser": the installed browsers with checkboxes, what to bring (bookmarks,
/// history), a progress bar while it runs and the result. Safari needs Full Disk Access: the
/// sheet says so and opens the pane. Shared by the Settings window and the browser window's
/// File menu.
public struct ImportSheet: View {
    @Bindable var importer: BrowserImporter
    @Environment(\.dismiss) private var dismiss
    @Environment(\.localizer) private var t

    public init(importer: BrowserImporter) {
        self.importer = importer
    }

    public var body: some View {
        NavigationStack {
            content
                .formStyle(.grouped)
                .navigationTitle(t("Import from Another Browser"))
                .toolbar {
                    ToolbarItem(placement: .cancellationAction) {
                        Button(importer.phase == .finished ? t("Close") : t("Cancel")) { dismiss() }
                            .disabled(isImporting)
                    }
                    ToolbarItem(placement: .confirmationAction) {
                        confirmButton
                    }
                }
        }
        #if os(macOS)
            .frame(minWidth: 460, minHeight: 440)
        #endif
        .task { await importer.scan() }
    }

    private var isImporting: Bool {
        if case .importing = importer.phase { return true }
        return false
    }

    @ViewBuilder
    private var confirmButton: some View {
        if importer.phase == .finished {
            Button(t("Done")) { dismiss() }
        } else {
            Button(t("Import")) {
                Task { await importer.runImport() }
            }
            .disabled(!importer.canImport)
        }
    }

    @ViewBuilder
    private var content: some View {
        switch importer.phase {
        case .idle, .scanning:
            VStack(spacing: 12) {
                ProgressView()
                Text(t("Looking for browsers…")).foregroundStyle(.secondary)
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity)
        case .ready:
            choices
        case .importing(let done, let total, let current):
            progress(done: done, total: total, current: current)
        case .finished:
            result
        }
    }

    // MARK: Choices

    private var choices: some View {
        Form {
            if importer.sources.isEmpty {
                Section {
                    ContentUnavailableView(
                        t("No Other Browsers Found"), systemImage: "globe",
                        description: Text(t("Axion looks for Safari, Chrome, Brave, Edge, Firefox and other browsers in your home folder.")))
                }
            } else {
                Section(t("Browsers")) {
                    ForEach(importer.sources) { source in
                        sourceRow(source)
                    }
                }
                Section {
                    Toggle(t("Bookmarks"), isOn: itemBinding(.bookmarks))
                    Toggle(t("History"), isOn: itemBinding(.history))
                } header: {
                    Text(t("Import"))
                } footer: {
                    Text(t("Bookmarks already in Axion are kept as they are. Safari's Reading List comes with the bookmarks."))
                }
            }
            if importer.blockedByFullDiskAccess {
                fullDiskAccessNotice
            }
            Section {
                Text(t("Passwords are not imported here. Export them from the other browser as a CSV file and import that file in Passwords."))
                    .font(.caption)
                    .foregroundStyle(.secondary)
            }
        }
    }

    private func sourceRow(_ source: ImportSource) -> some View {
        Toggle(isOn: sourceBinding(source)) {
            VStack(alignment: .leading, spacing: 2) {
                Text(source.label)
                if source.needsFullDiskAccess {
                    Text(t("macOS blocks this browser's data."))
                        .font(.caption)
                        .foregroundStyle(.orange)
                } else if let holdings = ImportSummary.holdings(of: source, t: { t($0) }) {
                    Text(holdings)
                        .font(.caption)
                        .foregroundStyle(.secondary)
                }
            }
        }
        .disabled(source.needsFullDiskAccess)
    }

    private var fullDiskAccessNotice: some View {
        Section {
            Label(
                t("Safari's data is protected by macOS. Allow Axion under Privacy & Security > Full Disk Access, then check again."),
                systemImage: "lock.shield")
            #if os(macOS)
                HStack {
                    Button(t("Open Privacy & Security")) {
                        if let url = FullDiskAccess.settingsURL { NSWorkspace.shared.open(url) }
                    }
                    Button(t("Check Again")) {
                        Task { await importer.scan() }
                    }
                }
            #endif
        }
    }

    private func sourceBinding(_ source: ImportSource) -> Binding<Bool> {
        Binding(
            get: { importer.selectedIDs.contains(source.id) },
            set: { on in
                if on {
                    importer.selectedIDs.insert(source.id)
                } else {
                    importer.selectedIDs.remove(source.id)
                }
            })
    }

    private func itemBinding(_ item: ImportItems) -> Binding<Bool> {
        Binding(
            get: { importer.items.contains(item) },
            set: { on in
                if on {
                    importer.items.insert(item)
                } else {
                    importer.items.remove(item)
                }
            })
    }

    // MARK: Progress and result

    private func progress(done: Int, total: Int, current: String) -> some View {
        VStack(spacing: 14) {
            ProgressView(value: Double(done), total: Double(max(total, 1)))
                .frame(maxWidth: 280)
            Text(
                t("Importing {name} ({done} of {total})…")
                    .replacingOccurrences(of: "{name}", with: current)
                    .replacingOccurrences(of: "{done}", with: String(done + 1))
                    .replacingOccurrences(of: "{total}", with: String(total))
            )
            .foregroundStyle(.secondary)
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
    }

    private var result: some View {
        Form {
            Section {
                ForEach(ImportSummary.lines(importer.counts, t: { t($0) }), id: \.self) { line in
                    Label(line, systemImage: "checkmark.circle")
                }
            }
            if importer.blockedByFullDiskAccess {
                fullDiskAccessNotice
            }
            if !importer.failures.isEmpty || !importer.counts.warnings.isEmpty {
                Section(t("Problems")) {
                    ForEach(importer.failures + importer.counts.warnings, id: \.self) { problem in
                        Label(problem, systemImage: "exclamationmark.triangle")
                            .foregroundStyle(.orange)
                    }
                }
            }
            Section {
                Button(t("Import More…")) { importer.chooseAgain() }
            }
        }
    }
}
