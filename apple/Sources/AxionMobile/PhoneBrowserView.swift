#if os(iOS)
    import AxionKit
    import AxionUI
    import SwiftUI
    import UIKit

    /// Safari's iPhone layout on iOS 26, built from the system's own adaptive components: the page
    /// fills the screen above a bottom toolbar (Back, the system search field as the Smart Search
    /// field, the tab overview and a More menu). The toolbar is a real `.bottomBar`, so the page
    /// lays out above it (a web page never sits under it; the start page scrolls under it with
    /// the system's scroll edge effect).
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
        @State private var searching = false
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

        var body: some View {
            // Read here, so the body (not only the search field's lazy binding) depends on the
            // page address and the field updates when a page navigates.
            let shownAddress = AddressInput.displayHost(of: browser.selectedTab?.page.url)
            let typedAddress = browser.addressText
            NavigationStack {
                BrowserPageView(model: browser)
                    .offset(x: reduceMotion ? 0 : switchPhase * 60)
                    .opacity(1 - abs(switchPhase) * 0.5)
                    .matchedTransitionSource(id: TabOverview.zoomSource, in: zoom)
                    .overlay(alignment: .top) {
                        if let message = browser.errorMessage {
                            ErrorBanner(message: message) { browser.errorMessage = nil }
                                .padding(12)
                        }
                    }
                    .toolbarVisibility(.hidden, for: .navigationBar)
                    .toolbarVisibility(minimized ? .hidden : .automatic, for: .bottomBar)
                    .toolbar { bottomBar }
                    .safeAreaBar(edge: .bottom, spacing: 0) {
                        if minimized { minimizedBar }
                    }
                    .searchable(
                        text: addressBinding(shown: shownAddress, typed: typedAddress), isPresented: $searching,
                        prompt: Text(t("Search or enter website name"))
                    )
                    .searchSuggestions { suggestions }
                    .onSubmit(of: .search) {
                        browser.submitAddress()
                        searching = false
                    }
                    .onChange(of: searching) {
                        if searching {
                            browser.isEditingAddress = true
                            browser.barsMinimized = false
                            browser.syncAddress()
                        } else {
                            browser.endEditing()
                        }
                    }
                    .onChange(of: browser.addressText) {
                        if searching { browser.addressEdited() }
                    }
                    .onChange(of: browser.isEditingAddress) {
                        // A suggestion or a bookmark opened a page.
                        if !browser.isEditingAddress && searching { searching = false }
                    }
                    .onChange(of: browser.addressFocusRequest) {
                        searching = true
                    }
                    .axionAnimation(.addressFocus, value: minimized)
                    .onChange(of: browser.selectedTabID) {
                        // A new or otherwise chosen tab (a bar swipe has set its own phase).
                        if switchPhase == 0 { settle(from: 0.5) }
                    }
                    .background {
                        BarSwipeCatcher(enabled: !searching && sheet == nil && !showsOverview) { swipe in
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
            browser.barsMinimized && !searching
        }

        /// The search field shows the site's name until it is tapped, then the whole address.
        /// `shown` and `typed` are read in `body`, so a navigation re-renders the field.
        private func addressBinding(shown: String, typed: String) -> Binding<String> {
            Binding(
                get: { searching ? typed : shown },
                set: { browser.addressText = $0 })
        }

        /// The host without `www.` (empty on the start page, so the field shows its prompt).
        private var displayAddress: String {
            AddressInput.displayHost(of: browser.selectedTab?.page.url)
        }

        @ToolbarContentBuilder
        private var bottomBar: some ToolbarContent {
            ToolbarItem(placement: .bottomBar) {
                Button {
                    browser.goBack()
                } label: {
                    Label(t("Back"), systemImage: "chevron.backward")
                }
                .disabled(!browser.canGoBack)
            }
            ToolbarSpacer(.fixed, placement: .bottomBar)
            DefaultToolbarItem(kind: .search, placement: .bottomBar)
            ToolbarSpacer(.fixed, placement: .bottomBar)
            ToolbarItemGroup(placement: .bottomBar) {
                // A tap shows the overview; a long press offers new tabs (as in Safari).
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
                    Label(t("Show All Tabs"), systemImage: "square.on.square")
                } primaryAction: {
                    browser.endEditing()
                    // The shown page is pictured as it is now, for its card.
                    browser.prepareOverview()
                    showsOverview = true
                }
                // A sheet, not a pop-up menu: every entry is visible, Settings first.
                Button {
                    sheet = .more
                } label: {
                    Label(t("More"), systemImage: "ellipsis")
                }
            }
        }

        /// The search hits of the core's "search everything" while typing.
        @ViewBuilder
        private var suggestions: some View {
            ForEach(browser.suggestions) { hit in
                Button {
                    browser.open(hit)
                    searching = false
                } label: {
                    Label {
                        VStack(alignment: .leading, spacing: 1) {
                            Text(hit.displayTitle).lineLimit(1)
                            Text(hit.url)
                                .font(.caption)
                                .foregroundStyle(.secondary)
                                .lineLimit(1)
                                .truncationMode(.middle)
                        }
                    } icon: {
                        FaviconView(address: hit.url, size: 20)
                    }
                }
            }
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
            private let stripHeight: CGFloat = 76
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
