import AxionKit
import SwiftUI
import UniformTypeIdentifiers

/// The Passwords sheet (Quick Access › Passwords): locked, it offers the system's unlock (Face
/// ID, Touch ID or the passcode, named after what the device has); unlocked, the saved logins
/// with their sites' icons, search, add, edit, delete, reveal and copy (the clipboard clears
/// itself after `passwords.clear_clipboard_seconds`), the password generator and importing a
/// desktop Axion export or another browser's CSV, an encrypted export of everything, the
/// password check (weak, reused and commonly used passwords, computed on the device), and the
/// other kinds of items the desktop's vault holds: payment cards, addresses and secure notes.
/// Lists never hold secrets: a password is read from the vault only when shown, copied or
/// edited, and a card's number and security code only after the system asked the user again.
public struct PasswordsView: View {
    @Bindable var store: VaultStore
    @Environment(\.localizer) private var t
    @State private var adding = false
    @State private var importing = false
    @State private var exportFile: Data?
    @State private var exportPassword = ""
    @State private var asksExportPassword = false
    @State private var importResult: String?
    @State private var confirmsDeletingLost = false
    @State private var addingItem: VaultItemEditor.Start?
    @State private var checking = false
    @State private var warnsAboutExport = false
    @State private var asksExportPassword2 = false
    @State private var exportEncryptionPassword = ""
    @State private var exportDocument: PasswordExportDocument?
    @State private var savesExport = false

    public init(store: VaultStore) {
        _store = Bindable(store)
    }

    public var body: some View {
        content
            .toolbar {
                if store.state == .unlocked {
                    ToolbarItem(placement: .primaryAction) {
                        Button {
                            startAdding()
                        } label: {
                            Label(addTitle, systemImage: "plus")
                        }
                    }
                    ToolbarItem(placement: .primaryAction) {
                        Menu {
                            Button(t("Password Check…")) { checking = true }
                            Divider()
                            Button(t("Import Passwords…")) { importing = true }
                            Button(t("Export Passwords…")) { warnsAboutExport = true }
                            Divider()
                            Button(t("Lock Passwords")) { store.lock() }
                        } label: {
                            Label(t("More"), systemImage: "ellipsis.circle")
                        }
                    }
                }
            }
            .sheet(isPresented: $adding) {
                PasswordEditor(store: store, entry: nil, initial: PasswordDraft()) { adding = false }
                    .environment(\.localizer, t)
            }
            .sheet(item: $addingItem) { start in
                VaultItemEditor(store: store, item: nil, start: start) { addingItem = nil }
                    .environment(\.localizer, t)
            }
            .sheet(isPresented: $checking) {
                PasswordCheckView(store: store) { checking = false }
                    .environment(\.localizer, t)
            }
            .confirmationDialog(
                t("Export your passwords?"), isPresented: $warnsAboutExport, titleVisibility: .visible
            ) {
                Button(t("Continue")) { asksExportPassword2 = true }
                Button(t("Cancel"), role: .cancel) {}
            } message: {
                Text(
                    t(
                        "The file holds all your passwords, cards, addresses and notes, encrypted with a password you choose now. Anyone with the file and that password can read them. Keep both safe."
                    ))
            }
            .alert(t("Password for the Export"), isPresented: $asksExportPassword2) {
                SecureField(t("Password"), text: $exportEncryptionPassword)
                Button(t("Export")) { makeExport() }
                Button(t("Cancel"), role: .cancel) { exportEncryptionPassword = "" }
            } message: {
                Text(t("You need this password to restore the passwords from the file."))
            }
            .fileImporter(
                isPresented: $importing, allowedContentTypes: [.json, .commaSeparatedText, .plainText, .data]
            ) { result in
                if case .success(let url) = result { readImport(url) }
            }
            .alert(t("Password of the Export"), isPresented: $asksExportPassword) {
                SecureField(t("Password"), text: $exportPassword)
                Button(t("Import")) { importExport() }
                Button(t("Cancel"), role: .cancel) {
                    exportFile = nil
                    exportPassword = ""
                }
            } message: {
                Text(t("The account password the export was made with on the computer."))
            }
            .alert(
                importResult ?? "", isPresented: Binding(get: { importResult != nil }, set: { if !$0 { importResult = nil } })
            ) {
                Button(t("OK")) { importResult = nil }
            }
            .confirmationDialog(
                t("Delete the passwords on this device?"), isPresented: $confirmsDeletingLost, titleVisibility: .visible
            ) {
                Button(t("Delete Passwords"), role: .destructive) { store.deleteLostVault() }
                Button(t("Cancel"), role: .cancel) {}
            } message: {
                Text(t("They can't be unlocked any more. This can't be undone."))
            }
            .onAppear { store.lockIfIdle() }
    }

