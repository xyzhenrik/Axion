import AxionKit
import AxionUI
import Foundation
import XCTest

/// The pure logic of Shields' page scripts and address cleaning: tokens, what a page may send,
/// the stats frame filter, the script sources, HTTPS-first's bookkeeping, and the core calls the
/// scripts rely on (through a temp profile).
@MainActor
final class ShieldsScriptsTests: XCTestCase {
    private var directory: URL!

    override func setUpWithError() throws {
        directory = FileManager.default.temporaryDirectory.appendingPathComponent(
            "axion-shields-scripts-" + UUID().uuidString)
        try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
    }

    override func tearDownWithError() throws {
        try? FileManager.default.removeItem(at: directory)
    }

    // MARK: Tokens and messages

    func testTokensAreRememberedInARingAndForeignOnesRefused() {
        var ring = ShieldsTokenRing(capacity: 2)
        let first = ring.rotate()
        let second = ring.rotate()
        XCTAssertEqual(ring.current, second)
        XCTAssertTrue(ring.accepts(first))
        XCTAssertTrue(ring.accepts(second))
        let third = ring.rotate()
        XCTAssertFalse(ring.accepts(first), "the oldest is forgotten")
        XCTAssertTrue(ring.accepts(third))
        XCTAssertFalse(ring.accepts("guess-guess-guess-guess"))
        XCTAssertFalse(ring.accepts(nil))
        XCTAssertFalse(ring.accepts(42))
        XCTAssertFalse(ring.accepts("short"))
        XCTAssertNotEqual(ShieldsTokenRing.makeToken(), ShieldsTokenRing.makeToken())
        XCTAssertGreaterThanOrEqual(ShieldsTokenRing.makeToken().count, 32)
    }

    func testRequestQueriesNeedTheTokenAndAKnownShape() {
        var ring = ShieldsTokenRing()
        let token = ring.rotate()
        func body(_ token: Any, _ url: Any, _ kind: Any) -> [String: Any] {
            ["token": token, "url": url, "kind": kind]
        }
        let ok = ShieldsRequestMessage.parse(body(token, "https://ads.example/x.js", "xmlhttprequest"), tokens: ring)
        XCTAssertEqual(ok?.url, "https://ads.example/x.js")
        XCTAssertEqual(ok?.kind, "xmlhttprequest")
        XCTAssertEqual(
            ShieldsRequestMessage.parse(body(token, "wss://ads.example/s", "websocket"), tokens: ring)?.kind, "websocket")
        XCTAssertNil(ShieldsRequestMessage.parse(body("not-a-token-not-a-token", "https://a.example/", "ping"), tokens: ring))
        XCTAssertNil(ShieldsRequestMessage.parse(body(token, "file:///etc/passwd", "ping"), tokens: ring))
        XCTAssertNil(ShieldsRequestMessage.parse(body(token, "javascript:alert(1)", "ping"), tokens: ring))
        XCTAssertNil(ShieldsRequestMessage.parse(body(token, "https://a.example/", "document"), tokens: ring))
        XCTAssertNil(ShieldsRequestMessage.parse(body(token, 5, "ping"), tokens: ring))
        XCTAssertNil(ShieldsRequestMessage.parse("nope", tokens: ring))
        XCTAssertNil(
            ShieldsRequestMessage.parse(
                body(token, "https://a.example/" + String(repeating: "x", count: 5000), "ping"), tokens: ring))
    }

    func testStatsReportsKeepOnlyKnownRows() {
        let good: [String: Any] = [
            "stats": [
                "frame": "https://news.example/a",
                "rows": [["https://ads.example/a.js", "script"], ["https://x.example/p.gif", "image"],
                    ["https://f.example/", "subdocument"], ["https://a.example/", "stylesheet"], ["ftp://a/", "script"],
                    "junk", [1, 2]],
            ]
        ]
        let report = ShieldsReport.parseStats(good)
        XCTAssertEqual(report?.frame, "https://news.example/a")
        XCTAssertEqual(
            report?.rows.map(\.url), ["https://ads.example/a.js", "https://x.example/p.gif", "https://f.example/"])
        XCTAssertNil(ShieldsReport.parseStats(["failed": []]))
        XCTAssertNil(ShieldsReport.parseStats(["stats": ["rows": []]]))
        let many: [String: Any] = [
            "stats": ["frame": "https://a.example/", "rows": (0..<500).map { ["https://a.example/\($0)", "image"] }]
        ]
        XCTAssertEqual(ShieldsReport.parseStats(many, limit: 200)?.rows.count, 200)
    }

