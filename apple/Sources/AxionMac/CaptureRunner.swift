import AppKit
import AxionKit
import AxionUI
import SwiftUI

/// The app's models, for code outside the SwiftUI scenes (the app delegate, the capture mode).
@MainActor
enum AppContext {
    static var browser: BrowserModel?
    static var settings: SettingsModel?
    /// Saves the browser window's tabs for session restore.
    static var session: SessionKeeper?
    /// The windows made after the first one (File > New Window).
    static var windows: MacWindows?
    /// The interface language; the page host's own strings (menus, questions) follow it.
    static var localizer = Localizer(language: "en") {
        didSet { WebKitPageHost.localizer = localizer }
    }
}

/// The capture mode (`--capture-dir`), for CI screenshots on a headless runner: makes sure the
/// browser window (and with `--open-settings` the Settings window) is on screen, draws them
/// into PNGs with `WindowSnapshot`, writes `PREFIX-windows.txt` and quits. Every step is logged.
///
/// When SwiftUI shows no window (launched from a script without a foreground session), the
/// views are hosted in windows of our own, so there is always something to draw.
@MainActor
enum CaptureRunner {
    private static var prepared = false
    private static var started = false
    private static var activity: NSObjectProtocol?
    private static var ownWindows: [NSWindow] = []

    /// Called first thing in the app's `init`: opens the log and arms the watchdog, so a hang
    /// before `applicationDidFinishLaunching` still leaves a log and ends the process.
    static func prepare(_ options: LaunchOptions) {
        guard let directory = options.captureDirectory, !prepared else { return }
        prepared = true
        CaptureLog.shared.open(directory: directory, prefix: options.capturePrefix)
        captureLog("capture mode, arguments: \(CommandLine.arguments.dropFirst().joined(separator: " "))")
        captureLog(
            "directory \(directory.path), prefix \(options.capturePrefix), after \(options.captureAfter) s, "
                + "settings \(options.openSettings), urls \(options.launchURLs.map(\.absoluteString))")
        let selected = options.selectTab.map { String($0) } ?? "-"
        var size = "default"
        if let windowSize = options.windowSize {
            size = String(Int(windowSize.width)) + "x" + String(Int(windowSize.height))
        }
        captureLog(
            "select tab \(selected), demo audio \(options.demoAudio), hide sidebar \(options.hideSidebar), "
                + "window size \(size)")
        captureLog("profile \(options.profileDirectory.path), config \(options.configDirectory.path)")

        // No App Nap: the runner has no user, so a background app's timers would be throttled.
        activity = ProcessInfo.processInfo.beginActivity(
            options: [.userInitiated, .latencyCritical], reason: "CI window capture")

        let timeout = options.captureTimeout
        DispatchQueue.global().asyncAfter(deadline: .now() + timeout) {
            captureLog("watchdog: still running after \(timeout) s, exiting with status 3")
            exit(3)
        }
    }

    /// Called from `applicationDidFinishLaunching`: shows the windows, captures them, quits.
    static func start(_ options: LaunchOptions) {
        guard let directory = options.captureDirectory, !started else { return }
        started = true
        prepare(options)
        captureLog("did finish launching, language \(AppContext.localizer.language)")
        NSApp.setActivationPolicy(.regular)
        NSApp.activate()
        captureLog("activation policy regular, active: \(NSApp.isActive)")

        Task { @MainActor in
            await run(options, directory: directory)
        }
    }

    private static func run(_ options: LaunchOptions, directory: URL) async {
        await pause(1)
        logWindows("one second after launch")
        showBrowserWindow(options)
        var waited = 1.0
        if options.openSettings {
            await pause(1.5)
            waited += 1.5
            showSettingsWindow()
        }
        await pause(max(options.captureAfter - waited, 1))
        logWindows("before capture")

        // Invisible windows can still be drawn in-app, so they are the fallback.
        let visible = contentWindows().filter { $0.isVisible }
        let windows = visible.isEmpty ? contentWindows() : visible
        if visible.isEmpty {
            captureLog("no visible window; drawing the \(windows.count) invisible ones")
        }
        let listing = WindowSnapshot.capture(windows, into: directory, prefix: options.capturePrefix)
        let listingURL = directory.appendingPathComponent("\(options.capturePrefix)-windows.txt")
        do {
            try (listing.map { "\($0)\n" }.joined()).write(to: listingURL, atomically: true, encoding: .utf8)
            captureLog("wrote \(listingURL.lastPathComponent) (\(listing.count) windows)")
        } catch {
            captureLog("writing \(listingURL.lastPathComponent) failed: \(error.localizedDescription)")
        }

        if options.captureLinger > 0 {
            captureLog("waiting \(options.captureLinger) s for screencapture")
            await pause(options.captureLinger)
        }
        captureLog("quitting")
        DispatchQueue.global().asyncAfter(deadline: .now() + 5) {
            captureLog("terminate did not finish, exiting")
            exit(0)
        }
        NSApp.terminate(nil)
    }

