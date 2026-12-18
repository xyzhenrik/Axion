import AxionKit
import SwiftUI
import UniformTypeIdentifiers

#if os(macOS)
    import AppKit
#else
    import UIKit
#endif

// MARK: - Drag, files, helpers

extension BookmarkDrag: Transferable {
    public static var transferRepresentation: some TransferRepresentation {
        CodableRepresentation(contentType: .json)
    }
}

/// A bookmarks file for the export (Netscape HTML).
struct BookmarksFile: FileDocument {
    static var readableContentTypes: [UTType] { [.html] }
    static var writableContentTypes: [UTType] { [.html] }

    var text: String

    init(text: String) {
        self.text = text
    }

    init(configuration: ReadConfiguration) throws {
        guard let data = configuration.file.regularFileContents else { throw CocoaError(.fileReadCorruptFile) }
        text = String(decoding: data, as: UTF8.self)
    }

    func fileWrapper(configuration: WriteConfiguration) throws -> FileWrapper {
        FileWrapper(regularFileWithContents: Data(text.utf8))
    }
}

func copyTextToPasteboard(_ text: String) {
    #if os(macOS)
        NSPasteboard.general.clearContents()
        NSPasteboard.general.setString(text, forType: .string)
    #else
        UIPasteboard.general.string = text
    #endif
}

/// What the Bookmarks list does for its rows (the recursive folder views get it as one value).
struct BookmarkListActions {
    var open: (Bookmark) -> Void
    var openInNewTab: (Bookmark) -> Void
    var openInPrivateTab: (Bookmark) -> Void
    var edit: (Bookmark) -> Void
    var move: (Bookmark) -> Void
    var delete: (Bookmark) -> Void
    var openAll: (String) -> Void
    var newFolder: (String) -> Void
    var renameFolder: (String) -> Void
    var moveFolder: (String) -> Void
    var deleteFolder: (String) -> Void
    /// Dropped bookmarks and folders, the target folder, and the bookmark they go in front of.
    var drop: ([BookmarkDrag], String, Int64?) -> Bool
    /// `onMove` of a folder's bookmarks: the list, source, destination, the folder.
    var reorder: ([Bookmark], IndexSet, Int, String) -> Void
}

// MARK: - The panel

/// Quick Access › Bookmarks: the folders as an outline (Favourites on top, the start page's
/// bookmarks), search, add / edit / move / delete, folders (new, rename, move, delete, "Open All
/// in Tabs"), drag and drop (a row onto a folder or in front of another bookmark; `onMove` in
/// edit mode on the iPhone), and import / export of Netscape bookmark files.
struct BookmarksView: View {
    let model: BrowserModel
    let dismiss: () -> Void
    @Environment(\.localizer) private var t

    @State private var query = ""
    @State private var expanded: Set<String> = []
    @State private var editDraft: AddBookmarkDraft?
    @State private var moving: MoveRequest?
    @State private var prompt: FolderPrompt?
    @State private var promptName = ""
    @State private var deletingFolder: String?
    @State private var importing = false
    @State private var exporting = false
    @State private var exportFile = BookmarksFile(text: "")
    @State private var notice: String?

    /// A move the "Move to…" sheet asks for.
    enum MoveRequest: Identifiable {
        case bookmark(Bookmark)
        case folder(String)

        var id: String {
            switch self {
            case .bookmark(let bookmark): "bookmark-\(bookmark.id)"
            case .folder(let path): "folder-\(path)"
            }
        }
    }

    /// A name asked for in an alert.
    enum FolderPrompt {
        case newFolder(parent: String)
        case rename(path: String)
    }

    private var trimmedQuery: String {
        query.trimmingCharacters(in: .whitespacesAndNewlines)
    }

