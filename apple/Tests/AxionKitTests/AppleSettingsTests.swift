import AxionKit
import Foundation
import XCTest

/// The mapping from the settings snapshot (and a site's own choices) to the values the web views
/// use. Nothing here needs WebKit.
final class AppleSettingsTests: XCTestCase {
    func testEmptyValuesGiveTheDefaults() {
        XCTAssertEqual(AppleSettings(values: [:]), AppleSettings())
        // A value of another type keeps the default.
        let odd = AppleSettings(values: ["preferences.fonts.size": .string("big"), "tabs.open_links_in_background": .int(3)])
        XCTAssertEqual(odd, AppleSettings())
    }

    func testTheSchemaDefaultsAreTheSnapshotsDefaults() throws {
        // The snapshot's own defaults must be the core's defaults, or a fresh config would
        // behave differently from what Settings shows.
        let schema = try SettingsSchema.load()
        var defaults: [String: SchemaValue] = [:]
        for entry in schema.entries { defaults[entry.key] = entry.defaultValue }
        XCTAssertEqual(AppleSettings(values: defaults), AppleSettings())
    }

    func testValuesAreRead() {
        let settings = AppleSettings(values: [
            "preferences.fonts.size": .int(20),
            "preferences.fonts.minimum_size": .int(12),
            "preferences.accessibility.force_dark": .bool(true),
            "tabs.open_links_in_background": .bool(false),
            "network.navigation_timeout_seconds": .int(10),
            "input.swipe_navigation": .bool(false),
            "input.pinch_zoom": .bool(false),
            "address.suggest_history": .bool(false),
            "preferences.search_engines.keywords": .bool(false),
            "security.send_gpc": .bool(false),
            "safe_browsing.enabled": .bool(false),
            "data.clear_cookies_on_quit": .bool(true),
            "devtools.enabled": .bool(false),
            "preferences.site.javascript": .string("block"),
            "preferences.site.images": .string("block"),
            "preferences.site.popups": .string("allow"),
            "preferences.site.autoplay": .string("block"),
            "preferences.site.cookies": .string("block"),
            "permissions.camera": .string("block"),
            "permissions.microphone": .string("block"),
            "permissions.location": .string("block"),
            "zoom.default_percent": .float(125),
            "zoom.remember_per_site": .bool(false),
        ])
        XCTAssertEqual(settings.textSize, 20)
        XCTAssertEqual(settings.minimumFontSize, 12)
        XCTAssertTrue(settings.darkPages)
        XCTAssertFalse(settings.opensLinksInBackground)
        XCTAssertEqual(settings.navigationTimeout, 10)
        XCTAssertFalse(settings.swipeNavigation)
        XCTAssertFalse(settings.pinchZoom)
        XCTAssertFalse(settings.suggestHistory)
        XCTAssertTrue(settings.suggestBookmarks)
        XCTAssertFalse(settings.searchKeywords)
        XCTAssertFalse(settings.sendsGPC)
        XCTAssertFalse(settings.warnsAboutDangerousSites)
        XCTAssertTrue(settings.clearsWebsiteDataOnQuit)
        XCTAssertFalse(settings.developerTools)
        XCTAssertEqual(settings.javascript, .block)
        XCTAssertEqual(settings.images, .block)
        XCTAssertEqual(settings.popups, .allow)
        XCTAssertEqual(settings.autoplay, .block)
        XCTAssertTrue(settings.requiresUserActionForPlayback)
        XCTAssertEqual(settings.cookies, .block)
        XCTAssertEqual([settings.camera, settings.microphone, settings.location], [.block, .block, .block])
        XCTAssertEqual(settings.zoomDefaultPercent, 125)
        XCTAssertFalse(settings.remembersZoomPerSite)
    }

    func testOutOfRangeNumbersAreClamped() {
        let settings = AppleSettings(values: [
            "preferences.fonts.size": .int(0), "preferences.fonts.minimum_size": .int(-4),
            "network.navigation_timeout_seconds": .int(-1), "zoom.default_percent": .float(9000),
        ])
        XCTAssertEqual(settings.textSize, 1)
        XCTAssertEqual(settings.minimumFontSize, 0)
        XCTAssertEqual(settings.navigationTimeout, 0)
        XCTAssertEqual(settings.zoomDefaultPercent, 500)
    }

