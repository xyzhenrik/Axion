import AxionKit
import CoreGraphics
import SwiftUI

/// The start page (a new tab, Start Page): one of Axion's wallpapers (or the user's own photo)
/// with the top sites as a row of tiles, the bookmarks and the unread Reading List over it,
/// and Edit at the bottom (`StartPageEditor`). The same view on the Mac, the iPad and the iPhone.
///
/// The picture and the lists are content; the controls (Edit, Show More) and, by user decision
/// (2026-12-18), the site tiles' plates are Liquid Glass.
public struct StartPage: View {
    let model: BrowserModel
    @State private var position = ScrollPosition(edge: .top)
    @State private var editing = false

    public init(model: BrowserModel) {
        self.model = model
    }

    private var store: StartPageStore { model.startPage }

    /// Picks the built-in wallpaper while the setting is "landscapes": one per tab, kept for as
    /// long as the tab exists (not per view instance, which SwiftUI re-creates).
    private var seed: Int { model.wallpaperSeed(of: model.selectedTabID) }

    public var body: some View {
        ZStack {
            StartWallpaperView(
                store: store, choice: store.choice(random: seed), isPrivate: model.selectedTab?.isPrivate == true)
            ScrollView {
                StartPageSections(model: model, store: store)
                    .frame(maxWidth: .infinity)
            }
            .scrollPosition($position)
            .onScrollGeometryChange(for: CGFloat.self) { geometry in
                geometry.contentOffset.y + geometry.contentInsets.top
            } action: { _, offset in
                model.pageScrolled(to: offset)
            }
            .onChange(of: model.scrollDemoRequest) {
                withAnimation { position.scrollTo(edge: .bottom) }
            }
            .scrollEdgeEffectStyle(.soft, for: .all)
        }
        .overlay(alignment: .bottom) {
            StartPageFooter(store: store, choice: store.choice(random: seed)) { editing = true }
        }
        .task {
            store.refreshInBackground()
        }
        .onChange(of: model.history.count) {
            store.refreshInBackground()
        }
        .sheet(isPresented: $editing, onDismiss: { store.refresh() }) {
            StartPageEditor(store: store, seed: seed) { editing = false }
        }
    }
}

/// The start page as a picture, without scrolling or the Edit button: the tab overview shows
/// it scaled down as the start page tab's card.
public struct StartPageContent: View {
    let model: BrowserModel
    /// The tab whose start page this is (nil: the shown tab).
    let tabID: UUID?
    /// Whether that tab is private, when the caller knows it: then this view does not read
    /// `model.tabs`, which changes with every state change of every tab (each tab overview card
    /// draws one of these, and redrew it for any tab's change).
    let isPrivate: Bool?

    public init(model: BrowserModel, tabID: UUID? = nil, isPrivate: Bool? = nil) {
        self.model = model
        self.tabID = tabID
        self.isPrivate = isPrivate
    }

    public var body: some View {
        let id = tabID ?? model.selectedTabID
        let seed = model.wallpaperSeed(of: id)
        let isPrivate = self.isPrivate ?? (model.tabs.first { $0.id == id }?.isPrivate == true)
        ZStack(alignment: .top) {
            StartWallpaperView(
                store: model.startPage, choice: model.startPage.choice(random: seed), isPrivate: isPrivate)
            StartPageSections(model: model, store: model.startPage)
        }
        .clipped()
    }
}

// MARK: Wallpaper

/// The picture under the page, dimmed by `home.background_dim` and blurred by
/// `home.background_blur`, with a soft scrim at the top and bottom so white text and the bars'
/// glass stay readable on a bright picture. Private tabs show no picture (as on the desktop).
struct StartWallpaperView: View {
    let store: StartPageStore
    let choice: WallpaperChoice
    let isPrivate: Bool
    @State private var image: CGImage?

