import Foundation

/// Translates the interface's English source strings through the core's catalogs
/// (`crates/axion-i18n/locales/*.toml`), so the Apple apps and the desktop share one set of
/// translations. Use it as `t("Bookmarks")`.
public struct Localizer: Sendable, Equatable {
    /// The language tag (`en`, `de`, `pt-BR`).
    public let language: String

    public init(language: String) {
        self.language = language
    }

    /// The best interface language for the system's preferred languages: the first one the core
    /// has a catalog for, else English.
    public static func preferred(_ preferred: [String] = Locale.preferredLanguages) -> Localizer {
        let available = AxionCore.languages().map(\.code)
        for tag in preferred {
            if let exact = available.first(where: { $0.caseInsensitiveCompare(tag) == .orderedSame }) {
                return Localizer(language: exact)
            }
            let base = tag.split(separator: "-").first.map(String.init) ?? tag
            if let match = available.first(where: { $0.caseInsensitiveCompare(base) == .orderedSame }) {
                return Localizer(language: match)
            }
        }
        return Localizer(language: "en")
    }

    /// The interface language of Settings > Language (`general.language`): a language of the
    /// core's catalogs by its code, and "system" (or a code the core does not have) is the
    /// system's preferred one.
    public static func chosen(setting: String?, preferred: [String] = Locale.preferredLanguages) -> Localizer {
        if let setting, !setting.isEmpty, setting.lowercased() != "system",
            let match = AxionCore.languages().map(\.code).first(where: {
                $0.caseInsensitiveCompare(setting) == .orderedSame
            })
        {
            return Localizer(language: match)
        }
        return Localizer.preferred(preferred)
    }

    public func callAsFunction(_ english: String) -> String {
        if language.isEmpty || language.lowercased().hasPrefix("en") {
            return english
        }
        return AxionCore.translate(english, language: language)
    }
}
