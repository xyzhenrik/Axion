import AxionUI
import XCTest

final class CoalescingTests: XCTestCase {
    // MARK: UpdateThrottle

    func testTheFirstChangeGoesOutAtOnce() {
        var throttle = UpdateThrottle(interval: 0.25)
        XCTAssertEqual(throttle.request(now: 10), .now)
        XCTAssertFalse(throttle.isPlanned)
    }

    func testABurstBecomesOneTrailingUpdate() {
        var throttle = UpdateThrottle(interval: 0.25)
        XCTAssertEqual(throttle.request(now: 10), .now)
        guard case .after(let wait) = throttle.request(now: 10.1) else {
            return XCTFail("a change inside the interval waits")
        }
        XCTAssertEqual(wait, 0.15, accuracy: 0.0001)
        XCTAssertEqual(throttle.request(now: 10.2), .planned)
        XCTAssertEqual(throttle.request(now: 10.24), .planned)
        throttle.sent(now: 10.25)
        XCTAssertFalse(throttle.isPlanned)
        // The interval counts from the trailing update.
        guard case .after(let next) = throttle.request(now: 10.3) else {
            return XCTFail("still inside the interval")
        }
        XCTAssertEqual(next, 0.2, accuracy: 0.0001)
    }

    func testAChangeAfterAQuietIntervalGoesOutAtOnce() {
        var throttle = UpdateThrottle(interval: 0.25)
        XCTAssertEqual(throttle.request(now: 10), .now)
        XCTAssertEqual(throttle.request(now: 11), .now)
    }

    func testAnotherUpdateCarriesThePendingChange() {
        var throttle = UpdateThrottle(interval: 0.25)
        XCTAssertEqual(throttle.request(now: 10), .now)
        XCTAssertNotEqual(throttle.request(now: 10.1), .now)
        // A navigation published the whole state meanwhile.
        throttle.sent(now: 10.15)
        XCTAssertFalse(throttle.isPlanned)
        XCTAssertEqual(throttle.request(now: 10.5), .now)
    }

    func testAZeroIntervalPassesEveryChange() {
        var throttle = UpdateThrottle(interval: 0)
        XCTAssertEqual(throttle.request(now: 1), .now)
        XCTAssertEqual(throttle.request(now: 1), .now)
        XCTAssertEqual(UpdateThrottle(interval: -3).interval, 0)
    }

    // MARK: SettleDeadline

    func testTheFirstPokeStartsTheWaiter() {
        var deadline = SettleDeadline(delay: 1.5)
        XCTAssertEqual(deadline.remaining(now: 3), 0, "no wait runs")
        XCTAssertTrue(deadline.poke(now: 3))
        XCTAssertEqual(deadline.remaining(now: 3), 1.5, accuracy: 0.0001)
    }

    func testLaterPokesMoveTheDeadline() {
        var deadline = SettleDeadline(delay: 1.5)
        deadline.poke(now: 3)
        XCTAssertFalse(deadline.poke(now: 4), "the running waiter sleeps on")
        XCTAssertEqual(deadline.remaining(now: 4.5), 1, accuracy: 0.0001)
        XCTAssertEqual(deadline.remaining(now: 6), 0)
    }

    func testFinishingEndsTheWait() {
        var deadline = SettleDeadline(delay: 1.5)
        deadline.poke(now: 3)
        deadline.finish()
        XCTAssertNil(deadline.due)
        XCTAssertTrue(deadline.poke(now: 10), "a new wait starts")
    }
}
