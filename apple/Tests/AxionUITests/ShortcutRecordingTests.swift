import AxionKit
import AxionUI
import Foundation
import XCTest

/// Recording a keyboard shortcut in Settings › Keyboard (`SettingsModel.recordKey`): the core
/// decides what a key means, the model saves and tells.
@MainActor
final class ShortcutRecordingTests: XCTestCase {
    private var directory: URL!

    override func setUpWithError() throws {
        directory = FileManager.default.temporaryDirectory.appendingPathComponent(
            "axion-shortcut-recording-" + UUID().uuidString)
        try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
    }

    override func tearDownWithError() throws {
        try? FileManager.default.removeItem(at: directory)
    }

    private func key(_ model: SettingsModel, _ key: String, command: Bool = false, shift: Bool = false) {
        model.recordKey(key: key, command: command, option: false, control: false, shift: shift)
    }

    func testAKeyWithoutARecordingIsNotUsed() {
        let model = SettingsModel(configDirectory: directory)
        XCTAssertFalse(model.recordKey(key: "k", command: true, option: false, control: false, shift: false))
    }

    func testABoundChordIsSavedAndEndsTheRecording() {
        let model = SettingsModel(configDirectory: directory)
        model.beginRecording("back")
        XCTAssertEqual(model.recordingAction, "back")
        key(model, "k", command: true, shift: true)
        XCTAssertNil(model.recordingAction)
        XCTAssertEqual(model.shortcut("back")?.chord?.key, "k")
        // Written to the file: another model sees it.
        XCTAssertEqual(SettingsModel(configDirectory: directory).shortcut("back")?.chord?.key, "k")
    }

    func testARefusedKeyKeepsListening() {
        let model = SettingsModel(configDirectory: directory)
        model.beginRecording("back")
        key(model, "k")
        XCTAssertEqual(model.recordingAction, "back")
        guard case .refused? = model.shortcutNotice else { return XCTFail("a plain letter is refused") }
    }

    func testEscapeCancelsAndDeleteClears() {
        let model = SettingsModel(configDirectory: directory)
        let before = model.shortcut("forward")?.chord
        XCTAssertNotNil(before)
        model.beginRecording("forward")
        key(model, "Escape")
        XCTAssertNil(model.recordingAction)
        XCTAssertEqual(model.shortcut("forward")?.chord, before)
        model.beginRecording("forward")
        key(model, "Backspace")
        XCTAssertNil(model.shortcut("forward")?.chord)
    }

    func testTakingAnotherActionsChordMovesIt() {
        let model = SettingsModel(configDirectory: directory)
        let taken = model.shortcut("back")?.chord
        guard let taken else { return XCTFail("Back has a shortcut") }
        model.beginRecording("forward")
        model.recordKey(
            key: taken.key, command: taken.command, option: taken.option, control: taken.control, shift: taken.shift)
        XCTAssertEqual(model.shortcut("forward")?.chord?.key, taken.key)
        XCTAssertNil(model.shortcut("back")?.chord, "the other action lost it")
    }

    func testResetBringsTheDefaultBack() {
        let model = SettingsModel(configDirectory: directory)
        model.beginRecording("back")
        key(model, "k", command: true, shift: true)
        model.resetShortcut("back")
        XCTAssertEqual(model.shortcut("back")?.chord, model.shortcut("back")?.defaultChord)
    }
}

/// Which key a key event is (`ShortcutKeyNames`).
final class ShortcutKeyNamesTests: XCTestCase {
    func testNamedKeysComeFromTheKeyCode() {
        XCTAssertEqual(ShortcutKeyNames.name(keyCode: 123, characters: "\u{F702}"), "Left")
        XCTAssertEqual(ShortcutKeyNames.name(keyCode: 53, characters: "\u{1B}"), "Escape")
        XCTAssertEqual(ShortcutKeyNames.name(keyCode: 51, characters: "\u{7F}"), "Backspace")
        XCTAssertEqual(ShortcutKeyNames.name(keyCode: 122, characters: "\u{F704}"), "F1")
        XCTAssertEqual(ShortcutKeyNames.name(keyCode: 49, characters: " "), "Space")
    }

    func testACharacterKeyIsLowerCase() {
        XCTAssertEqual(ShortcutKeyNames.name(keyCode: 40, characters: "K"), "k")
        XCTAssertEqual(ShortcutKeyNames.name(keyCode: 33, characters: "["), "[")
    }

    func testAKeyWithoutACharacterIsNotAKey() {
        XCTAssertNil(ShortcutKeyNames.name(keyCode: 200, characters: nil))
        XCTAssertNil(ShortcutKeyNames.name(keyCode: 200, characters: ""))
        // A function key the table does not know arrives as a private-use character.
        XCTAssertNil(ShortcutKeyNames.name(keyCode: 200, characters: "\u{F750}"))
    }
}