    init(store: StartPageStore, choice: WallpaperChoice, isPrivate: Bool) {
        self.store = store
        self.choice = choice
        self.isPrivate = isPrivate
        // A picture decoded before is there in the first frame (the zoom to and from the tab
        // overview never shows the empty dark colour).
        _image = State(initialValue: store.cachedImage(for: choice, maxPixel: Self.maxPixel))
    }

    #if os(macOS)
        private static let maxPixel = 2880
    #else
        private static let maxPixel = 2048
    #endif
    private var maxPixel: Int { Self.maxPixel }

    var body: some View {
        ZStack {
            Color(red: 0.07, green: 0.08, blue: 0.10)
            if let image, !isPrivate {
                Color.clear.overlay {
                    Image(decorative: image, scale: 1)
                        .resizable()
                        .aspectRatio(contentMode: .fill)
                        .blur(radius: store.config.blur, opaque: true)
                }
                .clipped()
                .transition(.opacity)
                Color.black.opacity(store.config.dim)
            }
            LinearGradient(
                stops: [
                    .init(color: .black.opacity(0.28), location: 0),
                    .init(color: .clear, location: 0.3),
                    .init(color: .clear, location: 0.6),
                    .init(color: .black.opacity(0.4), location: 1),
                ], startPoint: .top, endPoint: .bottom)
        }
        .ignoresSafeArea()
        .animation(.easeInOut(duration: 0.35), value: image == nil)
        .task(id: choice) {
            // Kept while the same picture is shown; a new choice replaces it when decoded.
            if let cached = store.cachedImage(for: choice, maxPixel: maxPixel) {
                image = cached
            } else if let loaded = await store.image(for: choice, maxPixel: maxPixel) {
                image = loaded
            }
        }
        .accessibilityHidden(true)
    }
}

/// Edit at the bottom right (glass), the wallpaper's credit line at the bottom left.
private struct StartPageFooter: View {
    let store: StartPageStore
    let choice: WallpaperChoice
    let edit: () -> Void
    @Environment(\.localizer) private var t

    var body: some View {
        HStack(alignment: .bottom) {
            if let credit = choice.credit {
                Text(t("Photo: {name}").replacingOccurrences(of: "{name}", with: credit))
                    .font(.caption)
                    .foregroundStyle(.white.opacity(0.85))
                    .shadow(color: .black.opacity(0.5), radius: 3)
                    .lineLimit(1)
            }
            Spacer(minLength: 12)
            #if os(macOS)
                tileEditing
            #endif
            Button(action: edit) {
                Label(t("Edit"), systemImage: "slider.horizontal.3")
            }
            .buttonStyle(.glass)
            .controlSize(.regular)
        }
        .padding(.horizontal, 20)
        .padding(.bottom, 14)
    }
}

#if os(macOS)
    extension StartPageFooter {
        /// The Mac's tile edit mode: the tiles wiggle, can be removed and reordered; Done ends it.
        @ViewBuilder
        fileprivate var tileEditing: some View {
            if store.editsTiles {
                if store.removedTopSiteCount > 0 {
                    Button(t("Restore Removed Sites")) { store.restoreRemovedTopSites() }
                        .buttonStyle(.glass)
                }
                Button(t("Done")) { store.endEditingTiles() }
                    .buttonStyle(.glassProminent)
            } else {
                Button {
                    store.beginEditingTiles()
                } label: {
                    Label(t("Edit Tiles"), systemImage: "square.grid.2x2")
                }
                .buttonStyle(.glass)
            }
        }
    }
#endif

// MARK: Sections

/// The page's rows, top to bottom: the privacy summary (hidden until a real counter exists),
/// the top sites, the bookmarks and the unread Reading List, as far as the `home.*` switches
/// and the data allow (`StartPageLayout.sections`).
struct StartPageSections: View {
    let model: BrowserModel
    let store: StartPageStore
    @Environment(\.localizer) private var t
    @State private var rowWidth: CGFloat = 400
    @State private var topSitesExpanded = false
    @State private var bookmarksExpanded = false

    private let padding: CGFloat = 24
    private let maxContentWidth: CGFloat = 760
    private let cell: CGFloat = 84
    private let spacing: CGFloat = 12

