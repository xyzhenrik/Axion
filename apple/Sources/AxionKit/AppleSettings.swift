import Foundation

/// What a site that asks for a permission gets (`permissions.camera`, ...).
public enum PermissionDefault: String, Hashable, Sendable {
    /// WebKit shows the system's prompt.
    case ask
    /// Refused without a prompt.
    case block
}

/// The answer to a permission request after the settings and the site's own decision.
public enum PermissionDecision: Hashable, Sendable {
    /// Let WebKit ask the user (the system's prompt, as in Safari).
    case ask
    case allow
    case deny
}

/// Whether a page may open a window or tab by itself.
public enum PopupPolicy: Hashable, Sendable {
    /// The user (or the site's own choice) allows them.
    case allow
    /// The site's own choice blocks them.
    case block
    /// No decision of the user: Shields decides, and a window the user asked for with a click
    /// opens (the desktop's rule for `preferences.site.popups = block`).
    case shieldsDecide
}

/// The settings of the account's `config.toml` that change how the Apple apps' web views behave,
/// read in one go (on launch and after every change in Settings). Nothing here talks to WebKit:
/// `policy(for:)` maps the snapshot and a site's own choices to plain values
/// (`PagePolicy`), and the web view code applies those. A key that is missing or has another
/// type keeps its default.
///
/// The keys that only a part of the app reads (Shields, Downloads, the start page, the address
/// field) are in their own snapshots; `apple/docs-parity.md` lists every key and where it is read.
public struct AppleSettings: Equatable, Sendable {
    // Appearance
    /// `preferences.fonts.size`: the text size of pages (16 is normal; it scales the page).
    public var textSize = 16.0
    /// `preferences.fonts.minimum_size`: no text smaller than this many points (0: off).
    public var minimumFontSize = 0.0
    /// `preferences.accessibility.force_dark`: pages get the dark appearance (they follow it when
    /// they support `prefers-color-scheme`).
    public var darkPages = false

    // Tabs
    /// `tabs.open_links_in_background`: a link that opens a new tab does not switch to it.
    public var opensLinksInBackground = true

    // General
    /// `network.navigation_timeout_seconds`: a page that does not answer is given up after this
    /// many seconds (0: WebKit's own limit).
    public var navigationTimeout = 30.0

    // Trackpad and touch
    /// `input.swipe_navigation`: swipe from the edge to go back and forward.
    public var swipeNavigation = true
    /// `input.pinch_zoom`: pinch to zoom the page.
    public var pinchZoom = true

    // Search
    /// `address.suggest_history` and `address.suggest_bookmarks`: which sites the suggestion list
    /// draws from.
    public var suggestHistory = true
    public var suggestBookmarks = true
    /// `preferences.search_engines.keywords`: `keyword query` searches with that engine.
    public var searchKeywords = true

    // Privacy
    /// `security.send_gpc`: `navigator.globalPrivacyControl` is true for pages.
    public var sendsGPC = true
    /// `safe_browsing.enabled`: WebKit's own fraud and malware warning.
    public var warnsAboutDangerousSites = true
    /// `data.clear_cookies_on_quit`: cookies and website data are removed when the app quits
    /// (removed at the next start, which no page can tell apart).
    public var clearsWebsiteDataOnQuit = false

    /// `privacy.lock_private_with_device`: private tabs need Face ID, Touch ID or the device
    /// passcode (the account password on the Mac) to be shown (`PrivateLock`).
    public var locksPrivateTabs = false
    /// `privacy.lock_private_after_minutes`: how long the app may be in the background before
    /// the private tabs lock again (0: whenever it was in the background).
    public var lockPrivateAfterMinutes = 0

    // Advanced
    /// `devtools.enabled`: pages can be inspected (Safari's Develop menu).
    public var developerTools = true

    // Websites: what sites may do by default
    public var javascript = SiteChoice.allow
    public var images = SiteChoice.allow
    public var popups = SiteChoice.block
    public var autoplay = SiteChoice.allow
    public var cookies = SiteChoice.allow
    public var camera = PermissionDefault.ask
    public var microphone = PermissionDefault.ask
    public var location = PermissionDefault.ask
    /// `zoom.default_percent` and `zoom.remember_per_site`.
    public var zoomDefaultPercent = 100.0
    public var remembersZoomPerSite = true
    /// `shields.page_counter_update_ms`: a page's blocked counter reaches the chrome at most this
    /// often (seconds; 0: on every blocked request).
    public var pageCounterUpdateInterval = 0.25
    /// `shields.popup_notice_seconds`: the "Pop-up blocked" notice goes away by itself after this
    /// long (seconds; 0: it stays until it is answered or closed).
    public var popupNoticeSeconds = 8.0

