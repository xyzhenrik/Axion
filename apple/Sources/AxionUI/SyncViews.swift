import AxionKit
import SwiftUI
import UniformTypeIdentifiers

/// Settings › Account › Sync (the Mac): the status, the folder the devices share, the passphrase
/// (kept in memory only), Sync Now and Stop Syncing. The toggles for what is synced
/// (`sync.bookmarks`, `sync.history`, `sync.settings`) are the schema's rows below it. Shown when
/// the app gave the settings a controller (`SettingsModel.sync`).
struct SyncSection: View {
    let model: SettingsModel

    var body: some View {
        if let controller = model.sync {
            SyncControls(controller: controller)
        }
    }
}

private struct SyncControls: View {
    let controller: SyncController
    @State private var choosingFolder = false
    @State private var passphrase = ""
    @State private var confirmation = ""
    @State private var refusal: String?
    @Environment(\.localizer) private var t

    var body: some View {
        Section {
            statusRow
            folderRows
            if controller.isSetUp && !controller.hasPassphrase {
                passphraseFields
            }
            if controller.isSetUp && controller.hasPassphrase {
                Button(t("Sync Now")) { controller.syncNow() }
                    .disabled(controller.isRunning)
            }
            if controller.isSetUp || !controller.folder.isEmpty {
                Button(t("Stop Syncing"), role: .destructive) { controller.stop() }
            }
        } header: {
            Text(t("Sync"))
        } footer: {
            Text(
                t(
                    "Bookmarks, history and settings are encrypted with your passphrase and written to a folder you choose (iCloud Drive, Syncthing, a USB drive). Devices that use the same folder and passphrase stay in step. The passphrase is not saved, and passwords are not synced."
                )
            )
            .font(.caption)
            .foregroundStyle(.secondary)
        }
        .fileImporter(isPresented: $choosingFolder, allowedContentTypes: [.folder]) { result in
            if case .success(let url) = result { controller.chooseFolder(url.path) }
        }
    }

    // MARK: Rows

    @ViewBuilder
    private var statusRow: some View {
        let line = SyncStatusText.line(controller.status, now: Date(), t: { t($0) })
        if !line.isEmpty {
            HStack(spacing: 8) {
                if controller.isRunning { ProgressView().controlSize(.small).controlAccent() }
                Text(line)
                    .foregroundStyle(controller.status.isProblem ? Color.red : Color.secondary)
            }
        }
    }

    @ViewBuilder
    private var folderRows: some View {
        LabeledContent(t("Folder")) {
            Text(controller.folder.isEmpty ? t("None") : controller.folder)
                .foregroundStyle(.secondary)
                .lineLimit(1)
                .truncationMode(.middle)
        }
        Button(controller.folder.isEmpty ? t("Choose Folder…") : t("Change Folder…")) {
            choosingFolder = true
        }
    }

    @ViewBuilder
    private var passphraseFields: some View {
        SecureField(t("Passphrase"), text: $passphrase)
            .onSubmit(submit)
        if controller.asksTwice {
            SecureField(t("Repeat Passphrase"), text: $confirmation)
                .onSubmit(submit)
        }
        let confirm: String? = controller.asksTwice ? confirmation : nil
        if SyncPassphraseCheck.mismatch(first: passphrase, confirm: confirm) {
            Text(t("The passphrases do not match.")).font(.caption).foregroundStyle(.red)
        }
        if let refusal {
            Text(refusal).font(.caption).foregroundStyle(.red)
        }
        Button(t("Start Syncing"), action: submit)
            .disabled(!SyncPassphraseCheck.canSubmit(first: passphrase, confirm: confirm))
    }

    private func submit() {
        let confirm: String? = controller.asksTwice ? confirmation : nil
        guard SyncPassphraseCheck.canSubmit(first: passphrase, confirm: confirm) else { return }
        refusal = controller.submitPassphrase(passphrase)
        if refusal == nil {
            passphrase = ""
            confirmation = ""
        }
    }
}
