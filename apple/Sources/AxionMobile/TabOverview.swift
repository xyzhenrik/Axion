#if os(iOS)
    import AxionKit
    import AxionUI
    import SwiftUI

    /// Safari's iPhone tab overview: a grid of cards of the shown tab set (tap: show the tab,
    /// x or the context menu: close it). The bottom bar holds New Tab, the tab sets as the desktop
    /// sidebar lists them ("N Tabs", Private, the Tab Groups, New Tab Group) and Done. It opens
    /// with a zoom out of the page (`zoomSource`). Cards show a monogram, not a page snapshot (yet).
    struct TabOverview: View {
        /// The zoom transition's source: the page view of the iPhone layout.
        static let zoomSource = "page"

        let browser: BrowserModel
        let dismiss: () -> Void
        @Environment(\.localizer) private var t
        @State private var namingGroup = false
        @State private var groupName = ""

        private let columns = [GridItem(.adaptive(minimum: 150, maximum: 240), spacing: 14)]

        // Written out: a private `@State` would make the memberwise initializer private.
        init(browser: BrowserModel, dismiss: @escaping () -> Void) {
            self.browser = browser
            self.dismiss = dismiss
        }

        var body: some View {
            NavigationStack {
                ScrollView {
                    LazyVGrid(columns: columns, spacing: 14) {
                        ForEach(browser.visibleTabs) { tab in
                            TabCard(
                                tab: tab,
                                title: tab.displayTitle(t),
                                isSelected: tab.id == browser.selectedTabID,
                                closeLabel: t("Close Tab"),
                                select: {
                                    browser.select(tab.id)
                                    dismiss()
                                },
                                close: { browser.close(tab.id) })
                        }
                    }
                    .padding(16)
                }
                .background(Color(uiColor: .systemGroupedBackground))
                .navigationTitle(title(of: browser.shownSet))
                .navigationBarTitleDisplayMode(.inline)
                .toolbar {
                    ToolbarItem(placement: .bottomBar) {
                        Button {
                            browser.newTab()
                            dismiss()
                        } label: {
                            Label(t("New Tab"), systemImage: "plus")
                        }
                    }
                    ToolbarSpacer(.flexible, placement: .bottomBar)
                    ToolbarItem(placement: .bottomBar) {
                        setMenu
                    }
                    ToolbarSpacer(.flexible, placement: .bottomBar)
                    ToolbarItem(placement: .bottomBar) {
                        Button(t("Done"), action: dismiss)
                            .fontWeight(.semibold)
                    }
                }
                .alert(t("New Tab Group"), isPresented: $namingGroup) {
                    TextField(t("Group Name"), text: $groupName)
                    Button(t("Create")) { browser.newGroup(name: groupName) }
                    Button(t("Cancel"), role: .cancel) {}
                }
            }
        }

        /// The tab sets, as the desktop sidebar lists them.
        private var setMenu: some View {
            Menu {
                setButton(.normal, systemImage: "square.on.square")
                if browser.shownSet == .normal || browser.shownSet == .privateTabs
                    || !browser.members(of: .privateTabs).isEmpty
                {
                    setButton(.privateTabs, systemImage: "hand.raised.fill")
                }
                if !browser.groups.isEmpty {
                    Section(t("Tab Groups")) {
                        ForEach(browser.groups) { group in
                            setButton(.group(group.id), systemImage: "square.grid.2x2")
                        }
                    }
                }
                Divider()
                Button {
                    groupName = ""
                    namingGroup = true
                } label: {
                    Label(t("New Tab Group"), systemImage: "plus.square.on.square")
                }
            } label: {
                HStack(spacing: 4) {
                    Text(title(of: browser.shownSet))
                        .fontWeight(.semibold)
                        .lineLimit(1)
                    Image(systemName: "chevron.down")
                        .imageScale(.small)
                }
            }
        }

        private func setButton(_ set: TabSet, systemImage: String) -> some View {
            Button {
                browser.show(set)
            } label: {
                if browser.shownSet == set {
                    Label(title(of: set), systemImage: "checkmark")
                } else {
                    Label(title(of: set), systemImage: systemImage)
                }
            }
        }

        /// "N Tabs", "Private" or the group's name.
        private func title(of set: TabSet) -> String {
            switch set {
            case .normal:
                let count = browser.members(of: .normal).count
                let format = count == 1 ? t("{n} Tab") : t("{n} Tabs")
                return format.replacingOccurrences(of: "{n}", with: String(count))
            case .privateTabs:
                return t("Private")
            case .group(let id):
                let name = browser.groups.first { $0.id == id }?.name ?? ""
                return name.isEmpty ? t("Untitled Group") : name
            }
        }
    }

    private struct TabCard: View {
        let tab: BrowserTab
        let title: String
        let isSelected: Bool
        let closeLabel: String
        let select: () -> Void
        let close: () -> Void

        var body: some View {
            VStack(spacing: 0) {
                HStack(spacing: 6) {
                    Text(title)
                        .font(.caption.weight(.semibold))
                        .lineLimit(1)
                    Spacer(minLength: 4)
                    Button(action: close) {
                        Image(systemName: "xmark")
                            .font(.system(size: 11, weight: .bold))
                            .frame(width: 28, height: 28)
                            .contentShape(Rectangle())
                    }
                    .buttonStyle(.plain)
                    .foregroundStyle(.secondary)
                    .accessibilityLabel(closeLabel)
                }
                .padding(.leading, 10)
                .padding(.trailing, 2)
                .frame(height: 32)
                ZStack {
                    Rectangle().fill(Color(uiColor: .secondarySystemGroupedBackground))
                    if tab.isStartPage {
                        Image(systemName: "star.fill")
                            .font(.system(size: 34))
                            .foregroundStyle(.tint)
                    } else {
                        Monogram(text: tab.page.url?.host ?? title, size: 56)
                    }
                }
                .frame(height: 180)
            }
            .background(Color(uiColor: .tertiarySystemGroupedBackground))
            .clipShape(RoundedRectangle(cornerRadius: 14, style: .continuous))
            .overlay {
                RoundedRectangle(cornerRadius: 14, style: .continuous)
                    .strokeBorder(
                        isSelected ? Color.accentColor : Color.primary.opacity(0.08), lineWidth: isSelected ? 3 : 1)
            }
            .contentShape(RoundedRectangle(cornerRadius: 14, style: .continuous))
            .onTapGesture(perform: select)
            .contextMenu {
                Button(role: .destructive, action: close) {
                    Label(closeLabel, systemImage: "xmark")
                }
            }
            .accessibilityElement(children: .contain)
            .accessibilityAddTraits(isSelected ? [.isButton, .isSelected] : .isButton)
        }
    }
#endif