    private var unread: [ReadingListItem] {
        Array(model.readingList.filter { !$0.isRead }.prefix(4))
    }

    var body: some View {
        let config = store.config
        let sections = StartPageLayout.sections(
            config, topSites: store.topSites.count, bookmarks: model.favourites.count,
            unreadReadingList: unread.count, summary: store.privacySummary)
        ProposedWidthLayout { content(sections: sections, config: config) }
            // Measured here, outside the content: the content's own width includes any overflow
            // (a grid wider than the screen would report its own width back and stay wide).
            .onGeometryChange(for: CGFloat.self) { $0.size.width } action: { rowWidth = max(0, min($0, maxContentWidth) - padding * 2) }
    }

    private func content(sections: [StartPageLayout.Section], config: StartPageConfig) -> some View {
        VStack(alignment: .leading, spacing: 30) {
            ForEach(sections, id: \.self) { section in
                switch section {
                case .privacySummary:
                    if let summary = store.privacySummary { PrivacySummaryCard(summary: summary) }
                case .topSites:
                    SiteTiles(
                        title: t("Favourites"),
                        sites: store.topSites.map { SiteTile(url: $0.url, title: $0.title) },
                        limit: config.topSitesCount, expandedLimit: StartPageStore.expandedTopSites,
                        rowWidth: rowWidth, cell: cell, spacing: spacing, expanded: $topSitesExpanded,
                        model: model,
                        // Long press > Remove from Favourites, as in edit mode's badge.
                        remove: { address in
                            if let site = store.topSites.first(where: { $0.url == address }) { store.removeTopSite(site) }
                        },
                        editing: store.editsTiles,
                        editRemove: { address in
                            if let site = store.topSites.first(where: { $0.url == address }) { store.removeTopSite(site) }
                        },
                        reorder: { dragged, target in store.moveTopSite(url: dragged, before: target) }
                    ) { open($0) }
                case .favorites:
                    SiteTiles(
                        title: t("Bookmarks"),
                        // The bookmarks outside every folder (the Favourites folder of the Bookmarks panel).
                        sites: model.favourites.map { SiteTile(url: $0.url, title: $0.displayTitle) },
                        limit: config.bookmarkCount, expandedLimit: 24,
                        rowWidth: rowWidth, cell: cell, spacing: spacing, expanded: $bookmarksExpanded,
                        model: model,
                        // A bookmark tile can leave the Favourites (the bookmark is deleted).
                        remove: { address in
                            if let bookmark = model.favourites.first(where: { $0.url == address }) {
                                model.removeBookmark(bookmark)
                            }
                        },
                        editing: store.editsTiles,
                        editRemove: { address in
                            if let bookmark = model.favourites.first(where: { $0.url == address }) {
                                model.removeBookmark(bookmark)
                            }
                        },
                        reorder: nil
                    ) { open($0) }
                case .readingList:
                    ReadingListRows(title: t("Reading List"), items: unread) { open($0) }
                }
            }
        }
        .padding(.horizontal, padding)
        .padding(.top, 56)
        .padding(.bottom, 90)
        .frame(maxWidth: maxContentWidth)
        .frame(maxWidth: .infinity)
    }

    private func open(_ address: String) {
        if let url = URL(string: address) { model.open(url) }
    }
}

struct SiteTile: Identifiable, Hashable {
    let url: String
    let title: String
    var id: String { url }
}

/// A titled row of site tiles: one row while collapsed, a grid after "Show More".
private struct SiteTiles: View {
    let title: String
    let sites: [SiteTile]
    let limit: Int
    let expandedLimit: Int
    let rowWidth: CGFloat
    let cell: CGFloat
    let spacing: CGFloat
    @Binding var expanded: Bool
    let model: BrowserModel
    /// Remove from Favourites (nil: the tiles cannot be removed, as the visited sites').
    let remove: ((String) -> Void)?
    /// The tiles are being edited: they wiggle with a remove badge (`editRemove`) and, where
    /// `reorder` is set, move by dragging one onto another.
    let editing: Bool
    let editRemove: ((String) -> Void)?
    let reorder: ((_ dragged: String, _ target: String) -> Void)?
    let open: (String) -> Void
    @Environment(\.localizer) private var t

