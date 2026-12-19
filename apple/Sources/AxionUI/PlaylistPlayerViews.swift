import AVKit
import AxionKit
import SwiftUI

#if os(macOS)
    import AppKit
#endif

/// The system's player for the Playlist: `AVPlayerViewController` on iPhone and iPad (its controls,
/// Picture in Picture, AirPlay), `AVPlayerView` on the Mac. No controls of Axion's own.
@MainActor
struct SystemPlayerView {
    let player: PlaylistPlayer

    @MainActor
    final class Coordinator: NSObject {
        let player: PlaylistPlayer

        init(player: PlaylistPlayer) {
            self.player = player
        }

        func pictureInPictureStarted() {
            player.isPictureInPictureActive = true
        }

        /// Picture in Picture closed: a video whose window is gone stops with it.
        func pictureInPictureStopped() {
            player.isPictureInPictureActive = false
            if !player.isPresented, player.item != nil, player.hasVideo { player.stop() }
        }

        /// "Back to the app" from Picture in Picture shows the window again.
        func pictureInPictureRestore() {
            player.isPresented = true
        }
    }

    func makeCoordinator() -> Coordinator { Coordinator(player: player) }
}

#if os(iOS)
    extension SystemPlayerView: UIViewControllerRepresentable {
        func makeUIViewController(context: Context) -> AVPlayerViewController {
            let controller = AVPlayerViewController()
            controller.player = player.player
            controller.allowsPictureInPicturePlayback = true
            controller.canStartPictureInPictureAutomaticallyFromInline = true
            // The Now Playing card is published by `PlaylistPlayer` (it has Next and Previous).
            controller.updatesNowPlayingInfoCenter = false
            // The system's fullscreen player has its own Done: playback starts in it, and Done
            // closes the window (no button of Axion's on top).
            controller.entersFullScreenWhenPlaybackBegins = true
            controller.delegate = context.coordinator
            return controller
        }

        func updateUIViewController(_ controller: AVPlayerViewController, context: Context) {
            if controller.player !== player.player { controller.player = player.player }
        }
    }

    extension SystemPlayerView.Coordinator: AVPlayerViewControllerDelegate {
        func playerViewControllerWillStartPictureInPicture(_ controller: AVPlayerViewController) {
            pictureInPictureStarted()
        }

        func playerViewControllerDidStopPictureInPicture(_ controller: AVPlayerViewController) {
            pictureInPictureStopped()
        }

        /// Done in the system's fullscreen player closes the Playlist's window (unless the video
        /// goes on in Picture in Picture).
        func playerViewController(
            _ controller: AVPlayerViewController,
            willEndFullScreenPresentationWithAnimationCoordinator coordinator: UIViewControllerTransitionCoordinator
        ) {
            if !player.isPictureInPictureActive { player.isPresented = false }
        }

        func playerViewController(
            _ controller: AVPlayerViewController,
            restoreUserInterfaceForPictureInPictureStopWithCompletionHandler completionHandler: @escaping (Bool) -> Void
        ) {
            pictureInPictureRestore()
            completionHandler(true)
        }
    }
#else
    extension SystemPlayerView: NSViewRepresentable {
        func makeNSView(context: Context) -> AVPlayerView {
            let view = AVPlayerView()
            view.player = player.player
            view.controlsStyle = .floating
            view.allowsPictureInPicturePlayback = true
            view.showsFullScreenToggleButton = true
            view.delegate = context.coordinator
            return view
        }

        func updateNSView(_ view: AVPlayerView, context: Context) {
            if view.player !== player.player { view.player = player.player }
        }
    }

    extension SystemPlayerView.Coordinator: AVPlayerViewDelegate {
        func playerViewWillStartPictureInPicture(_ playerView: AVPlayerView) {
            pictureInPictureStarted()
        }

        func playerViewDidStopPictureInPicture(_ playerView: AVPlayerView) {
            pictureInPictureStopped()
        }

        func playerView(
            _ playerView: AVPlayerView,
            restoreUserInterfaceForPictureInPictureStopWithCompletionHandler completionHandler: @escaping (Bool) -> Void
        ) {
            pictureInPictureRestore()
            completionHandler(true)
        }
    }
#endif

/// The window the player is shown in: the system player filling it, and a close button.
struct PlaylistPlayerScreen: View {
    let player: PlaylistPlayer
    @Environment(\.localizer) private var t

    var body: some View {
        ZStack(alignment: .topLeading) {
            SystemPlayerView(player: player)
                #if os(iOS)
                    .ignoresSafeArea()
                #endif
            #if os(macOS)
                Button {
                    player.isPresented = false
                } label: {
                    Image(systemName: "xmark")
                        .font(.body.weight(.semibold))
                        .frame(width: 28, height: 28)
                }
                .buttonStyle(.glass)
                .buttonBorderShape(.circle)
                .accessibilityLabel(t("Close"))
                .padding(12)
            #endif
        }
        #if os(macOS)
            .frame(minWidth: 640, idealWidth: 960, minHeight: 400, idealHeight: 560)
        #endif
        .background(Color.black)
    }
}

/// Shows the Playlist's player over a window: a full screen cover on iPhone and iPad, a sheet on the
/// Mac. The Quick Access panel is a sheet itself and cannot have another presented from its parent,
/// so the panel shows the player while it is open (`inPanel`) and the window while it is not.
private struct PlaylistPlayerPresentation: ViewModifier {
    let model: BrowserModel
    let inPanel: Bool
    @Environment(\.localizer) private var t

    private var binding: Binding<Bool> {
        Binding(
            get: { model.playlistPlayer.isPresented && model.playlistPanelOpen == inPanel },
            set: { model.playlistPlayer.isPresented = $0 })
    }

    func body(content: Content) -> some View {
        #if os(iOS)
            content.fullScreenCover(
                isPresented: binding, onDismiss: { model.playlistPlayer.presentationEnded() }
            ) {
                PlaylistPlayerScreen(player: model.playlistPlayer).environment(\.localizer, t)
            }
        #else
            content.sheet(isPresented: binding, onDismiss: { model.playlistPlayer.presentationEnded() }) {
                PlaylistPlayerScreen(player: model.playlistPlayer).environment(\.localizer, t)
            }
        #endif
    }
}

extension View {
    /// The Playlist's player over this view (the window's content; `inPanel`: the Quick Access
    /// panel's, which is a sheet).
    public func playlistPlayer(_ model: BrowserModel, inPanel: Bool = false) -> some View {
        modifier(PlaylistPlayerPresentation(model: model, inPanel: inPanel))
    }
}
