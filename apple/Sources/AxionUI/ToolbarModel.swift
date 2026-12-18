import AxionKit
import Foundation
import Observation

/// The Mac toolbar's layout and its edit mode. The layout is `[toolbar]` of `config.toml`, the
/// same keys the desktop browser reads (order, capsules, spaces, `always_show_downloads`), read
/// and saved through the core. Every change applies and is saved as it happens, like the
/// desktop's edit mode; a model without settings (tests, a missing profile) keeps it in memory.
@MainActor
@Observable
public final class ToolbarModel {
    public private(set) var layout: ToolbarLayout
    /// The toolbar is in edit mode (items wiggle, show their remove badges; the tray is open).
    public private(set) var isEditing = false
    /// The last failure to save the layout (cleared by the next change that saves).
    public private(set) var lastError: String? = nil

    @ObservationIgnored private var settings: AxionSettings?

    public init(settings: AxionSettings?) {
        self.settings = settings
        layout = (try? settings?.toolbarLayout()) ?? .standard
    }

    /// The model of a profile's `config.toml` (nil profile: in memory only).
    public convenience init(profile: AxionProfile?) {
        self.init(settings: profile.flatMap { try? AxionSettings(configDirectory: $0.configDirectory) })
    }

    /// Reads the file again (the desktop or Settings may have changed it). Not while editing.
    public func refresh() {
        guard !isEditing, let settings else { return }
        _ = try? settings.reload()
        if let fresh = try? settings.toolbarLayout(), fresh != layout {
            layout = fresh
        }
    }

    // MARK: Edit mode

    public func beginEditing() {
        guard !isEditing else { return }
        refresh()
        isEditing = true
    }

    public func endEditing() {
        isEditing = false
    }

    // MARK: Changes (each is saved at once)

    /// Applies `change` to the layout and saves it when something changed.
    @discardableResult
    private func apply(_ change: (inout ToolbarLayout) -> Void) -> Bool {
        var next = layout
        change(&next)
        guard next != layout else { return false }
        layout = next
        save()
        return true
    }

    private func save() {
        guard let settings else { return }
        do {
            try settings.setToolbarLayout(layout)
            try settings.save()
            lastError = nil
        } catch {
            lastError = String(describing: error)
        }
    }

    /// Removes slot `index` (the badge).
    public func removeSlot(_ index: Int) {
        apply { $0.removeSlot(index) }
    }

    /// Removes `item` wherever it is (the context menu's "Hide Button").
    public func remove(_ item: ToolbarItemID) {
        apply { $0.remove(item) }
    }

    /// Moves slot `index` one place left or right (past the address field it changes sides).
    public func moveSlot(_ index: Int, up: Bool) {
        apply { $0.moveSlot(index, up: up) }
    }

    /// Adds a palette entry at the end of the right zone.
    public func add(_ entry: ToolbarEntry) {
        apply { $0.add(entry, to: .right) }
    }

    /// Joins slot `index` to its neighbour's capsule, or takes it out of its capsule.
    public func togglePill(_ index: Int) {
        apply { $0.togglePill(index) }
    }

    public func setAlwaysShowDownloads(_ on: Bool) {
        apply { $0.alwaysShowDownloads = on }
    }

    /// Puts the desktop's default toolbar back.
    public func resetToDefault() {
        let fallback = (try? settings?.defaultToolbarLayout()) ?? .standard
        apply { $0 = fallback }
    }

    /// Lands a drag at `target`: a toolbar slot moves there, a palette entry is added there.
    /// Returns whether the toolbar changed.
    @discardableResult
    public func drop(_ drag: ToolbarDrag, target: ToolbarDropTarget) -> Bool {
        switch drag {
        case .slot(let index):
            return apply { $0.moveSlot(index, to: target) }
        case .add(let entry):
            return apply { $0.insert(entry, at: target) }
        }
    }

    /// Lands a drag right before slot `slot` of the layout as it is now (for a moved slot, the
    /// slot's own place and the one after it change nothing). `slot` nil: at the end of `zone`.
    @discardableResult
    public func drop(_ drag: ToolbarDrag, beforeSlot slot: Int?, endOf zone: ToolbarZone = .right) -> Bool {
        var base = layout
        var movedIndex: Int? = nil
        if case .slot(let index) = drag {
            guard index != slot else { return false }
            movedIndex = index
            base = layout.without(slot: index)
        }
        var target = base.endTarget(of: zone)
        if let slot {
            // Indices after the moved slot shift down by one in the layout without it.
            let shifted = movedIndex.map { slot > $0 ? slot - 1 : slot } ?? slot
            guard let found = base.dropTarget(beforeSlot: shifted) else { return false }
            target = found
        }
        return drop(drag, target: target)
    }
}
