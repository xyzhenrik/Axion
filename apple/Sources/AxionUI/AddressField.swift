import AxionKit
import SwiftUI

#if os(macOS)
    import AppKit
#else
    import UIKit
#endif

/// Safari's Smart Search field: one capsule for addresses and searches. Typing runs the core's
/// "search everything" (`SuggestionsPanel` shows the hits).
public struct AddressField: View {
    /// How the capsule is drawn.
    public enum Style: Sendable {
        /// A tinted fill (inside a bar that is glass already, as the iPhone's bottom capsule).
        case filled
        /// Its own Liquid Glass capsule (the Mac toolbar, where the item's shared glass
        /// background is hidden so the field is not glass on glass).
        case glass
        /// No capsule at all: the field row of a panel that is glass itself (the iPad's address
        /// panel, `PadAddressPanel`).
        case bare
    }

    /// Where the field is edited.
    public enum Editing: Sendable {
        /// In the field itself (the Mac, the iPhone).
        case inPlace
        /// The iPad toolbar: the field only shows the site; a tap (or "Open Location") opens the
        /// address panel, which has its own field (`inPanel`). Safari on the iPad does the same,
        /// and a text field in a toolbar item does not report its focus reliably on iPadOS.
        case opensPanel
        /// The field row of the iPad's address panel: it takes the focus as it appears, shows
        /// Clear and the microphone side by side, and Escape ends the editing.
        case inPanel
    }

    @Bindable var model: BrowserModel
    @Environment(\.localizer) private var t
    @FocusState private var focused: Bool
    @Environment(\.horizontalSizeClass) private var sizeClass
    /// Voice search behind the microphone button.
    @State private var voice = VoiceInputController(recognizer: AppleSpeechRecognizer())
    /// The capsule's height (30 in the Mac toolbar; taller on touch screens).
    let height: CGFloat
    /// A fixed width (the Mac toolbar sizes the field to the window), or nil to stay flexible.
    let width: CGFloat?
    let style: Style
    /// Reload/Stop at the trailing end of the field, as in Safari on the Mac.
    let showsReload: Bool
    /// Fills the width it is given (the iPhone's bottom bar) instead of the toolbar's 240 to 680.
    let fillsWidth: Bool
    /// While not edited, shows only the site's name, centred, as Safari's iPhone bar does (the
    /// whole address appears once the field is tapped).
    let collapsesToHost: Bool
    /// The field's glass joins a `GlassEffectContainer`'s morphing under this id (the iPhone's bar
    /// turns into its small capsule and back); nil keeps the glass on its own.
    let glassID: String?
    let glassNamespace: Namespace.ID?
    /// Opens Axion's Settings, for the Shields panel's link (nil: no link).
    let openSettings: (() -> Void)?
    /// The width the field asks for when it fills the width it is given (`fillsWidth`): a bar
    /// that sizes its items from their ideal width (the iPad toolbar) then gives it all the room
    /// it has at once, not only as much as the address's text needs. nil: the text's width.
    let preferredWidth: CGFloat?
    let editing: Editing
    /// Told where the field is on screen (window coordinates), for the iPad's address panel.
    let reportsFrame: ((CGRect) -> Void)?
    /// The Shields panel the lock opens.
    @State private var showsShields = false
    /// The list of the page's videos the Playlist button shows when there are several.
    @State private var showsPlaylistPicker = false
    @Namespace private var ownNamespace
    /// The text selection of the field: the inline completion's added part is selected.
    @State private var selection: TextSelection?
    /// The inline completion the field shows (its change is not a user edit; the next key is read
    /// against it, `InlineCompletion.edit`).
    @State private var shownCompletion: ShownCompletion?

    /// An inline completion in the field: what the user typed, the completed address the field
    /// holds, and whether the user took it (moved the caret into it or pressed Right Arrow).
    struct ShownCompletion: Equatable {
        var typed: String
        var shown: String
        var accepted = false
    }

    public init(
        model: BrowserModel, height: CGFloat = 30, width: CGFloat? = nil, style: Style = .filled,
        showsReload: Bool = false, fillsWidth: Bool = false, collapsesToHost: Bool = false,
        glassID: String? = nil, glassNamespace: Namespace.ID? = nil, openSettings: (() -> Void)? = nil,
        preferredWidth: CGFloat? = nil, editing: Editing = .inPlace, reportsFrame: ((CGRect) -> Void)? = nil
    ) {
        self.openSettings = openSettings
        self.preferredWidth = preferredWidth
        self.editing = editing
        self.reportsFrame = reportsFrame
        self.glassID = glassID
        self.glassNamespace = glassNamespace
        self.model = model
        self.height = height
        self.width = width
        self.style = style
        self.showsReload = showsReload
        self.fillsWidth = fillsWidth
        self.collapsesToHost = collapsesToHost
    }

