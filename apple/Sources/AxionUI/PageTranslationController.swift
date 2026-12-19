import AxionKit
import Foundation
import Observation
import Translation

/// How the system's Translation framework stands for a language pair.
public enum TranslationAvailability: Equatable, Sendable {
    /// Its language data is on the device: translating starts at once.
    case installed
    /// The system can translate it after the language data is downloaded (it asks the person).
    case downloadable
    /// The system cannot translate this pair.
    case unsupported
}

/// Asks the system whether a pair can be translated (a protocol so tests need no framework).
public protocol TranslationLanguageChecking: Sendable {
    func status(from source: String?, to target: String) async -> TranslationAvailability
}

/// `LanguageAvailability` of the Translation framework.
public struct SystemTranslationChecker: TranslationLanguageChecking {
    public init() {}

    public func status(from source: String?, to target: String) async -> TranslationAvailability {
        let pair = TranslationPair(source: source, target: target)
        // A page of unknown language: the system finds it out (and asks when it cannot).
        guard let from = pair.sourceLanguage else { return .downloadable }
        let status = await LanguageAvailability().status(from: from, to: pair.targetLanguage)
        switch status {
        case .installed: return .installed
        case .supported: return .downloadable
        case .unsupported: return .unsupported
        @unknown default: return .unsupported
        }
    }
}

/// The per-site "always translate" choice (the profile's site table, key `translate_auto`).
public protocol TranslationSiteStore: AnyObject {
    func autoPair(host: String) -> (from: String, to: String)?
    /// Remembers `from>to` for the site; nil forgets it.
    func setAutoPair(host: String, from: String?, to: String?)
}

extension AxionProfile: TranslationSiteStore {
    public func autoPair(host: String) -> (from: String, to: String)? {
        translateAuto(host: host)
    }

    public func setAutoPair(host: String, from: String?, to: String?) {
        let value = from.flatMap { from in to.map { PageTranslationPolicy.pairValue(from: from, to: $0) } }
        try? setSiteValue(host: host, key: SiteSettingKey.translateAuto, value: value)
    }
}

/// What the controller needs to know about the window's selection.
public struct TranslationSelection: Equatable, Sendable {
    /// The shown tab when it shows a web page that can be translated.
    public var tab: UUID?
    /// That page's site key (`example.com`).
    public var site: String?

    public init(tab: UUID? = nil, site: String? = nil) {
        self.tab = tab
        self.site = site
    }
}

/// One batch of text the page script asked for, with the pair it goes by.
public struct TranslationBatchRequest: Equatable, Sendable {
    public var tab: UUID
    public var batch: UInt32
    public var texts: [String]
    public var pair: TranslationPair

    public init(tab: UUID, batch: UInt32, texts: [String], pair: TranslationPair) {
        self.tab = tab
        self.batch = batch
        self.texts = texts
        self.pair = pair
    }
}

/// The batches waiting for a translation session. The session's loop takes the batches of its
/// own pair; when only another pair's are left it ends so the window can open a session for
/// that pair.
@MainActor
public final class TranslationBatchQueue {
    public enum Next: Equatable {
        case request(TranslationBatchRequest)
        /// Nothing waits for this pair, but batches of another one do.
        case other(TranslationPair)
        /// The waiting task was cancelled.
        case cancelled
    }

    private var items: [TranslationBatchRequest] = []
    private var waiter: CheckedContinuation<Void, Never>?

    public init() {}

    public var isEmpty: Bool { items.isEmpty }
    public var count: Int { items.count }
    /// The pair of the oldest waiting batch.
    public var firstPair: TranslationPair? { items.first?.pair }

    public func push(_ request: TranslationBatchRequest) {
        items.append(request)
        wake()
    }

    /// Puts a batch back that was taken but not done (its session was cancelled).
    public func pushFront(_ request: TranslationBatchRequest) {
        items.insert(request, at: 0)
        wake()
    }

    /// Drops the batches of a tab (it went back to the original, or away).
    public func removeAll(tab: UUID) {
        items.removeAll { $0.tab == tab }
    }

