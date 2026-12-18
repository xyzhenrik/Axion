#if os(macOS)
    import AxionKit
    import SwiftUI

    /// The toolbar edit mode's tray, under the toolbar (the desktop's tray): the whole layout as a
    /// row (left zone, the address field, right zone) whose items can be dragged to reorder, moved
    /// with the context menu or removed with their red minus; and the palette of every item that
    /// is not on the toolbar, to click (added at the end of the right zone) or drag into the row.
    /// Dropping a toolbar item on the palette removes it. "Done" or Esc leaves; every change is
    /// saved as it happens (`[toolbar]`, the desktop's keys).
    public struct ToolbarEditTray: View {
        let toolbar: ToolbarModel
        @Environment(\.localizer) private var t

        public init(toolbar: ToolbarModel) {
            self.toolbar = toolbar
        }

        public var body: some View {
            VStack(alignment: .leading, spacing: 10) {
                header
                layoutRow
                palette
            }
            .padding(14)
            .glassEffect(.regular, in: .rect(cornerRadius: 22))
            .padding(.horizontal, 16)
            .padding(.vertical, 8)
            .onExitCommand { toolbar.endEditing() }
        }

        private var header: some View {
            HStack(spacing: 10) {
                Text(t("Drag items into the toolbar, or drag them here to remove them."))
                    .font(.callout)
                    .foregroundStyle(.secondary)
                Spacer(minLength: 8)
                Toggle(
                    t("Downloads"),
                    isOn: Binding(
                        get: { toolbar.layout.alwaysShowDownloads },
                        set: { toolbar.setAlwaysShowDownloads($0) })
                )
                .toggleStyle(.checkbox)
                .help(t("Your downloads, while there are any."))
                Button(t("Reset to Default")) { toolbar.resetToDefault() }
                Button(t("Done")) { toolbar.endEditing() }
                    .buttonStyle(.borderedProminent)
                    .keyboardShortcut(.defaultAction)
            }
        }

        // MARK: The layout row

        private var layoutRow: some View {
            ScrollView(.horizontal, showsIndicators: false) {
                HStack(spacing: 8) {
                    ForEach(toolbar.layout.editorEntries(.left)) { entry in
                        entryView(entry)
                    }
                    addressPlaceholder
                    ForEach(toolbar.layout.editorEntries(.right)) { entry in
                        entryView(entry)
                    }
                    endTarget
                }
                .padding(.vertical, 6)
                .padding(.horizontal, 2)
            }
        }

        @ViewBuilder
        private func entryView(_ entry: ToolbarEditorEntry) -> some View {
            if entry.isPill {
                HStack(spacing: 2) {
                    ForEach(entry.cells) { cell in chip(cell) }
                }
                .padding(2)
                .background(Capsule().fill(.quaternary))
            } else {
                ForEach(entry.cells) { cell in chip(cell) }
            }
        }

        private func chip(_ cell: ToolbarRenderCell) -> some View {
            let info = cell.item.info
            let available = cell.item.isAvailableOnMac
            return ToolbarChipView(item: cell.item, showsLabel: false)
                .opacity(available ? 1 : 0.4)
                .overlay(alignment: .topLeading) {
                    ToolbarRemoveBadge(name: t(info.label)) { toolbar.removeSlot(cell.slot) }
                        .offset(x: -4, y: -4)
                }
                .toolbarWiggle(seed: cell.slot)
                .help(available ? t(info.label) : t("Not available on the Mac yet"))
                .draggable(ToolbarDrag.slot(cell.slot).text)
                .dropDestination(for: String.self) { texts, _ in
                    drop(texts, beforeSlot: cell.slot)
                }
                .contextMenu { chipMenu(cell) }
        }

        @ViewBuilder
        private func chipMenu(_ cell: ToolbarRenderCell) -> some View {
            Button(t("Move Left")) { toolbar.moveSlot(cell.slot, up: true) }
            Button(t("Move Right")) { toolbar.moveSlot(cell.slot, up: false) }
            if toolbar.layout.canTogglePill(cell.slot) {
                Button(t("Group with Neighbor")) { toolbar.togglePill(cell.slot) }
            }
            Divider()
            Button(t("Hide Button"), role: .destructive) { toolbar.removeSlot(cell.slot) }
        }

        /// The address field: fixed in the middle, never dragged or removed. Dropping on it puts the
        /// item at the end of the left zone.
        private var addressPlaceholder: some View {
            HStack(spacing: 6) {
                Image(systemName: "magnifyingglass")
                Text(t("Search or enter website name"))
                    .lineLimit(1)
            }
            .font(.callout)
            .foregroundStyle(.secondary)
            .padding(.horizontal, 14)
            .frame(width: 230, height: 28)
            .background(Capsule().strokeBorder(.secondary.opacity(0.5), lineWidth: 1))
            .dropDestination(for: String.self) { texts, _ in
                drop(texts, beforeSlot: nil, zone: .left)
            }
        }

        /// The end of the right zone.
        private var endTarget: some View {
            RoundedRectangle(cornerRadius: 8, style: .continuous)
                .strokeBorder(.secondary.opacity(0.4), style: StrokeStyle(lineWidth: 1, dash: [3, 3]))
                .frame(width: 36, height: 28)
                .dropDestination(for: String.self) { texts, _ in
                    drop(texts, beforeSlot: nil, zone: .right)
                }
        }

        private func drop(_ texts: [String], beforeSlot slot: Int?, zone: ToolbarZone = .right) -> Bool {
            guard let text = texts.first, let drag = ToolbarDrag(text: text) else { return false }
            return toolbar.drop(drag, beforeSlot: slot, endOf: zone)
        }

        // MARK: The palette

        private var palette: some View {
            let choices = ToolbarChoice.choices(for: toolbar.layout)
            return VStack(alignment: .leading, spacing: 8) {
                ForEach(ToolbarPaletteGroup.allCases, id: \.self) { group in
                    let members = choices.filter { $0.group == group }
                    if !members.isEmpty {
                        VStack(alignment: .leading, spacing: 4) {
                            Text(t(group.title))
                                .font(.caption.weight(.semibold))
                                .foregroundStyle(.secondary)
                            LazyVGrid(
                                columns: [GridItem(.adaptive(minimum: 150, maximum: 220), spacing: 6)],
                                alignment: .leading, spacing: 6
                            ) {
                                ForEach(members, id: \.label) { choice in
                                    paletteChip(choice)
                                }
                            }
                        }
                    }
                }
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            .contentShape(Rectangle())
            // Letting a toolbar item go over the palette removes it.
            .dropDestination(for: String.self) { texts, _ in
                guard let text = texts.first, case .slot(let index)? = ToolbarDrag(text: text) else {
                    return false
                }
                toolbar.removeSlot(index)
                return true
            }
        }

        private func paletteChip(_ choice: ToolbarChoice) -> some View {
            Button {
                toolbar.add(choice.entry)
            } label: {
                HStack(spacing: 6) {
                    Image(systemName: choice.symbol)
                        .frame(width: 18)
                    Text(t(choice.label))
                        .lineLimit(1)
                    Spacer(minLength: 0)
                }
                .padding(.horizontal, 8)
                .padding(.vertical, 5)
                .background(RoundedRectangle(cornerRadius: 8, style: .continuous).fill(.quaternary))
                .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .help(t(choice.description))
            .draggable(ToolbarDrag.add(choice.entry).text)
        }
    }

    /// An item's icon as a chip (the layout row's cells).
    struct ToolbarChipView: View {
        let item: ToolbarItemID
        let showsLabel: Bool
        @Environment(\.localizer) private var t

        var body: some View {
            HStack(spacing: 5) {
                Image(systemName: item.info.symbol)
                    .font(.system(size: 13, weight: .medium))
                if showsLabel {
                    Text(t(item.info.label))
                }
            }
            .frame(minWidth: 28, minHeight: 26)
            .padding(.horizontal, 4)
            .background(Capsule().fill(.thinMaterial))
        }
    }
#endif
