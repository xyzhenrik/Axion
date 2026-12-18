import AxionKit
import Foundation
import UserNotifications

/// What the downloads controller tells the system's notifications.
@MainActor
public protocol DownloadNotifying: AnyObject {
    /// Called when a download starts: asks the system for permission the first time (never at
    /// launch).
    func prepare()
    /// A download finished or failed.
    func notify(_ item: DownloadItem, _ t: Localizer)
    /// The user tapped a notification: the download's id.
    var onOpen: ((Int64) -> Void)? { get set }
}

/// A notifier that does nothing (tests, a profile-less window).
@MainActor
public final class SilentDownloadNotifier: DownloadNotifying {
    public var onOpen: ((Int64) -> Void)?
    public init() {}
    public func prepare() {}
    public func notify(_ item: DownloadItem, _ t: Localizer) {}
}

/// Local notifications when a download finishes or fails (`downloads.notify_when_finished`).
/// Permission is asked for when the first download starts. While the app is in front no banner
/// is shown (the toolbar and the list show the result); tapping one opens the file (Mac) or the
/// Downloads screen.
///
/// `UNUserNotificationCenter` needs an app bundle: when the process is not one (`swift run`, the
/// test runner) every call does nothing.
@MainActor
public final class DownloadNotifier: NSObject, DownloadNotifying, UNUserNotificationCenterDelegate {
    public var onOpen: ((Int64) -> Void)?
    private var asked = false
    private var delegateInstalled = false

    public override init() {
        super.init()
    }

    private static var hasBundle: Bool {
        Bundle.main.bundleURL.pathExtension == "app"
    }

    private func center() -> UNUserNotificationCenter? {
        guard Self.hasBundle else { return nil }
        let center = UNUserNotificationCenter.current()
        if !delegateInstalled {
            center.delegate = self
            delegateInstalled = true
        }
        return center
    }

    /// Makes the notification delegate known early, so a tap that launches the app is delivered.
    public func installDelegate() {
        _ = center()
    }

    public func prepare() {
        guard !asked, let center = center() else { return }
        asked = true
        center.getNotificationSettings { settings in
            guard settings.authorizationStatus == .notDetermined else { return }
            center.requestAuthorization(options: [.alert, .sound]) { _, _ in }
        }
    }

    public func notify(_ item: DownloadItem, _ t: Localizer) {
        guard let center = center() else { return }
        let content = UNMutableNotificationContent()
        switch item.state {
        case .complete:
            content.title = t("Download Complete")
            content.body = item.displayName
            content.sound = .default
        case .failed:
            content.title = t("Download Failed")
            content.body = item.note.isEmpty ? item.displayName : "\(item.displayName) - \(item.note)"
        default:
            return
        }
        content.userInfo = ["download-id": String(item.id)]
        let request = UNNotificationRequest(
            identifier: "axion-download-\(item.id)-\(item.state.rawValue)", content: content, trigger: nil)
        center.add(request) { _ in }
    }

    nonisolated public func userNotificationCenter(
        _ center: UNUserNotificationCenter, didReceive response: UNNotificationResponse,
        withCompletionHandler completionHandler: @escaping () -> Void
    ) {
        let text = response.notification.request.content.userInfo["download-id"] as? String
        Task { @MainActor in
            if let text, let id = Int64(text) { self.onOpen?(id) }
            completionHandler()
        }
    }

    nonisolated public func userNotificationCenter(
        _ center: UNUserNotificationCenter, willPresent notification: UNNotification,
        withCompletionHandler completionHandler: @escaping (UNNotificationPresentationOptions) -> Void
    ) {
        // Only called while the app is in front: its own UI shows the result.
        completionHandler([])
    }
}
