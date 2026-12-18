#if os(iOS)
    import AxionKit
    import AxionUI
    import SwiftUI
    import UIKit

    /// Safari's iPhone layout on iOS 26: the page fills the screen above a bottom bar in Liquid
    /// Glass, a `safeAreaBar` so the page lays out above it (and above the keyboard; the start
    /// page scrolls under it with the soft scroll edge effect). The bar has two styles
    /// (`layout.phone_bar_style`, applied live):
    ///  - compact: one row with Back, the Smart Search field, the tab overview and More;
    ///  - large: the Smart Search field in a capsule of its own, and below it a row with Back,
    ///    Forward, Share, Bookmarks, the tab overview and More.
    /// Tapping the field (`AddressField`) lists recent searches, visited sites and the core's
    /// hits above the keyboard (`SuggestionsPanel`); while it is edited the buttons give way to
    /// Cancel. The field has the microphone for voice search.
    ///
    /// Scrolling a page down minimizes the bar to a small glass capsule with the site's name
    /// (`BrowserModel.barsMinimized`); scrolling up, the top of the page or a tap brings it back.
    /// The desktop sidebar's content is here too: the tab sets (normal, Private, Tab Groups) in
    /// the tab overview, Quick Access and Settings in the More menu, each opening the same sheet
    /// as the sidebar's row.
    struct PhoneBrowserView: View {
        @Bindable var browser: BrowserModel
        @Binding var sheet: MobileSheet?
        @Binding var showsOverview: Bool
        let zoom: Namespace.ID
        @Environment(\.localizer) private var t
        @Environment(\.accessibilityReduceMotion) private var reduceMotion
        /// The page sliding in after a bar swipe: starts at +-1 (the side it comes from), settles
        /// at 0. Reduce Motion only fades.
        @State private var switchPhase: CGFloat = 0

        // Written out: a private `@State` would make the memberwise initializer private.
        init(browser: BrowserModel, sheet: Binding<MobileSheet?>, showsOverview: Binding<Bool>, zoom: Namespace.ID) {
            self.browser = browser
            _sheet = sheet
            _showsOverview = showsOverview
            self.zoom = zoom
        }

        private var style: PhoneBarStyle { browser.addressBar.phoneBarStyle }

        var body: some View {
            NavigationStack {
                BrowserPageView(model: browser)
                    .offset(x: reduceMotion ? 0 : switchPhase * 60)
                    .opacity(1 - abs(switchPhase) * 0.5)
                    .matchedTransitionSource(id: TabOverview.zoomSource, in: zoom)
                    .overlay {
                        // The list above the keyboard (the bar is a safe-area bar, so the
                        // overlay ends where the bar and the keyboard start).
                        if browser.showsSuggestions {
                            SuggestionsPanel(model: browser, style: .fullScreen)
                                .axionPopoverTransition()
                        }
                    }
                    .axionAnimation(.popover, value: browser.showsSuggestions)
                    .overlay(alignment: .top) {
                        if let message = browser.errorMessage {
                            ErrorBanner(message: message) { browser.errorMessage = nil }
                                .padding(12)
                        }
                    }
                    .toolbarVisibility(.hidden, for: .navigationBar)
                    .safeAreaBar(edge: .bottom, spacing: 0) {
                        if minimized { minimizedBar } else { bottomBar }
                    }
                    .onChange(of: browser.isEditingAddress) {
                        if browser.isEditingAddress { browser.barsMinimized = false }
                    }
                    .axionAnimation(.addressFocus, value: minimized)
                    .axionAnimation(.addressFocus, value: browser.isEditingAddress)
                    .axionAnimation(.addressFocus, value: style)
                    .onChange(of: browser.selectedTabID) {
                        // A new or otherwise chosen tab (a bar swipe has set its own phase).
                        if switchPhase == 0 { settle(from: 0.5) }
                    }
                    .background {
                        BarSwipeCatcher(
                            enabled: !browser.isEditingAddress && sheet == nil && !showsOverview,
                            stripHeight: style == .large ? 132 : 76
                        ) { swipe in
                            switchTab(swipe)
                        }
                    }
            }
        }

        /// Safari's bar swipe: the neighbour tab slides in from the swipe's far side.
        private func switchTab(_ swipe: BarSwipe) {
            browser.endEditing()
            guard browser.selectNeighbourTab(step: swipe.step) else { return }
            settle(from: CGFloat(swipe.step))
        }

        /// The page starts displaced and faded (`phase` of +-1, or 0.5 for a new tab) and
        /// springs into place.
        private func settle(from phase: CGFloat) {
            var instant = Transaction()
            instant.disablesAnimations = true
            withTransaction(instant) { switchPhase = phase }
            Task { @MainActor in
                withAnimation(AxionMotion.selection.animation(reduceMotion: reduceMotion)) { switchPhase = 0 }
            }
        }

        private var minimized: Bool {
            browser.barsMinimized && !browser.isEditingAddress
        }

        /// The host without `www.` (empty on the start page, so the field shows its prompt).
        private var displayAddress: String {
            AddressInput.displayHost(of: browser.selectedTab?.page.url)
        }

        // MARK: The bottom bar

        private var bottomBar: some View {
            let editing = browser.isEditingAddress
            return GlassEffectContainer(spacing: 10) {
                switch style {
                case .compact: compactRow(editing: editing)
                case .large: largeRows(editing: editing)
                }
            }
            .padding(.horizontal, 12)
            .padding(.bottom, 4)
        }

        /// The Smart Search field: the site's name until it is tapped, then the whole address.
        private var field: some View {
            AddressField(
                model: browser, height: 44, style: .glass, showsReload: true, fillsWidth: true,
                collapsesToHost: true)
        }

        /// One row: Back, the field, the tab overview and More; Cancel instead while editing.
        private func compactRow(editing: Bool) -> some View {
            HStack(spacing: 10) {
                if !editing { backButton(circled: true) }
                field
                if editing {
                    cancelButton
                } else {
                    tabsButton(circled: true)
                    moreButton(circled: true)
                }
            }
        }

        /// The field on top; below it the row of buttons (hidden while editing, with Cancel at
        /// the field's end instead).
        private func largeRows(editing: Bool) -> some View {
            VStack(spacing: 8) {
                HStack(spacing: 10) {
                    field
                    if editing { cancelButton }
                }
                if !editing {
                    HStack(spacing: 0) {
                        backButton(circled: false).frame(maxWidth: .infinity)
                        forwardButton.frame(maxWidth: .infinity)
                        shareButton.frame(maxWidth: .infinity)
                        bookmarksButton.frame(maxWidth: .infinity)
                        tabsButton(circled: false).frame(maxWidth: .infinity)
                        moreButton(circled: false).frame(maxWidth: .infinity)
                    }
                    .padding(.horizontal, 6)
                    .glassEffect(.regular, in: .capsule)
                    .transition(.opacity)
                }
            }
        }

        /// A bar icon; `circled` puts it on a glass circle (the compact bar).
        @ViewBuilder
        private func barItem<Content: View>(circled: Bool, @ViewBuilder _ content: () -> Content) -> some View {
            if circled {
                content()
                    .tint(.primary)
                    .foregroundStyle(.primary)
                    .glassEffect(.regular.interactive(), in: .circle)
            } else {
                content()
                    .tint(.primary)
                    .foregroundStyle(.primary)
            }
        }

        /// A 44 pt square icon.
        private func icon(_ title: String, _ systemImage: String) -> some View {
            Label(title, systemImage: systemImage)
                .labelStyle(.iconOnly)
                .font(.title3)
                .frame(width: 44, height: 44)
                .contentShape(.rect)
        }

        private func backButton(circled: Bool) -> some View {
            barItem(circled: circled) {
                Button {
                    browser.goBack()
                } label: {
                    icon(t("Back"), "chevron.backward")
                }
                .buttonStyle(.plain)
                .disabled(!browser.canGoBack)
            }
        }

        private var forwardButton: some View {
            barItem(circled: false) {
                Button {
                    browser.goForward()
                } label: {
                    icon(t("Forward"), "chevron.forward")
                }
                .buttonStyle(.plain)
                .disabled(!browser.canGoForward)
            }
        }

        @ViewBuilder
        private var shareButton: some View {
            if let url = browser.selectedTab?.page.url {
                barItem(circled: false) {
                    ShareLink(item: url) {
                        icon(t("Share"), "square.and.arrow.up")
                    }
                    .buttonStyle(.plain)
                }
            } else {
                barItem(circled: false) {
                    Button {
                    } label: {
                        icon(t("Share"), "square.and.arrow.up")
                    }
                    .buttonStyle(.plain)
                    .disabled(true)
                }
            }
        }

        private var bookmarksButton: some View {
            barItem(circled: false) {
                Button {
                    browser.endEditing()
                    sheet = .quickAccess(.bookmarks)
                } label: {
                    icon(t("Bookmarks"), "book")
                }
                .buttonStyle(.plain)
            }
        }

        /// A tap shows the overview; a long press offers new tabs (as in Safari).
        private func tabsButton(circled: Bool) -> some View {
            barItem(circled: circled) {
                Menu {
                    Button {
                        browser.newTab()
                    } label: {
                        Label(t("New Tab"), systemImage: "plus.square.on.square")
                    }
                    Button {
                        browser.newPrivateTab()
                    } label: {
                        Label(t("New Private Tab"), systemImage: "hand.raised")
                    }
                    Divider()
                    Button(role: .destructive) {
                        browser.closeSelectedTab()
                    } label: {
                        Label(t("Close Tab"), systemImage: "xmark")
                    }
                } label: {
                    icon(t("Show All Tabs"), "square.on.square")
                } primaryAction: {
                    browser.endEditing()
                    // The shown page is pictured as it is now, for its card.
                    browser.prepareOverview()
                    showsOverview = true
                }
            }
        }

        /// A sheet, not a pop-up menu: every entry is visible, Settings first.
        private func moreButton(circled: Bool) -> some View {
            barItem(circled: circled) {
                Button {
                    sheet = .more
                } label: {
                    icon(t("More"), "ellipsis")
                }
                .buttonStyle(.plain)
            }
        }

        private var cancelButton: some View {
            Button {
                browser.endEditing()
            } label: {
                Text(t("Cancel"))
                    .padding(.horizontal, 14)
                    .frame(height: 44)
                    .contentShape(.capsule)
            }
            .buttonStyle(.plain)
            .foregroundStyle(.primary)
            .glassEffect(.regular.interactive(), in: .capsule)
        }

        /// The minimized bar: the site's name in a small glass capsule; a tap brings the bar back.
        private var minimizedBar: some View {
            Button {
                browser.barsMinimized = false
            } label: {
                HStack(spacing: 4) {
                    if browser.selectedTab?.page.url?.scheme == "https" {
                        Image(systemName: "lock.fill").imageScale(.small)
                    }
                    Text(displayAddress.isEmpty ? t("Start Page") : displayAddress)
                        .font(.footnote.weight(.medium))
                        .lineLimit(1)
                }
                .padding(.horizontal, 14)
                .frame(height: 30)
                .contentShape(.capsule)
            }
            .buttonStyle(.plain)
            .glassEffect(.regular.interactive(), in: .capsule)
            .frame(maxWidth: .infinity)
            .padding(.bottom, 4)
            .accessibilityHint(t("Shows the toolbar"))
            .transition(reduceMotion ? .opacity : .move(edge: .bottom).combined(with: .opacity))
        }
    }

    /// Horizontal swipes on the bottom bar's strip switch tabs. The toolbar belongs to UIKit, so a
    /// pan recognizer on the window watches for drags that start in the bar's strip (not at the
    /// screen edges, which stay with the system's back/forward gestures) and does not take the
    /// touches from the bar's buttons.
    private struct BarSwipeCatcher: UIViewRepresentable {
        let enabled: Bool
        /// The height of the strip above the window's bottom edge that counts as the bar (the
        /// large bar is taller).
        let stripHeight: CGFloat
        let onSwipe: (BarSwipe) -> Void

        func makeCoordinator() -> Coordinator { Coordinator() }

        func makeUIView(context: Context) -> CatcherView {
            let view = CatcherView()
            view.isUserInteractionEnabled = false
            view.coordinator = context.coordinator
            return view
        }

        func updateUIView(_ view: CatcherView, context: Context) {
            context.coordinator.enabled = enabled
            context.coordinator.stripHeight = stripHeight
            context.coordinator.onSwipe = onSwipe
        }

        static func dismantleUIView(_ view: CatcherView, coordinator: Coordinator) {
            coordinator.detach()
        }

        final class CatcherView: UIView {
            weak var coordinator: Coordinator?
            override func didMoveToWindow() {
                super.didMoveToWindow()
                coordinator?.attach(to: window)
            }
        }

        @MainActor
        final class Coordinator: NSObject, UIGestureRecognizerDelegate {
            var enabled = true
            var onSwipe: (BarSwipe) -> Void = { _ in }
            private weak var window: UIWindow?
            private lazy var pan: UIPanGestureRecognizer = {
                let pan = UIPanGestureRecognizer(target: self, action: #selector(panned(_:)))
                pan.cancelsTouchesInView = false
                pan.delaysTouchesBegan = false
                pan.delaysTouchesEnded = false
                pan.delegate = self
                return pan
            }()

            /// The strip above the window's bottom edge that counts as the bar.
            var stripHeight: CGFloat = 76
            /// Drags starting this close to a side edge belong to the system's edge swipes.
            private let edgeInset: CGFloat = 28

            func attach(to window: UIWindow?) {
                guard window !== self.window else { return }
                detach()
                self.window = window
                window?.addGestureRecognizer(pan)
            }

            func detach() {
                window?.removeGestureRecognizer(pan)
                window = nil
            }

            func gestureRecognizerShouldBegin(_ recognizer: UIGestureRecognizer) -> Bool {
                guard enabled, let window else { return false }
                let point = recognizer.location(in: window)
                let top = window.bounds.height - window.safeAreaInsets.bottom - stripHeight
                guard point.y >= top, point.x > edgeInset, point.x < window.bounds.width - edgeInset
                else { return false }
                let velocity = pan.velocity(in: window)
                return abs(velocity.x) > abs(velocity.y)
            }

            func gestureRecognizer(
                _ recognizer: UIGestureRecognizer,
                shouldRecognizeSimultaneouslyWith other: UIGestureRecognizer
            ) -> Bool {
                true
            }

            @objc private func panned(_ recognizer: UIPanGestureRecognizer) {
                guard recognizer.state == .ended, let window else { return }
                let translation = recognizer.translation(in: window)
                let velocity = recognizer.velocity(in: window)
                if let swipe = BarSwipe.decide(
                    translation: CGSize(width: translation.x, height: translation.y), velocityX: velocity.x)
                {
                    onSwipe(swipe)
                }
            }
        }
    }
#endif