    public init() {}

    /// From `AxionSettings.values()` (or any `[key: value]` map of the schema's keys).
    public init(values: [String: SchemaValue]) {
        func bool(_ key: String, _ current: Bool) -> Bool { values[key]?.boolValue ?? current }
        func number(_ key: String, _ current: Double) -> Double {
            guard let number = values[key]?.doubleValue, number.isFinite else { return current }
            return number
        }
        func choice(_ key: String, _ current: SiteChoice) -> SiteChoice {
            values[key]?.stringValue.flatMap(SiteChoice.init(rawValue:)) ?? current
        }
        func permission(_ key: String, _ current: PermissionDefault) -> PermissionDefault {
            values[key]?.stringValue.flatMap(PermissionDefault.init(rawValue:)) ?? current
        }
        textSize = min(max(number("preferences.fonts.size", textSize), 1), 200)
        minimumFontSize = max(number("preferences.fonts.minimum_size", minimumFontSize), 0)
        darkPages = bool("preferences.accessibility.force_dark", darkPages)
        opensLinksInBackground = bool("tabs.open_links_in_background", opensLinksInBackground)
        navigationTimeout = max(number("network.navigation_timeout_seconds", navigationTimeout), 0)
        locksPrivateTabs = bool("privacy.lock_private_with_device", locksPrivateTabs)
        lockPrivateAfterMinutes = Int(max(number("privacy.lock_private_after_minutes", 0), 0).rounded())
        swipeNavigation = bool("input.swipe_navigation", swipeNavigation)
        pinchZoom = bool("input.pinch_zoom", pinchZoom)
        suggestHistory = bool("address.suggest_history", suggestHistory)
        suggestBookmarks = bool("address.suggest_bookmarks", suggestBookmarks)
        searchKeywords = bool("preferences.search_engines.keywords", searchKeywords)
        sendsGPC = bool("security.send_gpc", sendsGPC)
        warnsAboutDangerousSites = bool("safe_browsing.enabled", warnsAboutDangerousSites)
        clearsWebsiteDataOnQuit = bool("data.clear_cookies_on_quit", clearsWebsiteDataOnQuit)
        developerTools = bool("devtools.enabled", developerTools)
        javascript = choice("preferences.site.javascript", javascript)
        images = choice("preferences.site.images", images)
        popups = choice("preferences.site.popups", popups)
        autoplay = choice("preferences.site.autoplay", autoplay)
        cookies = choice("preferences.site.cookies", cookies)
        camera = permission("permissions.camera", camera)
        microphone = permission("permissions.microphone", microphone)
        location = permission("permissions.location", location)
        zoomDefaultPercent = min(max(number("zoom.default_percent", zoomDefaultPercent), 25), 500)
        remembersZoomPerSite = bool("zoom.remember_per_site", remembersZoomPerSite)
        pageCounterUpdateInterval =
            max(number("shields.page_counter_update_ms", pageCounterUpdateInterval * 1000), 0) / 1000
        popupNoticeSeconds = max(number("shields.popup_notice_seconds", popupNoticeSeconds), 0)
    }

    /// WebKit starts media only after a tap when `autoplay` is blocked (the web view's
    /// configuration, so it is read when a tab's web view is made: open tabs keep theirs).
    public var requiresUserActionForPlayback: Bool { autoplay == .block }

    /// `WKWebView.pageZoom` for a zoom in percent: the text size scales the page on top of the
    /// zoom (16 is the normal size).
    public func pageScale(zoomPercent: Double) -> Double {
        min(max(zoomPercent / 100 * (textSize / 16), 0.25), 5)
    }

