import AxionKit
import Foundation
import Observation
import WebKit

#if os(macOS)
    import AppKit
#endif

/// A running transfer the controller watches: a `WKDownload` in the app, a fake in tests.
@MainActor
public protocol DownloadTransfer: AnyObject {
    /// Bytes received so far.
    var receivedBytes: Int64 { get }
    /// Bytes expected in all; 0 or less when the server did not say.
    var expectedBytes: Int64 { get }
    /// Stops the transfer. `completion` gets the resume data when the server allows resuming.
    func cancel(completion: @escaping @MainActor (Data?) -> Void)
}

/// What the rows of running downloads show besides the stored fields.
public struct DownloadLive: Equatable, Sendable {
    public var bytesPerSecond: Double = 0
    public var secondsLeft: TimeInterval?

    public init(bytesPerSecond: Double = 0, secondsLeft: TimeInterval? = nil) {
        self.bytesPerSecond = bytesPerSecond
        self.secondsLeft = secondsLeft
    }
}

/// The downloads of the app's profile: the list (running, paused, ended) with progress, speed and
/// time left, pause / resume / cancel / retry, and the list kept in the core (`downloads` table)
/// so it survives restarts. One per profile and process, shared by the windows and every tab's
/// page host (`controller(for:)`).
///
/// WebKit side: a page host turns a navigation into a `WKDownload` and hands it to `adopt`; this
/// controller is its delegate (through `DownloadDelegate`), picks the destination (the Mac's
/// Downloads folder or `downloads.directory`, a save panel with `downloads.ask_where_to_save`;
/// iOS and iPadOS: the folder the user granted once (`DownloadFolderGrant`), else
/// `Documents/Downloads`, which the Files app shows) and polls the transfer's
/// progress. Pause cancels the transfer and keeps WebKit's resume data in
/// `<profile>/downloads/resume/<id>.resume`; Resume feeds it to `WKWebView.resumeDownload`.
///
/// Everything a UI needs is observable (`items`, `live`, `runningCount`, `overallFraction`), so
/// a Live Activity can follow it later.
@MainActor
@Observable
public final class DownloadsController {
    /// The list, newest first: running and paused downloads and ended ones.
    public private(set) var items: [DownloadItem] = []
    /// Speed and time left of the running ones, by id.
    public private(set) var live: [Int64: DownloadLive] = [:]
    /// The `downloads.*` settings as of the last read.
    public private(set) var settings = DownloadSettings()
    /// Goes up when a download starts (the Mac opens its popover).
    public private(set) var startedCount = 0
    /// Goes up when a download ended (finished or failed).
    public private(set) var endedCount = 0

    @ObservationIgnored private let profile: AxionProfile?
    @ObservationIgnored private var configStore: AxionSettings?
    @ObservationIgnored private var active: [Int64: ActiveTransfer] = [:]
    @ObservationIgnored private var contexts: [ObjectIdentifier: DownloadContext] = [:]
    @ObservationIgnored private var ticker: Task<Void, Never>?
    @ObservationIgnored private var nextTransientID: Int64 = -1
    @ObservationIgnored private weak var anyWebView: WKWebView?
    /// Used to resume or retry when no page is open; kept alive while it has downloads.
    @ObservationIgnored private var spareWebView: WKWebView?
    @ObservationIgnored private lazy var delegate = DownloadDelegate(controller: self)

    @ObservationIgnored public var notifier: any DownloadNotifying
    @ObservationIgnored public var localizer: Localizer
    /// Shows the Downloads screen (a tapped notification, a failed open).
    @ObservationIgnored public var onShowDownloads: (() -> Void)?
    @ObservationIgnored public var onError: ((String) -> Void)?
    /// iOS and iPadOS: the Files folder the user granted for downloads (nil on the Mac). Downloads
    /// are staged in `stagingDirectory()` and moved into it when complete.
    @ObservationIgnored public var folderGrant: DownloadFolderGrant?
    /// The folder of new downloads instead of the platform's (tests).
    @ObservationIgnored public var directoryOverride: URL?
    @ObservationIgnored public var clock: () -> Date = { Date() }
    @ObservationIgnored let files = FileManager.default

    /// How often the transfers' progress is read.
    static let progressInterval: Duration = .milliseconds(500)
    /// How often the progress of a running download is written to the profile.
    static let persistInterval: TimeInterval = 2

