import AxionUI
import CoreGraphics
import XCTest

// The tab overview's grid, zoom and Tabs | Private switch (pure values).

final class TabOverviewLayoutTests: XCTestCase {
    private func pad() -> TabOverviewLayout { TabOverviewLayout(isRegular: true) }
    private func phone() -> TabOverviewLayout { TabOverviewLayout(isRegular: false) }

    func testIPadCardsAreLandscapeWithThePagesAspect() {
        let aspect = pad().pictureAspect(pageSize: CGSize(width: 1000, height: 650))
        XCTAssertEqual(aspect, 0.65, accuracy: 0.001)
        XCTAssertLessThan(aspect, 1)
    }

    func testIPadCardsStayLandscapeForAPortraitPage() {
        XCTAssertLessThan(pad().pictureAspect(pageSize: CGSize(width: 800, height: 1100)), 1)
        XCTAssertLessThan(pad().pictureAspect(pageSize: nil), 1)
    }

    func testIPhoneCardsArePortrait() {
        XCTAssertGreaterThan(phone().pictureAspect(pageSize: CGSize(width: 390, height: 844)), 1)
        XCTAssertGreaterThan(phone().pictureAspect(pageSize: nil), 1)
    }

    // MARK: iPad top bar (`CentredRowPlacement`)

    func testTheSwitchIsCentredWhenThereIsRoom() {
        let x = CentredRowPlacement.middleX(width: 800, leading: 100, middle: 160, trailing: 200, gap: 10)
        XCTAssertEqual(x, 320)
    }

    func testTheSwitchMovesAsideForAWideTrailingPart() {
        // The open search field: the switch ends one gap before it instead of running into it.
        let x = CentredRowPlacement.middleX(width: 800, leading: 60, middle: 160, trailing: 400, gap: 10)
        XCTAssertEqual(x + 160, 800 - 400 - 10)
        XCTAssertGreaterThanOrEqual(x, 60 + 10)
    }

    func testTheTrailingPartGetsOnlyTheRoomLeft() {
        let room = CentredRowPlacement.trailingRoom(width: 700, leading: 60, middle: 160, gap: 10)
        XCTAssertEqual(room, 460)
        let x = CentredRowPlacement.middleX(width: 700, leading: 60, middle: 160, trailing: room, gap: 10)
        XCTAssertEqual(x, 70)
        XCTAssertEqual(CentredRowPlacement.trailingRoom(width: 100, leading: 60, middle: 160, gap: 10), 0)
    }

    func testIPhoneHasTwoColumnsInPortrait() {
        XCTAssertEqual(phone().columns(width: 390), 2)
        XCTAssertEqual(phone().columns(width: 320), 2)
    }

    func testIPadHasMoreColumnsThanTheIPhoneAndMoreWhenWider() {
        let narrow = pad().columns(width: 900)
        let wide = pad().columns(width: 1376)
        XCTAssertGreaterThanOrEqual(narrow, 2)
        XCTAssertGreaterThan(wide, narrow)
        XCTAssertLessThanOrEqual(wide, pad().maximumColumns)
    }

    func testCardsFillTheRowExactly() {
        for layout in [pad(), phone()] {
            for width in [320.0, 390, 744, 900, 1180, 1376] as [CGFloat] {
                let count = CGFloat(layout.columns(width: width))
                let card = layout.cardWidth(width: width)
                let total = count * card + (count - 1) * layout.spacing + 2 * layout.padding
                XCTAssertEqual(total, width, accuracy: 0.01)
                XCTAssertGreaterThan(card, 0)
            }
        }
    }

    func testPictureHeightFollowsTheAspect() {
        let height = pad().pictureHeight(cardWidth: 300, pageSize: CGSize(width: 1000, height: 700))
        XCTAssertEqual(height, 210)
    }
}

final class OverviewZoomTests: XCTestCase {
    private let page = CGRect(x: 0, y: 100, width: 1000, height: 700)
    private let card = CGRect(x: 40, y: 80, width: 300, height: 210)

    func testTheEndsAreThePageAndTheCard() {
        XCTAssertEqual(OverviewZoom.rect(from: page, to: card, progress: 0), page)
        XCTAssertEqual(OverviewZoom.rect(from: page, to: card, progress: 1), card)
    }

    func testItNeverGrowsPastThePage() {
        for p in [-0.2, 0, 0.25, 0.5, 0.75, 1, 1.2] as [CGFloat] {
            let rect = OverviewZoom.rect(from: page, to: card, progress: p)
            XCTAssertLessThanOrEqual(rect.width, page.width)
            XCTAssertGreaterThanOrEqual(rect.width, card.width)
        }
    }

    func testThePictureKeepsItsAspect() {
        XCTAssertEqual(OverviewZoom.fittedHeight(imageSize: CGSize(width: 500, height: 350), width: 300), 210)
        XCTAssertEqual(OverviewZoom.fittedHeight(imageSize: .zero, width: 300), 0)
    }

    func testClosingIsQuickerThanOpening() {
        XCTAssertLessThan(OverviewZoom.closeDuration, OverviewZoom.openDuration)
        XCTAssertLessThan(OverviewZoom.cardsDelay, OverviewZoom.titlesDelay)
    }
}

final class OverviewSetsTests: XCTestCase {
    func testTheOrderPerSizeClass() {
        XCTAssertEqual(OverviewSets.order(isRegular: true), [.tabs, .privateTabs])
        XCTAssertEqual(OverviewSets.order(isRegular: false), [.privateTabs, .tabs])
    }

    func testTabsKeepsAShownGroup() {
        let group = TabSet.group(UUID())
        XCTAssertEqual(OverviewSets.segment(of: group), .tabs)
        XCTAssertEqual(OverviewSets.set(for: .tabs, current: group), group)
        XCTAssertEqual(OverviewSets.set(for: .tabs, current: .privateTabs), .normal)
        XCTAssertEqual(OverviewSets.set(for: .privateTabs, current: .normal), .privateTabs)
    }

    func testASwipeMovesAlongTheOrder() {
        let order = OverviewSets.order(isRegular: true)
        XCTAssertEqual(OverviewSets.segment(after: .nextTab, from: .tabs, order: order), .privateTabs)
        XCTAssertNil(OverviewSets.segment(after: .nextTab, from: .privateTabs, order: order))
        XCTAssertEqual(OverviewSets.segment(after: .previousTab, from: .privateTabs, order: order), .tabs)
        XCTAssertNil(OverviewSets.segment(after: .previousTab, from: .tabs, order: order))
    }

    func testTheGridSlidesInTheSwitchesDirection() {
        let order = OverviewSets.order(isRegular: true)
        XCTAssertTrue(OverviewSets.isForward(from: .tabs, to: .privateTabs, order: order))
        XCTAssertFalse(OverviewSets.isForward(from: .privateTabs, to: .tabs, order: order))
    }
}
