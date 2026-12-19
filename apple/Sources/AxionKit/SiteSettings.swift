import AxionFFI
import Foundation

/// What a site may do: its own choice for JavaScript, images and the like (the desktop's
/// `allow` / `block` words in the profile's per-site table).
public enum SiteChoice: String, Hashable, Sendable, CaseIterable {
    case allow
    case block
}

/// The permissions a site can have a remembered decision for on Apple (the kinds' stable names
/// of the core: `camera`, `microphone`, `geolocation`).
public enum SitePermissionKind: String, Hashable, Sendable, CaseIterable {
    case camera
    case microphone
    case geolocation

    /// The key of the default in `config.toml` (`permissions.*`).
    public var settingsKey: String {
        switch self {
        case .camera: return "permissions.camera"
        case .microphone: return "permissions.microphone"
        case .geolocation: return "permissions.location"
        }
    }
}

/// How a page is shown: the system's choice for the device, or always the desktop or mobile
/// version of a site (`WKWebpagePreferences.preferredContentMode`).
public enum SiteContentMode: String, Hashable, Sendable, CaseIterable {
    case recommended
    case desktop
    case mobile
}

/// The keys of the profile's per-site table that the Apple apps use. The names are the
/// desktop's (`axion-app/src/settings/site_settings.rs`), so a site's choices are the same in
/// both browsers; `desktopSite` is Apple's own.
public enum SiteSettingKey {
    public static let javascript = "content.javascript"
    public static let images = "content.images"
    public static let popups = "content.popups"
    public static let autoplay = "content.autoplay"
    public static let cookies = "content.cookies"
    /// Chromium's zoom level (0 is 100 %, each step is x1.2), as the desktop stores it.
    public static let zoom = "zoom"
    /// `desktop` or `mobile`; no value: the system's choice. Apple only.
    public static let desktopSite = "content.desktop_site"
    /// The pair "always translate" holds for the site (`de>en`), as the desktop stores it.
    public static let translateAuto = "translate_auto"

    /// Every key `SiteOverrides` reads (the prefix scans of the table).
    public static let prefixes = ["content.", "zoom"]

    /// Every key "Reset for this site" removes.
    public static let all = [javascript, images, popups, autoplay, cookies, zoom, desktopSite, translateAuto]
}

/// One site's own choices; a nil field follows the default.
public struct SiteOverrides: Hashable, Sendable {
    public var javascript: SiteChoice?
    public var images: SiteChoice?
    public var popups: SiteChoice?
    public var autoplay: SiteChoice?
    public var cookies: SiteChoice?
    /// The zoom in percent (100 is normal).
    public var zoomPercent: Double?
    public var contentMode: SiteContentMode?
    /// Remembered permission decisions (true: allowed, false: refused).
    public var permissions: [SitePermissionKind: Bool]

    public init(
        javascript: SiteChoice? = nil, images: SiteChoice? = nil, popups: SiteChoice? = nil,
        autoplay: SiteChoice? = nil, cookies: SiteChoice? = nil, zoomPercent: Double? = nil,
        contentMode: SiteContentMode? = nil, permissions: [SitePermissionKind: Bool] = [:]
    ) {
        self.javascript = javascript
        self.images = images
        self.popups = popups
        self.autoplay = autoplay
        self.cookies = cookies
        self.zoomPercent = zoomPercent
        self.contentMode = contentMode
        self.permissions = permissions
    }

    /// The site has no choice of its own.
    public var isEmpty: Bool {
        javascript == nil && images == nil && popups == nil && autoplay == nil && cookies == nil
            && zoomPercent == nil && contentMode == nil && permissions.isEmpty
    }

    /// Reads a stored value (`content.javascript`...) into the field it belongs to. A value the
    /// field does not know is ignored (the desktop may store more).
    mutating func set(key: String, value: String) {
        switch key {
        case SiteSettingKey.javascript: javascript = SiteChoice(rawValue: value)
        case SiteSettingKey.images: images = SiteChoice(rawValue: value)
        case SiteSettingKey.popups: popups = SiteChoice(rawValue: value)
        case SiteSettingKey.autoplay: autoplay = SiteChoice(rawValue: value)
        case SiteSettingKey.cookies: cookies = SiteChoice(rawValue: value)
        case SiteSettingKey.zoom: zoomPercent = ZoomLevel.percent(storedLevel: value)
        case SiteSettingKey.desktopSite: contentMode = SiteContentMode(rawValue: value)
        default: break
        }
    }
}

/// The desktop stores a site's zoom as Chromium's zoom level.
public enum ZoomLevel {
    /// Each level is this much larger than the one before (`zoom.rs` of the desktop).
    static let base = 1.2

    /// The percent a stored level means (`1.0000` is 120 %); nil for text that is no number.
    public static func percent(storedLevel text: String) -> Double? {
        guard let level = Double(text.trimmingCharacters(in: .whitespaces)), level.isFinite else { return nil }
        let percent = pow(base, level) * 100
        return min(max(percent, 25), 500)
    }

    /// The level to store for a percent (`level_of_percent` of the desktop), four decimals.
    public static func storedLevel(percent: Double) -> String {
        let level = log(max(percent, 1) / 100) / log(base)
        return String(format: "%.4f", level)
    }
}

/// Every site's own choices, by site key (`example.com`), read from the profile.
public struct SiteSettingsTable: Equatable, Sendable {
    public private(set) var sites: [String: SiteOverrides]

