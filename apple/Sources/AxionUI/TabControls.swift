import SwiftUI

/// A tab's menu, the same in the sidebar, the tab bar and the tab overview, with the desktop tab
/// menu's rows (crates/axion-app/src/context_menu.rs) that apply to the tab (`TabMenuPlan`):
/// Reload, Duplicate, Mute / Unmute, Pin / Unpin, Move to Tab Group (New Group, the groups,
/// Remove from Group), Add to Reading List, Copy Link, Share, then Close Other Tabs, Close Tabs to
/// the Right and Close Tab (red, last).
public struct TabMenuItems: View {
    let model: BrowserModel
    let tab: BrowserTab
    @Environment(\.localizer) private var t

    public init(model: BrowserModel, tab: BrowserTab) {
        self.model = model
        self.tab = tab
    }

    public var body: some View {
        if let plan = model.tabMenuPlan(for: tab.id) {
            if plan.hasPage {
                Button {
                    model.select(tab.id)
                    model.reload()
                } label: {
                    Label(t("Reload"), systemImage: "arrow.clockwise")
                }
                Button {
                    model.duplicateTab(tab.id)
                } label: {
                    Label(t("Duplicate"), systemImage: "plus.square.on.square")
                }
            }
            Button {
                model.toggleMute(tab.id)
            } label: {
                if plan.isMuted {
                    Label(t("Unmute Tab"), systemImage: "speaker.wave.2")
                } else {
                    Label(t("Mute Tab"), systemImage: "speaker.slash")
                }
            }
            if plan.canPin {
                Button {
                    model.togglePinned(tab.id)
                } label: {
                    if plan.isPinned {
                        Label(t("Unpin Tab"), systemImage: "pin.slash")
                    } else {
                        Label(t("Pin Tab"), systemImage: "pin")
                    }
                }
            }
            if plan.canGroup {
                Menu {
                    Button {
                        model.moveTabToNewGroup(tab.id)
                    } label: {
                        Label(t("New Group"), systemImage: "plus")
                    }
                    ForEach(plan.groups) { group in
                        Button {
                            model.moveTab(tab.id, toGroup: group.id)
                        } label: {
                            if group.isCurrent {
                                Label(groupName(group.name), systemImage: "checkmark")
                            } else {
                                Text(groupName(group.name))
                            }
                        }
                        .disabled(group.isCurrent)
                    }
                    if plan.inGroup {
                        Divider()
                        Button {
                            model.moveTab(tab.id, toGroup: nil)
                        } label: {
                            Label(t("Remove from Group"), systemImage: "rectangle.stack.badge.minus")
                        }
                    }
                } label: {
                    Label(t("Move to Tab Group"), systemImage: "square.grid.2x2")
                }
            }
            if plan.canAddToReadingList, let url = plan.link {
                Button {
                    model.addToReadingList(url, title: tab.page.title)
                } label: {
                    Label(t("Add to Reading List"), systemImage: "eyeglasses")
                }
            }
            if let url = plan.link {
                Divider()
                Button {
                    copyTextToPasteboard(url.absoluteString)
                } label: {
                    Label(t("Copy Link"), systemImage: "link")
                }
                ShareLink(item: url) {
                    Label(t("Share"), systemImage: "square.and.arrow.up")
                }
            }
            Divider()
            if plan.hasOthers {
                Button(role: .destructive) {
                    model.closeOtherTabs(tab.id)
                } label: {
                    Label(t("Close Other Tabs"), systemImage: "xmark.square")
                }
            }
            if plan.hasRight {
                Button(role: .destructive) {
                    model.closeTabsToTheRight(tab.id)
                } label: {
                    Label(t("Close Tabs to the Right"), systemImage: "arrow.right.to.line")
                }
            }
            Button(role: .destructive) {
                model.close(tab.id)
            } label: {
                Label(t("Close Tab"), systemImage: "xmark")
            }
        }
    }

    private func groupName(_ name: String) -> String {
        name.isEmpty ? t("Untitled Group") : name
    }
}

