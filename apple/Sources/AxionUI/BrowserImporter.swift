import AxionKit
import Foundation
import Observation

/// The state of "Import from Another Browser": looks for the installed browsers, remembers what
/// the user ticked and imports the chosen profiles one after the other (so the sheet can show
/// "2 of 3"). The reading runs off the main thread; the rules for what runs are
/// `ImportSelection` (AxionKit), the core does the reading and merging.
@MainActor
@Observable
public final class BrowserImporter {
    public enum Phase: Equatable {
        case idle
        case scanning
        case ready
        /// `done` of `total` profiles are finished; `current` is the one being read.
        case importing(done: Int, total: Int, current: String)
        case finished
    }

    public private(set) var sources: [ImportSource] = []
    public private(set) var phase: Phase = .idle
    public var selectedIDs: Set<String> = []
    public var items: ImportItems = .all
    /// What the last import added, summed over the profiles.
    public private(set) var counts = ImportCounts()
    /// Profiles that failed completely: "label: reason".
    public private(set) var failures: [String] = []

    @ObservationIgnored private let backend: any ImportBackend
    @ObservationIgnored private let onImported: @MainActor () -> Void

    /// `onImported` runs after an import that added something (the library lists reload).
    public init(backend: any ImportBackend, onImported: @escaping @MainActor () -> Void) {
        self.backend = backend
        self.onImported = onImported
    }

    public var isBusy: Bool {
        switch phase {
        case .scanning, .importing: return true
        default: return false
        }
    }

    /// The profiles that would be imported with the current choices.
    public var runs: [(source: ImportSource, items: ImportItems)] {
        ImportSelection.runs(sources: sources, selected: selectedIDs, wanted: items)
    }

    public var canImport: Bool {
        phase == .ready && !runs.isEmpty
    }

    /// A Safari profile that macOS blocks is listed (Full Disk Access explains why).
    public var blockedByFullDiskAccess: Bool {
        sources.contains { $0.needsFullDiskAccess } || counts.needsFullDiskAccess
    }

    /// Looks for the installed browsers (the sheet calls this when it opens).
    public func scan() async {
        guard !isBusy else { return }
        phase = .scanning
        let backend = self.backend
        let found = await Task.detached(priority: .userInitiated) { () -> [ImportSource] in
            backend.scan()
        }.value
        sources = found
        selectedIDs = ImportSelection.defaults(found)
        counts = ImportCounts()
        failures = []
        phase = .ready
    }

    /// Imports the chosen profiles, one at a time.
    public func runImport() async {
        let runs = self.runs
        guard phase == .ready, !runs.isEmpty else { return }
        counts = ImportCounts()
        failures = []
        var done = 0
        for run in runs {
            phase = .importing(done: done, total: runs.count, current: run.source.label)
            let backend = self.backend
            let source = run.source
            let wanted = run.items
            let outcome = await Task.detached(priority: .userInitiated) { () -> Result<ImportCounts, Error> in
                Result { try backend.importSource(source, items: wanted) }
            }.value
            switch outcome {
            case .success(let more): counts.merge(more)
            case .failure(let error): failures.append(source.label + ": " + error.localizedDescription)
            }
            done += 1
        }
        phase = .finished
        if counts.addedTotal > 0 { onImported() }
    }

    /// Back to the choices after a result (the profiles are not read again).
    public func chooseAgain() {
        guard phase == .finished else { return }
        phase = .ready
    }
}
