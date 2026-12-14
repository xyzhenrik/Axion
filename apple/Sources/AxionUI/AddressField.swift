import AxionKit
import SwiftUI

/// Safari's Smart Search field: one capsule for addresses and searches. Typing runs the core's
/// "search everything" (`SuggestionsPanel` shows the hits).
public struct AddressField: View {
    @Bindable var model: BrowserModel
    @Environment(\.localizer) private var t
    @FocusState private var focused: Bool

    public init(model: BrowserModel) {
        self.model = model
    }

    public var body: some View {
        HStack(spacing: 6) {
            Image(systemName: leadingSymbol)
                .foregroundStyle(.secondary)
                .imageScale(.small)
                .frame(width: 16)
            TextField(t("Search or enter website name"), text: $model.addressText)
                .textFieldStyle(.plain)
                .focused($focused)
                .onSubmit {
                    model.submitAddress()
                    focused = false
                }
                .onChange(of: model.addressText) {
                    // Only typing searches; page loads also change the text.
                    guard focused else { return }
                    model.isEditingAddress = true
                    model.addressEdited()
                }
                .accessibilityLabel(t("Search or enter website name"))
            if model.selectedTab?.isStartPage == false {
                Button {
                    model.reloadOrStop()
                } label: {
                    Image(systemName: isLoading ? "xmark" : "arrow.clockwise")
                        .imageScale(.small)
                }
                .buttonStyle(.plain)
                .foregroundStyle(.secondary)
                .help(isLoading ? t("Stop") : t("Reload"))
            }
        }
        .padding(.horizontal, 12)
        .frame(height: 30)
        .background(Color.primary.opacity(0.07), in: Capsule())
        .overlay {
            Capsule().strokeBorder(Color.accentColor.opacity(focused ? 0.5 : 0), lineWidth: 3)
        }
        .frame(minWidth: 240, idealWidth: 520, maxWidth: 680)
        .onChange(of: focused) {
            if focused {
                model.isEditingAddress = true
            } else {
                // Let a click on a suggestion land before the panel closes.
                Task { @MainActor in
                    try? await Task.sleep(nanoseconds: 200_000_000)
                    if !focused { model.endEditing() }
                }
            }
        }
        #if os(macOS)
            .onExitCommand {
                focused = false
                model.endEditing()
            }
        #endif
    }

    private var isLoading: Bool { model.selectedTab?.page.isLoading ?? false }

    private var leadingSymbol: String {
        if focused || model.selectedTab?.isStartPage != false { return "magnifyingglass" }
        return model.selectedTab?.page.url?.scheme == "https" ? "lock.fill" : "globe"
    }
}

/// The hits of "search everything" under the address field: Top Hit, then Bookmarks and History.
public struct SuggestionsPanel: View {
    let model: BrowserModel
    @Environment(\.localizer) private var t

    public init(model: BrowserModel) {
        self.model = model
    }

    public var body: some View {
        let hits = model.suggestions
        VStack(alignment: .leading, spacing: 2) {
            if let top = hits.first {
                header(t("Top Hit"))
                row(top, highlighted: true)
            }
            section(t("Bookmarks"), hits.dropFirst().filter { $0.kind == .bookmark })
            section(t("History"), hits.dropFirst().filter { $0.kind == .history })
        }
        .padding(8)
        .frame(maxWidth: 560, alignment: .leading)
        .axionGlass(in: RoundedRectangle(cornerRadius: 14, style: .continuous))
        .shadow(color: .black.opacity(0.15), radius: 12, y: 4)
    }

    @ViewBuilder
    private func section(_ title: String, _ hits: [SearchResult]) -> some View {
        if !hits.isEmpty {
            header(title)
            ForEach(hits) { row($0, highlighted: false) }
        }
    }

    private func header(_ title: String) -> some View {
        Text(title)
            .font(.caption.weight(.semibold))
            .foregroundStyle(.secondary)
            .padding(.horizontal, 8)
            .padding(.top, 6)
    }

    private func row(_ hit: SearchResult, highlighted: Bool) -> some View {
        Button {
            model.open(hit)
        } label: {
            HStack(spacing: 8) {
                Image(systemName: hit.kind == .bookmark ? "book" : "clock")
                    .frame(width: 16)
                    .foregroundStyle(highlighted ? Color.white : Color.secondary)
                VStack(alignment: .leading, spacing: 1) {
                    Text(hit.displayTitle).lineLimit(1)
                    Text(hit.url)
                        .font(.caption)
                        .lineLimit(1)
                        .foregroundStyle(highlighted ? Color.white.opacity(0.8) : Color.secondary)
                }
                Spacer(minLength: 0)
            }
            .padding(.horizontal, 8)
            .padding(.vertical, 4)
            .foregroundStyle(highlighted ? Color.white : Color.primary)
            .background(
                highlighted ? Color.accentColor : Color.clear,
                in: RoundedRectangle(cornerRadius: 8, style: .continuous)
            )
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
    }
}
