import CoreGraphics
import Foundation

// The colour at the bottom edge of a web page (iPhone): the surface behind the bottom bar
// continues it, so the page looks as if it simply extended to the screen's bottom. The pure
// parts (colour parsing, choosing among the samples, what the surface is made of) live here;
// `WebKitPageHost` samples the page and `PhoneBrowserView` draws the surface.

/// An opaque sRGB colour, 0...255 per channel.
public struct EdgeRGB: Equatable, Hashable, Sendable {
    public let red: Int
    public let green: Int
    public let blue: Int

    public init(red: Int, green: Int, blue: Int) {
        self.red = min(max(red, 0), 255)
        self.green = min(max(green, 0), 255)
        self.blue = min(max(blue, 0), 255)
    }

    /// Reads `#rgb`, `#rrggbb`, `rgb(r, g, b)`, `rgba(r, g, b, a)`, `rgb(r g b / a)` or a bare
    /// `r,g,b`. A colour with an alpha under `minimumAlpha` is not opaque enough to be the
    /// page's colour: nil. Percentages and other notations are not read (nil).
    public init?(css: String, minimumAlpha: Double = 0.9) {
        let text = css.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
        if text.hasPrefix("#") {
            guard let parsed = Self.hex(String(text.dropFirst())) else { return nil }
            self.init(red: parsed.red, green: parsed.green, blue: parsed.blue)
            return
        }
        var body = Substring(text)
        if let open = text.firstIndex(of: "("), let close = text.lastIndex(of: ")"), open < close {
            body = text[text.index(after: open)..<close]
        }
        let parts = body.split(whereSeparator: { ",/ \t".contains($0) })
        guard parts.count == 3 || parts.count == 4 else { return nil }
        let numbers = parts.compactMap { Double($0) }
        guard numbers.count == parts.count else { return nil }
        if numbers.count == 4, numbers[3] < minimumAlpha { return nil }
        self.init(
            red: Int(numbers[0].rounded()), green: Int(numbers[1].rounded()), blue: Int(numbers[2].rounded()))
    }

    private static func hex(_ digits: String) -> EdgeRGB? {
        let chars = Array(digits)
        guard chars.allSatisfy({ $0.isHexDigit }) else { return nil }
        var pairs: [String] = []
        switch chars.count {
        case 3:
            pairs = chars.map { String([$0, $0]) }
        case 6:
            for start in stride(from: 0, to: 6, by: 2) { pairs.append(String([chars[start], chars[start + 1]])) }
        default:
            return nil
        }
        let values = pairs.compactMap { Int($0, radix: 16) }
        guard values.count == 3 else { return nil }
        return EdgeRGB(red: values[0], green: values[1], blue: values[2])
    }

    /// Perceived brightness, 0 (black) ... 1 (white).
    public var luma: Double {
        (0.2126 * Double(red) + 0.7152 * Double(green) + 0.0722 * Double(blue)) / 255
    }
}

/// The samples of a page's bottom edge, and what to make of them.
public enum PageEdgeSamples {
    /// The page script's answer: one entry per sampled point (left to right), `r,g,b` or empty
    /// where the colour is not known (an image or gradient paints there), joined by `|`.
    public static func parse(_ raw: String) -> [EdgeRGB?] {
        raw.split(separator: "|", omittingEmptySubsequences: false).map { EdgeRGB(css: String($0)) }
    }

    /// The colour most of the samples agree on. Fewer than half known: nil (the page paints a
    /// picture there). A tie goes to the sample nearest the middle.
    public static func choose(_ samples: [EdgeRGB?]) -> EdgeRGB? {
        guard !samples.isEmpty else { return nil }
        let known = samples.compactMap { $0 }
        guard !known.isEmpty, known.count * 2 >= samples.count else { return nil }
        var counts: [EdgeRGB: Int] = [:]
        for color in known { counts[color, default: 0] += 1 }
        let best = counts.values.max() ?? 0
        let middle = Double(samples.count - 1) / 2
        // Nearest the middle first, the left one on equal distance.
        let byCentre = samples.indices.sorted { left, right in
            let a = abs(Double(left) - middle)
            let b = abs(Double(right) - middle)
            return a == b ? left < right : a < b
        }
        for index in byCentre {
            if let color = samples[index], counts[color] == best { return color }
        }
        return nil
    }