    private static var shared: [String: DownloadsController] = [:]

    /// The controller of `profile` (one per profile directory); nil `profile` gives one that keeps
    /// the list in memory only.
    public static func controller(for profile: AxionProfile?) -> DownloadsController {
        guard let profile else { return DownloadsController(profile: nil) }
        let key = profile.profileDirectory.path
        if let existing = shared[key] { return existing }
        let notifier = DownloadNotifier()
        let made = DownloadsController(profile: profile, notifier: notifier)
        notifier.installDelegate()
        shared[key] = made
        return made
    }

    public init(
        profile: AxionProfile?, notifier: (any DownloadNotifying)? = nil,
        localizer: Localizer = Localizer.preferred()
    ) {
        self.profile = profile
        // A default argument would be built outside the main actor; the silent notifier is not.
        self.notifier = notifier ?? SilentDownloadNotifier()
        self.localizer = localizer
        configStore = profile.flatMap { try? AxionSettings(configDirectory: $0.configDirectory) }
        reloadSettings()
        reload()
        recoverInterrupted()
        applyListPolicy()
        self.notifier.onOpen = { [weak self] id in self?.openFromNotification(id) }
    }

    // MARK: Observable numbers

    public var runningItems: [DownloadItem] { items.filter { $0.state == .running } }
    /// Downloads that are not over (running or paused).
    public var unfinishedCount: Int { items.filter { $0.state.isActive }.count }
    public var runningCount: Int { runningItems.count }
    /// 0...1 over all running downloads whose size is known.
    public var overallFraction: Double? { DownloadAggregate.fraction(of: items) }
    public var hasEndedItems: Bool { items.contains { $0.state.isEnded } }

    // MARK: Settings

    /// Reads the `downloads.*` keys again (Settings or the desktop may have changed them).
    public func reloadSettings() {
        guard let configStore else { return }
        _ = try? configStore.reload()
        settings = DownloadSettings(values: configStore.values())
    }

    // MARK: The list

    /// Reads the list from the profile. Running and paused downloads keep their live values.
    public func reload() {
        guard let profile else { return }
        do {
            let stored = try profile.downloads(limit: Self.listReadLimit)
            let live = Dictionary(items.map { ($0.id, $0) }, uniquingKeysWith: { first, _ in first })
            items = stored.map { stored in
                active[stored.id] != nil ? (live[stored.id] ?? stored) : stored
            }
        } catch {
            onError?(error.localizedDescription)
        }
    }

    /// Entries read at most (a sane bound above `downloads.list_limit`).
    static let listReadLimit = 2000

    /// Downloads that were running when the app ended cannot go on: they are failed (a paused one
    /// keeps its resume data and stays paused).
    private func recoverInterrupted() {
        for item in items where item.state == .running && active[item.id] == nil {
            let hasResume = !item.resumePath.isEmpty && files.fileExists(atPath: item.resumePath)
            persist(
                replace(
                    item, state: hasResume ? .paused : .failed,
                    note: hasResume ? "" : localizer("Interrupted when Axion quit")))
        }
    }

    /// Drops the entries `downloads.list_limit` and `downloads.remove_list_items` say are over.
    private func applyListPolicy() {
        for item in DownloadListPolicy.expired(items, settings: settings, now: clock()) {
            discardFiles(of: item)
            try? profile?.removeDownload(id: item.id)
            items.removeAll { $0.id == item.id }
        }
    }

    // MARK: Folders

    /// The folder new downloads go to.
    public func destinationDirectory() -> URL {
        if let directoryOverride { return directoryOverride }
        #if os(macOS)
            let custom = settings.directory.trimmingCharacters(in: .whitespaces)
            if !custom.isEmpty {
                return URL(fileURLWithPath: (custom as NSString).expandingTildeInPath, isDirectory: true)
            }
            return files.urls(for: .downloadsDirectory, in: .userDomainMask).first
                ?? files.homeDirectoryForCurrentUser.appendingPathComponent("Downloads", isDirectory: true)
        #else
            let documents =
                files.urls(for: .documentDirectory, in: .userDomainMask).first
                ?? files.temporaryDirectory
            return documents.appendingPathComponent("Downloads", isDirectory: true)
        #endif
    }

    /// Where downloads wait while they run when a granted folder will take them (iOS).
    func stagingDirectory() -> URL {
        files.temporaryDirectory.appendingPathComponent("AxionDownloads", isDirectory: true)
    }