    /// The next batch of `pair`; waits while the queue is empty.
    public func next(for pair: TranslationPair) async -> Next {
        while true {
            if Task.isCancelled { return .cancelled }
            if let index = items.firstIndex(where: { $0.pair == pair }) {
                return .request(items.remove(at: index))
            }
            if let first = items.first { return .other(first.pair) }
            await waitForChange()
        }
    }

    private func waitForChange() async {
        // A waiter of an older task must not stay behind (its continuation has to be resumed).
        wake()
        await withTaskCancellationHandler {
            await withCheckedContinuation { (continuation: CheckedContinuation<Void, Never>) in
                if Task.isCancelled {
                    continuation.resume()
                } else {
                    waiter = continuation
                }
            }
        } onCancel: {
            Task { @MainActor in self.wake() }
        }
    }

    private func wake() {
        let pending = waiter
        waiter = nil
        pending?.resume()
    }
}

/// Page translation of one browser window with the system's Translation framework (on this
/// device, free). The page script is the desktop's `page.js`: it finds the visible text in
/// batches, puts the translations back, translates what appears later and restores the original.
/// This controller offers a translation for a page in another language, hands each batch to the
/// framework's session and answers the script. The session itself lives in the view
/// (`translationTask`), which calls `run(_:)`.
///
/// Settings are the desktop's `translation.*` keys (`offer`, `target_language`, `never_sites`,
/// `known_languages`, `translate_changes`, the batch sizes); a site's "always translate" is the
/// profile's `translate_auto` value.
@MainActor
@Observable
public final class PageTranslationController {
    /// The name of the message handler the shim posts to.
    public static let handlerName = "axionTranslate"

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

    /// What each tab's translation is doing.
    public private(set) var states: [UUID: TranslationTabState] = [:]
    /// The session the window's `translationTask` runs (nil: none needed).
    public private(set) var configuration: TranslationSession.Configuration?

    @ObservationIgnored private let settingsStore: AxionSettings?
    @ObservationIgnored private let sites: (any TranslationSiteStore)?
    @ObservationIgnored private let checker: any TranslationLanguageChecking
    @ObservationIgnored private let selection: @MainActor () -> TranslationSelection
    @ObservationIgnored private let interfaceLanguage: @MainActor () -> String
    @ObservationIgnored private var hosts: [UUID: WeakTranslationHost] = [:]
    @ObservationIgnored private let queue = TranslationBatchQueue()
    @ObservationIgnored private var livePair: TranslationPair?
    @ObservationIgnored public private(set) var settings = TranslationSettings()
    /// Waits `seconds` (a test hands in one that returns at once).
    @ObservationIgnored private let sleep: @Sendable (TimeInterval) async -> Void
    /// The tabs whose "translated" bar is about to fade out.
    @ObservationIgnored private var hideTasks: [UUID: Task<Void, Never>] = [:]
    /// The codes the Translate Into menu offers (the schema's choices of `target_language`).
    @ObservationIgnored private lazy var targetCodes: [String] = {
        guard let entry = try? SettingsSchema.load().entry("translation.target_language") else { return [] }
        return entry.choices.compactMap { $0.value.stringValue }.filter { !$0.isEmpty }
    }()

    /// `settings`: the profile's `config.toml` (nil: no translation); `sites`: where "always
    /// translate" is remembered; `selection`: the shown tab and its site.
    public init(
        settings: AxionSettings?, sites: (any TranslationSiteStore)?,
        checker: any TranslationLanguageChecking = SystemTranslationChecker(),
        sleep: @escaping @Sendable (TimeInterval) async -> Void = { seconds in
            try? await Task.sleep(for: .seconds(seconds))
        },
        selection: @escaping @MainActor () -> TranslationSelection,
        interfaceLanguage: @escaping @MainActor () -> String
    ) {
        settingsStore = settings
        self.sites = sites
        self.checker = checker
        self.sleep = sleep
        self.selection = selection
        self.interfaceLanguage = interfaceLanguage
        refreshSettings()
    }

    // MARK: Tabs

