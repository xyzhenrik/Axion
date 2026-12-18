import AppIntents
import AxionActivity
import Foundation

/// The button of the download Live Activity. Compiled into the app and the widget extension (a
/// `LiveActivityIntent` is run by the system in the app's process, so `perform()` executes in
/// the app): it only posts a notification, which `DownloadLiveActivity` (AxionMobile) turns into
/// pause or resume on the downloads controller. No app group is needed.
struct DownloadsPauseIntent: LiveActivityIntent {
    static var title: LocalizedStringResource = "Pause or Resume Downloads"

    /// True: resume the paused downloads. False: pause the running ones.
    @Parameter(title: "Resume", default: false)
    var resume: Bool

    init() {}

    init(resume: Bool) {
        self.resume = resume
    }

    func perform() async throws -> some IntentResult {
        let resume = self.resume
        await MainActor.run {
            NotificationCenter.default.post(
                name: DownloadActivityBridge.pauseRequested, object: nil,
                userInfo: [DownloadActivityBridge.resumeKey: resume])
        }
        return .result()
    }
}
