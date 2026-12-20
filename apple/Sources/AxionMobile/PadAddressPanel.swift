#if os(iOS)
    import AxionKit
    import AxionUI
    import SwiftUI

    /// Safari's address panel on the iPad: tapping the toolbar's field opens a large floating
    /// glass panel over it. Its top row is the field being edited (the whole address selected,
    /// Clear and the microphone at its end); the suggestions are listed below it in the same
    /// panel and scroll above the keyboard. A tap beside the panel, Escape, a chosen row or Go
    /// end the editing, and the panel closes into the toolbar field again.
    ///
    /// It lies over the whole split view (the toolbar's own views cannot be covered from the
    /// detail column), placed from the toolbar field's frame in window coordinates
    /// (`PadToolbarLayout.addressPanelFrame`).
    struct PadAddressPanel: View {
        let browser: BrowserModel
        /// The toolbar field's frame in window coordinates (nil before it reported one).
        let field: CGRect?
        let openSettings: () -> Void
        /// The rows' own height: the panel is as tall as they are, up to the room it has.
        @State private var listHeight: CGFloat = 0

        var body: some View {
            GeometryReader { proxy in
                let origin = proxy.frame(in: .global).origin
                let local = field.map { $0.offsetBy(dx: -origin.x, dy: -origin.y) }
                let frame = PadToolbarLayout.addressPanelFrame(field: local, bounds: proxy.size)
                ZStack(alignment: .topLeading) {
                    // A tap beside the panel ends the editing.
                    Color.clear
                        .contentShape(.rect)
                        .onTapGesture { browser.endEditing() }
                    panel(width: frame.width, maxHeight: frame.height)
                        .padding(.leading, frame.minX)
                        .padding(.top, frame.minY)
                }
                .frame(width: proxy.size.width, height: proxy.size.height, alignment: .topLeading)
            }
        }

        private func panel(width: CGFloat, maxHeight: CGFloat) -> some View {
            VStack(spacing: 0) {
                AddressField(
                    model: browser, height: PadToolbarLayout.capsuleHeight, style: .bare, fillsWidth: true,
                    openSettings: openSettings, editing: .inPanel)
                    .padding(.horizontal, 4)
                if !browser.suggestionPlan.isEmpty {
                    suggestionList
                }
            }
            .frame(width: width)
            .frame(maxHeight: maxHeight, alignment: .top)
            // A tap on the panel between its rows is the panel's, not one beside it.
            .contentShape(.rect(cornerRadius: PadToolbarLayout.panelCornerRadius))
            .glassEffect(
                PrivateGlass.glass(isPrivate: browser.showsPrivateChrome),
                in: .rect(cornerRadius: PadToolbarLayout.panelCornerRadius))
            .privateBarAppearance(browser.showsPrivateChrome)
        }

        /// The rows, scrolling once they are taller than the room above the keyboard.
        private var suggestionList: some View {
            ScrollView {
                SuggestionsPanel(model: browser, style: .panel)
                    .onGeometryChange(for: CGFloat.self) { proxy in
                        proxy.size.height
                    } action: { height in
                        listHeight = height
                    }
            }
            .scrollDismissesKeyboard(.never)
            .scrollBounceBehavior(.basedOnSize)
            .frame(maxHeight: listHeight)
        }
    }
#endif
