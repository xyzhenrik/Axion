import AxionKit
import SwiftUI

private struct LocalizerKey: EnvironmentKey {
    static let defaultValue = Localizer(language: "en")
}

extension EnvironmentValues {
    /// The interface language; views translate with `@Environment(\.localizer) var t`.
    public var localizer: Localizer {
        get { self[LocalizerKey.self] }
        set { self[LocalizerKey.self] = newValue }
    }
}
