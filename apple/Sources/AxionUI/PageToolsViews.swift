import AxionKit
import SwiftUI

/// Find on Page: a glass bar under the toolbar with the field, the match count, Previous and
/// Next, and Match Case. Command-F opens it, Return and Command-G step, Escape closes it.
public struct FindBar: View {
    @Bindable var tools: PageToolsModel
    @FocusState private var focused: Bool
    @Environment(\.localizer) private var t

    public init(tools: PageToolsModel) {
        self.tools = tools
    }

    public var body: some View {
        HStack(spacing: 8) {
            Image(systemName: "magnifyingglass").foregroundStyle(.secondary)
            TextField(t("Find on Page"), text: $tools.findText)
                .textFieldStyle(.plain)
                .focused($focused)
                .frame(minWidth: 160, maxWidth: 260)
                .onSubmit { tools.findNext() }
                .onChange(of: tools.findText) { tools.findTextChanged() }
            status
            Toggle(isOn: $tools.caseSensitive) {
                Image(systemName: "textformat")
            }
            .toggleStyle(.button)
            .controlAccent()
            .buttonStyle(.plain)
            .help(t("Match Case"))
            .onChange(of: tools.caseSensitive) { tools.findTextChanged() }
            Button {
                tools.findNext(backwards: true)
            } label: {
                Image(systemName: "chevron.up")
            }
            .buttonStyle(.plain)
            .disabled(tools.findText.isEmpty)
            .help(t("Find Previous"))
            Button {
                tools.findNext()
            } label: {
                Image(systemName: "chevron.down")
            }
            .buttonStyle(.plain)
            .disabled(tools.findText.isEmpty)
            .help(t("Find Next"))
            Button(t("Done")) { tools.closeFind() }
                .buttonStyle(.plain)
                .foregroundStyle(.secondary)
        }
        .padding(.horizontal, 14)
        .padding(.vertical, 8)
        .glassEffect(.regular, in: .capsule)
        .padding(.top, 6)
        .onAppear { focused = true }
        .onChange(of: tools.findFocusCount) { focused = true }
        #if os(macOS)
            .onExitCommand { tools.closeFind() }
        #endif
    }

    @ViewBuilder
    private var status: some View {
        if !tools.find.found {
            Text(t("Not found")).foregroundStyle(.red).font(.callout)
        } else if let label = tools.find.label(joiner: t("of")) {
            Text(label).foregroundStyle(.secondary).font(.callout).monospacedDigit()
        }
    }
}

/// A short message floating at the bottom of the window (the zoom level, where a screenshot was
/// saved).
public struct PageToolsNotice: View {
    let tools: PageToolsModel
    @Environment(\.localizer) private var t

    public init(tools: PageToolsModel) {
        self.tools = tools
    }

    public var body: some View {
        if let notice = tools.notice {
            HStack(spacing: 10) {
                Text(notice)
                if tools.noticeFile != nil {
                    Button(t("Show in Finder")) { tools.revealNoticeFile() }
                        #if os(macOS)
                            .buttonStyle(.link)
                        #else
                            .buttonStyle(.borderless)
                        #endif
                }
            }
            .padding(.horizontal, 16)
            .padding(.vertical, 9)
            .glassEffect(.regular, in: .capsule)
            .padding(.bottom, 24)
            .transition(.opacity)
            .onTapGesture { tools.dismissNotice() }
        }
    }
}

/// The names of Reader view's font and theme choices.
enum ReaderChoiceNames {
    static func name(_ choice: String, _ t: Localizer) -> String {
        switch choice {
        case "serif": return t("Serif")
        case "sans": return t("Sans-Serif")
        case "system": return t("System Font")
        case "mono": return t("Monospaced")
        case "auto": return t("Automatic")
        case "light": return t("White")
        case "sepia": return t("Sepia")
        case "gray": return t("Gray")
        case "dark": return t("Dark")
        case "black": return t("Black")
        default: return choice
        }
    }
}

/// Reader view's Aa choices as menu items: font, theme, text size, column width, line spacing.
struct ReaderLookMenu: View {
    let tools: PageToolsModel
    @Environment(\.localizer) private var t

    var body: some View {
        let reader = tools.reader
        let look = reader.look
        let limits = reader.limits
        Picker(t("Font"), selection: lookBinding(\.font)) {
            ForEach(ReaderLook.fonts, id: \.self) { font in
                Text(ReaderChoiceNames.name(font, t)).tag(font)
            }
        }
        Picker(t("Theme"), selection: lookBinding(\.theme)) {
            ForEach(ReaderLook.themes, id: \.self) { theme in
                Text(ReaderChoiceNames.name(theme, t)).tag(theme)
            }
        }
        Divider()
        Button(t("Larger Text")) { tools.setReaderLook(limits.largerText(look)) }
            .disabled(!limits.canGrowText(look))
        Button(t("Smaller Text")) { tools.setReaderLook(limits.smallerText(look)) }
            .disabled(!limits.canShrinkText(look))
        Button(t("Wider Column")) { tools.setReaderLook(limits.wider(look)) }
            .disabled(!limits.canWiden(look))
        Button(t("Narrower Column")) { tools.setReaderLook(limits.narrower(look)) }
            .disabled(!limits.canNarrow(look))
        Button(t("More Line Spacing")) { tools.setReaderLook(limits.moreSpacing(look)) }
        Button(t("Less Line Spacing")) { tools.setReaderLook(limits.lessSpacing(look)) }
    }

    private func lookBinding(_ path: WritableKeyPath<ReaderLook, String>) -> Binding<String> {
        Binding(
            get: { tools.reader.look[keyPath: path] },
            set: { choice in
                var next = tools.reader.look
                next[keyPath: path] = choice
                tools.setReaderLook(next)
            })
    }
}

/// The page tools as menu items (the page menu, the View menu).
public struct PageToolsMenuItems: View {
    let tools: PageToolsModel
    @Environment(\.localizer) private var t

    public init(tools: PageToolsModel) {
        self.tools = tools
    }

    public var body: some View {
        Button(t("Find on Page")) { tools.beginFind() }
            .disabled(!tools.hasPage)
        Button(tools.readerState.active ? t("Hide Reader") : t("Show Reader")) { tools.toggleReader() }
            .disabled(!tools.canToggleReader)
        Divider()
        Button(t("Zoom In")) { tools.zoomIn() }
            .disabled(!tools.canZoomIn)
        Button(t("Zoom Out")) { tools.zoomOut() }
            .disabled(!tools.canZoomOut)
        Button(t("Actual Size")) { tools.resetZoom() }
            .disabled(!tools.hasPage)
        Divider()
        Button(t("Print…")) { tools.printPage() }
            .disabled(!tools.hasPage)
        Button(t("Screenshot")) { tools.screenshot() }
            .disabled(!tools.hasPage)
        Button(t("Screenshot of Entire Page")) { tools.screenshot(fullPage: true) }
            .disabled(!tools.hasPage)
        Divider()
        Toggle(t("Web Inspector"), isOn: Binding(get: { tools.inspectorEnabled }, set: { _ in tools.toggleInspector() }))
    }
}