    var body: some View {
        let tree = model.bookmarkTree
        Group {
            if !trimmedQuery.isEmpty {
                searchResults(tree)
            } else if model.bookmarks.isEmpty && tree.folders.isEmpty {
                ContentUnavailableView {
                    Label(t("No Bookmarks"), systemImage: "book")
                } description: {
                    Text(t("Bookmarks you add appear here."))
                }
            } else {
                outline(tree)
            }
        }
        .listSearchable(text: $query, prompt: t("Search Bookmarks"))
        .toolbar { toolbar(tree) }
        .sheet(item: $editDraft) { draft in
            BookmarkEditSheet(model: model, draft: draft)
                .environment(\.localizer, t)
        }
        .sheet(item: $moving) { request in
            BookmarkMoveSheet(model: model, request: request)
                .environment(\.localizer, t)
        }
        .alert(promptTitle, isPresented: promptShown) {
            TextField(t("Name"), text: $promptName)
            Button(promptButton) { commitPrompt() }
            Button(t("Cancel"), role: .cancel) {}
        }
        .confirmationDialog(
            t("Delete Folder?"), isPresented: deleteShown, titleVisibility: .visible, presenting: deletingFolder
        ) { path in
            Button(t("Delete"), role: .destructive) { model.deleteBookmarkFolder(path) }
            Button(t("Cancel"), role: .cancel) {}
        } message: { path in
            Text(
                t("The folder and its {n} bookmarks are deleted.")
                    .replacingOccurrences(of: "{n}", with: String(tree.bookmarkCount(in: path))))
        }
        .fileImporter(isPresented: $importing, allowedContentTypes: [.html, .json]) { result in
            importFile(result)
        }
        .fileExporter(
            isPresented: $exporting, document: exportFile, contentType: .html,
            defaultFilename: "axion-bookmarks"
        ) { result in
            if case .failure(let error) = result { model.errorMessage = error.localizedDescription }
        }
        .alert(t("Import Bookmarks"), isPresented: noticeShown, presenting: notice) { _ in
            Button(t("OK")) {}
        } message: { text in
            Text(text)
        }
    }

    // MARK: Toolbar

    @ToolbarContentBuilder
    private func toolbar(_ tree: BookmarkTree) -> some ToolbarContent {
        #if os(iOS)
            ToolbarItem(placement: .topBarLeading) {
                EditButton()
            }
        #endif
        ToolbarItem(placement: .primaryAction) {
            Menu {
                Button {
                    ask(.newFolder(parent: ""))
                } label: {
                    Label(t("New Folder"), systemImage: "folder.badge.plus")
                }
                Button {
                    editDraft = model.draftForSelectedPage()
                } label: {
                    Label(t("Add Bookmark"), systemImage: "book")
                }
                .disabled(!model.canAddBookmark)
                Divider()
                Button {
                    importing = true
                } label: {
                    Label(t("Import Bookmarks…"), systemImage: "square.and.arrow.down")
                }
                Button {
                    exportBookmarks()
                } label: {
                    Label(t("Export Bookmarks…"), systemImage: "square.and.arrow.up")
                }
                .disabled(model.bookmarks.isEmpty)
            } label: {
                Label(t("More"), systemImage: "ellipsis.circle")
            }
        }
    }

    // MARK: Lists

    private func outline(_ tree: BookmarkTree) -> some View {
        List {
            Section {
                BookmarkFolderContents(folder: "", tree: tree, actions: actions(tree), expanded: $expanded)
            } header: {
                favouritesHeader(tree)
            }
        }
    }

    private func favouritesHeader(_ tree: BookmarkTree) -> some View {
        Label(t("Favourites"), systemImage: "star")
            .contentShape(.rect)
            .dropDestination(for: BookmarkDrag.self) { items, _ in
                model.handleDrop(items, into: "")
            }
            .contextMenu {
                Button(t("Open All in Tabs")) { openAll("", tree) }
                    .disabled(tree.openableBookmarks(in: "").isEmpty)
                Button(t("New Folder")) { ask(.newFolder(parent: "")) }
            }
    }

    private func searchResults(_ tree: BookmarkTree) -> some View {
        let found = tree.search(trimmedQuery)
        let rowActions = actions(tree)
        return Group {
            if found.isEmpty {
                ContentUnavailableView.search(text: trimmedQuery)
            } else {
                List {
                    ForEach(found) { bookmark in
                        BookmarkRow(bookmark: bookmark, showsFolder: true, actions: rowActions)
                    }
                }
            }
        }
    }

