import AxionKit
import SwiftUI

/// PLACEHOLDER of Safari's "Separate" tab bar: a grey track under the toolbar, tabs sharing the
/// width, the active one a raised pill. No drag, pinning, previews or overflow scrolling yet.
public struct TabStrip: View {
    let model: BrowserModel
    @Environment(\.localizer) private var t

    public init(model: BrowserModel) {
        self.model = model
    }

    public var body: some View {
        HStack(spacing: 2) {
            ForEach(model.tabs) { tab in
                TabPill(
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
                    .frame(width: 28, height: 28)
                    .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .foregroundStyle(.secondary)
            .help(t("New Tab"))
        }
        .padding(2.5)
        .frame(height: 33)
        .background(Color.primary.opacity(0.06), in: RoundedRectangle(cornerRadius: 9, style: .continuous))
        .padding(.horizontal, 11)
        .padding(.vertical, 6)
    }
}

private struct TabPill: View {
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
                .foregroundStyle(isSelected ? Color.primary : Color.secondary)
                .padding(.horizontal, 26)
            HStack {
                if hovered || isSelected {
                    Button(action: close) {
                        Image(systemName: "xmark")
                            .font(.system(size: 9, weight: .bold))
                            .frame(width: 16, height: 16)
                            .contentShape(Rectangle())
                    }
                    .buttonStyle(.plain)
                    .foregroundStyle(.secondary)
                    .help(closeLabel)
                    .accessibilityLabel(closeLabel)
                }
                Spacer()
                if isLoading {
                    ProgressView().controlSize(.mini)
                }
            }
            .padding(.horizontal, 6)
        }
        .frame(maxWidth: .infinity)
        .frame(height: 28)
        .background {
            if isSelected {
                RoundedRectangle(cornerRadius: 7, style: .continuous)
                    .fill(.background)
                    .shadow(color: .black.opacity(0.12), radius: 1.5, y: 0.5)
            } else if hovered {
                RoundedRectangle(cornerRadius: 7, style: .continuous)
                    .fill(Color.primary.opacity(0.05))
            }
        }
        .contentShape(Rectangle())
        .onTapGesture(perform: select)
        .onHover { hovered = $0 }
        .accessibilityElement(children: .combine)
        .accessibilityAddTraits(isSelected ? [.isButton, .isSelected] : .isButton)
    }
}
