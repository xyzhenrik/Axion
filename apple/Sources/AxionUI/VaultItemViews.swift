import AxionKit
import SwiftUI
import UniformTypeIdentifiers

/// The symbol of a kind of vault item.
func vaultSymbol(_ kind: VaultKind) -> String {
    switch kind {
    case .login: "key.fill"
    case .card: "creditcard.fill"
    case .address: "house.fill"
    case .note: "note.text"
    }
}

/// The section names of the Passwords sheet's picker.
@MainActor
func vaultKindTitle(_ kind: VaultKind, _ t: Localizer) -> String {
    switch kind {
    case .login: t("Passwords")
    case .card: t("Cards")
    case .address: t("Addresses")
    case .note: t("Secure Notes")
    }
}

/// One card, address or secure note: its details (a card's number and security code only after
/// the system asked the user again), edit and delete.
struct VaultItemDetail: View {
    let store: VaultStore
    let item: VaultItem
    @Environment(\.localizer) private var t
    @Environment(\.dismiss) private var close
    @State private var card: CardDraft?
    @State private var address: AddressDraft?
    @State private var note: NoteDraft?
    @State private var editing: VaultItemEditor.Start?
    @State private var confirmsDelete = false

    var body: some View {
        Form {
            switch item.kind {
            case .card: cardSection
            case .address: addressSection
            case .note: noteSection
            case .login: EmptyView()
            }
            Section {
                Button(t("Edit")) { Task { await startEditing() } }
                Button(t("Delete"), role: .destructive) { confirmsDelete = true }
            }
        }
        .navigationTitle(item.title)
        .sheet(item: $editing) { start in
            VaultItemEditor(store: store, item: item, start: start) { editing = nil; close() }
                .environment(\.localizer, t)
        }
        .confirmationDialog(t("Delete this item?"), isPresented: $confirmsDelete, titleVisibility: .visible) {
            Button(t("Delete"), role: .destructive) {
                store.delete(item)
                close()
            }
            Button(t("Cancel"), role: .cancel) {}
        }
        .task { if item.kind == .address { address = store.revealAddress(item) } }
        // Shown secrets never outlive the view or the lock.
        .onDisappear { wipe() }
        .onChange(of: store.state) {
            if store.state != .unlocked {
                wipe()
                close()
            }
        }
    }

    private func wipe() {
        card = nil
        note = nil
        if editing == nil { address = nil }
    }

    private var cardSection: some View {
        Section {
            LabeledContent(t("Card Name"), value: item.title)
            LabeledContent(t("Card Number")) {
                Text(card?.number ?? (item.subtitle.isEmpty ? "••••" : item.subtitle))
                    .font(.body.monospaced())
                    .textSelection(.enabled)
            }
            if let card {
                LabeledContent(t("Cardholder"), value: card.cardholder)
                LabeledContent(t("Expires"), value: card.expiry)
                LabeledContent(t("Security Code"), value: card.cvc)
                Button(t("Copy Card Number")) {
                    SecretPasteboard.copy(card.number, clearAfter: store.clipboardClearSeconds)
                }
                Button(t("Copy Security Code")) {
                    SecretPasteboard.copy(card.cvc, clearAfter: store.clipboardClearSeconds)
                }
                Button(t("Hide Card Details")) { self.card = nil }
            } else {
                Button(t("Show Card Details")) {
                    Task { card = await store.revealCard(item, reason: t("Show your card details")) }
                }
            }
        }
    }

    @ViewBuilder
    private var addressSection: some View {
        if let address {
            Section {
                ForEach(addressRows(address), id: \.0) { row in
                    LabeledContent(row.0) { Text(row.1).textSelection(.enabled) }
                }
            }
        }
    }

    private func addressRows(_ a: AddressDraft) -> [(String, String)] {
        [
            (t("Full Name"), a.name), (t("Street"), a.street), (t("City"), a.city), (t("ZIP Code"), a.zip),
            (t("Country"), a.country), (t("Email"), a.email), (t("Phone"), a.phone),
        ].filter { !$0.1.isEmpty }
    }

