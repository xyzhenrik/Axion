import AxionKit
import Foundation
import XCTest

/// The toolbar layout model (a port of `axion-config/src/toolbar.rs`): ids, JSON, the reorder,
/// remove, add and capsule rules, the rendering plan and the edit mode's drag payload. The
/// standard layout's slots are: 0 sidebar, 1 tab_groups (capsule with 0), 2 back, 3 forward
/// (capsule), 4 home, 5 flexible_space, 6 shields | 7 extensions, 8 downloads, 9 share,
/// 10 new_tab, 11 tab_overview (8 to 11 one capsule).
final class ToolbarLayoutTests: XCTestCase {
    private var directory: URL!

    override func setUpWithError() throws {
        directory = FileManager.default.temporaryDirectory.appendingPathComponent(
            "axion-toolbar-layout-" + UUID().uuidString)
        try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
    }

    override func tearDownWithError() throws {
        try? FileManager.default.removeItem(at: directory)
    }

    private func items(_ entries: [ToolbarEntry]) -> [[ToolbarItemID]] {
        entries.map { $0.items }
    }

    // MARK: Items

    func testIdsAreUniqueAndEveryItemHasALook() {
        XCTAssertEqual(ToolbarItemID.allCases.count, 36)
        XCTAssertEqual(Set(ToolbarItemID.allCases.map { $0.rawValue }).count, 36)
        var labels = Set<String>()
        for item in ToolbarItemID.allCases {
            let info = item.info
            XCTAssertFalse(info.label.isEmpty, "\(item)")
            XCTAssertFalse(info.description.isEmpty, "\(item)")
            XCTAssertFalse(info.symbol.isEmpty, "\(item)")
            labels.insert(info.label)
        }
        XCTAssertEqual(labels.count, 36, "labels are unique")
        XCTAssertTrue(ToolbarItemID.flexibleSpace.isSpace && ToolbarItemID.fixedSpace.isSpace)
        XCTAssertFalse(ToolbarItemID.home.isSpace)
    }

    func testTheMacRunsTheCoreItemsAndSkipsWhatNeedsAnEngineFeature() {
        for item in [
            ToolbarItemID.back, .forward, .home, .reload, .shields, .downloads, .share, .newTab, .sidebar, .settings,
            .reader, .translate, .zoomIn, .zoomOut, .print, .find, .screenshot, .devtools, .newWindow,
            .tabOverview,
        ] {
            XCTAssertTrue(item.isAvailableOnMac, "\(item)")
        }
        for item in [ToolbarItemID.extensions, .responsiveMode] {
            XCTAssertFalse(item.isAvailableOnMac, "\(item)")
        }
    }

    // MARK: JSON

    func testTheStandardLayoutIsTheCoresDefault() throws {
        let settings = try AxionSettings(configDirectory: directory)
        XCTAssertEqual(try settings.defaultToolbarLayout(), ToolbarLayout.standard)
        XCTAssertEqual(try settings.toolbarLayout(), ToolbarLayout.standard)
    }

    func testJSONReadsLikeTheCore() throws {
        let layout = try ToolbarLayout(
            json:
                #"{"left":[["back","forward"],"nope","flexible_space",["home","flexible_space","reload"]],"right":["share","share","new_tab"],"always_show_downloads":true}"#
        )
        // An unknown id is skipped, a space inside a capsule splits it, a second use is dropped.
        XCTAssertEqual(
            layout.left,
            [.pill([.back, .forward]), .item(.flexibleSpace), .item(.home), .item(.flexibleSpace), .item(.reload)])
        XCTAssertEqual(layout.right, [.item(.share), .item(.newTab)])
        XCTAssertTrue(layout.alwaysShowDownloads)
        XCTAssertThrowsError(try ToolbarLayout(json: "[1]"))
    }

    func testJSONRoundTrips() throws {
        var layout = ToolbarLayout.standard
        layout.moveSlot(6, up: false)
        layout.alwaysShowDownloads = true
        XCTAssertEqual(try ToolbarLayout(json: layout.json), layout)
        XCTAssertEqual(try ToolbarLayout(json: ToolbarLayout.standard.json), ToolbarLayout.standard)
    }

