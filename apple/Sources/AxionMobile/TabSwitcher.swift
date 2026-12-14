#if os(iOS)
    import AxionKit
    import AxionUI
    import SwiftUI

    /// Safari's iPhone tab overview as a sheet: a grid of cards (tap: show the tab, x: close it),
    /// New Tab and Done in the toolbar. Cards show a monogram, not a page snapshot (yet).
    struct TabSwitcher: View {
        let browser: BrowserModel
        let dismiss: () -> Void
        @Environment(\.localizer) private var t

        private let columns = [GridItem(.adaptive(minimum: 150, maximum: 240), spacing: 14)]

        var body: some View {
            NavigationStack {
                ScrollView {
                    LazyVGrid(columns: columns, spacing: 14) {
                        ForEach(browser.tabs) { tab in
                            TabCard(
                                tab: tab,
                                title: tab.displayTitle(t),
                                isSelected: tab.id == browser.selectedTabID,
                                closeLabel: t("Close Tab"),
                                select: {
                                    browser.select(tab.id)
                                    dismiss()
                                },
                                close: { browser.close(tab.id) })
                        }
                    }
                    .padding(16)
                }
                .background(Color(uiColor: .systemGroupedBackground))
                .navigationTitle(t("Tabs"))
                .navigationBarTitleDisplayMode(.inline)
                .toolbar {
                    ToolbarItem(placement: .topBarLeading) {
                        Button {
                            browser.newTab()
                            dismiss()
                        } label: {
                            Label(t("New Tab"), systemImage: "plus")
                        }
                    }
                    ToolbarItem(placement: .confirmationAction) {
                        Button(t("Done"), action: dismiss)
                    }
                }
            }
        }
    }

    private struct TabCard: View {
        let tab: BrowserTab
        let title: String
        let isSelected: Bool
        let closeLabel: String
        let select: () -> Void
        let close: () -> Void

        var body: some View {
            VStack(spacing: 0) {
                HStack(spacing: 6) {
                    Text(title)
                        .font(.caption.weight(.semibold))
                        .lineLimit(1)
                    Spacer(minLength: 4)
                    Button(action: close) {
                        Image(systemName: "xmark")
                            .font(.system(size: 11, weight: .bold))
                            .frame(width: 28, height: 28)
                            .contentShape(Rectangle())
                    }
                    .buttonStyle(.plain)
                    .foregroundStyle(.secondary)
                    .accessibilityLabel(closeLabel)
                }
                .padding(.leading, 10)
                .padding(.trailing, 2)
                .frame(height: 32)
                ZStack {
                    Rectangle().fill(Color(uiColor: .secondarySystemGroupedBackground))
                    if tab.isStartPage {
                        Image(systemName: "star.fill")
                            .font(.system(size: 34))
                            .foregroundStyle(.tint)
                    } else {
                        Monogram(text: tab.page.url?.host ?? title, size: 56)
                    }
                }
                .frame(height: 180)
            }
            .background(Color(uiColor: .tertiarySystemGroupedBackground))
            .clipShape(RoundedRectangle(cornerRadius: 14, style: .continuous))
            .overlay {
                RoundedRectangle(cornerRadius: 14, style: .continuous)
                    .strokeBorder(isSelected ? Color.accentColor : Color.primary.opacity(0.08), lineWidth: isSelected ? 3 : 1)
            }
            .contentShape(RoundedRectangle(cornerRadius: 14, style: .continuous))
            .onTapGesture(perform: select)
            .accessibilityElement(children: .contain)
            .accessibilityAddTraits(isSelected ? [.isButton, .isSelected] : .isButton)
        }
    }
#endif