    /// A destination for a suggested name: sanitized, unique. `in`: a folder other than the
    /// download folder.
    func newDestination(for suggested: String, in folder: URL? = nil) -> URL {
        let directory = folder ?? destinationDirectory()
        try? files.createDirectory(at: directory, withIntermediateDirectories: true)
        let name = DownloadNames.unique(DownloadNames.sanitized(suggested)) {
            files.fileExists(atPath: directory.appendingPathComponent($0).path)
        }
        return directory.appendingPathComponent(name)
    }

    private func resumeFile(for id: Int64) -> URL? {
        profile?.profileDirectory.appendingPathComponent("downloads/resume/\(id).resume")
    }

    // MARK: Transfers (the testable core)

    /// Lists a transfer and starts watching it. `existingID` is a row that goes on (a resumed or
    /// retried download): `resumed` keeps the bytes it already had. Returns the row's id.
    @discardableResult
    public func register(
        transfer: any DownloadTransfer, url: String, fileName: String, mimeType: String,
        destination: URL, expectedSize: Int64, existingID: Int64? = nil, resumed: Bool = false
    ) -> Int64 {
        let now = clock()
        var id: Int64 = 0
        var base: Int64 = 0
        if let existingID, let old = item(existingID) {
            id = existingID
            base = resumed ? old.received : 0
            if let file = resumeFile(for: id) { try? files.removeItem(at: file) }
            // A restart forgets the old size until the server says it again.
            let newSize: Int64? = expectedSize > 0 ? expectedSize : (resumed ? nil : 0)
            let newMime: String? = mimeType.isEmpty ? nil : mimeType
            let updated = replace(
                old, state: .running, path: destination.path, fileName: fileName, mimeType: newMime,
                size: newSize, received: base, note: "", resumePath: "")
            persist(updated)
        } else {
            let known = max(expectedSize, 0)
            var newID: Int64 = nextTransientID
            if let profile {
                do {
                    newID = try profile.beginDownload(
                        url: url, path: destination.path, fileName: fileName, mimeType: mimeType, size: known)
                } catch {
                    onError?(error.localizedDescription)
                    nextTransientID -= 1
                }
            } else {
                nextTransientID -= 1
            }
            id = newID
            let started = DownloadItem(
                id: id, url: url, path: destination.path, fileName: fileName, mimeType: mimeType,
                size: known, state: .running, finished: now, note: "", received: 0, started: now,
                resumePath: "")
            items.insert(started, at: 0)
            startedCount += 1
            if settings.notifyWhenFinished { notifier.prepare() }
        }
        active[id] = ActiveTransfer(transfer: transfer, baseBytes: base, lastPersist: now)
        live[id] = DownloadLive()
        startTicking()
        return id
    }

    /// Reads every running transfer's progress (the ticker does this twice a second).
    public func tick() {
        let now = clock()
        for (id, running) in active {
            guard let old = item(id) else { continue }
            let received = max(running.transfer.receivedBytes, running.baseBytes)
            var size = old.size
            let expected = running.transfer.expectedBytes
            if expected > 0, expected >= received { size = expected }
            let updated = replace(old, size: size, received: received)
            replaceInList(updated)
            running.meter.sample(received: received, at: now)
            live[id] = DownloadLive(
                bytesPerSecond: running.meter.bytesPerSecond,
                secondsLeft: running.meter.secondsLeft(received: received, total: size))
            if now.timeIntervalSince(running.lastPersist) >= Self.persistInterval {
                running.lastPersist = now
                persist(updated)
            }
        }
        if active.isEmpty { ticker?.cancel(); ticker = nil }
    }

    private func startTicking() {
        guard ticker == nil else { return }
        ticker = Task { @MainActor [weak self] in
            while !Task.isCancelled {
                try? await Task.sleep(for: Self.progressInterval)
                guard let self else { return }
                self.tick()
            }
        }
    }

    /// The transfer ended successfully.
    public func finished(_ id: Int64) {
        guard active[id] != nil, let old = item(id) else { return }
        active[id] = nil
        live[id] = nil
        let size = fileSize(atPath: old.path) ?? max(old.received, old.size)
        let placed = deliverIfStaged(old)
        let done = replace(
            placed, state: .complete, size: size, received: size, note: "", resumePath: "", finished: clock())
        removeResumeFile(of: id)
        persist(done)
        endedCount += 1
        if settings.notifyWhenFinished { notifier.notify(done, localizer) }
        openIfSafe(done)
        releaseSpareWebView()
    }

