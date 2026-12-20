import AxionKit
import CoreGraphics
import SwiftUI
import UniformTypeIdentifiers

#if os(iOS)
    import PhotosUI
#endif

/// The sheet behind the start page's Edit button: pick one of Axion's wallpapers or add a photo
/// of your own, and choose which rows the page shows. Everything is saved at once through the
/// core (`home.*` in `config.toml`, shared with the desktop's start page); the labels and the
/// dim slider's range come from the core's schema.
struct StartPageEditor: View {
    let store: StartPageStore
    let seed: Int
    let done: () -> Void
    @Environment(\.localizer) private var t
    @State private var schema: SettingsSchema? = try? SettingsSchema.load()
    @State private var importing = false
    @State private var failed = false
    #if os(iOS)
        @State private var picked: PhotosPickerItem?
    #endif

    private let columns = [GridItem(.adaptive(minimum: 104, maximum: 150), spacing: 12)]

    var body: some View {
        NavigationStack {
            Form {
                Section(t("Backgrounds")) {
                    LazyVGrid(columns: columns, spacing: 12) {
                        randomTile
                        ForEach(StartWallpaper.all) { wallpaper in
                            tile(.builtIn(wallpaper), title: StartWallpaperTitle.text(wallpaper, t))
                        }
                        // Keyed by the file (not the position): removing one animates only that tile
                        // out while the others slide into the gap.
                        ForEach(store.customFiles, id: \.self) { name in
                            tile(.custom(name), title: customTitle(name))
                                .transition(.scale(scale: 0.6).combined(with: .opacity))
                                // The tile sits in a Form row: without its own preview the
                                // menu lifts the whole grid. The preview shows just this picture.
                                .contextMenu {
                                    Button(t("Remove background"), role: .destructive) {
                                        withAnimation(.smooth(duration: 0.3)) { store.removeCustom(name) }
                                    }
                                } preview: {
                                    menuPreview(.custom(name))
                                }
                        }
                    }
                    .padding(.vertical, 4)
                    // The grid's own size follows its rows instead of the Form row jumping
                    // around it: only the tiles move.
                    .animation(.smooth(duration: 0.3), value: store.customFiles)
                    importButton
                }
                Section(t("Start Page")) {
                    ForEach(toggles, id: \.key) { toggle in
                        Toggle(
                            label(toggle.key),
                            isOn: Binding(
                                get: { toggle.value },
                                set: { store.setBool(toggle.key, $0) }))
                    }
                    if let dim = schema?.entries.first(where: { $0.key == "home.background_dim" }) {
                        let range = dim.range
                        LabeledContent(t(dim.label)) {
                            Slider(
                                value: Binding(
                                    get: { store.config.dim },
                                    set: { store.setNumber("home.background_dim", $0) }),
                                in: (range?.min ?? 0)...(range?.max ?? 1))
                                .frame(maxWidth: 220)
                        }
                    }
                }
            }
            .formStyle(.grouped)
            .controlAccent()
            .navigationTitle(t("Customize Start Page"))
            #if os(iOS)
                .navigationBarTitleDisplayMode(.inline)
            #endif
            .toolbar {
                ToolbarItem(placement: .confirmationAction) {
                    Button(t("Done"), action: done)
                }
            }
            .alert(t("The picture couldn't be saved."), isPresented: $failed) {
                Button(t("OK")) {}
            }
            .fileImporter(isPresented: $importing, allowedContentTypes: [.image]) { result in
                guard case .success(let url) = result else { return }
                let scoped = url.startAccessingSecurityScopedResource()
                defer { if scoped { url.stopAccessingSecurityScopedResource() } }
                add(try? Data(contentsOf: url))
            }
        }
        #if os(macOS)
            .frame(minWidth: 520, idealWidth: 560, minHeight: 560, idealHeight: 640)
        #endif
    }

    // MARK: Rows

    /// The switches, in the page's order. The statistics switch appears with the counter (the
    /// card has nothing to show before).
    private var toggles: [(key: String, value: Bool)] {
        var out = [
            (key: "home.show_top_sites", value: store.config.showTopSites),
            (key: "home.show_bookmarks", value: store.config.showBookmarks),
            (key: "home.show_reading_list", value: store.config.showReadingList),
        ]
        if store.privacySummary != nil { out.append((key: "home.show_stats", value: store.config.showStats)) }
        return out
    }

    /// The row's label from the core's schema (English there, translated here).
    private func label(_ key: String) -> String {
        schema?.entries.first(where: { $0.key == key }).map { t($0.label) } ?? key
    }

    /// "Background 2": the file's place in the list.
    private func customTitle(_ name: String) -> String {
        let index = store.customFiles.firstIndex(of: name) ?? 0
        return t("Background {n}").replacingOccurrences(of: "{n}", with: String(index + 1))
    }