    /// The field itself (icons, editor, buttons) and its capsule; `body` adds the events.
    private var chrome: some View {
        HStack(spacing: 6) {
            if collapsesToHost {
                // The lock sits far left; the site's icon and name are centred (`centredHost`).
                leadingIcon
                if let speaker = icons.speaker { speakerButton(speaker) }
            } else {
                if let speaker = icons.speaker { speakerButton(speaker) }
                leadingIcon
            }
            ZStack(alignment: .leading) {
                if editing == .opensPanel {
                    // No text field here: the panel has the one that is edited, so the site's
                    // name and a typed text are never both drawn.
                    Color.clear.frame(maxWidth: .infinity, maxHeight: .infinity)
                } else {
                    // While not editing, the address is drawn by `elidedAddress` over the
                    // editor, which stays hit-testable (a tap on the text field itself focuses
                    // it; UIKit does not hit-test a view with no opacity).
                    editor
                        .foregroundStyle(showsElidedAddress ? Color.clear : Color.primary)
                }
                // Our own placeholder instead of the text field's: it is gone as soon as the
                // field is focused, so the caret never sits on top of it.
                if showsPlaceholder {
                    Text(t("Search or enter website name"))
                        .foregroundStyle(.secondary)
                        .lineLimit(1)
                        .frame(maxWidth: .infinity, alignment: collapsesToHost ? .center : .leading)
                        .allowsHitTesting(false)
                        .accessibilityHidden(true)
                }
                if showsElidedAddress && !collapsesToHost {
                    elidedAddress
                }
            }
            .frame(minWidth: 0, maxWidth: .infinity)
            .layoutPriority(-1)
            .contentShape(.rect)
            // A tap anywhere in the text area focuses the field, also when the text field itself
            // did not get the touch (a toolbar or glass layer in between).
            .simultaneousGesture(
                TapGesture().onEnded {
                    if editing == .opensPanel {
                        model.beginAddressEditing()
                    } else if !focused {
                        focused = true
                    }
                })
            .contextMenu {
                // The field's own text menu serves while it is edited.
                if !focused { contextMenuItems }
            }
            if showsClear {
                clearButton
            }
            if showsMicrophone && (!showsClear || editing == .inPanel) {
                VoiceMicButton(voice: voice) {
                    // The field keeps its focus while listening, so the list stays.
                    focused = true
                    voice.toggle()
                }
            }
            if icons.showsPlaylistAdd { playlistButton }
            if icons.showsReload {
                Button {
                    model.reloadOrStop()
                } label: {
                    Image(systemName: model.isLoading ? "xmark" : "arrow.clockwise")
                        .font(.system(size: iconSize, weight: iconWeight))
                        .frame(width: 22, height: 22)
                        .contentShape(.rect)
                }
                .buttonStyle(.borderless)
                .foregroundStyle(.primary)
                .fixedSize()
                .help(model.isLoading ? t("Stop") : t("Reload"))
                .accessibilityLabel(model.isLoading ? t("Stop") : t("Reload"))
            }
        }
        .padding(.horizontal, 12)
        .frame(height: height)
        .overlay {
            if showsElidedAddress && collapsesToHost { centredHost }
        }
        .background {
            if style == .filled {
                Capsule().fill(Color.primary.opacity(0.07))
            }
        }
        .glassEffect(fieldGlass, in: .capsule)
        .glassEffectID(glassID ?? "address-field", in: glassNamespace ?? ownNamespace)
        .privateBarAppearance(model.showsPrivateChrome)
        .overlay {
            if style != .bare {
                Capsule().strokeBorder(Color.accentColor.opacity(focused ? 0.5 : 0), lineWidth: 3)
            }
        }
        .frame(minWidth: minFieldWidth, idealWidth: idealFieldWidth, maxWidth: maxFieldWidth)
    }

    /// The capsule's glass: none inside a bar that is glass already; black for a private tab.
    private var fieldGlass: Glass {
        guard style == .glass else { return Glass.identity }
        #if os(iOS)
            return PrivateGlass.glass(isPrivate: model.showsPrivateChrome, interactive: true)
        #else
            return PrivateGlass.glass(isPrivate: model.showsPrivateChrome)
        #endif
    }

    private var minFieldWidth: CGFloat? { fillsWidth ? nil : (width ?? 240) }
    private var idealFieldWidth: CGFloat? { fillsWidth ? preferredWidth : (width ?? 520) }
    private var maxFieldWidth: CGFloat? { fillsWidth ? CGFloat.infinity : (width ?? 680) }

