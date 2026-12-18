import SwiftUI

extension View {
    /// The search field of every list screen: always visible at the top on iPhone and iPad
    /// (the navigation bar's drawer, not hidden behind a scroll), in the toolbar on the Mac.
    /// The matching rule is `ListFilter` (AxionKit).
    public func listSearchable(text: Binding<String>, prompt: String) -> some View {
        #if os(iOS)
            searchable(text: text, placement: .navigationBarDrawer(displayMode: .always), prompt: Text(prompt))
        #else
            searchable(text: text, prompt: Text(prompt))
        #endif
    }
}
