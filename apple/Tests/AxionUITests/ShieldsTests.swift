import AxionKit
import AxionUI
import Foundation
import XCTest

/// Shields' logic without WebKit: which lists a level gets, the page counter, what the page's
/// reporter may send, the panel's decisions, and the core through `AxionShields` and
/// `ShieldsController` with a temp profile (no network: the lists are written by the test).
@MainActor
final class ShieldsTests: XCTestCase {
    private var directory: URL!

    override func setUpWithError() throws {
        directory = FileManager.default.temporaryDirectory.appendingPathComponent(
            "axion-shields-" + UUID().uuidString)
        try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
    }

    override func tearDownWithError() throws {
        try? FileManager.default.removeItem(at: directory)
    }

    private func makeProfile() throws -> AxionProfile {
        try AxionProfile(
            profileDirectory: directory.appendingPathComponent("profile"),
            configDirectory: directory.appendingPathComponent("config"))
    }

    // MARK: Attachment

    func testLevelsPickTheirFamilies() {
        let settings = ShieldsSettings()
        XCTAssertEqual(ShieldsAttachment.families(for: .off, settings: settings), [])
        XCTAssertEqual(
            ShieldsAttachment.families(for: .standard, settings: settings), [.network, .cosmetic, .cookies])
        XCTAssertEqual(
            ShieldsAttachment.families(for: .aggressive, settings: settings),
            [.network, .networkFirstParty, .cosmetic, .cookies])
        var plain = settings
        plain.hideAdElements = false
        plain.blockThirdPartyCookies = false
        XCTAssertEqual(ShieldsAttachment.families(for: .standard, settings: plain), [.network])
    }

    func testRuleSetsFollowTheFamilies() {
        func set(_ id: String, _ family: ShieldsRuleFamily) -> ShieldsRuleSet {
            ShieldsRuleSet(
                identifier: id, family: family, ruleCount: 1, fileURL: URL(fileURLWithPath: "/tmp/" + id))
        }
        let all = [
            set("n0", .network), set("n1", .network), set("f0", .networkFirstParty),
            set("c0", .cosmetic), set("k0", .cookies),
        ]
        let standard = ShieldsAttachment.ruleSets(for: .standard, settings: ShieldsSettings(), from: all)
        XCTAssertEqual(standard.map(\.identifier), ["n0", "n1", "c0", "k0"])
        let aggressive = ShieldsAttachment.ruleSets(for: .aggressive, settings: ShieldsSettings(), from: all)
        XCTAssertEqual(aggressive.map(\.identifier), ["n0", "n1", "f0", "c0", "k0"])
        XCTAssertTrue(ShieldsAttachment.ruleSets(for: .off, settings: ShieldsSettings(), from: all).isEmpty)
        XCTAssertFalse(ShieldsAttachment.needsFirstParty(defaultLevel: .standard, siteLevels: [.off]))
        XCTAssertTrue(ShieldsAttachment.needsFirstParty(defaultLevel: .standard, siteLevels: [.aggressive]))
        XCTAssertTrue(ShieldsAttachment.needsFirstParty(defaultLevel: .aggressive, siteLevels: []))
    }

    // MARK: Page counter and report

    func testPageCounterCountsAddressesOnceAndRanksHosts() {
        var counter = ShieldsPageCounter(maxHosts: 2)
        func blocked(_ url: String, _ host: String) -> ShieldsBlockedRequest {
            ShieldsBlockedRequest(url: url, host: host)
        }
        let added = counter.add([
            blocked("https://a.net/1", "a.net"), blocked("https://a.net/1", "a.net"),
            blocked("https://b.net/1", "b.net"), blocked("https://b.net/2", "b.net"),
            blocked("https://b.net/3", "b.net"), blocked("https://c.net/1", "c.net"),
        ])
        XCTAssertEqual(added, 5)
        XCTAssertEqual(counter.blocked, 5, "the count is not capped, the host list is")
        XCTAssertEqual(counter.hosts.map(\.host), ["b.net", "a.net"])
        XCTAssertEqual(counter.hosts.map(\.count), [3, 1])
        XCTAssertEqual(counter.add([blocked("https://a.net/1", "a.net")]), 0)
        XCTAssertTrue(counter.hasCounted("https://c.net/1"))
    }

