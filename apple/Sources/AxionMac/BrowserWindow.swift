import AppKit
import AxionKit
import AxionUI
import SwiftUI

/// The browser window, after Safari on macOS 26 ("Separate" tab layout): the system's floating
/// glass sidebar with tabs and the library; a unified toolbar without a title whose items sit in
/// glass groups and follow the core's `[toolbar]` layout (the desktop's keys, with its edit mode:
/// "Customize Toolbar…"), the Smart Search field in its own glass capsule in the middle; the
/// glass tab bar under it as a safe-area bar, so the start page scrolls under it with the soft
/// scroll edge effect.
struct BrowserWindow: View {
    let model: BrowserModel
    let openSettingsAtLaunch: Bool
    @Environment(\.localizer) private var t
    @Environment(\.openSettings) private var openSettings
    @Environment(\.openWindow) private var openWindow
    @State private var columns: NavigationSplitViewVisibility
    /// The detail column's width; the address field is sized from it so the toolbar never has
    /// to move items into its overflow menu.
    @State private var detailWidth: CGFloat = 800

    init(model: BrowserModel, openSettingsAtLaunch: Bool, showsSidebar: Bool = true) {
        self.model = model
        self.openSettingsAtLaunch = openSettingsAtLaunch
        _columns = State(initialValue: showsSidebar ? .all : .detailOnly)
    }

    var body: some View {
        NavigationSplitView(columnVisibility: $columns) {
            LibrarySidebar(model: model, openSettings: { openSettings() })
                .navigationSplitViewColumnWidth(min: 200, ideal: 240, max: 320)
        } detail: {
            page
                .safeAreaBar(edge: .top, spacing: 0) {
                    VStack(spacing: 0) {
                        if model.toolbar.isEditing {
                            ToolbarEditTray(toolbar: model.toolbar)
                        }
                        TabStrip(model: model)
                        if model.tools.showsFindBar {
                            FindBar(tools: model.tools)
                                .axionPopoverTransition()
                        }
                    }
                }
                .overlay(alignment: .top) {
                    if model.showsSuggestions {
                        SuggestionsPanel(model: model)
                            .padding(.top, 4)
                            .padding(.horizontal, 24)
                            .axionPopoverTransition()
                    }
                }
                .axionAnimation(.popover, value: model.showsSuggestions)
                .overlay(alignment: .bottom) {
                    if let message = model.errorMessage {
                        ErrorBanner(message: message) { model.errorMessage = nil }
                            .padding(12)
                    }
                }
                .overlay(alignment: .bottom) {
                    PageToolsNotice(tools: model.tools)
                        .padding(.bottom, model.errorMessage == nil ? 0 : 64)
                }
                .axionAnimation(.popover, value: model.tools.showsFindBar)
                .popupNotice(model)
                .onGeometryChange(for: CGFloat.self) { proxy in
                    proxy.size.width
                } action: { width in
                    detailWidth = width
                }
        }
        .frame(minWidth: 520, minHeight: 360)
        // The tab overview covers the sidebar and the page (under the toolbar).
        .overlay { tabOverview }
        // The menu bar's commands act on this window's browser while it has the focus.
        .focusedSceneValue(\.browserModel, model)
        // The Find bar belongs to the page it was opened on.
        .onChange(of: model.selectedTabID) { model.tools.closeFind() }
        // Covers the private tabs while they are locked (Touch ID or password) or the app is inactive.
        .privateTabLock(model)
        // The window keeps its title (Window menu, Mission Control, VoiceOver); the toolbar
        // shows the Smart Search field instead, as Safari does.
        .navigationTitle(model.selectedTab?.displayTitle(t) ?? "Axion")
        .toolbar(removing: .title)
        // The Sidebar item of `[toolbar]` replaces the system's toggle (the layout has it, or
        // the user took it out).
        .toolbar(removing: .sidebarToggle)
        .toolbar { toolbar }
        .onAppear { model.toolbar.refresh() }
        .onReceive(NotificationCenter.default.publisher(for: NSApplication.didBecomeActiveNotification)) { _ in
            model.toolbar.refresh()
        }
        .addBookmarkSheet(model)
        .sheet(isPresented: Binding(get: { model.showsImportSheet }, set: { model.showsImportSheet = $0 })) {
            if let importer = model.importer {
                ImportSheet(importer: importer)
            }
        }
        .sheet(
            isPresented: Binding(
                get: { model.showsWebsiteSettings }, set: { model.showsWebsiteSettings = $0 })
        ) {
            WebsiteSettingsView(model: model) { model.showsWebsiteSettings = false }
        }
        // An in-app Settings link (Shields, a denied permission, ...): select its pane, then show
        // the window.
        .onChange(of: model.requestedSettings) {
            guard let destination = model.requestedSettings else { return }
            model.requestedSettings = nil
            AppContext.settings?.open(destination)
            openSettings()
        }
        .task {
            guard openSettingsAtLaunch else { return }
            try? await Task.sleep(nanoseconds: 600_000_000)
            openSettings()
        }
    }

