import AxionKit
import Foundation

/// Which suggest endpoint belongs to the current search engine (`general.search_url`). Only the
/// built-in engines have one; a custom engine gets no online suggestions (its address does not
/// say where its suggestions live). The addresses are the engines' own public ones; every one
/// answers the same OpenSearch shape (`["query", ["suggestion", ...]]`).
public enum SearchSuggestEndpoint {
    /// The request for `query` made to the engine behind `searchTemplate`, or nil when that
    /// engine has no known suggest endpoint.
    public static func url(searchTemplate: String, query: String) -> URL? {
        guard let base = base(forSearchTemplate: searchTemplate) else { return nil }
        var allowed = CharacterSet.urlQueryAllowed
        allowed.remove(charactersIn: "&+=?#")
        guard let encoded = query.addingPercentEncoding(withAllowedCharacters: allowed) else { return nil }
        return URL(string: base + encoded)
    }

    /// The endpoint up to and including `q=` (the encoded query follows).
    static func base(forSearchTemplate template: String) -> String? {
        guard let host = URL(string: template.replacingOccurrences(of: "{}", with: "x"))?.host()?.lowercased()
        else { return nil }
        if host.contains("google.") { return "https://www.google.com/complete/search?client=firefox&q=" }
        if host == "duckduckgo.com" || host.hasSuffix(".duckduckgo.com") {
            return "https://duckduckgo.com/ac/?type=list&q="
        }
        if host == "search.brave.com" || host == "brave.com" { return "https://search.brave.com/api/suggest?q=" }
        if host == "startpage.com" || host.hasSuffix(".startpage.com") {
            return "https://www.startpage.com/osuggestions?q="
        }
        if host == "ecosia.org" || host.hasSuffix(".ecosia.org") {
            return "https://ac.ecosia.org/autocomplete?type=list&q="
        }
        return nil
    }
}

/// Reads a suggest endpoint's answer.
public enum SearchSuggestionParser {
    /// The suggestions of an OpenSearch answer: `["rust", ["rustdesk", "rust game"], ...]` (Google,
    /// DuckDuckGo with `type=list`, Brave, Startpage and Ecosia; extra elements are ignored). The
    /// DuckDuckGo default `[{"phrase": "rust"}, ...]` is read too. Anything else gives none.
    public static func parse(_ data: Data) -> [String] {
        guard let root = try? JSONSerialization.jsonObject(with: data) else { return [] }
        if let list = root as? [[String: Any]] {
            return clean(list.compactMap { $0["phrase"] as? String })
        }
        guard let array = root as? [Any], array.count > 1, let strings = array[1] as? [Any] else { return [] }
        return clean(strings.compactMap { $0 as? String })
    }

    private static func clean(_ values: [String]) -> [String] {
        var seen = Set<String>()
        var result: [String] = []
        for value in values {
            let text = value.trimmingCharacters(in: .whitespacesAndNewlines)
            if !text.isEmpty, seen.insert(text.lowercased()).inserted { result.append(text) }
        }
        return result
    }
}

/// What may be sent to a search engine while typing.
public enum SearchSuggestionPolicy {
    /// Longer text is a pasted passage, not a search being typed.
    public static let maxLength = 100

    /// The text to ask the engine about, or nil when it must stay on the device: nothing typed, a
    /// web address (the engine would learn which sites are visited), anything with credentials or
    /// an `@` (an address with a user name, an `@keyword` search), or too long.
    public static func query(from text: String) -> String? {
        let trimmed = text.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty, trimmed.count <= maxLength else { return nil }
        guard !trimmed.contains("@"), !trimmed.contains("://"), !trimmed.contains(where: \.isNewline) else {
            return nil
        }
        guard case .search? = AddressInput.parse(trimmed) else { return nil }
        return trimmed
    }

    /// Whether suggestions are asked for at all: `address.search_suggestions` is on and the tab is
    /// not private (a private tab never tells the engine what is typed).
    public static func allowed(enabled: Bool, isPrivateTab: Bool) -> Bool {
        enabled && !isPrivateTab
    }
}

/// Gets the suggestions for an endpoint request (the network behind a protocol, so tests use a fake).
public protocol SearchSuggestionFetching: Sendable {
    func suggestions(from url: URL) async throws -> [String]
}

/// Fetches nothing (tests, which stay offline).
public struct OfflineSuggestionFetcher: SearchSuggestionFetching {
    public init() {}

    public func suggestions(from url: URL) async throws -> [String] { [] }
}

/// Asks the engine over an ephemeral URLSession: no cookies, no cache, no stored credentials and
/// a short timeout, so a request carries nothing but the typed text.
public struct URLSessionSuggestionFetcher: SearchSuggestionFetching {
    private let session: URLSession

    public init(session: URLSession) {
        self.session = session
    }

    public init() {
        self.init(session: Self.makeSession())
    }

    /// The session the fetcher uses by default.
    public static func makeSession() -> URLSession {
        let configuration = URLSessionConfiguration.ephemeral
        configuration.httpCookieStorage = nil
        configuration.httpShouldSetCookies = false
        configuration.urlCache = nil
        configuration.urlCredentialStorage = nil
        configuration.requestCachePolicy = .reloadIgnoringLocalAndRemoteCacheData
        configuration.timeoutIntervalForRequest = 4
        configuration.timeoutIntervalForResource = 6
        configuration.waitsForConnectivity = false
        return URLSession(configuration: configuration)
    }

    public func suggestions(from url: URL) async throws -> [String] {
        var request = URLRequest(url: url)
        request.httpShouldHandleCookies = false
        request.setValue("application/json", forHTTPHeaderField: "Accept")
        let (data, response) = try await session.data(for: request)
        guard let http = response as? HTTPURLResponse, http.statusCode == 200, data.count <= 64 * 1024 else {
            return []
        }
        return SearchSuggestionParser.parse(data)
    }
}

/// Runs the suggestion requests of the address field: each keystroke replaces the one before it
/// (the wait runs again, a request under way is cancelled and its answer dropped).
@MainActor
public final class SearchSuggester {
    /// Waits this many nanoseconds (a test passes one that returns at once).
    public typealias Sleep = @Sendable (UInt64) async -> Void

    public var fetcher: any SearchSuggestionFetching
    public var sleep: Sleep
    private var task: Task<Void, Never>?

    public init(fetcher: any SearchSuggestionFetching, sleep: @escaping Sleep) {
        self.fetcher = fetcher
        self.sleep = sleep
    }

    /// The real wait.
    public static let realSleep: Sleep = { nanoseconds in
        try? await Task.sleep(nanoseconds: nanoseconds)
    }

    /// Asks for suggestions of `query` after `debounceMilliseconds`; `onResult` gets the query and
    /// its suggestions unless a newer request or `cancel()` came first.
    public func request(
        query: String, url: URL, debounceMilliseconds: Int,
        onResult: @escaping @MainActor (String, [String]) -> Void
    ) {
        task?.cancel()
        let fetcher = fetcher
        let sleep = sleep
        let nanoseconds = UInt64(max(debounceMilliseconds, 0)) * 1_000_000
        task = Task { @MainActor in
            await sleep(nanoseconds)
            if Task.isCancelled { return }
            guard let found = try? await fetcher.suggestions(from: url) else { return }
            if Task.isCancelled { return }
            onResult(query, found)
        }
    }

    /// Drops the request under way, if any.
    public func cancel() {
        task?.cancel()
        task = nil
    }
}
