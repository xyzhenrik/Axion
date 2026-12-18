import AxionKit
import Foundation

/// Session restore for the Apple apps: reads the saved session at launch (the core's tables,
/// the same the desktop browser restores), hands its windows to the browser windows, and saves
/// every window's tabs a moment after they change (`saveDelay`) and when the app goes to the
/// background or quits (`saveNow`). One per process; every window's `BrowserModel` registers.
///
/// The core's write guard holds: until `load` has read the session, nothing is written (the
/// core puts the tabs into a recovery file instead), so a failed read never ends with the
/// launch's single tab over the saved ones.
///
/// Windows: on iPadOS each saved window comes back as a window of its own (each new scene claims
/// the next saved window; the ones the system did not bring back are opened by the first
/// window). The macOS app has one browser window and the iPhone one scene, so there the other
/// saved windows' tabs and groups come back in the first window (as on the desktop with
/// `window.restore_windows` off).
@MainActor
public final class SessionKeeper {
    /// How long after a change the session is saved (changes in between are saved together).
    public static let saveDelay: Duration = .seconds(1)

    public let profile: AxionProfile?
    /// WebKit's per-tab state (exact back/forward list and scroll).
    public let archive: TabStateArchive?
    private let logLine: (String) -> Void
    /// Saved windows not given to a browser window yet, first one first, with the tab ids of the
    /// last launch.
    private var pending: [(window: SessionWindowState, ids: [UUID?])] = []
    private var browsers: [WeakBrowserModel] = []
    private var saveTask: Task<Void, Never>?
    /// What was written last (an unchanged session is not written again).
    private var lastSaved: [SessionWindowState]?
    /// The saved session's windows (0 when nothing was restored).
    public private(set) var restoredWindowCount = 0
    /// Every saved window comes back as a window of its own (`window.restore_windows`).
    public private(set) var restoresWindows = true
    /// Why the session could not be read (nil: it was, or there is no profile).
    public private(set) var loadError: String?

    public init(profile: AxionProfile?, archive: TabStateArchive?, log: @escaping (String) -> Void = { _ in }) {
        self.profile = profile
        self.archive = archive
        self.logLine = log
    }

    /// The keeper of `profile` with its archive in the user's caches.
    public static func standard(profile: AxionProfile?, log: @escaping (String) -> Void = { _ in }) -> SessionKeeper {
        let archive = profile.flatMap { TabStateArchive.inCaches(profileDirectory: $0.profileDirectory) }
        return SessionKeeper(profile: profile, archive: archive, log: log)
    }

    /// Reads the saved session; with `restore` (the profile's startup plan, `tabs.restore_session`,
    /// and no `fresh` launch option) its windows wait for `claimWindow`. Always reads, so saving
    /// can start: without `restore` the first save replaces the old session, as on the desktop.
    public func load(restore: Bool) {
        guard let profile else { return }
        restoresWindows = profile.restoresWindows
        do {
            let windows = try profile.loadSession()
            let tabs = windows.reduce(0) { $0 + $1.tabs.count }
            guard restore, tabs > 0 else {
                logLine("session: \(windows.count) saved windows, \(tabs) tabs, not restored")
                return
            }
            let manifest = archive?.manifest() ?? []
            pending = windows.enumerated().map { index, window in
                let ids = TabStateArchive.ids(for: window, in: index < manifest.count ? manifest[index] : [])
                return (window: window, ids: ids)
            }
            restoredWindowCount = windows.count
            logLine("session: \(windows.count) saved windows, \(tabs) tabs to restore")
        } catch {
            loadError = error.localizedDescription
            logLine("session: could not be read, saving paused: \(error.localizedDescription)")
        }
    }

    /// Whether saved windows are waiting for a browser window.
    public var hasPendingWindows: Bool { !pending.isEmpty }

