import AxionKit
import SwiftUI

#if os(macOS)
    import AppKit
#else
    import UIKit
#endif

/// One row of the Downloads list: the file kind's glyph, the name, a progress bar while it is not
/// over, the status line (size, speed, time left, or how it ended), the site it came from, and
/// the buttons that fit its state: Pause / Resume / Cancel, Retry, Show in Finder (Mac).
struct DownloadRow: View {
    let item: DownloadItem
    let controller: DownloadsController
    /// A finished file the row asks to preview (Quick Look, iPhone and iPad).
    @Binding var preview: URL?
    @Environment(\.localizer) private var t

    var body: some View {
        let live = controller.live[item.id]
        HStack(spacing: 10) {
            Image(systemName: glyph)
                .font(.title3)
                .foregroundStyle(item.state == .failed ? Color.red : Color.secondary)
                .frame(width: 24)
                .accessibilityHidden(true)
            VStack(alignment: .leading, spacing: 3) {
                Text(item.displayName).lineLimit(1).truncationMode(.middle)
                if item.state == .running || item.state == .paused {
                    progress
                }
                Text(
                    DownloadText.status(
                        item, speed: live?.bytesPerSecond ?? 0, secondsLeft: live?.secondsLeft, t) + missingNote
                )
                .font(.caption)
                .foregroundStyle(.secondary)
                .lineLimit(1)
                if !item.sourceHost.isEmpty {
                    Text(item.sourceHost)
                        .font(.caption2)
                        .foregroundStyle(.tertiary)
                        .lineLimit(1)
                }
            }
            Spacer(minLength: 0)
            buttons
        }
        .contentShape(.rect)
        .help(item.url)
        #if os(macOS)
            .onTapGesture(count: 2) { controller.open(item) }
        #else
            .onTapGesture {
                if let file = controller.existingFile(of: item) { preview = file }
            }
        #endif
        .contextMenu { menu }
        .swipeActions {
            Button(t("Remove from List"), role: .destructive) { controller.remove(item.id) }
        }
    }

    @ViewBuilder
    private var progress: some View {
        if let fraction = item.fraction {
            ProgressView(value: fraction).controlAccent()
        } else if item.state == .running {
            ProgressView().progressViewStyle(.linear).controlAccent()
        }
    }

    private var glyph: String {
        switch item.state {
        case .running, .paused: "arrow.down.circle"
        case .complete: "doc"
        case .cancelled: "xmark.circle"
        case .failed: "exclamationmark.triangle"
        }
    }

    /// A finished download whose file was moved or deleted says so.
    private var missingNote: String {
        guard item.state == .complete, !item.path.isEmpty, controller.existingFile(of: item) == nil else {
            return ""
        }
        return " - " + t("File not found")
    }

    private var canRetry: Bool {
        !DownloadDecision.isPageMade(URL(string: item.url))
            || (!item.resumePath.isEmpty && item.state != .complete)
    }

    @ViewBuilder
    private var buttons: some View {
        HStack(spacing: 6) {
            switch item.state {
            case .running:
                iconButton(t("Pause"), "pause.circle") { controller.pause(item.id) }
                iconButton(t("Cancel"), "xmark.circle") { controller.cancel(item.id) }
            case .paused:
                iconButton(t("Resume"), "play.circle") { controller.resume(item.id) }
                iconButton(t("Cancel"), "xmark.circle") { controller.cancel(item.id) }
            case .failed, .cancelled:
                if canRetry {
                    iconButton(t("Retry"), "arrow.clockwise.circle") { controller.retry(item.id) }
                }
            case .complete:
                #if os(macOS)
                    if controller.existingFile(of: item) != nil {
                        iconButton(t("Show in Finder"), "magnifyingglass.circle") { controller.reveal(item) }
                    }
                #else
                    EmptyView()
                #endif
            }
        }
    }

    private func iconButton(_ title: String, _ symbol: String, action: @escaping () -> Void) -> some View {
        Button(action: action) {
            Image(systemName: symbol).font(.title3)
        }
        .buttonStyle(.borderless)
        .help(title)
        .accessibilityLabel(title)
    }

    @ViewBuilder
    private var menu: some View {
        switch item.state {
        case .running:
            Button(t("Pause")) { controller.pause(item.id) }
            Button(t("Cancel")) { controller.cancel(item.id) }
        case .paused:
            Button(t("Resume")) { controller.resume(item.id) }
            Button(t("Cancel")) { controller.cancel(item.id) }
        case .failed, .cancelled:
            if canRetry { Button(t("Retry")) { controller.retry(item.id) } }
        case .complete:
            #if os(macOS)
                if controller.existingFile(of: item) != nil {
                    Button(t("Open")) { controller.open(item) }
                    Button(t("Show in Finder")) { controller.reveal(item) }
                }
            #else
                if let file = controller.existingFile(of: item) {
                    Button(t("Quick Look")) { preview = file }
                    ShareLink(item: file)
                }
            #endif
        }
        Button(t("Copy Address")) { copyToPasteboard(item.url) }
        Button(t("Remove from List")) { controller.remove(item.id) }
    }

    private func copyToPasteboard(_ text: String) {
        #if os(macOS)
            NSPasteboard.general.clearContents()
            NSPasteboard.general.setString(text, forType: .string)
        #else
            UIPasteboard.general.string = text
        #endif
    }
}

/// Safari's downloads button for the Mac toolbar: an arrow that fills a ring as the running
/// downloads progress; a click opens the list in a popover, which also opens by itself when a
/// download starts. Shown once the list has an entry.
public struct DownloadsToolbarButton: View {
    let model: BrowserModel
    @State private var showing = false
    @Environment(\.localizer) private var t

    public init(model: BrowserModel) {
        self.model = model
    }

    public var body: some View {
        let controller = model.downloadsController
        Button {
            showing.toggle()
        } label: {
            ring(controller.overallFraction, running: controller.runningCount > 0)
        }
        .help(t("Downloads"))
        .accessibilityLabel(t("Downloads"))
        .popover(isPresented: $showing, arrowEdge: .bottom) {
            QuickAccessView(kind: .downloads, model: model) { showing = false }
                .environment(\.localizer, t)
        }
        .onChange(of: controller.startedCount) { showing = true }
    }

    private func ring(_ fraction: Double?, running: Bool) -> some View {
        ZStack {
            if running {
                Circle().stroke(.quaternary, lineWidth: 2)
                if let fraction {
                    Circle()
                        .trim(from: 0, to: max(fraction, 0.02))
                        .stroke(.tint, style: StrokeStyle(lineWidth: 2, lineCap: .round))
                        .rotationEffect(.degrees(-90))
                } else {
                    ProgressView().controlSize(.small).controlAccent()
                }
            }
            Image(systemName: "arrow.down")
                .font(.system(size: running ? 9 : 13, weight: .semibold))
        }
        .frame(width: 18, height: 18)
    }
}