    private var selected: WallpaperChoice? {
        let background = store.config.background
        if StartWallpaper.named(background) != nil || store.customFiles.contains(background) {
            return store.choice(random: seed)
        }
        return nil
    }

    /// "Random Landscape": a different built-in wallpaper for every new start page.
    private var randomTile: some View {
        Button {
            store.select(background: "landscapes")
        } label: {
            VStack(spacing: 6) {
                Image(systemName: "shuffle")
                    .font(.title2)
                    .frame(maxWidth: .infinity)
                    .frame(height: 70)
                    .background(.quaternary, in: RoundedRectangle(cornerRadius: 12, style: .continuous))
                    .overlay(ring(selected == nil))
                Text(t("Random Landscape")).font(.caption).lineLimit(1)
            }
        }
        .buttonStyle(.plain)
        .accessibilityAddTraits(selected == nil ? .isSelected : [])
    }

    private func tile(_ choice: WallpaperChoice, title: String) -> some View {
        Button {
            switch choice {
            case .builtIn(let wallpaper): store.select(background: wallpaper.id)
            case .custom(let name): store.select(background: name)
            }
        } label: {
            VStack(spacing: 6) {
                WallpaperThumbnail(store: store, choice: choice)
                    .frame(height: 70)
                    .clipShape(RoundedRectangle(cornerRadius: 12, style: .continuous))
                    .overlay(ring(selected == choice))
                Text(title).font(.caption).lineLimit(1)
            }
        }
        .buttonStyle(.plain)
        .accessibilityLabel(title)
        .accessibilityAddTraits(selected == choice ? .isSelected : [])
    }

    /// The long-press preview: the picture alone, in the screen's proportions.
    private func menuPreview(_ choice: WallpaperChoice) -> some View {
        WallpaperThumbnail(store: store, choice: choice)
            .frame(width: 280, height: 180)
            .clipShape(RoundedRectangle(cornerRadius: 16, style: .continuous))
    }

    private func ring(_ on: Bool) -> some View {
        RoundedRectangle(cornerRadius: 12, style: .continuous)
            .strokeBorder(Color.accentColor, lineWidth: on ? 3 : 0)
    }

    // MARK: Adding a photo

    @ViewBuilder
    private var importButton: some View {
        #if os(iOS)
            PhotosPicker(selection: $picked, matching: .images) {
                Label(t("Choose Photo…"), systemImage: "photo.badge.plus")
            }
            .onChange(of: picked) {
                guard let item = picked else { return }
                Task {
                    add(try? await item.loadTransferable(type: Data.self))
                    picked = nil
                }
            }
        #else
            Button {
                importing = true
            } label: {
                Label(t("Choose Photo…"), systemImage: "photo.badge.plus")
            }
        #endif
    }

    private func add(_ data: Data?) {
        guard let data else {
            failed = true
            return
        }
        do { try store.importPhoto(data) } catch { failed = true }
    }
}

/// A small picture of a wallpaper for the picker (decoded down to the tile's size, not the full
/// picture: twelve full-size pictures would be tens of MB).
private struct WallpaperThumbnail: View {
    let store: StartPageStore
    let choice: WallpaperChoice
    @State private var image: CGImage?

    var body: some View {
        Color.clear
            .overlay {
                if let image {
                    Image(decorative: image, scale: 1)
                        .resizable()
                        .aspectRatio(contentMode: .fill)
                }
            }
            .clipped()
            .task(id: choice) {
                let url: URL?
                switch choice {
                case .builtIn(let wallpaper): url = StartWallpaperFiles.url(for: wallpaper)
                case .custom(let name): url = store.fileURL(custom: name)
                }
                guard let url else { return }
                image = await Task.detached(priority: .utility) {
                    WallpaperImages.image(url: url, maxPixel: 360)
                }.value
            }
    }
}

/// The wallpapers' names. Each title is a literal `t("...")`, so the catalog scanner sees it
/// (the desktop's Settings uses the same titles).
enum StartWallpaperTitle {
    static func text(_ wallpaper: StartWallpaper, _ t: Localizer) -> String {
        switch wallpaper.resource {
        case "dawn-peaks": t("Dawn Peaks")
        case "golden-dunes": t("Golden Dunes")
        case "alpine-lake": t("Alpine Lake")
        case "forest-mist": t("Forest Mist")
        case "aurora-night": t("Aurora Night")
        case "dusk-ridges": t("Dusk Ridges")
        case "snow-peaks": t("Snow Peaks")
        case "desert-dusk": t("Desert Dusk")
        case "lake-sunrise": t("Lake Sunrise")
        case "pine-golden": t("Golden Pines")
        case "misty-valley": t("Misty Valley")
        case "starry-lake": t("Starry Lake")
        default: wallpaper.resource
        }
    }
}
