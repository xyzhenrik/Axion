import AxionKit
import Foundation
import Observation

#if os(macOS)
    import AppKit
#endif

/// The page tools of one browser window: zoom, Find on Page, print, screenshot, Reader view and
/// the web inspector, for the selected tab. The toolbar items, the menus and the shortcuts all
/// call this; the work is done by the page host (`PageToolsHost`).
@MainActor
@Observable
public final class PageToolsModel {
    /// The Find bar is open.
    public var showsFindBar = false
    /// What the Find bar's field holds.
    public var findText = ""
    public var caseSensitive = false
    public private(set) var find = FindProgress()
    /// Goes up whenever the Find bar is asked for, so its field takes the focus again.
    public private(set) var findFocusCount = 0
    /// A short message at the bottom of the window (zoom level, where a screenshot went); it
    /// clears itself.
    public private(set) var notice: String?
    /// The file a notice may reveal (the screenshot).
    public private(set) var noticeFile: URL?
    /// What each tab's Reader script said.
    public private(set) var readerStates: [UUID: ReaderPageState] = [:]
    /// Reader view's look and limits (the Aa menu).
    @ObservationIgnored public let reader: ReaderController

    @ObservationIgnored private weak var browser: BrowserModel?
    @ObservationIgnored private var settings: AxionSettings?
    @ObservationIgnored private var noticeTask: Task<Void, Never>?
    @ObservationIgnored private var findTask: Task<Void, Never>?
    /// How long a notice stays (seconds).
    @ObservationIgnored public var noticeDuration: Double = 2.5

    init(browser: BrowserModel, profile: AxionProfile?) {
        self.browser = browser
        settings = profile.flatMap { try? AxionSettings(configDirectory: $0.configDirectory) }
        reader = ReaderController(profile: profile)
    }

    private var selectedID: UUID? { browser?.selectedTabID }

    private var toolsHost: (any PageToolsHost)? {
        guard browser?.selectedTab?.isStartPage == false else { return nil }
        return browser?.selectedHost as? any PageToolsHost
    }

    /// A page is shown that the tools can act on.
    public var hasPage: Bool { toolsHost != nil }

    /// Called when a tab's host is made: Reader view's scripts and messages.
    func attach(_ host: any PageToolsHost, tab id: UUID) {
        (host as? WebKitPageHost)?.reader = reader
        host.onReaderMessage = { [weak self] message in
            guard let self else { return }
            let before = self.readerStates[id] ?? ReaderPageState()
            let after = before.applying(message)
            if after != before { self.readerStates[id] = after }
        }
    }

    /// A tab went away.
    func forget(tab id: UUID) {
        readerStates[id] = nil
    }

    // MARK: Zoom

    /// The selected page's zoom in percent (100 without a page).
    public var zoomPercent: Double { toolsHost?.zoomPercent ?? 100 }

    public var canZoomIn: Bool { hasPage && ZoomSteps.canZoomIn(from: zoomPercent) }
    public var canZoomOut: Bool { hasPage && ZoomSteps.canZoomOut(from: zoomPercent) }

    public func zoomIn() {
        guard canZoomIn else { return }
        setZoom(ZoomSteps.zoomedIn(from: zoomPercent))
    }

    public func zoomOut() {
        guard canZoomOut else { return }
        setZoom(ZoomSteps.zoomedOut(from: zoomPercent))
    }

    /// Actual Size: the settings' default zoom (`zoom.default_percent`).
    public func resetZoom() {
        guard hasPage else { return }
        setZoom(nil)
    }

    /// `percent` for the site (`zoom.remember_per_site`), or for this tab alone; nil: the default.
    private func setZoom(_ percent: Double?) {
        guard let host = toolsHost, let browser else { return }
        let settings = browser.appleSettings.settings
        let wanted = percent ?? settings.zoomDefaultPercent
        // A zoom of the default size is no choice of the site.
        let stored = abs(wanted - settings.zoomDefaultPercent) < 0.5 ? nil : wanted
        if settings.remembersZoomPerSite, let site = browser.websiteSettingsSite {
            host.setZoomPercent(nil)
            browser.appleSettings.setZoom(percent: stored, site: site)
        } else {
            host.setZoomPercent(stored)
        }
        show(notice: ZoomSteps.label(wanted))
    }

    // MARK: Find on Page

    /// Opens the Find bar (Command-F) with the selected text kept as it was.
    public func beginFind() {
        guard hasPage else { return }
        showsFindBar = true
        findFocusCount += 1
    }

    public func closeFind() {
        guard showsFindBar else { return }
        showsFindBar = false
        findTask?.cancel()
        (browser?.selectedHost as? any PageToolsHost)?.clearFind()
        find = FindProgress()
    }