    /// A tab's host was made: its script and messages. Before the first page loads.
    public func attach(_ host: any PageTranslationHost, tab id: UUID) {
        hosts[id] = WeakTranslationHost(host: host)
        host.translatePageScript = settingsStore?.translatePageScript()
        host.onTranslateMessage = { [weak self] message in
            self?.received(message, tab: id)
        }
    }

    /// A tab went away.
    public func forget(tab id: UUID) {
        hosts[id] = nil
        states[id] = nil
        hideTasks[id]?.cancel()
        hideTasks[id] = nil
        queue.removeAll(tab: id)
        updateConfiguration()
    }

    private func host(of id: UUID) -> (any PageTranslationHost)? {
        hosts[id]?.host
    }

    private func state(of id: UUID) -> TranslationTabState {
        states[id] ?? TranslationTabState()
    }

    private func set(_ next: TranslationTabState, for id: UUID) {
        if next == TranslationTabState() {
            if states[id] != nil { states[id] = nil }
        } else if states[id] != next {
            states[id] = next
        }
        updateHideTimer(for: id)
    }

    /// Starts the fade-out of the "translated" bar when a translation finished, stops it when
    /// the bar has other things to say. The bar stays when `bar_hide_seconds` is 0.
    private func updateHideTimer(for id: UUID) {
        guard let delay = state(of: id).barHideDelay(seconds: settings.barHideSeconds) else {
            hideTasks[id]?.cancel()
            hideTasks[id] = nil
            return
        }
        guard hideTasks[id] == nil else { return }
        let sleep = sleep
        hideTasks[id] = Task { [weak self] in
            await sleep(delay)
            guard !Task.isCancelled, let self else { return }
            self.hideTasks[id] = nil
            guard self.state(of: id).barHideDelay(seconds: self.settings.barHideSeconds) != nil else { return }
            self.set(self.state(of: id).hidingBar(), for: id)
        }
    }

    /// Reads `translation.*` again (Settings or the desktop may have changed the file).
    public func refreshSettings() {
        guard let settingsStore else { return }
        _ = try? settingsStore.reload()
        settings = TranslationSettings(values: settingsStore.values())
    }

    // MARK: The shown tab

    public var selectedState: TranslationTabState {
        selection().tab.map(state(of:)) ?? TranslationTabState()
    }

    /// The tab shows a page that Translate can act on.
    public var hasPage: Bool { selection().tab.flatMap(host(of:)) != nil && settingsStore != nil }

    /// Translate or Show Original can be used (the toolbar item, the menus).
    public var canToggle: Bool {
        guard hasPage else { return false }
        let state = selectedState
        if state.isTranslating { return true }
        // A page already in the target language has nothing to translate.
        return TranslationLanguages.code(of: state.pageLanguage) != targetCode()
    }

    /// The menu says Show Original.
    public var isTranslated: Bool { selectedState.isTranslating }

    /// The language pages are translated into (a code).
    public func targetCode() -> String {
        PageTranslationPolicy.target(setting: settings.targetLanguage, interfaceLanguage: interfaceLanguage())
    }

    /// The name of a language code in the interface language.
    public func languageName(_ code: String) -> String {
        TranslationLanguages.displayName(of: code, in: interfaceLanguage())
    }

    /// The site of the shown page is translated whenever its language matches.
    public var isAlwaysForSite: Bool {
        guard let site = selection().site, let pair = sites?.autoPair(host: site) else { return false }
        let language = TranslationLanguages.code(of: selectedState.pageLanguage)
        return pair.from == language || selectedState.pair?.source == pair.from
    }

    // MARK: Languages

    /// The page's language as a code; nil while unknown.
    public var pageLanguageCode: String? {
        TranslationLanguages.code(of: selectedState.pageLanguage)
    }

    /// The page is in a language "Always" and "Never translate <Language>" can be said for (it is
    /// known and is not the target).
    public var canChooseLanguage: Bool {
        hasPage && pageLanguageCode.map { $0 != targetCode() } == true
    }

    /// The name of the page's language, in the interface language.
    public var pageLanguageName: String? { pageLanguageCode.map(languageName) }

    /// Pages in the shown page's language are translated by themselves.
    public var isAlwaysForLanguage: Bool {
        guard let code = pageLanguageCode else { return false }
        return settings.alwaysLanguages.compactMap(TranslationLanguages.code(of:)).contains(code)
    }