    public var body: some View {
        chrome
        .onGeometryChange(for: CGRect.self) { proxy in
            proxy.frame(in: .global)
        } action: { frame in
            reportsFrame?(frame)
        }
        .onChange(of: model.addressFocusRequest) {
            if editing == .opensPanel {
                model.beginAddressEditing()
            } else {
                focused = true
            }
        }
        .task {
            // The panel's field takes the focus as it appears (it must be on screen first).
            guard editing == .inPanel else { return }
            try? await Task.sleep(nanoseconds: 50_000_000)
            if !Task.isCancelled { focused = true }
        }
        .onChange(of: focused) {
            if focused {
                model.isEditingAddress = true
            } else {
                // Let a click on a suggestion land before the panel closes. Listening keeps the
                // list: the system's permission prompt takes the focus for a moment.
                Task { @MainActor in
                    try? await Task.sleep(nanoseconds: 200_000_000)
                    if !focused && voice.state == .idle { model.endEditing() }
                }
            }
        }
        .onChange(of: model.isEditingAddress) {
            // A suggestion or a submitted search ended the editing: the keyboard goes too.
            if !model.isEditingAddress && focused { focused = false }
        }
        .onChange(of: focused) {
            if !focused {
                shownCompletion = nil
            } else {
                selectWholeAddress()
            }
        }
        .onAppear { configureVoice() }
        .onChange(of: model.addressBar) { configureVoice() }
        .onChange(of: voice.state) {
            // Listening ended without a search (nothing heard): the editing ends too.
            if voice.state == .idle && !focused && model.isEditingAddress { model.endEditing() }
        }
        .onChange(of: voice.problem) {
            guard let problem = voice.problem else { return }
            voice.problem = nil
            switch problem {
            case .microphoneDenied:
                model.errorMessage = t("Microphone access is off for Axion. Turn it on in the Privacy & Security settings.")
            case .speechDenied:
                model.errorMessage = t("Speech recognition is off for Axion. Turn it on in the Privacy & Security settings.")
            case .unavailable:
                model.errorMessage = t("Voice search is not available right now.")
            }
        }
        .onDisappear { voice.cancel() }
        #if os(macOS)
            .onExitCommand {
                focused = false
                model.endEditing()
            }
        #endif
    }

    /// The Mac toolbar's field elides a long address in the middle while it is not being edited
    /// (a text field would only clip it), so Reload keeps its place at the end.
    private var showsElidedAddress: Bool {
        if editing == .opensPanel { return !model.addressText.isEmpty }
        return (showsReload || collapsesToHost) && !focused && !model.addressText.isEmpty
    }

    /// The placeholder is drawn only while the field is empty and not focused.
    private var showsPlaceholder: Bool {
        model.addressText.isEmpty && (!focused || editing == .opensPanel)
    }

    /// The microphone: while the field is edited, or while listening.
    private var showsMicrophone: Bool {
        model.addressBar.voiceInput && (focused || voice.state != .idle)
    }

    /// While the field has text it is edited: the clear button replaces the microphone.
    private var showsClear: Bool {
        focused && !model.addressText.isEmpty && voice.state == .idle
    }

    /// Empties the field and keeps its focus (and the keyboard).
    private var clearButton: some View {
        Button {
            shownCompletion = nil
            model.addressText = ""
            model.addressEdited()
            focused = true
        } label: {
            Image(systemName: "xmark.circle.fill")
                .font(.system(size: iconSize, weight: iconWeight))
                .frame(width: 22, height: 22)
                .contentShape(.rect)
        }
        .buttonStyle(.plain)
        .foregroundStyle(.secondary)
        .fixedSize()
        .help(t("Clear"))
        .accessibilityLabel(t("Clear"))
    }

    /// What the lock, the speaker and the buttons at the right take of the field's width (with
    /// the field's side padding and a gap), so the centred host never runs under them.
    private var leadingReserve: CGFloat {
        let speaker: CGFloat = icons.speaker == nil ? 0 : 30
        return 12 + 22 + 6 + speaker
    }

    private var trailingReserve: CGFloat {
        var width: CGFloat = 12
        if icons.showsPlaylistAdd { width += 30 }
        if icons.showsReload { width += 28 }
        return width
    }

    /// The site's icon and name, centred in the whole field; it moves aside only as far as the
    /// buttons at an end need (`AddressLabelPlacement`).
    private var centredHost: some View {
        let url = model.selectedTab?.page.url
        return CentredAddressLayout(leadingReserve: leadingReserve, trailingReserve: trailingReserve) {
            HStack(spacing: 6) {
                if url != nil {
                    FaviconView(url: url, size: 16, isPrivate: model.selectedTab?.isPrivate == true)
                }
                Text(collapsedText)
                    .lineLimit(1)
                    .truncationMode(.middle)
            }
        }
        // The touch goes through to the text field below.
        .allowsHitTesting(false)
        .accessibilityHidden(true)
    }

    /// Hands the settings and the language to the voice controller and routes its text.
    private func configureVoice() {
        voice.silence = model.addressBar.voiceSilence
        voice.startTimeout = model.addressBar.voiceStartTimeout
        voice.locale = Locale(identifier: t.language)
        voice.onText = { [model] text in
            model.isEditingAddress = true
            model.addressText = text
            model.addressEdited()
        }
        voice.onSubmit = { [model] text in
            model.addressText = text
            model.submitAddress()
        }
    }