    func testTheLayoutGoesThroughTheConfigFile() throws {
        let settings = try AxionSettings(configDirectory: directory)
        var layout = ToolbarLayout.standard
        layout.remove(.home)
        layout.add(.item(.print), to: .right)
        try settings.setToolbarLayout(layout)
        try settings.save()
        let again = try AxionSettings(configDirectory: directory)
        XCTAssertEqual(try again.toolbarLayout(), layout)
        let text = try String(contentsOf: directory.appendingPathComponent("config.toml"), encoding: .utf8)
        XCTAssertTrue(text.contains("[toolbar]"), text)
    }

    // MARK: Reading

    func testSlotsAndPositions() {
        let layout = ToolbarLayout.standard
        let slots = layout.slots
        XCTAssertEqual(slots.count, 12)
        XCTAssertEqual(slots[0], ToolbarSlot(zone: .left, item: .sidebar, joined: false))
        XCTAssertEqual(slots[1], ToolbarSlot(zone: .left, item: .tabGroups, joined: true))
        XCTAssertEqual(slots[7].zone, .right)
        XCTAssertTrue(layout.contains(.shields) && !layout.contains(.print))
        let position = layout.position(ofSlot: 9)
        XCTAssertEqual(position?.zone, .right)
        XCTAssertEqual(position?.entry, 1)
        XCTAssertEqual(position?.cell, 1)
        XCTAssertNil(layout.position(ofSlot: 12))
        // What can be added: the spaces always, items only when missing.
        XCTAssertTrue(layout.available.contains(.fixedSpace) && layout.available.contains(.flexibleSpace))
        XCTAssertFalse(layout.available.contains(.home))
        XCTAssertTrue(layout.available.contains(.copyLink))
    }

    // MARK: Moving

    func testMovingAnItemPastTheFieldChangesTheZone() {
        var layout = ToolbarLayout.standard
        XCTAssertTrue(layout.moveSlot(6, up: false))  // shields: left end to right start
        XCTAssertEqual(items(layout.left).last, [.flexibleSpace])
        XCTAssertEqual(layout.right.first, .item(.shields))
        XCTAssertEqual(layout.right[1], .item(.extensions))

        var other = ToolbarLayout.standard
        XCTAssertTrue(other.moveSlot(7, up: true))  // extensions: right start to left end
        XCTAssertEqual(other.left.last, .item(.extensions))
        XCTAssertEqual(other.right, [.pill([.downloads, .share, .newTab, .tabOverview])])

        var edge = ToolbarLayout.standard
        XCTAssertFalse(edge.moveSlot(0, up: true))
        XCTAssertFalse(edge.moveSlot(11, up: false))
        XCTAssertFalse(edge.moveSlot(99, up: true))
        XCTAssertEqual(edge, ToolbarLayout.standard)
    }

    func testMovingTakesThePlacesCapsuleMembership() {
        var layout = ToolbarLayout.standard
        XCTAssertTrue(layout.moveSlot(2, up: true))  // back swaps with tab_groups
        XCTAssertEqual(
            Array(layout.left.prefix(2)), [.pill([.sidebar, .back]), .pill([.tabGroups, .forward])])
    }

    func testDraggingToAnotherPlace() {
        var layout = ToolbarLayout.standard
        // Home into the downloads capsule, before its first cell.
        XCTAssertTrue(layout.moveSlot(4, to: .into(zone: .right, entry: 1, at: 0)))
        XCTAssertFalse(layout.contains(.home) && layout.left.contains(.item(.home)))
        XCTAssertEqual(layout.right[1], .pill([.home, .downloads, .share, .newTab, .tabOverview]))

        // Shields to the very front of the left zone.
        var front = ToolbarLayout.standard
        XCTAssertTrue(front.moveSlot(6, to: .between(zone: .left, index: 0)))
        XCTAssertEqual(front.left.first, .item(.shields))
        XCTAssertEqual(front.left.count, 5)

        // Dropped where it already is: nothing changes.
        var same = ToolbarLayout.standard
        XCTAssertFalse(same.moveSlot(4, to: .between(zone: .left, index: 2)))
    }

    // MARK: Removing and adding

