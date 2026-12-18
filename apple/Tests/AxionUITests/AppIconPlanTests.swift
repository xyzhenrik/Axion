import XCTest

@testable import AxionUI

final class AppIconPlanTests: XCTestCase {
    func testDarkModeSetsTheDarkIcon() {
        XCTAssertEqual(
            AppIconPlan.action(isDark: true, follows: true, current: nil), .set("AppIconDark"))
    }

    func testLightModeGoesBackToThePrimaryIcon() {
        XCTAssertEqual(
            AppIconPlan.action(isDark: false, follows: true, current: "AppIconDark"), .set(nil))
    }

    func testNothingIsSetTwice() {
        XCTAssertNil(AppIconPlan.action(isDark: true, follows: true, current: "AppIconDark"))
        XCTAssertNil(AppIconPlan.action(isDark: false, follows: true, current: nil))
    }

    func testTurningTheSettingOffResetsOnce() {
        XCTAssertEqual(
            AppIconPlan.action(isDark: true, follows: false, current: "AppIconDark"), .set(nil))
        // Reset done: no further change, in either mode.
        XCTAssertNil(AppIconPlan.action(isDark: true, follows: false, current: nil))
        XCTAssertNil(AppIconPlan.action(isDark: false, follows: false, current: nil))
    }

    func testUnsupportedOrInactiveDoesNothing() {
        XCTAssertNil(AppIconPlan.action(isDark: true, follows: true, current: nil, supported: false))
        XCTAssertNil(AppIconPlan.action(isDark: true, follows: true, current: nil, active: false))
    }

    func testAnUnknownAlternateIconIsReplaced() {
        XCTAssertEqual(
            AppIconPlan.action(isDark: false, follows: true, current: "Old"), .set(nil))
    }
}
