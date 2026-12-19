import AxionKit
import Foundation
import WebKit

/// What page translation needs of a tab's page: a way to run the translation script and its
/// messages. Only `WebKitPageHost` has it; hosts of tests and the previews do not translate.
@MainActor
public protocol PageTranslationHost: PageHost {
    /// The desktop's translation script (`page.js`), injected into top-level documents. Set
    /// before the first page loads.
    var translatePageScript: String? { get set }
    /// Runs a translation script (start, apply, fail, stop, report) in the page.
    func runTranslateScript(_ script: String)
    /// The page script (or the host: a new document) reported.
    var onTranslateMessage: ((TranslateMessage) -> Void)? { get set }
}

extension WebKitPageHost: PageTranslationHost {
    public func runTranslateScript(_ script: String) {
        webView.evaluateJavaScript(script, in: nil, in: translateWorld, completionHandler: nil)
    }

    /// A message of the translation script (its console hook, see `PageTranslationController.shim`).
    fileprivate func translateMessage(_ body: Any) {
        guard let text = body as? String, let message = TranslateMessage.parse(text) else { return }
        onTranslateMessage?(message)
    }
}

/// Forwards the translation script's messages to its host without keeping it alive.
final class TranslateMessageProxy: NSObject, WKScriptMessageHandler {
    private weak var host: WebKitPageHost?

    init(host: WebKitPageHost) {
        self.host = host
    }

    func userContentController(
        _ userContentController: WKUserContentController, didReceive message: WKScriptMessage
    ) {
        MainActor.assumeIsolated {
            host?.receiveTranslateMessage(message.body)
        }
    }
}

extension WebKitPageHost {
    func receiveTranslateMessage(_ body: Any) {
        translateMessage(body)
    }
}