    /// Gives `model` the next saved window (with `mergingRest`, every one left: one window for
    /// all). `replacing`: the restored tabs replace the window's (at launch); else they are
    /// added to it. Returns whether it restored tabs.
    @discardableResult
    public func restore(into model: BrowserModel, mergingRest: Bool, replacing: Bool = true) -> Bool {
        guard !pending.isEmpty else { return false }
        let taken = mergingRest || !restoresWindows ? pending : [pending[0]]
        pending.removeFirst(taken.count)
        // Before the restore: the shown tab loads during it, from its archived state.
        model.tabStates = archive
        model.restoreSession(taken.map { $0.window }, tabIDs: taken.map { $0.ids }, replacing: replacing)
        let count = taken.reduce(0) { $0 + $1.window.tabs.count }
        logLine("session: restored \(taken.count) saved windows (\(count) tabs) into a window, \(pending.count) left")
        return model.restoredSession
    }

    /// Saves `model`'s tabs with the others' from now on.
    public func register(_ model: BrowserModel) {
        browsers.removeAll { $0.model == nil || $0.model === model }
        browsers.append(WeakBrowserModel(model: model))
        model.tabStates = archive
        model.errorMessage = model.errorMessage ?? loadError
        model.onSessionChange = { [weak self] in
            self?.scheduleSave()
        }
        scheduleSave()
    }

    /// A window closed for good: its tabs leave the session.
    public func unregister(_ model: BrowserModel) {
        browsers.removeAll { $0.model == nil || $0.model === model }
        model.onSessionChange = nil
        scheduleSave()
    }

    /// Saves `saveDelay` after the first change since the last save.
    public func scheduleSave() {
        guard saveTask == nil else { return }
        saveTask = Task { [weak self] in
            try? await Task.sleep(for: Self.saveDelay)
            guard !Task.isCancelled else { return }
            self?.saveNow()
        }
    }

    /// Saves every registered window's tabs now (backgrounding, quitting, the delayed save).
    public func saveNow() {
        saveTask?.cancel()
        saveTask = nil
        guard let profile else { return }
        let models = browsers.compactMap(\.model)
        // No window is left (the scenes went away): what is saved stays.
        guard !models.isEmpty else { return }
        var windows: [SessionWindowState] = []
        var manifest: [[TabStateArchive.Entry]] = []
        var kept = Set<UUID>()
        for model in models {
            let snapshot = model.sessionSnapshot()
            for (id, data) in model.archivedTabStates() { archive?.write(data, for: id) }
            // A window with only private tabs saves nothing.
            guard !snapshot.window.tabs.isEmpty else { continue }
            windows.append(snapshot.window)
            manifest.append(zip(snapshot.tabIDs, snapshot.window.tabs).map { TabStateArchive.Entry(id: $0, url: $1.url) })
            kept.formUnion(snapshot.tabIDs)
        }
        // Saved windows no window has taken yet stay in the session.
        for waiting in pending {
            windows.append(waiting.window)
            let ids = waiting.window.tabs.indices.map { index in
                (index < waiting.ids.count ? waiting.ids[index] : nil) ?? UUID()
            }
            manifest.append(zip(ids, waiting.window.tabs).map { TabStateArchive.Entry(id: $0, url: $1.url) })
            kept.formUnion(ids)
        }
        // The start page links of the tabs (a tab still waiting in a saved window keeps its own).
        var marks: [UUID: HomeMark] = [:]
        for model in models { marks.merge(model.homeMarks()) { current, _ in current } }
        for waiting in pending {
            for case let id? in waiting.ids {
                if let mark = archive?.homeMark(of: id) { marks[id] = mark }
            }
        }
        if windows == lastSaved {
            // Only a tab's start page state changed (the core's tables do not hold it).
            archive?.writeHomeMarks(marks)
            return
        }
        do {
            if try profile.saveSession(windows) {
                lastSaved = windows
                archive?.writeManifest(manifest)
                archive?.writeHomeMarks(marks)
                archive?.prune(keeping: kept)
                logLine("session saved: \(windows.count) windows, \(kept.count) tabs")
            } else {
                logLine("session not saved (it was never read in this launch); written to a recovery file")
            }
        } catch {
            logLine("session save failed: \(error.localizedDescription)")
        }
    }
}

@MainActor
private struct WeakBrowserModel {
    weak var model: BrowserModel?
}