    var body: some View {
        let columns = StartPageLayout.columns(width: rowWidth, tile: cell, spacing: spacing)
        let shown = StartPageLayout.visibleCount(
            total: sites.count, columns: columns, limit: limit, expandedLimit: expandedLimit, expanded: expanded)
        let hasMore = StartPageLayout.hasMore(
            total: sites.count, columns: columns, limit: limit, expandedLimit: expandedLimit)
        VStack(spacing: 14) {
            Text(title)
                .font(.headline)
                .foregroundStyle(.white.opacity(0.92))
                .shadow(color: .black.opacity(0.45), radius: 3)
                .frame(maxWidth: .infinity, alignment: .leading)
            // One container per row group so neighbouring glass plates blend correctly. The grid
            // is left-aligned (a single tile sits at the leading edge, as on the home screen).
            GlassEffectContainer(spacing: 2) {
                LazyVGrid(
                    columns: Array(
                        repeating: GridItem(.fixed(cell), spacing: spacing), count: max(1, min(columns, shown))),
                    alignment: .leading, spacing: 18
                ) {
                    ForEach(sites.prefix(shown)) { site in
                        SiteTileButton(
                            site: site, model: model, remove: remove, editing: editing, editRemove: editRemove,
                            reorder: reorder
                        ) { open(site.url) }
                    }
                }
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            if hasMore || expanded {
                Button {
                    withAnimation(.snappy) { expanded.toggle() }
                } label: {
                    Text(expanded ? t("Show Less") : t("Show More"))
                        .font(.subheadline.weight(.medium))
                        .padding(.horizontal, 6)
                }
                .buttonStyle(.glass)
            }
        }
    }
}

/// A site: its real icon on an interactive Liquid Glass plate (always about 75 % of the plate,
/// centred), the name under it.
private struct SiteTileButton: View {
    let site: SiteTile
    let model: BrowserModel
    let remove: ((String) -> Void)?
    let editing: Bool
    let editRemove: ((String) -> Void)?
    let reorder: ((_ dragged: String, _ target: String) -> Void)?
    let action: () -> Void
    @Environment(\.localizer) private var t

    private let side: CGFloat = 64

    var body: some View {
        if editing {
            button
                .allowsHitTesting(false)
                .overlay(alignment: .topLeading) {
                    if let editRemove {
                        ToolbarRemoveBadge(name: site.title) { editRemove(site.url) }
                            .offset(x: 4, y: -2)
                    }
                }
                .toolbarWiggle(seed: abs(site.url.hashValue) % 16)
                .modifier(TileReorder(url: site.url, reorder: reorder))
        } else {
            button
        }
    }

    private var button: some View {
        Button(action: action) {
            VStack(spacing: 7) {
                icon
                Text(site.title)
                    .font(.caption)
                    .foregroundStyle(.white)
                    .shadow(color: .black.opacity(0.55), radius: 3)
                    .lineLimit(1)
                    .frame(maxWidth: 84)
            }
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityLabel(site.title)
        .help(site.url)
        .contextMenu {
            Button {
                if let url = URL(string: site.url) { model.newTab(url: url) }
            } label: {
                Label(t("Open in New Tab"), systemImage: "plus.square.on.square")
            }
            LinkMenuExtras(model: model, address: site.url)
            Button {
                copyTextToPasteboard(site.url)
            } label: {
                Label(t("Copy Link"), systemImage: "link")
            }
            if let remove {
                Divider()
                Button(role: .destructive) {
                    remove(site.url)
                } label: {
                    Label(t("Remove from Favourites"), systemImage: "trash")
                }
            }
        }
    }

    /// The plate with the site's icon on it: the icon fills `home.tile_icon_ratio` of the tile and
    /// is centred, whatever size the site's own icon has (a small favicon is scaled up, a big
    /// touch icon down, the aspect ratio is kept).
    private var icon: some View {
        let shape = RoundedRectangle(cornerRadius: side * 0.24, style: .continuous)
        let inner = side * model.startPage.config.tileIconRatio
        return ZStack {
            FaviconView(address: site.url, size: inner)
        }
        .frame(width: side, height: side)
        .glassEffect(.regular.interactive(), in: shape)
    }
}

/// The unread Reading List pages: icon, title and host on a blurred plate.
private struct ReadingListRows: View {
    let title: String
    let items: [ReadingListItem]
    let open: (String) -> Void

