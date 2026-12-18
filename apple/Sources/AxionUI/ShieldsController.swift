import AxionKit
import Foundation
import Observation
import WebKit

/// Shields of the app's profile: downloads the filter lists (URLSession), has the core convert
/// them to content blocker rule lists, compiles those with `WKContentRuleListStore` (a list WebKit
/// has under its content-hash name is not compiled again), and gives every page host the lists of
/// its site's level. One per profile and process, shared by the windows.
///
/// Everything slow runs off the main thread (download, conversion, reading the JSON); WebKit
/// compiles on its own queue. Until the first lists exist (the very first start, offline) pages
/// load without blocking; the hosts are told when lists arrive.
@MainActor
@Observable
public final class ShieldsController {
    public enum Phase: Equatable, Sendable {
        /// Not started, or no profile.
        case idle
        /// Downloading and converting the lists.
        case updating
        /// Lists are attached.
        case ready
        /// The last update did not work (the lists of an earlier one stay in use).
        case failed(String)
    }

    /// The core (nil without a profile: no Shields).
    @ObservationIgnored public let engine: AxionShields?
    public private(set) var settings = ShieldsSettings()
    public private(set) var phase: Phase = .idle
    /// The lifetime numbers (the start page's privacy summary).
    public private(set) var totals = ShieldsCounters()
    /// Bumped whenever the attached lists or settings changed (views and hosts react).
    public private(set) var generation = 0

    @ObservationIgnored private var ruleSets: [ShieldsRuleSet] = []
    @ObservationIgnored private var compiled: [String: WKContentRuleList] = [:]
    @ObservationIgnored private var hosts = NSHashTable<AnyObject>.weakObjects()
    @ObservationIgnored private var task: Task<Void, Never>?
    @ObservationIgnored private var started = false

    private static var shared: [String: ShieldsController] = [:]

    /// The controller of `profile` (one per profile directory); nil `profile` gives one without
    /// Shields.
    public static func controller(for profile: AxionProfile?) -> ShieldsController {
        guard let profile else { return ShieldsController(profile: nil) }
        let key = profile.profileDirectory.path
        if let existing = shared[key] { return existing }
        let made = ShieldsController(profile: profile)
        shared[key] = made
        return made
    }

    public init(profile: AxionProfile?) {
        engine = profile.map { AxionShields(profile: $0) }
        if let engine {
            settings = engine.settings()
            totals = (try? engine.totals()) ?? ShieldsCounters()
        }
    }

    /// Whether this profile has Shields.
    public var isAvailable: Bool { engine != nil }

    /// What the start page's privacy card shows: nil without Shields (the card stays hidden).
    public var summary: PrivacySummary? {
        guard engine != nil else { return nil }
        return PrivacySummary(
            trackersBlocked: Int(clamping: totals.blocked), bytesSaved: Int64(clamping: totals.bytesSaved),
            secondsSaved: totals.secondsSaved)
    }

    // MARK: Hosts

    /// Page hosts register to be told when the lists or settings changed.
    func register(_ host: WebKitPageHost) {
        hosts.add(host)
    }

    private func notifyHosts() {
        generation += 1
        for case let host as WebKitPageHost in hosts.allObjects {
            host.applyShields()
        }
    }

    // MARK: Lists

    /// Starts Shields: attaches the lists WebKit has already (fast), then updates them in the
    /// background. Safe to call again.
    public func start() {
        guard let engine, !started else { return }
        started = true
        task = Task { [weak self] in
            await self?.update(engine: engine, force: false)
        }
    }

    /// Settings were saved (Shields keys, `home.show_stats`): reads them, and rebuilds the lists
    /// when the filter lists or the list-related options changed.
    public func settingsChanged() {
        guard let engine else { return }
        let before = settings
        try? engine.reloadConfig()
        settings = engine.settings()
        guard settings != before else { return }
        if settings.lists != before.lists || settings.blockThirdPartyCookies != before.blockThirdPartyCookies
            || settings.updateIntervalHours != before.updateIntervalHours
        {
            task?.cancel()
            task = Task { [weak self] in await self?.update(engine: engine, force: false) }
        } else {
            notifyHosts()
        }
    }

