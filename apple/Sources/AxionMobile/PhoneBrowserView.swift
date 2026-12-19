#if os(iOS)
    import AxionKit
    import AxionUI
    import SwiftUI
    import UIKit

    /// Safari's iPhone layout on iOS 26: a bottom bar in Liquid Glass sits on a surface that
    /// continues the page's colour at its bottom edge (`BrowserModel.bottomEdgeColors`), so it
    /// looks as if the page simply extended to the screen's bottom. The page itself ends above
    /// the surface. On the start page the surface is clear: the wallpaper continues behind the
    /// bar. The bar has two styles
    /// (`layout.phone_bar_style`, applied live):
    ///  - compact: one row with Back, the Smart Search field and one glass bubble with More and
    ///    the tab overview;
    ///  - large: the Smart Search field in a capsule of its own, and below it three bubbles:
    ///    Back and Forward, Share and Bookmarks, More and the tab overview (on the right).
    /// Tapping the field (`AddressField`) lists recent searches, visited sites and the core's
    /// hits above the keyboard (`SuggestionsPanel`); while it is edited the buttons give way (a tap on
    /// the list ends the editing). The field has the microphone for voice search.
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
        @Environment(\.localizer) private var t
        @Environment(\.accessibilityReduceMotion) private var reduceMotion
        /// The page sliding in after a bar swipe: starts at +-1 (the side it comes from), settles
        /// at 0. Reduce Motion only fades.
        @State private var switchPhase: CGFloat = 0
        /// The glass of the bar's bubbles morphs inside one container (see `bottomBar`).
        @Namespace private var barGlass
        /// The minimized capsule's width, for the swipe catcher.
        @State private var minimizedWidth: CGFloat = 120
        private static let fieldGlass = "field"

        // Written out: a private `@State` would make the memberwise initializer private.
        init(browser: BrowserModel, sheet: Binding<MobileSheet?>, showsOverview: Binding<Bool>) {
            self.browser = browser
            _sheet = sheet
            _showsOverview = showsOverview
        }

        private var style: PhoneBarStyle { browser.addressBar.phoneBarStyle }

        // The bar's drawn sizes: a 44 pt control, the gap between rows, the margin under the bar.
        private let controlHeight: CGFloat = 44
        private let rowSpacing: CGFloat = 8
        private let bottomMargin: CGFloat = 4

        /// The minimized capsule's height.
        private let minimizedHeight: CGFloat = 32

        /// How tall the bar and its surface are (above the safe area): the start page keeps its
        /// controls clear of it. It does not change when the bar minimizes, so the start page
        /// never moves while the bar shrinks and grows.
        private var barClearance: CGFloat {
            let rows: CGFloat = style == .large ? 2 : 1
            return rows * controlHeight + (rows - 1) * rowSpacing + bottomMargin + rowSpacing
        }

        /// The surface's height around the minimized capsule.
        private var minimizedClearance: CGFloat { minimizedHeight + bottomMargin + rowSpacing }

        /// Where web pages end above the bottom: the surface's height while it is shown (it
        /// shrinks with the minimized bar, and the page grows).
        private var pageInset: CGFloat { minimized ? minimizedClearance : barClearance }

        /// The surface's height: the field's row alone while editing.
        private var surfaceHeight: CGFloat { browser.isEditingAddress ? editingClearance : pageInset }

        /// While editing, the bar is the field alone in one row, in both styles.
        private var editingClearance: CGFloat { controlHeight + bottomMargin + rowSpacing }

        var body: some View {
            NavigationStack {
                ZStack(alignment: .bottom) {
                    topSurface
                    BrowserPageView(model: browser, bottomBarHeight: barClearance, pageBottomInset: pageInset)
                        // Whatever the page layers want, the stack (and the bar in it) stays screen-wide.
                        .frame(maxWidth: .infinity)
                        // The page's area grows and shrinks with the bar, on its spring.
                        .axionAnimation(.swap, value: pageInset)
                        // The tab overview's zoom starts from (and ends on) this area.
                        .reportsOverviewPage()
                        .offset(x: reduceMotion ? 0 : switchPhase * 60)
                        .opacity(1 - abs(switchPhase) * 0.5)
                    // The list covers the whole screen (behind the keyboard too) and ends above
                    // the field's bar.
                    // It is there at once (no transition) the moment the field is focused, and
                    // stays for as long as it is edited, even with nothing to list. A tap on its
                    // background (the rows take their own taps) ends the editing.
                    if browser.showsSuggestionsSurface {
                        SuggestionsPanel(model: browser, style: .fullScreen, bottomClearance: editingClearance)
                            .contentShape(.rect)
                            .onTapGesture { browser.endEditing() }
                            .transaction { $0.animation = nil }
                    }
                    bottomSurface
                    bottomBar
                }
                // The keyboard went away (dismissed, a screenshot) while the field was edited:
                // the editing ends with it, so the bar is at the bottom again.
                .onReceive(NotificationCenter.default.publisher(for: UIResponder.keyboardDidHideNotification)) { _ in
                    if browser.isEditingAddress { browser.endEditing() }
                }
                .overlay(alignment: .top) {
                    if let message = browser.errorMessage {
                        ErrorBanner(message: message) { browser.errorMessage = nil }
                            .padding(12)
                    } else {
                        PopupNotice(model: browser)
                    }
                }
                .toolbarVisibility(.hidden, for: .navigationBar)
                // Time and battery stay readable on the top strip's colour.
                .background {
                    StatusBarStyleHook(content: PhoneSurface.statusBarContent(for: browser.phoneTopFill))
                }
                .onChange(of: browser.isEditingAddress) {
                    if browser.isEditingAddress { browser.expandBars() }
                }
                .onChange(of: browser.selectedTabID) {
                    // A new or otherwise chosen tab (a bar swipe has set its own phase).
                    if switchPhase == 0 { settle(from: 0.5) }
                }
                .background {
                    // WebKit's own edge swipe has nothing to go back to on the first page of a
                    // tab that began on the start page: this one returns to the start page.
                    EdgeBackCatcher(
                        enabled: browser.canSwipeBackToHome && !browser.isEditingAddress && sheet == nil
                            && !showsOverview
                    ) { event in
                        handleEdgeBack(event)
                    }
                }
                .background {
                    BarSwipeCatcher(
                        enabled: !browser.isEditingAddress && sheet == nil && !showsOverview,
                        stripHeight: minimized ? 48 : (style == .large ? 132 : 76),
                        // The small capsule is the only part of the bar that swipes.
                        centerWidth: minimized ? minimizedWidth + 32 : nil
                    ) { swipe in
                        switchTab(swipe)
                    }
                }
            }
        }

        /// The page follows the finger; letting go far or fast enough shows the start page (the
        /// page view finishes the slide from where the finger left it), else the page springs back.
        private func handleEdgeBack(_ event: EdgeBackEvent) {
            switch event {
            case .changed(let translation):
                browser.homeSwipeOffset = max(0, translation)
            case .ended(let translation, let velocity, let width):
                if HomeSwipe.commits(translation: translation, velocityX: velocity, width: width) {
                    browser.goHome(animated: true)
                }
                if browser.selectedTab?.showsHome != true { cancelEdgeBack() }
            case .cancelled:
                cancelEdgeBack()
            }
        }

        private func cancelEdgeBack() {
            withAnimation(AxionMotion.selection.animation(reduceMotion: reduceMotion)) {
                browser.homeSwipeOffset = 0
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

        // MARK: The surface

        /// The surface's colour: the page's bottom edge colour, the system background until it
        /// is known, nothing on the start page.
        private var surfaceColor: Color {
            switch browser.phoneSurfaceFill {
            case .clear: Color.clear
            case .system: Color(uiColor: .systemBackground)
            case .color(let rgb):
                Color(red: Double(rgb.red) / 255, green: Double(rgb.green) / 255, blue: Double(rgb.blue) / 255)
            }
        }

        /// The strip behind the status bar: the page's top edge colour (the web view itself starts
        /// below the status bar), nothing on the start page. Fades like the bottom surface.
        private var topSurface: some View {
            let fill = browser.phoneTopFill
            let color: Color
            switch fill {
            case .clear: color = Color.clear
            case .system: color = Color(uiColor: .systemBackground)
            case .color(let rgb):
                color = Color(red: Double(rgb.red) / 255, green: Double(rgb.green) / 255, blue: Double(rgb.blue) / 255)
            }
            return Color.clear
                .frame(height: 1)
                .background {
                    Rectangle()
                        .fill(color)
                        .ignoresSafeArea(.container, edges: .top)
                        .animation(
                            reduceMotion ? nil : .easeInOut(duration: browser.addressBar.barScroll.surfaceFade),
                            value: fill)
                }
                .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .top)
                .allowsHitTesting(false)
        }

        /// Behind the bar, down to the screen's bottom (under the home indicator). A new colour
        /// cross-fades (`layout.phone_surface_fade`); the height follows the bar's spring.
        private var bottomSurface: some View {
            let fill = browser.phoneSurfaceFill
            return Color.clear
                .frame(height: surfaceHeight)
                .background {
                    Rectangle()
                        .fill(surfaceColor)
                        .ignoresSafeArea(.container, edges: .bottom)
                        .animation(
                            reduceMotion ? nil : .easeInOut(duration: browser.addressBar.barScroll.surfaceFade),
                            value: fill)
                }
                .axionAnimation(.swap, value: surfaceHeight)
                .allowsHitTesting(false)
        }

        // MARK: The bottom bar

        /// The bar floats over the page: glass bubbles in one `GlassEffectContainer`, no plate
        /// behind them. Every bubble has a glass id, so scrolling (the bar shrinks to the site's
        /// capsule and back), focusing the field and switching the bar style morph as one piece.
        private var bottomBar: some View {
            let editing = browser.isEditingAddress
            return GlassEffectContainer(spacing: 10) {
                if minimized {
                    minimizedBar
                } else {
                    switch style {
                    case .compact: compactRow(editing: editing)
                    case .large: largeRows(editing: editing)
                    }
                }
            }
            .padding(.horizontal, 12)
            .padding(.bottom, bottomMargin)
            .axionAnimation(.swap, value: minimized)
            .axionAnimation(.addressFocus, value: editing)
            .axionAnimation(.addressFocus, value: style)
        }

        /// The Smart Search field: the site's name until it is tapped, then the whole address.
        private var field: some View {
            AddressField(
                model: browser, height: controlHeight, style: .glass, showsReload: true, fillsWidth: true,
                collapsesToHost: true, glassID: Self.fieldGlass, glassNamespace: barGlass,
                openSettings: { sheet = .settings })
        }

        /// Back, the field, then one bubble with More (left) and the tab overview (right);
        /// only the field while editing.
        private func compactRow(editing: Bool) -> some View {
            HStack(spacing: 10) {
                if !editing {
                    bubble("back") { backButton }
                }
                field
                if !editing {
                    bubble("more-tabs") {
                        HStack(spacing: 0) {
                            moreButton
                            tabsButton
                        }
                    }
                }
            }
        }

        /// The field on top; below it three bubbles: Back and
        /// Forward, Share and Bookmarks, More and the tab overview (on the right). Hidden while editing.
        private func largeRows(editing: Bool) -> some View {
            VStack(spacing: rowSpacing) {
                field
                if !editing {
                    HStack(spacing: 10) {
                        bubble("back-forward") {
                            HStack(spacing: 0) {
                                backButton.frame(maxWidth: .infinity)
                                forwardButton.frame(maxWidth: .infinity)
                            }
                        }
                        bubble("share-bookmarks") {
                            HStack(spacing: 0) {
                                shareButton.frame(maxWidth: .infinity)
                                bookmarksButton.frame(maxWidth: .infinity)
                            }
                        }
                        bubble("more-tabs") {
                            HStack(spacing: 0) {
                                moreButton.frame(maxWidth: .infinity)
                                tabsButton.frame(maxWidth: .infinity)
                            }
                        }
                    }
                }
            }
        }

        /// The bubbles' glass: interactive, black for a private tab.
        private var barGlassStyle: Glass {
            PrivateGlass.glass(isPrivate: browser.showsPrivateChrome, interactive: true)
        }

        /// A glass capsule around bar icons, with an id so it morphs when it comes and goes.
        private func bubble<Content: View>(_ id: String, @ViewBuilder _ content: () -> Content) -> some View {
            content()
                .tint(.primary)
                .foregroundStyle(.primary)
                .glassEffect(barGlassStyle, in: .capsule)
                .glassEffectID(id, in: barGlass)
                .privateBarAppearance(browser.showsPrivateChrome)
        }

        /// A square icon of the control's height.
        private func icon(_ title: String, _ systemImage: String) -> some View {
            Label(title, systemImage: systemImage)
                .labelStyle(.iconOnly)
                .font(.title3)
                .frame(width: controlHeight, height: controlHeight)
                .contentShape(.rect)
        }

        private var backButton: some View {
            Button {
                browser.goBack()
            } label: {
                icon(t("Back"), "chevron.backward")
            }
            .buttonStyle(.plain)
            .disabled(!browser.canGoBack)
        }

        private var forwardButton: some View {
            Button {
                browser.goForward()
            } label: {
                icon(t("Forward"), "chevron.forward")
            }
            .buttonStyle(.plain)
            .disabled(!browser.canGoForward)
        }

        @ViewBuilder
        private var shareButton: some View {
            if let url = browser.selectedTab?.page.url {
                ShareLink(item: url) {
                    icon(t("Share"), "square.and.arrow.up")
                }
                .buttonStyle(.plain)
            } else {
                Button {
                } label: {
                    icon(t("Share"), "square.and.arrow.up")
                }
                .buttonStyle(.plain)
                .disabled(true)
            }
        }

        private var bookmarksButton: some View {
            Button {
                browser.endEditing()
                sheet = .quickAccess(.bookmarks)
            } label: {
                icon(t("Bookmarks"), "book")
            }
            .buttonStyle(.plain)
        }

        /// A tap shows the overview; a long press offers new tabs (as in Safari).
        private var tabsButton: some View {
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

        /// A sheet, not a pop-up menu: every entry is visible, Settings first.
        private var moreButton: some View {
            Button {
                sheet = .more
            } label: {
                icon(t("More"), "ellipsis")
            }
            .buttonStyle(.plain)
        }

        /// The minimized bar: the site's name in a small glass capsule near the bottom edge. It
        /// shares the field's glass id, so the field shrinks into it and grows out of it; a tap
        /// brings the bar back.
        private var minimizedBar: some View {
            Button {
                browser.expandBars()
            } label: {
                HStack(spacing: 4) {
                    if browser.selectedTab?.page.url?.scheme == "https" {
                        Image(systemName: "lock.fill").imageScale(.small)
                    }
                    Text(displayAddress.isEmpty ? t("Start Page") : displayAddress)
                        .font(.footnote.weight(.medium))
                        .lineLimit(1)
                }
                .padding(.horizontal, 16)
                .frame(height: minimizedHeight)
                .contentShape(.capsule)
            }
            .buttonStyle(.plain)
            .foregroundStyle(.primary)
            .glassEffect(barGlassStyle, in: .capsule)
            .glassEffectID(Self.fieldGlass, in: barGlass)
            .privateBarAppearance(browser.showsPrivateChrome)
            .onGeometryChange(for: CGFloat.self) { $0.size.width } action: { minimizedWidth = $0 }
            .frame(maxWidth: .infinity)
            .accessibilityHint(t("Shows the toolbar"))
        }
    }

    /// What the left-edge swipe reports: the finger's distance from the edge, then how it ended
    /// (with its speed and the window's width).
    enum EdgeBackEvent {
        case changed(CGFloat)
        case ended(translation: CGFloat, velocity: CGFloat, width: CGFloat)
        case cancelled
    }

    /// A screen-edge pan recognizer on the window (the page view is UIKit's, and the recognizer
    /// must see touches that start at the edge before the page does). It does not take the
    /// touches from the page and only recognizes while `enabled`.
    private struct EdgeBackCatcher: UIViewRepresentable {
        let enabled: Bool
        let onEvent: (EdgeBackEvent) -> Void

        func makeCoordinator() -> Coordinator { Coordinator() }

        func makeUIView(context: Context) -> CatcherView {
            let view = CatcherView()
            view.isUserInteractionEnabled = false
            view.coordinator = context.coordinator
            return view
        }

        func updateUIView(_ view: CatcherView, context: Context) {
            context.coordinator.enabled = enabled
            context.coordinator.onEvent = onEvent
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
            var enabled = false
            var onEvent: (EdgeBackEvent) -> Void = { _ in }
            private weak var window: UIWindow?
            private lazy var pan: UIScreenEdgePanGestureRecognizer = {
                let pan = UIScreenEdgePanGestureRecognizer(target: self, action: #selector(panned(_:)))
                pan.edges = .left
                pan.cancelsTouchesInView = false
                pan.delaysTouchesBegan = false
                pan.delaysTouchesEnded = false
                pan.delegate = self
                return pan
            }()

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
                enabled
            }

            func gestureRecognizer(
                _ recognizer: UIGestureRecognizer,
                shouldRecognizeSimultaneouslyWith other: UIGestureRecognizer
            ) -> Bool {
                true
            }

            @objc private func panned(_ recognizer: UIScreenEdgePanGestureRecognizer) {
                guard let window else { return }
                switch recognizer.state {
                case .changed:
                    onEvent(.changed(recognizer.translation(in: window).x))
                case .ended:
                    onEvent(
                        .ended(
                            translation: recognizer.translation(in: window).x,
                            velocity: recognizer.velocity(in: window).x, width: window.bounds.width))
                case .cancelled:
                    onEvent(.cancelled)
                default:
                    break
                }
            }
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
        /// Only drags starting this wide around the window's centre count (the minimized
        /// capsule); nil: the whole width.
        let centerWidth: CGFloat?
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
            context.coordinator.centerWidth = centerWidth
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
            var centerWidth: CGFloat?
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
                if let centerWidth, abs(point.x - window.bounds.midX) > centerWidth / 2 { return false }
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


    /// Sets the status bar's text colour for this window (the system picks it for the app's one
    /// appearance, but the top strip takes the page's colour, which can be the other one).
    /// `.preferredColorScheme` would flip the whole UI, so this changes only the root view
    /// controller's `preferredStatusBarStyle`: that controller belongs to SwiftUI (a UIHostingController
    /// the app cannot subclass), so it gets a runtime subclass (as KVO does) with that one override;
    /// without a value set it asks the original implementation.
    struct StatusBarStyleHook: UIViewControllerRepresentable {
        let content: PhoneSurface.StatusBarContent

        func makeUIViewController(context: Context) -> HookController {
            HookController()
        }

        func updateUIViewController(_ controller: HookController, context: Context) {
            controller.content = content
        }

        final class HookController: UIViewController {
            var content: PhoneSurface.StatusBarContent = .automatic {
                didSet { apply() }
            }

            override func viewDidAppear(_ animated: Bool) {
                super.viewDidAppear(animated)
                apply()
            }

            override func didMove(toParent parent: UIViewController?) {
                super.didMove(toParent: parent)
                apply()
            }

            private func apply() {
                guard let root = view.window?.rootViewController else { return }
                StatusBarStyleOverride.set(content, on: root)
            }
        }
    }

    @MainActor
    enum StatusBarStyleOverride {
        private static let prefix = "AxionStatusBar_"

        static func set(_ content: PhoneSurface.StatusBarContent, on root: UIViewController) {
            install(on: root)
            objc_setAssociatedObject(root, &styleKey, styleValue(content), .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
            root.setNeedsStatusBarAppearanceUpdate()
        }

        /// The UIKit style for a content (nil: no override, the original answer).
        static func styleValue(_ content: PhoneSurface.StatusBarContent) -> NSNumber? {
            switch content {
            case .automatic: nil
            case .light: NSNumber(value: UIStatusBarStyle.lightContent.rawValue)
            case .dark: NSNumber(value: UIStatusBarStyle.darkContent.rawValue)
            }
        }

        private static func install(on root: UIViewController) {
            let base: AnyClass = type(of: root)
            let baseName = NSStringFromClass(base)
            if baseName.hasPrefix(prefix) { return }
            let name = prefix + baseName
            if let existing = NSClassFromString(name) {
                object_setClass(root, existing)
                return
            }
            guard let sub = objc_allocateClassPair(base, name, 0) else { return }
            let selector = #selector(getter: UIViewController.preferredStatusBarStyle)
            let original = class_getMethodImplementation(base, selector)
            typealias Original = @convention(c) (AnyObject, Selector) -> Int
            let block: @convention(block) (AnyObject) -> Int = { object in
                if let value = objc_getAssociatedObject(object, &styleKey) as? NSNumber { return value.intValue }
                guard let original else { return UIStatusBarStyle.default.rawValue }
                return unsafeBitCast(original, to: Original.self)(object, selector)
            }
            class_addMethod(sub, selector, imp_implementationWithBlock(block), "q@:")
            objc_registerClassPair(sub)
            object_setClass(root, sub)
        }
    }

    /// The key of the style stored on the root view controller.
    nonisolated(unsafe) private var styleKey: UInt8 = 0
#endif
