#if os(iOS)
    import AxionUI
    import SwiftUI
    import UIKit

    /// Presents the tab overview over the browser, Safari style: opening shrinks the shown page
    /// into its own card's place in the grid, choosing a card zooms that card up to the full page
    /// (not the whole overview). It is an overlay, not a `fullScreenCover`: the system's zoom
    /// transition scales the whole presented view, it cannot land on one card.
    ///
    /// The zoom draws a picture (`TabPicture`: a snapshot taken at the page's size when opening, the
    /// card's thumbnail when closing; never the live web view) in a frame that animates between the
    /// page's rect and the card picture's rect (the cards report theirs in `OverviewCardFrames`),
    /// while the overview fades in or out under it. The card's own picture shows once the zoom has
    /// landed. Without a card to land on (a new tab, a card that is not on screen) and with Reduce
    /// Motion, the overview only fades.
    struct OverviewPresenter: View {
        let browser: BrowserModel
        @Binding var isPresented: Bool
        /// Told when the overview is fully shown (true) and when it is gone (false).
        let onScreen: (Bool) -> Void

        @Environment(\.accessibilityReduceMotion) private var reduceMotion

        private enum Phase { case hidden, opening, shown, closing }

        @State private var phase: Phase = .hidden
        /// Closing was asked for while the overview was still opening.
        @State private var closeRequested = false
        @State private var overviewOpacity: CGFloat = 0
        /// The zoom's picture: its frame in global coordinates, corner radius and opacity.
        @State private var showsHero = false
        @State private var heroTab: UUID?
        /// The hero tab's values as the zoom started: the layer draws these, so it does not read
        /// `browser.tabs` (any tab's change, such as a background tab loading for its picture,
        /// would re-run it in the middle of the zoom).
        @State private var heroTabValue: BrowserTab?
        @State private var heroImage: PlatformImage?
        /// The tab `heroImage` shows (a sharper picture exists only for the tab shown on opening).
        @State private var heroImageTab: UUID?
        @State private var heroRect: CGRect = .zero
        @State private var heroRadius: CGFloat = 0
        @State private var heroOpacity: CGFloat = 1
        /// Where the page was when the overview opened (the zoom's far end).
        @State private var pageFrame: CGRect?
        /// The screen as the zoom layer sees it (it ignores the safe areas).
        @State private var screen: CGRect = .zero
        @State private var frames = OverviewCardFrames()

        private static let radiusOnCard: CGFloat = 10
        /// How long a missing card place or snapshot is waited for before the overview just fades.
        private static let maxWaitSteps = 12
        private static let waitStep: Duration = .milliseconds(25)

        /// Receives the page snapshot of the opening zoom.
        @MainActor
        private final class SnapshotBox {
            var image: PlatformImage?
            var done = false
        }

        var body: some View {
            ZStack {
                if isPresented || phase != .hidden {
                    TabOverview(
                        browser: browser, frames: frames, hiddenTab: showsHero ? heroTab : nil,
                        dismiss: { isPresented = false }
                    )
                    .opacity(overviewOpacity)
                    .allowsHitTesting(phase == .shown)
                    .accessibilityAddTraits(.isModal)
                }
            }
            .overlay { heroLayer }
            .onChange(of: isPresented) {
                if isPresented { open() } else { close() }
            }
        }

        /// The zoom's picture over everything, in screen coordinates.
        private var heroLayer: some View {
            ZStack(alignment: .topLeading) {
                Color.clear
                if showsHero, let id = heroTab, let tab = heroTabValue, tab.id == id {
                    TabPicture(tab: tab, browser: browser, image: heroImageTab == id ? heroImage : nil)
                        .frame(width: max(heroRect.width, 1), height: max(heroRect.height, 1), alignment: .top)
                        .clipShape(RoundedRectangle(cornerRadius: heroRadius, style: .continuous))
                        .opacity(heroOpacity)
                        .offset(x: heroRect.minX - screen.minX, y: heroRect.minY - screen.minY)
                }
            }
            .ignoresSafeArea()
            .onGeometryChange(for: CGRect.self) { $0.frame(in: .global) } action: { screen = $0 }
            .allowsHitTesting(false)
            .accessibilityHidden(true)
        }

        /// The zoom's size and place: critically damped (no bounce), or the hero would grow past
        /// the page's size and settle back.
        private var zoomAnimation: Animation { .smooth(duration: AxionMotion.overview.spec.duration + 0.06) }
        private var fadeAnimation: Animation { AxionMotion.overview.animation(reduceMotion: reduceMotion) }

        /// Sets values without animating them.
        private func instantly(_ change: () -> Void) {
            var transaction = Transaction()
            transaction.disablesAnimations = true
            withTransaction(transaction, change)
        }

        /// Where the page is (or was): its view in the window, else where it was when opening, else
        /// the whole screen (the start page has no view).
        /// The page's visible frame: the one measured when the overview opened (it is the same
        /// area for every tab of the window, and stays exact while another tab's view is still
        /// being attached), else the shown page view's, always inside the screen.
        private func currentPageFrame() -> CGRect {
            let measured = pageFrame ?? browser.pageFrameInWindow() ?? screen
            let inside = measured.intersection(screen)
            return inside.isNull || inside.width < 1 || inside.height < 1 ? screen : inside
        }

        /// The zoom has something to draw for the tab (the start page is live; a page needs a
        /// picture): never an empty rectangle, else the overview just fades.
        private func hasPicture(_ id: UUID) -> Bool {
            guard let tab = browser.tabs.first(where: { $0.id == id }) else { return false }
            return tab.isStartPage || heroImage != nil || browser.thumbnail(of: id) != nil
        }

        // MARK: Opening

        private func open() {
            guard phase == .hidden, let id = browser.selectedTabID else { return }
            phase = .opening
            closeRequested = false
            overviewOpacity = 0
            heroTab = id
            heroTabValue = browser.selectedTab
            heroImage = nil
            heroImageTab = id
            heroOpacity = 1
            showsHero = false
            let from = browser.pageFrameInWindow() ?? screen
            pageFrame = from
            Task { @MainActor in
                let box = SnapshotBox()
                if reduceMotion {
                    box.done = true
                } else {
                    browser.captureHero(width: from.width) { image in
                        box.image = image
                        box.done = true
                    }
                }
                // The card's place is known once the overview has laid out and scrolled to it.
                var steps = 0
                while (!box.done || frames.pictures[id] == nil) && steps < Self.maxWaitSteps {
                    try? await Task.sleep(for: Self.waitStep)
                    steps += 1
                }
                if frames.pictures[id] != nil { try? await Task.sleep(for: Self.waitStep * 2) }
                heroImage = box.image
                guard let target = frames.pictures[id], !reduceMotion, phase == .opening, hasPicture(id)
                else {
                    fadeIn()
                    return
                }
                instantly {
                    heroRect = from
                    heroRadius = 0
                    showsHero = true
                }
                try? await Task.sleep(for: .milliseconds(16))
                withAnimation(zoomAnimation, completionCriteria: .logicallyComplete) {
                    heroRect = target
                    heroRadius = Self.radiusOnCard
                    overviewOpacity = 1
                } completion: {
                    showsHero = false
                    opened()
                }
            }
        }

        private func fadeIn() {
            withAnimation(fadeAnimation, completionCriteria: .logicallyComplete) {
                overviewOpacity = 1
            } completion: {
                opened()
            }
        }

        private func opened() {
            phase = .shown
            onScreen(true)
            if closeRequested || !isPresented { close() }
        }

        // MARK: Closing

        private func close() {
            guard phase == .shown else {
                if phase == .opening { closeRequested = true }
                return
            }
            phase = .closing
            guard let id = browser.selectedTabID else {
                fadeOut()
                return
            }
            let to = currentPageFrame()
            guard let from = frames.pictures[id], !reduceMotion, hasPicture(id) else {
                fadeOut()
                return
            }
            heroTab = id
            heroTabValue = browser.tabs.first { $0.id == id }
            if heroImageTab != id { heroImage = nil }
            instantly {
                heroRect = from
                heroRadius = Self.radiusOnCard
                heroOpacity = 1
                showsHero = true
            }
            Task { @MainActor in
                try? await Task.sleep(for: .milliseconds(16))
                withAnimation(zoomAnimation, completionCriteria: .logicallyComplete) {
                    heroRect = to
                    heroRadius = 0
                    overviewOpacity = 0
                } completion: {
                    // The zoom has landed on the page: its picture gives way to the live page.
                    withAnimation(.easeOut(duration: AxionMotion.reducedFade), completionCriteria: .logicallyComplete) {
                        heroOpacity = 0
                    } completion: {
                        closed()
                    }
                }
            }
        }

        private func fadeOut() {
            withAnimation(fadeAnimation, completionCriteria: .logicallyComplete) {
                overviewOpacity = 0
            } completion: {
                closed()
            }
        }

        private func closed() {
            instantly {
                showsHero = false
                heroOpacity = 1
                heroImage = nil
                heroImageTab = nil
                heroTab = nil
                heroTabValue = nil
            }
            phase = .hidden
            onScreen(false)
            // Opened again while it was closing.
            if isPresented { open() }
        }
    }
#endif