    @ViewBuilder
    private var content: some View {
        switch store.state {
        case .locked: locked
        case .lostSecret: lost
        case .unlocked: list
        }
    }

    // MARK: Locked

    private var locked: some View {
        ContentUnavailableView {
            Label(t("Passwords Is Locked"), systemImage: "lock.fill")
        } description: {
            VStack(spacing: 6) {
                if store.unlockMethod == .unavailable {
                    Text(t("Set a device passcode to use Passwords."))
                } else {
                    Text(t("Unlock to see and edit your saved passwords."))
                }
                if let problem = store.problem {
                    Text(describe(problem)).foregroundStyle(.red)
                }
            }
        } actions: {
            if store.unlockMethod != .unavailable {
                Button {
                    Task { await store.unlock(reason: t("Unlock your saved passwords")) }
                } label: {
                    Label(unlockTitle, systemImage: unlockSymbol)
                }
                .buttonStyle(.borderedProminent)
                .disabled(store.isUnlocking)
            }
        }
    }

    /// The system's name for what the device unlocks with.
    private var unlockTitle: String {
        switch store.unlockMethod {
        case .faceID: return t("Unlock with Face ID")
        case .touchID: return t("Unlock with Touch ID")
        case .opticID: return t("Unlock with Optic ID")
        case .passcode, .unavailable:
            #if os(macOS)
                return t("Unlock with Password")
            #else
                return t("Unlock with Passcode")
            #endif
        }
    }

    private var unlockSymbol: String {
        switch store.unlockMethod {
        case .faceID: "faceid"
        case .touchID: "touchid"
        case .opticID: "opticid"
        case .passcode, .unavailable: "lock.open"
        }
    }

    private var lost: some View {
        ContentUnavailableView {
            Label(t("Passwords Can't Be Unlocked"), systemImage: "lock.trianglebadge.exclamationmark")
        } description: {
            Text(
                t(
                    "The key to the passwords on this device is gone (for example, the device passcode was turned off), so they can't be read any more."
                ))
        } actions: {
            Button(t("Delete Passwords and Start Over"), role: .destructive) { confirmsDeletingLost = true }
        }
    }

    // MARK: Unlocked

    private var addTitle: String {
        switch store.selectedKind {
        case .login: t("Add Password")
        case .card: t("Add Card")
        case .address: t("Add Address")
        case .note: t("Add Secure Note")
        }
    }

    private func startAdding() {
        if let start = VaultItemEditor.Start.empty(store.selectedKind) {
            addingItem = start
        } else {
            adding = true
        }
    }

    /// The vault's own file format, encrypted with the password the user just chose. The user is
    /// asked once more (Face ID, Touch ID or the passcode) before the file is made.
    private func makeExport() {
        let password = exportEncryptionPassword
        exportEncryptionPassword = ""
        Task {
            guard await store.confirmUser(reason: t("Export your passwords")),
                let data = store.exportEncrypted(password: password)
            else { return }
            exportDocument = PasswordExportDocument(data: data)
            savesExport = true
        }
    }

