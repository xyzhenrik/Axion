import AxionKit
import SwiftUI

/// Safari's "Separate" tab bar on Liquid Glass (macOS 26): the shown set's tabs as glass
/// capsules of equal width that fill the row, New Tab as a glass circle right after the last
/// one. One `GlassEffectContainer` whose blend spacing is below the gap between the capsules,
/// so they stay apart instead of melting into one blob, while opening or closing a tab still
/// morphs (`glassEffectID`). The selected tab is regular glass with a faint accent tint, the
/// others clear glass. Each capsule: the site's icon (the start page a star; a spinner while
/// loading), the title cut with "…", a close button on hover and on the selected tab. When a
/// capsule gets too narrow for a title, the tabs collapse to their icons. No drag, pinning,
/// previews or overflow scrolling yet.
public struct TabStrip: View {
    let model: BrowserModel
    @Environment(\.localizer) private var t
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @Namespace private var glass
    /// The row's width, for the capsules' width.
    @State private var width: CGFloat = 800

    public init(model: BrowserModel) {
        self.model = model
    }

    private enum Metrics {
        static let height: CGFloat = 30
        /// The gap between two capsules.
        static let gap: CGFloat = 6
        /// Glass shapes closer than this blend; below `gap`, so the capsules stay apart.
        static let blend: CGFloat = 2
        /// Below this capsule width the tabs show only their icons.
        static let compactBelow: CGFloat = 96
    }

    public var body: some View {
        let tabs = model.visibleTabs
        let count = CGFloat(max(tabs.count, 1))
        let tabWidth = (width - Metrics.height - Metrics.gap * count) / count
        let compact = tabWidth < Metrics.compactBelow
        GlassEffectContainer(spacing: Metrics.blend) {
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
                        compact: compact,
                        closeLabel: t("Close Tab"),
                        select: { model.select(tab.id) },
                        close: { model.close(tab.id) }
                    )
                    // Every capsule takes the same share of the row (all are equally flexible).
                    .frame(minWidth: 0, maxWidth: .infinity)
                }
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
        .onGeometryChange(for: CGFloat.self) { proxy in
            proxy.size.width
        } action: { newWidth in
            width = newWidth
        }
        .animation(reduceMotion ? nil : .smooth(duration: 0.3), value: model.selectedTabID)
        .animation(reduceMotion ? nil : .smooth(duration: 0.3), value: tabs.map(\.id))
        .padding(.horizontal, 10)
        .padding(.vertical, 6)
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
    let compact: Bool
    let closeLabel: String
    let select: () -> Void
    let close: () -> Void
    @State private var hovered = false

    var body: some View {
        content
            .frame(maxWidth: .infinity)
            .frame(height: 30)
            .contentShape(.capsule)
            .glassEffect(glass, in: .capsule)
            .glassEffectID(id, in: namespace)
            .onTapGesture(perform: select)
            .onHover { hovered = $0 }
            .help(title)
            .accessibilityElement(children: .combine)
            .accessibilityLabel(title)
            .accessibilityAddTraits(isSelected ? [.isButton, .isSelected] : .isButton)
            .accessibilityAction(named: Text(closeLabel), close)
    }

    private var glass: Glass {
        isSelected
            ? Glass.regular.tint(Color.accentColor.opacity(0.12)).interactive()
            : Glass.clear.interactive()
    }

    private var showsClose: Bool { hovered || isSelected }

    @ViewBuilder
    private var content: some View {
        if compact {
            // Icon only; the close button takes the icon's place on hover.
            if hovered {
                closeButton
            } else {
                icon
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
                ZStack {
                    if showsClose { closeButton }
                }
                .frame(width: 18, height: 18)
            }
            .padding(.horizontal, 8)
        }
    }

    private var icon: some View {
        ZStack {
            if isLoading {
                ProgressView().controlSize(.mini)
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