    /// The site's name for the collapsed field (the whole address for a page without a host).
    private var collapsedText: String {
        guard collapsesToHost else { return model.addressText }
        let host = AddressInput.displayHost(of: model.selectedTab?.page.url)
        return host.isEmpty ? model.addressText : host
    }

    private var elidedAddress: some View {
        Text(collapsedText)
            .lineLimit(1)
            .truncationMode(.middle)
            .frame(maxWidth: .infinity, alignment: collapsesToHost ? .center : .leading)
            // The touch goes through to the text field below.
            .allowsHitTesting(false)
            .accessibilityHidden(true)
    }

    /// The address field's menu (long press, right click) while it is not edited: Paste and Go,
    /// Copy Address, and what the desktop's address menu has for the page (Bookmark, Reading
    /// List, Playlist).
    @ViewBuilder
    private var contextMenuItems: some View {
        let plan = AddressMenuPlan.make(hasPasteboardText: pasteboardHasText(), pageURL: model.selectedTab?.page.url)
        if model.addressBar.voiceInput {
            Button {
                focused = true
                voice.toggle()
            } label: {
                Label(t("Voice Search"), systemImage: "mic")
            }
        }
        if let tab = model.selectedTab {
            if !tab.isPrivate, !tab.isPinned {
                Menu {
                    Button(t("New Group")) { model.moveTabToNewGroup(tab.id) }
                    ForEach(model.groups) { group in
                        Button(group.name) { model.moveTab(tab.id, toGroup: group.id) }
                    }
                } label: {
                    Label(t("Move to Tab Group"), systemImage: "square.grid.2x2")
                }
            }
            Divider()
            Button(role: .destructive) {
                model.closeOtherTabs(tab.id)
            } label: {
                Label(t("Close Other Tabs"), systemImage: "xmark.square")
            }
            Button(role: .destructive) {
                model.close(tab.id)
            } label: {
                Label(t("Close Tab"), systemImage: "xmark")
            }
            if !tab.isPrivate, let link = plan.link {
                Button {
                    model.newPrivateTab(url: link)
                    model.close(tab.id)
                } label: {
                    Label(t("Open in Private Tab"), systemImage: "hand.raised")
                }
            }
            Divider()
        }
        PageTranslationMenuItems(controller: model.translation)
        Button {
            if let text = pasteboardString() { model.search(text.trimmingCharacters(in: .whitespacesAndNewlines)) }
        } label: {
            Label(t("Paste and Go"), systemImage: "doc.on.clipboard")
        }
        .disabled(!plan.canPaste)
        if let link = plan.link {
            Button {
                copyTextToPasteboard(link.absoluteString)
            } label: {
                Label(t("Copy Address"), systemImage: "link")
            }
            ShareLink(item: link) {
                Label(t("Share"), systemImage: "square.and.arrow.up")
            }
            Divider()
            Button {
                model.beginAddBookmark()
            } label: {
                Label(t("Add Bookmark"), systemImage: "book")
            }
            .disabled(!model.canAddBookmark)
            Button {
                model.addSelectedToReadingList()
            } label: {
                Label(t("Add to Reading List"), systemImage: "eyeglasses")
            }
            .disabled(!model.canAddSelectedToReadingList)
            if model.canAddSelectedToPlaylist {
                Button {
                    addToPlaylist()
                } label: {
                    Label(t("Add to Playlist"), systemImage: "text.badge.plus")
                }
            }
        }
    }

    /// Whether the pasteboard holds text, without reading it (no paste prompt on iOS).
    private func pasteboardHasText() -> Bool {
        #if os(macOS)
            NSPasteboard.general.availableType(from: [.string]) != nil
        #else
            UIPasteboard.general.hasStrings
        #endif
    }

    /// Read only when the user taps Paste and Go.
    private func pasteboardString() -> String? {
        #if os(macOS)
            NSPasteboard.general.string(forType: .string)
        #else
            UIPasteboard.general.string
        #endif
    }

    /// The size of the field's buttons: the field's text size (17 pt on touch screens).
    private var iconSize: CGFloat {
        #if os(macOS)
            return 14
        #else
            // iPad (regular width): smaller than the iPhone's 17 pt.
            return sizeClass == .regular ? 15 : 17
        #endif
    }

    /// The buttons' weight: lighter on the iPad.
    private var iconWeight: Font.Weight {
        #if os(macOS)
            return .regular
        #else
            return sizeClass == .regular ? .light : .regular
        #endif
    }

    /// Which buttons the field shows now.
    private var icons: AddressFieldIcons {
        AddressFieldIcons.make(
            page: model.selectedTab?.page ?? PageState(), isStartPage: model.selectedTab?.isStartPage != false,
            editing: focused, showsAudioIndicator: model.showsAudioIndicator,
            canAddToPlaylist: model.canAddSelectedToPlaylist, inPlaylist: model.isSelectedPageInPlaylist,
            reloadAvailable: showsReload && model.canReload)
    }

