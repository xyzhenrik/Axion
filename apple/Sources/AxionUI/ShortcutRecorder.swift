import AxionKit
import SwiftUI

/// The core's name of a key from a key event (`ShortcutRecorder` reads the keyboard; the rules
/// about which chords may be bound are the core's, see `AxionSettings.captureShortcut`).
public enum ShortcutKeyNames {
    /// Virtual key codes of the keys the keymap names (`Key::Named` of `axion-config`), for any
    /// keyboard layout: they do not type a character.
    private static let named: [UInt16: String] = [
        123: "Left", 124: "Right", 125: "Down", 126: "Up", 48: "Tab", 36: "Enter", 76: "Enter", 53: "Escape",
        49: "Space", 51: "Backspace", 117: "Delete", 115: "Home", 119: "End", 116: "PageUp", 121: "PageDown",
        122: "F1", 120: "F2", 99: "F3", 118: "F4", 96: "F5", 97: "F6", 98: "F7", 100: "F8", 101: "F9",
        109: "F10", 103: "F11", 111: "F12", 105: "F13", 107: "F14", 113: "F15", 106: "F16", 64: "F17",
        79: "F18", 80: "F19", 90: "F20",
    ]

    /// The key's name for the core: a name from the table, else the character the key types
    /// without modifiers, lower case. nil for a key that has neither.
    public static func name(keyCode: UInt16, characters: String?) -> String? {
        if let name = named[keyCode] { return name }
        guard let first = characters?.first, !first.isWhitespace, !first.isNewline else { return nil }
        // Function keys and arrows reach here as private-use characters when the table misses.
        if let scalar = first.unicodeScalars.first, (0xF700...0xF8FF).contains(scalar.value) { return nil }
        return String(first).lowercased()
    }
}

#if os(macOS)
    import AppKit

    /// Catches the key a shortcut is recorded with, before the menu bar can use it.
    struct ShortcutKeyCatcher: NSViewRepresentable {
        let onKey: (_ key: String, _ command: Bool, _ option: Bool, _ control: Bool, _ shift: Bool) -> Void

        func makeNSView(context: Context) -> CatcherView {
            let view = CatcherView()
            view.onKey = onKey
            DispatchQueue.main.async { view.window?.makeFirstResponder(view) }
            return view
        }

        func updateNSView(_ view: CatcherView, context: Context) {
            view.onKey = onKey
        }

        final class CatcherView: NSView {
            var onKey: ((String, Bool, Bool, Bool, Bool) -> Void)?

            override var acceptsFirstResponder: Bool { true }

            override func keyDown(with event: NSEvent) {
                deliver(event)
            }

            /// Command chords come here first (the menu bar would take them otherwise).
            override func performKeyEquivalent(with event: NSEvent) -> Bool {
                deliver(event)
                return true
            }

            private func deliver(_ event: NSEvent) {
                let flags = event.modifierFlags
                guard
                    let key = ShortcutKeyNames.name(
                        keyCode: event.keyCode, characters: event.characters(byApplyingModifiers: []))
                else { return }
                onKey?(
                    key, flags.contains(.command), flags.contains(.option), flags.contains(.control),
                    flags.contains(.shift))
            }
        }
    }

    /// One row of Settings › Keyboard on the Mac: the action and its shortcut as a button that
    /// records a new one (a click, then the keys; Escape cancels, Delete removes the shortcut), and
    /// a reset to the default.
    struct ShortcutRow: View {
        let model: SettingsModel
        let shortcut: Shortcut
        @Environment(\.localizer) private var t

        private var isRecording: Bool { model.recordingAction == shortcut.action }

        var body: some View {
            LabeledContent(shortcut.title(t)) {
                HStack(spacing: 8) {
                    if shortcut.chord != shortcut.defaultChord, !isRecording {
                        Button(t("Reset")) { model.resetShortcut(shortcut.action) }
                            .buttonStyle(.link)
                            .disabled(!model.isWritable)
                    }
                    Button {
                        if isRecording { model.endRecording() } else { model.beginRecording(shortcut.action) }
                    } label: {
                        Text(label).monospaced().frame(minWidth: 96)
                    }
                    .disabled(!model.isWritable)
                    .background {
                        if isRecording {
                            ShortcutKeyCatcher { key, command, option, control, shift in
                                model.recordKey(
                                    key: key, command: command, option: option, control: control, shift: shift)
                            }
                        }
                    }
                    .help(shortcut.action)
                }
            }
        }

        private var label: String {
            if isRecording { return t("Type Shortcut") }
            return shortcut.chord?.symbols ?? t("None")
        }

    }

    /// What the Keyboard settings say about the last key (a refusal, or a shortcut taken over).
    struct ShortcutNoticeRow: View {
        let notice: SettingsModel.ShortcutNotice
        @Environment(\.localizer) private var t

        var body: some View {
            Text(message).font(.callout).foregroundStyle(.red)
        }

        private var message: String {
            switch notice {
            case .refused(let text): return text
            case .tookOver(let name): return t("Taken from {name}.").replacingOccurrences(of: "{name}", with: t(name))
            }
        }
    }
#endif
