import Foundation

/// Passes a burst of changes on at a human rate: the first change at once, the ones that follow
/// within `interval` as one trailing update at the end of it (never lost, never more often).
/// Times are seconds on any monotonic clock (`Coalescing.now()`). Pure, so it is tested alone;
/// the caller runs the timer.
public struct UpdateThrottle: Equatable, Sendable {
    /// What the caller does with a change.
    public enum Decision: Equatable, Sendable {
        /// Pass it on now.
        case now
        /// Pass it on after this many seconds (start one timer).
        case after(TimeInterval)
        /// A trailing update is already planned: it will carry this change too.
        case planned
    }

    public let interval: TimeInterval
    private var lastSent: TimeInterval?
    /// A trailing update is planned (its timer runs).
    public private(set) var isPlanned = false

    public init(interval: TimeInterval) {
        self.interval = max(0, interval)
    }

    /// A change happened at `now`.
    public mutating func request(now: TimeInterval) -> Decision {
        if isPlanned { return .planned }
        guard let lastSent, interval > 0 else {
            lastSent = now
            return .now
        }
        let wait = lastSent + interval - now
        if wait <= 0 {
            self.lastSent = now
            return .now
        }
        isPlanned = true
        return .after(wait)
    }

    /// The state went out at `now` (the planned update, or another one that carried the change):
    /// nothing is pending any more and the interval counts from here.
    public mutating func sent(now: TimeInterval) {
        lastSent = now
        isPlanned = false
    }
}

/// "Do it once things have been quiet for `delay`": every poke moves the deadline; one waiter
/// sleeps until it, looks again, and fires once it has passed. This replaces cancelling and
/// starting a task on every event (scrolling reports 60 to 120 offsets a second). Pure; times are
/// seconds on a monotonic clock.
public struct SettleDeadline: Equatable, Sendable {
    public let delay: TimeInterval
    /// When the wait ends (nil: no wait runs).
    public private(set) var due: TimeInterval?

    public init(delay: TimeInterval) {
        self.delay = max(0, delay)
    }

    /// Something changed at `now`: the wait ends `delay` from now. True when no wait was running,
    /// so the caller starts the waiter.
    @discardableResult
    public mutating func poke(now: TimeInterval) -> Bool {
        let start = due == nil
        due = now + delay
        return start
    }

    /// How long the waiter still sleeps (0: the deadline has passed, fire).
    public func remaining(now: TimeInterval) -> TimeInterval {
        guard let due else { return 0 }
        return max(0, due - now)
    }

    /// The waiter fired or was cancelled.
    public mutating func finish() {
        due = nil
    }
}

public enum Coalescing {
    /// Seconds since boot (monotonic, unaffected by clock changes).
    public static func now() -> TimeInterval {
        ProcessInfo.processInfo.systemUptime
    }
}
