import Foundation

/// The language pair of a translation (codes; `source` nil: the system finds the language).
public struct TranslationPair: Hashable, Sendable {
    public var source: String?
    public var target: String

    public init(source: String?, target: String) {
        self.source = source
        self.target = target
    }

    /// The framework's identifiers (`zh` is `zh-Hans`).
    public var sourceLanguage: Locale.Language? {
        source.map { Locale.Language(identifier: TranslationLanguages.systemIdentifier(of: $0)) }
    }

    public var targetLanguage: Locale.Language {
        Locale.Language(identifier: TranslationLanguages.systemIdentifier(of: target))
    }
}

/// Why a translation did not happen.
public enum TranslationFailure: Equatable, Sendable {
    /// The system cannot translate this pair.
    case unsupported
    /// The language data was not downloaded (the person said no, or there was no network).
    case unavailable
    /// The framework failed on the text.
    case failed
}

/// What translation is doing in one tab. A pure state machine over the page script's messages
/// and the controller's decisions (`PageTranslationController`).
public struct TranslationTabState: Equatable, Sendable {
    public enum Phase: Equatable, Sendable {
        /// Nothing is translated, nothing offered.
        case idle
        /// The page is in another language: the bar asks.
        case offered(source: String)
        /// Started, the first texts are not back yet.
        case working
        /// The visible texts are translated (more follow as the page scrolls or changes).
        case translated
        case failed(TranslationFailure)
    }

    /// The page's language tag as the page script reported it ("" until it did).
    public var pageLanguage = ""
    public var phase = Phase.idle
    /// The pair being translated (set with `beginning`).
    public var pair: TranslationPair?
    public var done: UInt32 = 0
    public var total: UInt32 = 0
    /// Batches of the framework that came back with text, and that did not.
    public var batchesDone = 0
    public var batchesFailed = 0
    /// The person said "Not Now" (or the offer was used): it is not made again on this page.
    public var offerClosed = false
    /// The bar is hidden (it fades out after a while once the page is translated).
    public var barHidden = false

    public init() {}

    /// The page's text is being or has been translated.
    public var isTranslating: Bool { phase == .working || phase == .translated }

    /// The language of the offer, nil without one.
    public var offeredSource: String? {
        if case .offered(let source) = phase { return source }
        return nil
    }

    /// The state after the page script (or the host) said something.
    public func applying(_ message: TranslateMessage) -> TranslationTabState {
        var next = self
        switch message.kind {
        case .navigated:
            next = TranslationTabState()
        case .lang:
            // A running translation changes the page's own language attribute; ignore it then.
            if !isTranslating { next.pageLanguage = message.language }
        case .state:
            if message.active {
                next.phase = .working
            } else if isTranslating {
                // The original is back (Show Original).
                next.phase = .idle
                next.offerClosed = true
            }
        case .progress:
            next.done = message.done
            next.total = message.total
            // A page with no text of its own to translate is done at once.
            if phase == .working, message.done >= message.total, batchesDone > 0 || message.total == 0 {
                next.phase = .translated
            }
        case .batch, .log:
            break
        }
        return next
    }

    /// A translation started for `pair`.
    public func beginning(_ pair: TranslationPair) -> TranslationTabState {
        var next = self
        next.pair = pair
        next.phase = .working
        next.done = 0
        next.total = 0
        next.batchesDone = 0
        next.batchesFailed = 0
        next.barHidden = false
        return next
    }

    /// A batch came back translated.
    public func batchSucceeded() -> TranslationTabState {
        var next = self
        next.batchesDone += 1
        if phase == .working, total > 0, done >= total { next.phase = .translated }
        return next
    }

    /// A batch could not be translated. When nothing was translated yet the whole translation
    /// has failed.
    public func batchFailed(_ reason: TranslationFailure) -> TranslationTabState {
        var next = self
        next.batchesFailed += 1
        if phase == .working, batchesDone == 0 { next.phase = .failed(reason) }
        return next
    }

    /// The system cannot do it at all (a pair it does not know, a refused download).
    public func failing(_ reason: TranslationFailure) -> TranslationTabState {
        var next = self
        next.phase = .failed(reason)
        return next
    }

    /// An offer for a page in `source` (nothing changes while something else is going on, or
    /// after "Not Now").
    public func offering(_ source: String) -> TranslationTabState {
        guard phase == .idle, !offerClosed else { return self }
        var next = self
        next.phase = .offered(source: source)
        next.barHidden = false
        return next
    }

    /// "Not Now", or the bar's close button.
    public func closingBar() -> TranslationTabState {
        var next = self
        next.offerClosed = true
        next.barHidden = true
        switch phase {
        case .offered, .failed: next.phase = .idle
        case .idle, .working, .translated: break
        }
        return next
    }

    /// The bar fades out after a translation.
    public func hidingBar() -> TranslationTabState {
        var next = self
        next.barHidden = true
        return next
    }

    /// How long the "translated" bar stays before it fades out; nil when it does not (it is not
    /// shown as a result, it is already hidden, or `seconds` is 0: it stays).
    public func barHideDelay(seconds: UInt32) -> TimeInterval? {
        guard phase == .translated, !barHidden, seconds > 0 else { return nil }
        return TimeInterval(seconds)
    }

    /// The bar has something to say.
    public var showsBar: Bool {
        switch phase {
        case .idle: return false
        case .offered, .failed, .working: return true
        case .translated: return !barHidden
        }
    }
}