    // MARK: Actions

    private func actions(_ tree: BookmarkTree) -> BookmarkListActions {
        BookmarkListActions(
            open: { bookmark in
                if let url = URL(string: bookmark.url) { model.open(url) }
                dismiss()
            },
            openInNewTab: { bookmark in
                if let url = URL(string: bookmark.url) { model.newTab(url: url) }
                dismiss()
            },
            openInPrivateTab: { bookmark in
                if let url = URL(string: bookmark.url) { model.newPrivateTab(url: url) }
                dismiss()
            },
            edit: { bookmark in
                editDraft = AddBookmarkDraft(
                    existingID: bookmark.id, title: bookmark.title, url: bookmark.url, folder: bookmark.folderPath)
            },
            move: { moving = .bookmark($0) },
            delete: { model.removeBookmark($0) },
            openAll: { openAll($0, tree) },
            newFolder: { ask(.newFolder(parent: $0)) },
            renameFolder: { ask(.rename(path: $0)) },
            moveFolder: { moving = .folder($0) },
            deleteFolder: { path in
                // An empty folder goes without asking.
                if tree.bookmarkCount(in: path) == 0 {
                    model.deleteBookmarkFolder(path)
                } else {
                    deletingFolder = path
                }
            },
            drop: { items, folder, before in
                model.handleDrop(items, into: folder, before: before)
            },
            reorder: { list, source, destination, folder in
                model.reorderBookmarks(list, source: source, destination: destination, in: folder)
            })
    }

    private func openAll(_ folder: String, _ tree: BookmarkTree) {
        model.openAllInTabs(tree.openableBookmarks(in: folder))
        dismiss()
    }

    // MARK: Folder names

    private var promptShown: Binding<Bool> {
        Binding(get: { prompt != nil }, set: { if !$0 { prompt = nil } })
    }

    private var deleteShown: Binding<Bool> {
        Binding(get: { deletingFolder != nil }, set: { if !$0 { deletingFolder = nil } })
    }

    private var noticeShown: Binding<Bool> {
        Binding(get: { notice != nil }, set: { if !$0 { notice = nil } })
    }

    private var promptTitle: String {
        switch prompt {
        case .rename: t("Rename Folder")
        default: t("New Folder")
        }
    }

    private var promptButton: String {
        switch prompt {
        case .rename: t("Rename")
        default: t("Create")
        }
    }

    private func ask(_ kind: FolderPrompt) {
        if case .rename(let path) = kind {
            promptName = BookmarkPath.name(path)
        } else {
            promptName = ""
        }
        prompt = kind
    }

    private func commitPrompt() {
        let name = promptName.trimmingCharacters(in: .whitespacesAndNewlines)
        guard let kind = prompt, !name.isEmpty else { return }
        switch kind {
        case .newFolder(let parent):
            if let path = model.createBookmarkFolder(parent: parent, name: name) {
                expanded.insert(parent)
                expanded.insert(path)
            }
        case .rename(let path):
            if let renamed = model.renameBookmarkFolder(path, to: name) {
                // The folder stays open under its new name.
                if expanded.remove(path) != nil { expanded.insert(renamed) }
            }
        }
    }

    // MARK: Import and export

    private func exportBookmarks() {
        guard let html = model.exportBookmarksHTML() else { return }
        exportFile = BookmarksFile(text: html)
        exporting = true
    }

    private func importFile(_ result: Result<URL, Error>) {
        switch result {
        case .failure(let error):
            model.errorMessage = error.localizedDescription
        case .success(let url):
            let scoped = url.startAccessingSecurityScopedResource()
            defer { if scoped { url.stopAccessingSecurityScopedResource() } }
            do {
                let data = try Data(contentsOf: url)
                guard let counts = model.importBookmarks(text: String(decoding: data, as: UTF8.self)) else { return }
                notice = importSummary(counts)
            } catch {
                model.errorMessage = error.localizedDescription
            }
        }
    }