    /// The values a page gets: the settings, with the site's own choices on top.
    public func policy(for site: SiteOverrides?) -> PagePolicy {
        let overrides = site ?? SiteOverrides()
        let zoom = remembersZoomPerSite ? (overrides.zoomPercent ?? zoomDefaultPercent) : zoomDefaultPercent
        let scale = pageScale(zoomPercent: zoom)
        func decision(_ kind: SitePermissionKind, _ fallback: PermissionDefault) -> PermissionDecision {
            switch overrides.permissions[kind] {
            case true?: return .allow
            case false?: return .deny
            case nil: return fallback == .block ? .deny : .ask
            }
        }
        let popupChoice = overrides.popups ?? popups
        let popupPolicy: PopupPolicy
        if popupChoice == .allow {
            popupPolicy = .allow
        } else {
            popupPolicy = overrides.popups == nil ? .shieldsDecide : .block
        }
        return PagePolicy(
            pageZoom: scale, minimumFontSize: minimumFontSize,
            javaScriptEnabled: (overrides.javascript ?? javascript) == .allow,
            imagesBlocked: (overrides.images ?? images) == .block,
            cookiesBlocked: (overrides.cookies ?? cookies) == .block,
            popups: popupPolicy, contentMode: overrides.contentMode ?? .recommended,
            camera: decision(.camera, camera), microphone: decision(.microphone, microphone),
            location: decision(.geolocation, location), sendsGPC: sendsGPC)
    }
}

/// How one page is shown and what it may do: `AppleSettings.policy(for:)` of its site.
public struct PagePolicy: Equatable, Sendable {
    /// `WKWebView.pageZoom`.
    public var pageZoom: Double
    /// `WKPreferences.minimumFontSize`.
    public var minimumFontSize: Double
    /// `WKWebpagePreferences.allowsContentJavaScript`.
    public var javaScriptEnabled: Bool
    public var imagesBlocked: Bool
    public var cookiesBlocked: Bool
    public var popups: PopupPolicy
    /// `WKWebpagePreferences.preferredContentMode`.
    public var contentMode: SiteContentMode
    public var camera: PermissionDecision
    public var microphone: PermissionDecision
    /// Location: `ask` is the system's own prompt; `deny` makes the page's geolocation fail.
    public var location: PermissionDecision
    public var sendsGPC: Bool

    public init(
        pageZoom: Double = 1, minimumFontSize: Double = 0, javaScriptEnabled: Bool = true,
        imagesBlocked: Bool = false, cookiesBlocked: Bool = false, popups: PopupPolicy = .shieldsDecide,
        contentMode: SiteContentMode = .recommended, camera: PermissionDecision = .ask,
        microphone: PermissionDecision = .ask, location: PermissionDecision = .ask, sendsGPC: Bool = true
    ) {
        self.pageZoom = pageZoom
        self.minimumFontSize = minimumFontSize
        self.javaScriptEnabled = javaScriptEnabled
        self.imagesBlocked = imagesBlocked
        self.cookiesBlocked = cookiesBlocked
        self.popups = popups
        self.contentMode = contentMode
        self.camera = camera
        self.microphone = microphone
        self.location = location
        self.sendsGPC = sendsGPC
    }

    /// The part that decides which user scripts a page needs (the web view installs them again
    /// when this changes between two navigations).
    public var scriptKey: String {
        "gpc=\(sendsGPC),geo=\(location == .deny)"
    }
}

/// A content rule list for WebKit made from the sites' own choices: images and cookies, which
/// WebKit can only block through content blockers.
public struct SiteRuleList: Equatable, Sendable {
    /// `site-policy-images-<hash of the rules>`: a list already compiled under its name is reused.
    /// (Not prefixed `axion-`: Shields removes the old lists with that prefix.)
    public let identifier: String
    /// The rules as WebKit's JSON.
    public let json: String
}

public enum SiteRules {
    public enum Kind: String, Sendable {
        case images
        case cookies
    }

    /// The list that blocks `kind` as the default and the sites' choices say; nil when nothing
    /// is blocked anywhere.
    public static func list(kind: Kind, default fallback: SiteChoice, table: SiteSettingsTable) -> SiteRuleList? {
        let own: (SiteOverrides) -> SiteChoice? = { kind == .images ? $0.images : $0.cookies }
        var trigger: [String: Any] = ["url-filter": ".*"]
        if kind == .images { trigger["resource-type"] = ["image", "svg-document"] }
        switch fallback {
        case .allow:
            let blocked = table.hosts(where: own, is: .block)
            guard !blocked.isEmpty else { return nil }
            trigger["if-top-url"] = blocked.map(topURLPattern)
        case .block:
            let allowed = table.hosts(where: own, is: .allow)
            if !allowed.isEmpty { trigger["unless-top-url"] = allowed.map(topURLPattern) }
        }
        let action = kind == .images ? "block" : "block-cookies"
        let rules: [[String: Any]] = [["trigger": trigger, "action": ["type": action]]]
        guard let data = try? JSONSerialization.data(withJSONObject: rules, options: [.sortedKeys]) else {
            return nil
        }
        let json = String(decoding: data, as: UTF8.self)
        return SiteRuleList(identifier: "site-policy-\(kind.rawValue)-\(fnv1a(json))", json: json)
    }

