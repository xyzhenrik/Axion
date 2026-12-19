import AxionKit
import SwiftUI

private struct LocalizerKey: EnvironmentKey {
    static let defaultValue = Localizer(language: "en")
}

private struct AccentTintKey: EnvironmentKey {
    static let defaultValue = Color.accentColor
}

private struct ControlAccent: ViewModifier {
    @Environment(\.accentTint) private var accent

    func body(content: Content) -> some View {
        content.tint(accent)
    }
}

extension View {
    /// Tints this view's controls (switches, sliders, steppers, progress views, segmented
    /// pickers) with the accent colour. The window's chrome is tinted primary (white in dark
    /// mode), which would turn them white and unreadable; texts and icons may stay primary.
    public func controlAccent() -> some View {
        modifier(ControlAccent())
    }
}

extension EnvironmentValues {
    /// The user's accent colour (`appearance.accent`) for what the accent colours: toggles, link
    /// texts and selections. The chrome itself is tinted primary, so it is not coloured.
    public var accentTint: Color {
        get { self[AccentTintKey.self] }
        set { self[AccentTintKey.self] = newValue }
    }

    /// The interface language; views translate with `@Environment(\.localizer) var t`.
    public var localizer: Localizer {
        get { self[LocalizerKey.self] }
        set { self[LocalizerKey.self] = newValue }
    }
}
