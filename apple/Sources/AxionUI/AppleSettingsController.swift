import AxionKit
import Foundation
import Observation
import WebKit

/// The account's settings as the web views need them: the `AppleSettings` snapshot of
/// `config.toml`, every site's own choices (the profile's per-site table, the same one the
/// desktop browser uses) and the content rule lists made from them (images and cookies, which
/// WebKit can only block that way). One per profile and process, shared by the windows.
///
/// `reload()` reads everything again; the app calls it after Settings saved a change
/// (`settingsChanged()` of the Mac app and `MobileSession`) and the controller tells every
/// registered page host to apply the new values.
@MainActor
@Observable
public final class AppleSettingsController {
    public private(set) var settings = AppleSettings()
    public private(set) var sites = SiteSettingsTable()
    /// Goes up whenever the snapshot, the sites or the compiled lists changed.
    public private(set) var generation = 0
    /// Every engine a keyword can name: Axion's own and the user's.
    public private(set) var searchEngines: [SearchEngine] = []
    /// The compiled lists for images and cookies (empty: nothing is blocked by them).
    public private(set) var ruleLists: [WKContentRuleList] = []

    @ObservationIgnored private let profile: AxionProfile?
    @ObservationIgnored private var configStore: AxionSettings?
    @ObservationIgnored private var hosts = NSHashTable<AnyObject>.weakObjects()
    @ObservationIgnored private var wantedLists: [String] = []
    @ObservationIgnored private var compiled: [String: WKContentRuleList] = [:]
    @ObservationIgnored private var compileTask: Task<Void, Never>?
    /// Website data is removed once per launch, before the first page loads.
    @ObservationIgnored private var clearedAtLaunch = false

    private static var shared: [String: AppleSettingsController] = [:]

    /// The controller of `profile` (one per profile directory); nil `profile` gives one with the
    /// default settings.
    public static func controller(for profile: AxionProfile?) -> AppleSettingsController {
        guard let profile else { return AppleSettingsController(profile: nil) }
        let key = profile.profileDirectory.path
        if let existing = shared[key] { return existing }
        let made = AppleSettingsController(profile: profile)
        shared[key] = made
        return made
    }

    public init(profile: AxionProfile?) {
        self.profile = profile
        configStore = profile.flatMap { try? AxionSettings(configDirectory: $0.configDirectory) }
        reload()
    }

    // MARK: Reading

    /// Reads `config.toml` and the sites' choices again and tells the page hosts.
    public func reload() {
        if let configStore {
            _ = try? configStore.reload()
            let values = configStore.values()
            let next = AppleSettings(values: values)
            if next != settings { settings = next }
            searchEngines = SearchEngines.builtin() + SearchEngines.engines(in: values[SearchEngines.customKey])
        }
        if let profile, let table = try? profile.siteSettings(), table != sites { sites = table }
        clearWebsiteDataIfAsked()
        refreshRuleLists()
        notifyHosts()
    }

    /// `data.clear_cookies_on_quit`: the data of the last run is removed at the next launch,
    /// before a page loads (a quit cannot wait for WebKit to finish removing).
    private func clearWebsiteDataIfAsked() {
        guard !clearedAtLaunch else { return }
        clearedAtLaunch = true
        guard settings.clearsWebsiteDataOnQuit else { return }
        // The store the pages use: the account's own (found by the identifier saved in its
        // profile folder), not WebKit's shared default store.
        WebsiteDataManager(profileDirectory: profile?.profileDirectory).normalStore.removeData(
            ofTypes: WKWebsiteDataStore.allWebsiteDataTypes(), modifiedSince: .distantPast
        ) {}
    }

    // MARK: What a page gets

    /// The values for the page at `url` (the defaults for an address without a host).
    public func policy(for url: URL?) -> PagePolicy {
        settings.policy(for: overrides(for: url))
    }

    /// The values for a site key (`example.com`).
    public func policy(forSite key: String?) -> PagePolicy {
        settings.policy(for: key.flatMap { sites.overrides(for: $0) })
    }

    /// A site's own choices (nil: it has none).
    public func overrides(for url: URL?) -> SiteOverrides? {
        guard let url, let key = SiteHost.key(of: url.absoluteString) else { return nil }
        return sites.overrides(for: key)
    }

    // MARK: Changing a site

    /// Gives a site its own choice (nil: it follows the default again). Returns whether the
    /// open page has to load again for it to show (JavaScript, images and cookies are applied
    /// to loads; zoom and permissions are not).
    @discardableResult
    public func setChoice(_ key: String, _ choice: SiteChoice?, site: String) -> Bool {
        store(site: site, key: key, value: choice?.rawValue)
        return key != SiteSettingKey.popups
    }

    /// A site's zoom in percent (nil: the default again).
    public func setZoom(percent: Double?, site: String) {
        store(site: site, key: SiteSettingKey.zoom, value: percent.map(ZoomLevel.storedLevel(percent:)))
    }

