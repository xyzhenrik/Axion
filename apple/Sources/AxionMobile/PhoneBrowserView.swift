#if os(iOS)
    import AxionKit
    import AxionUI
    import SwiftUI

    /// Safari's iPhone layout: the page fills the screen, the Smart Search field floats at the
    /// bottom in a glass capsule with the toolbar under it (back, forward, Bookmarks, tabs, more).
    /// Search hits appear above the field while typing.
    struct PhoneBrowserView: View {
        let browser: BrowserModel
        @Binding var sheet: MobileSheet?
        @Environment(\.localizer) private var t

        var body: some View {
            BrowserPageView(model: browser)
                .safeAreaInset(edge: .bottom, spacing: 0) {
                    bottomBar
                }
                .overlay(alignment: .top) {
                    if let message = browser.errorMessage {
                        ErrorBanner(message: message) { browser.errorMessage = nil }
                            .padding(12)
                    }
                }
        }

        private var bottomBar: some View {
            VStack(spacing: 6) {
                if browser.isEditingAddress && !browser.suggestions.isEmpty {
                    SuggestionsPanel(model: browser)
                        .padding(.bottom, 4)
                }
                HStack(spacing: 8) {
                    AddressField(model: browser, height: 40)
                    if browser.isLoading || browser.canReload {
                        Button {
                            browser.reloadOrStop()
                        } label: {
                            Image(systemName: browser.isLoading ? "xmark" : "arrow.clockwise")
                                .frame(width: 32, height: 40)
                                .contentShape(Rectangle())
                        }
                        .accessibilityLabel(browser.isLoading ? t("Stop") : t("Reload"))
                    }
                }
                .padding(.horizontal, 6)
                .padding(.vertical, 4)
                .glassEffect(.regular, in: .capsule)
                if !browser.isEditingAddress {
                    bottomToolbar
                }
            }
            .padding(.horizontal, 12)
            .padding(.top, 6)
            .padding(.bottom, 2)
        }

        private var bottomToolbar: some View {
            HStack(spacing: 0) {
                barButton(t("Back"), symbol: "chevron.backward", enabled: browser.canGoBack) {
                    browser.goBack()
                }
                barButton(t("Forward"), symbol: "chevron.forward", enabled: browser.canGoForward) {
                    browser.goForward()
                }
                barButton(t("Bookmarks"), symbol: "book", enabled: true) {
                    sheet = .library
                }
                barButton(t("Show Tabs"), symbol: "square.on.square", enabled: true) {
                    sheet = .tabs
                }
                Menu {
                    Button {
                        browser.newTab()
                    } label: {
                        Label(t("New Tab"), systemImage: "plus")
                    }
                    Button {
                        browser.toggleBookmark()
                    } label: {
                        if browser.isSelectedPageBookmarked {
                            Label(t("Remove Bookmark"), systemImage: "book.fill")
                        } else {
                            Label(t("Add Bookmark"), systemImage: "book")
                        }
                    }
                    .disabled(browser.selectedTab?.isStartPage != false)
                    Button {
                        browser.showStartPage()
                    } label: {
                        Label(t("Start Page"), systemImage: "star")
                    }
                    Divider()
                    Button {
                        sheet = .settings
                    } label: {
                        Label(t("Settings"), systemImage: "gearshape")
                    }
                } label: {
                    Image(systemName: "ellipsis.circle")
                        .font(.title3)
                        .frame(maxWidth: .infinity, minHeight: 44)
                        .contentShape(Rectangle())
                }
                .accessibilityLabel(t("More"))
            }
        }

        private func barButton(
            _ label: String, symbol: String, enabled: Bool, action: @escaping () -> Void
        ) -> some View {
            Button(action: action) {
                Image(systemName: symbol)
                    .font(.title3)
                    .frame(maxWidth: .infinity, minHeight: 44)
                    .contentShape(Rectangle())
            }
            .disabled(!enabled)
            .accessibilityLabel(label)
        }
    }
#endif