    func testThePageCounterIntervalIsReadInMilliseconds() {
        XCTAssertEqual(AppleSettings().pageCounterUpdateInterval, 0.25, accuracy: 0.0001)
        let slower = AppleSettings(values: ["shields.page_counter_update_ms": .int(1000)])
        XCTAssertEqual(slower.pageCounterUpdateInterval, 1, accuracy: 0.0001)
        let negative = AppleSettings(values: ["shields.page_counter_update_ms": .int(-5)])
        XCTAssertEqual(negative.pageCounterUpdateInterval, 0)
    }

    func testThePopupNoticeTimeIsReadInSeconds() {
        XCTAssertEqual(AppleSettings().popupNoticeSeconds, 8)
        XCTAssertEqual(AppleSettings(values: ["shields.popup_notice_seconds": .int(3)]).popupNoticeSeconds, 3)
        XCTAssertEqual(AppleSettings(values: ["shields.popup_notice_seconds": .int(0)]).popupNoticeSeconds, 0)
        XCTAssertEqual(AppleSettings(values: ["shields.popup_notice_seconds": .int(-2)]).popupNoticeSeconds, 0)
    }

    // MARK: Policy

    func testThePolicyOfADefaultPage() {
        let policy = AppleSettings().policy(for: nil)
        XCTAssertEqual(policy.pageZoom, 1)
        XCTAssertTrue(policy.javaScriptEnabled)
        XCTAssertFalse(policy.imagesBlocked)
        XCTAssertFalse(policy.cookiesBlocked)
        XCTAssertEqual(policy.popups, .shieldsDecide)
        XCTAssertEqual(policy.contentMode, .recommended)
        XCTAssertEqual([policy.camera, policy.microphone, policy.location], [.ask, .ask, .ask])
        XCTAssertTrue(policy.sendsGPC)
    }

    func testTextSizeAndZoomMultiply() {
        var settings = AppleSettings()
        settings.textSize = 20
        XCTAssertEqual(settings.policy(for: nil).pageZoom, 1.25, accuracy: 1e-9)
        settings.zoomDefaultPercent = 200
        XCTAssertEqual(settings.policy(for: nil).pageZoom, 2.5, accuracy: 1e-9)
        // A site's own zoom replaces the default zoom, not the text size.
        let own = SiteOverrides(zoomPercent: 50)
        XCTAssertEqual(settings.policy(for: own).pageZoom, 0.625, accuracy: 1e-9)
        // Without "remember per site" the default always applies.
        settings.remembersZoomPerSite = false
        XCTAssertEqual(settings.policy(for: own).pageZoom, 2.5, accuracy: 1e-9)
        settings.textSize = 200
        settings.zoomDefaultPercent = 500
        XCTAssertEqual(settings.policy(for: nil).pageZoom, 5, "the zoom is capped")
    }

    func testASitesChoicesWinOverTheDefaults() {
        var settings = AppleSettings()
        settings.javascript = .block
        settings.images = .block
        settings.cookies = .block
        let own = SiteOverrides(javascript: .allow, images: .allow, cookies: .allow, contentMode: .desktop)
        let policy = settings.policy(for: own)
        XCTAssertTrue(policy.javaScriptEnabled)
        XCTAssertFalse(policy.imagesBlocked)
        XCTAssertFalse(policy.cookiesBlocked)
        XCTAssertEqual(policy.contentMode, .desktop)
        XCTAssertFalse(settings.policy(for: nil).javaScriptEnabled)
        XCTAssertTrue(settings.policy(for: nil).imagesBlocked)
        XCTAssertTrue(settings.policy(for: SiteOverrides(javascript: .block)).imagesBlocked)
    }

    func testPopupPolicyFollowsTheDesktopsRule() {
        var settings = AppleSettings()
        // Block (the default) without an own choice leaves it to Shields and the click.
        XCTAssertEqual(settings.policy(for: nil).popups, .shieldsDecide)
        XCTAssertEqual(settings.policy(for: SiteOverrides(popups: .block)).popups, .block)
        XCTAssertEqual(settings.policy(for: SiteOverrides(popups: .allow)).popups, .allow)
        settings.popups = .allow
        XCTAssertEqual(settings.policy(for: nil).popups, .allow)
        XCTAssertEqual(settings.policy(for: SiteOverrides(popups: .block)).popups, .block)
    }

