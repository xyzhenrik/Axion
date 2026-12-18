import AxionKit
import Foundation

/// The iPhone's bottom bar (`layout.phone_bar_style`): one compact capsule, or Safari's large
/// bar with the address on its own capsule and a row of buttons below it.
public enum PhoneBarStyle: String, Equatable, Sendable, CaseIterable {
    case compact
    case large

    /// An unknown or missing value is the default, compact.
    public init(setting: String?) {
        self = PhoneBarStyle(rawValue: setting ?? "") ?? .compact
    }
}

/// The settings that shape the address field (`address.*` and `layout.phone_bar_style`), read
/// from the core's schema values; the defaults are the schema's.
public struct AddressBarOptions: Equatable, Sendable {
    /// `address.recent_searches`: remember searches and list them ("Recent Searches").
    public var recentSearches = true
    /// `address.recent_searches_max`: how many are remembered (and listed).
    public var recentSearchesMax = 25
    /// `address.suggest_per_section`: rows of a suggestion section (the matching recent
    /// searches while typing, the recently visited sites on an empty field).
    public var suggestPerSection = 3
    /// `address.suggest_history` and `address.suggest_bookmarks`: whether the list draws from
    /// the visited pages and the bookmarks.
    public var suggestHistory = true
    public var suggestBookmarks = true
    /// `address.voice_input`: the microphone button.
    public var voiceInput = true
    /// `address.voice_silence_seconds`: voice search ends after this much silence.
    public var voiceSilence: TimeInterval = 1.5
    /// `address.voice_start_timeout_seconds`: voice search gives up if nothing is said.
    public var voiceStartTimeout: TimeInterval = 6
    /// `layout.phone_bar_style`.
    public var phoneBarStyle = PhoneBarStyle.compact
    /// `layout.phone_bar_*`: when the iPhone's bottom bar shrinks and expands while scrolling.
    public var barScroll = BarScrollOptions()

    public init() {}

    /// Reads the keys through `value` (a settings model's `value(_:)`); a missing or mistyped
    /// key keeps its default.
    public init(value: (String) -> SchemaValue?) {
        if let on = value("address.recent_searches")?.boolValue { recentSearches = on }
        if let max = value("address.recent_searches_max")?.intValue { recentSearchesMax = Int(clamping: max) }
        if let rows = value("address.suggest_per_section")?.intValue { suggestPerSection = Int(clamping: rows) }
        if let on = value("address.voice_input")?.boolValue { voiceInput = on }
        if let on = value("address.suggest_history")?.boolValue { suggestHistory = on }
        if let on = value("address.suggest_bookmarks")?.boolValue { suggestBookmarks = on }
        if let seconds = value("address.voice_silence_seconds")?.doubleValue, seconds > 0 {
            voiceSilence = seconds
        }
        if let seconds = value("address.voice_start_timeout_seconds")?.doubleValue, seconds > 0 {
            voiceStartTimeout = seconds
        }
        phoneBarStyle = PhoneBarStyle(setting: value("layout.phone_bar_style")?.stringValue)
        barScroll = BarScrollOptions(value: value)
    }
}

/// What the suggestion list shows under (or above the keyboard of) the address field. Pure
/// logic: the views map a section's `Kind` to its title and a row to its picture.
///
/// An empty field lists the recent searches and the recently visited sites; typed text lists
/// "search for it", the recent searches that match, then the core's hits (Top Hit, Bookmarks,
/// History).
public struct SuggestionPlan: Equatable, Sendable {
    public enum Kind: Hashable, Sendable {
        case recentSearches
        case searchFor
        case topHit
        case bookmarks
        case history
        case recentlyVisited
    }

    public enum Row: Hashable, Identifiable, Sendable {
        /// A remembered search (a magnifier, and an arrow that puts it into the field).
        case recentSearch(String)
        /// Search for what was typed (a magnifier).
        case search(String)
        /// A site: its real icon, title and address.
        case site(SearchResult)
        /// Open the typed address as it is (shown when no known site matches it).
        case open(String)

