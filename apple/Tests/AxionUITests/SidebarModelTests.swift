import AxionKit
import AxionUI
import Foundation
import XCTest

/// The sidebar's edit mode saves every change at once (`sidebar.quick_access`).
@MainActor
final class SidebarModelTests: XCTestCase {
    private var directory: URL!

    override func setUpWithError() throws {
        directory = FileManager.default.temporaryDirectory.appendingPathComponent(
            "axion-sidebar-model-" + UUID().uuidString)
        try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
    }

    override func tearDownWithError() throws {
        try? FileManager.default.removeItem(at: directory)
    }

    private func make() throws -> SidebarModel {
        SidebarModel(settings: try AxionSettings(configDirectory: directory))
    }

    func testChangesAreSavedAndReadBack() throws {
        let model = try make()
        model.beginEditing()
        XCTAssertTrue(model.isEditing)
        model.remove(.passwords)
        model.move(.settings, to: .bookmarks)
        model.endEditing()
        XCTAssertFalse(model.isEditing)
        let again = try make()
        XCTAssertEqual(again.layout.shown.first, .settings)
        XCTAssertFalse(again.layout.shown.contains(.passwords))
    }

    func testResetBringsEveryRowBack() throws {
        let model = try make()
        model.remove(.history)
        model.remove(.downloads)
        model.reset()
        XCTAssertEqual(model.layout, .standard)
        XCTAssertEqual(try make().layout, .standard)
    }

    func testAModelWithoutSettingsKeepsItInMemory() {
        let model = SidebarModel(settings: nil)
        model.remove(.playlist)
        XCTAssertFalse(model.layout.shown.contains(.playlist))
        model.add(.playlist)
        XCTAssertTrue(model.layout.shown.contains(.playlist))
    }
}
