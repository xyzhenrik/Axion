import AxionKit
import SwiftUI

/// Safari's "Separate" tab bar on Liquid Glass (macOS 26): the shown set's tabs as glass
/// capsules of equal width that fill the row, New Tab as a glass circle right after the last
/// one. One `GlassEffectContainer` whose blend spacing is below the gap between the capsules,
/// so they stay apart instead of melting into one blob, while opening or closing a tab still
/// morphs (`glassEffectID`). The selected tab is regular glass with a faint accent tint, the
/// others clear glass. Each capsule: the site's icon (the start page a star; a spinner while
/// loading), the title cut with "…", the speaker (mute / unmute) while the tab plays audio or is
/// muted, a close button on hover and on the selected tab. When a capsule gets too narrow for a
/// title, the tabs collapse to their icons. Pinned tabs come first as small icon-only capsules
/// without a close button (the desktop's pinned tabs). The context menu has Mute, Pin and Close
/// Tab. No drag, previews or overflow scrolling yet.
public struct TabStrip: View {
    let model: BrowserModel
    /// Flat (the iPad's bar on its solid chrome surface): neutral capsules without glass, the
    /// selected tab a subtle light or dark fill, the others plain; no accent, no New Tab button
    /// (the toolbar has one).
    let flat: Bool
    @Environment(\.localizer) private var t
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @Namespace private var glass
    /// The row's width, for the capsules' width.
    @State private var width: CGFloat = 800

    public init(model: BrowserModel, flat: Bool = false) {
        self.model = model
        self.flat = flat
    }

    private enum Metrics {
        static let height: CGFloat = 30
        /// The gap between two capsules.
        static let gap: CGFloat = 6
        /// Glass shapes closer than this blend; below `gap`, so the capsules stay apart.
        static let blend: CGFloat = 2
        /// Below this capsule width the tabs show only their icons.
        static let compactBelow: CGFloat = 96
        /// A pinned tab's capsule (its icon), and with the speaker beside the icon.
        static let pinnedWidth: CGFloat = 44
        static let pinnedWidthWithSpeaker: CGFloat = 62
    }

    private func pinnedWidth(_ tab: BrowserTab) -> CGFloat {
        model.showsAudioIndicator && tab.showsSpeaker ? Metrics.pinnedWidthWithSpeaker : Metrics.pinnedWidth
    }

    public var body: some View {
        let tabs = model.visibleTabs
        let pinned = tabs.filter(\.isPinned)
        let pinnedRow = pinned.reduce(CGFloat(0)) { $0 + pinnedWidth($1) + Metrics.gap }
        let count = CGFloat(max(tabs.count - pinned.count, 1))
        let newTabWidth = flat ? 0 : Metrics.height
        let tabWidth = (width - pinnedRow - newTabWidth - Metrics.gap * count) / count
        let compact = tabWidth < Metrics.compactBelow
        container {
            HStack(spacing: Metrics.gap) {
                ForEach(tabs) { tab in
                    TabCapsule(
                        id: tab.id,
                        namespace: glass,
                        title: tab.displayTitle(t),
                        url: tab.page.url,
                        isStartPage: tab.isStartPage,
                        isPrivate: tab.isPrivate,
                        isSelected: tab.id == model.selectedTabID,
                        isLoading: tab.page.isLoading,
                        isPinned: tab.isPinned,
                        showsSpeaker: model.showsAudioIndicator && tab.showsSpeaker,
                        isMuted: tab.page.isMuted,
                        flat: flat,
                        compact: compact || tab.isPinned,
                        closeLabel: t("Close Tab"),
                        muteLabel: tab.page.isMuted ? t("Unmute Tab") : t("Mute Tab"),
                        select: { model.select(tab.id) },
                        close: { model.close(tab.id) },
                        toggleMute: { model.toggleMute(tab.id) }
                    )
                    // A pinned tab is as wide as its icon; every other capsule takes the same
                    // share of the rest of the row (all are equally flexible).
                    .frame(
                        minWidth: tab.isPinned ? pinnedWidth(tab) : 0,
                        maxWidth: tab.isPinned ? pinnedWidth(tab) : .infinity
                    )
                    .contextMenu {
                        TabMenuItems(model: model, tab: tab)
                    }
                }
                if !flat {
                    Button {
                        model.newTab()
                    } label: {
                        Image(systemName: "plus")
                            .fontWeight(.medium)
                            .frame(width: Metrics.height, height: Metrics.height)
                            .contentShape(.circle)
                    }
                    .buttonStyle(.plain)
                    .glassEffect(Glass.regular.interactive(), in: .circle)
                    .glassEffectID("new-tab", in: glass)
                    .help(t("New Tab"))
                    .accessibilityLabel(t("New Tab"))
                }
            }
        }
        .onGeometryChange(for: CGFloat.self) { proxy in
            proxy.size.width
        } action: { newWidth in
            width = newWidth
        }
        .axionAnimation(.selection, value: model.selectedTabID)
        .axionAnimation(.swap, value: tabs.map(\.id))
        .padding(.horizontal, 10)
        .padding(.vertical, 6)
    }
}

