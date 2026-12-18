import AxionFFI
import Foundation

// The logic behind the list editors and the computed pickers of the Settings panes. It is plain
// Swift over `SchemaValue`, so it is tested without a view. The core decides which key gets which
// editor (`editor` and `choicesFrom` in the schema); the rules for a search engine come from the
// core too (`axion-config`'s `engine_problem`), the same ones the desktop's Add sheet uses.

extension SettingEntry {
    /// The choices a picker offers now: the fixed ones, then the entries of the list the core
    /// names in `choicesFrom` (the user's own search engines), without a value that is there
    /// already. `values` holds the current settings by key.
    public func allChoices(values: [String: SchemaValue]) -> [SettingChoice] {
        guard let source = choicesFrom, case .list(let items)? = values[source.key] else { return choices }
        var out = choices
        for item in items {
            guard case .map(let fields) = item,
                let label = fields[source.label]?.stringValue, !label.isEmpty,
                let value = fields[source.value], value != .null,
                !out.contains(where: { $0.value.sameValue(as: value) })
            else { continue }
            out.append(SettingChoice(value: value, label: label))
        }
        return out
    }
}

/// A search engine: Axion's own or one of the user's.
public struct SearchEngine: Hashable, Sendable, Identifiable {
    public let name: String
    /// Typed before a query in the address field (`@wiki rust`).
    public let keyword: String
    /// The search address; `{}` is where the query goes.
    public let url: String

    public var id: String { name + "\n" + url }

    public init(name: String, keyword: String, url: String) {
        self.name = name
        self.keyword = keyword
        self.url = url
    }

    init(record: SearchEngineRecord) {
        self.init(name: record.name, keyword: record.keyword, url: record.url)
    }

    var record: SearchEngineRecord {
        SearchEngineRecord(name: name, keyword: keyword, url: url)
    }
}

/// The result of checking an engine the user typed.
public struct SearchEngineVerdict: Hashable, Sendable {
    /// The English reason it cannot be added (a catalog key: run it through a `Localizer`).
    public let problem: String?
    /// The engine as it would be stored (address and keyword cleaned up).
    public let engine: SearchEngine
}

/// The user's own search engines (`preferences.search_engines.custom`) as settings values.
public enum SearchEngines {
    /// The key of the user's engines.
    public static let customKey = "preferences.search_engines.custom"
    /// The key of the most engines the user can keep.
    public static let maxKey = "preferences.search_engines.max_custom"

    /// Axion's own engines with their keywords (the same list the desktop's picker has).
    public static func builtin() -> [SearchEngine] {
        AxionFFI.builtinSearchEngines().map(SearchEngine.init(record:))
    }

    /// The engines in a settings value (entries without a name or address are skipped).
    public static func engines(in value: SchemaValue?) -> [SearchEngine] {
        guard case .list(let items)? = value else { return [] }
        return items.compactMap { item in
            guard case .map(let fields) = item,
                let name = fields["name"]?.stringValue, let url = fields["url"]?.stringValue
            else { return nil }
            return SearchEngine(name: name, keyword: fields["keyword"]?.stringValue ?? "", url: url)
        }
    }

    /// The settings value of a list of engines.
    public static func value(of engines: [SearchEngine]) -> SchemaValue {
        .list(
            engines.map {
                .map(["name": .string($0.name), "keyword": .string($0.keyword), "url": .string($0.url)])
            })
    }

    /// Checks what the user typed against the engines they have, by the core's rules.
    public static func check(
        name: String, keyword: String, url: String, existing: [SearchEngine], max: Int
    ) -> SearchEngineVerdict {
        let result = AxionFFI.checkSearchEngine(
            existing: existing.map(\.record), name: name, keyword: keyword, url: url,
            max: UInt32(clamping: max))
        return SearchEngineVerdict(problem: result.problem, engine: SearchEngine(record: result.engine))
    }

    /// `engines` without the one at `index` (nothing changes for an index outside the list).
    public static func removing(at index: Int, from engines: [SearchEngine]) -> [SearchEngine] {
        guard engines.indices.contains(index) else { return engines }
        var out = engines
        out.remove(at: index)
        return out
    }

    /// The search address to use after `removed` was taken out of the list: when it was the one in
    /// use, the default takes over (as on the desktop), else `current` stays.
    public static func searchURL(afterRemoving removed: SearchEngine, current: String, default defaultURL: String)
        -> String
    {
        removed.url == current ? defaultURL : current
    }
}

/// Editing a list of text lines (sites, languages, words).
public enum StringList {
    /// The lines in a settings value (text entries only).
    public static func lines(in value: SchemaValue?) -> [String] {
        guard case .list(let items)? = value else { return [] }
        return items.compactMap(\.stringValue)
    }

    /// The settings value of the lines.
    public static func value(of lines: [String]) -> SchemaValue {
        .list(lines.map { .string($0) })
    }

    /// `lines` with `text` added at the end: trimmed, and not added when it is empty or there
    /// (compared without regard to case).
    public static func adding(_ text: String, to lines: [String]) -> [String] {
        let line = text.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !line.isEmpty, !lines.contains(where: { $0.caseInsensitiveCompare(line) == .orderedSame })
        else { return lines }
        return lines + [line]
    }

    /// `lines` without the one at `index` (nothing changes for an index outside the list).
    public static func removing(at index: Int, from lines: [String]) -> [String] {
        guard lines.indices.contains(index) else { return lines }
        var out = lines
        out.remove(at: index)
        return out
    }
}