    /// The speaker of a tab that plays sound: tap to mute or unmute it. The symbol swaps with a
    /// replace effect between playing and muted; while it plays it stays plain (no moving waves).
    private func speakerButton(_ speaker: AddressFieldIcons.Speaker) -> some View {
        Button {
            if let id = model.selectedTabID { model.toggleMute(id) }
        } label: {
            Image(systemName: speaker.symbol)
                .font(.system(size: iconSize, weight: iconWeight))
                .contentTransition(.symbolEffect(.replace))
                .frame(width: 24, height: 24)
                .contentShape(.rect)
        }
        .buttonStyle(.plain)
        .foregroundStyle(.primary)
        .fixedSize()
        .help(speaker == .muted ? t("Unmute Tab") : t("Mute Tab"))
        .accessibilityLabel(speaker == .muted ? t("Unmute Tab") : t("Mute Tab"))
    }

    /// "Add to Playlist" for the video on the page; the symbol morphs into a checkmark.
    private var playlistButton: some View {
        Button {
            addToPlaylist()
        } label: {
            Image(systemName: icons.playlistSymbol)
                .font(.system(size: iconSize, weight: iconWeight))
                .contentTransition(.symbolEffect(.replace))
                .symbolEffect(.bounce, value: model.playlistAddCount)
                .frame(width: 24, height: 24)
                .contentShape(.rect)
        }
        .buttonStyle(.plain)
        .foregroundStyle(.primary)
        .fixedSize()
        .help(t("Add to Playlist"))
        .accessibilityLabel(t("Add to Playlist"))
        .popover(isPresented: $showsPlaylistPicker) {
            PlaylistMediaPicker(candidates: model.selectedPlaylistCandidates) { media in
                showsPlaylistPicker = false
                model.addSelectedToPlaylist(media)
            }
            .presentationCompactAdaptation(.sheet)
        }
    }

    /// One video on the page goes on the Playlist at once; with several the list asks which.
    private func addToPlaylist() {
        if model.selectedPlaylistCandidates.count > 1 {
            showsPlaylistPicker = true
        } else {
            model.addSelectedToPlaylist()
        }
    }

    /// On focus the whole address is shown and selected (Safari): typing replaces it, copying
    /// takes it. Done on the next turn, after the field placed its caret for the tap.
    private func selectWholeAddress() {
        // Twice: the tap's own caret placement can land after the first selection (iPad).
        Task { @MainActor in
            for delay: UInt64 in [0, 80_000_000] {
                if delay > 0 { try? await Task.sleep(nanoseconds: delay) }
                guard focused, !model.addressTyped else { return }
                let text = model.addressText
                guard !text.isEmpty else { return }
                selection = TextSelection(range: text.startIndex..<text.endIndex)
            }
        }
    }

    /// Puts the model's inline completion into the field, its added part selected, so the next
    /// key replaces it and Backspace removes it.
    private func applyCompletion() {
        let typed = model.addressText
        guard let full = model.inlineCompletion, full.count > typed.count, full.hasPrefix(typed) else { return }
        shownCompletion = ShownCompletion(typed: typed, shown: full)
        model.completionApplied(typed: typed)
        model.addressText = full
        selectCompletion(typed: typed, full: full)
    }

    /// Selects the completion's added part. The selection follows the text change on the next
    /// turn (the field resets it first), and once more a moment later, because the iPad's field
    /// can put its caret at the end after the first one. A newer key or a completion the user took
    /// is left alone, so a stale selection never lands on newer text.
    private func selectCompletion(typed: String, full: String) {
        let start = full.index(full.startIndex, offsetBy: typed.count)
        Task { @MainActor in
            for delay: UInt64 in [0, 80_000_000] {
                if delay > 0 { try? await Task.sleep(nanoseconds: delay) }
                guard focused, let current = shownCompletion, current.shown == full, current.typed == typed,
                    !current.accepted, model.addressText == full
                else { return }
                selection = TextSelection(range: start..<full.endIndex)
            }
        }
    }

    /// The user typed `text` (`forward`: at the end, so it may complete): the model searches it
    /// and the field shows its completion, if any.
    private func userTyped(_ text: String, forward: Bool) {
        if model.addressText != text { model.addressText = text }
        model.isEditingAddress = true
        model.addressEdited(allowCompletion: forward)
        applyCompletion()
    }

    /// The field moved its selection (the user, or the field itself after a text change). Read
    /// on the next turn: a key's caret move can come before its text change, and that key is
    /// handled by the text change.
    private func selectionChanged(_ new: TextSelection?) {
        selection = new
        guard let current = shownCompletion, !current.accepted else { return }
        Task { @MainActor in
            guard let latest = shownCompletion, latest == current, model.addressText == latest.shown,
                let selection, case .selection(let range) = selection.indices
            else { return }
            let text = latest.shown
            guard range.upperBound <= text.endIndex else { return }
            let accepts = InlineCompletion.selectionAccepts(
                typedLength: latest.typed.utf16.count, shownLength: text.utf16.count,
                lower: range.lowerBound.utf16Offset(in: text), upper: range.upperBound.utf16Offset(in: text))
            if accepts { shownCompletion?.accepted = true }
        }
    }

