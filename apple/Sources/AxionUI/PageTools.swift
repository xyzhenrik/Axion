import AxionKit
import Foundation

// The page tools of the Mac toolbar and menus (zoom, find, print, screenshot, reader, the web
// inspector): the pure rules here, the protocol a page host implements, and `PageToolsModel`
// (PageToolsModel.swift) that the window talks to.

/// The zoom levels Zoom In and Zoom Out step through (Chromium's and Safari's presets).
public enum ZoomSteps {
    public static let presets: [Double] = [25, 33, 50, 67, 75, 80, 90, 100, 110, 125, 150, 175, 200, 250, 300, 400, 500]

    /// The next level above `percent` (a zoom set elsewhere, 120 %, steps to the next preset).
    public static func zoomedIn(from percent: Double) -> Double {
        presets.first { $0 > percent + 0.5 } ?? presets[presets.count - 1]
    }

    /// The next level below `percent`.
    public static func zoomedOut(from percent: Double) -> Double {
        presets.last { $0 < percent - 0.5 } ?? presets[0]
    }

    public static func canZoomIn(from percent: Double) -> Bool { percent + 0.5 < presets[presets.count - 1] }
    public static func canZoomOut(from percent: Double) -> Bool { percent - 0.5 > presets[0] }

    /// `125%`.
    public static func label(_ percent: Double) -> String {
        "\(Int(percent.rounded()))%"
    }
}

/// Where Find on Page is: the typed text, whether the page has it, and "3 of 12". WebKit's find
/// API says only whether a match exists, so the count comes from a script (`countMatches`) and
/// the position from stepping through it.
public struct FindProgress: Equatable, Sendable {
    public var query = ""
    /// The page has the text (nothing typed counts as found).
    public var found = true
    /// How many times the text occurs (0 before it is counted).
    public var total = 0
    /// The match the page shows, 1-based; 0 before the first one.
    public var current = 0

    public init() {}

    /// A new text: nothing counted yet.
    public mutating func begin(_ text: String) {
        query = text
        found = true
        total = 0
        current = 0
    }

    /// The first search of the text answered.
    public mutating func answered(found: Bool, total: Int) {
        self.found = found
        self.total = found ? max(total, 1) : 0
        current = found ? 1 : 0
    }

    /// Next or Previous: the position moves around the matches (the page wraps the same way).
    public mutating func step(backwards: Bool, found: Bool) {
        self.found = found
        guard found, total > 0 else {
            current = 0
            return
        }
        if current == 0 {
            current = backwards ? total : 1
        } else if backwards {
            current = current == 1 ? total : current - 1
        } else {
            current = current == total ? 1 : current + 1
        }
    }

    /// `3 of 12` (`joiner` is the translated "of"); nil without a count, or when not found.
    public func label(joiner: String) -> String? {
        guard found, total > 0, current > 0 else { return nil }
        return "\(current) \(joiner) \(total)"
    }
}

/// The file name of a saved screenshot (`Axion Screenshot example.com 2026-12-18 at 14.03.22.png`).
public enum ScreenshotNaming {
    public static func fileName(host: String?, date: Date, fullPage: Bool, timeZone: TimeZone = .current) -> String {
        let formatter = DateFormatter()
        formatter.locale = Locale(identifier: "en_US_POSIX")
        formatter.timeZone = timeZone
        formatter.dateFormat = "yyyy-MM-dd 'at' HH.mm.ss"
        let site = (host ?? "").filter { !"/:\\".contains($0) }
        let middle = site.isEmpty ? "" : " " + site
        return "Axion Screenshot" + middle + " " + formatter.string(from: date) + (fullPage ? ".pdf" : ".png")
    }
}

/// What the Reader script told about the page of a tab.
public struct ReaderPageState: Equatable, Sendable {
    /// The page has an article (Reader view can open).
    public var readable = false
    /// Reader view is showing.
    public var active = false

    public init(readable: Bool = false, active: Bool = false) {
        self.readable = readable
        self.active = active
    }

    /// The Reader button works: there is an article, or Reader view is open (to close it).
    public var isEnabled: Bool { readable || active }

    /// The state after the page said something: a check sets both flags, opening or closing
    /// Reader view sets `active` (an open article is readable).
    public func applying(_ message: ReaderMessage) -> ReaderPageState {
        if message.isProbe {
            return ReaderPageState(readable: message.readable || message.active, active: message.active)
        }
        return ReaderPageState(readable: readable || message.active, active: message.active)
    }
}

/// What the toolbar's Tab Groups capsule shows for the shown tab set.
public struct TabGroupsCapsule: Equatable, Sendable {
    /// The shown group's name (an untitled one: `untitled`), nil when no group is shown.
    public var title: String?
    public var color: TabGroupColor?
    public var groupID: UUID?

    public static func make(shownSet: TabSet, groups: [TabGroup], untitled: String) -> TabGroupsCapsule {
        guard case .group(let id) = shownSet, let group = groups.first(where: { $0.id == id }) else {
            return TabGroupsCapsule(title: nil, color: nil, groupID: nil)
        }
        return TabGroupsCapsule(
            title: group.name.isEmpty ? untitled : group.name, color: group.color, groupID: group.id)
    }
}

/// A picture of a page for a file: PNG of the visible part, or a PDF of the whole page.
public struct PageCapture: Sendable {
    public let data: Data
    public let isPDF: Bool

    public init(data: Data, isPDF: Bool) {
        self.data = data
        self.isPDF = isPDF
    }
}

/// What a page host that has page tools adds (`WebKitPageHost` does; the hosts of tests do not).
@MainActor
public protocol PageToolsHost: PageHost {
    /// Searches the page for `text`, scrolling to the match and selecting it; `completion` says
    /// whether there is one.
    func find(_ text: String, backwards: Bool, caseSensitive: Bool, completion: @escaping @MainActor (Bool) -> Void)
    /// How often the page's text has `text` (a script over the document's text).
    func countMatches(of text: String, caseSensitive: Bool, completion: @escaping @MainActor (Int) -> Void)
    /// Removes the find selection.
    func clearFind()
    /// Opens the print panel for the page.
    func printPage()
    /// A picture of the page: the visible part as PNG, or all of it as PDF. nil: not drawn.
    func capturePage(fullPage: Bool, completion: @escaping @MainActor (PageCapture?) -> Void)
    /// The zoom the page has now, in percent.
    var zoomPercent: Double { get }
    /// A zoom for this tab alone (not remembered for the site); nil: back to the settings'.
    func setZoomPercent(_ percent: Double?)
    /// Runs a Reader script (enter, apply, exit, probe) in the page.
    func runReaderScript(_ script: String)
    /// The Reader script reported (a page checked, Reader view opened or closed).
    var onReaderMessage: ((ReaderMessage) -> Void)? { get set }
}
