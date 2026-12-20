import AxionKit
import SwiftUI

/// A row of the browser sidebar that can be selected: a tab (the selected tab of the shown set).
public enum SidebarItem: Hashable, Sendable {
    case tab(UUID)
}

/// The browser sidebar, with the desktop sidebar's content and order
/// (crates/axion-app/src/browser/screens/sidebar.rs):
///
/// - Header (the sidebar column's toolbar): New Tab Group; the system's sidebar toggle.
/// - "N Tabs": the tabs outside every group, then "Private" (the private tabs) while that set or
///   the private one is shown, then "Tab Groups" with every group in its own colour. A set's row
///   is in the accent colour (a group's own colour) on a faint wash while it is shown; its
///   chevron folds and unfolds its tabs (on hover, and always while folded). Tabs are indented
///   under their set; the selected one is the list's selection; a close button takes the site
///   icon's place on hover (not on pinned tabs, which show a pin); a speaker (mute / unmute)
///   while the tab plays audio or is muted; the tab's context menu is `TabMenuItems` (Move to Tab
///   Group, Close Other Tabs, ...), a group row's is `GroupMenuItems` (Rename, Colour, Ungroup).
/// - "Quick Access": Bookmarks, Reading List, History, Playlist, Downloads, Passwords and
///   Settings, each with its coloured glyph; all but Settings open a panel (`QuickAccessView`).
public struct LibrarySidebar: View {
    let model: BrowserModel
    let openSettings: () -> Void
    @Environment(\.localizer) private var t
    @State private var selection: SidebarItem?
    @State private var panel: QuickAccessPanel?
    @State private var namingGroup = false
    @State private var groupName = ""
    /// The group whose name is being edited (the group menu's Rename Group).
    @State private var renamingGroup: UUID?
    @State private var newName = ""

    public init(model: BrowserModel, openSettings: @escaping () -> Void) {
        self.model = model
        self.openSettings = openSettings
    }

    public var body: some View {
        List(selection: $selection) {
            Section {
                setRow(
                    .normal, title: tabCount, systemImage: "square.on.square", glyphColor: nil, accent: nil)
                tabRows(.normal)
            }
            if model.shownSet == .normal || model.shownSet == .privateTabs {
                Section {
                    setRow(
                        .privateTabs, title: t("Private"), systemImage: "hand.raised.fill",
                        glyphColor: .purple, accent: nil)
                    tabRows(.privateTabs)
                }
            }
            if !model.groups.isEmpty {
                Section(t("Tab Groups")) {
                    ForEach(model.groups) { group in
                        setRow(
                            .group(group.id), title: group.name.isEmpty ? t("Untitled Group") : group.name,
                            systemImage: "square.grid.2x2", glyphColor: nil, accent: group.color.swatch
                        )
                        .contextMenu {
                            GroupMenuItems(model: model, group: group) {
                                newName = group.name
                                renamingGroup = group.id
                            }
                        }
                        tabRows(.group(group.id))
                    }
                }
            }
            Section {
                if model.sidebar.isEditing {
                    editingRows
                } else {
                    ForEach(model.sidebar.layout.shown, id: \.self) { row in
                        quickRow(for: row)
                    }
                }
            } header: {
                quickAccessHeader
            }
        }
        .listStyle(.sidebar)
        .modifier(SidebarSectionSpacing())
        .scrollEdgeEffectStyle(.soft, for: .all)
        #if os(macOS)
            // The floating glass sidebar has rounded corners and no bar at its bottom: this empty
            // bar gives the list its bottom inset, and the rows fade out under it (the soft scroll
            // edge effect) instead of being cut by the panel's edge, like the desktop's
            // bottom fade.
            .safeAreaBar(edge: .bottom, spacing: 0) {
                Color.clear.frame(height: 14)
            }
        #endif
        .toolbar {
            ToolbarItem {
                Button {
                    groupName = ""
                    namingGroup = true
                } label: {
                    Label(t("New Tab Group"), systemImage: "plus.square.on.square")
                }
                .help(t("New Tab Group"))
            }
        }
        .alert(t("New Tab Group"), isPresented: $namingGroup) {
            TextField(t("Group Name"), text: $groupName)
            Button(t("Create")) { model.newGroup(name: groupName) }
            Button(t("Cancel"), role: .cancel) {}
        }
        .alert(
            t("Rename Group"),
            isPresented: Binding(get: { renamingGroup != nil }, set: { if !$0 { renamingGroup = nil } })
        ) {
            TextField(t("Group Name"), text: $newName)
            Button(t("Rename")) {
                if let id = renamingGroup { model.renameGroup(id, to: newName) }
                renamingGroup = nil
            }
            Button(t("Cancel"), role: .cancel) { renamingGroup = nil }
        }
        .sheet(item: $panel) { kind in
            QuickAccessView(kind: kind, model: model) { panel = nil }
                .environment(\.localizer, t)
        }
        .onChange(of: selection) {
            if case .tab(let id) = selection, id != model.selectedTabID { model.select(id) }
        }
        .onChange(of: model.selectedTabID) {
            selection = model.selectedTabID.map { SidebarItem.tab($0) }
        }
        .onAppear {
            selection = model.selectedTabID.map { SidebarItem.tab($0) }
        }
        .onChange(of: model.requestedPanel, initial: true) {
            // `--quick-access`: open the panel the launch asked for, once.
            if let requested = model.requestedPanel {
                model.requestedPanel = nil
                panel = requested
            }
        }
    }