    /// Right Arrow (or End) on a hardware keyboard takes the completion: the next key appends.
    private func acceptCompletion() -> KeyPress.Result {
        if shownCompletion != nil, model.addressText == shownCompletion?.shown {
            shownCompletion?.accepted = true
        }
        return .ignored
    }

    /// The field's selection; its own changes are read by `selectionChanged`.
    private var selectionBinding: Binding<TextSelection?> {
        Binding(get: { selection }, set: { selectionChanged($0) })
    }

    private var editor: some View {
        TextField("", text: $model.addressText, selection: selectionBinding)
            .textFieldStyle(.plain)
                    .multilineTextAlignment(.leading)
            .focused($focused)
            #if os(iOS)
                .keyboardType(.webSearch)
                .textInputAutocapitalization(.never)
                .autocorrectionDisabled()
                .submitLabel(.go)
            #endif
            .onSubmit {
                model.submitAddress()
                focused = false
            }
            #if os(iOS)
                // A hardware keyboard's Escape ends the editing (the Mac has `onExitCommand`).
                .onKeyPress(.escape) {
                    focused = false
                    model.endEditing()
                    return .handled
                }
            #endif
            .onKeyPress(.rightArrow) { acceptCompletion() }
            .onKeyPress(.end) { acceptCompletion() }
            .onChange(of: model.addressText) { _, text in
                // Only typing searches; page loads also change the text. A value the field has
                // moved on from already (the completion replaced it) is not read.
                guard focused, text == model.addressText else { return }
                if let current = shownCompletion {
                    let edit = InlineCompletion.edit(
                        typed: current.typed, shown: current.shown, accepted: current.accepted, text: text)
                    switch edit {
                    case .unchanged:
                        return
                    case .removed(let typed):
                        shownCompletion = nil
                        model.completionRemoved()
                        if model.addressText != typed { model.addressText = typed }
                    case .typed(let typed, let forward):
                        shownCompletion = nil
                        userTyped(typed, forward: forward)
                    }
                    return
                }
                // A text the model took already (voice input, a recent search) is not a new
                // keystroke.
                if text == model.lastTypedText { return }
                userTyped(text, forward: true)
            }
            .accessibilityLabel(t("Search or enter website name"))
    }

    /// The lock (or globe) of a web page opens the Shields panel; the magnifier is just an icon.
    @ViewBuilder
    private var leadingIcon: some View {
        let icon = Image(systemName: leadingSymbol)
            .foregroundStyle(.primary)
            .font(.system(size: iconSize, weight: iconWeight))
            .frame(width: 22)
        if opensShields {
            Button {
                showsShields = true
            } label: {
                icon.frame(width: 26, height: max(24, height - 8)).contentShape(.rect)
            }
            .buttonStyle(.plain)
            .frame(width: 22)
            .popover(isPresented: $showsShields) {
                ShieldsPanel(model: model, openSettings: openSettings)
            }
            .accessibilityLabel(t("Shields on This Website"))
        } else {
            icon
        }
    }

    private var opensShields: Bool {
        !focused && model.shields.isAvailable && ShieldsPanelLogic.canConfigure(model.selectedTab?.page.url)
    }

    private var leadingSymbol: String {
        if focused || model.selectedTab?.isStartPage != false { return "magnifyingglass" }
        return model.selectedTab?.page.url?.scheme == "https" ? "lock.fill" : "globe"
    }
}

/// Centres its one subview in the whole field, moved aside only as far as the reserved ends need.
struct CentredAddressLayout: Layout {
    let leadingReserve: CGFloat
    let trailingReserve: CGFloat

    func sizeThatFits(proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) -> CGSize {
        let height = subviews.first?.sizeThatFits(.unspecified).height ?? 0
        return CGSize(width: proposal.width ?? 0, height: height)
    }

    func placeSubviews(in bounds: CGRect, proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) {
        guard let label = subviews.first else { return }
        let natural = label.sizeThatFits(.unspecified).width
        let place = AddressLabelPlacement.make(
            fieldWidth: bounds.width, labelWidth: natural, leading: leadingReserve, trailing: trailingReserve)
        label.place(
            at: CGPoint(x: bounds.minX + place.x, y: bounds.midY), anchor: .leading,
            proposal: ProposedViewSize(width: place.width, height: bounds.height))
    }
}

/// The microphone button of a text field: tap to speak, tap again to stop. Reusable for any
/// field (the address field, a start page search field): give it a controller whose `onText`
/// and `onSubmit` fill and submit that field, and call `voice.toggle()` from `action`.
public struct VoiceMicButton: View {
    let voice: VoiceInputController
    let action: () -> Void
    @Environment(\.localizer) private var t

