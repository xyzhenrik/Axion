import AxionKit
import Foundation

/// What went wrong with a page that did not load, in the words of the "Can't open page" page
/// (the same kinds and texts as Linux's `internal/error_page.rs`).
public enum PageLoadErrorKind: String, CaseIterable, Sendable {
    case notFound, refused, timeout, offline, secure, redirects, response, other
}

/// A main-frame load that failed before anything was shown (no connection, the name does not
/// resolve, a timeout...): the page Axion shows instead, with Try Again. The tab keeps the failed
/// address, so the address field shows it and Reload retries it.
public struct PageLoadError: Equatable, Sendable {
    public var url: URL
    public var kind: PageLoadErrorKind
    public var code: Int

    public init(url: URL, kind: PageLoadErrorKind, code: Int) {
        self.url = url
        self.kind = kind
        self.code = code
    }

    /// The error page for `error`, or nil when it gets none: a cancelled load (a new navigation,
    /// Stop), WebKit's own interruptions (a download, a frame load interrupted), authentication
    /// and certificate failures (their own UI), addresses that are not web addresses.
    /// `fallbackURL` is the address to use when the error does not name one.
    public static func make(_ error: Error, fallbackURL: URL? = nil) -> PageLoadError? {
        let ns = error as NSError
        guard ns.domain == NSURLErrorDomain else { return nil }
        var failed = ns.userInfo[NSURLErrorFailingURLErrorKey] as? URL
        if failed == nil, let text = ns.userInfo[NSURLErrorFailingURLStringErrorKey] as? String {
            failed = URL(string: text)
        }
        guard let url = failed ?? fallbackURL, ["http", "https"].contains(url.scheme?.lowercased() ?? "")
        else { return nil }
        guard let kind = kind(code: ns.code) else { return nil }
        return PageLoadError(url: url, kind: kind, code: ns.code)
    }

    /// The kind of page for an `NSURLError` code; nil for the ones that get none.
    public static func kind(code: Int) -> PageLoadErrorKind? {
        switch code {
        case NSURLErrorCancelled, NSURLErrorBadURL, NSURLErrorUnsupportedURL,
            NSURLErrorUserCancelledAuthentication, NSURLErrorUserAuthenticationRequired,
            NSURLErrorServerCertificateHasBadDate, NSURLErrorServerCertificateUntrusted,
            NSURLErrorServerCertificateHasUnknownRoot, NSURLErrorServerCertificateNotYetValid,
            NSURLErrorClientCertificateRejected, NSURLErrorClientCertificateRequired,
            NSURLErrorAppTransportSecurityRequiresSecureConnection:
            return nil
        case NSURLErrorNotConnectedToInternet, NSURLErrorDataNotAllowed, NSURLErrorInternationalRoamingOff,
            NSURLErrorCallIsActive:
            return .offline
        case NSURLErrorTimedOut:
            return .timeout
        case NSURLErrorCannotFindHost, NSURLErrorDNSLookupFailed:
            return .notFound
        case NSURLErrorCannotConnectToHost, NSURLErrorNetworkConnectionLost:
            return .refused
        case NSURLErrorSecureConnectionFailed:
            return .secure
        case NSURLErrorHTTPTooManyRedirects, NSURLErrorRedirectToNonExistentLocation:
            return .redirects
        case NSURLErrorBadServerResponse, NSURLErrorZeroByteResource, NSURLErrorCannotDecodeRawData,
            NSURLErrorCannotDecodeContentData, NSURLErrorCannotParseResponse:
            return .response
        default:
            return .other
        }
    }

    // MARK: The page

    /// The page's headline.
    public func title(_ t: Localizer) -> String {
        switch kind {
        case .notFound: return t("Can't find the server")
        case .refused: return t("Can't connect to the server")
        case .timeout: return t("The server isn't responding")
        case .offline: return t("You're not connected to the Internet")
        case .secure: return t("Can't make a secure connection")
        case .redirects: return t("Too many redirects")
        case .response: return t("The server sent an invalid response")
        case .other: return t("Can't open the page")
        }
    }