    private var kindPicker: some View {
        Picker(t("Show"), selection: $store.selectedKind) {
            ForEach(VaultKind.allCases) { kind in
                Text(vaultKindTitle(kind, t)).tag(kind)
            }
        }
        .pickerStyle(.segmented)
        .controlAccent()
        .labelsHidden()
    }

    private var itemRows: some View {
        ForEach(store.items) { item in
            NavigationLink {
                VaultItemDetail(store: store, item: item)
                    .environment(\.localizer, t)
            } label: {
                HStack(spacing: 10) {
                    Image(systemName: vaultSymbol(item.kind))
                        .frame(width: 22)
                        .foregroundStyle(.secondary)
                    VStack(alignment: .leading, spacing: 1) {
                        Text(item.title).lineLimit(1)
                        if !item.subtitle.isEmpty {
                            Text(item.subtitle).font(.caption).foregroundStyle(.secondary).lineLimit(1)
                        }
                    }
                    Spacer(minLength: 0)
                }
                .contentShape(.rect)
            }
            .swipeActions {
                Button(t("Delete"), role: .destructive) { store.delete(item) }
            }
        }
    }

    private var list: some View {
        List {
            Section { kindPicker }
                .listRowBackground(Color.clear)
            if let problem = store.problem {
                Text(describe(problem)).foregroundStyle(.red)
            }
            if store.selectedKind != .login { itemRows }
            ForEach(store.selectedKind == .login ? store.entries : []) { entry in
                NavigationLink {
                    PasswordDetail(store: store, entry: entry)
                        .environment(\.localizer, t)
                } label: {
                    row(entry)
                }
                .contextMenu {
                    Button(t("Copy User Name")) { SecretPasteboard.copyPlain(entry.username) }
                    Button(t("Copy Password")) { copyPassword(entry) }
                    Button(t("Delete"), role: .destructive) { store.delete(entry) }
                }
                .swipeActions {
                    Button(t("Delete"), role: .destructive) { store.delete(entry) }
                }
            }
        }
        .listSearchable(text: $store.query, prompt: t("Search Passwords"))
        // On the list, not next to the importer: SwiftUI keeps one file panel per view.
        .fileExporter(
            isPresented: $savesExport, document: exportDocument, contentType: .json,
            defaultFilename: "Axion Passwords"
        ) { _ in
            exportDocument = nil
        }
        .overlay {
            if (store.selectedKind == .login ? store.entries.isEmpty : store.items.isEmpty) {
                if store.query.isEmpty {
                    ContentUnavailableView {
                        Label(emptyTitle, systemImage: vaultSymbol(store.selectedKind))
                    } description: {
                        Text(emptyText)
                    } actions: {
                        Button(addTitle) { startAdding() }
                    }
                } else {
                    ContentUnavailableView.search(text: store.query)
                }
            }
        }
    }

    private var emptyTitle: String {
        switch store.selectedKind {
        case .login: t("No Passwords Saved")
        case .card: t("No Cards Saved")
        case .address: t("No Addresses Saved")
        case .note: t("No Secure Notes Saved")
        }
    }

    private var emptyText: String {
        switch store.selectedKind {
        case .login: t("Passwords you save when you sign in to websites appear here.")
        case .card: t("Payment cards you add appear here. Their numbers stay hidden until you unlock them.")
        case .address: t("Addresses you add appear here.")
        case .note: t("Notes you add appear here, encrypted like your passwords.")
        }
    }

    /// The site's icon, its host and the user name.
    private func row(_ entry: PasswordEntry) -> some View {
        HStack(spacing: 10) {
            FaviconView(address: entry.address, size: 22)
            VStack(alignment: .leading, spacing: 1) {
                Text(entry.host).lineLimit(1)
                Text(entry.username.isEmpty ? t("No User Name") : entry.username)
                    .font(.caption)
                    .foregroundStyle(.secondary)
                    .lineLimit(1)
            }
            Spacer(minLength: 0)
        }
        .contentShape(.rect)
        .help(entry.site)
    }

