import SwiftUI

/// Private tabs draw the browser's bars in black glass, as Safari's private browsing does: a dark
/// tint over the Liquid Glass and white icons and text, in light and in dark mode. The iPhone's
/// bottom bar bubbles, the iPad's toolbar and tab bar and the Mac's toolbar field switch with a
/// short animation when the shown tab changes between normal and private.
public enum PrivateGlass {
    /// The tint over the glass.
    public static let tint = Color.black.opacity(0.6)
    /// The opaque surface behind the iPad's toolbar and tab bar while a private tab is shown.
    public static let surface = Color(red: 0.07, green: 0.07, blue: 0.08)
    /// How long the switch between the normal and the private look takes (seconds).
    public static let switchDuration = 0.35

    /// The bars' glass: regular, or tinted black for a private tab.
    public static func glass(isPrivate: Bool, interactive: Bool = false) -> Glass {
        var glass = Glass.regular
        if isPrivate { glass = glass.tint(tint) }
        if interactive { glass = glass.interactive() }
        return glass
    }

    /// The colour scheme the bars' content is drawn in: dark for a private tab (white icons and
    /// text), else the one the system gave.
    public static func scheme(isPrivate: Bool, inherited: ColorScheme) -> ColorScheme {
        isPrivate ? .dark : inherited
    }
}

extension BrowserModel {
    /// The shown tab is private: the bars use black glass.
    public var showsPrivateChrome: Bool {
        selectedTab?.isPrivate == true
    }
}

/// Draws a bar and what is in it in the dark scheme while a private tab is shown. Apply it after
/// the glass effect, so the glass and the content are both dark.
struct PrivateBarAppearance: ViewModifier {
    let isPrivate: Bool
    @Environment(\.colorScheme) private var inherited

    func body(content: Content) -> some View {
        let scheme = PrivateGlass.scheme(isPrivate: isPrivate, inherited: inherited)
        content
            .environment(\.colorScheme, scheme)
            .animation(.smooth(duration: PrivateGlass.switchDuration), value: isPrivate)
    }
}

extension View {
    /// The bar's look for a private tab (black glass content scheme); see `PrivateGlass`.
    public func privateBarAppearance(_ isPrivate: Bool) -> some View {
        modifier(PrivateBarAppearance(isPrivate: isPrivate))
    }
}
