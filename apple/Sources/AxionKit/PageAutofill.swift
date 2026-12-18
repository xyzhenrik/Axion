import AxionFFI
import Foundation
import Observation

// Logins in web pages (AutoFill). The rules live in the core (`crates/axion-ffi/src/autofill.rs`,
// the desktop's form parser, login check and offer planner); this file shuttles the page
// script's messages to it and keeps what the interface shows for each tab.
//
// The page script runs in an isolated `WKContentWorld` of the top frame only and posts to a
// message handler that world alone can see, so the page can neither read nor forge the
// messages and never sees a saved password except as the value of the field the user chose
// to fill. Frames of other origins never take part: the script is not injected into them.

/// A saved login the bar offers (never its password).
public struct LoginChoice: Identifiable, Hashable, Sendable {
    public let id: String
    public let host: String
    public let username: String

    public init(id: String, host: String, username: String) {
        self.id = id
        self.host = host
        self.username = username
    }
}

/// "Save Password?" / "Update Password?" for a sign-in that worked.
public struct SaveOffer: Hashable, Sendable {
    public let host: String
    public let username: String
    /// "Update Password?": a saved login of the site gets the new password.
    public let isUpdate: Bool

    public init(host: String, username: String, isUpdate: Bool) {
        self.host = host
        self.username = username
        self.isUpdate = isUpdate
    }
}

/// What the interface shows for one tab.
public struct TabAutofill: Equatable, Sendable {
    /// Saved logins of the tab's site to pick from.
    public var logins: [LoginChoice] = []
    /// A sign-in form while the passwords are locked: a key button that unlocks.
    public var needsUnlock = false
    /// A form with a new password: offer a strong one.
    public var suggestsPassword = false
    public var save: SaveOffer?

    public init() {}

    /// Something to offer in the fill bar (not counting the save offer).
    public var hasFillOffer: Bool { !logins.isEmpty || needsUnlock || suggestsPassword }
    public var isEmpty: Bool { !hasFillOffer && save == nil }
}

/// `passwords.*` as the page autofill follows them (read from the settings by `apply`).
public struct AutofillConfig: Equatable, Sendable {
    public var autofill = true
    public var offerToSave = true
    public var twoStepMemorySeconds = 300.0
    public var declineMemorySeconds = 1800.0
    public var fillRecentSeconds = 120.0
    public var loginCheckSeconds = 4.0
    public var generatorLength = 20
    public var generatorSymbols = true
    public var submitSettleMs = 800

    public init() {}

    var core: AutofillSettings {
        AutofillSettings(
            autofill: autofill, offerToSave: offerToSave, twoStepMemorySeconds: twoStepMemorySeconds,
            declineMemorySeconds: declineMemorySeconds, fillRecentSeconds: fillRecentSeconds,
            loginCheckSeconds: loginCheckSeconds, generatorLength: UInt32(clamping: max(8, generatorLength)),
            generatorSymbols: generatorSymbols)
    }
}

/// Decides which web-view messages the autofill listens to. Pure, so the rules are tested.
public enum AutofillMessageGate {
    /// The message text when `body` may be passed on: a string from the page's own main frame,
    /// whose security origin is the tab's page (an old or foreign frame is ignored), on a web
    /// address. `pageURL` is the web view's own URL, never one the page claims.
    public static func accept(body: Any, isMainFrame: Bool, frameHost: String?, pageURL: URL?) -> String? {
        guard isMainFrame, let text = body as? String, let pageURL,
            let scheme = pageURL.scheme?.lowercased(), scheme == "http" || scheme == "https",
            let host = pageURL.host?.lowercased(), !host.isEmpty
        else { return nil }
        // The frame's origin must be the page's: a message from a document that has already
        // been replaced does not count.
        guard let frameHost, frameHost.lowercased() == host else { return nil }
        return text
    }
}

/// The page autofill of one profile: owns the core's state machine and what each tab shows.
/// Tabs are told apart by an id string (the app uses the tab's UUID).
@MainActor
@Observable
public final class AutofillController {
    /// What the interface shows, by tab (only tabs with something to show).
    public private(set) var tabs: [String: TabAutofill] = [:]
    /// `passwords.*` (set by `apply`).
    public var config = AutofillConfig()

    @ObservationIgnored private let engine = LoginAutofill()
    @ObservationIgnored private let store: VaultStore
    @ObservationIgnored private var tickTask: Task<Void, Never>?

    public init(store: VaultStore) {
        self.store = store
        let previous = store.onLock
        store.onLock = { [weak self] in
            previous?()
            self?.vaultLocked()
        }
    }

    /// The message handler's name the page script posts to (the core's own name is checked
    /// against this in the tests).
    public static let handlerName = "axionVault"

    /// The message handler's name in the isolated world, as the core says it.
    public var messageHandlerName: String { engine.messageHandlerName() }

    /// The page script (document start, main frame only, isolated world).
    public func pageScript() -> String { engine.pageScript(submitSettleMs: UInt32(clamping: config.submitSettleMs)) }

    public func state(of tab: String) -> TabAutofill { tabs[tab] ?? TabAutofill() }

    // MARK: From the page

    /// A message of the page script in tab `tab`. `url` is the web view's own address.
    public func receive(tab: String, url: URL?, body: Any, isMainFrame: Bool, frameHost: String?) {
        guard
            let text = AutofillMessageGate.accept(
                body: body, isMainFrame: isMainFrame, frameHost: frameHost, pageURL: url),
            engine.isPageMessage(message: text), let url
        else { return }
        let actions = engine.handleMessage(
            vault: store.vault, view: tab, url: url.absoluteString, message: text, settings: config.core)
        apply(actions)
        scheduleTick(tab: tab)
    }