    var body: some View {
        VStack(spacing: 10) {
            Text(title)
                .font(.headline)
                .foregroundStyle(.white.opacity(0.92))
                .shadow(color: .black.opacity(0.45), radius: 3)
                .frame(maxWidth: .infinity, alignment: .leading)
            VStack(spacing: 0) {
                ForEach(items) { item in
                    Button {
                        open(item.url)
                    } label: {
                        HStack(spacing: 10) {
                            FaviconView(address: item.url, size: 24)
                            VStack(alignment: .leading, spacing: 1) {
                                Text(item.title.isEmpty ? item.url : item.title)
                                    .lineLimit(1)
                                Text(URL(string: item.url)?.host ?? item.url)
                                    .font(.caption)
                                    .foregroundStyle(.secondary)
                                    .lineLimit(1)
                            }
                            Spacer(minLength: 0)
                        }
                        .padding(.horizontal, 14)
                        .padding(.vertical, 9)
                        .contentShape(Rectangle())
                    }
                    .buttonStyle(.plain)
                }
            }
            .background(.regularMaterial, in: RoundedRectangle(cornerRadius: 18, style: .continuous))
        }
    }
}

/// The privacy summary card: trackers blocked, data and time saved. It is drawn only when the
/// store has a real `PrivacySummary` (SLOT, see `PrivacySummary`): never with made-up numbers.
struct PrivacySummaryCard: View {
    let summary: PrivacySummary
    @Environment(\.localizer) private var t

    var body: some View {
        HStack(alignment: .top, spacing: 0) {
            // Brave's colours: orange, purple-blue, white.
            stat(summary.trackersBlocked.formatted(), t("trackers & ads blocked"), Color(red: 1, green: 0.45, blue: 0.2))
            stat(
                ByteCountFormatter.string(fromByteCount: summary.bytesSaved, countStyle: .file),
                t("bandwidth saved"), Color(red: 0.55, green: 0.5, blue: 1))
            stat(
                Duration.seconds(summary.secondsSaved).formatted(
                    .units(allowed: [.hours, .minutes, .seconds], width: .abbreviated, maximumUnitCount: 2)),
                t("time saved"), .white)
        }
        .padding(.vertical, 16)
        .glassEffect(.regular, in: .rect(cornerRadius: 22))
        .accessibilityElement(children: .combine)
    }

    private func stat(_ value: String, _ label: String, _ color: Color) -> some View {
        VStack(spacing: 3) {
            Text(value).font(.title3.weight(.semibold)).monospacedDigit().foregroundStyle(color)
            Text(label).font(.caption).foregroundStyle(.white.opacity(0.75)).multilineTextAlignment(.center)
        }
        .frame(maxWidth: .infinity)
    }
}

/// Dragging a tile onto another moves it there (the start page's edit mode).
private struct TileReorder: ViewModifier {
    let url: String
    let reorder: ((_ dragged: String, _ target: String) -> Void)?

    func body(content: Content) -> some View {
        if let reorder {
            content
                .draggable(url)
                .dropDestination(for: String.self) { items, _ in
                    guard let dragged = items.first, dragged != url else { return false }
                    reorder(dragged, url)
                    return true
                }
        } else {
            content
        }
    }
}