    func testPermissionsUseTheSitesDecisionThenTheDefault() {
        var settings = AppleSettings()
        settings.camera = .block
        let own = SiteOverrides(permissions: [.camera: true, .microphone: false])
        let policy = settings.policy(for: own)
        XCTAssertEqual(policy.camera, .allow, "a remembered yes beats the default")
        XCTAssertEqual(policy.microphone, .deny)
        XCTAssertEqual(policy.location, .ask)
        XCTAssertEqual(settings.policy(for: nil).camera, .deny, "the default Block refuses without asking")
    }

    func testMediaCaptureNeedsEveryKindAllowed() {
        var policy = PagePolicy()
        XCTAssertEqual(MediaCaptureDecision.decide(camera: true, microphone: false, policy: policy), .ask)
        policy.camera = .allow
        XCTAssertEqual(MediaCaptureDecision.decide(camera: true, microphone: false, policy: policy), .allow)
        XCTAssertEqual(MediaCaptureDecision.decide(camera: true, microphone: true, policy: policy), .ask)
        policy.microphone = .deny
        XCTAssertEqual(MediaCaptureDecision.decide(camera: true, microphone: true, policy: policy), .deny)
        XCTAssertEqual(MediaCaptureDecision.decide(camera: true, microphone: false, policy: policy), .allow)
        XCTAssertEqual(MediaCaptureDecision.decide(camera: false, microphone: false, policy: policy), .deny)
    }

    func testScriptKeyChangesWithWhatTheScriptsDo() {
        var policy = PagePolicy()
        let base = policy.scriptKey
        policy.sendsGPC = false
        XCTAssertNotEqual(policy.scriptKey, base)
        policy.location = .deny
        XCTAssertNotEqual(policy.scriptKey, PagePolicy(sendsGPC: false).scriptKey)
        // "ask" and "allow" need no script.
        XCTAssertEqual(PagePolicy(location: .allow).scriptKey, PagePolicy(location: .ask).scriptKey)
    }

    // MARK: Sites

    func testSiteKeys() {
        XCTAssertEqual(SiteHost.key(of: "https://www.Example.com/x?y#z"), "example.com")
        XCTAssertEqual(SiteHost.key(of: "http://example.com:8080/"), "example.com:8080")
        XCTAssertEqual(SiteHost.key(of: "https://user:pw@example.com/"), "example.com")
        XCTAssertEqual(SiteHost.key(of: "https://example.com"), "example.com")
        XCTAssertNil(SiteHost.key(of: "file:///tmp/a.html"))
        XCTAssertNil(SiteHost.key(of: "axion://home/"))
        XCTAssertNil(SiteHost.key(of: "https:///x"))
        XCTAssertEqual(SiteHost.origin(of: "https://Example.com:443/x"), "https://example.com")
        XCTAssertEqual(SiteHost.origin(of: "http://example.com:8080/x"), "http://example.com:8080")
        XCTAssertNil(SiteHost.origin(of: "about:blank"))
    }

    func testZoomLevelsRoundTrip() throws {
        XCTAssertEqual(try XCTUnwrap(ZoomLevel.percent(storedLevel: "0")), 100, accuracy: 1e-6)
        XCTAssertEqual(try XCTUnwrap(ZoomLevel.percent(storedLevel: "1.0000")), 120, accuracy: 1e-6)
        XCTAssertNil(ZoomLevel.percent(storedLevel: "abc"))
        for percent in [50.0, 75, 90, 100, 125, 200, 300] {
            let stored = ZoomLevel.storedLevel(percent: percent)
            XCTAssertEqual(try XCTUnwrap(ZoomLevel.percent(storedLevel: stored)), percent, accuracy: 0.05)
        }
        XCTAssertEqual(ZoomLevel.storedLevel(percent: 100), "0.0000")
    }