    func testRemovingKeepsTheCapsulesTogether() {
        var layout = ToolbarLayout.standard
        layout.removeSlot(0)  // the capsule's first cell: tab_groups stays alone
        XCTAssertEqual(layout.left.first, .item(.tabGroups))

        var middle = ToolbarLayout.standard
        middle.removeSlot(9)  // share, in the middle of the downloads capsule
        XCTAssertEqual(middle.right[1], .pill([.downloads, .newTab, .tabOverview]))

        var byItem = ToolbarLayout.standard
        byItem.remove(.home)
        byItem.remove(.print)  // not on the toolbar: nothing
        XCTAssertFalse(byItem.contains(.home))
        XCTAssertEqual(byItem.slots.count, 11)

        var out = ToolbarLayout.standard
        out.removeSlot(-1)
        out.removeSlot(40)
        XCTAssertEqual(out, ToolbarLayout.standard)
    }

    func testInsertingJoinsSplitsAndRefusesDuplicates() {
        var layout = ToolbarLayout.standard
        XCTAssertTrue(layout.insert(.item(.copyLink), at: .into(zone: .right, entry: 1, at: 1)))
        XCTAssertEqual(layout.right[1], .pill([.downloads, .copyLink, .share, .newTab, .tabOverview]))
        // Already there: nothing.
        XCTAssertFalse(layout.insert(.item(.copyLink), at: .between(zone: .left, index: 0)))
        // A space never joins a capsule: it lands beside it.
        XCTAssertTrue(layout.insert(.item(.fixedSpace), at: .into(zone: .right, entry: 1, at: 2)))
        XCTAssertEqual(layout.right.count, 3)
        XCTAssertEqual(layout.right[2], .item(.fixedSpace))
        // Spaces repeat.
        XCTAssertTrue(layout.insert(.item(.fixedSpace), at: .between(zone: .right, index: 0)))
        // A standalone button becomes a capsule with the dropped item.
        var pair = ToolbarLayout.standard
        XCTAssertTrue(pair.insert(.item(.print), at: .into(zone: .left, entry: 2, at: 1)))
        XCTAssertEqual(pair.left[2], .pill([.home, .print]))
        // A palette pair arrives as a capsule, or as far as its items are free.
        var empty = ToolbarLayout(left: [], right: [])
        empty.add(.pill([.back, .forward]), to: .left)
        XCTAssertEqual(empty.left, [.pill([.back, .forward])])
        empty.add(.pill([.back, .zoomIn]), to: .right)
        XCTAssertEqual(empty.right, [.item(.zoomIn)])
        // A target past the end lands at the end.
        empty.add(.item(.home), to: .left)
        XCTAssertEqual(empty.left, [.pill([.back, .forward]), .item(.home)])
        XCTAssertTrue(empty.insert(.item(.reload), at: .between(zone: .left, index: 99)))
        XCTAssertEqual(empty.left.last, .item(.reload))
    }

    func testCapsulesJoinAndSplit() {
        var layout = ToolbarLayout.standard
        XCTAssertTrue(layout.canTogglePill(2))
        XCTAssertTrue(layout.togglePill(2))  // back leaves its capsule; forward goes with it
        XCTAssertEqual(Array(layout.left[1...2]), [.item(.back), .item(.forward)])
        XCTAssertTrue(layout.togglePill(4))  // home joins the button before it (forward)
        XCTAssertEqual(layout.left[1], .item(.back))
        XCTAssertEqual(layout.left[2], .pill([.forward, .home]))
        // Spaces never join; a lone item with no neighbour cannot.
        XCTAssertFalse(layout.canTogglePill(5))
        XCTAssertFalse(layout.togglePill(5))
        XCTAssertFalse(ToolbarLayout(left: [.item(.home)], right: []).canTogglePill(0))
    }

    func testDropTargetsBeforeASlot() {
        let layout = ToolbarLayout.standard
        XCTAssertEqual(layout.dropTarget(beforeSlot: 3), .into(zone: .left, entry: 1, at: 1))
        XCTAssertEqual(layout.dropTarget(beforeSlot: 4), .between(zone: .left, index: 2))
        XCTAssertEqual(layout.dropTarget(beforeSlot: 7), .between(zone: .right, index: 0))
        XCTAssertNil(layout.dropTarget(beforeSlot: 12))
        XCTAssertEqual(layout.endTarget(of: .right), .between(zone: .right, index: 2))
    }