        public var id: String {
            switch self {
            case .recentSearch(let text): return "recent|\(text)"
            case .search(let text): return "search|\(text)"
            case .site(let hit): return hit.id
            case .open(let text): return "open|\(text)"
            }
        }
    }

    public struct Section: Hashable, Identifiable, Sendable {
        public let kind: Kind
        public let rows: [Row]
        public var id: Kind { kind }
    }

    /// The non-empty sections, in the order shown.
    public let sections: [Section]

    public var isEmpty: Bool { sections.isEmpty }

    /// `query` is what the user typed (empty while the field only has focus); `recents` the
    /// remembered searches, newest first; `hits` the core's "search everything" for `query`;
    /// `history` the recently visited pages, newest first.
    public static func make(
        query: String, recents: [String], hits: [SearchResult], history: [HistoryItem],
        options: AddressBarOptions
    ) -> SuggestionPlan {
        let text = query.trimmingCharacters(in: .whitespacesAndNewlines)
        let perSection = max(options.suggestPerSection, 1)
        // The sources the user switched off give no rows (the first hit may be one of them).
        let hits = hits.filter {
            switch $0.kind {
            case .history: return options.suggestHistory
            case .bookmark: return options.suggestBookmarks
            default: return true
            }
        }
        let history = options.suggestHistory ? history : []
        var sections: [Section] = []
        func add(_ kind: Kind, _ rows: [Row]) {
            if !rows.isEmpty { sections.append(Section(kind: kind, rows: rows)) }
        }
        if text.isEmpty {
            if options.recentSearches {
                add(.recentSearches, recents.prefix(max(options.recentSearchesMax, 0)).map(Row.recentSearch))
            }
            // One row per site: a site's pages collapse into its most recent one.
            let visited = history.map {
                SearchResult(kind: .history, title: $0.title, url: $0.url, detail: "", score: 0)
            }
            add(.recentlyVisited, collapsingSites(visited).prefix(perSection).map(Row.site))
        } else {
            if case .search(let search)? = AddressInput.parse(text) { add(.searchFor, [.search(search)]) }
            if options.recentSearches {
                let matches = recents.filter {
                    $0.localizedCaseInsensitiveContains(text) && $0.caseInsensitiveCompare(text) != .orderedSame
                }
                add(.recentSearches, matches.prefix(perSection).map(Row.recentSearch))
            }
            if let top = hits.first {
                add(.topHit, [.site(top)])
            } else if case .url? = AddressInput.parse(text) {
                // No known site matches the address: it can still be opened.
                add(.topHit, [.open(text)])
            }
            let rest = hits.dropFirst()
            add(.bookmarks, rest.filter { $0.kind == .bookmark }.map(Row.site))
            // Visited pages of one site are one row, and not again what the Top Hit already is.
            let topSite = hits.first.flatMap { SiteKey.key(of: $0.url) }
            let pages = collapsingSites(rest.filter { $0.kind == .history })
                .filter { topSite == nil || SiteKey.key(of: $0.url) != topSite }
            add(.history, pages.map(Row.site))
        }
        return SuggestionPlan(sections: sections)
    }
}

extension SuggestionPlan {
    /// One entry per site, in the order of the first page of each site (the most recent, or the
    /// best match, comes first). The entry kept is the site's own front page when the list has
    /// it, else the first (most recent) page of the site, so `mangoclient.com` and
    /// `mangoclient.com/blog/post` become a single row. Addresses without a host (files, the
    /// start page) are never merged.
    public static func collapsingSites(_ hits: [SearchResult]) -> [SearchResult] {
        var order: [String] = []
        var chosen: [String: SearchResult] = [:]
        for hit in hits {
            let key = SiteKey.key(of: hit.url) ?? "url|\(hit.url)"
            if let current = chosen[key] {
                if !SiteKey.isFrontPage(current.url), SiteKey.isFrontPage(hit.url) { chosen[key] = hit }
            } else {
                order.append(key)
                chosen[key] = hit
            }
        }
        return order.compactMap { chosen[$0] }
    }
}

