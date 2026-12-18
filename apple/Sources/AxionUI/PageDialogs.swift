import AxionKit
import Observation
import SwiftUI

/// How the user answered a page's dialog.
public enum PageDialogAnswer: Equatable, Sendable {
    /// OK / Allow (a prompt's text is in `.text`).
    case ok
    case text(String)
    /// Cancel / Don't Allow, or the dialog was dropped (navigation, "no more dialogs").
    case cancel
}

/// The JavaScript dialogs of one tab (`alert`, `confirm`, `prompt`, and permission questions of
/// the engine): queued, shown one after the other as native alerts (`PageDialogsView`). Every
/// request's handler is called exactly once (WebKit requires it), with `.cancel` when the dialog
/// is dropped.
@MainActor
@Observable
public final class PageDialogCenter {
    public private(set) var queue = PageDialogQueue()
    @ObservationIgnored private var handlers: [UUID: (PageDialogAnswer) -> Void] = [:]

    public init() {}

    /// Queues a dialog. `handler` gets the answer (once).
    public func present(
        kind: PageDialogKind, message: String, host: String, handler: @escaping (PageDialogAnswer) -> Void
    ) {
        let request = PageDialogRequest(kind: kind, message: message, host: host)
        if queue.enqueue(request) {
            handlers[request.id] = handler
        } else {
            // The page was blocked from more dialogs.
            handler(.cancel)
        }
    }

    /// Answers the dialog on screen.
    public func answer(_ answer: PageDialogAnswer) {
        guard let done = queue.finishCurrent() else { return }
        handlers.removeValue(forKey: done.id)?(answer)
    }

    /// "Don't allow more dialogs from this page".
    public func suppress() {
        for dropped in queue.suppress() {
            handlers.removeValue(forKey: dropped.id)?(.cancel)
        }
    }

    /// The page navigated or closed: its dialogs are gone, the counter starts over.
    public func cancelAll() {
        for dropped in queue.reset() {
            handlers.removeValue(forKey: dropped.id)?(.cancel)
        }
    }
}

/// Shows the tab's current dialog as a native alert (the page's host as its title, like Safari).
public struct PageDialogsView: View {
    let center: PageDialogCenter

    public init(center: PageDialogCenter) {
        self.center = center
    }

    public var body: some View {
        if let request = center.queue.current {
            // One alert per request: the id makes the next dialog a new alert (and resets the
            // prompt's text).
            PageDialogAlert(center: center, request: request, offersSuppression: center.queue.offersSuppression)
                .id(request.id)
        } else {
            Color.clear.frame(width: 0, height: 0)
        }
    }
}

private struct PageDialogAlert: View {
    let center: PageDialogCenter
    let request: PageDialogRequest
    let offersSuppression: Bool
    @State private var text: String
    @Environment(\.localizer) private var t

    init(center: PageDialogCenter, request: PageDialogRequest, offersSuppression: Bool) {
        self.center = center
        self.request = request
        self.offersSuppression = offersSuppression
        if case .prompt(let defaultText) = request.kind {
            _text = State(initialValue: defaultText)
        } else {
            _text = State(initialValue: "")
        }
    }

    private var title: String {
        request.host.isEmpty ? t("This page says") : t("{host} says").replacingOccurrences(of: "{host}", with: request.host)
    }

    var body: some View {
        Color.clear
            .frame(width: 0, height: 0)
            .alert(
                title,
                // The buttons answer; there is no other way out of the alert.
                isPresented: Binding(get: { true }, set: { _ in }),
                actions: {
                    if case .prompt = request.kind {
                        TextField("", text: $text)
                    }
                    switch request.kind {
                    case .alert:
                        Button(t("OK")) { center.answer(.ok) }
                    case .confirm:
                        Button(t("OK")) { center.answer(.ok) }
                        Button(t("Cancel"), role: .cancel) { center.answer(.cancel) }
                    case .prompt:
                        Button(t("OK")) { center.answer(.text(text)) }
                        Button(t("Cancel"), role: .cancel) { center.answer(.cancel) }
                    case .permission:
                        Button(t("Allow")) { center.answer(.ok) }
                        Button(t("Don't Allow"), role: .cancel) { center.answer(.cancel) }
                    }
                    if offersSuppression {
                        Button(t("Don't Allow More Dialogs from This Page"), role: .destructive) {
                            center.suppress()
                        }
                    }
                },
                message: { Text(request.message) })
    }
}