    func testReportParsingIgnoresWhatIsNotARequestList() {
        let good: [String: Any] = ["failed": [["https://ads.example/a.js", "script"], ["https://x.example/p", "ping"]]]
        XCTAssertEqual(
            ShieldsReport.parse(good),
            [
                ShieldsFailedRequest(url: "https://ads.example/a.js", kind: "script"),
                ShieldsFailedRequest(url: "https://x.example/p", kind: "ping"),
            ])
        XCTAssertTrue(ShieldsReport.parse("nope").isEmpty)
        XCTAssertTrue(ShieldsReport.parse(["failed": "x"]).isEmpty)
        let junk: [String: Any] = ["failed": [["file:///etc/passwd", "image"], ["https://a/b"], [1, 2], "x"]]
        XCTAssertTrue(ShieldsReport.parse(junk).isEmpty)
        let many: [String: Any] = ["failed": (0..<500).map { ["https://a.example/\($0)", "image"] }]
        XCTAssertEqual(ShieldsReport.parse(many, limit: 200).count, 200)
    }

    // MARK: Panel

    func testPanelDecisions() {
        XCTAssertTrue(ShieldsPanelLogic.canConfigure(URL(string: "https://example.com/")))
        XCTAssertFalse(ShieldsPanelLogic.canConfigure(URL(string: "file:///tmp/a.html")))
        XCTAssertFalse(ShieldsPanelLogic.canConfigure(nil))
        XCTAssertEqual(ShieldsPanelLogic.level(turningOn: false, defaultLevel: .standard), .off)
        XCTAssertEqual(ShieldsPanelLogic.level(turningOn: true, defaultLevel: .aggressive), .aggressive)
        XCTAssertEqual(
            ShieldsPanelLogic.level(turningOn: true, defaultLevel: .off), .standard,
            "back on must mean on, even when the default is off")
        let t = Localizer(language: "en")
        XCTAssertEqual(ShieldsPanelLogic.countLine(0, t: t), "Nothing blocked on this page yet.")
        XCTAssertEqual(ShieldsPanelLogic.countLine(1, t: t), "1 tracker or ad blocked on this page")
        XCTAssertTrue(ShieldsPanelLogic.countLine(12, t: t).hasPrefix("12 trackers"))
    }

    // MARK: Core (temp profile)

    func testLevelsPersistThroughTheCore() throws {
        let shields = AxionShields(profile: try makeProfile())
        let url = URL(string: "https://www.news.example/story")!
        XCTAssertEqual(shields.level(for: url), .standard)
        try shields.setLevel(.off, for: url)
        XCTAssertEqual(shields.level(for: URL(string: "https://news.example/other")!), .off)
        XCTAssertEqual(shields.ownLevel(for: url), .off)
        XCTAssertEqual(shields.siteLevels().map(\.host), ["news.example"])
        // A second engine over the same profile files sees it.
        let again = AxionShields(profile: try makeProfile())
        XCTAssertEqual(again.level(for: url), .off)
        try again.setLevel(nil, for: url)
        XCTAssertNil(again.ownLevel(for: url))
    }

    func testTrackingParametersAndTotals() throws {
        let shields = AxionShields(profile: try makeProfile())
        let url = URL(string: "https://a.example/p?q=1&fbclid=abc")!
        XCTAssertEqual(shields.strippedTracking(url)?.absoluteString, "https://a.example/p?q=1")
        XCTAssertNil(shields.strippedTracking(URL(string: "https://a.example/p?q=1")!))
        XCTAssertEqual(try shields.totals().blocked, 0)
        let totals = try shields.recordBlocked(4)
        XCTAssertEqual(totals.blocked, 4)
        XCTAssertEqual(totals.bytesSaved, 4 * 50 * 1024)
        XCTAssertEqual(totals.secondsSaved, 0.2, accuracy: 1e-9)
    }

    func testControllerFeedsThePrivacySummary() throws {
        let profile = try makeProfile()
        let controller = ShieldsController(profile: profile)
        XCTAssertEqual(controller.summary?.trackersBlocked, 0, "a real zero, not a hidden card")
        controller.record(3)
        XCTAssertEqual(controller.summary?.trackersBlocked, 3)
        XCTAssertEqual(controller.summary?.bytesSaved, 3 * 50 * 1024)
        let store = StartPageStore(profile: profile, shields: controller)
        XCTAssertEqual(store.privacySummary?.trackersBlocked, 3)
        XCTAssertNil(ShieldsController(profile: nil).summary, "without a profile there is no card")
        XCTAssertNil(StartPageStore(profile: profile).privacySummary)
    }

    func testListsToDownloadAreTheDesktopsCacheFiles() throws {
        let shields = AxionShields(profile: try makeProfile())
        XCTAssertFalse(shields.hasLists())
        let due = shields.listsToDownload()
        XCTAssertFalse(due.isEmpty)
        XCTAssertTrue(due[0].fileURL.path.contains("shields/lists/"))
    }
}
