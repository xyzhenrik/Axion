import AxionKit
import Foundation
import Observation

#if os(macOS)
    import AppKit
#endif

/// Reader view's scripts and look. The article extraction is the desktop's own `reader.js`
/// (`axion-reader`, handed over by the core): in WebKit it runs in an isolated content world of
/// every top-level document, and its messages (`probe`, `state`) reach the host through a
/// script message handler instead of Chromium's console hook.
///
/// The look (font, size, spacing, width, theme) is `reader.*` of `config.toml`, the same keys the
/// desktop uses; a change made in the Aa menu is saved at once. (`reader.remember_per_site` is
/// not used on Apple: one look for every site.)
@MainActor
@Observable
public final class ReaderController {
    /// The name of the message handler the shim posts to.
    public static let handlerName = "axionReader"

    /// Turns the script's console hook into a message to the handler. The script runs in its own
    /// world, so this `console` is that world's alone.
    static let shim = """
        (() => {
          const original = console.debug.bind(console);
          console.debug = (message) => {
            if (typeof message === 'string' && message.charCodeAt(0) === 1) {
              window.webkit.messageHandlers.\(handlerName).postMessage(message);
            } else {
              original(message);
            }
          };
        })();
        """

    @ObservationIgnored private let settings: AxionSettings?
    public private(set) var look: ReaderLook
    public private(set) var limits: ReaderLimits
    /// `reader.button`: Reader is offered in the menus (and the toolbar item works).
    public private(set) var isOffered: Bool
    /// The script for top-level documents (nil without settings: the tab has no Reader view).
    public let pageScript: String?

    public init(settings: AxionSettings?) {
        self.settings = settings
        look = settings?.readerLook() ?? ReaderLook()
        let values = settings?.values() ?? [:]
        limits = ReaderLimits(values: values)
        isOffered = values["reader.button"]?.boolValue ?? true
        pageScript = settings.map { Self.shim + "\n" + $0.readerPageScript() }
    }

    /// The model of a profile's `config.toml` (nil profile: no Reader view).
    public convenience init(profile: AxionProfile?) {
        self.init(settings: profile.flatMap { try? AxionSettings(configDirectory: $0.configDirectory) })
    }

    /// Reads the look and limits again (Settings or the desktop may have changed the file).
    public func refresh() {
        guard let settings else { return }
        _ = try? settings.reload()
        look = settings.readerLook()
        let values = settings.values()
        limits = ReaderLimits(values: values)
        isOffered = values["reader.button"]?.boolValue ?? true
    }

    /// The Automatic theme follows the app's appearance.
    static var isDark: Bool {
        #if os(macOS)
            return NSApp?.effectiveAppearance.bestMatch(from: [.darkAqua, .aqua]) == .darkAqua
        #else
            return false
        #endif
    }

    private var readLabel: String {
        WebKitPageHost.localizer("{n} min read")
    }

    /// The script that swaps the page for its article.
    public func enterScript() -> String? {
        try? settings?.readerEnterScript(look: look, dark: Self.isDark, readLabel: readLabel)
    }

    /// The script that applies `look` to the open article.
    public func applyScript() -> String? {
        try? settings?.readerApplyScript(look: look, dark: Self.isDark, readLabel: readLabel)
    }

    /// Makes `next` the look (saved at once) and returns the script that applies it.
    public func setLook(_ next: ReaderLook) -> String? {
        guard next != look else { return nil }
        look = next
        save(next)
        return applyScript()
    }

    private func save(_ look: ReaderLook) {
        guard let settings else { return }
        do {
            try settings.set("reader.font", .string(look.font))
            try settings.set("reader.font_size", .float(look.size))
            try settings.set("reader.line_height", .float(look.lineHeight))
            try settings.set("reader.width", .float(look.width))
            try settings.set("reader.theme", .string(look.theme))
            try settings.save()
        } catch {
            // The look still applies for this session; it is just not remembered.
        }
    }
}