    /// What the surface uses: the sampled colour, else the colour WebKit draws under the page,
    /// else the page's theme colour.
    public static func resolve(sampled: EdgeRGB?, underPage: EdgeRGB?, theme: EdgeRGB?) -> EdgeRGB? {
        sampled ?? underPage ?? theme
    }
}

/// The surface behind the iPhone's bottom bar.
public enum PhoneSurface {
    public enum Fill: Equatable, Sendable {
        /// Nothing: the start page's wallpaper continues behind the bar.
        case clear
        /// A page without a colour yet (loading): the system background.
        case system
        case color(EdgeRGB)
    }

    public static func fill(hasPage: Bool, color: EdgeRGB?) -> Fill {
        guard hasPage else { return .clear }
        guard let color else { return .system }
        return .color(color)
    }

    /// What the status bar's text (time, battery) should look like over a top strip.
    public enum StatusBarContent: Equatable, Sendable {
        /// The system decides (follows the light or dark appearance).
        case automatic
        /// White text, for a dark strip.
        case light
        /// Black text, for a light strip.
        case dark
    }

    /// Luma above which a strip counts as light and gets dark text.
    public static let lightStripLuma = 0.5

    /// The status bar text for the strip behind it. The start page's wallpaper has a dark scrim
    /// under the status bar (and is dimmed), so it always gets light text; a page without a
    /// colour yet follows the system appearance; a known colour decides by its luma.
    public static func statusBarContent(for fill: Fill) -> StatusBarContent {
        switch fill {
        case .clear: return .light
        case .system: return .automatic
        case .color(let rgb): return rgb.luma > lightStripLuma ? .dark : .light
        }
    }

    /// The page's JavaScript: the colour of the first opaque background under three points just
    /// above the viewport's bottom, walking up the elements at each point. One string, see
    /// `PageEdgeSamples.parse`.
    public static let sampleScript = """
        (() => {
          const w = window.innerWidth, h = window.innerHeight;
          if (!w || !h) return "";
          const y = Math.max(h - 2, 0);
          const rgba = /^rgba?\\((\\d+),\\s*(\\d+),\\s*(\\d+)(?:,\\s*([\\d.]+))?\\)$/;
          const out = [];
          for (const f of [0.1, 0.5, 0.9]) {
            let found = "";
            try {
              const stack = document.elementsFromPoint(Math.round(w * f), y);
              const root = document.documentElement;
              if (root && !stack.includes(root)) stack.push(root);
              for (const e of stack) {
                const s = getComputedStyle(e);
                const m = rgba.exec(s.backgroundColor);
                if (m && (m[4] === undefined || parseFloat(m[4]) >= 0.9)) {
                  found = m[1] + "," + m[2] + "," + m[3];
                  break;
                }
                if (s.backgroundImage && s.backgroundImage !== "none") break;
              }
            } catch (_) {}
            out.push(found);
          }
          return out.join("|");
        })()
        """

    /// The same for the viewport's top edge (one point below it): the colour behind the status
    /// bar.
    public static var topSampleScript: String {
        sampleScript.replacingOccurrences(of: "Math.max(h - 2, 0)", with: "1")
    }
}

/// A page host that reports the colour of its bottom edge (the iPhone's surface behind the
/// bar). Separate from `PageHost`, so hosts without a web view need nothing.
@MainActor
public protocol PageEdgeHost: PageHost {
    /// The page's bottom edge colour, after a load and once scrolling settles (nil: unknown).
    var onBottomEdgeColor: ((EdgeRGB?) -> Void)? { get set }
    /// The page's area changed size; the argument is the scroll offset after the change.
    var onViewportResize: ((CGFloat) -> Void)? { get set }
    /// The page's top edge colour (the iPhone's strip behind the status bar), sampled together
    /// with the bottom edge (nil: unknown).
    var onTopEdgeColor: ((EdgeRGB?) -> Void)? { get set }
    /// Seconds between two samples while the page scrolls (`layout.phone_surface_sample_ms`).
    var edgeSampleInterval: TimeInterval { get set }
    /// Samples now.
    func sampleBottomEdge()
}