    private var noteSection: some View {
        Section {
            if let note {
                Text(note.text).textSelection(.enabled)
                Button(t("Hide Note")) { self.note = nil }
            } else {
                Button(t("Show Note")) { note = store.revealNote(item) }
            }
        }
    }

    /// The editor starts with what is saved: a card first asks the user again.
    private func startEditing() async {
        switch item.kind {
        case .card:
            guard let read = await store.revealCard(item, reason: t("Edit your card")) else { return }
            editing = .card(read)
        case .address:
            guard let read = store.revealAddress(item) else { return }
            editing = .address(read)
        case .note:
            guard let read = store.revealNote(item) else { return }
            editing = .note(read)
        case .login: break
        }
    }
}

/// Adds or edits a card, an address or a secure note.
struct VaultItemEditor: View {
    /// What the editor starts with.
    enum Start: Identifiable {
        case card(CardDraft)
        case address(AddressDraft)
        case note(NoteDraft)

        var id: String {
            switch self {
            case .card: "card"
            case .address: "address"
            case .note: "note"
            }
        }

        static func empty(_ kind: VaultKind) -> Start? {
            switch kind {
            case .card: .card(CardDraft())
            case .address: .address(AddressDraft())
            case .note: .note(NoteDraft())
            case .login: nil
            }
        }
    }

    let store: VaultStore
    let item: VaultItem?
    let done: () -> Void
    @State private var card: CardDraft
    @State private var address: AddressDraft
    @State private var note: NoteDraft
    private let kind: VaultKind
    @Environment(\.localizer) private var t

    init(store: VaultStore, item: VaultItem?, start: Start, done: @escaping () -> Void) {
        self.store = store
        self.item = item
        self.done = done
        var card = CardDraft()
        var address = AddressDraft()
        var note = NoteDraft()
        let kind: VaultKind
        switch start {
        case .card(let draft):
            card = draft
            kind = .card
        case .address(let draft):
            address = draft
            kind = .address
        case .note(let draft):
            note = draft
            kind = .note
        }
        _card = State(initialValue: card)
        _address = State(initialValue: address)
        _note = State(initialValue: note)
        self.kind = kind
    }