    /// "1 Tab" / "N Tabs": the tabs outside every group.
    private var tabCount: String {
        let count = model.members(of: .normal).count
        let format = count == 1 ? t("{n} Tab") : t("{n} Tabs")
        return format.replacingOccurrences(of: "{n}", with: String(count))
    }

    private func setRow(
        _ set: TabSet, title: String, systemImage: String, glyphColor: Color?, accent: Color?
    ) -> some View {
        SetRow(
            title: title,
            systemImage: systemImage,
            glyphColor: glyphColor,
            accent: accent ?? Color.accentColor,
            isCurrent: model.shownSet == set,
            isFolded: model.foldedSets.contains(set),
            hideLabel: t("Hide Tabs"),
            showLabel: t("Show Tabs"),
            show: { model.show(set) },
            toggleFold: { model.toggleFold(set) })
    }

    /// A set's tabs, unless it is folded.
    @ViewBuilder
    private func tabRows(_ set: TabSet) -> some View {
        if !model.foldedSets.contains(set) {
            ForEach(model.members(of: set)) { tab in
                TabRow(
                    title: tab.displayTitle(t),
                    url: tab.page.url,
                    isPrivate: tab.isPrivate,
                    isStartPage: tab.isStartPage,
                    isLoading: tab.page.isLoading,
                    isPinned: tab.isPinned,
                    showsSpeaker: model.showsAudioIndicator && tab.showsSpeaker,
                    isMuted: tab.page.isMuted,
                    closeLabel: t("Close Tab"),
                    close: { model.close(tab.id) },
                    toggleMute: { model.toggleMute(tab.id) }
                )
                .tag(SidebarItem.tab(tab.id))
                .contextMenu {
                    TabMenuItems(model: model, tab: tab)
                }
            }
        }
    }

    /// "Quick Access"; on the Mac its menu has "Customize Sidebar…" (the sidebar's edit mode).
    @ViewBuilder
    private var quickAccessHeader: some View {
        #if os(macOS)
            Text(t("Quick Access"))
                .contextMenu {
                    Button(t("Customize Sidebar…")) { model.sidebar.beginEditing() }
                        .disabled(model.sidebar.isEditing)
                }
        #else
            Text(t("Quick Access"))
        #endif
    }

    private func quickInfo(_ row: QuickAccessRow) -> (title: String, symbol: String, color: Color) {
        switch row {
        case .bookmarks: return (t("Bookmarks"), "book", .blue)
        case .readingList: return (t("Reading List"), "eyeglasses", .purple)
        case .history: return (t("History"), "clock", .pink)
        case .playlist: return (t("Playlist"), "list.and.film", .red)
        case .downloads: return (t("Downloads"), "arrow.down.circle", .orange)
        case .passwords: return (t("Passwords"), "key", .yellow)
        case .settings: return (t("Settings"), "gearshape", .green)
        }
    }

    private func open(_ row: QuickAccessRow) {
        switch row {
        case .bookmarks: panel = .bookmarks
        case .readingList: panel = .readingList
        case .history: panel = .history
        case .playlist: panel = .playlist
        case .downloads: panel = .downloads
        case .passwords: panel = .passwords
        case .settings: openSettings()
        }
    }

    private func quickRow(for row: QuickAccessRow) -> some View {
        let info = quickInfo(row)
        return quickRow(info.title, info.symbol, info.color) { open(row) }
    }

