import AxionKit
import SwiftUI

/// The AutoFill bar over the selected tab's page: saved logins of the site to fill (after the
/// system unlocked the passwords), the key button while they are locked, a strong password for a
/// new-password field, and "Save Password?" / "Update Password?" after a sign-in that worked.
/// On iOS it sits above the keyboard, on the Mac at the top of the page. It never holds a
/// password: choosing a login hands the core's fill script to the page.
public struct AutofillBar: View {
    let model: BrowserModel
    @Environment(\.localizer) private var t

    public init(model: BrowserModel) {
        self.model = model
    }

    public var body: some View {
        let state = model.selectedAutofill
        VStack(spacing: 8) {
            if let save = state.save {
                saveOffer(save)
            }
            if state.hasFillOffer {
                fill(state)
            }
        }
        .padding(.horizontal, 12)
        .padding(.vertical, 8)
        .frame(maxWidth: 560)
        .animation(.snappy(duration: 0.2), value: state)
    }

    // MARK: Fill

    private func fill(_ state: TabAutofill) -> some View {
        HStack(spacing: 8) {
            ScrollView(.horizontal, showsIndicators: false) {
                HStack(spacing: 8) {
                    ForEach(state.logins) { login in
                        Button {
                            model.fillLogin(login, reason: t("Fill your saved password"))
                        } label: {
                            Label {
                                VStack(alignment: .leading, spacing: 0) {
                                    Text(login.username.isEmpty ? t("No User Name") : login.username)
                                        .lineLimit(1)
                                    Text(login.host).font(.caption2).foregroundStyle(.secondary).lineLimit(1)
                                }
                            } icon: {
                                Image(systemName: "key.fill")
                            }
                        }
                        .buttonStyle(.plain)
                    }
                    if state.needsUnlock {
                        Button {
                            model.unlockAutofill(reason: t("Fill your saved password"))
                        } label: {
                            Label(t("Use Saved Password"), systemImage: "key.fill")
                        }
                        .buttonStyle(.plain)
                    }
                    if state.suggestsPassword {
                        Button {
                            model.fillStrongPassword()
                        } label: {
                            Label(t("Use Strong Password"), systemImage: "wand.and.sparkles")
                        }
                        .buttonStyle(.plain)
                    }
                }
            }
            Button {
                model.dismissAutofill()
            } label: {
                Image(systemName: "xmark")
            }
            .buttonStyle(.plain)
            .accessibilityLabel(t("Close"))
        }
        .padding(.horizontal, 14)
        .padding(.vertical, 10)
        .glassEffect(.regular, in: .capsule)
    }

    // MARK: Save

    private func saveOffer(_ save: SaveOffer) -> some View {
        HStack(spacing: 10) {
            Image(systemName: "key.fill")
            VStack(alignment: .leading, spacing: 1) {
                Text(
                    (save.isUpdate ? t("Update Password for {host}?") : t("Save Password for {host}?"))
                        .replacingOccurrences(of: "{host}", with: save.host)
                )
                .lineLimit(2)
                if !save.username.isEmpty {
                    Text(save.username).font(.caption).foregroundStyle(.secondary).lineLimit(1)
                }
            }
            Spacer(minLength: 8)
            Button(t("Not Now")) { model.declinePasswordSave() }
                .buttonStyle(.plain)
            Button(save.isUpdate ? t("Update Password") : t("Save Password")) {
                model.acceptPasswordSave(reason: t("Save the password"))
            }
            .buttonStyle(.borderedProminent)
        }
        .padding(.horizontal, 14)
        .padding(.vertical, 10)
        .glassEffect(.regular, in: .rect(cornerRadius: 16))
    }
}
