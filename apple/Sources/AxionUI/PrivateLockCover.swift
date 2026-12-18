import AxionKit
import SwiftUI

extension View {
    /// Covers the window with the private-tab lock screen while the private tabs are shown and
    /// locked (also while the app is not active, so the app switcher's snapshot shows nothing),
    /// and tells the lock when the app leaves and returns to the foreground. Apply it outside
    /// everything that shows tabs (the page, the bars, the tab overview).
    public func privateTabLock(_ model: BrowserModel) -> some View {
        modifier(PrivateTabLockModifier(model: model))
    }
}

private struct PrivateTabLockModifier: ViewModifier {
    let model: BrowserModel
    @Environment(\.scenePhase) private var scenePhase

    func body(content: Content) -> some View {
        content
            .overlay {
                if model.shownSet == .privateTabs && model.privateLock.isCovering {
                    PrivateLockCover(model: model)
                        .transition(.opacity)
                }
            }
            .animation(.easeOut(duration: 0.15), value: model.privateLock.isCovering)
            .onChange(of: scenePhase, initial: true) {
                switch scenePhase {
                case .active: model.privateLock.phaseChanged(to: .active)
                case .inactive: model.privateLock.phaseChanged(to: .inactive)
                case .background: model.privateLock.phaseChanged(to: .background)
                @unknown default: break
                }
            }
    }
}

/// The lock screen: a blur over everything, a lock glyph and Unlock. "Show Normal Tabs" leaves
/// the private tabs without unlocking them.
struct PrivateLockCover: View {
    let model: BrowserModel
    @Environment(\.localizer) private var t
    /// The prompt came up by itself once for this lock screen; after a cancel only the button asks.
    @State private var prompted = false

    var body: some View {
        let lock = model.privateLock
        ZStack {
            Rectangle().fill(.regularMaterial).ignoresSafeArea()
            VStack(spacing: 14) {
                Image(systemName: "lock.fill")
                    .font(.system(size: 40))
                    .foregroundStyle(.secondary)
                    .accessibilityHidden(true)
                Text(t("Private Tabs Are Locked"))
                    .font(.title2.weight(.semibold))
                Text(t("Unlock to see your private tabs."))
                    .foregroundStyle(.secondary)
                if lock.unavailable {
                    Text(t("Set a device passcode to unlock private tabs."))
                        .font(.callout)
                        .foregroundStyle(.red)
                }
                Button {
                    Task { await lock.unlock(reason: t("Unlock your private tabs.")) }
                } label: {
                    Label(t("Unlock"), systemImage: symbol)
                        .frame(minWidth: 140)
                }
                .buttonStyle(.borderedProminent)
                .controlSize(.large)
                .disabled(!lock.offersUnlock || lock.isAuthenticating)
                Button(t("Show Normal Tabs")) { model.show(.normal) }
                    .buttonStyle(.borderless)
            }
            .padding(32)
        }
        // Ask at once when the lock screen comes up in front (the user can cancel and tap Unlock).
        .task(id: lock.offersUnlock) {
            guard lock.offersUnlock, !prompted else { return }
            prompted = true
            await lock.unlock(reason: t("Unlock your private tabs."))
        }
    }

    private var symbol: String {
        switch LocalDeviceAuthenticator.method {
        case .faceID: "faceid"
        case .touchID: "touchid"
        case .opticID: "opticid"
        default: "lock.open"
        }
    }
}