    private func importSummary(_ counts: BookmarkImportResult) -> String {
        if counts.added == 0 {
            return t("Nothing new to import; {n} already existed.")
                .replacingOccurrences(of: "{n}", with: String(counts.existing))
        }
        let format = counts.added == 1 ? t("Imported {n} bookmark.") : t("Imported {n} bookmarks.")
        return format.replacingOccurrences(of: "{n}", with: String(counts.added))
    }
}

// MARK: - Rows

/// A folder's contents: its subfolders (as disclosure groups, each with these views again), then
/// its bookmarks in their order.
private struct BookmarkFolderContents: View {
    let folder: String
    let tree: BookmarkTree
    let actions: BookmarkListActions
    @Binding var expanded: Set<String>
    @Environment(\.localizer) private var t

    var body: some View {
        let subfolders = tree.subfolders(of: folder)
        let items = tree.bookmarks(in: folder)
        ForEach(subfolders) { sub in
            DisclosureGroup(isExpanded: isExpanded(sub.path)) {
                BookmarkFolderContents(folder: sub.path, tree: tree, actions: actions, expanded: $expanded)
            } label: {
                BookmarkFolderLabel(
                    folder: sub, count: tree.bookmarkCount(in: sub.path),
                    hasWebPages: !tree.openableBookmarks(in: sub.path).isEmpty, actions: actions)
            }
        }
        ForEach(items) { bookmark in
            BookmarkRow(bookmark: bookmark, showsFolder: false, actions: actions)
        }
        .onMove { source, destination in
            actions.reorder(items, source, destination, folder)
        }
        if subfolders.isEmpty && items.isEmpty && !folder.isEmpty {
            Text(t("Empty"))
                .foregroundStyle(.secondary)
        }
    }

    private func isExpanded(_ path: String) -> Binding<Bool> {
        Binding(
            get: { expanded.contains(path) },
            set: { open in
                if open { expanded.insert(path) } else { expanded.remove(path) }
            })
    }
}

private struct BookmarkFolderLabel: View {
    let folder: BookmarkFolder
    let count: Int
    let hasWebPages: Bool
    let actions: BookmarkListActions
    @Environment(\.localizer) private var t

    init(folder: BookmarkFolder, count: Int, hasWebPages: Bool, actions: BookmarkListActions) {
        self.folder = folder
        self.count = count
        self.hasWebPages = hasWebPages
        self.actions = actions
    }

    var body: some View {
        HStack {
            Label(folder.name, systemImage: "folder")
            Spacer(minLength: 0)
            Text(String(count))
                .font(.caption)
                .foregroundStyle(.secondary)
        }
        .contentShape(.rect)
        .draggable(BookmarkDrag.folder(folder.path))
        .dropDestination(for: BookmarkDrag.self) { items, _ in
            actions.drop(items, folder.path, nil)
        }
        .contextMenu {
            Button(t("Open All in Tabs")) { actions.openAll(folder.path) }
                .disabled(!hasWebPages)
            Divider()
            Button(t("New Folder")) { actions.newFolder(folder.path) }
            Button(t("Rename…")) { actions.renameFolder(folder.path) }
            Button(t("Move to…")) { actions.moveFolder(folder.path) }
            Divider()
            Button(t("Delete"), role: .destructive) { actions.deleteFolder(folder.path) }
        }
    }
}

private struct BookmarkRow: View {
    let bookmark: Bookmark
    /// Search results show the folder too.
    let showsFolder: Bool
    let actions: BookmarkListActions
    @Environment(\.localizer) private var t