    /// What happened, with the site's name in it.
    public func message(_ t: Localizer) -> String {
        let text: String
        switch kind {
        case .notFound: text = t("Axion can't find {host}. The address may be misspelled, or the site may no longer exist.")
        case .refused: text = t("Axion couldn't connect to {host}. The server refused or dropped the connection.")
        case .timeout: text = t("{host} didn't answer in time, so Axion stopped waiting.")
        case .offline: text = t("Axion can't reach {host} because this computer has no Internet connection.")
        case .secure: text = t("{host} doesn't offer a secure connection that Axion can use.")
        case .redirects: text = t("{host} redirects in a loop, so the page can't open.")
        case .response: text = t("{host} answered with something Axion can't read.")
        case .other: text = t("Something went wrong while loading {host}.")
        }
        return text.replacingOccurrences(of: "{host}", with: url.host ?? url.absoluteString)
    }

    /// A likely cause.
    public func hint(_ t: Localizer) -> String {
        switch kind {
        case .notFound:
            return t("If other sites open, check the spelling. If none do, check your network connection or DNS settings.")
        case .refused: return t("The server may be down, or a firewall or proxy may be blocking the connection.")
        case .timeout:
            return t("The server may be busy or offline, or your network may be blocking it. Try again in a moment.")
        case .offline: return t("Check your cable, Wi-Fi or VPN, then try again.")
        case .secure:
            return t("The site's security setup may be outdated or broken. Don't enter private information on it.")
        case .redirects: return t("Clearing the cookies of this site sometimes fixes it.")
        case .response: return t("The server may be set up wrongly. Try again later.")
        case .other: return t("Try again in a moment.")
        }
    }

    /// The document the tab shows: a plain page in the system's fonts and colours (light and
    /// dark), the headline, what happened, the address, and a Try Again link to the failed
    /// address. It is loaded with the failed address as its base, so the address field keeps it.
    public func html(_ t: Localizer) -> String {
        let title = Self.escape(title(t))
        let address = Self.escape(url.absoluteString)
        return """
            <!DOCTYPE html>
            <html><head><meta charset="utf-8">
            <meta name="viewport" content="width=device-width, initial-scale=1">
            <meta name="color-scheme" content="light dark">
            <title>\(Self.escape(t("Can't open page")))</title>
            <style>
            body { font: -apple-system-body; font-family: -apple-system, system-ui, sans-serif; margin: 0;
              min-height: 100vh; display: flex; align-items: center; justify-content: center;
              background: Canvas; color: CanvasText; }
            main { max-width: 440px; padding: 32px; text-align: center; }
            h1 { font-size: 1.4em; margin: 0 0 12px; }
            p { margin: 8px 0; line-height: 1.4; }
            .hint, .address { opacity: 0.6; font-size: 0.9em; }
            .address { word-break: break-all; }
            a.retry { display: inline-block; margin-top: 20px; padding: 10px 22px; border-radius: 999px;
              background: AccentColor; color: AccentColorText; text-decoration: none; font-weight: 600; }
            </style></head>
            <body><main>
            <h1>\(title)</h1>
            <p>\(Self.escape(message(t)))</p>
            <p class="hint">\(Self.escape(hint(t)))</p>
            <p class="address">\(address)</p>
            <a class="retry" href="\(address)">\(Self.escape(t("Try Again")))</a>
            </main></body></html>
            """
    }

    static func escape(_ text: String) -> String {
        text.replacingOccurrences(of: "&", with: "&amp;")
            .replacingOccurrences(of: "<", with: "&lt;")
            .replacingOccurrences(of: ">", with: "&gt;")
            .replacingOccurrences(of: "\"", with: "&quot;")
    }
}