    /// Downloads the lists again now.
    public func updateNow() {
        guard let engine else { return }
        task?.cancel()
        task = Task { [weak self] in await self?.update(engine: engine, force: true) }
    }

    private func update(engine: AxionShields, force: Bool) async {
        phase = .updating
        // Downloading and converting: off the main thread.
        let result = await Task.detached(priority: .utility) { () -> Result<[ShieldsRuleSet], Error> in
            for item in engine.listsToDownload(force: force) {
                // A list that fails keeps its cached copy (or is missing: the others work).
                try? await Self.download(item)
            }
            return Result { try engine.prepare() }
        }.value
        guard !Task.isCancelled else { return }
        switch result {
        case .failure(let error):
            phase = .failed(String(describing: error))
            return
        case .success(let sets):
            ruleSets = sets
        }
        await compileNeeded()
        phase = .ready
        notifyHosts()
    }

    /// Fetches one list into its cache file (atomically; an HTTP error or an empty body is not
    /// written over a good copy).
    nonisolated private static func download(_ item: ShieldsListDownload) async throws {
        var request = URLRequest(url: item.url, timeoutInterval: 45)
        request.setValue("text/plain", forHTTPHeaderField: "Accept")
        let (data, response) = try await URLSession.shared.data(for: request)
        guard let http = response as? HTTPURLResponse, http.statusCode == 200, !data.isEmpty else { return }
        try FileManager.default.createDirectory(
            at: item.fileURL.deletingLastPathComponent(), withIntermediateDirectories: true)
        try data.write(to: item.fileURL, options: .atomic)
    }

    /// Compiles the rule lists the default level and the sites' levels need (the first-party
    /// counterparts only when something is Aggressive), the always-on mixed content list, and
    /// removes WebKit's older Axion lists.
    private func compileNeeded() async {
        guard let engine, let store = Self.store else { return }
        let siteLevels = engine.siteLevels().map(\.level)
        let wantFirstParty = ShieldsAttachment.needsFirstParty(
            defaultLevel: settings.defaultLevel, siteLevels: siteLevels)
        var wanted = ShieldsAttachment.ruleSets(for: .standard, settings: settings, from: ruleSets)
        wanted += ShieldsAttachment.alwaysOn(from: ruleSets)
        if wantFirstParty {
            wanted += ruleSets.filter { $0.family == .networkFirstParty }
        }
        compiled = compiled.filter { id, _ in wanted.contains { $0.identifier == id } }
        for set in wanted where compiled[set.identifier] == nil {
            await compile(set, in: store)
        }
        // Lists of earlier builds of the filter lists are not needed any more.
        let current = Set(ruleSets.map(\.identifier))
        for id in await Self.availableIdentifiers(in: store) where id.hasPrefix("axion-") && !current.contains(id) {
            await Self.remove(id, in: store)
        }
    }

    /// Compiles one rule set (or finds it by its content-hash name) into `compiled`. A list WebKit
    /// refuses (too big, an unsupported rule) is skipped: its rules are not applied, the others are.
    private func compile(_ set: ShieldsRuleSet, in store: WKContentRuleListStore) async {
        if let found = await Self.lookUp(set.identifier, in: store) {
            compiled[set.identifier] = found
            return
        }
        // Reading and decoding a big file: off the main thread.
        let json = await Task.detached(priority: .utility) {
            try? String(contentsOf: set.fileURL, encoding: .utf8)
        }.value
        guard let json else { return }
        compiled[set.identifier] = await Self.compile(set.identifier, json: json, in: store)
    }

    // The store's completion-handler APIs, wrapped once (the async variants are not used).

    private static func lookUp(_ identifier: String, in store: WKContentRuleListStore) async -> WKContentRuleList? {
        await withCheckedContinuation { (continuation: CheckedContinuation<WKContentRuleList?, Never>) in
            store.lookUpContentRuleList(forIdentifier: identifier) { list, _ in
                continuation.resume(returning: list)
            }
        }
    }

