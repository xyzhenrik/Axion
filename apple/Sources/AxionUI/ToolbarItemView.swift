import AxionKit
import SwiftUI

/// What the toolbar's buttons need from the window (they cannot reach it from here).
public struct ToolbarActions {
    public var openSettings: () -> Void
    public var toggleSidebar: () -> Void
    public var toggleFullScreen: () -> Void
    public var copyLink: (URL) -> Void
    /// Opens another browser window (its own tabs).
    public var newWindow: () -> Void

    public init(
        openSettings: @escaping () -> Void, toggleSidebar: @escaping () -> Void,
        toggleFullScreen: @escaping () -> Void, copyLink: @escaping (URL) -> Void,
        newWindow: @escaping () -> Void = {}
    ) {
        self.newWindow = newWindow
        self.openSettings = openSettings
        self.toggleSidebar = toggleSidebar
        self.toggleFullScreen = toggleFullScreen
        self.copyLink = copyLink
    }
}

/// One button of the Mac toolbar (a `ToolbarItemID` the Mac can run), with the behaviour of the
/// desktop's button of the same id. In edit mode it wiggles, shows a remove badge and does
/// nothing when clicked; its context menu has "Hide Button" and "Customize Toolbar...".
public struct ToolbarItemView: View {
    let item: ToolbarItemID
    /// The item's slot (`ToolbarLayout.slots`), for the remove badge.
    let slot: Int
    let model: BrowserModel
    let actions: ToolbarActions
    @Environment(\.localizer) private var t
    @State private var showsShields = false

    public init(item: ToolbarItemID, slot: Int, model: BrowserModel, actions: ToolbarActions) {
        self.item = item
        self.slot = slot
        self.model = model
        self.actions = actions
    }

    public var body: some View {
        let editing = model.toolbar.isEditing
        content
            .allowsHitTesting(!editing)
            .modifier(ToolbarEditDecoration(toolbar: model.toolbar, slot: slot, name: t(item.info.label)))
            .contextMenu {
                if !editing {
                    Button(t("Hide Button")) { model.toolbar.remove(item) }
                    Button(t("Customize Toolbar…")) { model.toolbar.beginEditing() }
                }
            }
    }

    // MARK: What the item is

    @ViewBuilder
    private var content: some View {
        if item.isSpace {
            SpacePlaceholder()
        } else if let plain = plainAction {
            plainButton(plain)
        } else {
            specialContent
        }
    }

    /// A button that runs one closure.
    private struct Plain {
        var run: () -> Void
        var disabled = false
        var symbol: String? = nil
    }

    private func plainButton(_ plain: Plain) -> some View {
        let info = item.info
        return Button(action: plain.run) {
            Label(t(info.label), systemImage: plain.symbol ?? info.symbol)
        }
        .disabled(plain.disabled)
        .help(t(info.label))
    }

    private var pageURL: URL? { model.selectedTab?.page.url }

    private var plainAction: Plain? {
        switch item {
        case .sidebar: return Plain(run: actions.toggleSidebar)
        case .back: return Plain(run: { model.goBack() }, disabled: !model.canGoBack)
        case .forward: return Plain(run: { model.goForward() }, disabled: !model.canGoForward)
        case .home: return Plain(run: { model.showStartPage() })
        case .reload:
            return Plain(
                run: { model.reloadOrStop() }, disabled: !model.canReload,
                symbol: model.isLoading ? "xmark" : "arrow.clockwise")
        case .newTab: return Plain(run: { model.newTab() })
        case .tabOverview: return Plain(run: { model.toggleTabOverview() })
        case .privateWindow: return Plain(run: { model.newPrivateTab() })
        case .addBookmark:
            return Plain(
                run: { model.beginAddBookmark() }, disabled: !model.canAddBookmark,
                symbol: model.isSelectedPageBookmarked ? "book.fill" : "book")
        case .bookmarks, .history, .readingList, .playlist, .passwords:
            return panelAction
        case .copyLink:
            return Plain(
                run: {
                    if let url = pageURL { actions.copyLink(url) }
                }, disabled: pageURL == nil)
        case .settings: return Plain(run: actions.openSettings)
        case .zoomIn: return Plain(run: { model.tools.zoomIn() }, disabled: !model.tools.canZoomIn)
        case .zoomOut: return Plain(run: { model.tools.zoomOut() }, disabled: !model.tools.canZoomOut)
        case .print: return Plain(run: { model.tools.printPage() }, disabled: !model.tools.hasPage)
        case .find: return Plain(run: { model.tools.beginFind() }, disabled: !model.tools.hasPage)
        case .screenshot: return Plain(run: { model.tools.screenshot() }, disabled: !model.tools.hasPage)
        case .devtools: return Plain(run: { model.tools.toggleInspector() })
        case .newWindow: return Plain(run: actions.newWindow)
        case .fullscreen: return Plain(run: actions.toggleFullScreen)
        case .mute:
            let muted = model.selectedTab?.page.isMuted == true
            return Plain(
                run: {
                    if let id = model.selectedTabID { model.toggleMute(id) }
                }, disabled: model.selectedTab?.isStartPage != false,
                symbol: muted ? "speaker.slash.fill" : "speaker.wave.2")
        default: return nil
        }
    }