    func testTheFrameFilterKnowsTheTabsSiteAndItsSubframes() {
        let sites = ["https://news.example/a": "news.example", "https://cdn.news.example/x": "news.example",
            "https://video.example/embed": "video.example", "https://evil.example/": "evil.example"]
        var filter = ShieldsFrameFilter(pageURL: "https://news.example/a") { sites[$0] }
        XCTAssertTrue(filter.accepts(frame: "https://cdn.news.example/x"))
        XCTAssertFalse(filter.accepts(frame: "https://video.example/embed"))
        filter.learn([
            ShieldsFailedRequest(url: "https://video.example/embed", kind: "subdocument"),
            ShieldsFailedRequest(url: "https://evil.example/", kind: "script"),
        ])
        XCTAssertTrue(filter.accepts(frame: "https://video.example/embed"), "an iframe the page showed")
        XCTAssertFalse(filter.accepts(frame: "https://evil.example/"), "a script address is not a frame")
        XCTAssertFalse(filter.accepts(frame: "about:blank"))
        filter.reset(pageURL: "https://evil.example/")
        XCTAssertTrue(filter.accepts(frame: "https://evil.example/"))
        XCTAssertFalse(filter.accepts(frame: "https://video.example/embed"))
    }

    func testCosmeticQueriesAreCapped() {
        let body: [String: Any] = [
            "type": "generic", "classes": (0..<3000).map { "c\($0)" } + [String(repeating: "x", count: 300)],
            "ids": ["a", 3, "b"], "exceptions": [".x"],
        ]
        let query = ShieldsCosmeticMessage.parseGeneric(body)
        XCTAssertEqual(query?.classes.count, ShieldsCosmeticMessage.limit)
        XCTAssertEqual(query?.ids, ["a", "b"])
        XCTAssertEqual(query?.exceptions, [".x"])
        XCTAssertNil(ShieldsCosmeticMessage.parseGeneric(["type": "resources"]))
        XCTAssertEqual(ShieldsCosmeticMessage.type(of: ["type": "resources"]), "resources")
        XCTAssertNil(ShieldsCosmeticMessage.type(of: "x"))
    }

    func testOnlyAnotherAddressIsANewDocument() {
        let page = URL(string: "https://a.example/p?q=1")!
        XCTAssertFalse(ShieldsURLRules.isNewDocument(from: page, to: URL(string: "https://a.example/p?q=1#top")!))
        XCTAssertTrue(ShieldsURLRules.isNewDocument(from: page, to: URL(string: "https://a.example/p?q=2")!))
        XCTAssertTrue(ShieldsURLRules.isNewDocument(from: nil, to: page))
    }

    // MARK: Scripts

    func testScriptsCarryTheirParametersAndNothingIsLeftUninterpolated() {
        let request = ShieldsRequestScript.source(token: "tok\"en", checkFirstParty: true)
        XCTAssertTrue(request.contains("\"tok\\\"en\""), "the token is a JS string literal")
        XCTAssertTrue(request.contains("const CHECK_FIRST_PARTY = true"))
        XCTAssertTrue(request.contains(ShieldsRequestScript.handler))
        XCTAssertTrue(ShieldsRequestScript.source(token: "t", checkFirstParty: false).contains("= false"))
        for source in [
            request, ShieldsStatsScript.source(), ShieldsCosmeticScript.source(), ShieldsScripts.reporter(),
        ] {
            XCTAssertFalse(source.contains("\\#("), "an interpolation was left in")
        }
        XCTAssertTrue(ShieldsStatsScript.source().contains("setTimeout(flush, 500)"))
        XCTAssertTrue(ShieldsCosmeticScript.source().contains("setTimeout(tick, 100)"))
        XCTAssertTrue(ShieldsCosmeticScript.source().contains(ShieldsCosmeticScript.handler))
    }

    func testJavaScriptLiteralsAreSafeToEmbed() {
        XCTAssertEqual(ShieldsJS.literal("a\"b\\c\nd"), "\"a\\\"b\\\\c\\nd\"")
        XCTAssertEqual(ShieldsJS.literal("</script>"), "\"\\u003c/script>\"")
        XCTAssertEqual(ShieldsJS.literal("\u{2028}"), "\"\\u2028\"")
        XCTAssertEqual(ShieldsJS.literal("\u{01}"), "\"\\u0001\"")
    }

    // MARK: Address cleaning

    func testTheRedirectKeepsTheReferer() {
        var click = URLRequest(url: URL(string: "https://l.facebook.com/l.php?u=x")!)
        click.setValue("https://www.facebook.com/feed", forHTTPHeaderField: "Referer")
        let target = URL(string: "https://news.example/a")!
        let kept = ShieldsRequestRewrite.request(from: click, to: target)
        XCTAssertEqual(kept.url, target)
        XCTAssertEqual(kept.value(forHTTPHeaderField: "Referer"), "https://www.facebook.com/feed")
        XCTAssertEqual(kept.httpMethod, "GET")
        let bare = URLRequest(url: URL(string: "https://l.facebook.com/l.php?u=x")!)
        XCTAssertNil(ShieldsRequestRewrite.request(from: bare, to: target).value(forHTTPHeaderField: "Referer"))
        let stood = ShieldsRequestRewrite.request(
            from: bare, to: target, fallbackReferrer: URL(string: "https://www.facebook.com:8443/feed?x=1"))
        XCTAssertEqual(stood.value(forHTTPHeaderField: "Referer"), "https://www.facebook.com:8443/")
    }

