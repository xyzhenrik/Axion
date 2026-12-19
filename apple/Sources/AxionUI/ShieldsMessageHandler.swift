import AxionKit
import Foundation
import WebKit

/// Everything Shields does for one web view beyond the content blocker lists, kept out of
/// `WebKitPageHost`: the page scripts and their message handlers, the page's counter, the address
/// cleaning of top-level navigations (debounce, tracking parameters, HTTPS-first).
///
/// Scripts (see `ShieldsRequestScript`, `ShieldsStatsScript`, `ShieldsCosmeticScript`,
/// `ShieldsScripts.reporter`) are rebuilt for every new document the tab is about to load
/// (`prepare(for:)`, the host reinstalls its user scripts when it says so): they carry the
/// page's random token and, for the main frame, the scriptlets of its address (so those run at
/// document start; frames that load later ask over `axionShieldsFrame` and get theirs a moment
/// after the document started).
///
/// Messages: `axionShields` (isolated world: failed loads, stats), `axionShieldsFrame` (isolated
/// world, with reply: cosmetic resources and generic selectors), `axionShieldsRequest` (page
/// world, with reply, token required: may this request go out?).
@MainActor
final class ShieldsPageSession {
    typealias Reply = (Any?, String?) -> Void

    private struct Plan: Equatable {
        var level: ShieldLevel
        /// The host the prepared scriptlets are for (main frame, run at document start).
        var scriptletHost: String?
        var scriptletSource: String?
    }

    private weak var webView: WKWebView?
    private let shields: ShieldsController
    private let engine: AxionShields
    /// The isolated world of the reporter, stats and cosmetic scripts.
    private let world = WKContentWorld.world(name: "axion-shields")
    private var tokens = ShieldsTokenRing()
    private var plan: Plan
    private var frameFilter: ShieldsFrameFilter
    private var tracker = HttpsUpgradeTracker()
    private var fallbackTask: Task<Void, Never>?

    /// What the current page has had blocked.
    private(set) var counter: ShieldsPageCounter
    /// Blocked requests counted but not yet added to the lifetime numbers (`recordCounted()`,
    /// called with the host's throttled publishing, so the database is written a few times a
    /// second at most instead of once per request).
    private var unrecorded = 0
    /// The counter changed (the host publishes its state).
    var onChange: (() -> Void)?

    init?(shields: ShieldsController, webView: WKWebView, contentController: WKUserContentController) {
        guard let engine = shields.engine else { return nil }
        self.shields = shields
        self.engine = engine
        self.webView = webView
        plan = Plan(level: shields.settings.defaultLevel)
        counter = ShieldsPageCounter(maxHosts: shields.settings.pageListMax)
        frameFilter = ShieldsFrameFilter(pageURL: "") { [engine] in engine.registrableDomain($0) }
        tokens.rotate()
        // The controller keeps its handlers strongly: they hold the session weakly.
        contentController.add(
            ShieldsMessageProxy { [weak self] message in self?.handleReport(message) },
            contentWorld: world, name: ShieldsStatsScript.handler)
        contentController.addScriptMessageHandler(
            ShieldsReplyProxy { [weak self] message, reply in
                guard let self else { return reply(nil, "gone") }
                self.handleFrame(message, reply: reply)
            }, contentWorld: world, name: ShieldsCosmeticScript.handler)
        contentController.addScriptMessageHandler(
            ShieldsReplyProxy { [weak self] message, reply in
                guard let self else { return reply(false, nil) }
                self.handleRequest(message, reply: reply)
            }, contentWorld: .page, name: ShieldsRequestScript.handler)
    }

    // MARK: Scripts

    /// The Shields user scripts for documents loaded from now on (none while Shields is off for the
    /// site the tab is going to).
    func userScripts() -> [WKUserScript] {
        guard plan.level != .off else { return [] }
        func script(_ source: String, in world: WKContentWorld, mainFrameOnly: Bool = false) -> WKUserScript {
            WKUserScript(
                source: source, injectionTime: .atDocumentStart, forMainFrameOnly: mainFrameOnly, in: world)
        }
        var scripts = [
            script(ShieldsScripts.reporter(), in: world),
            script(ShieldsStatsScript.source(), in: world),
            script(ShieldsCosmeticScript.source(), in: world),
        ]
        if let token = tokens.current {
            scripts.append(
                script(
                    ShieldsRequestScript.source(token: token, checkFirstParty: plan.level == .aggressive),
                    in: .page))
        }
        if let host = plan.scriptletHost, let source = plan.scriptletSource {
            scripts.append(
                script(
                    "(function(){if(location.hostname!==\(ShieldsJS.literal(host))){return;}\n\(source)\n})();",
                    in: .page, mainFrameOnly: true))
        }
        return scripts
    }