    public init(voice: VoiceInputController, action: @escaping () -> Void) {
        self.voice = voice
        self.action = action
    }

    public var body: some View {
        let listening = voice.state == .listening
        Button(action: action) {
            Image(systemName: listening ? "mic.fill" : "mic")
                .imageScale(.small)
                .symbolEffect(.pulse, isActive: listening)
                .frame(width: 20, height: 20)
                .contentShape(.rect)
        }
        .buttonStyle(.borderless)
        .foregroundStyle(listening ? Color.red : Color.secondary)
        .fixedSize()
        .help(listening ? t("Stop Listening") : t("Voice Search"))
        .accessibilityLabel(listening ? t("Stop Listening") : t("Voice Search"))
    }
}

/// The suggestion list of the address field: what the user searched for, the sites visited and
/// the core's "search everything" hits (`SuggestionPlan`). Site rows show the site's real icon;
/// only pure search rows have a magnifier.
public struct SuggestionsPanel: View {
    /// Where the list is shown.
    public enum Style: Sendable {
        /// A glass card under the Mac toolbar's or the iPad's field.
        case popover
        /// The whole area above the keyboard (the iPhone, where the field is at the bottom).
        case fullScreen
        /// The rows only, under the field row of the iPad's address panel (`PadAddressPanel`
        /// draws the glass and scrolls them), with Safari's section titles.
        case panel
    }

    let model: BrowserModel
    let style: Style
    /// `.fullScreen`: how much of the bottom the field's bar covers; the rows end above it.
    let bottomClearance: CGFloat
    @Environment(\.localizer) private var t

    public init(model: BrowserModel, style: Style = .popover, bottomClearance: CGFloat = 0) {
        self.model = model
        self.style = style
        self.bottomClearance = bottomClearance
    }

