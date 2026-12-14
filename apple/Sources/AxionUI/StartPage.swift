import AxionKit
import SwiftUI

/// The start page: Favourites (the first bookmarks) as tiles and Recently Visited, as in Safari.
public struct StartPage: View {
    let model: BrowserModel
    @Environment(\.localizer) private var t
    @State private var position = ScrollPosition(edge: .top)

    public init(model: BrowserModel) {
        self.model = model
    }

    private let columns = [GridItem(.adaptive(minimum: 84, maximum: 96), spacing: 16)]

    public var body: some View {
        ScrollView {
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
                                    Monogram(text: item.displayTitle, size: 22)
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

private struct FavoriteTile: View {
    let title: String
    let url: String
    let action: () -> Void

    var body: some View {
        Button(action: action) {
            VStack(spacing: 6) {
                Monogram(text: URL(string: url)?.host ?? title, size: 64)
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
}

/// A letter tile standing in for a site icon (favicons come with the engine decision).
public struct Monogram: View {
    let text: String
    let size: CGFloat

    public init(text: String, size: CGFloat) {
        self.text = text
        self.size = size
    }

    public var body: some View {
        let cleaned = text.hasPrefix("www.") ? String(text.dropFirst(4)) : text
        let letter = cleaned.first.map { String($0).uppercased() } ?? "?"
        RoundedRectangle(cornerRadius: size * 0.22, style: .continuous)
            .fill(Self.color(for: cleaned).gradient)
            .frame(width: size, height: size)
            .overlay {
                Text(letter)
                    .font(.system(size: size * 0.45, weight: .semibold, design: .rounded))
                    .foregroundStyle(.white)
            }
    }

    private static let palette: [Color] = [.blue, .purple, .pink, .orange, .teal, .indigo, .green, .red]

    private static func color(for text: String) -> Color {
        let sum = text.unicodeScalars.reduce(0) { ($0 &+ Int($1.value)) % 9973 }
        return palette[sum % palette.count]
    }
}