    /// The tab is about to load `url` in its main frame (or its site's level changed: pass the
    /// current address): updates the token, the level and the prepared scriptlets. True when the
    /// scripts have to be installed again.
    @discardableResult
    func prepare(for url: URL) -> Bool {
        var changed = false
        if ShieldsURLRules.isNewDocument(from: webView?.url, to: url) {
            tokens.rotate()
            changed = true
        }
        var next = Plan(level: shields.level(for: url))
        let web = url.scheme == "http" || url.scheme == "https"
        if next.level != .off, web, let host = url.host,
            let found = engine.frameResources(frameURL: url.absoluteString, pageURL: url),
            !found.injectedScript.isEmpty
        {
            next.scriptletHost = host.lowercased()
            next.scriptletSource = found.injectedScript
        }
        if next != plan {
            plan = next
            changed = true
        }
        return changed
    }

    // MARK: Page lifecycle

    /// A new document was committed in the main frame.
    func didCommit() {
        counter = ShieldsPageCounter(maxHosts: shields.settings.pageListMax)
        frameFilter.reset(pageURL: webView?.url?.absoluteString ?? "")
        if webView?.url?.scheme == "https" {
            tracker.committed()
            fallbackTask?.cancel()
        }
    }

    /// A provisional navigation failed: an upgrade to `https://` that failed falls back to `http://`.
    /// True when the failure was an upgrade that is retried over `http://` (no error page then).
    func didFailProvisional(_ error: Error) -> Bool {
        guard tracker.pending != nil, shields.settings.httpsMode == .first,
            HttpsUpgradeTracker.isUpgradeFailure(error)
        else { return false }
        return fallBackToHTTP()
    }

    @discardableResult
    private func fallBackToHTTP() -> Bool {
        fallbackTask?.cancel()
        let minutes = shields.settings.httpsFallbackMinutes
        guard let original = tracker.fallBack(minutes: minutes) else { return false }
        webView?.load(URLRequest(url: original))
        return true
    }

    // MARK: Address cleaning

    /// The request to load instead of the main-frame navigation `action` to `url`, or nil to let it
    /// go: a tracking redirector's target (debounce, only when the site changes), the address
    /// without tracking parameters, then `https://` for `http://` (HTTPS-first). The request keeps
    /// the click's Referer. Loading it goes through the policy again; it has nothing left to clean.
    func rewrite(_ action: WKNavigationAction, to url: URL) -> URLRequest? {
        let settings = shields.settings
        tracker.navigated(to: url)
        var target = url
        if action.request.httpMethod == "GET" {
            if settings.debounceRedirects, let next = engine.debounced(target, from: webView?.url) {
                target = next
            }
            if settings.stripTrackingParameters, let next = engine.strippedTracking(target) {
                target = next
            }
        }
        if target.scheme == "http", settings.httpsMode != .off, action.request.httpMethod == "GET",
            !tracker.allowsPlainHTTP(target), let upgraded = engine.httpsUpgrade(target)
        {
            tracker.begin(original: target, upgraded: upgraded)
            startFallbackTimer(seconds: settings.httpsFallbackSeconds)
            target = upgraded
        }
        guard target != url else { return nil }
        let referrer = action.navigationType == .linkActivated ? webView?.url : nil
        return ShieldsRequestRewrite.request(from: action.request, to: target, fallbackReferrer: referrer)
    }

    private func startFallbackTimer(seconds: Int) {
        fallbackTask?.cancel()
        guard shields.settings.httpsMode == .first else { return }
        fallbackTask = Task { [weak self] in
            try? await Task.sleep(nanoseconds: UInt64(max(1, seconds)) * 1_000_000_000)
            guard !Task.isCancelled else { return }
            self?.fallBackToHTTP()
        }
    }

    // MARK: Messages

    private func count(_ blocked: [ShieldsBlockedRequest]) {
        let added = counter.add(blocked)
        guard added > 0 else { return }
        unrecorded += added
        onChange?()
    }

    /// Adds what was counted since the last call to the lifetime numbers (off the main thread).
    func recordCounted() {
        guard unrecorded > 0 else { return }
        shields.recordInBackground(unrecorded)
        unrecorded = 0
    }

