import Foundation

/// The decision behind `appearance.icon_follows_dark_mode`: which alternate app icon the iPhone
/// and iPad app should have now, and whether it has to change at all. Pure (no UIKit), so it is
/// tested (`AppIconPlanTests`); `AppIconSwitcher` in AxionMobile applies the result.
public enum AppIconPlan {
    /// The alternate icon set in the asset catalog (`AppIconDark.appiconset`, listed in the
    /// Info.plist by `ASSETCATALOG_COMPILER_ALTERNATE_APPICON_NAMES`).
    public static let darkIconName = "AppIconDark"

    /// What to tell `UIApplication.setAlternateIconName`.
    public enum Action: Equatable {
        /// Set this alternate icon (`nil`: back to the primary icon, `AppIcon`).
        case set(String?)
    }

    /// The icon the app should show: the dark one in Dark Mode, else the primary (`nil`). With the
    /// setting off the primary icon is wanted too.
    public static func wantedIcon(isDark: Bool, follows: Bool) -> String? {
        follows && isDark ? darkIconName : nil
    }

    /// The change to make, or nil when the icon already is the wanted one (the system shows an
    /// alert at every change, so nothing is ever set twice).
    /// - Parameters:
    ///   - isDark: the interface is in Dark Mode.
    ///   - follows: `appearance.icon_follows_dark_mode`.
    ///   - current: `UIApplication.alternateIconName` (nil: the primary icon).
    ///   - supported: `UIApplication.supportsAlternateIcons`.
    ///   - active: the app is in the foreground (iOS refuses the change otherwise).
    public static func action(
        isDark: Bool, follows: Bool, current: String?, supported: Bool = true, active: Bool = true
    ) -> Action? {
        guard supported, active else { return nil }
        let wanted = wantedIcon(isDark: isDark, follows: follows)
        return wanted == current ? nil : .set(wanted)
    }
}
