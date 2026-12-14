import AppKit
import CoreGraphics
import Foundation

/// Draws the app's own windows into PNG files. None of this needs the screen-recording
/// permission, so it works on a headless CI runner. Per window up to three files:
///
///   NAME-inapp.png     `cacheDisplay` of the frame view (title bar, toolbar and content)
///   NAME-layer.png     the content view's layer tree (`CALayer.render`), a second opinion
///   NAME-cgwindow.png  the window server's image of our own window (faithful, with materials)
///
/// Materials and web content may look flat or empty in the first two; the log says when an
/// image is a single colour.
@MainActor
enum WindowSnapshot {
    /// Captures `windows` and returns the listing lines `WINDOWNUMBER NAME` (for `screencapture -l`).
    static func capture(_ windows: [NSWindow], into directory: URL, prefix: String) -> [String] {
        try? FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
        var listing: [String] = []
        for (index, window) in windows.enumerated() {
            let name = "\(prefix)-\(index)-\(slug(window.title))"
            captureLog("capturing window \(index) #\(window.windowNumber) '\(window.title)' as \(name)")
            window.contentView?.layoutSubtreeIfNeeded()
            window.displayIfNeeded()
            if let frameView = window.contentView?.superview ?? window.contentView {
                write(cached(frameView), to: directory, name: "\(name)-inapp")
            }
            if let content = window.contentView {
                write(layerImage(content), to: directory, name: "\(name)-layer")
            }
            write(windowServerImage(window), to: directory, name: "\(name)-cgwindow")
            listing.append("\(window.windowNumber) \(name)")
        }
        return listing
    }

    private static func cached(_ view: NSView) -> NSBitmapImageRep? {
        guard view.bounds.width > 0, view.bounds.height > 0,
            let rep = view.bitmapImageRepForCachingDisplay(in: view.bounds)
        else { return nil }
        view.cacheDisplay(in: view.bounds, to: rep)
        return rep
    }

    private static func layerImage(_ view: NSView) -> NSBitmapImageRep? {
        guard let layer = view.layer else { return nil }
        let scale = view.window?.backingScaleFactor ?? 2
        let width = Int(view.bounds.width * scale)
        let height = Int(view.bounds.height * scale)
        guard width > 0, height > 0,
            let context = CGContext(
                data: nil, width: width, height: height, bitsPerComponent: 8, bytesPerRow: 0,
                space: CGColorSpaceCreateDeviceRGB(),
                bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)
        else { return nil }
        context.scaleBy(x: scale, y: scale)
        layer.render(in: context)
        guard let image = context.makeImage() else { return nil }
        return NSBitmapImageRep(cgImage: image)
    }

    /// `CGWindowListCreateImage(CGRect, CGWindowListOption, CGWindowID, CGWindowImageOption)`.
    private typealias CreateWindowImage = @convention(c) (CGRect, UInt32, UInt32, UInt32) -> Unmanaged<CGImage>?

    /// The window server's picture of one of our windows. Capturing the process's own windows
    /// needs no permission. The function is obsoleted in the macOS 15 SDK, so it is looked up
    /// at run time; it still exists in the system library.
    private static func windowServerImage(_ window: NSWindow) -> NSBitmapImageRep? {
        // RTLD_DEFAULT is ((void *)-2) on Darwin.
        guard let symbol = dlsym(UnsafeMutableRawPointer(bitPattern: -2), "CGWindowListCreateImage") else {
            captureLog("  CGWindowListCreateImage is not available")
            return nil
        }
        let create = unsafeBitCast(symbol, to: CreateWindowImage.self)
        let includingWindow: UInt32 = 1 << 3  // kCGWindowListOptionIncludingWindow
        let imageOptions: UInt32 = (1 << 0) | (1 << 3)  // BoundsIgnoreFraming | BestResolution
        guard
            let image = create(.null, includingWindow, UInt32(clamping: window.windowNumber), imageOptions)?
                .takeRetainedValue()
        else { return nil }
        return NSBitmapImageRep(cgImage: image)
    }

    private static func write(_ rep: NSBitmapImageRep?, to directory: URL, name: String) {
        guard let rep else {
            captureLog("  \(name): no image")
            return
        }
        guard let png = rep.representation(using: .png, properties: [:]) else {
            captureLog("  \(name): PNG encoding failed")
            return
        }
        let url = directory.appendingPathComponent("\(name).png")
        do {
            try png.write(to: url)
            let blank = isSingleColour(rep) ? ", looks blank (one colour)" : ""
            captureLog("  wrote \(url.lastPathComponent): \(rep.pixelsWide)x\(rep.pixelsHigh), \(png.count) bytes\(blank)")
        } catch {
            captureLog("  writing \(url.lastPathComponent) failed: \(error.localizedDescription)")
        }
    }

    /// Samples an 8 x 8 grid: true when every sample has the colour of the first pixel.
    private static func isSingleColour(_ rep: NSBitmapImageRep) -> Bool {
        guard rep.pixelsWide > 0, rep.pixelsHigh > 0 else { return true }
        let first = rep.colorAt(x: 0, y: 0)
        for column in 1...8 {
            for row in 1...8 {
                let sample = rep.colorAt(x: rep.pixelsWide * column / 9, y: rep.pixelsHigh * row / 9)
                if sample != first { return false }
            }
        }
        return true
    }

    static func slug(_ title: String) -> String {
        let kept = title.lowercased().map { $0.isLetter || $0.isNumber ? $0 : "-" }
        let text = String(kept).trimmingCharacters(in: CharacterSet(charactersIn: "-"))
        return text.isEmpty ? "window" : String(text.prefix(40))
    }
}
