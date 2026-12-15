import SwiftUI

/// A tab's menu, the same in the sidebar, the tab bar and the iPhone's tab overview, with the
/// desktop tab menu's rows for these actions: Mute Tab / Unmute Tab, Pin Tab / Unpin Tab (not
/// for private tabs, as on the desktop), Add to Reading List (web pages) and Close Tab (red,
/// last).
public struct TabMenuItems: View {
    let model: BrowserModel
    let tab: BrowserTab
    @Environment(\.localizer) private var t

    public init(model: BrowserModel, tab: BrowserTab) {
        self.model = model
        self.tab = tab
    }

    public var body: some View {
        Button {
            model.toggleMute(tab.id)
        } label: {
            if tab.page.isMuted {
                Label(t("Unmute Tab"), systemImage: "speaker.wave.2")
            } else {
                Label(t("Mute Tab"), systemImage: "speaker.slash")
            }
        }
        if tab.canPin {
            Button {
                model.togglePinned(tab.id)
            } label: {
                if tab.isPinned {
                    Label(t("Unpin Tab"), systemImage: "pin.slash")
                } else {
                    Label(t("Pin Tab"), systemImage: "pin")
                }
            }
        }
        if model.profile != nil, let url = tab.page.url, ["http", "https"].contains(url.scheme?.lowercased() ?? "") {
            Button {
                model.addToReadingList(url, title: tab.page.title)
            } label: {
                Label(t("Add to Reading List"), systemImage: "eyeglasses")
            }
        }
        Divider()
        Button(role: .destructive) {
            model.close(tab.id)
        } label: {
            Label(t("Close Tab"), systemImage: "xmark")
        }
    }
}

/// The speaker of a tab that plays audio or is muted (`BrowserTab.showsSpeaker`): a tap mutes
/// or unmutes the tab (the desktop's speaker button, with its tooltips).
public struct TabSpeakerButton: View {
    let isMuted: Bool
    /// The glyph's point size.
    let glyphSize: CGFloat
    /// The button's square side (its tap area).
    let side: CGFloat
    let toggle: () -> Void
    @Environment(\.localizer) private var t

    public init(isMuted: Bool, glyphSize: CGFloat = 10, side: CGFloat = 18, toggle: @escaping () -> Void) {
        self.isMuted = isMuted
        self.glyphSize = glyphSize
        self.side = side
        self.toggle = toggle
    }

    public var body: some View {
        Button(action: toggle) {
            Image(systemName: isMuted ? "speaker.slash.fill" : "speaker.wave.2.fill")
                .font(.system(size: glyphSize, weight: .semibold))
                .frame(width: side, height: side)
                .contentShape(.rect)
        }
        .buttonStyle(.plain)
        .foregroundStyle(.secondary)
        .help(label)
        .accessibilityLabel(label)
    }

    private var label: String {
        isMuted ? t("Unmute Tab") : t("Mute Tab")
    }
}
