import Foundation

/// The one rule every list search follows (History, Bookmarks, Downloads, Reading List,
/// Playlist, Website Data, Website Settings, the tab overview): the query is split into words,
/// and a row matches when EVERY word is found in at least one of its fields (title, address,
/// host...), ignoring case and diacritics. An empty query matches everything.
public enum ListFilter {
    /// The words of a query (whitespace separated); empty for a blank query.
    public static func words(_ query: String) -> [String] {
        query.split(whereSeparator: \.isWhitespace).map(String.init)
    }

    /// Whether the query has any word, i.e. the list is being searched.
    public static func isSearching(_ query: String) -> Bool {
        !words(query).isEmpty
    }

    /// Whether a row with these `fields` matches the query.
    public static func matches(_ query: String, in fields: [String]) -> Bool {
        let words = words(query)
        guard !words.isEmpty else { return true }
        let haystack = fields.joined(separator: "\n")
        return words.allSatisfy { haystack.range(of: $0, options: [.caseInsensitive, .diacriticInsensitive]) != nil }
    }

    /// The items whose `fields` match the query, in their order.
    public static func filter<Item>(_ items: [Item], query: String, fields: (Item) -> [String]) -> [Item] {
        guard isSearching(query) else { return items }
        return items.filter { matches(query, in: fields($0)) }
    }
}

extension ReadingListItem {
    /// What a list search looks at: title and address (host included).
    public var searchFields: [String] { [displayTitle, url, host] }
}

extension PlaylistItem {
    public var searchFields: [String] { [displayTitle, pageURL, URL(string: pageURL)?.host ?? ""] }
}

extension DownloadItem {
    public var searchFields: [String] { [displayName, url, sourceHost, fileName] }
}

extension HistoryItem {
    public var searchFields: [String] { [displayTitle, url, siteHost ?? ""] }
}