    /// A finished download that waited in the staging folder moves into the granted folder; with
    /// no usable grant it moves to the app's own downloads folder. Other downloads stay.
    private func deliverIfStaged(_ item: DownloadItem) -> DownloadItem {
        guard let grant = folderGrant, item.path.hasPrefix(stagingDirectory().path + "/") else { return item }
        let delivery = grant.deliver(URL(fileURLWithPath: item.path), fallbackDirectory: destinationDirectory())
        return replace(item, path: delivery.url.path, fileName: delivery.url.lastPathComponent)
    }

    /// The transfer failed. Resume data, when WebKit gave some, makes Retry go on from there.
    public func failed(_ id: Int64, message: String, resumeData: Data?) {
        guard let running = active[id], let old = item(id) else { return }
        // A pause or a cancel the user asked for ends the transfer with an error as well.
        if running.intent != .idle {
            interrupted(id, resumeData: resumeData)
            return
        }
        active[id] = nil
        live[id] = nil
        let path = storeResume(resumeData, for: id)
        let failed = replace(
            old, state: .failed, note: message, resumePath: path, finished: clock())
        persist(failed)
        endedCount += 1
        if settings.notifyWhenFinished { notifier.notify(failed, localizer) }
        releaseSpareWebView()
    }

    /// Pauses a running download: the transfer is cancelled and its resume data kept.
    public func pause(_ id: Int64) {
        guard let running = active[id], running.intent == .idle,
            item(id)?.state.applying(.pause) != nil
        else { return }
        running.intent = .pausing
        running.transfer.cancel { [weak self] data in
            self?.interrupted(id, resumeData: data)
        }
    }

    /// The transfer stopped because it was paused (the first of the cancel's completion and the
    /// delegate's failure to say so settles it).
    private func interrupted(_ id: Int64, resumeData: Data?) {
        guard let running = active[id], let old = item(id) else { return }
        guard running.intent == .pausing else { return }
        active[id] = nil
        live[id] = nil
        let path = storeResume(resumeData, for: id)
        persist(replace(old, state: .paused, resumePath: path))
        releaseSpareWebView()
    }

    /// Cancels a running or paused download and deletes what it saved so far.
    public func cancel(_ id: Int64) {
        guard let old = item(id), old.state.applying(.cancel) != nil else { return }
        if let running = active[id] {
            running.intent = .cancelling
            running.transfer.cancel { _ in }
            active[id] = nil
            live[id] = nil
        }
        discardFiles(of: old)
        persist(replace(old, state: .cancelled, resumePath: "", finished: clock()))
        releaseSpareWebView()
    }

    /// Removes an entry from the list (a running one is cancelled first); the file stays unless
    /// the download did not finish.
    public func remove(_ id: Int64) {
        guard let old = item(id) else { return }
        if old.state.isActive { cancel(id) }
        removeResumeFile(of: id)
        try? profile?.removeDownload(id: id)
        items.removeAll { $0.id == id }
    }

    /// Empties the list of its ended entries (the files stay).
    public func clearEnded() {
        for old in items where old.state.isEnded { removeResumeFile(of: old.id) }
        do {
            try profile?.clearDownloads()
        } catch {
            onError?(error.localizedDescription)
        }
        items.removeAll { $0.state.isEnded }
    }

    // MARK: Resume and retry (WebKit)

    /// Goes on with a paused download from its resume data, or starts a failed, cancelled or
    /// paused one again from its address.
    public func resume(_ id: Int64) {
        guard let old = item(id), old.state.applying(.resume) != nil || old.state.applying(.retry) != nil,
            active[id] == nil, !starting.contains(id)
        else { return }
        starting.insert(id)
        let webView = hostWebView()
        if let file = resumeFile(for: id), let data = try? Data(contentsOf: file) {
            webView.resumeDownload(fromResumeData: data) { [weak self] download in
                MainActor.assumeIsolated {
                    self?.starting.remove(id)
                    self?.adoptResumed(download, id: id, webView: webView)
                }
            }
            return
        }
        guard let url = URL(string: old.url), !DownloadDecision.isPageMade(url) else {
            starting.remove(id)
            persist(replace(old, state: .failed, note: localizer("The page that made this file is gone")))
            return
        }
        webView.startDownload(using: URLRequest(url: url)) { [weak self] download in
            MainActor.assumeIsolated {
                self?.starting.remove(id)
                self?.adopt(download, pageURL: nil, rowID: id)
            }
        }
    }

