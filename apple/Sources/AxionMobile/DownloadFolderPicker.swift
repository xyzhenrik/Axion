#if os(iOS)
    import AxionUI
    import Foundation
    import UIKit
    import UniformTypeIdentifiers

    /// Shows the system's folder picker for `DownloadFolderGrant`: the first download asks once
    /// for the Files folder to save into (Settings > Download Location changes it). iOS has no
    /// public address for the Files app's own "Downloads" folder, so the picker starts at the
    /// folder granted before, else at the app's own folder; the user taps Downloads.
    @MainActor
    final class DownloadFolderPicker: NSObject, UIDocumentPickerDelegate {
        private var completion: (@MainActor (URL?) -> Void)?
        /// Keeps the delegate alive while the picker is up (a picker holds its delegate weakly).
        private static var current: DownloadFolderPicker?

        /// Presents the picker over the topmost view controller; `completion` gets the chosen
        /// folder, or nil when it was cancelled or nothing could be presented.
        static func present(startingAt folder: URL?, completion: @escaping @MainActor (URL?) -> Void) {
            guard let presenter = topViewController() else {
                completion(nil)
                return
            }
            let handler = DownloadFolderPicker()
            handler.completion = completion
            current = handler
            let picker = UIDocumentPickerViewController(forOpeningContentTypes: [.folder])
            picker.allowsMultipleSelection = false
            picker.directoryURL = folder ?? FileManager.default.urls(for: .documentDirectory, in: .userDomainMask).first
            picker.delegate = handler
            presenter.present(picker, animated: true)
        }

        private static func topViewController() -> UIViewController? {
            let scenes = UIApplication.shared.connectedScenes.compactMap { $0 as? UIWindowScene }
            let active = scenes.first { $0.activationState == .foregroundActive } ?? scenes.first
            let window = active?.windows.first { $0.isKeyWindow } ?? active?.windows.first
            var top = window?.rootViewController
            while let presented = top?.presentedViewController { top = presented }
            return top
        }

        private func finish(_ url: URL?) {
            let done = completion
            completion = nil
            Self.current = nil
            done?(url)
        }

        nonisolated func documentPicker(_ controller: UIDocumentPickerViewController, didPickDocumentsAt urls: [URL]) {
            let first = urls.first
            MainActor.assumeIsolated { finish(first) }
        }

        nonisolated func documentPickerWasCancelled(_ controller: UIDocumentPickerViewController) {
            MainActor.assumeIsolated { finish(nil) }
        }
    }
#endif