    public init(sites: [String: SiteOverrides] = [:]) {
        self.sites = sites
    }

    /// From the stored rows (`(host, key, value)`) and the remembered permission decisions
    /// (`(origin, kind, allowed)`). A permission is stored by origin; the site it belongs to is
    /// the origin's host (a decision for `https://a.com` and `http://a.com` is read as one,
    /// the last listed wins).
    public init(values: [(host: String, key: String, value: String)], permissions: [(origin: String, kind: String, allowed: Bool)]) {
        var sites: [String: SiteOverrides] = [:]
        for row in values {
            sites[row.host, default: SiteOverrides()].set(key: row.key, value: row.value)
        }
        for permission in permissions {
            guard let kind = SitePermissionKind(rawValue: permission.kind),
                let host = SiteHost.key(ofOrigin: permission.origin)
            else { continue }
            sites[host, default: SiteOverrides()].permissions[kind] = permission.allowed
        }
        self.sites = sites.filter { !$0.value.isEmpty }
    }

    public func overrides(for host: String?) -> SiteOverrides? {
        host.flatMap { sites[$0] }
    }

    /// The sites that have any choice of their own matching the search text (`ListFilter`),
    /// sorted.
    public func configuredHosts(matching query: String = "") -> [String] {
        ListFilter.filter(sites.keys.sorted(), query: query) { [$0] }
    }

    /// The sites with an own choice for `keyPath`, sorted.
    public func hosts(where choice: (SiteOverrides) -> SiteChoice?, is wanted: SiteChoice) -> [String] {
        sites.filter { choice($0.value) == wanted }.map(\.key).sorted()
    }
}

/// Site keys of addresses and origins (the core's `site_host_of` rule, for code that has no
/// profile: tests and the rule lists).
public enum SiteHost {
    /// `https://www.Example.com:8080/x` is `example.com:8080` (http and https only).
    public static func key(of address: String) -> String? {
        guard let range = address.range(of: "://") else { return nil }
        let scheme = address[..<range.lowerBound].lowercased()
        guard scheme == "http" || scheme == "https" else { return nil }
        let rest = address[range.upperBound...]
        guard let authority = rest.split(omittingEmptySubsequences: false, whereSeparator: { "/?#".contains($0) }).first,
            let host = authority.split(separator: "@", omittingEmptySubsequences: false).last
        else { return nil }
        var lowered = host.lowercased()
        if lowered.hasPrefix("www.") { lowered.removeFirst(4) }
        return lowered.isEmpty ? nil : lowered
    }

    /// The same for an origin (`https://example.com`).
    public static func key(ofOrigin origin: String) -> String? { key(of: origin) }

    /// The origin of a page (`https://example.com:8080`), as the desktop stores permissions;
    /// nil for pages without a host.
    public static func origin(of address: String) -> String? {
        guard let components = URLComponents(string: address), let scheme = components.scheme?.lowercased(),
            scheme == "http" || scheme == "https", let host = components.host?.lowercased(), !host.isEmpty
        else { return nil }
        var origin = "\(scheme)://\(host)"
        if let port = components.port, port != (scheme == "https" ? 443 : 80) { origin += ":\(port)" }
        return origin
    }
}

extension AxionProfile {
    /// The site key of an address (the core decides: lower case, no `www.`); nil for pages
    /// without a host (the start page, files).
    public func siteKey(of address: String) -> String? {
        profile.siteHostOf(url: address)
    }

    /// Every site's own choices, with the remembered permission decisions.
    public func siteSettings() throws -> SiteSettingsTable {
        let values = try core { try profile.siteValues(prefix: "") }.map { (host: $0.host, key: $0.key, value: $0.value) }
        let permissions = try core { try profile.sitePermissions() }.map {
            (origin: $0.origin, kind: $0.kind, allowed: $0.allowed)
        }
        return SiteSettingsTable(values: values, permissions: permissions)
    }

    /// Gives a site its own value for `key` (nil: it follows the default again).
    public func setSiteValue(host: String, key: String, value: String?) throws {
        try core { try profile.setSiteValue(host: host, key: key, value: value) }
    }

    /// Removes every own choice of a site that the Apple apps know (and its remembered
    /// permissions for `origins`).
    public func resetSite(host: String, origins: [String]) throws {
        try core { try profile.clearSiteValues(host: host, keys: SiteSettingKey.all) }
        for origin in origins {
            for kind in SitePermissionKind.allCases {
                try core { try profile.setSitePermission(origin: origin, kind: kind.rawValue, allowed: nil) }
            }
        }
    }

    /// The pair the site is always translated by (`from` to `to`, language codes); nil: none.
    public func translateAuto(host: String) -> (from: String, to: String)? {
        let rows = (try? core { try profile.siteValues(prefix: SiteSettingKey.translateAuto) }) ?? []
        guard let row = rows.first(where: { $0.host == host && $0.key == SiteSettingKey.translateAuto }) else {
            return nil
        }
        return PageTranslationPolicy.parsePair(row.value)
    }

    /// Remembers a decision of a site for a permission (nil: forgets it).
    public func setSitePermission(origin: String, kind: SitePermissionKind, allowed: Bool?) throws {
        try core { try profile.setSitePermission(origin: origin, kind: kind.rawValue, allowed: allowed) }
    }
}