    /// The address of the frame a message came from (WebKit's knowledge first: the page's own
    /// claim only when WebKit has no address).
    private func frameAddress(_ message: WKScriptMessage, claimed: String? = nil) -> String? {
        if let url = message.frameInfo.request.url, url.scheme == "http" || url.scheme == "https" {
            return url.absoluteString
        }
        return claimed
    }

    /// `axionShields`: failed loads (`{failed}`) and the stats of a frame (`{stats}`).
    private func handleReport(_ message: WKScriptMessage) {
        guard let page = webView?.url else { return }
        if let stats = ShieldsReport.parseStats(message.body) {
            guard let frame = frameAddress(message, claimed: stats.frame), frameFilter.accepts(frame: frame)
            else { return }
            frameFilter.learn(stats.rows)
            count(engine.classifyBlocked(pageURL: page, frameURL: frame, requests: stats.rows))
            return
        }
        let requests = ShieldsReport.parse(message.body)
        guard !requests.isEmpty else { return }
        count(engine.classifyBlocked(pageURL: page, frameURL: frameAddress(message), requests: requests))
    }

    /// `axionShieldsRequest`: may this request go out? Replies `true` when Shields blocks it.
    private func handleRequest(_ message: WKScriptMessage, reply: Reply) {
        guard let page = webView?.url, let query = ShieldsRequestMessage.parse(message.body, tokens: tokens) else {
            reply(false, nil)
            return
        }
        let frame = frameAddress(message) ?? page.absoluteString
        let blocked = engine.wouldBlock(url: query.url, frameURL: frame, pageURL: page, kind: query.kind)
        if blocked {
            let host = URL(string: query.url)?.host?.lowercased() ?? ""
            count([ShieldsBlockedRequest(url: query.url, host: host)])
        }
        reply(blocked, nil)
    }

    /// `axionShieldsFrame`: the cosmetic script's questions.
    private func handleFrame(_ message: WKScriptMessage, reply: Reply) {
        guard let page = webView?.url else {
            reply(nil, nil)
            return
        }
        switch ShieldsCosmeticMessage.type(of: message.body) {
        case "resources":
            guard let frame = frameAddress(message), let frameURL = URL(string: frame),
                let found = engine.frameResources(frameURL: frame, pageURL: page)
            else {
                reply(nil, nil)
                return
            }
            // Scriptlets of the main frame were installed at document start when they were for this
            // host; everything else gets them now, a moment after the document began.
            let prepared = message.frameInfo.isMainFrame && plan.scriptletHost == frameURL.host?.lowercased()
            if !found.injectedScript.isEmpty, !prepared {
                webView?.evaluateJavaScript(
                    found.injectedScript, in: message.frameInfo, in: .page, completionHandler: nil)
            }
            reply(
                [
                    "hide": found.hideSelectors, "procedural": found.proceduralActions,
                    "exceptions": found.exceptions, "genericHide": found.genericHide,
                ] as [String: Any], nil)
        case "generic":
            guard let query = ShieldsCosmeticMessage.parseGeneric(message.body) else {
                reply([String](), nil)
                return
            }
            reply(
                engine.genericSelectors(
                    pageURL: page, classes: query.classes, ids: query.ids, exceptions: query.exceptions), nil)
        default:
            reply(nil, nil)
        }
    }
}

/// Forwards script messages (no reply) to a closure.
private final class ShieldsMessageProxy: NSObject, WKScriptMessageHandler {
    private let handle: @MainActor (WKScriptMessage) -> Void

    init(_ handle: @escaping @MainActor (WKScriptMessage) -> Void) {
        self.handle = handle
    }

    func userContentController(
        _ userContentController: WKUserContentController, didReceive message: WKScriptMessage
    ) {
        // WebKit delivers script messages on the main thread.
        MainActor.assumeIsolated { self.handle(message) }
    }
}

/// Forwards script messages that expect a reply to a closure.
private final class ShieldsReplyProxy: NSObject, WKScriptMessageHandlerWithReply {
    private let handle: @MainActor (WKScriptMessage, @escaping (Any?, String?) -> Void) -> Void

    init(_ handle: @escaping @MainActor (WKScriptMessage, @escaping (Any?, String?) -> Void) -> Void) {
        self.handle = handle
    }

    func userContentController(
        _ userContentController: WKUserContentController, didReceive message: WKScriptMessage,
        replyHandler: @escaping (Any?, String?) -> Void
    ) {
        MainActor.assumeIsolated { self.handle(message, replyHandler) }
    }
}
