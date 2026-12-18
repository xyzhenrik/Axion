import AxionKit
import Foundation
import Observation

/// The sidebar's Quick Access rows and their edit mode (Mac). The layout is `sidebar.quick_access`
/// of `config.toml`; every change is saved at once, as the toolbar's edit mode does. A model
/// without settings (tests, no profile) keeps it in memory.
@MainActor
@Observable
public final class SidebarModel {
    public private(set) var layout: SidebarLayout
    /// The sidebar is in edit mode (rows wiggle with remove badges; hidden rows can come back).
    public private(set) var isEditing = false
    public private(set) var lastError: String? = nil

    @ObservationIgnored private var settings: AxionSettings?

    public init(settings: AxionSettings?) {
        self.settings = settings
        layout = settings.map { SidebarLayout(values: $0.values()) } ?? .standard
    }

    public convenience init(profile: AxionProfile?) {
        self.init(settings: profile.flatMap { try? AxionSettings(configDirectory: $0.configDirectory) })
    }

    /// Reads the file again (Settings or the desktop may have changed it). Not while editing.
    public func refresh() {
        guard !isEditing, let settings else { return }
        _ = try? settings.reload()
        let fresh = SidebarLayout(values: settings.values())
        if fresh != layout { layout = fresh }
    }

    public func beginEditing() {
        guard !isEditing else { return }
        refresh()
        isEditing = true
    }

    public func endEditing() {
        isEditing = false
    }

    private func apply(_ change: (inout SidebarLayout) -> Void) {
        var next = layout
        change(&next)
        guard next != layout else { return }
        layout = next
        save()
    }

    private func save() {
        guard let settings else { return }
        do {
            try settings.set(SidebarLayout.key, layout.value)
            try settings.save()
            lastError = nil
        } catch {
            lastError = String(describing: error)
        }
    }

    public func remove(_ row: QuickAccessRow) {
        apply { $0.remove(row) }
    }

    public func add(_ row: QuickAccessRow) {
        apply { $0.add(row) }
    }

    public func move(_ row: QuickAccessRow, to target: QuickAccessRow) {
        apply { $0.move(row, to: target) }
    }

    public func shift(_ row: QuickAccessRow, by delta: Int) {
        apply { $0.shift(row, by: delta) }
    }

    /// Every row, in the usual order.
    public func reset() {
        apply { $0 = .standard }
    }
}
