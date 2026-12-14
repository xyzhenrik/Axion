import AxionKit
import SwiftUI

/// Safari's Smart Search field: one capsule for addresses and searches. Typing runs the core's
/// "search everything" (`SuggestionsPanel` shows the hits).
public struct AddressField: View {
    /// How the capsule is drawn.
    public enum Style: Sendable {
        /// A tinted fill (inside a bar that is glass already, as the iPhone's bottom capsule).
        case filled
        /// Its own Liquid Glass capsule (the Mac toolbar, where the item's shared glass
        /// background is hidden so the field is not glass on glass).
        case glass
    }

    @Bindable var model: BrowserModel
    @Environment(\.localizer) private var t
    @FocusState private var focused: Bool
    /// The capsule's height (30 in the Mac toolbar; taller on touch screens).
    let height: CGFloat
    /// A fixed width (the Mac toolbar sizes the field to the window), or nil to stay flexible.
    let width: CGFloat?
    let style: Style
    /// Reload/Stop at the trailing end of the field, as in Safari on the Mac.
    let showsReload: Bool

    public init(
        model: BrowserModel, height: CGFloat = 30, width: CGFloat? = nil, style: Style = .filled,
        showsReload: Bool = false
    ) {
        self.model = model
        self.height = height
        self.width = width
        self.style = style
        self.showsReload = showsReload
    }

    public var body: some View {
        HStack(spacing: 6) {
            Image(systemName: leadingSymbol)
                .foregroundStyle(.secondary)
                .imageScale(.small)
                .frame(width: 16)
            ZStack(alignment: .leading) {
                editor
                    // While not editing, the address is drawn by `elidedAddress`.
                    .opacity(showsElidedAddress ? 0 : 1)
                if showsElidedAddress {
                    elidedAddress
                }
            }
            .frame(minWidth: 0, maxWidth: .infinity)
            .layoutPriority(-1)
            if showsReload && model.canReload && !focused {
                Button {
                    model.reloadOrStop()
                } label: {
                    Image(systemName: model.isLoading ? "xmark" : "arrow.clockwise")
                        .imageScale(.small)
                        .frame(width: 16, height: 16)
                        .contentShape(.rect)
                }
                .buttonStyle(.borderless)
                .foregroundStyle(.secondary)
                .fixedSize()
                .help(model.isLoading ? t("Stop") : t("Reload"))
                .accessibilityLabel(model.isLoading ? t("Stop") : t("Reload"))
            }
        }
        .padding(.horizontal, 12)
        .frame(height: height)
        .background {
            if style == .filled {
                Capsule().fill(Color.primary.opacity(0.07))
            }
        }
        .glassEffect(style == .glass ? Glass.regular : Glass.identity, in: .capsule)
        .overlay {
            Capsule().strokeBorder(Color.accentColor.opacity(focused ? 0.5 : 0), lineWidth: 3)
        }
        .frame(minWidth: width ?? 240, idealWidth: width ?? 520, maxWidth: width ?? 680)
        .onChange(of: model.addressFocusRequest) {
            focused = true
        }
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

    /// The Mac toolbar's field elides a long address in the middle while it is not being edited
    /// (a text field would only clip it), so Reload keeps its place at the end.
    private var showsElidedAddress: Bool {
        showsReload && !focused && !model.addressText.isEmpty
    }

    private var elidedAddress: some View {
        Text(model.addressText)
            .lineLimit(1)
            .truncationMode(.middle)
            .frame(maxWidth: .infinity, alignment: .leading)
            .contentShape(.rect)
            .onTapGesture { focused = true }
            .accessibilityHidden(true)
    }

    private var editor: some View {
        TextField(t("Search or enter website name"), text: $model.addressText)
            .textFieldStyle(.plain)
            .focused($focused)
            #if os(iOS)
                .keyboardType(.webSearch)
                .textInputAutocapitalization(.never)
                .autocorrectionDisabled()
                .submitLabel(.go)
            #endif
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
    }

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
        .glassEffect(.regular, in: .rect(cornerRadius: 14))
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