    /// The edit mode: the rows wiggle with a remove badge and move by dragging; the hidden ones
    /// are listed with a plus to bring them back.
    @ViewBuilder
    private var editingRows: some View {
        let shown = model.sidebar.layout.shown
        ForEach(Array(shown.enumerated()), id: \.element) { index, row in
            let info = quickInfo(row)
            HStack(spacing: 8) {
                ToolbarRemoveBadge(name: info.title) { model.sidebar.remove(row) }
                Label {
                    Text(info.title)
                } icon: {
                    Image(systemName: info.symbol).foregroundStyle(info.color)
                }
                Spacer(minLength: 0)
                Image(systemName: "line.3.horizontal").foregroundStyle(.secondary)
            }
            .toolbarWiggle(seed: index)
            .draggable(row.rawValue)
            .dropDestination(for: String.self) { items, _ in
                guard let id = items.first, let dragged = QuickAccessRow(rawValue: id), dragged != row else {
                    return false
                }
                model.sidebar.move(dragged, to: row)
                return true
            }
            .contextMenu {
                Button(t("Move Up")) { model.sidebar.shift(row, by: -1) }
                    .disabled(index == 0)
                Button(t("Move Down")) { model.sidebar.shift(row, by: 1) }
                    .disabled(index == shown.count - 1)
                Button(t("Hide Button")) { model.sidebar.remove(row) }
            }
        }
        ForEach(model.sidebar.layout.hidden, id: \.self) { row in
            let info = quickInfo(row)
            HStack(spacing: 8) {
                Button {
                    model.sidebar.add(row)
                } label: {
                    Image(systemName: "plus.circle.fill").foregroundStyle(.green)
                }
                .buttonStyle(.plain)
                .accessibilityLabel(t("Add {name}").replacingOccurrences(of: "{name}", with: info.title))
                Text(info.title).foregroundStyle(.secondary)
            }
        }
        HStack {
            Button(t("Reset to Default")) { model.sidebar.reset() }
            Spacer()
            Button(t("Done")) { model.sidebar.endEditing() }
                .buttonStyle(.borderedProminent)
        }
    }

    private func quickRow(
        _ title: String, _ systemImage: String, _ color: Color, action: @escaping () -> Void
    ) -> some View {
        Button(action: action) {
            Label {
                Text(title)
            } icon: {
                Image(systemName: systemImage).foregroundStyle(color)
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            .contentShape(.rect)
        }
        .buttonStyle(.plain)
    }
}

extension TabGroupColor {
    /// The colour of the group's row and glyph while it is shown.
    var swatch: Color {
        switch self {
        case .blue: .blue
        case .red: .red
        case .orange: .orange
        case .yellow: .yellow
        case .green: .green
        case .purple: .purple
        case .pink: .pink
        case .grey: .gray
        }
    }
}

/// Sizes shared by the set rows and the tab rows, so they are equally tall.
private enum SidebarMetrics {
    #if os(iOS)
        // The iPad's sidebar: a smaller, lighter type than the Quick Access rows, with clear air
        // between a group header, its tabs and the next group (as Safari's tab groups).
        // Slim rows: the list's selection box around the shown tab is the row's own height, so a
        // tall row made it a fat block that ran into the set header above it.
        static let rowHeight: CGFloat = 28
        static let rowFont: Font = .system(size: 15, weight: .regular)
        static let rowFontCurrent: Font = .system(size: 15, weight: .medium)
        static let rowVerticalInset: CGFloat = 1
        static let sectionSpacing: CGFloat = 18
    #else
        static let rowHeight: CGFloat = 32
        static let rowFont: Font = .body
        static let rowFontCurrent: Font = .body.weight(.semibold)
        static let rowVerticalInset: CGFloat = 0
        static let sectionSpacing: CGFloat = 0
    #endif
    static let rowCorner: CGFloat = 10
}

extension View {
    /// The set rows' and tab rows' own insets on the iPad (vertical air between rows); the
    /// Mac keeps the list's.
    @ViewBuilder
    fileprivate func sidebarRowInsets() -> some View {
        #if os(iOS)
            listRowInsets(
                EdgeInsets(
                    top: SidebarMetrics.rowVerticalInset, leading: 12,
                    bottom: SidebarMetrics.rowVerticalInset, trailing: 12))
        #else
            self
        #endif
    }
}

/// A tab set's row: its glyph, name (accent while shown) and the fold chevron.
private struct SetRow: View {
    let title: String
    let systemImage: String
    /// A glyph colour of its own (Private's purple); nil: the label colour, accent while shown.
    let glyphColor: Color?
    let accent: Color
    let isCurrent: Bool
    let isFolded: Bool
    let hideLabel: String
    let showLabel: String
    let show: () -> Void
    let toggleFold: () -> Void
    @State private var hovered = false
    #if os(iOS)
        /// Touch screens have no hover: the chevron always shows.
        private let alwaysShowsFold = true
    #else
        private let alwaysShowsFold = false
    #endif