    var body: some View {
        Button {
            actions.open(bookmark)
        } label: {
            HStack(spacing: 8) {
                FaviconView(address: bookmark.url, size: 18)
                VStack(alignment: .leading, spacing: 1) {
                    Text(bookmark.displayTitle).lineLimit(1)
                    Text(detail)
                        .font(.caption)
                        .foregroundStyle(.secondary)
                        .lineLimit(1)
                        .truncationMode(.middle)
                }
                Spacer(minLength: 0)
            }
            .contentShape(.rect)
        }
        .buttonStyle(.plain)
        .help(bookmark.url)
        .draggable(BookmarkDrag.bookmark(bookmark.id))
        // Dropped on a bookmark: in front of it, in its folder.
        .dropDestination(for: BookmarkDrag.self) { items, _ in
            actions.drop(items, bookmark.folderPath, bookmark.id)
        }
        .contextMenu {
            Button(t("Open")) { actions.open(bookmark) }
            Button(t("Open in New Tab")) { actions.openInNewTab(bookmark) }
            if LinkMenuPlan.make(address: bookmark.url).canOpenPrivately {
                Button(t("Open in Private Tab")) { actions.openInPrivateTab(bookmark) }
            }
            Button(t("Copy Link")) { copyTextToPasteboard(bookmark.url) }
            if let url = LinkMenuPlan.make(address: bookmark.url).url {
                ShareLink(item: url) { Text(t("Share")) }
            }
            Divider()
            Button(t("Edit…")) { actions.edit(bookmark) }
            Button(t("Move to…")) { actions.move(bookmark) }
            Divider()
            Button(t("Delete"), role: .destructive) { actions.delete(bookmark) }
        }
        .swipeActions {
            Button(t("Delete"), role: .destructive) { actions.delete(bookmark) }
            Button(t("Edit")) { actions.edit(bookmark) }
                .tint(.accentColor)
        }
        .swipeActions(edge: .leading) {
            Button(t("Move to…")) { actions.move(bookmark) }
                .tint(.indigo)
        }
    }

    private var detail: String {
        guard showsFolder, !bookmark.folderPath.isEmpty else { return bookmark.url }
        return "\(bookmark.folderPath) - \(bookmark.url)"
    }
}

// MARK: - Sheets

/// The folders as picker entries: Favourites, then every folder indented by its depth.
private struct FolderPickerEntries: View {
    let tree: BookmarkTree
    let excluding: String?
    @Environment(\.localizer) private var t

    var body: some View {
        Text(t("Favourites")).tag("")
        ForEach(tree.options(excluding: excluding)) { folder in
            Text(String(repeating: "\u{2003}", count: folder.depth - 1) + folder.name).tag(folder.path)
        }
    }
}

/// Add Bookmark and Edit Bookmark: title, address and folder (Favourites or any folder, with a
/// button for a new one). Command-D (the keymap's "bookmark_page"), the toolbar's bookmark button
/// and the iPhone's More menu open it for the selected page.
public struct BookmarkEditSheet: View {
    let model: BrowserModel
    @State private var draft: AddBookmarkDraft
    @State private var naming = false
    @State private var newFolderName = ""
    @Environment(\.dismiss) private var dismiss
    @Environment(\.localizer) private var t

    public init(model: BrowserModel, draft: AddBookmarkDraft) {
        self.model = model
        _draft = State(initialValue: draft)
    }

    public var body: some View {
        NavigationStack {
            Form {
                Section {
                    TextField(t("Title"), text: $draft.title)
                    TextField(t("Address"), text: $draft.url)
                        .autocorrectionDisabled()
                        #if os(iOS)
                            .textInputAutocapitalization(.never)
                            .keyboardType(.URL)
                        #endif
                }
                Section {
                    Picker(t("Folder"), selection: $draft.folder) {
                        FolderPickerEntries(tree: model.bookmarkTree, excluding: nil)
                    }
                    Button(t("New Folder…")) {
                        newFolderName = ""
                        naming = true
                    }
                }
                if let id = draft.existingID {
                    Section {
                        Button(t("Remove Bookmark"), role: .destructive) {
                            if let bookmark = model.bookmarks.first(where: { $0.id == id }) {
                                model.removeBookmark(bookmark)
                            }
                            dismiss()
                        }
                    }
                }
            }
            .formStyle(.grouped)
            .navigationTitle(draft.existingID == nil ? t("Add Bookmark") : t("Edit Bookmark"))
            #if os(iOS)
                .navigationBarTitleDisplayMode(.inline)
            #endif
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button(t("Cancel")) { dismiss() }
                }
                ToolbarItem(placement: .confirmationAction) {
                    Button(draft.existingID == nil ? t("Add") : t("Save")) {
                        if model.saveBookmark(draft) { dismiss() }
                    }
                    .disabled(!draft.isValid)
                }
            }
            .alert(t("New Folder"), isPresented: $naming) {
                TextField(t("Name"), text: $newFolderName)
                Button(t("Create")) {
                    let name = newFolderName.trimmingCharacters(in: .whitespacesAndNewlines)
                    if !name.isEmpty,
                        let path = model.createBookmarkFolder(parent: draft.folder, name: name)
                    {
                        draft.folder = path
                    }
                }
                Button(t("Cancel"), role: .cancel) {}
            }
        }
        #if os(macOS)
            .frame(minWidth: 380, idealWidth: 420, minHeight: 280)
        #endif
    }
}

