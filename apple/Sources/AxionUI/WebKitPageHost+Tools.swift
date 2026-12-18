import AxionKit
import Foundation
import WebKit

#if os(macOS)
    import AppKit
#else
    import UIKit
#endif

/// The page tools of `WebKitPageHost`: Find on Page (WebKit's find API; the count from a
/// script), printing, pictures of the page, a zoom for one tab, and the Reader script's messages.
extension WebKitPageHost: PageToolsHost {
    // MARK: Find

    public func find(
        _ text: String, backwards: Bool, caseSensitive: Bool, completion: @escaping @MainActor (Bool) -> Void
    ) {
        guard !text.isEmpty else {
            clearFind()
            completion(true)
            return
        }
        let configuration = WKFindConfiguration()
        configuration.backwards = backwards
        configuration.caseSensitive = caseSensitive
        configuration.wraps = true
        webView.find(text, configuration: configuration) { result in
            // WebKit answers on the main thread.
            MainActor.assumeIsolated { completion(result.matchFound) }
        }
    }

    public func countMatches(of text: String, caseSensitive: Bool, completion: @escaping @MainActor (Int) -> Void) {
        guard !text.isEmpty, let literal = Self.javaScriptString(text) else {
            completion(0)
            return
        }
        let script = """
            (function (query, caseSensitive) {
              const text = document.body ? document.body.innerText : '';
              const haystack = caseSensitive ? text : text.toLowerCase();
              const needle = caseSensitive ? query : query.toLowerCase();
              if (!needle) return 0;
              let count = 0;
              let at = 0;
              while ((at = haystack.indexOf(needle, at)) !== -1) { count += 1; at += needle.length; }
              return count;
            })(\(literal), \(caseSensitive ? "true" : "false"))
            """
        webView.evaluateJavaScript(script) { result, _ in
            let count = (result as? NSNumber)?.intValue ?? 0
            MainActor.assumeIsolated { completion(count) }
        }
    }

    public func clearFind() {
        webView.evaluateJavaScript("window.getSelection().removeAllRanges()", completionHandler: nil)
    }

    /// `text` as a JavaScript string literal (JSON is one).
    static func javaScriptString(_ text: String) -> String? {
        guard let data = try? JSONEncoder().encode([text]), let json = String(data: data, encoding: .utf8) else {
            return nil
        }
        // `["text"]`: the array's brackets come off.
        return String(json.dropFirst().dropLast())
    }

    // MARK: Print

    public func printPage() {
        #if os(macOS)
            let operation = webView.printOperation(with: NSPrintInfo.shared)
            // A web view that is not laid out for printing prints nothing: the view needs a frame.
            operation.view?.frame = webView.bounds
            if let window = webView.window {
                operation.runModal(for: window, delegate: nil, didRun: nil, contextInfo: nil)
            } else {
                operation.run()
            }
        #else
            let info = UIPrintInfo(dictionary: nil)
            info.outputType = .general
            info.jobName = state.title.isEmpty ? "Axion" : state.title
            let controller = UIPrintInteractionController.shared
            controller.printInfo = info
            controller.printFormatter = webView.viewPrintFormatter()
            controller.present(animated: true, completionHandler: nil)
        #endif
    }

    // MARK: Pictures

    public func capturePage(fullPage: Bool, completion: @escaping @MainActor (PageCapture?) -> Void) {
        guard webView.bounds.width > 1, webView.bounds.height > 1, webView.window != nil else {
            completion(nil)
            return
        }
        if fullPage {
            // The whole scrollable page as one PDF page (a snapshot reaches only what is drawn).
            webView.createPDF(configuration: WKPDFConfiguration()) { result in
                let capture = (try? result.get()).map { PageCapture(data: $0, isPDF: true) }
                MainActor.assumeIsolated { completion(capture) }
            }
        } else {
            webView.takeSnapshot(with: WKSnapshotConfiguration()) { image, _ in
                let capture = image.flatMap(Self.pngData(of:)).map { PageCapture(data: $0, isPDF: false) }
                MainActor.assumeIsolated { completion(capture) }
            }
        }
    }

    nonisolated static func pngData(of image: PlatformImage) -> Data? {
        #if os(macOS)
            guard let tiff = image.tiffRepresentation, let bitmap = NSBitmapImageRep(data: tiff) else { return nil }
            return bitmap.representation(using: .png, properties: [:])
        #else
            return image.pngData()
        #endif
    }

    // MARK: Zoom

    public var zoomPercent: Double {
        if let zoomOverride { return zoomOverride }
        guard let appearance else { return 100 }
        let settings = appearance.settings
        guard settings.remembersZoomPerSite else { return settings.zoomDefaultPercent }
        return appearance.overrides(for: webView.url)?.zoomPercent ?? settings.zoomDefaultPercent
    }

    public func setZoomPercent(_ percent: Double?) {
        zoomOverride = percent
        applyPolicy()
    }

    // MARK: Reader view

    public func runReaderScript(_ script: String) {
        webView.evaluateJavaScript(script, in: nil, in: readerWorld, completionHandler: nil)
    }

    /// A message of the Reader script (its console hook, see `ReaderController.shim`).
    fileprivate func readerMessage(_ body: Any) {
        guard let text = body as? String, let message = ReaderMessage.parse(text) else { return }
        onReaderMessage?(message)
    }
}

/// Forwards the Reader script's messages to its host without keeping it alive.
final class ReaderMessageProxy: NSObject, WKScriptMessageHandler {
    private weak var host: WebKitPageHost?

    init(host: WebKitPageHost) {
        self.host = host
    }

    func userContentController(
        _ userContentController: WKUserContentController, didReceive message: WKScriptMessage
    ) {
        MainActor.assumeIsolated {
            host?.receiveReaderMessage(message.body)
        }
    }
}

extension WebKitPageHost {
    func receiveReaderMessage(_ body: Any) {
        readerMessage(body)
    }
}