/// What makes two addresses the same site in the suggestion list.
public enum SiteKey {
    /// The host without `www.`, lower case, plus a port that is not the scheme's default; nil for
    /// an address without a host.
    public static func key(of address: String) -> String? {
        guard let components = URLComponents(string: address),
            let scheme = components.scheme?.lowercased(), scheme == "http" || scheme == "https",
            var host = components.host?.lowercased(), !host.isEmpty
        else { return nil }
        if host.hasPrefix("www.") { host.removeFirst(4) }
        if let port = components.port, port != (scheme == "https" ? 443 : 80) { host += ":\(port)" }
        return host
    }

    /// The address is the site's front page (no path, query or fragment).
    public static func isFrontPage(_ address: String) -> Bool {
        guard let components = URLComponents(string: address) else { return false }
        return (components.path.isEmpty || components.path == "/") && components.query == nil
            && components.fragment == nil
    }

    /// What a site row shows under its title: the site's name (`mangoclient.com`), or the whole
    /// address when it has no host.
    public static func label(of address: String) -> String {
        guard let key = key(of: address) else { return address }
        return key
    }
}

extension BrowserModel {
    /// The list for the address field's current text (typed text only: the page's own address,
    /// shown while the field merely has focus, is not a query). A private tab shows no recent
    /// searches or visited sites.
    public var suggestionPlan: SuggestionPlan {
        let privateTab = selectedTab?.isPrivate == true
        return SuggestionPlan.make(
            query: addressTyped ? addressText : "",
            recents: privateTab ? [] : recentSearches,
            hits: suggestions,
            history: privateTab ? [] : history,
            options: addressBar)
    }

    /// The popover list (Mac, iPad) is shown: the field is being edited and there is something
    /// to list.
    public var showsSuggestions: Bool {
        isEditingAddress && !suggestionPlan.isEmpty
    }

    /// The iPhone's full-screen suggestions surface is shown: the whole time the field is being
    /// edited, even with nothing to list (an empty profile), so the start page or the page never
    /// shows through above the keyboard.
    public var showsSuggestionsSurface: Bool {
        isEditingAddress
    }

    /// Reads the address field's settings from the core's schema values.
    public func applyAddressBarSettings(_ value: (String) -> SchemaValue?) {
        addressBar = AddressBarOptions(value: value)
        if !addressBar.recentSearches { recentSearches = [] }
    }

    /// Loads the remembered searches from the profile (empty while they are switched off).
    public func loadRecentSearches() {
        guard let profile, addressBar.recentSearches else {
            recentSearches = []
            return
        }
        recentSearches = (try? profile.recentSearches(limit: addressBar.recentSearchesMax)) ?? []
    }

    /// Searches for `query` (a recent search or a typed one).
    public func search(_ query: String) {
        addressText = query
        submitAddress()
    }

    /// Puts a recent search into the field to edit it (the row's arrow) and lists matches.
    public func useInField(_ query: String) {
        addressText = query
        isEditingAddress = true
        addressEdited()
    }

    /// "Clear All": forgets every recent search.
    public func clearRecentSearches() {
        recentSearches = []
        do {
            try profile?.clearRecentSearches()
        } catch {
            errorMessage = error.localizedDescription
        }
    }

    /// Remembers a search the user submitted (not in a private tab, not while switched off).
    func rememberSearch(_ query: String) {
        guard let profile, addressBar.recentSearches, selectedTab?.isPrivate != true else { return }
        do {
            try profile.addRecentSearch(query)
            loadRecentSearches()
        } catch {
            errorMessage = error.localizedDescription
        }
    }
}
