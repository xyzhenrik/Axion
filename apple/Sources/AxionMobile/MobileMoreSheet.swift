#if os(iOS)
    import AxionKit
    import AxionUI
    import SwiftUI

    /// The iPhone's More sheet: Settings at the very top, then the page actions, then the desktop
    /// sidebar's Quick Access rows. A sheet instead of a pop-up menu, so every entry is visible at
    /// once (a menu above the bottom bar scrolled and hid the first rows). A page action runs and
    /// closes the sheet; a Quick Access row or Settings swaps the sheet's content.
    struct MobileMoreSheet: View {
        let browser: BrowserModel
        @Binding var sheet: MobileSheet?
        @Environment(\.localizer) private var t

        var body: some View {
            NavigationStack {
                List {
                    Section {
                        row(t("Settings"), "gearshape") { sheet = .settings }
                    }
                    Section {
                        row(t("Forward"), "chevron.forward", enabled: browser.canGoForward) {
                            browser.goForward()
                            sheet = nil
                        }
                        row(
                            browser.isLoading ? t("Stop") : t("Reload"),
                            browser.isLoading ? "xmark" : "arrow.clockwise", enabled: browser.canReload
                        ) {
                            browser.reloadOrStop()
                            sheet = nil
                        }
                        row(
                            browser.isSelectedPageBookmarked ? t("Edit Bookmark") : t("Add Bookmark"),
                            browser.isSelectedPageBookmarked ? "book.fill" : "book",
                            enabled: browser.canAddBookmark
                        ) {
                            sheet = nil
                            // The next sheet opens once this one is gone.
                            Task { @MainActor in
                                try? await Task.sleep(nanoseconds: 450_000_000)
                                browser.beginAddBookmark()
                            }
                        }
                        row(t("Add to Reading List"), "eyeglasses", enabled: browser.canAddSelectedToReadingList) {
                            browser.addSelectedToReadingList()
                            sheet = nil
                        }
                        row(t("Add to Playlist"), "text.badge.plus", enabled: browser.canAddSelectedToPlaylist) {
                            browser.addSelectedToPlaylist()
                            sheet = nil
                        }
                        row(
                            browser.translation.isTranslated ? t("Show Original") : t("Translate Page"),
                            "translate", enabled: browser.translation.canToggle
                        ) {
                            browser.translation.toggle()
                            sheet = nil
                        }
                        row(t("Start Page"), "star") {
                            browser.showStartPage()
                            sheet = nil
                        }
                        row(
                            t("Website Settings"), "slider.horizontal.3",
                            enabled: browser.websiteSettingsSite != nil
                        ) {
                            sheet = .websiteSettings
                        }
                    }
                    Section(t("Quick Access")) {
                        panel(t("Bookmarks"), "book", .bookmarks)
                        panel(t("Reading List"), "eyeglasses", .readingList)
                        panel(t("History"), "clock", .history)
                        panel(t("Playlist"), "list.and.film", .playlist)
                        downloadsRow
                        panel(t("Passwords"), "key", .passwords)
                    }
                }
                .listSectionSpacing(.compact)
                .environment(\.defaultMinListRowHeight, 40)
                .navigationTitle(t("More"))
                .navigationBarTitleDisplayMode(.inline)
                .toolbar {
                    ToolbarItem(placement: .confirmationAction) {
                        Button(t("Done")) { sheet = nil }
                    }
                }
            }
        }

        private func row(
            _ title: String, _ systemImage: String, enabled: Bool = true, action: @escaping () -> Void
        ) -> some View {
            Button(action: action) {
                moreRowLabel(Label(title, systemImage: systemImage))
            }
            .buttonStyle(.plain)
            .disabled(!enabled)
        }

        /// Downloads, with the number of downloads that are running or paused.
        private var downloadsRow: some View {
            let active = browser.downloadsController.unfinishedCount
            return Button {
                sheet = .quickAccess(.downloads)
            } label: {
                moreRowLabel(HStack {
                    Label(t("Downloads"), systemImage: "arrow.down.circle")
                    Spacer()
                    if active > 0 {
                        Text("\(active)")
                            .font(.caption.monospacedDigit().weight(.semibold))
                            .padding(.horizontal, 8)
                            .padding(.vertical, 2)
                            .background(Color.primary.opacity(0.15), in: .capsule)
                            .foregroundStyle(.primary)
                            .accessibilityLabel(t("{n} active").replacingOccurrences(of: "{n}", with: String(active)))
                    }
                })
            }
            .buttonStyle(.plain)
        }

        /// A list row's content in the primary label colour (text and icon), never the accent
        /// colour a button in a list gets by default, and tappable across the whole row.
        private func moreRowLabel<Content: View>(_ content: Content) -> some View {
            content
                .foregroundStyle(.primary)
                .frame(maxWidth: .infinity, alignment: .leading)
                .contentShape(Rectangle())
        }

        private func panel(_ title: String, _ systemImage: String, _ kind: QuickAccessPanel) -> some View {
            row(title, systemImage) { sheet = .quickAccess(kind) }
        }
    }
#endif
