import AxionMobile
import SwiftUI

/// Axion for iPhone and iPad: SwiftUI over the Rust core, pages in WKWebView. Only the entry
/// point lives here; the views and launch logic are in the package's `AxionMobile` target
/// (apple/Sources/AxionMobile), so the i18n scanner and both platforms' builds see them.
@main
@MainActor
struct AxionIOSApp: App {
    @State private var session: MobileSession

    init() {
        _session = State(initialValue: MobileSession.launch())
    }

    var body: some Scene {
        WindowGroup {
            MobileBrowserWindow(session: session)
        }
    }
}
