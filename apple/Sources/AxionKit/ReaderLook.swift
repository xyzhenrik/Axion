import Foundation

/// How Reader view looks (the desktop's `Look` of `axion-reader`): the choices of its Aa menu.
public struct ReaderLook: Equatable, Hashable, Sendable {
    /// `system`, `serif`, `sans` or `mono`.
    public var font: String
    /// Text size in CSS pixels.
    public var size: Double
    /// Line height as a multiple of the text size.
    public var lineHeight: Double
    /// Width of the text column in CSS pixels.
    public var width: Double
    /// `auto`, `light`, `sepia`, `gray`, `dark` or `black`.
    public var theme: String

    public static let fonts = ["serif", "sans", "system", "mono"]
    public static let themes = ["auto", "light", "sepia", "gray", "dark", "black"]

    public init(
        font: String = "serif", size: Double = 20, lineHeight: Double = 1.6, width: Double = 680,
        theme: String = "auto"
    ) {
        self.font = font
        self.size = size
        self.lineHeight = lineHeight
        self.width = width
        self.theme = theme
    }
}

/// The Aa menu's ranges and steps (`reader.min_font_size` ... `reader.line_height_step`), and
/// the moves within them.
public struct ReaderLimits: Equatable, Sendable {
    public var minSize = 14.0
    public var maxSize = 28.0
    public var sizeStep = 2.0
    public var minWidth = 480.0
    public var maxWidth = 1000.0
    public var widthStep = 80.0
    public var minLineHeight = 1.3
    public var maxLineHeight = 2.0
    public var lineHeightStep = 0.1

    public init() {}

    /// From the settings' values (`reader.*` keys); missing keys keep the defaults.
    public init(values: [String: SchemaValue]) {
        func number(_ key: String, _ fallback: Double) -> Double {
            values["reader." + key]?.doubleValue ?? fallback
        }
        minSize = number("min_font_size", minSize)
        maxSize = max(number("max_font_size", maxSize), minSize)
        sizeStep = max(number("font_step", sizeStep), 0.5)
        minWidth = number("min_width", minWidth)
        maxWidth = max(number("max_width", maxWidth), minWidth)
        widthStep = max(number("width_step", widthStep), 1)
        minLineHeight = number("min_line_height", minLineHeight)
        maxLineHeight = max(number("max_line_height", maxLineHeight), minLineHeight)
        lineHeightStep = max(number("line_height_step", lineHeightStep), 0.01)
    }

    public func canGrowText(_ look: ReaderLook) -> Bool { look.size + 0.001 < maxSize }
    public func canShrinkText(_ look: ReaderLook) -> Bool { look.size - 0.001 > minSize }
    public func canWiden(_ look: ReaderLook) -> Bool { look.width + 0.001 < maxWidth }
    public func canNarrow(_ look: ReaderLook) -> Bool { look.width - 0.001 > minWidth }

    public func largerText(_ look: ReaderLook) -> ReaderLook {
        var next = look
        next.size = min(look.size + sizeStep, maxSize)
        return next
    }

    public func smallerText(_ look: ReaderLook) -> ReaderLook {
        var next = look
        next.size = max(look.size - sizeStep, minSize)
        return next
    }

    public func wider(_ look: ReaderLook) -> ReaderLook {
        var next = look
        next.width = min(look.width + widthStep, maxWidth)
        return next
    }

    public func narrower(_ look: ReaderLook) -> ReaderLook {
        var next = look
        next.width = max(look.width - widthStep, minWidth)
        return next
    }

    public func moreSpacing(_ look: ReaderLook) -> ReaderLook {
        var next = look
        next.lineHeight = min(Self.hundredths(look.lineHeight + lineHeightStep), maxLineHeight)
        return next
    }

    public func lessSpacing(_ look: ReaderLook) -> ReaderLook {
        var next = look
        next.lineHeight = max(Self.hundredths(look.lineHeight - lineHeightStep), minLineHeight)
        return next
    }

    private static func hundredths(_ value: Double) -> Double {
        (value * 100).rounded() / 100
    }
}
