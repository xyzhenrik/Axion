#if os(iOS)
    import AxionUI
    import Foundation
    import UIKit

    /// Switches the app icon with Dark Mode (`appearance.icon_follows_dark_mode`), like the
    /// alternate icons of Discord or Snapchat: public API only (`setAlternateIconName`), so it
    /// runs while the app is open, and iOS shows its own "You have changed the icon" alert at
    /// every change. The decision is `AppIconPlan` (pure, tested).
    ///
    /// Changes are debounced (a rapid Light/Dark flip, the app switcher snapshot passes) and made
    /// only while the app is active; a refused change is not retried for a while.
    @MainActor
    final class AppIconSwitcher {
        /// The window's current interface style (nil until a window reports it).
        private var isDark: Bool?
        private var follows = true
        private var pending: Task<Void, Never>?
        private var busy = false
        private var blockedUntil: Date?

        /// How long a style or setting change must stay before the icon is changed.
        private let debounce: Duration = .milliseconds(800)
        /// How long after a refused change the next one may be tried.
        private let retryAfter: TimeInterval = 60

        /// A window's interface style changed (or the window just became active).
        func update(isDark: Bool) {
            self.isDark = isDark
            schedule()
        }

        /// The setting was read or changed.
        func update(follows: Bool) {
            guard self.follows != follows else { return }
            self.follows = follows
            schedule()
        }

        /// The app became active: check once more (a change made while it was inactive was held).
        func appBecameActive() {
            schedule()
        }

        private func schedule() {
            pending?.cancel()
            pending = Task { [weak self] in
                guard let self else { return }
                try? await Task.sleep(for: debounce)
                if Task.isCancelled { return }
                await apply()
            }
        }

        private func apply() async {
            let application = UIApplication.shared
            guard !busy, blockedUntil.map({ Date() >= $0 }) ?? true else { return }
            // With the setting off the style does not matter: only the reset to the primary icon.
            let known: Bool? = isDark
            guard let isDark = known ?? (follows ? nil : false) else { return }
            guard
                let action = AppIconPlan.action(
                    isDark: isDark, follows: follows, current: application.alternateIconName,
                    supported: application.supportsAlternateIcons,
                    active: application.applicationState == .active)
            else { return }
            guard case .set(let name) = action else { return }
            busy = true
            defer { busy = false }
            do {
                try await application.setAlternateIconName(name)
                mobileLog("app icon: \(name ?? "primary")")
            } catch {
                blockedUntil = Date().addingTimeInterval(retryAfter)
                mobileLog("app icon change refused: \(error.localizedDescription)")
            }
        }
    }
#endif