    private static func compile(
        _ identifier: String, json: String, in store: WKContentRuleListStore
    ) async -> WKContentRuleList? {
        await withCheckedContinuation { (continuation: CheckedContinuation<WKContentRuleList?, Never>) in
            store.compileContentRuleList(forIdentifier: identifier, encodedContentRuleList: json) { list, _ in
                continuation.resume(returning: list)
            }
        }
    }

    private static func availableIdentifiers(in store: WKContentRuleListStore) async -> [String] {
        await withCheckedContinuation { (continuation: CheckedContinuation<[String], Never>) in
            store.getAvailableContentRuleListIdentifiers { identifiers in
                continuation.resume(returning: identifiers ?? [])
            }
        }
    }

    private static func remove(_ identifier: String, in store: WKContentRuleListStore) async {
        await withCheckedContinuation { (continuation: CheckedContinuation<Void, Never>) in
            store.removeContentRuleList(forIdentifier: identifier) { _ in
                continuation.resume()
            }
        }
    }

    private static var store: WKContentRuleListStore? {
        let store: WKContentRuleListStore? = WKContentRuleListStore.default()
        return store
    }

    /// The compiled lists of a level (those compiled so far), and the always-on ones.
    func ruleLists(for level: ShieldLevel) -> [WKContentRuleList] {
        (ShieldsAttachment.ruleSets(for: level, settings: settings, from: ruleSets)
            + ShieldsAttachment.alwaysOn(from: ruleSets))
            .compactMap { compiled[$0.identifier] }
    }

    /// Makes sure the lists of `level` are compiled (a site was switched to Aggressive after the
    /// start compiled Standard only).
    func ensureCompiled(for level: ShieldLevel) {
        guard level == .aggressive, ruleSets.contains(where: { $0.family == .networkFirstParty }),
            ruleLists(for: .aggressive).count
                < ShieldsAttachment.ruleSets(for: .aggressive, settings: settings, from: ruleSets).count
                + ShieldsAttachment.alwaysOn(from: ruleSets).count
        else { return }
        task = Task { [weak self] in
            guard let self else { return }
            await self.compileFirstParty()
            self.notifyHosts()
        }
    }

    private func compileFirstParty() async {
        guard let store = Self.store else { return }
        for set in ruleSets where set.family == .networkFirstParty && compiled[set.identifier] == nil {
            await compile(set, in: store)
        }
    }

    // MARK: Levels and counters

    /// The level on a page's site.
    public func level(for url: URL?) -> ShieldLevel {
        guard let engine, let url else { return settings.defaultLevel }
        return engine.level(for: url)
    }

    /// The site's own level (nil: it follows the default).
    public func ownLevel(for url: URL?) -> ShieldLevel? {
        guard let engine, let url else { return nil }
        return engine.ownLevel(for: url)
    }

    /// Sets a site's level and tells the hosts (their tabs reload to apply it).
    public func setLevel(_ level: ShieldLevel?, for url: URL) {
        guard let engine else { return }
        try? engine.setLevel(level, for: url)
        generation += 1
        ensureCompiled(for: level ?? settings.defaultLevel)
        notifyHosts()
    }

    /// Counts blocked requests into the lifetime numbers.
    public func record(_ count: Int) {
        guard let engine, count > 0, let updated = try? engine.recordBlocked(count) else { return }
        totals = updated
    }

    /// `record(_:)` for the pages: the database write runs off the main thread (it used to run
    /// on it for every blocked request). The numbers only grow, so a slower earlier write that
    /// finishes last does not take them back.
    public func recordInBackground(_ count: Int) {
        guard let engine, count > 0 else { return }
        Task.detached(priority: .utility) { [weak self] in
            guard let updated = try? engine.recordBlocked(count) else { return }
            await self?.recorded(updated)
        }
    }

    private func recorded(_ updated: ShieldsCounters) {
        guard updated.blocked > totals.blocked else { return }
        totals = updated
    }

    /// Reads the lifetime numbers again (another window of the profile may have counted).
    public func refreshTotals() {
        if let engine, let fresh = try? engine.totals(), fresh != totals { totals = fresh }
    }
}