    func testTheTableReadsStoredRowsAndPermissions() {
        let table = SiteSettingsTable(
            values: [
                (host: "a.com", key: "content.javascript", value: "block"),
                (host: "a.com", key: "zoom", value: "1.0000"),
                (host: "a.com", key: "content.desktop_site", value: "desktop"),
                (host: "b.org", key: "content.images", value: "allow"),
                // The desktop's keys the Apple apps do not use, and values they do not know.
                (host: "b.org", key: "muted", value: "1"),
                (host: "c.net", key: "content.cookies", value: "maybe"),
            ],
            permissions: [
                (origin: "https://a.com", kind: "camera", allowed: true),
                (origin: "https://www.d.io", kind: "geolocation", allowed: false),
                (origin: "https://a.com", kind: "midi", allowed: true),
            ])
        let a = table.overrides(for: "a.com")
        XCTAssertEqual(a?.javascript, .block)
        XCTAssertEqual(try XCTUnwrap(a?.zoomPercent), 120, accuracy: 1e-6)
        XCTAssertEqual(a?.contentMode, .desktop)
        XCTAssertEqual(a?.permissions, [.camera: true])
        XCTAssertEqual(table.overrides(for: "b.org")?.images, .allow)
        XCTAssertNil(table.overrides(for: "c.net"), "a site whose only value is unknown has no choices")
        XCTAssertEqual(table.overrides(for: "d.io")?.permissions, [.geolocation: false])
        XCTAssertNil(table.overrides(for: nil))
        XCTAssertEqual(table.hosts(where: { $0.javascript }, is: .block), ["a.com"])
    }

    // MARK: Rule lists

    func testNoRuleListWhenNothingIsBlocked() {
        let table = SiteSettingsTable(sites: ["a.com": SiteOverrides(images: .allow)])
        XCTAssertNil(SiteRules.list(kind: .images, default: .allow, table: table))
        XCTAssertNil(SiteRules.list(kind: .cookies, default: .allow, table: SiteSettingsTable()))
    }

    func testImagesBlockedForListedSites() throws {
        let table = SiteSettingsTable(sites: [
            "b.org": SiteOverrides(images: .block), "a.com": SiteOverrides(images: .block),
            "c.net": SiteOverrides(images: .allow),
        ])
        let list = try XCTUnwrap(SiteRules.list(kind: .images, default: .allow, table: table))
        let rule = try firstRule(list)
        XCTAssertEqual((rule["action"] as? [String: Any])?["type"] as? String, "block")
        let trigger = try XCTUnwrap(rule["trigger"] as? [String: Any])
        XCTAssertEqual(trigger["resource-type"] as? [String], ["image", "svg-document"])
        XCTAssertEqual(trigger["if-top-url"] as? [String], [
            "^[^:]+://+([^:/]+\\.)?a\\.com[:/]", "^[^:]+://+([^:/]+\\.)?b\\.org[:/]",
        ])
        XCTAssertNil(trigger["unless-top-url"])
        XCTAssertTrue(list.identifier.hasPrefix("site-policy-images-"))
        XCTAssertFalse(list.identifier.hasPrefix("axion-"), "Shields removes old lists with that prefix")
    }

    func testCookiesBlockedEverywhereExceptListedSites() throws {
        let table = SiteSettingsTable(sites: ["a.com:8080": SiteOverrides(cookies: .allow)])
        let list = try XCTUnwrap(SiteRules.list(kind: .cookies, default: .block, table: table))
        let rule = try firstRule(list)
        XCTAssertEqual((rule["action"] as? [String: Any])?["type"] as? String, "block-cookies")
        let trigger = try XCTUnwrap(rule["trigger"] as? [String: Any])
        XCTAssertNil(trigger["resource-type"])
        XCTAssertNil(trigger["if-top-url"])
        XCTAssertEqual(trigger["unless-top-url"] as? [String], ["^[^:]+://+([^:/]+\\.)?a\\.com:8080/"])
        // Without exceptions, the rule matches every page.
        let all = try XCTUnwrap(SiteRules.list(kind: .cookies, default: .block, table: SiteSettingsTable()))
        let allTrigger = try XCTUnwrap(try firstRule(all)["trigger"] as? [String: Any])
        XCTAssertEqual(allTrigger["url-filter"] as? String, ".*")
        XCTAssertNil(allTrigger["unless-top-url"])
    }

    func testRuleListNamesFollowTheirContent() throws {
        let one = SiteSettingsTable(sites: ["a.com": SiteOverrides(images: .block)])
        let two = SiteSettingsTable(sites: ["a.com": SiteOverrides(images: .block), "b.com": SiteOverrides(images: .block)])
        let first = try XCTUnwrap(SiteRules.list(kind: .images, default: .allow, table: one))
        XCTAssertEqual(first, SiteRules.list(kind: .images, default: .allow, table: one))
        XCTAssertNotEqual(first.identifier, SiteRules.list(kind: .images, default: .allow, table: two)?.identifier)
        XCTAssertNotEqual(first.identifier, SiteRules.list(kind: .cookies, default: .allow, table: SiteSettingsTable(sites: ["a.com": SiteOverrides(cookies: .block)]))?.identifier)
    }

