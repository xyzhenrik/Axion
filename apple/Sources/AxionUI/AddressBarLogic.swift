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
    /// `address.inline_autocomplete`: complete the typed host from the history and bookmarks.
    public var inlineAutocomplete = true
    /// `address.private_suggest_history`: a private tab uses the history too (else bookmarks only).
    public var privateSuggestHistory = false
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
        if let on = value("address.inline_autocomplete")?.boolValue { inlineAutocomplete = on }
        if let on = value("address.private_suggest_history")?.boolValue { privateSuggestHistory = on }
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

/// Inline completion of the typed address (Safari, Chrome and the Linux desktop's
/// `Store::autocomplete`): `mango` becomes `mango|client.com`, the added part selected.
///
/// Rules: only at the start of a host (also right after `www.`), never inside a word, so
/// `client` does not complete to `mangoclient.com`; the text keeps the user's own spelling and
/// gets only the missing end; never once the text has a space (that is a search); a host-only
/// text (no `/`) completes to a host, a text with a path completes to the page. The first
/// candidate that fits wins, so callers pass the most visited / most recent first.
public enum InlineCompletion {
    /// The whole address the field should show, or nil when nothing completes `typed`.
    public static func complete(typed: String, candidates: [String]) -> String? {
        guard !typed.isEmpty, !typed.contains(where: \.isWhitespace) else { return nil }
        // A typed scheme is kept as typed and not matched against the candidate's.
        let lower = typed.lowercased()
        var prefixLength = 0
        for scheme in ["https://", "http://"] where lower.hasPrefix(scheme) {
            prefixLength = scheme.count
        }
        let typedRest = String(typed.dropFirst(prefixLength))
        guard !typedRest.isEmpty else { return nil }
        let hostOnly = !typedRest.contains("/")
        let wantsWWW = typedRest.lowercased().hasPrefix("www.")
        for candidate in candidates {
            guard let bare = bareAddress(candidate, keepingWWW: wantsWWW, hostOnly: hostOnly) else { continue }
            if bare.count > typedRest.count, bare.lowercased().hasPrefix(typedRest.lowercased()) {
                return String(typed.prefix(prefixLength)) + typedRest + bare.dropFirst(typedRest.count)
            }
        }
        return nil
    }

    /// The candidate without scheme (and without `www.` unless typed), query and fragment, and
    /// without a trailing slash; only its host when `hostOnly`.
    static func bareAddress(_ address: String, keepingWWW: Bool, hostOnly: Bool) -> String? {
        var text = address
        guard let schemeEnd = text.range(of: "://") else { return nil }
        let scheme = text[..<schemeEnd.lowerBound].lowercased()
        guard scheme == "http" || scheme == "https" else { return nil }
        text = String(text[schemeEnd.upperBound...])
        if let cut = text.firstIndex(where: { $0 == "?" || $0 == "#" }) { text = String(text[..<cut]) }
        if !keepingWWW, text.lowercased().hasPrefix("www.") { text.removeFirst(4) }
        if hostOnly, let slash = text.firstIndex(of: "/") { text = String(text[..<slash]) }
        while text.hasSuffix("/") { text.removeLast() }
        // Credentials in an address are never completed.
        return text.isEmpty || text.contains("@") ? nil : text
    }

    /// Whether the text change is the user typing forward: it grew from `previous` (what the
    /// user typed, without a completion) by appending. Deleting, replacing and mid-text edits
    /// do not complete, so Backspace removes the completion first and stays out of the way.
    public static func isTypingForward(from previous: String, to text: String) -> Bool {
        text.count > previous.count && text.hasPrefix(previous)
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
            query: addressTyped ? (completedFrom ?? addressText) : "",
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

/// The iPad toolbar's layout rules: every glass capsule is as tall as the address field, and
/// the full layout keeps the field exactly in the middle of the bar (the same room on both
/// sides), so nothing overlaps at any width. Narrow windows use the compact layout.
public enum PadToolbarLayout {
    public enum Tier: Equatable, Sendable {
        /// Sidebar toggle, Home, Back/Forward | the field, centred | Share, New Tab and the tab
        /// overview in one bubble (the tab overview right-most).
        case full
        /// Back/Forward, the field, the tab overview and More (Home, Share, New Tab, Bookmark ...).
        case compact
    }

    /// The height of the field and of the toolbar's buttons (points).
    public static let capsuleHeight: CGFloat = 44
    public static let minAddressWidth: CGFloat = 160
    public static let maxAddressWidth: CGFloat = 680
    /// Below this column width the compact layout is used.
    public static let fullMinWidth: CGFloat = 760
    /// The room each side of the full layout's field keeps free: the sidebar toggle, Home and the
    /// Back/Forward bubble on the left are the wider side.
    public static let sideReserve: CGFloat = 250
    /// What the compact layout's other items take altogether.
    public static let compactReserve: CGFloat = 300

    /// `detailWidth`: the width of the column the toolbar is in.
    public static func tier(detailWidth: CGFloat) -> Tier {
        detailWidth >= fullMinWidth ? .full : .compact
    }

    /// What the field gets. Full: the width minus the same reserve on both sides, so the field is
    /// centred; compact: the width minus what the other items need.
    public static func addressWidth(detailWidth: CGFloat) -> CGFloat {
        let reserved: CGFloat =
            switch tier(detailWidth: detailWidth) {
            case .full: sideReserve * 2
            case .compact: compactReserve
            }
        return min(max(detailWidth - reserved, minAddressWidth), maxAddressWidth)
    }

    /// The tab bar shows from the second tab (Safari); a single tab has none.
    public static func showsTabBar(tabCount: Int) -> Bool {
        tabCount > 1
    }
}

/// Which small buttons the address field shows, and how (pure rules; the view draws them).
public struct AddressFieldIcons: Equatable, Sendable {
    /// The speaker left of the lock: shown while the tab plays sound or is muted (the
    /// desktop's `tabs.show_audio_indicator` rule, `TabItem.showsSpeaker`).
    public enum Speaker: Equatable, Sendable {
        /// Sound plays: `speaker.wave.2.fill`, waves animated.
        case playing
        /// Muted (playing or not): `speaker.slash.fill`.
        case muted

        public var symbol: String { self == .playing ? "speaker.wave.2.fill" : "speaker.slash.fill" }
    }

    public var speaker: Speaker?
    /// "Add to Playlist" (left of Reload): the page has playable media. `playlistAdded` draws its checkmark.
    public var showsPlaylistAdd: Bool
    public var playlistAdded: Bool
    public var showsReload: Bool

    public var playlistSymbol: String { playlistAdded ? "checkmark" : "text.badge.plus" }

    /// `editing`: the field has focus (the buttons make room for the text and the microphone).
    public static func make(
        page: PageState, isStartPage: Bool, editing: Bool, showsAudioIndicator: Bool, canAddToPlaylist: Bool,
        inPlaylist: Bool, reloadAvailable: Bool
    ) -> AddressFieldIcons {
        let speaker: Speaker? =
            !showsAudioIndicator || editing || isStartPage ? nil
            : page.isMuted ? .muted
            : page.isPlayingAudio ? .playing : nil
        let playlist = !editing && !isStartPage && canAddToPlaylist
        return AddressFieldIcons(
            speaker: speaker, showsPlaylistAdd: playlist, playlistAdded: playlist && inPlaylist,
            showsReload: !editing && reloadAvailable)
    }
}
