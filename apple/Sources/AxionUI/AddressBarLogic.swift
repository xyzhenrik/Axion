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
    /// `address.voice_input`: the microphone button.
    public var voiceInput = true
    /// `address.voice_silence_seconds`: voice search ends after this much silence.
    public var voiceSilence: TimeInterval = 1.5
    /// `address.voice_start_timeout_seconds`: voice search gives up if nothing is said.
    public var voiceStartTimeout: TimeInterval = 6
    /// `layout.phone_bar_style`.
    public var phoneBarStyle = PhoneBarStyle.compact

    public init() {}

    /// Reads the keys through `value` (a settings model's `value(_:)`); a missing or mistyped
    /// key keeps its default.
    public init(value: (String) -> SchemaValue?) {
        if let on = value("address.recent_searches")?.boolValue { recentSearches = on }
        if let max = value("address.recent_searches_max")?.intValue { recentSearchesMax = Int(clamping: max) }
        if let rows = value("address.suggest_per_section")?.intValue { suggestPerSection = Int(clamping: rows) }
        if let on = value("address.voice_input")?.boolValue { voiceInput = on }
        if let seconds = value("address.voice_silence_seconds")?.doubleValue, seconds > 0 {
            voiceSilence = seconds
        }
        if let seconds = value("address.voice_start_timeout_seconds")?.doubleValue, seconds > 0 {
            voiceStartTimeout = seconds
        }
        phoneBarStyle = PhoneBarStyle(setting: value("layout.phone_bar_style")?.stringValue)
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

        public var id: String {
            switch self {
            case .recentSearch(let text): return "recent|\(text)"
            case .search(let text): return "search|\(text)"
            case .site(let hit): return hit.id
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
        var sections: [Section] = []
        func add(_ kind: Kind, _ rows: [Row]) {
            if !rows.isEmpty { sections.append(Section(kind: kind, rows: rows)) }
        }
        if text.isEmpty {
            if options.recentSearches {
                add(.recentSearches, recents.prefix(max(options.recentSearchesMax, 0)).map(Row.recentSearch))
            }
            add(
                .recentlyVisited,
                history.prefix(perSection).map {
                    Row.site(SearchResult(kind: .history, title: $0.title, url: $0.url, detail: "", score: 0))
                })
        } else {
            if case .search(let search)? = AddressInput.parse(text) { add(.searchFor, [.search(search)]) }
            if options.recentSearches {
                let matches = recents.filter {
                    $0.localizedCaseInsensitiveContains(text) && $0.caseInsensitiveCompare(text) != .orderedSame
                }
                add(.recentSearches, matches.prefix(perSection).map(Row.recentSearch))
            }
            if let top = hits.first { add(.topHit, [.site(top)]) }
            let rest = hits.dropFirst()
            add(.bookmarks, rest.filter { $0.kind == .bookmark }.map(Row.site))
            add(.history, rest.filter { $0.kind == .history }.map(Row.site))
        }
        return SuggestionPlan(sections: sections)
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

    /// The list is shown: the field is being edited and there is something to list.
    public var showsSuggestions: Bool {
        isEditingAddress && !suggestionPlan.isEmpty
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