    /// Alias of `resume`: the buttons say Retry on a download that failed or was cancelled.
    public func retry(_ id: Int64) { resume(id) }

    /// Rows whose resume or retry has been asked for and not yet answered.
    @ObservationIgnored private var starting: Set<Int64> = []

    /// A page host tells which web view is around, for resuming and retrying.
    public func attach(webView: WKWebView) {
        anyWebView = webView
    }

    private func hostWebView() -> WKWebView {
        if let anyWebView { return anyWebView }
        if let spareWebView { return spareWebView }
        let made = WKWebView(frame: .zero)
        spareWebView = made
        return made
    }

    private func releaseSpareWebView() {
        if active.isEmpty && starting.isEmpty { spareWebView = nil }
    }

    // MARK: Opening

    /// Opens the file with the system (the Mac); nil-safe.
    public func open(_ item: DownloadItem) {
        #if os(macOS)
            guard item.state == .complete, let file = item.fileURL, files.fileExists(atPath: file.path) else { return }
            NSWorkspace.shared.open(file)
        #endif
    }

    /// Shows the file in the Finder (the Mac).
    public func reveal(_ item: DownloadItem) {
        #if os(macOS)
            guard let file = item.fileURL, files.fileExists(atPath: file.path) else { return }
            NSWorkspace.shared.activateFileViewerSelecting([file])
        #endif
    }

    /// The saved file of a finished download when it is still there.
    public func existingFile(of item: DownloadItem) -> URL? {
        guard item.state == .complete, let file = item.fileURL else { return nil }
        // A file in the granted folder is only visible while its scope is open.
        var exists = false
        if let grant = folderGrant {
            exists = grant.withAccess { files.fileExists(atPath: file.path) }
        } else {
            exists = files.fileExists(atPath: file.path)
        }
        return exists ? file : nil
    }

    private func openIfSafe(_ item: DownloadItem) {
        #if os(macOS)
            if settings.openSafeFiles, SafeFiles.isSafe(fileName: item.fileName) { open(item) }
        #endif
    }

    private func openFromNotification(_ id: Int64) {
        #if os(macOS)
            if let item = item(id), existingFile(of: item) != nil {
                open(item)
                return
            }
        #endif
        onShowDownloads?()
    }

    // MARK: WebKit downloads

    /// Takes a `WKDownload` a page host made from a navigation: this controller is its delegate
    /// from now on. The row appears once the destination is known.
    public func adopt(_ download: WKDownload, pageURL: URL?, rowID: Int64? = nil) {
        download.delegate = delegate
        var context = DownloadContext()
        context.sourceURL = download.originalRequest?.url?.absoluteString ?? pageURL?.absoluteString ?? ""
        context.rowID = rowID
        contexts[ObjectIdentifier(download)] = context
    }

    private func adoptResumed(_ download: WKDownload, id: Int64, webView: WKWebView) {
        download.delegate = delegate
        var context = DownloadContext()
        context.rowID = id
        context.resumed = true
        guard let old = item(id) else { return }
        context.sourceURL = old.url
        contexts[ObjectIdentifier(download)] = context
        register(
            transfer: WebKitDownloadTransfer(download, webView: webView), url: old.url, fileName: old.fileName,
            mimeType: old.mimeType, destination: URL(fileURLWithPath: old.path), expectedSize: old.size,
            existingID: id, resumed: true)
    }

