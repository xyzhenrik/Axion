import AxionKit
import SwiftUI

private struct LocalizerKey: EnvironmentKey {
    static let defaultValue = Localizer(language: "en")
}

private struct AccentTintKey: EnvironmentKey {
    static let defaultValue = Color.accentColor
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