/// A group's menu (the sidebar's group rows, the desktop's group header menu): New Tab in Group,
/// Rename Group, Colour, Ungroup Tabs and Close Group (red). Rename is left to the caller
/// (`rename`), which shows its own name alert.
public struct GroupMenuItems: View {
    let model: BrowserModel
    let group: TabGroup
    let rename: () -> Void
    @Environment(\.localizer) private var t

    public init(model: BrowserModel, group: TabGroup, rename: @escaping () -> Void) {
        self.model = model
        self.group = group
        self.rename = rename
    }

    public var body: some View {
        Button {
            model.show(.group(group.id))
            model.newTab()
        } label: {
            Label(t("New Tab in Group"), systemImage: "plus")
        }
        Button(action: rename) {
            Label(t("Rename Group"), systemImage: "pencil")
        }
        Menu {
            ForEach(TabGroupColor.allCases, id: \.self) { color in
                Button {
                    model.setGroupColor(group.id, color)
                } label: {
                    Label(
                        t(color.menuLabel), systemImage: color == group.color ? "checkmark.circle.fill" : "circle.fill")
                }
            }
        } label: {
            Label(t("Colour"), systemImage: "paintpalette")
        }
        Divider()
        Button {
            model.ungroup(group.id)
        } label: {
            Label(t("Ungroup Tabs"), systemImage: "rectangle.stack.badge.minus")
        }
        Button(role: .destructive) {
            model.closeGroup(group.id)
        } label: {
            Label(t("Close Group"), systemImage: "xmark")
        }
    }
}

extension TabGroupColor {
    /// The colour's name in the group menu (English source; the caller translates it).
    var menuLabel: String {
        switch self {
        case .blue: "Blue"
        case .red: "Red"
        case .orange: "Orange"
        case .yellow: "Yellow"
        case .green: "Green"
        case .purple: "Purple"
        case .pink: "Pink"
        case .grey: "Grey"
        }
    }
}

/// The rows a saved address's menu shares (history, reading list, playlist, start page tiles):
/// Open in Private Tab (web addresses) and Share (`LinkMenuPlan`). `afterOpen` closes the panel
/// the row is in.
public struct LinkMenuExtras: View {
    let model: BrowserModel
    let address: String
    let afterOpen: () -> Void
    @Environment(\.localizer) private var t

    public init(model: BrowserModel, address: String, afterOpen: @escaping () -> Void = {}) {
        self.model = model
        self.address = address
        self.afterOpen = afterOpen
    }

    public var body: some View {
        let plan = LinkMenuPlan.make(address: address)
        if plan.canOpenPrivately, let url = plan.url {
            Button {
                model.newPrivateTab(url: url)
                afterOpen()
            } label: {
                Label(t("Open in Private Tab"), systemImage: "hand.raised")
            }
            ShareLink(item: url) {
                Label(t("Share"), systemImage: "square.and.arrow.up")
            }
        }
    }
}

/// The speaker of a tab that plays audio or is muted (`BrowserTab.showsSpeaker`): a tap mutes
/// or unmutes the tab (the desktop's speaker button, with its tooltips).
public struct TabSpeakerButton: View {
    let isMuted: Bool
    /// The glyph's point size.
    let glyphSize: CGFloat
    /// The button's square side (its tap area).
    let side: CGFloat
    let toggle: () -> Void
    @Environment(\.localizer) private var t

    public init(isMuted: Bool, glyphSize: CGFloat = 10, side: CGFloat = 18, toggle: @escaping () -> Void) {
        self.isMuted = isMuted
        self.glyphSize = glyphSize
        self.side = side
        self.toggle = toggle
    }

    public var body: some View {
        Button(action: toggle) {
            Image(systemName: isMuted ? "speaker.slash.fill" : "speaker.wave.2.fill")
                .font(.system(size: glyphSize, weight: .semibold))
                .frame(width: side, height: side)
                .contentShape(.rect)
        }
        .buttonStyle(.plain)
        .foregroundStyle(.secondary)
        .help(label)
        .accessibilityLabel(label)
    }

    private var label: String {
        isMuted ? t("Unmute Tab") : t("Mute Tab")
    }
}