    func testHttpsFirstFallsBackOnceAndRemembersTheHost() {
        var tracker = HttpsUpgradeTracker()
        let http = URL(string: "http://old.example/a")!
        let https = URL(string: "https://old.example/a")!
        let now = Date(timeIntervalSince1970: 1_000_000)
        XCTAssertFalse(tracker.allowsPlainHTTP(http, now: now))
        tracker.begin(original: http, upgraded: https)
        tracker.navigated(to: https)
        XCTAssertNotNil(tracker.pending, "the upgrade itself is not 'elsewhere'")
        XCTAssertEqual(tracker.fallBack(minutes: 60, now: now), http)
        XCTAssertNil(tracker.pending)
        XCTAssertNil(tracker.fallBack(minutes: 60, now: now), "nothing pending any more")
        XCTAssertTrue(tracker.allowsPlainHTTP(http, now: now), "the fallback load goes through")
        XCTAssertTrue(
            tracker.allowsPlainHTTP(URL(string: "http://old.example/b")!, now: now.addingTimeInterval(1800)),
            "the host stays on http for a while")
        XCTAssertFalse(
            tracker.allowsPlainHTTP(URL(string: "http://old.example/b")!, now: now.addingTimeInterval(3601)))
        // Going elsewhere drops the pending upgrade; a committed upgrade is done.
        tracker.begin(original: http, upgraded: https)
        tracker.navigated(to: URL(string: "https://other.example/")!)
        XCTAssertNil(tracker.pending)
        tracker.begin(original: http, upgraded: https)
        tracker.committed()
        XCTAssertNil(tracker.fallBack(minutes: 1, now: now))
        XCTAssertTrue(HttpsUpgradeTracker.isUpgradeFailure(URLError(.cannotConnectToHost)))
        XCTAssertFalse(HttpsUpgradeTracker.isUpgradeFailure(URLError(.cancelled)))
        XCTAssertFalse(HttpsUpgradeTracker.isUpgradeFailure(CocoaError(.fileNoSuchFile)))
    }

    // MARK: Lists

    func testTheMixedContentListIsAttachedAtEveryLevel() {
        let sets = [
            ShieldsRuleSet(identifier: "axion-net-0-a", family: .network, ruleCount: 1, fileURL: directory),
            ShieldsRuleSet(identifier: "axion-mixed-content-0-b", family: .mixedContent, ruleCount: 1, fileURL: directory),
        ]
        XCTAssertEqual(ShieldsAttachment.alwaysOn(from: sets).map(\.identifier), ["axion-mixed-content-0-b"])
        XCTAssertTrue(
            ShieldsAttachment.ruleSets(for: .standard, settings: ShieldsSettings(), from: sets)
                .allSatisfy { $0.family != .mixedContent }, "it is not part of a level")
    }

    // MARK: Core (temp profile)

    func testTheCoreAnswersTheScriptsQuestions() throws {
        let profile = try AxionProfile(
            profileDirectory: directory.appendingPathComponent("profile"),
            configDirectory: directory.appendingPathComponent("config"))
        let shields = AxionShields(profile: profile)
        let settings = shields.settings()
        XCTAssertTrue(settings.debounceRedirects)
        XCTAssertEqual(settings.httpsMode, .first)
        let facebook = URL(string: "https://l.facebook.com/l.php?u=https%3A%2F%2Fnews.example%2Fa")!
        XCTAssertEqual(shields.debounced(facebook, from: nil)?.absoluteString, "https://news.example/a")
        XCTAssertNil(shields.debounced(URL(string: "https://news.example/a")!, from: nil))
        XCTAssertEqual(
            shields.httpsUpgrade(URL(string: "http://news.example/a")!)?.absoluteString, "https://news.example/a")
        XCTAssertNil(shields.httpsUpgrade(URL(string: "http://localhost:3000/")!))
        XCTAssertEqual(shields.registrableDomain("https://a.bbc.co.uk/x"), "bbc.co.uk")
        XCTAssertNil(shields.registrableDomain("about:blank"))
        // No lists yet: nothing is blocked, nothing to hide.
        let page = URL(string: "https://news.example/a")!
        XCTAssertFalse(shields.wouldBlock(url: "https://ads.example/x", frameURL: page.absoluteString, pageURL: page, kind: "xmlhttprequest"))
        XCTAssertEqual(shields.frameResources(frameURL: page.absoluteString, pageURL: page)?.hideSelectors, [])
        try shields.setLevel(.off, for: page)
        XCTAssertNil(shields.frameResources(frameURL: page.absoluteString, pageURL: page))
        XCTAssertNil(shields.debounced(facebook, from: page), "Shields off on the page the link is on")
    }
}