    /// The desktop or mobile version of a site (nil: the system's choice).
    public func setContentMode(_ mode: SiteContentMode?, site: String) {
        store(site: site, key: SiteSettingKey.desktopSite, value: mode.flatMap { $0 == .recommended ? nil : $0.rawValue })
    }

    /// A remembered decision for a permission of a site (nil: ask again).
    public func setPermission(_ kind: SitePermissionKind, allowed: Bool?, origin: String) {
        do {
            try profile?.setSitePermission(origin: origin, kind: kind, allowed: allowed)
        } catch {
            lastError = error.localizedDescription
        }
        reload()
    }

    /// Removes every own choice of a site.
    public func reset(site: String, origins: [String]) {
        do {
            try profile?.resetSite(host: site, origins: origins)
        } catch {
            lastError = error.localizedDescription
        }
        reload()
    }

    /// The last write that failed (shown by the sheet).
    public var lastError: String? = nil

    private func store(site: String, key: String, value: String?) {
        do {
            try profile?.setSiteValue(host: site, key: key, value: value)
            lastError = nil
        } catch {
            lastError = error.localizedDescription
        }
        reload()
    }

    // MARK: Hosts

    func register(_ host: WebKitPageHost) {
        hosts.add(host)
    }

    private func notifyHosts() {
        generation += 1
        for case let host as WebKitPageHost in hosts.allObjects {
            host.applyPolicy()
        }
    }

    // MARK: Rule lists

    private func refreshRuleLists() {
        let lists = [
            SiteRules.list(kind: .images, default: settings.images, table: sites),
            SiteRules.list(kind: .cookies, default: settings.cookies, table: sites),
        ].compactMap { $0 }
        let ids = lists.map(\.identifier)
        guard ids != wantedLists else { return }
        wantedLists = ids
        compileTask?.cancel()
        guard !lists.isEmpty else {
            ruleLists = []
            compiled = [:]
            removeStaleLists(keeping: [])
            return
        }
        compileTask = Task { [weak self] in
            guard let store = Self.ruleStore else { return }
            var made: [String: WKContentRuleList] = [:]
            for list in lists {
                if let known = self?.compiled[list.identifier] {
                    made[list.identifier] = known
                } else if let found = await Self.lookUp(list.identifier, in: store) {
                    made[list.identifier] = found
                } else if let fresh = await Self.compile(list, in: store) {
                    made[list.identifier] = fresh
                }
            }
            guard !Task.isCancelled, let self else { return }
            self.compiled = made
            self.ruleLists = ids.compactMap { made[$0] }
            self.notifyHosts()
            self.removeStaleLists(keeping: Set(ids))
        }
    }

    /// Lists of earlier choices are not needed any more.
    private func removeStaleLists(keeping: Set<String>) {
        guard let store = Self.ruleStore else { return }
        Task {
            for id in await Self.availableIdentifiers(in: store)
            where id.hasPrefix("site-policy-") && !keeping.contains(id) {
                await Self.remove(id, in: store)
            }
        }
    }

    /// (The store's own type is not optional in every SDK; a variable of the optional type reads
    /// the same in both.)
    private static var ruleStore: WKContentRuleListStore? {
        let store: WKContentRuleListStore? = WKContentRuleListStore.default()
        return store
    }

    private static func lookUp(_ identifier: String, in store: WKContentRuleListStore) async -> WKContentRuleList? {
        await withCheckedContinuation { (continuation: CheckedContinuation<WKContentRuleList?, Never>) in
            store.lookUpContentRuleList(forIdentifier: identifier) { list, _ in
                continuation.resume(returning: list)
            }
        }
    }

    private static func compile(_ list: SiteRuleList, in store: WKContentRuleListStore) async -> WKContentRuleList? {
        await withCheckedContinuation { (continuation: CheckedContinuation<WKContentRuleList?, Never>) in
            store.compileContentRuleList(forIdentifier: list.identifier, encodedContentRuleList: list.json) { made, _ in
                continuation.resume(returning: made)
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
}

/// A window a page asked for that was not opened (the site's own choice or Shields blocked it):
/// the notice offers to open it anyway and to allow the site's pop-ups.
public struct BlockedPopup: Equatable, Sendable, Identifiable {
    public let id = UUID()
    /// The site that asked (`example.com`).
    public let site: String
    public let url: URL

    public init(site: String, url: URL) {
        self.site = site
        self.url = url
    }
}

/// A page host that can ask the window to open a link in a new tab (the page host of WebKit
/// does; hosts of tests do not).
@MainActor
public protocol WindowOpeningHost: PageHost {
    /// The page opened a window (a link with `target=_blank`, `window.open` after a click) the
    /// settings allow: the tab opens it. The first argument is the address, the second the
    /// address of the page that opened it.
    var onOpenWindow: ((URL, URL?) -> Void)? { get set }
    /// The page asked for a window that was blocked.
    var onBlockedPopup: ((URL, URL?) -> Void)? { get set }
}
