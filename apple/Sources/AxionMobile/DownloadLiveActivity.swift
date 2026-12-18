#if os(iOS)
    import ActivityKit
    import AxionActivity
    import AxionKit
    import AxionUI
    import Foundation
    import Observation

    /// Shows the downloads as a Live Activity (Lock Screen and Dynamic Island): started when the
    /// first download runs, updated at most once a second, ended with a short "Download Complete"
    /// state when everything is done and at once when the downloads were cancelled or the
    /// setting `downloads.live_activity` is turned off.
    ///
    /// It follows `DownloadsController` (`items`, `live`, `settings` are `@Observable`) and does
    /// the decisions through `DownloadActivityMapper` (pure, tested). The activity is updated
    /// only while the app runs: iOS suspends the app soon after it leaves the foreground, and
    /// the activity then keeps its last state until the app runs again (there is no push
    /// server). An activity left over from a run that was killed is ended at launch.
    ///
    /// The Pause button is a `LiveActivityIntent` (`AxionIOS/Shared/DownloadsPauseIntent.swift`)
    /// that the system runs in this process; it posts `DownloadActivityBridge.pauseRequested`.
    @MainActor
    final class DownloadLiveActivity {
        private let controller: DownloadsController
        /// The interface language now (Settings > Language may change it while the app runs).
        private let localizer: () -> Localizer
        private var activity: Activity<DownloadActivityAttributes>?
        private var lastContent: DownloadActivityContent?
        private var lastUpdate: Date?
        /// Ids of the downloads seen running or paused while the activity was up.
        private var tracked = Set<Int64>()
        /// After a refused request (Live Activities off in Settings, too many activities) no new
        /// request is made before this time.
        private var requestBlockedUntil: Date?
        /// Updates and the end go through one chain, so they reach ActivityKit in order.
        private var pending: Task<Void, Never>?
        private var pauseObserver: NSObjectProtocol?
        private var started = false

        /// How long after a refused request the next one may be made.
        static let retryInterval: TimeInterval = 5

        init(controller: DownloadsController, localizer: @escaping () -> Localizer) {
            self.controller = controller
            self.localizer = localizer
        }

        /// Ends an activity a killed run left behind, and starts following the downloads.
        func start() {
            guard !started else { return }
            started = true
            for leftover in Activity<DownloadActivityAttributes>.activities {
                Task { await leftover.end(nil, dismissalPolicy: .immediate) }
            }
            pauseObserver = NotificationCenter.default.addObserver(
                forName: DownloadActivityBridge.pauseRequested, object: nil, queue: .main
            ) { [weak self] note in
                let resume = note.userInfo?[DownloadActivityBridge.resumeKey] as? Bool ?? false
                MainActor.assumeIsolated { self?.pauseRequested(resume: resume) }
            }
            refresh()
            observe()
        }

        /// Calls `refresh` after every change of the downloads (the controller changes its list
        /// twice a second while a transfer runs; `refresh` throttles).
        private func observe() {
            withObservationTracking {
                _ = controller.items
                _ = controller.live
                _ = controller.settings
            } onChange: { [weak self] in
                Task { @MainActor [weak self] in
                    self?.refresh()
                    self?.observe()
                }
            }
        }

        private func pauseRequested(resume: Bool) {
            if resume {
                for item in controller.items where item.state == .paused { controller.resume(item.id) }
            } else {
                for item in controller.runningItems { controller.pause(item.id) }
            }
        }

        /// Brings the activity in line with the downloads.
        func refresh(now: Date = Date()) {
            let t = localizer()
            let enabled = controller.settings.liveActivity
            let next =
                enabled ? DownloadActivityMapper.content(items: controller.items, live: controller.live, t) : nil

            guard let next else {
                if activity != nil { finish(enabled: enabled, t) } else { tracked = [] }
                return
            }
            for item in controller.items where item.state.isActive { tracked.insert(item.id) }

            guard let current = activity else {
                begin(next, now: now)
                return
            }
            guard
                DownloadActivityMapper.shouldUpdate(
                    previous: lastContent, next: next, lastUpdate: lastUpdate, now: now)
            else { return }
            lastContent = next
            lastUpdate = now
            enqueue { await current.update(ActivityContent(state: next, staleDate: nil)) }
        }

        private func begin(_ content: DownloadActivityContent, now: Date) {
            if let blocked = requestBlockedUntil, now < blocked { return }
            guard ActivityAuthorizationInfo().areActivitiesEnabled else {
                requestBlockedUntil = now.addingTimeInterval(Self.retryInterval)
                return
            }
            do {
                activity = try Activity<DownloadActivityAttributes>.request(
                    attributes: DownloadActivityAttributes(),
                    content: ActivityContent(state: content, staleDate: nil), pushType: nil)
                lastContent = content
                lastUpdate = now
                requestBlockedUntil = nil
                mobileLog("live activity started")
            } catch {
                requestBlockedUntil = now.addingTimeInterval(Self.retryInterval)
                mobileLog("live activity refused: \(error.localizedDescription)")
            }
        }

        /// No download is running or paused (or the setting went off): the final state when they
        /// finished or failed, else the activity goes away at once.
        private func finish(enabled: Bool, _ t: Localizer) {
            guard let ending = activity else { return }
            activity = nil
            lastContent = nil
            lastUpdate = nil
            let outcome = DownloadActivityMapper.outcome(tracked: tracked, items: controller.items)
            tracked = []
            if enabled, let final = DownloadActivityMapper.finalContent(outcome, t) {
                let dismiss = Date().addingTimeInterval(DownloadActivityMapper.finalLinger)
                enqueue {
                    await ending.end(
                        ActivityContent(state: final, staleDate: nil), dismissalPolicy: .after(dismiss))
                }
            } else {
                enqueue { await ending.end(nil, dismissalPolicy: .immediate) }
            }
        }

        private func enqueue(_ work: @escaping @Sendable () async -> Void) {
            let before = pending
            pending = Task {
                await before?.value
                await work()
            }
        }
    }
#endif
