import AxionKit
import Foundation
import WebKit

/// Owns the web views' `WKWebsiteDataStore`s.
///
/// - Normal tabs share ONE persistent store per account: `WKWebsiteDataStore(forIdentifier:)`
///   (macOS 14 / iOS 17) with the identifier kept in the profile folder
///   (`WebsiteDataStoreIdentifier`), so cookies, logins, local storage, IndexedDB and caches
///   survive tabs and launches, and accounts stay apart (each has its own profile folder).
/// - Private tabs share one non-persistent store per private session (a window's private
///   tabs); it is dropped when the last private tab closes (`resetPrivateSession`), so
///   nothing of it outlives the session.
/// - Without a profile folder (the profile could not be opened, tests) everything is
///   non-persistent: nothing is left behind.
@MainActor
public final class WebsiteDataManager {
    public let profileDirectory: URL?
    private var persistentStore: WKWebsiteDataStore?
    private var privateStore: WKWebsiteDataStore?

    public init(profileDirectory: URL?) {
        self.profileDirectory = profileDirectory
    }

    /// The store of the account's normal tabs.
    public var normalStore: WKWebsiteDataStore {
        if let persistentStore { return persistentStore }
        let store: WKWebsiteDataStore
        if let profileDirectory {
            store = WKWebsiteDataStore(forIdentifier: WebsiteDataStoreIdentifier.load(in: profileDirectory))
        } else {
            store = WKWebsiteDataStore.nonPersistent()
        }
        persistentStore = store
        return store
    }

    /// The store of the current private session (made when the first private tab opens).
    public var privateSessionStore: WKWebsiteDataStore {
        if let privateStore { return privateStore }
        let store = WKWebsiteDataStore.nonPersistent()
        privateStore = store
        return store
    }

    /// Ends the private session: the next private tab gets a fresh, empty store.
    public func resetPrivateSession() {
        privateStore = nil
    }

    // MARK: Clear Browsing Data

    /// Removes cookies/site data and/or cache of the normal store modified since `since` (nil:
    /// all of it).
    public func removeData(kinds: BrowsingDataKinds, since: Date?) async {
        let types = WebsiteDataTypeNames.types(for: kinds)
        guard !types.isEmpty else { return }
        await normalStore.removeData(ofTypes: types, modifiedSince: since ?? Date.distantPast)
    }

    // MARK: Website Data list

    /// Every site that stores something (cookies, storage, caches), by name.
    public func fetchSites() async -> [WebsiteDataSite] {
        let records = await normalStore.axionRecords(ofTypes: WKWebsiteDataStore.allWebsiteDataTypes())
        return WebsiteDataSite.merge(records.map { (name: $0.displayName, types: $0.dataTypes) })
    }

    /// Removes everything the site stores.
    public func remove(site: WebsiteDataSite) async {
        let records = await normalStore.axionRecords(ofTypes: WKWebsiteDataStore.allWebsiteDataTypes())
        let matching = records.filter { $0.displayName == site.name }
        guard !matching.isEmpty else { return }
        await normalStore.removeData(ofTypes: WKWebsiteDataStore.allWebsiteDataTypes(), for: matching)
    }

    // MARK: Quit

    /// `data.clear_cookies_on_quit`: removes all cookies and site data of the normal store. WebKit
    /// answers asynchronously and the app is going away, so the main run loop is spun (for at
    /// most `timeout` seconds) until the removal is done.
    public func clearOnQuit(timeout: TimeInterval = 3) {
        let done = DoneFlag()
        let types = WebsiteDataTypeNames.types(for: .cookiesAndSiteData)
        normalStore.removeData(ofTypes: types, modifiedSince: Date.distantPast) { done.value = true }
        let deadline = Date().addingTimeInterval(timeout)
        while !done.value, Date() < deadline {
            RunLoop.current.run(mode: .default, before: Date().addingTimeInterval(0.02))
        }
    }
}

/// A flag a WebKit completion handler sets.
private final class DoneFlag: @unchecked Sendable {
    nonisolated(unsafe) var value = false
}

extension WKWebsiteDataStore {
    /// The records of `types` as an async call (the `fetchDataRecords` of WebKit, named here
    /// for the manager's two uses).
    fileprivate func axionRecords(ofTypes types: Set<String>) async -> [WKWebsiteDataRecord] {
        await withCheckedContinuation { continuation in
            fetchDataRecords(ofTypes: types) { continuation.resume(returning: $0) }
        }
    }
}

/// "Clear Browsing Data": the core's history and download list plus the web views' data.
@MainActor
public final class BrowsingDataCleaner {
    private let profile: AxionProfile?
    private let websiteData: WebsiteDataManager
    private let onCleared: @MainActor () -> Void

    public init(profile: AxionProfile?, websiteData: WebsiteDataManager, onCleared: @escaping @MainActor () -> Void) {
        self.profile = profile
        self.websiteData = websiteData
        self.onCleared = onCleared
    }

    /// Clears `kinds` for `range`. Returns the first error's text (the rest still ran), nil when
    /// everything worked.
    @discardableResult
    public func clear(kinds: BrowsingDataKinds, range: ClearRange, now: Date = Date()) async -> String? {
        var failure: String?
        let since = range.startSeconds(now: now)
        if let profile {
            if kinds.contains(.history) {
                do { try profile.clearHistory(since: range.start(now: now)) } catch { failure = failure ?? error.localizedDescription }
            }
            if kinds.contains(.downloads) {
                do { try profile.clearDownloads(since: since) } catch { failure = failure ?? error.localizedDescription }
            }
        }
        await websiteData.removeData(kinds: kinds, since: range.start(now: now))
        onCleared()
        return failure
    }
}
