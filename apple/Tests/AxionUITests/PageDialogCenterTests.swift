import AxionKit
import AxionUI
import Foundation
import XCTest

@MainActor
final class PageDialogCenterTests: XCTestCase {
    /// Collects the answers a center handed to its handlers.
    private final class Answers {
        var list: [PageDialogAnswer] = []
    }

    private func present(_ center: PageDialogCenter, _ kind: PageDialogKind, into answers: Answers) {
        center.present(kind: kind, message: "message", host: "example.com") { answers.list.append($0) }
    }

    func testTheShownDialogIsAnsweredAndTheNextOneAppears() {
        let center = PageDialogCenter()
        let answers = Answers()
        present(center, .alert, into: answers)
        present(center, .confirm, into: answers)
        XCTAssertEqual(center.queue.current?.kind, .alert)
        center.answer(.ok)
        XCTAssertEqual(answers.list, [.ok])
        XCTAssertEqual(center.queue.current?.kind, .confirm)
        center.answer(.cancel)
        XCTAssertEqual(answers.list, [.ok, .cancel])
        XCTAssertNil(center.queue.current)
    }

    func testPromptTextIsHandedBack() {
        let center = PageDialogCenter()
        let answers = Answers()
        present(center, .prompt(defaultText: "start"), into: answers)
        center.answer(.text("typed"))
        XCTAssertEqual(answers.list, [.text("typed")])
    }

    func testAnsweringWithoutADialogDoesNothing() {
        let center = PageDialogCenter()
        center.answer(.ok)
        XCTAssertNil(center.queue.current)
    }

    func testSuppressingCancelsEveryOpenDialogAndRefusesNewOnes() {
        let center = PageDialogCenter()
        let answers = Answers()
        for _ in 1...3 { present(center, .alert, into: answers) }
        center.suppress()
        XCTAssertEqual(answers.list, [.cancel, .cancel, .cancel])
        XCTAssertNil(center.queue.current)
        // A refused dialog is answered with cancel at once, nothing is shown.
        present(center, .alert, into: answers)
        XCTAssertEqual(answers.list.count, 4)
        XCTAssertNil(center.queue.current)
    }

    func testNavigationCancelsOpenDialogsAndAllowsNewOnes() {
        let center = PageDialogCenter()
        let answers = Answers()
        present(center, .confirm, into: answers)
        present(center, .alert, into: answers)
        center.suppress()
        center.cancelAll()
        XCTAssertEqual(answers.list.count, 2)
        present(center, .alert, into: answers)
        XCTAssertNotNil(center.queue.current)
        center.cancelAll()
        XCTAssertEqual(answers.list.count, 3)
        XCTAssertNil(center.queue.current)
    }

    func testEveryHandlerIsCalledExactlyOnce() {
        let center = PageDialogCenter()
        let answers = Answers()
        present(center, .alert, into: answers)
        center.answer(.ok)
        center.cancelAll()
        center.suppress()
        XCTAssertEqual(answers.list, [.ok])
    }
}

@MainActor
final class WebsiteDataManagerTests: XCTestCase {
    func testWithoutAProfileTheStoresLeaveNothingBehind() {
        let manager = WebsiteDataManager(profileDirectory: nil)
        XCTAssertFalse(manager.normalStore.isPersistent)
        XCTAssertFalse(manager.privateSessionStore.isPersistent)
    }

    func testTheNormalStoreIsOneObjectAndThePrivateSessionCanBeReset() {
        let manager = WebsiteDataManager(profileDirectory: nil)
        XCTAssertTrue(manager.normalStore === manager.normalStore)
        let session = manager.privateSessionStore
        XCTAssertTrue(manager.privateSessionStore === session)
        XCTAssertFalse(manager.normalStore === session)
        manager.resetPrivateSession()
        XCTAssertFalse(manager.privateSessionStore === session)
    }

    func testSavedImageNames() {
        let url = URL(string: "https://example.com/pics/cat.png?size=2")!
        XCTAssertEqual(WebKitPageHost.imageFileName(url: url, suggested: nil), "cat.png")
        XCTAssertEqual(WebKitPageHost.imageFileName(url: url, suggested: "dog.gif"), "dog.gif")
        XCTAssertEqual(WebKitPageHost.imageFileName(url: URL(string: "https://example.com/")!, suggested: nil), "image.jpg")
    }

    func testSavedImagesNeverOverwrite() throws {
        let folder = FileManager.default.temporaryDirectory.appendingPathComponent("axion-save-" + UUID().uuidString)
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        addTeardownBlock { try? FileManager.default.removeItem(at: folder) }
        XCTAssertEqual(WebKitPageHost.uniqueFile(named: "cat.png", in: folder).lastPathComponent, "cat.png")
        try Data().write(to: folder.appendingPathComponent("cat.png"))
        XCTAssertEqual(WebKitPageHost.uniqueFile(named: "cat.png", in: folder).lastPathComponent, "cat 2.png")
        try Data().write(to: folder.appendingPathComponent("cat 2.png"))
        XCTAssertEqual(WebKitPageHost.uniqueFile(named: "cat.png", in: folder).lastPathComponent, "cat 3.png")
    }
}