    /// The row's fill: the set's colour while shown, a soft grey on hover.
    private var highlight: Color {
        #if os(iOS)
            // The iPad marks the shown set by its accent name only: its tab below already has the
            // list's selection box, and two boxes on top of each other read as one fat block.
            if isCurrent { return Color.clear }
        #endif
        if isCurrent { return accent.opacity(0.12) }
        return hovered ? Color.primary.opacity(0.08) : Color.clear
    }

    var body: some View {
        HStack(spacing: 6) {
            Image(systemName: systemImage)
                .foregroundStyle(glyphColor ?? (isCurrent ? accent : Color.primary))
                .frame(width: 18)
            Text(title)
                .font(isCurrent ? SidebarMetrics.rowFontCurrent : SidebarMetrics.rowFont)
                .foregroundStyle(isCurrent ? accent : Color.primary)
                .lineLimit(1)
                .truncationMode(.tail)
            Spacer(minLength: 4)
            if hovered || isFolded || alwaysShowsFold {
                Button(action: toggleFold) {
                    Image(systemName: isFolded ? "chevron.right" : "chevron.down")
                        .font(.caption.weight(.semibold))
                        .frame(width: 16, height: 16)
                        .contentShape(.rect)
                }
                .buttonStyle(.plain)
                .foregroundStyle(.secondary)
                .help(isFolded ? showLabel : hideLabel)
                .accessibilityLabel(isFolded ? showLabel : hideLabel)
            }
        }
        // Tab rows' height, and their rounded highlight (hover, shown set) as the row's background.
        .frame(minHeight: SidebarMetrics.rowHeight)
        .sidebarRowInsets()
        .listRowBackground(
            RoundedRectangle(cornerRadius: SidebarMetrics.rowCorner, style: .continuous)
                .fill(highlight)
                .padding(.horizontal, 6)
        )
        .contentShape(.rect)
        .onTapGesture(perform: show)
        #if os(iOS)
            .hoverEffect(.highlight)
        #endif
        .onHover { hovered = $0 }
        .help(title)
        .accessibilityElement(children: .contain)
        .accessibilityAddTraits(isCurrent ? [.isButton, .isSelected] : .isButton)
    }
}

/// A tab's row, indented under its set: the site's icon (the start page a star), a
/// close button in its place on hover (not on a pinned tab), the title, then a pin on a pinned
/// tab and the speaker (mute / unmute) while it plays audio or is muted, as on the desktop.
private struct TabRow: View {
    let title: String
    let url: URL?
    let isPrivate: Bool
    let isStartPage: Bool
    let isLoading: Bool
    let isPinned: Bool
    let showsSpeaker: Bool
    let isMuted: Bool
    let closeLabel: String
    let close: () -> Void
    let toggleMute: () -> Void
    @State private var hovered = false

    var body: some View {
        HStack(spacing: 6) {
            ZStack {
                if hovered && !isPinned {
                    Button(action: close) {
                        Image(systemName: "xmark")
                            .font(.system(size: 9, weight: .bold))
                            .frame(width: 16, height: 16)
                            .contentShape(.rect)
                    }
                    .buttonStyle(.plain)
                    .foregroundStyle(.secondary)
                    .help(closeLabel)
                    .accessibilityLabel(closeLabel)
                } else if isLoading {
                    ProgressView().controlSize(.mini).controlAccent()
                } else if isStartPage {
                    Image(systemName: "star")
                        .font(.system(size: 13))
                        .foregroundStyle(.secondary)
                } else {
                    FaviconView(url: url, size: 16, isPrivate: isPrivate)
                }
            }
            // The same box for every kind of icon, so the start page's row is as tall as the others.
            .frame(width: 18, height: 18)
            Text(title)
                .font(SidebarMetrics.rowFont)
                .lineLimit(1)
                .truncationMode(.tail)
            if isPinned || showsSpeaker {
                Spacer(minLength: 2)
            }
            if isPinned {
                Image(systemName: "pin.fill")
                    .font(.system(size: 9, weight: .semibold))
                    .foregroundStyle(.secondary)
                    .frame(width: 16, height: 16)
                    .accessibilityHidden(true)
            }
            if showsSpeaker {
                TabSpeakerButton(isMuted: isMuted, side: 16, toggle: toggleMute)
            }
        }
        .padding(.leading, 14)
        .frame(minHeight: SidebarMetrics.rowHeight)
        .sidebarRowInsets()
        .onHover { hovered = $0 }
        .help(title)
        .accessibilityAction(named: Text(closeLabel), close)
    }
}

/// More air between the sidebar's sections (the iPad only; the Mac keeps the list's spacing).
private struct SidebarSectionSpacing: ViewModifier {
    func body(content: Content) -> some View {
        #if os(iOS)
            content.listSectionSpacing(.custom(SidebarMetrics.sectionSpacing))
        #else
            content
        #endif
    }
}