    func decideDestination(
        _ download: WKDownload, response: URLResponse, suggestedFilename: String,
        completion: @escaping (URL?) -> Void
    ) {
        reloadSettings()
        let key = ObjectIdentifier(download)
        var context = contexts[key] ?? DownloadContext()
        if context.sourceURL.isEmpty {
            context.sourceURL = download.originalRequest?.url?.absoluteString ?? response.url?.absoluteString ?? ""
        }
        contexts[key] = context
        let mime = response.mimeType ?? ""
        let expected = max(response.expectedContentLength, 0)

        if let id = context.rowID, let old = item(id) {
            // A resumed download goes on in its file (WebKit needs the place free: an empty
            // placeholder of the first run is removed, a file with content gets a new name); a
            // retried one starts over under its old name.
            var destination = URL(fileURLWithPath: old.path)
            if context.resumed {
                if files.fileExists(atPath: destination.path) {
                    if (fileSize(atPath: destination.path) ?? 0) == 0 {
                        try? files.removeItem(at: destination)
                    } else {
                        destination = newDestination(for: destination.lastPathComponent)
                    }
                }
                replaceInList(replace(old, path: destination.path, fileName: destination.lastPathComponent))
                if active[id] == nil {
                    register(
                        transfer: WebKitDownloadTransfer(download, webView: download.webView), url: old.url,
                        fileName: destination.lastPathComponent, mimeType: mime, destination: destination,
                        expectedSize: expected, existingID: id, resumed: true)
                }
                completion(destination)
            } else {
                if !old.path.isEmpty { try? files.removeItem(atPath: old.path) }
                let destination = newDestination(for: old.fileName.isEmpty ? suggestedFilename : old.fileName)
                register(
                    transfer: WebKitDownloadTransfer(download, webView: download.webView), url: old.url,
                    fileName: destination.lastPathComponent, mimeType: mime, destination: destination,
                    expectedSize: expected, existingID: id, resumed: false)
                completion(destination)
            }
            return
        }

        let begin: (URL?) -> Void = { [weak self] destination in
            guard let self else {
                completion(nil)
                return
            }
            guard let destination else {
                self.contexts[key] = nil
                completion(nil)
                return
            }
            let id = self.register(
                transfer: WebKitDownloadTransfer(download, webView: download.webView),
                url: context.sourceURL, fileName: destination.lastPathComponent, mimeType: mime,
                destination: destination, expectedSize: expected)
            self.contexts[key]?.rowID = id
            completion(destination)
        }
        #if os(macOS)
            if settings.askWhereToSave {
                askWhere(
                    DownloadNames.sanitized(suggestedFilename), window: download.webView?.window, then: begin)
                return
            }
        #endif
        if let grant = folderGrant {
            // iOS: the first download asks for the folder once; later ones go on silently. The
            // file waits in the staging folder until it is complete (no folder: it stays in the
            // app's own downloads folder, and the next download asks again).
            grant.ensureFolder { [weak self] granted in
                guard let self else {
                    begin(nil)
                    return
                }
                begin(self.newDestination(for: suggestedFilename, in: granted ? self.stagingDirectory() : nil))
            }
            return
        }
        begin(newDestination(for: suggestedFilename))
    }

    #if os(macOS)
        /// The save panel of `downloads.ask_where_to_save`.
        private func askWhere(_ name: String, window: NSWindow?, then: @escaping (URL?) -> Void) {
            let panel = NSSavePanel()
            panel.nameFieldStringValue = name
            panel.directoryURL = destinationDirectory()
            panel.canCreateDirectories = true
            let done: (NSApplication.ModalResponse) -> Void = { [weak self] response in
                guard response == .OK, let url = panel.url else {
                    then(nil)
                    return
                }
                // The panel asked about replacing an existing file; WebKit needs the place free.
                if let self, self.files.fileExists(atPath: url.path) {
                    try? self.files.removeItem(at: url)
                }
                then(url)
            }
            if let target = window ?? NSApp.keyWindow {
                panel.beginSheetModal(for: target, completionHandler: done)
            } else {
                panel.begin(completionHandler: done)
            }
        }
    #endif

    func downloadDidFinish(_ download: WKDownload) {
        let key = ObjectIdentifier(download)
        defer { contexts[key] = nil }
        guard let id = contexts[key]?.rowID else { return }
        finished(id)
    }

    func downloadDidFail(_ download: WKDownload, error: Error, resumeData: Data?) {
        let key = ObjectIdentifier(download)
        defer { contexts[key] = nil }
        // No row yet (the destination was not chosen, or the save panel was cancelled): nothing
        // to show.
        guard let id = contexts[key]?.rowID else { return }
        failed(id, message: Self.message(for: error), resumeData: resumeData)
    }

    /// A short sentence for an error of the download.
    static func message(for error: Error) -> String {
        let text = (error as NSError).localizedDescription
        return text.isEmpty ? String(describing: error) : text
    }

    // MARK: Helpers

