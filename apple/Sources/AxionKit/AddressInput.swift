import Foundation

/// What the user typed into the address field: a web address or a search.
public enum AddressInput: Equatable, Sendable {
    case url(URL)
    case search(String)

    /// The default of `general.search_url`; `{}` (or `%s`) is replaced by the encoded query.
    public static let defaultSearchTemplate = "https://www.google.com/search?q={}"

    /// Classifies `text`: an address with a scheme, a bare host name (`example.org`,
    /// `localhost:8080`), or else a search.
    public static func parse(_ text: String) -> AddressInput? {
        let trimmed = text.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return nil }
        let lower = trimmed.lowercased()
        let schemes = ["http://", "https://", "file://", "about:", "axion://", "data:"]
        if schemes.contains(where: { lower.hasPrefix($0) }), let url = URL(string: trimmed) {
            return .url(url)
        }
        let looksLikeHost = !trimmed.contains(" ")
            && (trimmed.contains(".") || lower.hasPrefix("localhost"))
            && !trimmed.hasSuffix(".")
        if looksLikeHost, let url = URL(string: "https://" + trimmed), url.host != nil {
            return .url(url)
        }
        return .search(trimmed)
    }

    /// The page to load for this input, searching with `template`.
    public func destination(searchTemplate template: String = AddressInput.defaultSearchTemplate)
        -> URL?
    {
        switch self {
        case .url(let url):
            return url
        case .search(let query):
            var allowed = CharacterSet.urlQueryAllowed
            allowed.remove(charactersIn: "&+=?#")
            let encoded = query.addingPercentEncoding(withAllowedCharacters: allowed) ?? query
            let filled = template
                .replacingOccurrences(of: "{}", with: encoded)
                .replacingOccurrences(of: "%s", with: encoded)
            return URL(string: filled)
        }
    }

    /// The host without `www.` as the collapsed address field shows it (empty without a page, so
    /// the field shows its prompt).
    public static func displayHost(of url: URL?) -> String {
        guard let host = url?.host() else { return "" }
        return host.hasPrefix("www.") ? String(host.dropFirst(4)) : host
    }
}
