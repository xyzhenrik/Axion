import AppKit

/// Snapshots of the app's own windows for CI (no screen-recording permission needed):
/// each visible window is drawn into a PNG, and `windows.txt` lists the window numbers so the
/// workflow can also take real composited shots with `screencapture -l <number>`.
///
/// Note: the in-app snapshot draws the view tree, so materials and glass may look flat in it;
/// the `screencapture` shots are the faithful ones.
@MainActor
enum WindowCapture {
    static func schedule(_ options: LaunchOptions) {
        guard let directory = options.captureDirectory else { return }
        Task { @MainActor in
            try? await Task.sleep(nanoseconds: UInt64(max(options.captureAfter, 0) * 1_000_000_000))
            capture(into: directory, prefix: options.capturePrefix)
            if options.quitAfterCapture {
                NSApp.terminate(nil)
            }
        }
    }

    static func capture(into directory: URL, prefix: String) {
        try? FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
        var listing = ""
        let windows = NSApp.windows.filter { $0.isVisible && $0.frame.width > 200 && $0.frame.height > 150 }
        for (number, window) in windows.enumerated() {
            let name = "\(prefix)-\(number)-\(slug(window.title))"
            listing += "\(window.windowNumber) \(name)\n"
            // The frame view (the content view's superview) includes the toolbar and title bar.
            guard let view = window.contentView?.superview ?? window.contentView,
                let bitmap = view.bitmapImageRepForCachingDisplay(in: view.bounds)
            else { continue }
            view.cacheDisplay(in: view.bounds, to: bitmap)
            if let png = bitmap.representation(using: .png, properties: [:]) {
                try? png.write(to: directory.appendingPathComponent("\(name)-inapp.png"))
            }
        }
        // Written last: the workflow waits for this file.
        try? listing.write(
            to: directory.appendingPathComponent("\(prefix)-windows.txt"), atomically: true, encoding: .utf8)
    }

    private static func slug(_ title: String) -> String {
        let kept = title.lowercased().map { $0.isLetter || $0.isNumber ? $0 : "-" }
        let text = String(kept).trimmingCharacters(in: CharacterSet(charactersIn: "-"))
        return text.isEmpty ? "window" : String(text.prefix(40))
    }
}