    private var panelAction: Plain? {
        let panel: QuickAccessPanel
        switch item {
        case .bookmarks: panel = .bookmarks
        case .history: panel = .history
        case .readingList: panel = .readingList
        case .playlist: panel = .playlist
        case .passwords: panel = .passwords
        default: return nil
        }
        return Plain(run: { model.requestedPanel = panel })
    }

    /// The items with their own view: a popover, a menu, the share sheet, the progress ring.
    @ViewBuilder
    private var specialContent: some View {
        switch item {
        case .shields: shieldsButton
        case .downloads: DownloadsToolbarButton(model: model)
        case .share: shareButton
        case .pageMenu: pageMenu
        case .tabGroups: tabGroupsMenu
        case .reader: readerButton
        case .translate: translateButton
        default: EmptyView()
        }
    }

    private var shieldsButton: some View {
        let info = item.info
        let enabled = model.shields.isAvailable && ShieldsPanelLogic.canConfigure(pageURL)
        return Button {
            showsShields.toggle()
        } label: {
            Label(t(info.label), systemImage: info.symbol)
        }
        .disabled(!enabled)
        .help(t(info.label))
        .popover(isPresented: $showsShields, arrowEdge: .bottom) {
            ShieldsPanel(model: model, openSettings: actions.openSettings)
                .environment(\.localizer, t)
        }
    }

    @ViewBuilder
    private var shareButton: some View {
        let info = item.info
        if let url = pageURL {
            ShareLink(item: url) {
                Label(t(info.label), systemImage: info.symbol)
            }
            .help(t(info.label))
        } else {
            Button {
            } label: {
                Label(t(info.label), systemImage: info.symbol)
            }
            .disabled(true)
        }
    }

    private var pageMenu: some View {
        let info = item.info
        return Menu {
            if let url = pageURL {
                Button(t("Copy Link")) { actions.copyLink(url) }
            }
            Button(t("Add to Reading List")) { model.addSelectedToReadingList() }
                .disabled(!model.canAddSelectedToReadingList)
            Button(t("Add to Playlist")) { model.addSelectedToPlaylist() }
                .disabled(!model.canAddSelectedToPlaylist)
            Button(t("Website Settings")) { model.showsWebsiteSettings = true }
                .disabled(model.websiteSettingsSite == nil)
            Divider()
            PageTranslationMenuItems(controller: model.translation)
            PageToolsMenuItems(tools: model.tools)
        } label: {
            Label(t(info.label), systemImage: info.symbol)
        }
        .help(t(info.label))
    }

    /// Reader: a click shows or hides the article; the menu has the Aa choices.
    private var readerButton: some View {
        let info = item.info
        let tools = model.tools
        let active = tools.readerState.active
        return Menu {
            Button(active ? t("Hide Reader") : t("Show Reader")) { tools.toggleReader() }
                .disabled(!tools.canToggleReader)
            Divider()
            ReaderLookMenu(tools: tools)
        } label: {
            Label(t(info.label), systemImage: active ? "doc.text.fill" : info.symbol)
        } primaryAction: {
            tools.toggleReader()
        }
        .disabled(!tools.canToggleReader)
        .help(t(info.label))
    }

    /// Translate: a click translates the page or shows the original; the menu has the language,
    /// site and target choices.
    private var translateButton: some View {
        let info = item.info
        let translation = model.translation
        return Menu {
            PageTranslationToolbarMenu(controller: translation)
        } label: {
            Label(t(info.label), systemImage: translation.isTranslated ? "translate" : info.symbol)
        } primaryAction: {
            if translation.canToggle { translation.toggle() }
        }
        .disabled(!translation.hasPage)
        .help(t(info.label))
    }

