import AxionKit
import AxionUI
import Foundation
import XCTest

final class PageLoadErrorTests: XCTestCase {
    private let failed = URL(string: "https://example.com/a?b=1")!

    private func error(_ code: Int, url: URL? = nil) -> NSError {
        var info: [String: Any] = [:]
        if let url { info[NSURLErrorFailingURLErrorKey] = url }
        return NSError(domain: NSURLErrorDomain, code: code, userInfo: info)
    }

    func testNoConnectionGetsTheOfflinePageForTheFailedAddress() throws {
        let page = try XCTUnwrap(PageLoadError.make(error(NSURLErrorNotConnectedToInternet, url: failed)))
        XCTAssertEqual(page.kind, .offline)
        XCTAssertEqual(page.url, failed)
    }

    func testTimeoutAndUnknownHostHaveTheirKinds() {
        XCTAssertEqual(PageLoadError.kind(code: NSURLErrorTimedOut), .timeout)
        XCTAssertEqual(PageLoadError.kind(code: NSURLErrorCannotFindHost), .notFound)
        XCTAssertEqual(PageLoadError.kind(code: NSURLErrorDNSLookupFailed), .notFound)
        XCTAssertEqual(PageLoadError.kind(code: NSURLErrorCannotConnectToHost), .refused)
    }

    func testCancelledLoadsAndCertificateErrorsGetNoPage() {
        XCTAssertNil(PageLoadError.make(error(NSURLErrorCancelled, url: failed)))
        XCTAssertNil(PageLoadError.make(error(NSURLErrorServerCertificateUntrusted, url: failed)))
        let other = NSError(domain: "WebKitErrorDomain", code: 102, userInfo: [NSURLErrorFailingURLErrorKey: failed])
        XCTAssertNil(PageLoadError.make(other))
    }

    func testAnErrorWithoutAnAddressUsesTheFallback() throws {
        XCTAssertNil(PageLoadError.make(error(NSURLErrorTimedOut)))
        let page = try XCTUnwrap(PageLoadError.make(error(NSURLErrorTimedOut), fallbackURL: failed))
        XCTAssertEqual(page.url, failed)
    }

    func testOnlyWebAddressesGetAPage() {
        XCTAssertNil(PageLoadError.make(error(NSURLErrorTimedOut, url: URL(string: "ftp://example.com/x")!)))
    }

    func testThePageLinksBackToTheFailedAddressAndEscapesIt() {
        let tricky = URL(string: "https://example.com/?q=%22%3E%3Cb%3E")!
        let page = PageLoadError(url: tricky, kind: .offline, code: NSURLErrorNotConnectedToInternet)
        let html = page.html(Localizer(language: "en"))
        XCTAssertTrue(html.contains("Try Again"))
        XCTAssertTrue(html.contains("href=\"https://example.com/?q=%22%3E%3Cb%3E\""))
        XCTAssertFalse(html.contains("<b>"))
        XCTAssertTrue(html.contains("example.com"))
    }
}
