import ActivityKit
import AppIntents
import AxionActivity
import SwiftUI
import WidgetKit

/// The download Live Activity: the Lock Screen banner and the Dynamic Island. All texts come
/// ready translated in the content state (`DownloadActivityContent`), made by the app.
struct DownloadLiveActivityWidget: Widget {
    var body: some WidgetConfiguration {
        ActivityConfiguration(for: DownloadActivityAttributes.self) { context in
            DownloadLockScreenView(state: context.state)
                .padding(.horizontal, 16)
                .padding(.vertical, 14)
        } dynamicIsland: { context in
            let state = context.state
            return DynamicIsland {
                DynamicIslandExpandedRegion(.leading) {
                    DownloadGlyph(phase: state.phase, size: 22)
                        .padding(.leading, 4)
                }
                DynamicIslandExpandedRegion(.trailing) {
                    if let percent = DownloadActivityFormat.percent(state.fraction) {
                        Text(percent)
                            .font(.title3.weight(.semibold).monospacedDigit())
                            .padding(.trailing, 4)
                    }
                }
                DynamicIslandExpandedRegion(.center) {
                    Text(state.title)
                        .font(.headline)
                        .lineLimit(1)
                        .truncationMode(.middle)
                }
                DynamicIslandExpandedRegion(.bottom) {
                    VStack(spacing: 8) {
                        DownloadBar(fraction: state.fraction, phase: state.phase)
                        HStack(spacing: 10) {
                            Text(state.detail)
                                .font(.caption)
                                .foregroundStyle(.secondary)
                                .lineLimit(1)
                            Spacer(minLength: 0)
                            DownloadPauseButton(state: state)
                        }
                    }
                    .padding(.top, 4)
                }
            } compactLeading: {
                DownloadRing(fraction: state.fraction, phase: state.phase, lineWidth: 3)
                    .frame(width: 18, height: 18)
            } compactTrailing: {
                Text(DownloadActivityFormat.percent(state.fraction) ?? "")
                    .font(.caption.weight(.semibold).monospacedDigit())
                    .frame(minWidth: 30)
            } minimal: {
                DownloadRing(fraction: state.fraction, phase: state.phase, lineWidth: 3)
                    .frame(width: 18, height: 18)
            }
            .keylineTint(DownloadActivityFormat.tint(state.phase))
        }
    }
}

// MARK: Lock Screen

/// The Lock Screen (and notification banner) presentation: glyph, name, bar, detail line, and
/// the pause button on the right.
struct DownloadLockScreenView: View {
    let state: DownloadActivityContent

    var body: some View {
        HStack(alignment: .center, spacing: 14) {
            DownloadGlyph(phase: state.phase, size: 40)
            VStack(alignment: .leading, spacing: 7) {
                Text(state.title)
                    .font(.headline)
                    .lineLimit(1)
                    .truncationMode(.middle)
                DownloadBar(fraction: state.fraction, phase: state.phase)
                Text(state.detail)
                    .font(.footnote)
                    .foregroundStyle(.secondary)
                    .lineLimit(1)
            }
            DownloadPauseButton(state: state)
        }
    }
}

// MARK: Pieces

/// The leading symbol: an arrow in a tinted circle (a check or a warning in the final states).
struct DownloadGlyph: View {
    let phase: DownloadActivityContent.Phase
    let size: CGFloat

    var body: some View {
        Image(systemName: DownloadActivityFormat.symbol(phase))
            .font(.system(size: size, weight: .regular))
            .symbolRenderingMode(.hierarchical)
            .foregroundStyle(DownloadActivityFormat.tint(phase))
            .frame(width: size, height: size)
            .accessibilityHidden(true)
    }
}

/// The linear progress bar; a moving one while no size is known.
struct DownloadBar: View {
    let fraction: Double?
    let phase: DownloadActivityContent.Phase

    var body: some View {
        if let fraction {
            ProgressView(value: min(max(fraction, 0), 1))
                .progressViewStyle(.linear)
                .tint(DownloadActivityFormat.tint(phase))
        } else {
            ProgressView()
                .progressViewStyle(.linear)
                .tint(DownloadActivityFormat.tint(phase))
        }
    }
}

/// The ring of the compact and minimal Dynamic Island.
struct DownloadRing: View {
    let fraction: Double?
    let phase: DownloadActivityContent.Phase
    let lineWidth: CGFloat

    var body: some View {
        ZStack {
            Circle().stroke(Color.secondary.opacity(0.35), lineWidth: lineWidth)
            if let fraction {
                Circle()
                    .trim(from: 0, to: min(max(fraction, 0.02), 1))
                    .stroke(
                        DownloadActivityFormat.tint(phase),
                        style: StrokeStyle(lineWidth: lineWidth, lineCap: .round)
                    )
                    .rotationEffect(.degrees(-90))
            } else {
                Image(systemName: "arrow.down")
                    .font(.system(size: 8, weight: .bold))
                    .foregroundStyle(DownloadActivityFormat.tint(phase))
            }
        }
        .accessibilityHidden(true)
    }
}

/// Pause or Resume: an App Intent the system runs in the app. Hidden once the downloads ended.
struct DownloadPauseButton: View {
    let state: DownloadActivityContent

    var body: some View {
        if state.phase == .downloading, !state.actionTitle.isEmpty {
            Button(intent: DownloadsPauseIntent(resume: state.paused)) {
                Image(systemName: state.paused ? "play.fill" : "pause.fill")
                    .font(.system(size: 15, weight: .semibold))
                    .frame(width: 34, height: 34)
                    .background(Circle().fill(Color.secondary.opacity(0.22)))
            }
            .buttonStyle(.plain)
            .accessibilityLabel(state.actionTitle)
        }
    }
}

/// Small helpers of the views.
enum DownloadActivityFormat {
    /// "42%"; nil while no size is known.
    static func percent(_ fraction: Double?) -> String? {
        guard let fraction else { return nil }
        return "\(Int((min(max(fraction, 0), 1) * 100).rounded()))%"
    }

    static func symbol(_ phase: DownloadActivityContent.Phase) -> String {
        switch phase {
        case .downloading: return "arrow.down.circle.fill"
        case .finished: return "checkmark.circle.fill"
        case .failed: return "exclamationmark.triangle.fill"
        }
    }

    static func tint(_ phase: DownloadActivityContent.Phase) -> Color {
        switch phase {
        case .downloading: return .blue
        case .finished: return .green
        case .failed: return .orange
        }
    }
}