    /// The capsule of the shown tab group (its glyph in the group's colour and its name), or the
    /// plain glyph while no group is shown; the menu switches between the groups and makes one.
    private var tabGroupsMenu: some View {
        let info = item.info
        let capsule = TabGroupsCapsule.make(
            shownSet: model.shownSet, groups: model.groups, untitled: t("Untitled Group"))
        return Menu {
            Button(t("New Tab Group")) { model.newGroup(name: "") }
            Button(t("Show All Tabs")) { model.show(.normal) }
                .disabled(model.shownSet == .normal)
            if !model.groups.isEmpty {
                Divider()
                ForEach(model.groups) { group in
                    Button {
                        model.show(.group(group.id))
                    } label: {
                        Label(
                            group.name.isEmpty ? t("Untitled Group") : group.name,
                            systemImage: group.id == capsule.groupID ? "checkmark" : "square.grid.2x2")
                    }
                }
            }
            if let id = capsule.groupID {
                Divider()
                Button(t("Ungroup Tabs")) { model.ungroup(id) }
                Button(t("Close Group")) { model.closeGroup(id) }
            }
        } label: {
            tabGroupsLabel(capsule, info: info)
        }
        .help(t(info.label))
    }

    @ViewBuilder
    private func tabGroupsLabel(_ capsule: TabGroupsCapsule, info: ToolbarItemInfo) -> some View {
        if let title = capsule.title {
            Label {
                Text(title)
            } icon: {
                Image(systemName: "square.grid.2x2")
                    .foregroundStyle(capsule.color?.swatch ?? Color.accentColor)
            }
            .labelStyle(.titleAndIcon)
        } else {
            Label(t(info.label), systemImage: info.symbol)
        }
    }
}

/// The edit mode's stand-in for a space (the toolbar draws none outside it): a dashed outline.
struct SpacePlaceholder: View {
    var body: some View {
        RoundedRectangle(cornerRadius: 6, style: .continuous)
            .strokeBorder(.secondary, style: StrokeStyle(lineWidth: 1, dash: [3, 3]))
            .frame(width: 28, height: 20)
    }
}

/// Edit mode on a real toolbar button: it wiggles and has a red remove badge at its top left.
/// The badge stays clickable while the button itself is not.
struct ToolbarEditDecoration: ViewModifier {
    let toolbar: ToolbarModel
    let slot: Int
    let name: String
    @Environment(\.localizer) private var t

    func body(content: Content) -> some View {
        if toolbar.isEditing {
            content
                .toolbarWiggle(seed: slot)
                .overlay(alignment: .topLeading) {
                    ToolbarRemoveBadge(name: name) { toolbar.removeSlot(slot) }
                        .offset(x: -3, y: -3)
                }
        } else {
            content
        }
    }
}

/// The round red minus of the edit mode.
struct ToolbarRemoveBadge: View {
    let name: String
    let action: () -> Void
    @Environment(\.localizer) private var t

    var body: some View {
        Button(action: action) {
            Image(systemName: "minus")
                .font(.system(size: 8, weight: .heavy))
                .foregroundStyle(.white)
                .frame(width: 15, height: 15)
                .background(Circle().fill(.red))
                .overlay(Circle().strokeBorder(.white.opacity(0.85), lineWidth: 1))
        }
        .buttonStyle(.plain)
        .accessibilityLabel(t("Remove {name}").replacingOccurrences(of: "{name}", with: name))
        .help(t("Hide Button"))
    }
}

/// A subtle rotation back and forth, like the desktop's edit mode and the home screen's; each
/// item has its own phase. With Reduce Motion it stays still.
struct ToolbarWiggle: ViewModifier {
    let seed: Int
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @State private var tilted = false

    private var angle: Double {
        if reduceMotion { return 0 }
        return tilted ? 1.6 : -1.6
    }

    private var wiggle: Animation? {
        if reduceMotion { return nil }
        let duration = 0.12 + Double(seed % 4) * 0.012
        return Animation.easeInOut(duration: duration).repeatForever(autoreverses: true)
    }

    func body(content: Content) -> some View {
        content
            .rotationEffect(.degrees(angle))
            .animation(wiggle, value: tilted)
            .onAppear { tilted = true }
    }
}

extension View {
    func toolbarWiggle(seed: Int) -> some View {
        modifier(ToolbarWiggle(seed: seed))
    }
}
