import AxionFFI
import Foundation

// Page translation, the parts that need no Apple Translation framework: what the page script
// told, the settings (`translation.*`, the same keys as the desktop), the rule for offering a
// translation and how the answers of a batch are put back in order. The page script is the
// desktop's `page.js` (`axion-translate`, handed over by the core); the framework only does the
// translating (`PageTranslator` in AxionUI).

/// What the page script told (`page.js`, through the core's protocol parser).
public struct TranslateMessage: Equatable, Sendable {
    public enum Kind: String, Sendable {
        /// The page's language (declared or guessed).
        case lang
        /// Text to translate.
        case batch
        /// How much of the text found so far is done.
        case progress
        /// Translation started (`active`) or the original is back.
        case state
        /// A timing for the log.
        case log
        /// The tab loaded a new document (made by the host, never by the page script).
        case navigated
    }

    public let kind: Kind
    /// `lang`: the page's language tag as declared or guessed (empty: unknown).
    public let language: String
    /// `lang`: the page declared it (`<html lang>`), it is no guess.
    public let declared: Bool
    /// `batch`: the id the answer has to carry.
    public let id: UInt32
    /// `batch`: the texts of the batch.
    public let texts: [String]
    public let done: UInt32
    public let total: UInt32
    public let active: Bool

    public init(
        kind: Kind, language: String = "", declared: Bool = false, id: UInt32 = 0, texts: [String] = [],
        done: UInt32 = 0, total: UInt32 = 0, active: Bool = false
    ) {
        self.kind = kind
        self.language = language
        self.declared = declared
        self.id = id
        self.texts = texts
        self.done = done
        self.total = total
        self.active = active
    }

    /// Parses a message of the page (nil for any other text).
    public static func parse(_ text: String) -> TranslateMessage? {
        guard let record = translateParseMessage(text: text), let kind = Kind(rawValue: record.kind) else {
            return nil
        }
        return TranslateMessage(
            kind: kind, language: record.lang, declared: record.declared, id: record.id, texts: record.texts,
            done: record.done, total: record.total, active: record.active)
    }
}

/// The scripts that need no settings.
public enum TranslateScripts {
    /// Puts the translations of batch `id` into the page.
    public static func apply(id: UInt32, texts: [String]) -> String {
        translateApplyScript(id: id, texts: texts)
    }

    /// Tells the page batch `id` could not be translated.
    public static func fail(id: UInt32) -> String { translateFailScript(id: id) }

    /// Puts the original text back.
    public static var stop: String { translateStopScript() }

    /// Asks the page to tell its language again.
    public static var report: String { translateReportScript() }
}

/// `translation.*` as the Apple apps read it.
public struct TranslationSettings: Equatable, Sendable {
    /// `translation.offer`: pages in another language than the target get an offer.
    public var offer = true
    /// `translation.target_language`: an ISO 639-1 code; empty: the interface language.
    public var targetLanguage = ""
    /// `translation.never_sites`: sites (and their subdomains) that are never offered.
    public var neverSites: [String] = []
    /// `translation.known_languages`: languages that are never offered.
    public var knownLanguages: [String] = []
    /// `translation.always_languages`: pages in these languages are translated by themselves.
    public var alwaysLanguages: [String] = []
    /// `translation.bar_hide_seconds`: the "translated" bar fades out after this long (0: stays).
    public var barHideSeconds: UInt32 = 4

    public init() {}

    public init(values: [String: SchemaValue]) {
        offer = values["translation.offer"]?.boolValue ?? offer
        targetLanguage = values["translation.target_language"]?.stringValue ?? targetLanguage
        neverSites = Self.strings(values["translation.never_sites"])
        knownLanguages = Self.strings(values["translation.known_languages"])
        alwaysLanguages = Self.strings(values["translation.always_languages"])
        barHideSeconds = values["translation.bar_hide_seconds"]?.intValue.map { UInt32(clamping: max($0, 0)) }
            ?? barHideSeconds
    }

    private static func strings(_ value: SchemaValue?) -> [String] {
        guard case .list(let items)? = value else { return [] }
        return items.compactMap(\.stringValue)
    }
}

/// The rules that decide whether a page is offered a translation (the desktop's
/// `translation_offered`), and which language is the target.
public enum PageTranslationPolicy {
    /// What the decision looks at.
    public struct Input: Equatable, Sendable {
        /// The page's language tag as the page script reported it (`de-AT`, empty: unknown).
        public var pageLanguage: String
        /// The site's key (`example.com`); nil: no site (the start page, files).
        public var host: String?
        /// The language pages are translated into (a code).
        public var target: String
        public var settings: TranslationSettings

        public init(pageLanguage: String, host: String?, target: String, settings: TranslationSettings) {
            self.pageLanguage = pageLanguage
            self.host = host
            self.target = target
            self.settings = settings
        }
    }

