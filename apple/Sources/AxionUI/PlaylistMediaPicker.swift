import SwiftUI

/// The list the Playlist button shows when the page has several videos or audios: poster (when
/// the page gives one), name, length, and a badge on the one playing now (the first row). A tap
/// puts that one on the Playlist.
struct PlaylistMediaPicker: View {
    @Environment(\.localizer) private var t
    let candidates: [PageMedia]
    let pick: (PageMedia) -> Void

    var body: some View {
        ScrollView {
            VStack(spacing: 0) {
                ForEach(candidates, id: \.src) { media in
                    row(media)
                }
            }
            .padding(.vertical, 6)
        }
        .frame(minWidth: 300, idealWidth: 340, maxWidth: 420, minHeight: 120, maxHeight: 420)
    }

    private func row(_ media: PageMedia) -> some View {
        Button {
            pick(media)
        } label: {
            HStack(spacing: 10) {
                if !media.poster.isEmpty, let poster = URL(string: media.poster) {
                    AsyncImage(url: poster) { image in
                        image.resizable().scaledToFill()
                    } placeholder: {
                        Color.clear
                    }
                    .frame(width: 64, height: 40)
                    .clipShape(.rect(cornerRadius: 6))
                }
                VStack(alignment: .leading, spacing: 2) {
                    Text(title(of: media))
                        .lineLimit(2)
                        .multilineTextAlignment(.leading)
                    HStack(spacing: 6) {
                        Text(PageMedia.durationText(media.duration))
                            .foregroundStyle(.secondary)
                        if media.playing {
                            Label(t("Playing Now"), systemImage: "speaker.wave.2.fill")
                                .foregroundStyle(.tint)
                        }
                    }
                    .font(.caption)
                }
                Spacer(minLength: 0)
            }
            .padding(.horizontal, 12)
            .padding(.vertical, 6)
            .contentShape(.rect)
        }
        .buttonStyle(.plain)
        .accessibilityLabel(title(of: media))
    }

    /// The element's name, else the last part of its address.
    private func title(of media: PageMedia) -> String {
        if !media.displayName.isEmpty { return media.displayName }
        return URL(string: media.src)?.lastPathComponent ?? media.src
    }
}
