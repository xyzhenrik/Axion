import AxionKit
import SwiftUI

/// Safari's "Separate" tab bar on Liquid Glass: every tab is a glass capsule in one
/// `GlassEffectContainer` (so neighbours blend and opening or closing a tab morphs), the
/// selected tab on regular glass and the others on clear glass, New Tab a glass button at the
/// end. Hover and press feedback come from the interactive glass. No drag, pinning, previews or
/// overflow scrolling yet.
public struct TabStrip: View {
    let model: BrowserModel
    @Environment(\.localizer) private var t
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @Namespace private var glass

    public init(model: BrowserModel) {
        self.model = model
    }

    public var body: some View {
        GlassEffectContainer(spacing: 6) {
            HStack(spacing: 6) {
                ForEach(model.tabs) { tab in
                    TabCapsule(
                        id: tab.id,
                        namespace: glass,
                        title: tab.displayTitle(t),
                        isSelected: tab.id == model.selectedTabID,
                        isLoading: tab.page.isLoading,
                        closeLabel: t("Close Tab"),
                        select: { model.select(tab.id) },
                        close: { model.close(tab.id) })
                }
                Button {
                    model.newTab()
                } label: {
                    Image(systemName: "plus")
                        .frame(width: 14, height: 14)
                }
                .buttonStyle(.glass)
                .buttonBorderShape(.circle)
                .help(t("New Tab"))
                .accessibilityLabel(t("New Tab"))
            }
        }
        .animation(reduceMotion ? nil : .smooth(duration: 0.3), value: model.selectedTabID)
        .animation(reduceMotion ? nil : .smooth(duration: 0.3), value: model.tabs.map(\.id))
        .padding(.horizontal, 10)
        .padding(.vertical, 6)
    }
}

private struct TabCapsule: View {
    let id: UUID
    let namespace: Namespace.ID
    let title: String
    let isSelected: Bool
    let isLoading: Bool
    let closeLabel: String
    let select: () -> Void
    let close: () -> Void
    @State private var hovered = false

    var body: some View {
        ZStack {
            Text(title)
                .lineLimit(1)
                .truncationMode(.tail)
                .font(.callout)
                .fontWeight(isSelected ? .medium : .regular)
                .foregroundStyle(isSelected ? Color.primary : Color.secondary)
                .padding(.horizontal, 30)
            HStack(spacing: 0) {
                if hovered || isSelected {
                    Button(action: close) {
                        Image(systemName: "xmark")
                            .font(.system(size: 8, weight: .bold))
                            .frame(width: 10, height: 10)
                    }
                    .buttonStyle(.glass)
                    .buttonBorderShape(.circle)
                    .controlSize(.mini)
                    .help(closeLabel)
                    .accessibilityLabel(closeLabel)
                }
                Spacer(minLength: 0)
                if isLoading {
                    ProgressView().controlSize(.mini)
                }
            }
            .padding(.horizontal, 4)
        }
        .frame(maxWidth: .infinity)
        .frame(height: 30)
        .contentShape(.capsule)
        .glassEffect(isSelected ? Glass.regular.interactive() : Glass.clear.interactive(), in: .capsule)
        .glassEffectID(id, in: namespace)
        .onTapGesture(perform: select)
        .onHover { hovered = $0 }
        .accessibilityElement(children: .combine)
        .accessibilityAddTraits(isSelected ? [.isButton, .isSelected] : .isButton)
        .accessibilityAction(named: Text(closeLabel), close)
    }
}