    /// Pages in the shown page's language are never offered.
    public var isNeverForLanguage: Bool {
        guard let code = pageLanguageCode else { return false }
        return settings.knownLanguages.compactMap(TranslationLanguages.code(of:)).contains(code)
    }

    /// The languages the Translate Into menu lists (codes).
    public var targetChoices: [String] { targetCodes }

    /// "Always translate <Language>" (again: forgets it). Saying yes also takes the language off
    /// the never list, and translates the shown page.
    public func toggleAlwaysForLanguage() {
        guard let tab = selection().tab, let code = pageLanguageCode else { return }
        refreshSettings()
        let on = !isAlwaysForLanguage
        let always = PageTranslationPolicy.languages(settings.alwaysLanguages, toggling: code, on: on)
        let never = on
            ? PageTranslationPolicy.languages(settings.knownLanguages, toggling: code, on: false)
            : settings.knownLanguages
        guard writeLanguages(always: always, never: never) else { return }
        if on, !state(of: tab).isTranslating { begin(tab: tab) }
    }

    /// "Never translate <Language>" (again: forgets it): no offers and no automatic translation
    /// for the language; a shown translation goes back to the original.
    public func toggleNeverForLanguage() {
        guard let tab = selection().tab, let code = pageLanguageCode else { return }
        refreshSettings()
        let on = !isNeverForLanguage
        let never = PageTranslationPolicy.languages(settings.knownLanguages, toggling: code, on: on)
        let always = on
            ? PageTranslationPolicy.languages(settings.alwaysLanguages, toggling: code, on: false)
            : settings.alwaysLanguages
        guard writeLanguages(always: always, never: never) else { return }
        if on {
            if state(of: tab).isTranslating { showOriginal(tab: tab) }
            set(state(of: tab).closingBar(), for: tab)
        }
    }

    /// Translate pages into `code` from now on. A page translated into the old target goes back
    /// to its original (Translate again makes it the new one); an offer for the new target goes.
    public func setTarget(_ code: String) {
        guard let tab = selection().tab, let settingsStore, TranslationLanguages.code(of: code) == code else {
            return
        }
        do {
            try settingsStore.set("translation.target_language", .string(code))
            try settingsStore.save()
        } catch {
            return
        }
        settings.targetLanguage = code
        if state(of: tab).isTranslating {
            showOriginal(tab: tab)
        } else if state(of: tab).offeredSource == code {
            set(state(of: tab).closingBar(), for: tab)
        }
    }

    /// Saves both language lists; false when the file could not be written.
    private func writeLanguages(always: [String], never: [String]) -> Bool {
        guard let settingsStore else { return false }
        do {
            try settingsStore.set("translation.always_languages", .list(always.map { SchemaValue.string($0) }))
            try settingsStore.set("translation.known_languages", .list(never.map { SchemaValue.string($0) }))
            try settingsStore.save()
        } catch {
            return false
        }
        settings.alwaysLanguages = always
        settings.knownLanguages = never
        return true
    }

    // MARK: Actions

    /// Translate the shown page, or bring its original back.
    public func toggle() {
        guard let tab = selection().tab else { return }
        if state(of: tab).isTranslating {
            showOriginal(tab: tab)
        } else {
            begin(tab: tab)
        }
    }

    /// Show Original of the shown page.
    public func showOriginal() {
        guard let tab = selection().tab else { return }
        showOriginal(tab: tab)
    }

    /// The bar's Translate button, and Try Again.
    public func translate() {
        guard let tab = selection().tab else { return }
        begin(tab: tab)
    }

    /// "Not Now" and the bar's close button.
    public func closeBar() {
        guard let tab = selection().tab else { return }
        set(state(of: tab).closingBar(), for: tab)
    }

