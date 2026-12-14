import AxionKit
import SwiftUI

extension KeyChord {
    /// The chord as a SwiftUI shortcut; nil for a key SwiftUI cannot name.
    public var keyboardShortcut: KeyboardShortcut? {
        guard let key = keyEquivalent else { return nil }
        return KeyboardShortcut(key, modifiers: modifiers)
    }

    public var modifiers: EventModifiers {
        var out: EventModifiers = []
        if command { out.insert(.command) }
        if option { out.insert(.option) }
        if control { out.insert(.control) }
        if shift { out.insert(.shift) }
        return out
    }

    var keyEquivalent: KeyEquivalent? {
        switch key {
        case "Left": return .leftArrow
        case "Right": return .rightArrow
        case "Up": return .upArrow
        case "Down": return .downArrow
        case "Tab": return .tab
        case "Enter": return .return
        case "Escape": return .escape
        case "Space": return .space
        case "Backspace": return .delete
        case "Delete": return .deleteForward
        case "Home": return .home
        case "End": return .end
        case "PageUp": return .pageUp
        case "PageDown": return .pageDown
        default:
            if key.count == 1, let character = key.first {
                return KeyEquivalent(character)
            }
            // F1...F24: AppKit's function-key characters (NSF1FunctionKey is U+F704).
            if key.hasPrefix("F"), let number = Int(key.dropFirst()), (1...24).contains(number),
                let scalar = UnicodeScalar(UInt32(0xF704 + number - 1))
            {
                return KeyEquivalent(Character(scalar))
            }
            return nil
        }
    }
}

@MainActor
extension SettingsModel {
    /// The menu shortcut of `action` from the core's keymap (nil: none, or a key only the
    /// fullscreen video player uses).
    public func keyboardShortcut(_ action: String) -> KeyboardShortcut? {
        guard let shortcut = shortcut(action), !shortcut.mediaOnly else { return nil }
        return shortcut.chord?.keyboardShortcut
    }
}