    var body: some View {
        NavigationStack {
            Form {
                switch kind {
                case .card: cardFields
                case .address: addressFields
                case .note: noteFields
                case .login: EmptyView()
                }
                if let problem = store.problem {
                    Text(describeVaultProblem(problem, t)).foregroundStyle(.red)
                }
            }
            .formStyle(.grouped)
            .navigationTitle(title)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button(t("Cancel"), action: done)
                }
                ToolbarItem(placement: .confirmationAction) {
                    Button(t("Save")) { save() }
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

    private var title: String {
        switch kind {
        case .card: item == nil ? t("Add Card") : t("Edit Card")
        case .address: item == nil ? t("Add Address") : t("Edit Address")
        case .note: item == nil ? t("Add Secure Note") : t("Edit Secure Note")
        case .login: ""
        }
    }

    private var cardFields: some View {
        Section {
            TextField(t("Card Name"), text: $card.label)
            TextField(t("Cardholder"), text: $card.cardholder)
            TextField(t("Card Number"), text: $card.number)
                .autocorrectionDisabled()
                #if os(iOS)
                    .keyboardType(.numberPad)
                #endif
            TextField(t("Expires"), text: $card.expiry, prompt: Text(verbatim: "MM/YY"))
                .autocorrectionDisabled()
            SecureField(t("Security Code"), text: $card.cvc)
        }
    }

    private var addressFields: some View {
        Section {
            TextField(t("Full Name"), text: $address.name)
            TextField(t("Street"), text: $address.street)
            TextField(t("City"), text: $address.city)
            TextField(t("ZIP Code"), text: $address.zip)
            TextField(t("Country"), text: $address.country)
            TextField(t("Email"), text: $address.email)
                .autocorrectionDisabled()
                #if os(iOS)
                    .textInputAutocapitalization(.never)
                    .keyboardType(.emailAddress)
                #endif
            TextField(t("Phone"), text: $address.phone)
                #if os(iOS)
                    .keyboardType(.phonePad)
                #endif
        }
    }

    private var noteFields: some View {
        Section {
            TextField(t("Title"), text: $note.title)
            TextField(t("Note"), text: $note.text, axis: .vertical)
                .lineLimit(4...12)
        }
    }

    private func save() {
        let saved: Bool
        switch kind {
        case .card: saved = item.map { store.updateCard($0, with: card) } ?? (store.addCard(card) != nil)
        case .address: saved = item.map { store.updateAddress($0, with: address) } ?? (store.addAddress(address) != nil)
        case .note: saved = item.map { store.updateNote($0, with: note) } ?? (store.addNote(note) != nil)
        case .login: saved = false
        }
        if saved { done() }
    }
}

/// Passwords › Security: the reused, weak and commonly used passwords, computed on the device.
struct PasswordCheckView: View {
    let store: VaultStore
    let done: () -> Void
    @Environment(\.localizer) private var t
    @State private var report: PasswordCheckReport?
    @State private var names: [String: PasswordEntry] = [:]

    var body: some View {
        NavigationStack {
            List {
                if let report {
                    if report.isClean {
                        ContentUnavailableView {
                            Label(t("No Problems Found"), systemImage: "checkmark.shield")
                        } description: {
                            Text(t("None of your saved passwords is weak, reused or commonly used."))
                        }
                    } else {
                        ForEach(Array(report.reusedGroups.enumerated()), id: \.offset) { _, group in
                            Section(t("Reused Password")) {
                                ForEach(group, id: \.self) { id in row(id) }
                            }
                        }
                        if !report.weakIDs.isEmpty {
                            Section(t("Weak Passwords")) {
                                ForEach(report.weakIDs, id: \.self) { id in row(id) }
                            }
                        }
                        if !report.commonIDs.isEmpty {
                            Section(t("Commonly Used Passwords")) {
                                ForEach(report.commonIDs, id: \.self) { id in row(id) }
                            }
                        }
                        Text(t("Checked on this device. No password is sent anywhere."))
                            .font(.footnote)
                            .foregroundStyle(.secondary)
                    }
                }
            }
            .navigationTitle(t("Password Check"))
            .toolbar {
                ToolbarItem(placement: .confirmationAction) {
                    Button(t("Done"), action: done)
                }
            }
        }
        #if os(macOS)
            .frame(minWidth: 420, minHeight: 420)
        #endif
        .task {
            // The names of the logins, from the lists the sheet already has (no passwords).
            let all = store.query.isEmpty ? store.entries : []
            names = Dictionary(all.map { ($0.id, $0) }, uniquingKeysWith: { first, _ in first })
            report = store.passwordCheck()
        }
        .onChange(of: store.state) {
            if store.state != .unlocked { done() }
        }
    }

    private func row(_ id: String) -> some View {
        HStack(spacing: 10) {
            if let entry = names[id] {
                FaviconView(address: entry.address, size: 22)
                VStack(alignment: .leading, spacing: 1) {
                    Text(entry.host).lineLimit(1)
                    Text(entry.username.isEmpty ? t("No User Name") : entry.username)
                        .font(.caption)
                        .foregroundStyle(.secondary)
                        .lineLimit(1)
                }
            } else {
                Image(systemName: "key.fill")
                Text(t("Password"))
            }
            Spacer(minLength: 0)
        }
    }
}

/// The encrypted export as a file to save.
struct PasswordExportDocument: FileDocument {
    static var readableContentTypes: [UTType] { [.json] }
    let data: Data

    init(data: Data) {
        self.data = data
    }

    init(configuration: ReadConfiguration) throws {
        data = configuration.file.regularFileContents ?? Data()
    }

    func fileWrapper(configuration: WriteConfiguration) throws -> FileWrapper {
        FileWrapper(regularFileWithContents: data)
    }
}
