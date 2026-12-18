import AxionKit
import AxionUI
import Foundation
import SwiftUI
import XCTest

// Private tabs draw the bars in black glass with white content, in light and dark mode.

final class PrivateGlassTests: XCTestCase {
    func testAPrivateTabForcesTheDarkSchemeInBothModes() {
        XCTAssertEqual(PrivateGlass.scheme(isPrivate: true, inherited: .light), .dark)
        XCTAssertEqual(PrivateGlass.scheme(isPrivate: true, inherited: .dark), .dark)
    }

    func testANormalTabKeepsTheSystemsScheme() {
        XCTAssertEqual(PrivateGlass.scheme(isPrivate: false, inherited: .light), .light)
        XCTAssertEqual(PrivateGlass.scheme(isPrivate: false, inherited: .dark), .dark)
    }

    func testTheSwitchIsAnimatedAndShort() {
        XCTAssertGreaterThan(PrivateGlass.switchDuration, 0)
        XCTAssertLessThan(PrivateGlass.switchDuration, 1)
    }
}

/// A page host without an engine.
@MainActor
private final class ChromeHost: PageHost {
    let view: PlatformView
    private(set) var state = PageState()
    var onChange: ((PageState, _ finished: Bool) -> Void)?
    var onScroll: ((CGFloat) -> Void)?

    init() { view = PlatformView() }

    func load(_ url: URL) {
        state.url = url
        onChange?(state, false)
    }

    func goBack() {}
    func goForward() {}
    func reload() {}
    func stopLoading() {}
    func scrollDown() {}
    func setMuted(_ muted: Bool) {}
    var pageBackgroundColor: PlatformColor? { nil }
    func takeSnapshot(width: CGFloat, completion: @escaping @MainActor (PlatformImage?) -> Void) { completion(nil) }
    func iconLinks(completion: @escaping @MainActor ([FaviconLink]) -> Void) { completion([]) }
}

@MainActor
final class PrivateChromeModelTests: XCTestCase {
    private func makeModel() -> BrowserModel {
        BrowserModel(profile: nil, makeHost: { ChromeHost() })
    }

    func testTheChromeIsPrivateOnlyWhileAPrivateTabIsShown() throws {
        let model = makeModel()
        model.newTab()
        XCTAssertFalse(model.showsPrivateChrome)
        model.newPrivateTab()
        XCTAssertTrue(model.showsPrivateChrome)
        // New Tab in the private set opens another private tab (as in Safari); selecting a normal
        // tab brings the normal bars back.
        let normal = try XCTUnwrap(model.tabs.first { !$0.isPrivate })
        model.select(normal.id)
        XCTAssertFalse(model.showsPrivateChrome, "a normal tab brings the normal bars back")
    }
}
