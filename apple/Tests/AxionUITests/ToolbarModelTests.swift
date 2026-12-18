import AxionKit
import AxionUI
import Foundation
import XCTest

/// The toolbar's edit mode: what the badges, drags, palette and "Reset to Default" do to the
/// layout, and that every change is saved to `config.toml` at once (the desktop's `[toolbar]`).
@MainActor
final class ToolbarModelTests: XCTestCase {
    private var directory: URL!

    override func setUpWithError() throws {
        directory = FileManager.default.temporaryDirectory.appendingPathComponent(
            "axion-toolbar-model-" + UUID().uuidString)
        try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
    }

    override func tearDownWithError() throws {
        try? FileManager.default.removeItem(at: directory)
    }

    private func makeModel() throws -> ToolbarModel {
        ToolbarModel(settings: try AxionSettings(configDirectory: directory))
    }

    private func savedLayout() throws -> ToolbarLayout {
        try AxionSettings(configDirectory: directory).toolbarLayout()
    }

    func testAFreshModelHasTheDesktopsToolbar() throws {
        let model = try makeModel()
        XCTAssertEqual(model.layout, ToolbarLayout.standard)
        XCTAssertFalse(model.isEditing)
        // Without settings it is the same, in memory.
        XCTAssertEqual(ToolbarModel(settings: nil).layout, ToolbarLayout.standard)
    }

    func testEditModeStartsAndEnds() throws {
        let model = try makeModel()
        model.beginEditing()
        XCTAssertTrue(model.isEditing)
        model.endEditing()
        XCTAssertFalse(model.isEditing)
    }

    func testRemovingAndHidingAreSavedAtOnce() throws {
        let model = try makeModel()
        model.removeSlot(4)  // home
        XCTAssertFalse(model.layout.contains(.home))
        XCTAssertEqual(try savedLayout(), model.layout)
        model.remove(.shields)
        XCTAssertFalse(try savedLayout().contains(.shields))
        XCTAssertNil(model.lastError)
    }

    func testMovingAddingAndTheDownloadsSwitch() throws {
        let model = try makeModel()
        model.moveSlot(6, up: false)  // shields past the field
        XCTAssertEqual(model.layout.right.first, .item(.shields))
        model.add(.item(.print))
        XCTAssertEqual(model.layout.right.last, .item(.print))
        model.add(.item(.print))  // already there: nothing changes
        XCTAssertEqual(model.layout.slots.filter { $0.item == .print }.count, 1)
        model.setAlwaysShowDownloads(true)
        model.togglePill(2)
        let saved = try savedLayout()
        XCTAssertEqual(saved, model.layout)
        XCTAssertTrue(saved.alwaysShowDownloads)
    }

    func testDroppingMovesAndAdds() throws {
        let model = try makeModel()
        // A toolbar item dropped before slot 0 goes to the front.
        XCTAssertTrue(model.drop(.slot(6), beforeSlot: 0))
        XCTAssertEqual(model.layout.left.first, .item(.shields))
        // Before itself or the slot after it: no change.
        XCTAssertFalse(model.drop(.slot(0), beforeSlot: 0))
        XCTAssertFalse(model.drop(.slot(0), beforeSlot: 1))
        // A palette entry dropped at the end of the left zone.
        XCTAssertTrue(model.drop(.add(.item(.copyLink)), beforeSlot: nil, endOf: .left))
        XCTAssertEqual(model.layout.left.last, .item(.copyLink))
        // Into a capsule: before forward, in the Back/Forward capsule.
        let forward = try XCTUnwrap(model.layout.slots.firstIndex { $0.item == .forward })
        XCTAssertTrue(model.drop(.add(.item(.print)), beforeSlot: forward))
        let capsule = model.layout.left.first { $0.items.contains(.forward) }
        XCTAssertEqual(capsule, .pill([.back, .print, .forward]))
        // A drag with a slot that does not exist changes nothing.
        let before = model.layout
        XCTAssertFalse(model.drop(.slot(99), beforeSlot: 0))
        XCTAssertEqual(model.layout, before)
        XCTAssertEqual(try savedLayout(), model.layout)
    }

    func testResetToDefaultPutsTheDesktopsToolbarBack() throws {
        let model = try makeModel()
        model.remove(.home)
        model.add(.item(.print))
        XCTAssertNotEqual(model.layout, ToolbarLayout.standard)
        model.resetToDefault()
        XCTAssertEqual(model.layout, ToolbarLayout.standard)
        XCTAssertEqual(try savedLayout(), ToolbarLayout.standard)
        // The default is not written out: the file has no toolbar.
        let text = (try? String(contentsOf: directory.appendingPathComponent("config.toml"), encoding: .utf8)) ?? ""
        XCTAssertFalse(text.contains("[toolbar]"), text)
    }

    func testAnotherWritersChangeIsReadOnRefresh() throws {
        let model = try makeModel()
        let other = try AxionSettings(configDirectory: directory)
        var layout = ToolbarLayout.standard
        layout.remove(.home)
        try other.setToolbarLayout(layout)
        try other.save()
        model.refresh()
        XCTAssertFalse(model.layout.contains(.home))
        // Not while editing: the user's work is not replaced under their hands.
        model.beginEditing()
        layout.remove(.shields)
        try other.setToolbarLayout(layout)
        try other.save()
        model.refresh()
        XCTAssertTrue(model.layout.contains(.shields))
    }
}
