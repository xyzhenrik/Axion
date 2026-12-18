import AxionKit
import Foundation
import XCTest

/// Reader view's look and scripts, and the keyboard shortcut recorder (both go through the core).
final class ReaderAndShortcutTests: XCTestCase {
    private var directory: URL!

    override func setUpWithError() throws {
        directory = FileManager.default.temporaryDirectory.appendingPathComponent(
            "axion-reader-shortcuts-" + UUID().uuidString)
        try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
    }

    override func tearDownWithError() throws {
        try? FileManager.default.removeItem(at: directory)
    }

    // MARK: Reader look

    func testTheTextGrowsByTheStepAndStopsAtTheLimit() {
        let limits = ReaderLimits()
        var look = ReaderLook(size: 26)
        look = limits.largerText(look)
        XCTAssertEqual(look.size, 28)
        XCTAssertFalse(limits.canGrowText(look))
        XCTAssertEqual(limits.largerText(look).size, 28)
        XCTAssertTrue(limits.canShrinkText(look))
        XCTAssertEqual(limits.smallerText(ReaderLook(size: 14)).size, 14)
    }

    func testTheColumnAndTheSpacingStayInTheirRange() {
        let limits = ReaderLimits()
        XCTAssertEqual(limits.wider(ReaderLook(width: 960)).width, 1000)
        XCTAssertEqual(limits.narrower(ReaderLook(width: 500)).width, 480)
        XCTAssertEqual(limits.moreSpacing(ReaderLook(lineHeight: 1.6)).lineHeight, 1.7)
        XCTAssertEqual(limits.moreSpacing(ReaderLook(lineHeight: 2.0)).lineHeight, 2.0)
        XCTAssertEqual(limits.lessSpacing(ReaderLook(lineHeight: 1.3)).lineHeight, 1.3)
    }

    func testTheLimitsComeFromTheSettings() {
        let limits = ReaderLimits(values: [
            "reader.min_font_size": .float(10), "reader.max_font_size": .float(40), "reader.font_step": .float(5),
        ])
        XCTAssertEqual(limits.minSize, 10)
        XCTAssertEqual(limits.largerText(ReaderLook(size: 20)).size, 25)
        XCTAssertEqual(limits.widthStep, 80, "missing keys keep the defaults")
    }

    // MARK: Reader scripts through the core

    func testThePageScriptIsTheCoresReaderWithItsLimitsFilledIn() throws {
        let settings = try AxionSettings(configDirectory: directory)
        let script = settings.readerPageScript()
        XCTAssertTrue(script.contains("__axionReader"))
        XCTAssertFalse(script.contains("__AXION_"))
        XCTAssertEqual(settings.readerLook(), ReaderLook())
    }

    func testEnterAndApplyCarryTheLookAndTheTheme() throws {
        let settings = try AxionSettings(configDirectory: directory)
        let enter = try settings.readerEnterScript(look: ReaderLook(theme: "auto"), dark: true, readLabel: "{n} min")
        XCTAssertTrue(enter.contains("\"theme\":\"dark\""), enter)
        let apply = try settings.readerApplyScript(look: ReaderLook(theme: "sepia"), dark: false, readLabel: "{n} min")
        XCTAssertTrue(apply.contains("\"theme\":\"sepia\""), apply)
        XCTAssertThrowsError(try settings.readerEnterScript(look: ReaderLook(font: "comic"), dark: false, readLabel: ""))
    }

    func testTheCoresMessagesParse() {
        let marker = "\u{1}axion:reader:"
        XCTAssertEqual(
            ReaderMessage.parse(marker + "{\"t\":\"probe\",\"readable\":true,\"active\":false}"),
            ReaderMessage(isProbe: true, readable: true, active: false))
        XCTAssertEqual(
            ReaderMessage.parse(marker + "{\"t\":\"state\",\"active\":true}"),
            ReaderMessage(isProbe: false, readable: false, active: true))
        XCTAssertNil(ReaderMessage.parse("hello"))
        XCTAssertTrue(ReaderScripts.exit.contains("exit"))
    }

    // MARK: Shortcut recorder

    private func capture(
        _ settings: AxionSettings, _ key: String, command: Bool = false, option: Bool = false,
        control: Bool = false, shift: Bool = false
    ) throws -> ShortcutCaptureResult {
        try settings.captureShortcut(
            action: "back", key: key, command: command, option: option, control: control, shift: shift)
    }

    func testEscapeCancelsAndBackspaceClears() throws {
        let settings = try AxionSettings(configDirectory: directory)
        XCTAssertEqual(try capture(settings, "Escape"), .cancel)
        XCTAssertEqual(try capture(settings, "Backspace"), .clear)
    }

    func testAKeyThatTypesNeedsAModifier() throws {
        let settings = try AxionSettings(configDirectory: directory)
        guard case .refused(let message) = try capture(settings, "k") else {
            return XCTFail("a plain letter is refused")
        }
        XCTAssertFalse(message.isEmpty)
        guard case .bind(let chord) = try capture(settings, "k", command: true, shift: true) else {
            return XCTFail("Command-Shift-K binds")
        }
        XCTAssertEqual(chord.key, "k")
        XCTAssertTrue(chord.command && chord.shift && !chord.option && !chord.control)
    }

    func testARecordedShortcutIsSavedAndShownByTheKeymap() throws {
        let settings = try AxionSettings(configDirectory: directory)
        let chord = KeyChord(key: "k", command: true, option: false, control: false, shift: true, symbols: "")
        XCTAssertNil(settings.shortcutConflict(action: "back", chord: chord))
        try settings.setShortcut(action: "back", chord: chord)
        try settings.save()
        let again = try AxionSettings(configDirectory: directory)
        let back = try XCTUnwrap(again.shortcuts().first { $0.action == "back" })
        XCTAssertEqual(back.chord?.key, "k")
        // Another action asking for the same chord is told who has it.
        XCTAssertEqual(again.shortcutConflict(action: "forward", chord: chord), "back")
    }

    func testClearingAndResettingAShortcut() throws {
        let settings = try AxionSettings(configDirectory: directory)
        try settings.clearShortcut(action: "forward")
        XCTAssertNil(settings.shortcuts().first { $0.action == "forward" }?.chord)
        settings.resetShortcut(action: "forward")
        XCTAssertNotNil(settings.shortcuts().first { $0.action == "forward" }?.chord)
        XCTAssertThrowsError(try settings.clearShortcut(action: "no_such_action"))
    }
}