    @ViewBuilder
    private var page: some View {
        ZStack {
            // The tab whose picture is being made (a web view only draws inside a window): behind
            // the shown page, never seen.
            if let background = model.backgroundRenderHost {
                PageHostView(host: background)
                    .allowsHitTesting(false)
                    .accessibilityHidden(true)
            }
            if model.selectedTab?.isStartPage == false, let host = model.selectedHost {
                PageHostView(host: host)
            } else {
                StartPage(model: model)
            }
        }
    }

    private var tabOverview: some View {
        ZStack {
            if model.showsTabOverview {
                MacTabOverview(browser: model)
                    .transition(.opacity.combined(with: .scale(scale: OverviewZoom.cardsStartScale)))
            }
        }
        .axionAnimation(.overview, value: model.showsTabOverview)
    }

    /// What is left for the field once the other toolbar groups have their room.
    private var addressWidth: CGFloat {
        min(max(detailWidth - 300, 200), 640)
    }

    /// What the toolbar's buttons need from this window.
    private var toolbarActions: ToolbarActions {
        ToolbarActions(
            openSettings: { openSettings() },
            toggleSidebar: {
                columns = columns == .detailOnly ? .all : .detailOnly
            },
            toggleFullScreen: { NSApp.keyWindow?.toggleFullScreen(nil) },
            copyLink: { url in
                NSPasteboard.general.clearContents()
                NSPasteboard.general.setString(url.absoluteString, forType: .string)
            },
            newWindow: { openWindow(id: MacWindowID.extra, value: UUID()) })
    }

    /// The toolbar is the core's `[toolbar]` layout (the desktop's keys): the left zone, the Smart
    /// Search field in the middle, the right zone. Items the Mac cannot run stay in the file and
    /// are skipped here.
    @ToolbarContentBuilder
    private var toolbar: some ToolbarContent {
        zone(.left, placement: .navigation)
        // The field is its own glass capsule; the item's shared glass background would put
        // glass on glass.
        ToolbarItem(placement: .principal) {
            AddressField(
                model: model, width: addressWidth, style: .glass,
                showsReload: !model.toolbar.layout.contains(.reload),
                openSettings: { openSettings() })
        }
        .sharedBackgroundVisibility(.hidden)
        zone(.right, placement: .primaryAction)
    }

    /// One zone: a single toolbar item whose content is the zone's entries (a plain `ForEach`
    /// of views: a `ForEach` of toolbar content needs a customizable toolbar). Each entry is a
    /// glass capsule of its items (one button, or several), spaces are gaps (dashed placeholders
    /// in edit mode, so they can be removed). The item's own shared glass is off, so the capsules
    /// are the only glass.
    @ToolbarContentBuilder
    private func zone(_ zone: ToolbarZone, placement: ToolbarItemPlacement) -> some ToolbarContent {
        ToolbarItem(placement: placement) {
            ZoneView(model: model, zone: zone, actions: toolbarActions)
        }
        .sharedBackgroundVisibility(.hidden)
    }
}

/// The entries of one toolbar zone as ordinary views.
private struct ZoneView: View {
    let model: BrowserModel
    let zone: ToolbarZone
    let actions: ToolbarActions

    var body: some View {
        let editing = model.toolbar.isEditing
        let entries = model.toolbar.layout.rendered(
            zone, showsDownloads: !model.downloads.isEmpty, editing: editing)
        HStack(spacing: 8) {
            ForEach(entries, id: \.id) { entry in
                if entry.isSpace && !editing {
                    Color.clear.frame(width: entry.isFlexibleSpace ? 24 : 12, height: 1)
                } else {
                    HStack(spacing: 2) {
                        ForEach(entry.cells) { cell in
                            ToolbarItemView(item: cell.item, slot: cell.slot, model: model, actions: actions)
                        }
                    }
                    .padding(.horizontal, entry.isSpace ? 0 : 4)
                    .glassEffect(.regular.interactive(), in: .capsule)
                }
            }
        }
    }
}