    private func copyPassword(_ entry: PasswordEntry) {
        guard let secret = store.reveal(entry) else { return }
        SecretPasteboard.copy(secret.password, clearAfter: store.clipboardClearSeconds)
    }

    // MARK: Import

    /// A CSV file is imported at once; anything else is taken for an Axion export and asks for
    /// its password.
    private func readImport(_ url: URL) {
        let scoped = url.startAccessingSecurityScopedResource()
        defer { if scoped { url.stopAccessingSecurityScopedResource() } }
        guard let data = try? Data(contentsOf: url) else {
            store.problem = .notAnExport
            return
        }
        if url.pathExtension.lowercased() == "csv" {
            guard let text = String(data: data, encoding: .utf8), let added = store.importCSV(text) else { return }
            importResult = imported(added)
        } else {
            exportFile = data
            exportPassword = ""
            asksExportPassword = true
        }
    }

    private func importExport() {
        defer {
            exportFile = nil
            exportPassword = ""
        }
        guard let data = exportFile, let added = store.importExport(data, password: exportPassword) else { return }
        importResult = imported(added)
    }

    private func imported(_ count: Int) -> String {
        t("{n} passwords imported").replacingOccurrences(of: "{n}", with: String(count))
    }

    private func describe(_ problem: VaultProblem) -> String {
        describeVaultProblem(problem, t)
    }
}

/// The interface text of a vault problem.
@MainActor
func describeVaultProblem(_ problem: VaultProblem, _ t: Localizer) -> String {
    switch problem {
    case .passcodeNotSet: return t("Set a device passcode to use Passwords.")
    case .authenticationFailed: return t("The passwords could not be unlocked. Try again.")
    case .wrongSecret: return t("The key on this device does not open these passwords.")
    case .needsPassword:
        return t("These passwords unlock with an account password. Import them from an Axion export instead.")
    case .wrongExportPassword: return t("Wrong password")
    case .notAnExport: return t("This isn't an Axion passwords export.")
    case .emptySite: return t("Enter the website.")
    case .emptyItem: return t("Enter something to save.")
    case .exportPasswordEmpty: return t("Enter a password for the export.")
    case .other(let message): return message
    }
}

/// One login: site, user name, the password (hidden until shown), notes, edit and delete.
struct PasswordDetail: View {
    let store: VaultStore
    let entry: PasswordEntry
    @Environment(\.localizer) private var t
    @Environment(\.dismiss) private var close
    @State private var secret: PasswordSecret?
    @State private var editing = false
    @State private var editDraft: PasswordDraft?
    @State private var confirmsDelete = false

    var body: some View {
        Form {
            Section {
                LabeledContent(t("Website")) {
                    HStack(spacing: 6) {
                        FaviconView(address: entry.address, size: 16)
                        Text(entry.host)
                    }
                }
                LabeledContent(t("User Name")) {
                    Text(entry.username).textSelection(.enabled)
                }
                LabeledContent(t("Password")) {
                    Text(secret?.password ?? "••••••••••")
                        .font(.body.monospaced())
                        .textSelection(.enabled)
                        .lineLimit(1)
                        .truncationMode(.middle)
                }
            }
            Section {
                Button(secret == nil ? t("Show Password") : t("Hide Password")) {
                    secret = secret == nil ? store.reveal(entry) : nil
                }
                Button(t("Copy Password")) {
                    if let read = secret ?? store.reveal(entry) {
                        SecretPasteboard.copy(read.password, clearAfter: store.clipboardClearSeconds)
                    }
                }
                Button(t("Copy User Name")) { SecretPasteboard.copyPlain(entry.username) }
            }
            if let notes = secret?.notes, !notes.isEmpty {
                Section(t("Notes")) {
                    Text(notes).textSelection(.enabled)
                }
            }
            Section {
                Button(t("Edit")) {
                    // Read when asked for, never while drawing.
                    guard let read = store.reveal(entry) else { return }
                    editDraft = PasswordDraft(
                        site: entry.site, username: entry.username, password: read.password, notes: read.notes)
                    editing = true
                }
                Button(t("Delete Password"), role: .destructive) { confirmsDelete = true }
            }
        }
        .navigationTitle(entry.host)
        .sheet(isPresented: $editing, onDismiss: { editDraft = nil }) {
            if let editDraft {
                PasswordEditor(store: store, entry: entry, initial: editDraft) {
                    editing = false
                    close()
                }
                .environment(\.localizer, t)
            }
        }
        .confirmationDialog(
            t("Delete this password?"), isPresented: $confirmsDelete, titleVisibility: .visible
        ) {
            Button(t("Delete Password"), role: .destructive) {
                store.delete(entry)
                close()
            }
            Button(t("Cancel"), role: .cancel) {}
        }
        // A shown password never outlives the view or the lock.
        .onDisappear {
            secret = nil
            if !editing { editDraft = nil }
        }
        .onChange(of: store.state) {
            if store.state != .unlocked {
                secret = nil
                close()
            }
        }
    }
}