    /// A new document committed in tab `tab`.
    public func navigated(tab: String, url: URL?) {
        guard let url else { return }
        engine.navigated(view: tab, url: url.absoluteString)
        // The old page's offer is over; a "Save Password?" stays until answered.
        if var state = tabs[tab] {
            state.logins = []
            state.needsUnlock = false
            state.suggestsPassword = false
            tabs[tab] = state.isEmpty ? nil : state
        }
    }

    /// Tab `tab` was closed.
    public func forget(tab: String) {
        engine.forgetView(view: tab)
        tabs[tab] = nil
    }

    private func vaultLocked() {
        // Offers hold no secrets, but a locked vault shows the key button, not logins.
        for (tab, var state) in tabs where !state.logins.isEmpty {
            state.logins = []
            state.needsUnlock = true
            tabs[tab] = state
        }
    }

    // MARK: From the interface

    /// The script that fills the login `loginID` into the tab's page (run it in the isolated
    /// world's main frame), unlocking first when the idle lock came in between. nil when the
    /// user cancelled or the login is not one of this site's.
    public func fillScript(tab: String, url: URL?, loginID: String, reason: String) async -> String? {
        guard let url else { return nil }
        if store.state != .unlocked {
            await store.unlock(reason: reason)
            guard store.state == .unlocked else { return nil }
        }
        let script: String?
        do {
            script = try engine.fillScript(vault: store.vault, view: tab, url: url.absoluteString, loginId: loginID)
        } catch {
            return nil
        }
        store.used()
        tabs[tab]?.logins = []
        tabs[tab]?.needsUnlock = false
        if tabs[tab]?.isEmpty == true { tabs[tab] = nil }
        return script
    }

    /// The key button: unlock (the system asks), then show this site's logins.
    public func unlockAndOffer(tab: String, url: URL?, reason: String) async {
        guard let url else { return }
        await store.unlock(reason: reason)
        guard store.state == .unlocked else { return }
        let actions = engine.offerLogins(
            vault: store.vault, view: tab, url: url.absoluteString, settings: config.core)
        tabs[tab]?.needsUnlock = false
        apply(actions)
        // A site with no saved login: the button just goes away.
        if tabs[tab]?.isEmpty == true { tabs[tab] = nil }
    }

    /// The script that fills a new strong password into the page's new-password fields.
    public func strongPasswordScript(tab: String, url: URL?) -> String? {
        guard let url else { return nil }
        let script = engine.strongPasswordScript(view: tab, url: url.absoluteString, settings: config.core)
        tabs[tab]?.suggestsPassword = false
        if tabs[tab]?.isEmpty == true { tabs[tab] = nil }
        return script
    }

    /// The user closed the fill bar without choosing.
    public func dismiss(tab: String, url: URL?) {
        if let url { engine.dismiss(view: tab, url: url.absoluteString) }
        tabs[tab]?.logins = []
        tabs[tab]?.needsUnlock = false
        tabs[tab]?.suggestsPassword = false
        if tabs[tab]?.isEmpty == true { tabs[tab] = nil }
    }

    /// "Save Password" / "Update Password": unlocks first when needed. Whether it was saved.
    @discardableResult
    public func acceptSave(tab: String, reason: String) async -> Bool {
        if store.state != .unlocked {
            await store.unlock(reason: reason)
            guard store.state == .unlocked else { return false }
        }
        do {
            _ = try engine.acceptSave(vault: store.vault)
        } catch {
            return false
        }
        store.used()
        store.reload()
        tabs[tab]?.save = nil
        if tabs[tab]?.isEmpty == true { tabs[tab] = nil }
        return true
    }

    /// "Not Now": the same credentials are not offered again for a while.
    public func declineSave(tab: String) {
        engine.declineSave()
        tabs[tab]?.save = nil
        if tabs[tab]?.isEmpty == true { tabs[tab] = nil }
    }

    // MARK: Applying what the core says

    private func apply(_ actions: [AutofillAction]) {
        for action in actions {
            switch action {
            case .offerLogins(let view, _, let logins):
                var state = tabs[view] ?? TabAutofill()
                state.logins = logins.map { LoginChoice(id: $0.id, host: $0.host, username: $0.username) }
                state.needsUnlock = false
                tabs[view] = state
            case .offerUnlock(let view, _):
                // Nothing to unlock for in a profile that has no vault yet.
                guard store.vaultExists else { continue }
                var state = tabs[view] ?? TabAutofill()
                if state.logins.isEmpty { state.needsUnlock = true }
                tabs[view] = state
            case .suggestPassword(let view):
                var state = tabs[view] ?? TabAutofill()
                state.suggestsPassword = true
                tabs[view] = state
            case .offerSave(let view, let host, let username, let update):
                var state = tabs[view] ?? TabAutofill()
                state.save = SaveOffer(host: host, username: username, isUpdate: update)
                state.logins = []
                state.needsUnlock = false
                tabs[view] = state
            case .hideFill(let view):
                guard var state = tabs[view] else { continue }
                state.logins = []
                state.needsUnlock = false
                state.suggestsPassword = false
                tabs[view] = state.isEmpty ? nil : state
            }
        }
    }

    // MARK: The login check

    /// While a submit waits for its verdict, asks the core a few times a second.
    private func scheduleTick(tab: String) {
        guard engine.needsTick(), tickTask == nil else { return }
        tickTask = Task { [weak self] in
            while !Task.isCancelled {
                try? await Task.sleep(nanoseconds: 400_000_000)
                guard let self else { return }
                let actions = self.engine.tick(vault: self.store.vault, settings: self.config.core)
                self.apply(actions)
                if !self.engine.needsTick() { break }
            }
            self?.tickTask = nil
        }
    }
}