    // MARK: Windows

    /// Windows big enough to be the browser or Settings (no menus, panels or tool tips).
    private static func contentWindows() -> [NSWindow] {
        NSApp.windows.filter {
            !($0 is NSPanel) && $0.contentView != nil && $0.frame.width >= 300 && $0.frame.height >= 200
        }
    }

    private static func isSettings(_ window: NSWindow) -> Bool {
        (window.identifier?.rawValue ?? "").localizedCaseInsensitiveContains("settings")
    }

    private static func showBrowserWindow(_ options: LaunchOptions) {
        let existing = contentWindows().filter { !isSettings($0) }
        if existing.isEmpty {
            captureLog("SwiftUI made no browser window; hosting BrowserWindow in a window of our own")
            guard let model = AppContext.browser else {
                captureLog("no browser model, cannot host the browser window")
                return
            }
            let root = BrowserWindow(
                model: model, openSettingsAtLaunch: options.openSettings, showsSidebar: !options.hideSidebar
            )
            .environment(\.localizer, AppContext.localizer)
            host(
                root, title: "Axion", identifier: "axion-capture-browser",
                size: options.windowSize ?? NSSize(width: 1280, height: 820))
            for window in ownWindows where window.identifier?.rawValue == "axion-capture-browser" {
                resize(window, to: options.windowSize)
            }
            return
        }
        for window in existing {
            bringForward(window)
            resize(window, to: options.windowSize)
        }
    }

    /// `--window-size`: sets the content size and moves the window to the screen's top left, so
    /// as much as possible of it is on screen (the runner's display may be smaller than the
    /// window; the in-app snapshots draw the whole window either way).
    private static func resize(_ window: NSWindow, to size: NSSize?) {
        guard let size else { return }
        let before = window.frame
        window.setContentSize(size)
        if let visible = (window.screen ?? NSScreen.main)?.visibleFrame {
            window.setFrameTopLeftPoint(NSPoint(x: visible.minX, y: visible.maxY))
            captureLog("screen visible frame \(Int(visible.width))x\(Int(visible.height))")
        }
        let after = window.frame
        captureLog(
            "window #\(window.windowNumber) resized for content \(Int(size.width))x\(Int(size.height)): "
                + "\(Int(before.width))x\(Int(before.height)) -> \(Int(after.width))x\(Int(after.height))")
    }

    private static func showSettingsWindow() {
        let existing = contentWindows().filter { isSettings($0) }
        if existing.isEmpty {
            captureLog("no Settings window from openSettings; hosting SettingsRootView in a window of our own")
            guard let model = AppContext.settings else {
                captureLog("no settings model, cannot host the Settings window")
                return
            }
            let root = SettingsRootView(model: model)
                .environment(\.localizer, AppContext.localizer)
            host(
                root, title: AppContext.localizer("Settings"), identifier: "axion-capture-settings",
                size: NSSize(width: 760, height: 560))
            return
        }
        for window in existing {
            bringForward(window)
        }
    }

    private static func bringForward(_ window: NSWindow) {
        if !window.isVisible {
            captureLog("window #\(window.windowNumber) '\(window.title)' is not visible; ordering it front")
        }
        window.makeKeyAndOrderFront(nil)
        window.orderFrontRegardless()
    }

    private static func host<Content: View>(_ root: Content, title: String, identifier: String, size: NSSize) {
        let controller = NSHostingController(rootView: root)
        controller.sceneBridgingOptions = [.toolbars, .title]
        let window = NSWindow(
            contentRect: NSRect(origin: .zero, size: size),
            styleMask: [.titled, .closable, .miniaturizable, .resizable, .fullSizeContentView],
            backing: .buffered, defer: false)
        window.contentViewController = controller
        window.title = title
        window.identifier = NSUserInterfaceItemIdentifier(identifier)
        window.isReleasedWhenClosed = false
        window.toolbarStyle = .unified
        window.setContentSize(size)
        window.center()
        window.makeKeyAndOrderFront(nil)
        window.orderFrontRegardless()
        ownWindows.append(window)
        captureLog("hosted window #\(window.windowNumber) '\(title)', visible: \(window.isVisible)")
    }

    private static func logWindows(_ moment: String) {
        captureLog("windows \(moment) (\(NSApp.windows.count), app active: \(NSApp.isActive)):")
        for window in NSApp.windows {
            let frame = window.frame
            captureLog(
                "  #\(window.windowNumber) \(type(of: window)) '\(window.title)' id=\(window.identifier?.rawValue ?? "-") "
                    + "visible=\(window.isVisible) key=\(window.isKeyWindow) "
                    + "frame=\(Int(frame.minX)),\(Int(frame.minY)) \(Int(frame.width))x\(Int(frame.height)) "
                    + "content=\(window.contentView.map { String(describing: type(of: $0)) } ?? "-")")
        }
    }

    private static func pause(_ seconds: Double) async {
        try? await Task.sleep(nanoseconds: UInt64(max(seconds, 0) * 1_000_000_000))
    }
}
