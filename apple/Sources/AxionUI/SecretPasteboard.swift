import AxionKit
import Foundation

#if os(macOS)
    import AppKit
#else
    import UIKit
    import UniformTypeIdentifiers
#endif

/// Copies a password (or another secret) so that it leaves the clipboard again after
/// `passwords.clear_clipboard_seconds` (0: it stays). iOS: an expiring, device-local pasteboard
/// item (no Universal Clipboard). macOS: marked concealed (clipboard managers skip it) and
/// cleared after the time unless something else was copied since.
@MainActor
public enum SecretPasteboard {
    /// The type clipboard managers on the Mac read as "do not record" (nspasteboard.org).
    private static let concealedType = "org.nspasteboard.ConcealedType"

    public static func copy(_ text: String, clearAfter seconds: Double) {
        #if os(macOS)
            let board = NSPasteboard.general
            let concealed = NSPasteboard.PasteboardType(concealedType)
            board.clearContents()
            board.declareTypes([.string, concealed], owner: nil)
            board.setString(text, forType: .string)
            board.setString("", forType: concealed)
            guard seconds > 0 else { return }
            let count = board.changeCount
            DispatchQueue.main.asyncAfter(deadline: .now() + seconds) {
                let general = NSPasteboard.general
                if general.changeCount == count { general.clearContents() }
            }
        #else
            var options: [UIPasteboard.OptionsKey: Any] = [.localOnly: true]
            if seconds > 0 { options[.expirationDate] = Date().addingTimeInterval(seconds) }
            UIPasteboard.general.setItems([[UTType.plainText.identifier: text]], options: options)
        #endif
    }

    /// Plain text that is no secret (a user name), without expiry.
    public static func copyPlain(_ text: String) {
        #if os(macOS)
            NSPasteboard.general.clearContents()
            NSPasteboard.general.setString(text, forType: .string)
        #else
            UIPasteboard.general.string = text
        #endif
    }
}

extension VaultStore {
    /// Takes the passwords keys from the settings (at launch and after every saved change):
    /// `passwords.lock_after_minutes`, `passwords.clear_clipboard_seconds`,
    /// `passwords.generator_length`, `passwords.generator_symbols`.
    public func apply(_ settings: SettingsModel) {
        let lockAfter = max(0, settings.value("passwords.lock_after_minutes")?.doubleValue ?? 5)
        if lockAfter != lockAfterMinutes { lockAfterMinutes = lockAfter }
        clipboardClearSeconds = max(0, settings.value("passwords.clear_clipboard_seconds")?.doubleValue ?? 60)
        generatorLength = Int(settings.value("passwords.generator_length")?.intValue ?? 20)
        generatorSymbols = settings.value("passwords.generator_symbols")?.boolValue ?? true
    }
}