/// Adds a login or edits one: site, user name, password (with the generator) and notes.
struct PasswordEditor: View {
    let store: VaultStore
    let entry: PasswordEntry?
    let done: () -> Void
    @State private var draft: PasswordDraft
    @State private var showsPassword = false
    @Environment(\.localizer) private var t

    init(store: VaultStore, entry: PasswordEntry?, initial: PasswordDraft, done: @escaping () -> Void) {
        self.store = store
        self.entry = entry
        self.done = done
        _draft = State(initialValue: initial)
    }

    var body: some View {
        NavigationStack {
            Form {
                Section {
                    TextField(t("Website"), text: $draft.site, prompt: Text(verbatim: "example.com"))
                        .autocorrectionDisabled()
                        #if os(iOS)
                            .textInputAutocapitalization(.never)
                            .keyboardType(.URL)
                        #endif
                    TextField(t("User Name"), text: $draft.username)
                        .autocorrectionDisabled()
                        #if os(iOS)
                            .textInputAutocapitalization(.never)
                        #endif
                    HStack {
                        Group {
                            if showsPassword {
                                TextField(t("Password"), text: $draft.password)
                            } else {
                                SecureField(t("Password"), text: $draft.password)
                            }
                        }
                        .autocorrectionDisabled()
                        #if os(iOS)
                            .textInputAutocapitalization(.never)
                        #endif
                        Button {
                            showsPassword.toggle()
                        } label: {
                            Image(systemName: showsPassword ? "eye.slash" : "eye")
                        }
                        .buttonStyle(.borderless)
                        .accessibilityLabel(showsPassword ? t("Hide Password") : t("Show Password"))
                    }
                    Button(t("Generate Password")) {
                        draft.password = store.generatePassword()
                        showsPassword = true
                    }
                }
                Section(t("Notes")) {
                    TextField(t("Notes"), text: $draft.notes, axis: .vertical)
                        .lineLimit(3...8)
                }
                if let problem = store.problem {
                    Text(describeVaultProblem(problem, t)).foregroundStyle(.red)
                }
            }
            .formStyle(.grouped)
            .navigationTitle(entry == nil ? t("Add Password") : t("Edit Password"))
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button(t("Cancel"), action: done)
                }
                ToolbarItem(placement: .confirmationAction) {
                    Button(t("Save")) { save() }
                        .disabled(draft.site.trimmingCharacters(in: .whitespaces).isEmpty)
                }
            }
        }
        #if os(macOS)
            .frame(minWidth: 420, minHeight: 380)
        #endif
        .onChange(of: store.state) {
            if store.state != .unlocked { done() }
        }
    }

    private func save() {
        let saved: Bool
        if let entry {
            saved = store.update(entry, with: draft)
        } else {
            saved = store.add(draft) != nil
        }
        if saved { done() }
    }
}