    // MARK: Rendering

    func testTheMacDrawsWhatItCanRun() {
        let layout = ToolbarLayout.standard
        let left = layout.rendered(.left, showsDownloads: false, editing: false)
        XCTAssertEqual(left.map { $0.items }, items(layout.left))
        XCTAssertEqual(left[3].isFlexibleSpace, true)
        XCTAssertTrue(left[3].isSpace && !left[2].isSpace)

        // Extensions is not on the Mac; Downloads waits for a download.
        let quiet = layout.rendered(.right, showsDownloads: false, editing: false)
        XCTAssertEqual(quiet.map { $0.items }, [[.share, .newTab, .tabOverview]])
        XCTAssertEqual(quiet[0].slots, [9, 10, 11])
        XCTAssertEqual(quiet[0].id, 1)
        let busy = layout.rendered(.right, showsDownloads: true, editing: false)
        XCTAssertEqual(busy[0].slots, [8, 9, 10, 11])
        XCTAssertEqual(busy[0].cells.map { $0.item }, [.downloads, .share, .newTab, .tabOverview])
        // Edit mode shows Downloads always.
        XCTAssertEqual(layout.rendered(.right, showsDownloads: false, editing: true)[0].slots, [8, 9, 10, 11])
        // `always_show_downloads` does too.
        var always = layout
        always.alwaysShowDownloads = true
        XCTAssertEqual(always.rendered(.right, showsDownloads: false, editing: false)[0].slots, [8, 9, 10, 11])
        // An entry with nothing left is dropped.
        let onlyExtensions = ToolbarLayout(left: [.item(.extensions)], right: [])
        XCTAssertTrue(onlyExtensions.rendered(.left, showsDownloads: false, editing: false).isEmpty)
    }

    func testTheEditorListsEveryItemOfTheFile() {
        let layout = ToolbarLayout.standard
        let right = layout.editorEntries(.right)
        XCTAssertEqual(right.count, 2)
        XCTAssertEqual(right[0].cells.map { $0.item }, [.extensions])
        XCTAssertFalse(right[0].isPill)
        XCTAssertTrue(right[1].isPill)
        XCTAssertEqual(right[1].cells.map { $0.slot }, [8, 9, 10, 11])
        XCTAssertEqual(layout.editorEntries(.left).flatMap { $0.cells }.count, 7)
    }

    // MARK: Palette and drags

    func testThePaletteOffersWhatIsMissingGrouped() {
        let standard = ToolbarChoice.choices(for: .standard)
        let labels = standard.map { $0.label }
        XCTAssertTrue(labels.contains("Copy Link") && labels.contains("Flexible Space"))
        XCTAssertFalse(labels.contains("Back/Forward") || labels.contains("Home"))
        // The page tools are on the Mac; what is still a gap is not offered.
        XCTAssertTrue(labels.contains("Print") && labels.contains("Reader") && labels.contains("Find on Page"))
        XCTAssertTrue(labels.contains("Translate"), "page translation is on the Mac now")
        XCTAssertFalse(labels.contains("Responsive Design Mode"))
        let order = ToolbarPaletteGroup.allCases
        let ranks = standard.map { order.firstIndex(of: $0.group) ?? 0 }
        XCTAssertEqual(ranks, ranks.sorted(), "grouped in the palette's order")

        let empty = ToolbarChoice.choices(for: ToolbarLayout(left: [], right: []))
        XCTAssertEqual(empty.first?.entry, .pill([.back, .forward]))
        XCTAssertTrue(empty.contains { $0.entry == .item(.back) })
    }

    func testTheDragPayloadRoundTrips() {
        for drag in [ToolbarDrag.slot(0), .slot(11), .add(.item(.print)), .add(.pill([.back, .forward]))] {
            XCTAssertEqual(ToolbarDrag(text: drag.text), drag)
        }
        XCTAssertNil(ToolbarDrag(text: "hello"))
        XCTAssertNil(ToolbarDrag(text: "axion-toolbar-slot:x"))
        XCTAssertNil(ToolbarDrag(text: "axion-toolbar-add:back,nope"))
        XCTAssertNil(ToolbarDrag(text: "axion-toolbar-add:"))
    }
}
