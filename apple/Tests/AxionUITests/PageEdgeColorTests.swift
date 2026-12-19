import AxionKit
import AxionUI
import Foundation
import XCTest

// The iPhone's surface behind the bottom bar: reading the page's colours, choosing among the
// samples of its bottom edge, what the surface is made of, the sampling rate and the bar's
// scroll state after the page's area changed size.

final class PageEdgeColorParsingTests: XCTestCase {
    func testRGBFunctionsAreRead() {
        XCTAssertEqual(EdgeRGB(css: "rgb(10, 20, 30)"), EdgeRGB(red: 10, green: 20, blue: 30))
        XCTAssertEqual(EdgeRGB(css: "rgba(10,20,30,1)"), EdgeRGB(red: 10, green: 20, blue: 30))
        XCTAssertEqual(EdgeRGB(css: "rgb(10 20 30 / 0.95)"), EdgeRGB(red: 10, green: 20, blue: 30))
        XCTAssertEqual(EdgeRGB(css: " RGB(1, 2, 3) "), EdgeRGB(red: 1, green: 2, blue: 3))
    }

    func testABareTripleIsRead() {
        XCTAssertEqual(EdgeRGB(css: "255,128,0"), EdgeRGB(red: 255, green: 128, blue: 0))
    }

    func testHexIsRead() {
        XCTAssertEqual(EdgeRGB(css: "#fff"), EdgeRGB(red: 255, green: 255, blue: 255))
        XCTAssertEqual(EdgeRGB(css: "#1a2B3c"), EdgeRGB(red: 0x1A, green: 0x2B, blue: 0x3C))
        XCTAssertNil(EdgeRGB(css: "#12"))
        XCTAssertNil(EdgeRGB(css: "#ggg"))
    }

    func testATranslucentColourIsNotThePagesColour() {
        XCTAssertNil(EdgeRGB(css: "rgba(10, 20, 30, 0.5)"))
        XCTAssertNil(EdgeRGB(css: "rgba(0, 0, 0, 0)"))
        XCTAssertNotNil(EdgeRGB(css: "rgba(0, 0, 0, 0.5)", minimumAlpha: 0.4))
    }

    func testOtherNotationsAndNoiseAreNil() {
        XCTAssertNil(EdgeRGB(css: ""))
        XCTAssertNil(EdgeRGB(css: "transparent"))
        XCTAssertNil(EdgeRGB(css: "rgb(10%, 20%, 30%)"))
        XCTAssertNil(EdgeRGB(css: "rgb(1, 2)"))
    }

    func testChannelsAreClamped() {
        let color = EdgeRGB(red: 300, green: -4, blue: 12)
        XCTAssertEqual(color.red, 255)
        XCTAssertEqual(color.green, 0)
        XCTAssertEqual(color.blue, 12)
        XCTAssertLessThan(EdgeRGB(red: 0, green: 0, blue: 0).luma, 0.01)
        XCTAssertGreaterThan(EdgeRGB(red: 255, green: 255, blue: 255).luma, 0.99)
    }
}

final class PageEdgeSamplesTests: XCTestCase {
    private let white = EdgeRGB(red: 255, green: 255, blue: 255)
    private let dark = EdgeRGB(red: 20, green: 20, blue: 20)
    private let blue = EdgeRGB(red: 0, green: 0, blue: 255)

    func testTheScriptsAnswerIsSplitIntoSamples() {
        let samples = PageEdgeSamples.parse("255,255,255||20,20,20")
        XCTAssertEqual(samples.count, 3)
        XCTAssertEqual(samples[0], white)
        XCTAssertNil(samples[1])
        XCTAssertEqual(samples[2], dark)
        XCTAssertEqual(PageEdgeSamples.parse("").count, 1)
    }

    func testTheMajorityWins() {
        XCTAssertEqual(PageEdgeSamples.choose([dark, white, white]), white)
        XCTAssertEqual(PageEdgeSamples.choose([white, white, dark]), white)
    }

    func testATieGoesToTheMiddleSample() {
        XCTAssertEqual(PageEdgeSamples.choose([dark, white, blue]), white)
        XCTAssertEqual(PageEdgeSamples.choose([dark, white]), dark)
    }

    func testMostlyUnknownSamplesGiveNothing() {
        XCTAssertNil(PageEdgeSamples.choose([nil, white, nil]))
        XCTAssertNil(PageEdgeSamples.choose([nil, nil, nil]))
        XCTAssertNil(PageEdgeSamples.choose([]))
    }

    func testHalfKnownSamplesAreEnough() {
        XCTAssertEqual(PageEdgeSamples.choose([nil, white]), white)
        // A tie between the two known ones: the one nearer the middle.
        XCTAssertEqual(PageEdgeSamples.choose([white, nil, dark, nil]), dark)
    }

    func testTheFallbacksComeInOrder() {
        XCTAssertEqual(PageEdgeSamples.resolve(sampled: white, underPage: dark, theme: blue), white)
        XCTAssertEqual(PageEdgeSamples.resolve(sampled: nil, underPage: dark, theme: blue), dark)
        XCTAssertEqual(PageEdgeSamples.resolve(sampled: nil, underPage: nil, theme: blue), blue)
        XCTAssertNil(PageEdgeSamples.resolve(sampled: nil, underPage: nil, theme: nil))
    }

