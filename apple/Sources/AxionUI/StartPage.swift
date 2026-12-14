import AxionKit
import SwiftUI

/// The start page: Favourites (the first bookmarks) as tiles and Recently Visited, as in Safari.
public struct StartPage: View {
    let model: BrowserModel
    @State private var position = ScrollPosition(edge: .top)

    public init(model: BrowserModel) {
        self.model = model
    }

    public var body: some View {
        ScrollView {
            StartPageContent(model: model)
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
        // Content, not navigation: no glass here (HIG). Only the page background continues
        // under the floating sidebar and the toolbar, so there is no seam behind the glass.
        .background {
            Rectangle()
                .fill(.background)
                .backgroundExtensionEffect()
        }
    }
}

/// The start page's content without its scroll view: Favourites (the first bookmarks) as
/// tiles with the sites' icons, then Recently Visited. The tab overview shows it scaled down as
/// the start page tab's picture.
public struct StartPageContent: View {
    let model: BrowserModel
    @Environment(\.localizer) private var t

    public init(model: BrowserModel) {
        self.model = model
    }

    private let columns = [GridItem(.adaptive(minimum: 84, maximum: 96), spacing: 16)]

    public var body: some View {
        VStack(alignment: .leading, spacing: 28) {
            Text(t("Favourites"))
                .font(.title2.weight(.bold))
            if model.bookmarks.isEmpty {
                Text(t("No Bookmarks"))
                    .foregroundStyle(.secondary)
            } else {
                LazyVGrid(columns: columns, alignment: .leading, spacing: 18) {
                    ForEach(model.bookmarks.prefix(24)) { bookmark in
                        FavoriteTile(title: bookmark.displayTitle, url: bookmark.url) {
                            if let url = URL(string: bookmark.url) { model.open(url) }
                        }
                    }
                }
            }
            if !model.history.isEmpty {
                Text(t("Recently Visited"))
                    .font(.title2.weight(.bold))
                VStack(alignment: .leading, spacing: 0) {
                    ForEach(model.history.prefix(8)) { item in
                        Button {
                            if let url = URL(string: item.url) { model.open(url) }
                        } label: {
                            HStack(spacing: 10) {
                                FaviconView(address: item.url, size: 22)
                                Text(item.displayTitle).lineLimit(1)
                                Spacer()
                                Text(URL(string: item.url)?.host ?? item.url)
                                    .foregroundStyle(.secondary)
                                    .lineLimit(1)
                            }
                            .padding(.vertical, 6)
                            .contentShape(Rectangle())
                        }
                        .buttonStyle(.plain)
                    }
                }
                .frame(maxWidth: 640)
            }
        }
        .padding(40)
        .frame(maxWidth: 820, alignment: .leading)
    }
}

/// A favourite: the site's icon on a tile (a touch icon fills it, a small favicon sits in its
/// middle, as in Safari), the title under it.
private struct FavoriteTile: View {
    let title: String
    let url: String
    let action: () -> Void

    private let side: CGFloat = 64

    var body: some View {
        Button(action: action) {
            VStack(spacing: 6) {
                icon
                Text(title)
                    .font(.caption)
                    .lineLimit(2)
                    .multilineTextAlignment(.center)
                    .frame(maxWidth: 84)
            }
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .help(url)
    }

    private var icon: some View {
        let shape = RoundedRectangle(cornerRadius: side * 0.22, style: .continuous)
        return ZStack {
            shape.fill(.quaternary)
            if let image = FaviconStore.shared.image(for: URL(string: url)), image.pixelSide >= side * 1.5 {
                Image(platformImage: image)
                    .resizable()
                    .interpolation(.high)
                    .aspectRatio(contentMode: .fill)
            } else {
                FaviconView(address: url, size: side * 0.5)
            }
        }
        .frame(width: side, height: side)
        .clipShape(shape)
    }
}
