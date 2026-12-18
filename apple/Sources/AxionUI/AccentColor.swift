import SwiftUI

/// The browser's accent colour (`appearance.accent`, a `#RRGGBB` text; the desktop's key and its
/// eight swatches) as the app-wide SwiftUI tint.
public enum AccentChoice {
    /// The colour of `hex` (`#RRGGBB`, or `#RRGGBBAA`), nil when it is not a colour (the system
    /// tint stays).
    public static func components(hex: String?) -> (red: Double, green: Double, blue: Double)? {
        guard var text = hex?.trimmingCharacters(in: .whitespaces), text.hasPrefix("#") else { return nil }
        text.removeFirst()
        guard text.count == 6 || text.count == 8, let value = UInt64(text, radix: 16) else { return nil }
        let rgb = text.count == 8 ? value >> 8 : value
        return (
            Double((rgb >> 16) & 0xFF) / 255, Double((rgb >> 8) & 0xFF) / 255, Double(rgb & 0xFF) / 255
        )
    }

    public static func color(hex: String?) -> Color? {
        guard let c = components(hex: hex) else { return nil }
        return Color(red: c.red, green: c.green, blue: c.blue)
    }
}