    /// The rule's pattern for the pages of a site and its subdomains (the shape adblock-rust's
    /// own rules use, which WebKit's regular expression subset accepts).
    static func topURLPattern(_ host: String) -> String {
        let escaped = host.replacingOccurrences(of: ".", with: "\\.")
        let end = host.contains(":") ? "/" : "[:/]"
        return "^[^:]+://+([^:/]+\\.)?" + escaped + end
    }

    /// A short stable hash (FNV-1a, 64 bits) for list names.
    static func fnv1a(_ text: String) -> String {
        var hash: UInt64 = 0xcbf2_9ce4_8422_2325
        for byte in text.utf8 {
            hash ^= UInt64(byte)
            hash = hash &* 0x0000_0100_0000_01b3
        }
        return String(hash, radix: 16)
    }
}

/// The script that makes a page's geolocation fail like a refused permission (a site whose
/// location is blocked; WebKit has no per-site hook for it).
public enum PagePolicyScripts {
    /// `navigator.globalPrivacyControl` (the browser's "do not sell or share" signal). Runs in
    /// every frame at document start.
    public static let globalPrivacyControl = """
        (function () {
          try {
            Object.defineProperty(Navigator.prototype, 'globalPrivacyControl', {
              get: function () { return true; }, configurable: true, enumerable: true
            });
          } catch (e) {}
        })();
        """

    /// Geolocation answers with PERMISSION_DENIED (code 1) at once.
    public static let denyGeolocation = """
        (function () {
          try {
            var denied = { code: 1, message: 'User denied Geolocation',
              PERMISSION_DENIED: 1, POSITION_UNAVAILABLE: 2, TIMEOUT: 3 };
            var fail = function (success, error) {
              if (typeof error === 'function') { setTimeout(function () { error(denied); }, 0); }
            };
            var geo = {
              getCurrentPosition: fail,
              watchPosition: function (success, error) { fail(success, error); return 0; },
              clearWatch: function () {}
            };
            Object.defineProperty(Navigator.prototype, 'geolocation', {
              get: function () { return geo; }, configurable: true, enumerable: true
            });
          } catch (e) {}
        })();
        """
}

/// What a page that asks for the camera and/or the microphone gets.
public enum MediaCaptureDecision {
    /// One refusal refuses the request; it is allowed only when every kind it asks for is
    /// allowed; otherwise WebKit asks the user (the system's prompt, as in Safari).
    public static func decide(camera: Bool, microphone: Bool, policy: PagePolicy) -> PermissionDecision {
        var answers: [PermissionDecision] = []
        if camera { answers.append(policy.camera) }
        if microphone { answers.append(policy.microphone) }
        if answers.isEmpty || answers.contains(.deny) { return .deny }
        return answers.allSatisfy { $0 == .allow } ? .allow : .ask
    }
}

/// A search with a keyword: `w rust` with an engine whose keyword is `w` searches that engine.
public enum SearchKeyword {
    /// The engine's search address for `text`, or nil when `text` does not start with a keyword
    /// of one of `engines` followed by a space and a query.
    public static func address(for text: String, engines: [SearchEngine]) -> String? {
        let trimmed = text.trimmingCharacters(in: .whitespaces)
        guard let space = trimmed.firstIndex(of: " ") else { return nil }
        let word = trimmed[..<space].lowercased()
        let query = trimmed[trimmed.index(after: space)...].trimmingCharacters(in: .whitespaces)
        guard !word.isEmpty, !query.isEmpty,
            let engine = engines.first(where: { !$0.keyword.isEmpty && $0.keyword.lowercased() == word })
        else { return nil }
        let allowed = CharacterSet.urlQueryAllowed.subtracting(CharacterSet(charactersIn: "&+=#"))
        let encoded = query.addingPercentEncoding(withAllowedCharacters: allowed) ?? query
        return engine.url.replacingOccurrences(of: "{}", with: encoded)
    }
}