    func testTheSamplingScriptReturnsOneStringOfThreeSamples() {
        XCTAssertTrue(PhoneSurface.sampleScript.contains("elementsFromPoint"))
        XCTAssertTrue(PhoneSurface.sampleScript.contains("[0.1, 0.5, 0.9]"))
    }

    func testTheTopScriptSamplesNearTheTop() {
        XCTAssertTrue(PhoneSurface.topSampleScript.contains("const y = 1;"))
        XCTAssertFalse(PhoneSurface.topSampleScript.contains("h - 2"))
        XCTAssertTrue(PhoneSurface.topSampleScript.contains("elementsFromPoint"))
    }
}

final class PhoneSurfaceFillTests: XCTestCase {
    func testTheStartPageLeavesTheSurfaceClear() {
        let color = EdgeRGB(red: 1, green: 2, blue: 3)
        XCTAssertEqual(PhoneSurface.fill(hasPage: false, color: nil), .clear)
        XCTAssertEqual(PhoneSurface.fill(hasPage: false, color: color), .clear)
    }

    func testAPageUsesItsColourOrTheSystemBackgroundUntilItHasOne() {
        let color = EdgeRGB(red: 1, green: 2, blue: 3)
        XCTAssertEqual(PhoneSurface.fill(hasPage: true, color: color), .color(color))
        XCTAssertEqual(PhoneSurface.fill(hasPage: true, color: nil), .system)
    }
}

final class PhoneStatusBarContentTests: XCTestCase {
    func testALightStripGetsDarkText() {
        let white = PhoneSurface.Fill.color(EdgeRGB(red: 255, green: 255, blue: 255))
        let cream = PhoneSurface.Fill.color(EdgeRGB(red: 250, green: 240, blue: 200))
        XCTAssertEqual(PhoneSurface.statusBarContent(for: white), .dark)
        XCTAssertEqual(PhoneSurface.statusBarContent(for: cream), .dark)
    }

    func testADarkStripGetsLightText() {
        let black = PhoneSurface.Fill.color(EdgeRGB(red: 0, green: 0, blue: 0))
        let navy = PhoneSurface.Fill.color(EdgeRGB(red: 20, green: 30, blue: 80))
        XCTAssertEqual(PhoneSurface.statusBarContent(for: black), .light)
        XCTAssertEqual(PhoneSurface.statusBarContent(for: navy), .light)
    }

    func testThePureColoursByLuma() {
        // Green is bright to the eye, blue is dark.
        XCTAssertEqual(PhoneSurface.statusBarContent(for: .color(EdgeRGB(red: 0, green: 255, blue: 0))), .dark)
        XCTAssertEqual(PhoneSurface.statusBarContent(for: .color(EdgeRGB(red: 0, green: 0, blue: 255))), .light)
    }

    func testTheStartPageAlwaysGetsLightTextAndALoadingPageFollowsTheSystem() {
        XCTAssertEqual(PhoneSurface.statusBarContent(for: .clear), .light)
        XCTAssertEqual(PhoneSurface.statusBarContent(for: .system), .automatic)
    }
}

final class PageEdgeSamplingRateTests: XCTestCase {
    func testScrollingSamplesOnceNowAndThenOncePerInterval() {
        var throttle = UpdateThrottle(interval: 0.3)
        XCTAssertEqual(throttle.request(now: 1.0), .now)
        guard case .after(let wait) = throttle.request(now: 1.05) else {
            return XCTFail("a scroll event inside the interval waits")
        }
        XCTAssertEqual(wait, 0.25, accuracy: 0.0001)
        // The rest of the scroll adds no timers: one trailing sample, when scrolling settles.
        for step in 1...20 {
            XCTAssertEqual(throttle.request(now: 1.05 + Double(step) * 0.01), .planned)
        }
        throttle.sent(now: 1.3)
        XCTAssertFalse(throttle.isPlanned)
    }

    func testTheKeysAreRead() {
        let values: [String: SchemaValue] = [
            "layout.phone_surface_fade": .float(0.5),
            "layout.phone_surface_sample_ms": .int(100),
        ]
        let read = BarScrollOptions { values[$0] }
        XCTAssertEqual(read.surfaceFade, 0.5, accuracy: 0.0001)
        XCTAssertEqual(read.surfaceSampleInterval, 0.1, accuracy: 0.0001)
        XCTAssertEqual(BarScrollOptions().surfaceFade, 0.25, accuracy: 0.0001)
        XCTAssertEqual(BarScrollOptions().surfaceSampleInterval, 0.3, accuracy: 0.0001)
        let negative = BarScrollOptions { _ in .float(-1) }
        XCTAssertEqual(negative.surfaceFade, 0.25, accuracy: 0.0001)
    }
}

final class BarScrollRebaseTests: XCTestCase {
    private let options = BarScrollOptions()

    func testARebaseKeepsTheStateAndRestartsTheDirectionFromThere() {
        var tracker = BarScrollTracker()
        tracker.update(offset: 50, options: options)
        tracker.update(offset: 300, options: options)
        XCTAssertTrue(tracker.isMinimized)
        // The viewport grew by 70 pt at the end of the page: the offset dropped by itself.
        tracker.rebase(offset: 230)
        XCTAssertTrue(tracker.isMinimized)
        // Without the rebase this small step would count from 300 and expand the bar.
        tracker.update(offset: 225, options: options)
        XCTAssertTrue(tracker.isMinimized)
        tracker.update(offset: 200, options: options)
        XCTAssertFalse(tracker.isMinimized)
    }
}