extension TabStrip {
    /// The glass tabs blend in one container; the flat ones need none.
    @ViewBuilder
    fileprivate func container<Content: View>(@ViewBuilder _ content: () -> Content) -> some View {
        if flat {
            content()
        } else {
            GlassEffectContainer(spacing: Metrics.blend) { content() }
        }
    }
}

private struct TabCapsule: View {
    let id: UUID
    let namespace: Namespace.ID
    let title: String
    let url: URL?
    let isStartPage: Bool
    let isPrivate: Bool
    let isSelected: Bool
    let isLoading: Bool
    let isPinned: Bool
    let showsSpeaker: Bool
    let isMuted: Bool
    let flat: Bool
    let compact: Bool
    let closeLabel: String
    let muteLabel: String
    let select: () -> Void
    let close: () -> Void
    let toggleMute: () -> Void
    @State private var hovered = false

    var body: some View {
        glassed(
            content
                .frame(maxWidth: .infinity)
                .frame(height: 30)
                .background {
                    // Flat: the selected tab is a faint fill, never the accent.
                    if flat && isSelected { Capsule().fill(Color.primary.opacity(0.12)) }
                }
                .contentShape(.capsule)
        )
        .onTapGesture(perform: select)
            .onHover { hovered = $0 }
            .help(title)
            .accessibilityElement(children: .combine)
            .accessibilityLabel(title)
            .accessibilityAddTraits(isSelected ? [.isButton, .isSelected] : .isButton)
            .accessibilityAction(named: Text(closeLabel), close)
            .accessibilityAction(named: Text(muteLabel), toggleMute)
    }

    @ViewBuilder
    private func glassed<Content: View>(_ view: Content) -> some View {
        if flat {
            view
        } else {
            view.glassEffect(glass, in: .capsule).glassEffectID(id, in: namespace)
        }
    }

    private var glass: Glass {
        isSelected
            ? Glass.regular.tint(Color.accentColor.opacity(0.12)).interactive()
            : Glass.clear.interactive()
    }

    /// Pinned tabs have no close button (Unpin first, or Close Tab in the menu).
    private var showsClose: Bool { (hovered || isSelected) && !isPinned }

    @ViewBuilder
    private var content: some View {
        if compact {
            // Icon only (and the speaker beside it); the close button takes the icon's place on
            // hover.
            HStack(spacing: 2) {
                if hovered && !isPinned {
                    closeButton
                } else {
                    icon
                }
                if showsSpeaker { speaker }
            }
        } else {
            // Icon and close slot are the same width, so the title stays centred.
            HStack(spacing: 4) {
                icon
                Text(title)
                    .lineLimit(1)
                    .truncationMode(.tail)
                    .font(.callout)
                    .fontWeight(isSelected ? .medium : .regular)
                    .foregroundStyle(isSelected ? Color.primary : Color.secondary)
                    .frame(maxWidth: .infinity)
                if showsSpeaker { speaker }
                ZStack {
                    if showsClose { closeButton }
                }
                .frame(width: 18, height: 18)
            }
            .padding(.horizontal, 8)
        }
    }

    private var speaker: some View {
        TabSpeakerButton(isMuted: isMuted, toggle: toggleMute)
    }

    private var icon: some View {
        ZStack {
            if isLoading {
                ProgressView().controlSize(.mini).controlAccent()
            } else if isStartPage {
                Image(systemName: "star")
                    .imageScale(.small)
                    .foregroundStyle(.secondary)
            } else {
                FaviconView(url: url, size: 16, isPrivate: isPrivate)
            }
        }
        .frame(width: 18, height: 18)
    }

    private var closeButton: some View {
        Button(action: close) {
            Image(systemName: "xmark")
                .font(.system(size: 9, weight: .bold))
                .frame(width: 18, height: 18)
                .contentShape(.circle)
        }
        .buttonStyle(.plain)
        .foregroundStyle(.secondary)
        .help(closeLabel)
        .accessibilityLabel(closeLabel)
    }
}