    public var body: some View {
        let plan = model.suggestionPlan
        switch style {
        case .popover:
            VStack(alignment: .leading, spacing: 2) {
                sections(plan)
            }
            .padding(8)
            .frame(maxWidth: 560, alignment: .leading)
            .glassEffect(.regular, in: .rect(cornerRadius: 14))
        case .fullScreen:
            ScrollView {
                VStack(alignment: .leading, spacing: 2) {
                    sections(plan)
                }
                .padding(.horizontal, 12)
                .padding(.vertical, 8)
            }
            .scrollDismissesKeyboard(.never)
            .safeAreaPadding(.bottom, bottomClearance)
            .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .top)
            // Opaque over the whole screen, behind the keyboard and the bar too (the page must
            // not show through).
            .background {
                Rectangle().fill(.background).ignoresSafeArea()
            }
        case .panel:
            VStack(alignment: .leading, spacing: 2) {
                sections(plan)
            }
            .padding(.horizontal, 10)
            .padding(.bottom, 10)
            .frame(maxWidth: .infinity, alignment: .leading)
        }
    }

    /// The full-screen list (the iPhone) has big rows for a finger: taller, larger icons and text.
    /// The iPad's panel sits between the two: rows for a finger, at the body text size.
    private var roomy: Bool { style != .popover }
    private var rowIcon: CGFloat {
        switch style {
        case .popover: return 16
        case .fullScreen: return 28
        case .panel: return 24
        }
    }
    private var rowPadding: CGFloat {
        switch style {
        case .popover: return 4
        case .fullScreen: return 13
        case .panel: return 9
        }
    }
    private var rowFont: Font { style == .fullScreen ? .title3 : .body }
    private var rowDetailFont: Font { style == .popover ? .caption : .subheadline }

    @ViewBuilder
    private func sections(_ plan: SuggestionPlan) -> some View {
        ForEach(plan.sections) { section in
            header(for: section.kind)
            ForEach(section.rows) { row in
                rowView(row, isTopHit: section.kind == .topHit)
            }
        }
    }

    @ViewBuilder
    private func header(for kind: SuggestionPlan.Kind) -> some View {
        switch kind {
        case .recentSearches:
            HStack {
                headerText(t("Recent Searches"))
                Spacer(minLength: 0)
                // "Clear All" belongs to the remembered searches, not to the matches of typing.
                if !model.addressTyped {
                    Button(t("Clear All")) { model.clearRecentSearches() }
                        .buttonStyle(.plain)
                        .font(.caption.weight(.semibold))
                        .foregroundStyle(Color.accentColor)
                        .padding(.horizontal, 8)
                        .padding(.top, 6)
                }
            }
        case .searchFor: EmptyView()
        // The iPad's panel titles these two sections as Safari does; elsewhere they have none.
        case .searchSuggestions:
            if style == .panel { headerText(t("Search Suggestions")) }
        case .mixed:
            if style == .panel { headerText(t("Bookmarks, History and Tabs")) }
        case .topHit:
            if style != .panel { headerText(t("Top Hit")) }
        case .recentlyVisited: headerText(t("Recently Visited"))
        }
    }

    private func headerText(_ title: String) -> some View {
        Text(title)
            .font(.caption.weight(.semibold))
            .foregroundStyle(.secondary)
            .padding(.horizontal, 8)
            .padding(.top, 6)
    }

    @ViewBuilder
    private func rowView(_ row: SuggestionPlan.Row, isTopHit: Bool) -> some View {
        switch row {
        case .recentSearch(let query):
            searchWithArrow(query)
        case .engineSuggestion(let query):
            searchWithArrow(query)
        case .search(let query):
            searchRow(
                t("Search for “{query}”").replacingOccurrences(of: "{query}", with: query),
                systemImage: "magnifyingglass"
            ) { model.search(query) }
        case .site(let hit):
            siteRow(hit, isTopHit: isTopHit)
        case .open(let text):
            searchRow(text, systemImage: "globe") { model.search(text) }
        case .tab(let tab):
            tabRow(tab)
        }
    }

    /// A search with an arrow that puts it into the field to edit it (a recent search, or a
    /// suggestion of the search engine).
    private func searchWithArrow(_ query: String) -> some View {
        HStack(spacing: 0) {
            searchRow(query, systemImage: "magnifyingglass") { model.search(query) }
            Button {
                model.useInField(query)
            } label: {
                Image(systemName: "arrow.up.left")
                    .imageScale(.small)
                    .foregroundStyle(.secondary)
                    .frame(width: roomy ? 52 : 36, height: roomy ? 48 : 32)
                    .contentShape(.rect)
            }
            .buttonStyle(.plain)
            .accessibilityLabel(t("Edit Search"))
        }
    }

    /// An open tab: its icon, title and site, and "Switch to Tab" at the end.
    private func tabRow(_ tab: SuggestionPlan.OpenTab) -> some View {
        Button {
            model.switchToTab(tab.id)
        } label: {
            HStack(spacing: 8) {
                FaviconView(url: URL(string: tab.url), size: rowIcon, isPrivate: model.selectedTab?.isPrivate == true)
                VStack(alignment: .leading, spacing: 1) {
                    Text(tab.displayTitle).font(rowFont).lineLimit(1)
                    Text(SiteKey.label(of: tab.url))
                        .font(rowDetailFont)
                        .lineLimit(1)
                        .foregroundStyle(.secondary)
                }
                Spacer(minLength: 8)
                Label(t("Switch to Tab"), systemImage: "rectangle.on.rectangle")
                    .labelStyle(.titleAndIcon)
                    .font(.caption)
                    .foregroundStyle(.secondary)
                    .lineLimit(1)
            }
            .padding(.horizontal, 8)
            .padding(.vertical, rowPadding)
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
    }

    /// A pure search row: a magnifier, the text.
    private func searchRow(_ title: String, systemImage: String, action: @escaping () -> Void) -> some View {
        Button(action: action) {
            HStack(spacing: 8) {
                Image(systemName: systemImage)
                    .foregroundStyle(.secondary)
                    .frame(width: rowIcon, height: rowIcon)
                Text(title).font(rowFont).lineLimit(1)
                Spacer(minLength: 0)
            }
            .padding(.horizontal, 8)
            .padding(.vertical, style == .popover ? 6 : rowPadding)
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
    }

    /// A site row. The Top Hit is the big one: a larger icon, the title and the site's name; in
    /// the popover it is filled with the accent colour.
    private func siteRow(_ hit: SearchResult, isTopHit: Bool) -> some View {
        let highlighted = isTopHit && style == .popover
        let iconSize: CGFloat = isTopHit ? (style == .fullScreen ? 36 : style == .panel ? 32 : 28) : rowIcon
        // A visited site is one row: its name, not the address of one of its pages.
        let detail = hit.kind == .history || isTopHit ? SiteKey.label(of: hit.url) : hit.url
        let detailColor = highlighted ? Color.white.opacity(0.8) : Color.secondary
        return Button {
            model.open(hit)
        } label: {
            HStack(spacing: isTopHit ? 12 : 8) {
                FaviconView(address: hit.url, size: iconSize)
                VStack(alignment: .leading, spacing: 1) {
                    Text(hit.displayTitle)
                        .font(isTopHit ? rowFont.weight(.semibold) : rowFont)
                        .lineLimit(1)
                    Text(detail)
                        .font(rowDetailFont)
                        .lineLimit(1)
                        .truncationMode(.middle)
                        .foregroundStyle(detailColor)
                }
                Spacer(minLength: 0)
            }
            .padding(.horizontal, 8)
            .padding(.vertical, isTopHit ? (style == .fullScreen ? 14 : style == .panel ? 10 : 8) : rowPadding)
            .foregroundStyle(highlighted ? Color.white : Color.primary)
            .background(topHitBackground(highlighted))
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
    }

    private func topHitBackground(_ highlighted: Bool) -> some View {
        RoundedRectangle(cornerRadius: 8, style: .continuous)
            .fill(highlighted ? Color.accentColor : Color.clear)
    }
}