    private func firstRule(_ list: SiteRuleList) throws -> [String: Any] {
        let json = try JSONSerialization.jsonObject(with: Data(list.json.utf8))
        let rules = try XCTUnwrap(json as? [[String: Any]])
        XCTAssertEqual(rules.count, 1)
        return try XCTUnwrap(rules.first)
    }

    // MARK: Scripts and keywords

    func testScriptsAreSelfContained() {
        XCTAssertTrue(PagePolicyScripts.globalPrivacyControl.contains("globalPrivacyControl"))
        XCTAssertTrue(PagePolicyScripts.denyGeolocation.contains("PERMISSION_DENIED"))
        XCTAssertTrue(PagePolicyScripts.denyGeolocation.contains("getCurrentPosition"))
    }

    func testKeywordSearch() {
        let engines = [
            SearchEngine(name: "Wikipedia", keyword: "@wiki", url: "https://en.wikipedia.org/w/index.php?search={}"),
            SearchEngine(name: "NoKeyword", keyword: "", url: "https://example.com/?q={}"),
        ]
        XCTAssertEqual(
            SearchKeyword.address(for: "@wiki rust & swift", engines: engines),
            "https://en.wikipedia.org/w/index.php?search=rust%20%26%20swift")
        XCTAssertEqual(
            SearchKeyword.address(for: "  @WIKI   rust  ", engines: engines),
            "https://en.wikipedia.org/w/index.php?search=rust")
        XCTAssertNil(SearchKeyword.address(for: "@wiki", engines: engines), "a keyword alone is no search")
        XCTAssertNil(SearchKeyword.address(for: "wiki rust", engines: engines))
        XCTAssertNil(SearchKeyword.address(for: " rust", engines: engines), "no empty keyword")
    }
}

final class AppleSettingsSchemaTests: XCTestCase {
    private static let json = """
        [{"key":"a.shared","section":"a","kind":"bool","default":true,"label":"S","labeled":true,"category":"one","group":""},
         {"key":"a.phone","section":"a","kind":"bool","default":true,"label":"P","labeled":true,"category":"one","group":"","mobile_only":true},
         {"key":"a.mac","section":"a","kind":"bool","default":true,"label":"M","labeled":true,"category":"one","group":"","not_on_mobile":true},
         {"key":"a.hidden","section":"a","kind":"bool","default":true,"label":"H","labeled":true,"category":"one","group":"","desktop_only":true},
         {"key":"a.raw","section":"a","kind":"bool","default":true,"label":"Raw","labeled":false,"category":"one","group":"","desktop_only":true}]
        """
    private static let categories = #"[{"id":"one","title":"One"}]"#

    private func keys(mobile: Bool) throws -> [String] {
        let schema = try SettingsSchema(json: Self.json, categoriesJSON: Self.categories, mobile: mobile)
        return schema.sections.flatMap { $0.groups + $0.rawGroups }.flatMap(\.entries).map(\.key)
    }

    func testMobileOnlyKeysShowOnlyOnMobile() throws {
        XCTAssertEqual(try keys(mobile: false), ["a.shared", "a.mac"])
        XCTAssertEqual(try keys(mobile: true), ["a.shared", "a.phone"])
    }