    /// The language the page would be translated from, or nil when nothing is offered: offers are
    /// off, the site is listed, the language is unknown, the same as the target, or one the user
    /// knows.
    public static func offeredSource(_ input: Input) -> String? {
        guard input.settings.offer, let host = input.host else { return nil }
        guard !siteListed(input.settings.neverSites, host: host) else { return nil }
        guard let source = TranslationLanguages.code(of: input.pageLanguage), source != input.target else {
            return nil
        }
        let known = input.settings.knownLanguages.compactMap(TranslationLanguages.code(of:))
        return known.contains(source) ? nil : source
    }

    /// The pair a page is translated by without asking, or nil. A site's "always translate" pair
    /// (`sitePair`) wins when it matches the page's language and the target. Else the page is
    /// translated when its language is in `always_languages`, unless the site is listed in
    /// `never_sites` or the language is in `known_languages` ("never" beats "always"). The
    /// language rule needs a site (the start page and files are left alone) and ignores `offer`,
    /// which only governs the bar.
    public static func automaticPair(
        _ input: Input, sitePair: (from: String, to: String)?
    ) -> (from: String, to: String)? {
        guard let source = TranslationLanguages.code(of: input.pageLanguage), source != input.target else {
            return nil
        }
        if let sitePair, sitePair.from == source, sitePair.to == input.target { return sitePair }
        guard let host = input.host, !siteListed(input.settings.neverSites, host: host) else { return nil }
        let never = input.settings.knownLanguages.compactMap(TranslationLanguages.code(of:))
        guard !never.contains(source) else { return nil }
        let always = input.settings.alwaysLanguages.compactMap(TranslationLanguages.code(of:))
        return always.contains(source) ? (from: source, to: input.target) : nil
    }

    /// `codes` with `code` added or removed (compared as language codes, so `de-AT` and `de`
    /// are one); what a language list of the settings becomes after a menu choice.
    public static func languages(_ codes: [String], toggling code: String, on: Bool) -> [String] {
        let kept = codes.filter { TranslationLanguages.code(of: $0) != code }
        return on ? kept + [code] : kept
    }

    /// The language to translate into: the setting's code, else the interface language's.
    public static func target(setting: String, interfaceLanguage: String) -> String {
        TranslationLanguages.code(of: setting) ?? TranslationLanguages.code(of: interfaceLanguage) ?? "en"
    }

    /// `host` is in `sites` or a subdomain of an entry (case does not matter, blank entries do
    /// not count).
    public static func siteListed(_ sites: [String], host: String) -> Bool {
        let host = host.lowercased()
        return sites.contains { entry in
            let site = entry.trimmingCharacters(in: .whitespaces).lowercased()
            return !site.isEmpty && (host == site || host.hasSuffix("." + site))
        }
    }

    /// The pair a site's "always translate" value holds (`de>en`); nil when it is not one.
    public static func parsePair(_ value: String) -> (from: String, to: String)? {
        let parts = value.split(separator: ">", omittingEmptySubsequences: false)
        guard parts.count == 2, !parts[0].isEmpty, !parts[1].isEmpty, parts[0] != parts[1] else { return nil }
        return (String(parts[0]), String(parts[1]))
    }

    /// The value that remembers a pair for a site.
    public static func pairValue(from: String, to: String) -> String { "\(from)>\(to)" }
}

/// Language codes: the desktop's short codes (`de`, `zh` Simplified, `zht` Traditional) and the
/// identifiers the system's Translation framework takes.
public enum TranslationLanguages {
    /// The code a tag stands for (`de-AT` is `de`, `zh-TW` is `zht`); nil for an empty or
    /// malformed tag. The core decides, so both browsers read a page the same way.
    public static func code(of tag: String) -> String? {
        translateNormalizeLanguage(tag: tag)
    }

    /// The language identifier of the Translation framework for a code (`zh` is `zh-Hans`).
    public static func systemIdentifier(of code: String) -> String {
        switch code {
        case "zh": return "zh-Hans"
        case "zht": return "zh-Hant"
        default: return code
        }
    }

    /// The name of a language in `interface`'s language (`German` / `Deutsch`); the code itself
    /// when the system does not know it.
    public static func displayName(of code: String, in interface: String) -> String {
        let locale = Locale(identifier: interface.isEmpty ? "en" : interface)
        return locale.localizedString(forIdentifier: systemIdentifier(of: code)) ?? code
    }
}

/// How a batch of the page goes through the framework and comes back.
public enum TranslationBatch {
    /// The identifier a text of a batch is sent with (its place in the batch).
    public static func identifier(at index: Int) -> String { String(index) }

    /// The translations in the order of `sources`, from the framework's answers (which may come
    /// in any order). A text without an answer stays as it is.
    public static func assemble(sources: [String], answers: [(id: String, text: String)]) -> [String] {
        var result = sources
        for answer in answers {
            guard let index = Int(answer.id), result.indices.contains(index) else { continue }
            result[index] = answer.text
        }
        return result
    }

    /// Whether every text of the batch has its answer.
    public static func isComplete(sources: [String], answers: [(id: String, text: String)]) -> Bool {
        let ids = Set(answers.compactMap { Int($0.id) })
        return sources.indices.allSatisfy(ids.contains)
    }
}
