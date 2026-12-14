import AxionKit
import AxionUI
import SwiftUI

/// The browser window, after Safari's "Separate" layout: toolbar with back/forward, the Smart
/// Search field and tab actions; the tab bar under it; the sidebar with tabs and the library.
struct BrowserWindow: View {
    let model: BrowserModel
    let openSettingsAtLaunch: Bool
    @Environment(\.localizer) private var t
    @Environment(\.openSettings) private var openSettings

    var body: some View {
        NavigationSplitView {
            LibrarySidebar(model: model)
                .navigationSplitViewColumnWidth(min: 200, ideal: 240, max: 320)
        } detail: {
            VStack(spacing: 0) {
                TabStrip(model: model)
                Divider()
                page
            }
            .overlay(alignment: .top) {
                if model.isEditingAddress && !model.suggestions.isEmpty {
                    SuggestionsPanel(model: model)
                        .padding(.top, 4)
                        .padding(.horizontal, 24)
                }
            }
            .overlay(alignment: .bottom) {
                if let message = model.errorMessage {
                    ErrorBanner(message: message) { model.errorMessage = nil }
                        .padding(12)
                }
            }
        }
        .navigationTitle(model.selectedTab?.displayTitle(t) ?? "Axion")
        .toolbar { toolbar }
        .task {
            guard openSettingsAtLaunch else { return }
            try? await Task.sleep(nanoseconds: 600_000_000)
            openSettings()
        }
    }

    @ViewBuilder
    private var page: some View {
        if model.selectedTab?.isStartPage == false, let host = model.selectedHost {
            PageHostView(host: host)
        } else {
            StartPage(model: model)
        }
    }

    @ToolbarContentBuilder
    private var toolbar: some ToolbarContent {
        ToolbarItemGroup(placement: .navigation) {
            Button {
                model.goBack()
            } label: {
                Label(t("Back"), systemImage: "chevron.backward")
            }
            .disabled(!model.canGoBack)
            .help(t("Back"))
            Button {
                model.goForward()
            } label: {
                Label(t("Forward"), systemImage: "chevron.forward")
            }
            .disabled(!model.canGoForward)
            .help(t("Forward"))
            Button {
                model.reloadOrStop()
            } label: {
                if model.isLoading {
                    Label(t("Stop"), systemImage: "xmark")
                } else {
                    Label(t("Reload"), systemImage: "arrow.clockwise")
                }
            }
            .disabled(!model.canReload)
            .help(model.isLoading ? t("Stop") : t("Reload"))
        }
        ToolbarItem(placement: .principal) {
            AddressField(model: model)
        }
        ToolbarItemGroup(placement: .primaryAction) {
            Button {
                model.toggleBookmark()
            } label: {
                Label(t("Add Bookmark"), systemImage: model.isSelectedPageBookmarked ? "book.fill" : "book")
            }
            .disabled(model.selectedTab?.isStartPage != false)
            .help(t("Add Bookmark"))
            Button {
                model.newTab()
            } label: {
                Label(t("New Tab"), systemImage: "plus")
            }
            .help(t("New Tab"))
            Button {
                openSettings()
            } label: {
                Label(t("Settings"), systemImage: "gearshape")
            }
            .help(t("Settings"))
        }
    }
}

/// A dismissible message at the bottom of the window (a core call failed).
private struct ErrorBanner: View {
    let message: String
    let dismiss: () -> Void

    var body: some View {
        HStack(spacing: 8) {
            Image(systemName: "exclamationmark.triangle.fill").foregroundStyle(.yellow)
            Text(message).lineLimit(3)
            Spacer(minLength: 8)
            Button(action: dismiss) {
                Image(systemName: "xmark")
            }
            .buttonStyle(.plain)
        }
        .padding(10)
        .frame(maxWidth: 560)
        .axionGlass(in: RoundedRectangle(cornerRadius: 12, style: .continuous))
    }
}