    func testTheCoreSchemaHidesWhatTheAppsDoNotApply() throws {
        let schema = try SettingsSchema.load()
        let shown = Set(schema.sections.flatMap { $0.groups + $0.rawGroups }.flatMap(\.entries).map(\.key))
        // Applied by the web views now.
        for key in [
            "preferences.fonts.size", "preferences.fonts.minimum_size", "preferences.site.javascript",
            "preferences.site.popups", "permissions.camera", "security.send_gpc", "tabs.open_links_in_background",
            "address.suggest_history", "general.language", "zoom.default_percent",
        ] {
            XCTAssertTrue(shown.contains(key), "\(key) is applied and shown")
        }
        // Not applicable to WebKit and the Apple apps.
        for key in [
            "tabs.freeze_after_minutes", "media.skip_seconds", "preferences.fonts.serif",
            "home.show_weather", "autofill.cards", "passkeys.enabled", "network.kill_switch",
            "preferences.site.insecure_content", "permissions.notifications",
        ] {
            XCTAssertFalse(shown.contains(key), "\(key) does nothing on Apple and is hidden")
        }
        // The keys without a row are hidden, except those the apps read.
        XCTAssertFalse(shown.contains("ui.select_max_options"))
        XCTAssertTrue(shown.contains("shields.resources_url"))
        // The iPhone's toolbar keys are not on the Mac (`load()` follows the platform the tests
        // run on, so the Mac form is built explicitly).
        let mac = try SettingsSchema(
            json: AxionCore.configSchemaJSON(), categoriesJSON: AxionCore.configCategoriesJSON(), mobile: false)
        let macKeys = Set(mac.sections.flatMap { $0.groups + $0.rawGroups }.flatMap(\.entries).map(\.key))
        XCTAssertFalse(macKeys.contains("layout.phone_bar_style"))
        let mobile = try SettingsSchema(
            json: AxionCore.configSchemaJSON(), categoriesJSON: AxionCore.configCategoriesJSON(), mobile: true)
        let mobileKeys = Set(mobile.sections.flatMap { $0.groups + $0.rawGroups }.flatMap(\.entries).map(\.key))
        XCTAssertTrue(mobileKeys.contains("layout.phone_bar_style"))
    }

    func testTheChosenLanguage() {
        XCTAssertEqual(Localizer.chosen(setting: "de", preferred: ["en"]).language, "de")
        XCTAssertEqual(Localizer.chosen(setting: "DE", preferred: ["en"]).language, "de")
        XCTAssertEqual(Localizer.chosen(setting: "system", preferred: ["de-DE"]).language, "de")
        XCTAssertEqual(Localizer.chosen(setting: nil, preferred: ["de-DE"]).language, "de")
        XCTAssertEqual(Localizer.chosen(setting: "xx", preferred: ["en-US"]).language, "en")
        XCTAssertEqual(Localizer.chosen(setting: "pt-BR", preferred: ["en"]).language, "pt-BR")
    }
}

final class SiteSettingsProfileTests: XCTestCase {
    private var directory: URL!

    override func setUpWithError() throws {
        directory = FileManager.default.temporaryDirectory
            .appendingPathComponent("axion-site-tests-\(UUID().uuidString)", isDirectory: true)
    }

    override func tearDownWithError() throws {
        try? FileManager.default.removeItem(at: directory)
    }

    private func openProfile() throws -> AxionProfile {
        try AxionProfile(
            profileDirectory: directory.appendingPathComponent("profile"),
            configDirectory: directory.appendingPathComponent("config"))
    }

    func testTheCoreAndTheSwiftRuleGiveTheSameSiteKey() throws {
        let profile = try openProfile()
        for address in [
            "https://www.Example.com/x?y#z", "http://example.com:8080/", "https://user@example.com/",
            "file:///tmp/a.html", "axion://home/", "https://example.com",
        ] {
            XCTAssertEqual(profile.siteKey(of: address), SiteHost.key(of: address), address)
        }
    }

    func testChoicesAndPermissionsRoundTripThroughTheProfile() throws {
        let profile = try openProfile()
        XCTAssertEqual(try profile.siteSettings(), SiteSettingsTable())
        try profile.setSiteValue(host: "example.com", key: SiteSettingKey.javascript, value: "block")
        try profile.setSiteValue(host: "example.com", key: SiteSettingKey.zoom, value: ZoomLevel.storedLevel(percent: 150))
        try profile.setSiteValue(host: "example.com", key: SiteSettingKey.desktopSite, value: "mobile")
        try profile.setSitePermission(origin: "https://example.com", kind: .camera, allowed: true)
        var table = try profile.siteSettings()
        let own = try XCTUnwrap(table.overrides(for: "example.com"))
        XCTAssertEqual(own.javascript, .block)
        XCTAssertEqual(try XCTUnwrap(own.zoomPercent), 150, accuracy: 0.05)
        XCTAssertEqual(own.contentMode, .mobile)
        XCTAssertEqual(own.permissions, [.camera: true])
        // Reset removes the choices the apps know and the remembered permissions.
        try profile.resetSite(host: "example.com", origins: ["https://example.com", "http://example.com"])
        table = try profile.siteSettings()
        XCTAssertNil(table.overrides(for: "example.com"))
    }
}