    /// The field's text changed: searches from the start of the page (the text is selected as
    /// it is found), then counts the matches.
    public func findTextChanged() {
        findTask?.cancel()
        guard let host = toolsHost else { return }
        let text = findText
        find.begin(text)
        guard !text.isEmpty else {
            host.clearFind()
            return
        }
        let sensitive = caseSensitive
        findTask = Task { [weak self] in
            // A short pause: typing does not search at every key.
            try? await Task.sleep(for: .milliseconds(120))
            guard !Task.isCancelled, let self else { return }
            host.find(text, backwards: false, caseSensitive: sensitive) { [weak self] found in
                guard let self, self.findText == text else { return }
                guard found else {
                    self.find.answered(found: false, total: 0)
                    return
                }
                host.countMatches(of: text, caseSensitive: sensitive) { [weak self] total in
                    guard let self, self.findText == text else { return }
                    self.find.answered(found: true, total: total)
                }
            }
        }
    }

    /// Find Next / Find Previous (Command-G, Shift-Command-G).
    public func findNext(backwards: Bool = false) {
        guard let host = toolsHost else { return }
        if !showsFindBar { showsFindBar = true }
        guard !findText.isEmpty else { return }
        let text = findText
        host.find(text, backwards: backwards, caseSensitive: caseSensitive) { [weak self] found in
            guard let self, self.findText == text else { return }
            self.find.step(backwards: backwards, found: found)
        }
    }

    // MARK: Print and screenshot

    public func printPage() {
        toolsHost?.printPage()
    }

    /// The visible part of the page as a PNG in Downloads (`fullPage`: all of it as a PDF).
    public func screenshot(fullPage: Bool = false) {
        guard let host = toolsHost, let browser else { return }
        let site = browser.websiteSettingsSite
        host.capturePage(fullPage: fullPage) { [weak self] capture in
            guard let self else { return }
            guard let capture else {
                self.show(notice: WebKitPageHost.localizer("The screenshot could not be taken."))
                return
            }
            self.save(capture, site: site)
        }
    }

    private func save(_ capture: PageCapture, site: String?) {
        let folder = FileManager.default.urls(for: .downloadsDirectory, in: .userDomainMask).first
        guard let folder else { return }
        let name = ScreenshotNaming.fileName(host: site, date: Date(), fullPage: capture.isPDF)
        let file = WebKitPageHost.uniqueFile(named: name, in: folder)
        do {
            try capture.data.write(to: file, options: .atomic)
            show(notice: WebKitPageHost.localizer("Screenshot saved to Downloads."), file: file)
        } catch {
            show(notice: error.localizedDescription)
        }
    }

    /// Shows the saved file in Finder.
    public func revealNoticeFile() {
        #if os(macOS)
            if let noticeFile { NSWorkspace.shared.activateFileViewerSelecting([noticeFile]) }
        #endif
    }

    // MARK: Reader view

    public var readerState: ReaderPageState {
        selectedID.flatMap { readerStates[$0] } ?? ReaderPageState()
    }

    /// Reader view can be opened or closed for the selected page.
    public var canToggleReader: Bool {
        hasPage && reader.isOffered && readerState.isEnabled
    }

    /// Reader view on or off for the selected page (Shift-Command-R).
    public func toggleReader() {
        guard canToggleReader, let host = toolsHost else { return }
        if readerState.active {
            host.runReaderScript(ReaderScripts.exit)
        } else if let script = reader.enterScript() {
            reader.refresh()
            host.runReaderScript(script)
        }
    }

    /// The Aa menu changed the look: it applies to the open article and is saved.
    public func setReaderLook(_ look: ReaderLook) {
        guard let script = reader.setLook(look), readerState.active else { return }
        toolsHost?.runReaderScript(script)
    }

    // MARK: Web inspector

    /// `devtools.enabled`: pages can be inspected from Safari's Develop menu.
    public var inspectorEnabled: Bool {
        browser?.appleSettings.settings.developerTools ?? false
    }

    /// Turns the inspector on or off for every page (the setting is saved). WebKit has no way
    /// to open the inspector from inside the app: while it is on, the page shows up in Safari's
    /// Develop menu under this Mac.
    public func toggleInspector() {
        guard let settings, let browser else { return }
        let next = !inspectorEnabled
        do {
            try settings.set("devtools.enabled", .bool(next))
            try settings.save()
        } catch {
            show(notice: error.localizedDescription)
            return
        }
        browser.appleSettings.reload()
        if next {
            show(notice: WebKitPageHost.localizer("Web Inspector is on. Open it from Safari: Develop > this Mac > the page."))
        } else {
            show(notice: WebKitPageHost.localizer("Web Inspector is off."))
        }
    }

    // MARK: Notice

    func show(notice message: String, file: URL? = nil) {
        notice = message
        noticeFile = file
        noticeTask?.cancel()
        let seconds = noticeDuration
        noticeTask = Task { [weak self] in
            try? await Task.sleep(for: .seconds(seconds))
            guard !Task.isCancelled else { return }
            self?.notice = nil
            self?.noticeFile = nil
        }
    }

    public func dismissNotice() {
        noticeTask?.cancel()
        notice = nil
        noticeFile = nil
    }
}