    /// "Never for this site": no offers there, and the page goes back to its original.
    public func neverForSite() {
        guard let tab = selection().tab, let site = selection().site else { return }
        refreshSettings()
        if let settingsStore, !PageTranslationPolicy.siteListed(settings.neverSites, host: site) {
            let next = settings.neverSites + [site]
            do {
                try settingsStore.set("translation.never_sites", .list(next.map { SchemaValue.string($0) }))
                try settingsStore.save()
                settings.neverSites = next
            } catch {
                // The offer still closes for this page; it is just not remembered.
            }
        }
        if state(of: tab).isTranslating { showOriginal(tab: tab) }
        set(state(of: tab).closingBar(), for: tab)
    }

    /// "Always translate on this site" (again: forgets it).
    public func toggleAlwaysForSite() {
        guard let tab = selection().tab, let site = selection().site, let sites else { return }
        if isAlwaysForSite {
            sites.setAutoPair(host: site, from: nil, to: nil)
            return
        }
        let current = state(of: tab)
        guard let source = current.pair?.source ?? TranslationLanguages.code(of: current.pageLanguage) else {
            return
        }
        sites.setAutoPair(host: site, from: source, to: targetCode())
        if !current.isTranslating { begin(tab: tab) }
    }

    // MARK: Starting

    private func begin(tab: UUID) {
        refreshSettings()
        guard host(of: tab) != nil else { return }
        let pair = TranslationPair(
            source: TranslationLanguages.code(of: state(of: tab).pageLanguage), target: targetCode())
        guard pair.source != pair.target else { return }
        let checker = checker
        Task { [weak self] in
            let status = await checker.status(from: pair.source, to: pair.target)
            guard let self else { return }
            guard !self.state(of: tab).isTranslating else { return }
            if status == .unsupported {
                self.set(self.state(of: tab).failing(.unsupported), for: tab)
            } else {
                self.start(tab: tab, pair: pair)
            }
        }
    }

    private func start(tab: UUID, pair: TranslationPair) {
        guard let host = host(of: tab), let settingsStore else { return }
        set(state(of: tab).beginning(pair), for: tab)
        host.runTranslateScript(settingsStore.translateStartScript(target: pair.target))
    }

    private func showOriginal(tab: UUID) {
        host(of: tab)?.runTranslateScript(TranslateScripts.stop)
        queue.removeAll(tab: tab)
        set(state(of: tab).applying(TranslateMessage(kind: .state, active: false)), for: tab)
        updateConfiguration()
    }

    // MARK: Messages of the page script

    func received(_ message: TranslateMessage, tab id: UUID) {
        switch message.kind {
        case .batch:
            enqueue(message, tab: id)
        case .lang:
            set(state(of: id).applying(message), for: id)
            languageReported(tab: id)
        case .navigated:
            queue.removeAll(tab: id)
            set(TranslationTabState(), for: id)
            updateConfiguration()
        case .state, .progress, .log:
            set(state(of: id).applying(message), for: id)
            if message.kind == .state, !message.active {
                queue.removeAll(tab: id)
                updateConfiguration()
            }
        }
    }

    private func enqueue(_ message: TranslateMessage, tab id: UUID) {
        let current = state(of: id)
        guard current.isTranslating, let pair = current.pair else {
            // The translation was stopped meanwhile: the page waits for no answer then.
            return
        }
        queue.push(TranslationBatchRequest(tab: id, batch: message.id, texts: message.texts, pair: pair))
        if configuration == nil { openSession(for: pair) }
    }

    /// The page's language is known: translates by itself when the site is set to (and the
    /// language data is on the device), else offers.
    private func languageReported(tab id: UUID) {
        refreshSettings()
        guard let host = host(of: id), settingsStore != nil else { return }
        let current = state(of: id)
        guard current.phase == .idle, !current.offerClosed else { return }
        let site = host.state.url.flatMap { SiteHost.key(of: $0.absoluteString) }
        let target = targetCode()
        let source = TranslationLanguages.code(of: current.pageLanguage)
        let input = PageTranslationPolicy.Input(
            pageLanguage: current.pageLanguage, host: site, target: target, settings: settings)
        let sitePair = site.flatMap { sites?.autoPair(host: $0) }
        let automatic = PageTranslationPolicy.automaticPair(input, sitePair: sitePair)
        let checker = checker
        Task { [weak self] in
            if let automatic, let source, automatic.from == source {
                let status = await checker.status(from: source, to: target)
                if status == .installed {
                    self?.startAutomatically(tab: id, pair: TranslationPair(source: source, target: target))
                    return
                }
            }
            guard let offered = PageTranslationPolicy.offeredSource(input) else { return }
            let status = await checker.status(from: offered, to: target)
            guard status != .unsupported else { return }
            guard let self else { return }
            self.set(self.state(of: id).offering(offered), for: id)
        }
    }