    public func item(_ id: Int64) -> DownloadItem? {
        items.first { $0.id == id }
    }

    private func replace(
        _ old: DownloadItem, state: DownloadState? = nil, path: String? = nil, fileName: String? = nil,
        mimeType: String? = nil, size: Int64? = nil, received: Int64? = nil, note: String? = nil,
        resumePath: String? = nil, finished: Date? = nil
    ) -> DownloadItem {
        old.replacing(
            state: state, path: path, fileName: fileName, mimeType: mimeType, size: size, received: received,
            note: note, resumePath: resumePath, finished: finished)
    }

    private func replaceInList(_ updated: DownloadItem) {
        if let index = items.firstIndex(where: { $0.id == updated.id }) {
            items[index] = updated
        }
    }

    /// Updates the list and writes the row to the profile.
    private func persist(_ updated: DownloadItem) {
        replaceInList(updated)
        guard updated.id > 0, let profile else { return }
        do {
            try profile.updateDownload(updated)
        } catch {
            onError?(error.localizedDescription)
        }
    }

    private func fileSize(atPath path: String) -> Int64? {
        guard !path.isEmpty,
            let size = (try? files.attributesOfItem(atPath: path))?[.size] as? NSNumber
        else { return nil }
        return size.int64Value
    }

    private func storeResume(_ data: Data?, for id: Int64) -> String {
        guard let data, !data.isEmpty, let file = resumeFile(for: id) else { return "" }
        do {
            try files.createDirectory(at: file.deletingLastPathComponent(), withIntermediateDirectories: true)
            try data.write(to: file, options: .atomic)
            return file.path
        } catch {
            return ""
        }
    }

    private func removeResumeFile(of id: Int64) {
        if let file = resumeFile(for: id) { try? files.removeItem(at: file) }
    }

    /// Deletes the resume data and, unless the download finished, the partial file of an entry.
    private func discardFiles(of item: DownloadItem) {
        removeResumeFile(of: item.id)
        if item.state != .complete, !item.path.isEmpty {
            try? files.removeItem(atPath: item.path)
        }
    }
}

/// One transfer being watched.
@MainActor
final class ActiveTransfer {
    enum Intent { case idle, pausing, cancelling }

    let transfer: any DownloadTransfer
    /// Bytes a resumed download had before this transfer began.
    let baseBytes: Int64
    var meter = DownloadSpeedMeter()
    var lastPersist: Date
    var intent = Intent.idle

    init(transfer: any DownloadTransfer, baseBytes: Int64, lastPersist: Date) {
        self.transfer = transfer
        self.baseBytes = baseBytes
        self.lastPersist = lastPersist
    }
}

/// What is known of a `WKDownload` before and while it has a row.
struct DownloadContext {
    var sourceURL = ""
    var rowID: Int64?
    var resumed = false
}

/// A `WKDownload` as a transfer. It keeps the web view alive: closing the tab must not end the
/// download.
@MainActor
final class WebKitDownloadTransfer: DownloadTransfer {
    private let download: WKDownload
    private let webView: WKWebView?

    init(_ download: WKDownload, webView: WKWebView?) {
        self.download = download
        self.webView = webView
    }

    var receivedBytes: Int64 { download.progress.completedUnitCount }
    var expectedBytes: Int64 { download.progress.totalUnitCount }

    func cancel(completion: @escaping @MainActor (Data?) -> Void) {
        download.cancel { data in
            Task { @MainActor in completion(data) }
        }
    }
}

/// `WKDownloadDelegate` for the controller (it holds the controller weakly).
@MainActor
final class DownloadDelegate: NSObject, WKDownloadDelegate {
    private weak var controller: DownloadsController?

    init(controller: DownloadsController) {
        self.controller = controller
    }

    func download(
        _ download: WKDownload, decideDestinationUsing response: URLResponse, suggestedFilename: String,
        completionHandler: @escaping (URL?) -> Void
    ) {
        guard let controller else {
            completionHandler(nil)
            return
        }
        controller.decideDestination(
            download, response: response, suggestedFilename: suggestedFilename, completion: completionHandler)
    }

    func downloadDidFinish(_ download: WKDownload) {
        controller?.downloadDidFinish(download)
    }

    func download(_ download: WKDownload, didFailWithError error: Error, resumeData: Data?) {
        controller?.downloadDidFail(download, error: error, resumeData: resumeData)
    }
}