/// "Move to…" for a bookmark or a folder: Favourites and every folder, the folder it is in marked;
/// a folder cannot go into itself or one of its own subfolders (those are not listed).
private struct BookmarkMoveSheet: View {
    let model: BrowserModel
    let request: BookmarksView.MoveRequest
    @Environment(\.dismiss) private var dismiss
    @Environment(\.localizer) private var t

    var body: some View {
        let tree = model.bookmarkTree
        NavigationStack {
            List {
                destination(t("Favourites"), path: "", depth: 0, systemImage: "star", tree: tree)
                ForEach(tree.options(excluding: movingFolder)) { folder in
                    destination(folder.name, path: folder.path, depth: folder.depth, systemImage: "folder", tree: tree)
                }
            }
            .navigationTitle(t("Move to…"))
            #if os(iOS)
                .navigationBarTitleDisplayMode(.inline)
            #endif
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button(t("Cancel")) { dismiss() }
                }
            }
        }
        #if os(macOS)
            .frame(minWidth: 340, idealWidth: 380, minHeight: 320, idealHeight: 420)
        #endif
    }

    /// The folder being moved (nil for a bookmark).
    private var movingFolder: String? {
        if case .folder(let path) = request { return path }
        return nil
    }

    private var currentFolder: String {
        switch request {
        case .bookmark(let bookmark): bookmark.folderPath
        case .folder(let path): BookmarkPath.parent(path)
        }
    }

    private func destination(_ title: String, path: String, depth: Int, systemImage: String, tree: BookmarkTree)
        -> some View
    {
        let allowed: Bool
        switch request {
        case .bookmark: allowed = true
        case .folder(let moving): allowed = tree.canMoveFolder(moving, into: path) || path == currentFolder
        }
        return Button {
            switch request {
            case .bookmark(let bookmark):
                if path != bookmark.folderPath { model.moveBookmark(bookmark, toFolder: path) }
            case .folder(let moving):
                if path != currentFolder { model.moveBookmarkFolder(moving, into: path) }
            }
            dismiss()
        } label: {
            HStack {
                Label(title, systemImage: systemImage)
                    .padding(.leading, CGFloat(max(depth - 1, 0)) * 16)
                Spacer(minLength: 0)
                if path == currentFolder {
                    Image(systemName: "checkmark").foregroundStyle(.secondary)
                }
            }
            .contentShape(.rect)
        }
        .buttonStyle(.plain)
        .disabled(!allowed)
    }
}

// MARK: - The sheet of the window

private struct AddBookmarkSheetModifier: ViewModifier {
    @Bindable var model: BrowserModel
    @Environment(\.localizer) private var t

    func body(content: Content) -> some View {
        content.sheet(item: $model.addBookmarkDraft) { draft in
            BookmarkEditSheet(model: model, draft: draft)
                .environment(\.localizer, t)
        }
    }
}

extension View {
    /// Presents the Add Bookmark sheet when `model.addBookmarkDraft` is set (`beginAddBookmark()`).
    public func addBookmarkSheet(_ model: BrowserModel) -> some View {
        modifier(AddBookmarkSheetModifier(model: model))
    }
}