    private func startAutomatically(tab id: UUID, pair: TranslationPair) {
        guard state(of: id).phase == .idle else { return }
        start(tab: id, pair: pair)
    }

    // MARK: The session

    private func openSession(for pair: TranslationPair) {
        livePair = pair
        configuration = TranslationSession.Configuration(
            source: pair.sourceLanguage, target: pair.targetLanguage)
    }

    /// The session is needed while a tab translates or batches wait; else it is released.
    private func updateConfiguration() {
        let working = states.values.contains { $0.isTranslating }
        if !working && queue.isEmpty {
            configuration = nil
            livePair = nil
        }
    }

    /// Runs inside the window's `translationTask`: takes the batches of the session's pair, has
    /// the framework translate them and answers the page script. Ends when the session is
    /// cancelled (the configuration changed) or only another pair's batches are left.
    public func run(_ session: TranslationSession) async {
        guard let pair = livePair else { return }
        if pair.source != nil {
            do {
                // Asks to download the language data before the first text (a refusal ends here).
                try await session.prepareTranslation()
            } catch {
                if Task.isCancelled { return }
                fail(pair: pair, reason: .unavailable)
                return
            }
        }
        while true {
            switch await queue.next(for: pair) {
            case .cancelled:
                return
            case .other(let next):
                openSession(for: next)
                return
            case .request(let request):
                if Task.isCancelled {
                    queue.pushFront(request)
                    return
                }
                await translate(request, with: session)
            }
        }
    }

    private func translate(_ request: TranslationBatchRequest, with session: TranslationSession) async {
        guard state(of: request.tab).isTranslating else { return }
        let requests = request.texts.enumerated().map { index, text in
            TranslationSession.Request(sourceText: text, clientIdentifier: TranslationBatch.identifier(at: index))
        }
        do {
            let responses = try await session.translations(from: requests)
            guard state(of: request.tab).isTranslating, let host = host(of: request.tab) else { return }
            let answers: [(id: String, text: String)] = responses.map {
                (id: $0.clientIdentifier ?? "", text: $0.targetText)
            }
            let texts = TranslationBatch.assemble(sources: request.texts, answers: answers)
            host.runTranslateScript(TranslateScripts.apply(id: request.batch, texts: texts))
            set(state(of: request.tab).batchSucceeded(), for: request.tab)
        } catch {
            if Task.isCancelled {
                queue.pushFront(request)
                return
            }
            batchFailed(request, reason: .failed)
        }
    }

    private func batchFailed(_ request: TranslationBatchRequest, reason: TranslationFailure) {
        host(of: request.tab)?.runTranslateScript(TranslateScripts.fail(id: request.batch))
        let next = state(of: request.tab).batchFailed(reason)
        set(next, for: request.tab)
        // Nothing could be translated: the page goes back to its original.
        if case .failed = next.phase {
            host(of: request.tab)?.runTranslateScript(TranslateScripts.stop)
            queue.removeAll(tab: request.tab)
            updateConfiguration()
        }
    }

    /// Every tab translating with `pair` failed (the language data was refused, or the pair is
    /// not available).
    private func fail(pair: TranslationPair, reason: TranslationFailure) {
        for (tab, state) in states where state.isTranslating && state.pair == pair {
            host(of: tab)?.runTranslateScript(TranslateScripts.stop)
            queue.removeAll(tab: tab)
            set(state.failing(reason), for: tab)
        }
        configuration = nil
        livePair = nil
        // Batches of another pair may still wait.
        if let next = queue.firstPair { openSession(for: next) }
    }
}

/// A tab's host without keeping it alive.
private struct WeakTranslationHost {
    weak var host: (any PageTranslationHost)?
}
