import AxionKit
import AxionUI
import Foundation
import XCTest

// Inline completion of the address, the media report parsing, the field's icon rules and the
// iPad toolbar's layout rules (all pure).

final class InlineCompletionTests: XCTestCase {
    private let candidates = [
        "https://www.mangoclient.com/blog/post?id=3", "https://mangoclient.com/", "https://example.org/docs/intro",
        "https://blog.mangoclient.com/",
    ]

    func testCompletesTheHostAtItsStart() {
        XCTAssertEqual(InlineCompletion.complete(typed: "mango", candidates: candidates), "mangoclient.com")
        XCTAssertEqual(InlineCompletion.complete(typed: "ex", candidates: candidates), "example.org")
    }

    func testKeepsTheTypedSpelling() {
        XCTAssertEqual(InlineCompletion.complete(typed: "MaNgo", candidates: candidates), "MaNgoclient.com")
    }

    func testNeverCompletesInTheMiddleOfAWord() {
        XCTAssertNil(InlineCompletion.complete(typed: "client", candidates: candidates))
        XCTAssertNil(InlineCompletion.complete(typed: "angoclient", candidates: candidates))
    }

    func testWWWIsSkippedUnlessTyped() {
        XCTAssertEqual(InlineCompletion.complete(typed: "www.mango", candidates: candidates), "www.mangoclient.com")
        XCTAssertNil(InlineCompletion.complete(typed: "www.example", candidates: candidates))
    }

    func testTheFirstFittingCandidateWins() {
        let ordered = ["https://mangosteen.org/", "https://mangoclient.com/"]
        XCTAssertEqual(InlineCompletion.complete(typed: "mango", candidates: ordered), "mangosteen.org")
        XCTAssertEqual(InlineCompletion.complete(typed: "mangoc", candidates: ordered), "mangoclient.com")
    }

    func testAPathCompletesToThePage() {
        XCTAssertEqual(
            InlineCompletion.complete(typed: "example.org/d", candidates: candidates), "example.org/docs/intro")
        // A host-only text never gets a path.
        XCTAssertEqual(InlineCompletion.complete(typed: "example.o", candidates: candidates), "example.org")
    }

    func testATypedSchemeIsKept() {
        XCTAssertEqual(
            InlineCompletion.complete(typed: "https://mango", candidates: candidates), "https://mangoclient.com")
    }

    func testNothingLeftToCompleteGivesNil() {
        XCTAssertNil(InlineCompletion.complete(typed: "mangoclient.com", candidates: candidates))
        XCTAssertNil(InlineCompletion.complete(typed: "zzz", candidates: candidates))
        XCTAssertNil(InlineCompletion.complete(typed: "", candidates: candidates))
    }

    func testASpaceNeverCompletes() {
        // "mango client" is a search: no completion once the text has a space, even though
        // "mango" completes on its own.
        XCTAssertNotNil(InlineCompletion.complete(typed: "mango", candidates: candidates))
        XCTAssertNil(InlineCompletion.complete(typed: "mango ", candidates: candidates))
        XCTAssertNil(InlineCompletion.complete(typed: "mango client", candidates: candidates))
        XCTAssertNil(InlineCompletion.complete(typed: " mango", candidates: candidates))
        XCTAssertNil(InlineCompletion.complete(typed: "mango\tclient", candidates: candidates))
    }

    func testAddressesWithCredentialsOrOtherSchemesAreIgnored() {
        XCTAssertNil(InlineCompletion.complete(typed: "user", candidates: ["https://user:pw@host.example/"]))
        XCTAssertNil(InlineCompletion.complete(typed: "fi", candidates: ["file:///tmp/a.html", "about:blank"]))
    }

    func testOnlyForwardTypingCompletes() {
        XCTAssertTrue(InlineCompletion.isTypingForward(from: "man", to: "mang"))
        XCTAssertTrue(InlineCompletion.isTypingForward(from: "", to: "m"))
        // Backspace (also of a selected completion) and edits in the middle do not.
        XCTAssertFalse(InlineCompletion.isTypingForward(from: "mango", to: "mang"))
        XCTAssertFalse(InlineCompletion.isTypingForward(from: "mango", to: "mango"))
        XCTAssertFalse(InlineCompletion.isTypingForward(from: "mango", to: "maxngo"))
    }

    func testTypingTheNextCharacterKeepsTheCompletion() {
        XCTAssertEqual(InlineCompletion.advance(shown: "aniworld.to", typed: "aniw"), "aniworld.to")
        // The typed spelling wins.
        XCTAssertEqual(InlineCompletion.advance(shown: "aniworld.to", typed: "aniW"), "aniWorld.to")
        XCTAssertNil(InlineCompletion.advance(shown: "aniworld.to", typed: "anio"))
        XCTAssertNil(InlineCompletion.advance(shown: "aniworld.to", typed: "aniworld.to"))
        XCTAssertNil(InlineCompletion.advance(shown: "aniworld.to", typed: ""))
        XCTAssertNil(InlineCompletion.advance(shown: "aniworld.to", typed: "ani "))
    }

    func testAKeyReplacesTheSelectedCompletion() {
        // `ani|world.to` + `o`: the field replaced the selected part.
        XCTAssertEqual(
            InlineCompletion.edit(typed: "ani", shown: "aniworld.to", accepted: false, text: "anio"),
            .typed("anio", forward: true))
        XCTAssertEqual(
            InlineCompletion.edit(typed: "ani", shown: "aniworld.to", accepted: false, text: "aniw"),
            .typed("aniw", forward: true))
    }

    func testAKeyAfterAnUnselectedCompletionStillReplacesIt() {
        // The selection had not landed yet: the key went after the completion. It must not
        // leave the completion's letters in the field.
        XCTAssertEqual(
            InlineCompletion.edit(typed: "ani", shown: "aniworld.to", accepted: false, text: "aniworld.too"),
            .typed("anio", forward: true))
        XCTAssertEqual(
            InlineCompletion.edit(typed: "ani", shown: "aniworld.to", accepted: false, text: "aniworld.tow"),
            .typed("aniw", forward: true))
    }

    func testBackspaceRemovesTheCompletionFirst() {
        XCTAssertEqual(
            InlineCompletion.edit(typed: "ani", shown: "aniworld.to", accepted: false, text: "ani"),
            .removed(typed: "ani"))
        // Without the selection, Backspace took the completion's last letter.
        XCTAssertEqual(
            InlineCompletion.edit(typed: "ani", shown: "aniworld.to", accepted: false, text: "aniworld.t"),
            .removed(typed: "ani"))
    }

    func testTheCompletionItselfIsNoEdit() {
        XCTAssertEqual(
            InlineCompletion.edit(typed: "ani", shown: "aniworld.to", accepted: false, text: "aniworld.to"),
            .unchanged)
    }

    func testATakenCompletionIsPlainText() {
        XCTAssertEqual(
            InlineCompletion.edit(typed: "ani", shown: "aniworld.to", accepted: true, text: "aniworld.to/"),
            .typed("aniworld.to/", forward: true))
        XCTAssertEqual(
            InlineCompletion.edit(typed: "ani", shown: "aniworld.to", accepted: true, text: "aniworld.t"),
            .typed("aniworld.t", forward: false))
    }

    func testAnEditInTheMiddleDoesNotComplete() {
        XCTAssertEqual(
            InlineCompletion.edit(typed: "ani", shown: "aniworld.to", accepted: false, text: "axni"),
            .typed("axni", forward: false))
    }

    func testOnlyMovingIntoTheCompletionTakesIt() {
        // `ani|world.to`: typed 3, shown 11.
        XCTAssertFalse(InlineCompletion.selectionAccepts(typedLength: 3, shownLength: 11, lower: 3, upper: 11))
        XCTAssertFalse(InlineCompletion.selectionAccepts(typedLength: 3, shownLength: 11, lower: 11, upper: 11))
        XCTAssertTrue(InlineCompletion.selectionAccepts(typedLength: 3, shownLength: 11, lower: 5, upper: 5))
        XCTAssertTrue(InlineCompletion.selectionAccepts(typedLength: 3, shownLength: 11, lower: 0, upper: 11))
    }

    func testTheOptionsReadTheKey() {
        XCTAssertTrue(AddressBarOptions().inlineAutocomplete)
        let off = AddressBarOptions { $0 == "address.inline_autocomplete" ? .bool(false) : nil }
        XCTAssertFalse(off.inlineAutocomplete)
    }
}

final class PageMediaTests: XCTestCase {
    func testParsesAPlayableElement() {
        let media = PageMedia.parse([
            "src": "https://cdn.example/v.mp4", "duration": 93.5, "title": " Clip ", "playing": true,
        ])
        XCTAssertEqual(media?.src, "https://cdn.example/v.mp4")
        XCTAssertEqual(media?.duration, 93.5)
        XCTAssertEqual(media?.title, "Clip")
        XCTAssertEqual(media?.playing, true)
    }

    func testRejectsWhatCannotGoOnAPlaylist() {
        XCTAssertNil(PageMedia.parse(nil))
        XCTAssertNil(PageMedia.parse(["src": "blob:https://x/1", "duration": 10]))
        XCTAssertNil(PageMedia.parse(["src": "https://x/v.mp4", "duration": 0]))
        XCTAssertNil(PageMedia.parse(["src": "https://x/v.mp4", "duration": Double.infinity]))
        XCTAssertNil(PageMedia.parse(["src": "https://x/v.mp4"]))
        XCTAssertNil(PageMedia.parse(["duration": 10]))
    }

    func testBestPrefersPlayingThenLongest() {
        let short = PageMedia(src: "https://x/a.mp4", duration: 10)
        let long = PageMedia(src: "https://x/b.mp4", duration: 600)
        let playing = PageMedia(src: "https://x/c.mp4", duration: 5, playing: true)
        XCTAssertEqual(PageMedia.best(of: [short, long]), long)
        XCTAssertEqual(PageMedia.best(of: [short, long, playing]), playing)
        XCTAssertNil(PageMedia.best(of: []))
    }

    func testParsesAListAndSkipsWhatIsNotPlayable() {
        let list = PageMedia.parseList([
            ["src": "https://x/a.mp4", "duration": 10, "heading": " First "],
            ["src": "blob:https://x/2", "duration": 10],
            ["src": "https://x/b.mp4", "duration": 20, "poster": "https://x/p.jpg"],
        ])
        XCTAssertEqual(list.map(\.src), ["https://x/a.mp4", "https://x/b.mp4"])
        XCTAssertEqual(list.first?.heading, "First")
        XCTAssertEqual(list.last?.poster, "https://x/p.jpg")
        XCTAssertTrue(PageMedia.parseList(nil).isEmpty)
        XCTAssertTrue(PageMedia.parseList("not a list").isEmpty)
    }

    func testCandidatesPutThePlayingOneFirstAndKeepThePageOrder() {
        let one = PageMedia(src: "https://x/1.mp4", duration: 10)
        let two = PageMedia(src: "https://x/2.mp4", duration: 20)
        let three = PageMedia(src: "https://x/3.mp4", duration: 30, playing: true)
        let four = PageMedia(src: "https://x/4.mp4", duration: 40)
        XCTAssertEqual(PageMedia.candidates(of: [one, two, three, four]).map(\.src),
            ["https://x/3.mp4", "https://x/1.mp4", "https://x/2.mp4", "https://x/4.mp4"])
        XCTAssertEqual(PageMedia.candidates(of: [one, two]).map(\.src), ["https://x/1.mp4", "https://x/2.mp4"])
        XCTAssertTrue(PageMedia.candidates(of: []).isEmpty)
    }

    func testCandidatesAreDedupedByAddressAndCapped() {
        let plain = PageMedia(src: "https://x/1.mp4", duration: 10)
        let named = PageMedia(
            src: "https://x/1.mp4", duration: 10, poster: "https://x/p.jpg", playing: true, heading: "Intro")
        let merged = PageMedia.candidates(of: [plain, named])
        XCTAssertEqual(merged.count, 1)
        XCTAssertTrue(merged[0].playing)
        XCTAssertEqual(merged[0].poster, "https://x/p.jpg")
        XCTAssertEqual(merged[0].heading, "Intro")
        let many = (0..<25).map { PageMedia(src: "https://x/\($0).mp4", duration: 5) }
        XCTAssertEqual(PageMedia.candidates(of: many).count, PageMedia.maxCandidates)
    }

    func testDurationText() {
        XCTAssertEqual(PageMedia.durationText(65.9), "1:05")
        XCTAssertEqual(PageMedia.durationText(3723), "1:02:03")
        XCTAssertEqual(PageMedia.durationText(9), "0:09")
        XCTAssertEqual(PageMedia.durationText(.infinity), "0:00")
    }

    func testAChosenMediaWinsOverThePagesBestInTheAddition() {
        let best = PageMedia(src: "https://x/best.mp4", duration: 600)
        let other = PageMedia(src: "https://x/other.mp4", duration: 30, heading: "Trailer")
        let page = PageState(
            url: URL(string: "https://example.org/watch"), title: "Watch", media: best, medias: [best, other])
        XCTAssertEqual(PlaylistAddition.make(page: page)?.mediaURL, "https://x/best.mp4")
        let chosen = PlaylistAddition.make(page: page, chosen: other)
        XCTAssertEqual(chosen?.mediaURL, "https://x/other.mp4")
        XCTAssertEqual(chosen?.title, "Trailer")
    }

    func testThePlaylistAdditionUsesTheMediaTitleThenThePageTitle() {
        var page = PageState(
            url: URL(string: "https://example.org/watch"), title: "Watch",
            media: PageMedia(src: "https://cdn.example/v.mp4", duration: 60, title: "Clip"))
        XCTAssertEqual(PlaylistAddition.make(page: page)?.title, "Clip")
        XCTAssertEqual(PlaylistAddition.make(page: page)?.pageURL, "https://example.org/watch")
        XCTAssertEqual(PlaylistAddition.make(page: page)?.mediaURL, "https://cdn.example/v.mp4")
        page.media?.title = ""
        XCTAssertEqual(PlaylistAddition.make(page: page)?.title, "Watch")
        page.media = nil
        XCTAssertNil(PlaylistAddition.make(page: page))
        XCTAssertNil(PlaylistAddition.make(page: PageState(url: URL(string: "file:///a.mp4"), media: PageMedia(src: "https://x/a.mp4", duration: 3))))
    }
}

final class AddressFieldIconsTests: XCTestCase {
    private func icons(
        _ page: PageState, start: Bool = false, editing: Bool = false, indicator: Bool = true,
        media: Bool = false, inPlaylist: Bool = false, reload: Bool = true
    ) -> AddressFieldIcons {
        AddressFieldIcons.make(
            page: page, isStartPage: start, editing: editing, showsAudioIndicator: indicator,
            canAddToPlaylist: media, inPlaylist: inPlaylist, reloadAvailable: reload)
    }

    func testSpeakerRules() {
        XCTAssertNil(icons(PageState()).speaker)
        XCTAssertEqual(icons(PageState(isPlayingAudio: true)).speaker, .playing)
        XCTAssertEqual(icons(PageState(isPlayingAudio: true, isMuted: true)).speaker, .muted)
        XCTAssertEqual(icons(PageState(isMuted: true)).speaker, .muted)
        XCTAssertNil(icons(PageState(isPlayingAudio: true), indicator: false).speaker)
        XCTAssertNil(icons(PageState(isPlayingAudio: true), editing: true).speaker)
        XCTAssertNil(icons(PageState(isPlayingAudio: true), start: true).speaker)
        XCTAssertEqual(AddressFieldIcons.Speaker.playing.symbol, "speaker.wave.2.fill")
        XCTAssertEqual(AddressFieldIcons.Speaker.muted.symbol, "speaker.slash.fill")
    }

    func testPlaylistAndReloadRules() {
        let page = PageState()
        XCTAssertTrue(icons(page, media: true).showsPlaylistAdd)
        XCTAssertFalse(icons(page, media: false).showsPlaylistAdd)
        XCTAssertFalse(icons(page, editing: true, media: true).showsPlaylistAdd)
        XCTAssertEqual(icons(page, media: true).playlistSymbol, "text.badge.plus")
        XCTAssertEqual(icons(page, media: true, inPlaylist: true).playlistSymbol, "checkmark")
        XCTAssertFalse(icons(page, media: false, inPlaylist: true).playlistAdded)
        XCTAssertTrue(icons(page).showsReload)
        XCTAssertFalse(icons(page, editing: true).showsReload)
    }
}

final class PadToolbarLayoutTests: XCTestCase {
    func testTheCompactLayoutTakesOverAsTheWindowNarrows() {
        XCTAssertEqual(PadToolbarLayout.tier(detailWidth: 1200), .full)
        XCTAssertEqual(PadToolbarLayout.tier(detailWidth: PadToolbarLayout.fullMinWidth), .full)
        XCTAssertEqual(PadToolbarLayout.tier(detailWidth: 700), .compact)
        XCTAssertEqual(PadToolbarLayout.tier(detailWidth: 500), .compact)
    }

    func testTheFullLayoutKeepsTheSameRoomOnBothSidesOfTheField() {
        for width in stride(from: PadToolbarLayout.fullMinWidth, through: 1600, by: 40) {
            let field = PadToolbarLayout.addressWidth(detailWidth: width)
            // The room left of the field equals the room right of it (the field is centred),
            // unless the maximum width cuts it (then more room is left, still the same on both sides).
            XCTAssertGreaterThanOrEqual((width - field) / 2, PadToolbarLayout.sideReserve)
        }
    }

    func testTheFieldStaysWithinItsBounds() {
        for width in stride(from: CGFloat(300), through: 1600, by: 50) {
            let field = PadToolbarLayout.addressWidth(detailWidth: width)
            XCTAssertGreaterThanOrEqual(field, PadToolbarLayout.minAddressWidth)
            XCTAssertLessThanOrEqual(field, PadToolbarLayout.maxAddressWidth)
        }
    }

    func testTheAddressPanelCoversTheFieldAndALittleMore() {
        let field = CGRect(x: 300, y: 9, width: 445, height: 44)
        let panel = PadToolbarLayout.addressPanelFrame(field: field, bounds: CGSize(width: 1080, height: 700))
        XCTAssertEqual(panel.midX, field.midX, accuracy: 0.001)
        XCTAssertEqual(panel.width, field.width + PadToolbarLayout.panelOutset * 2, accuracy: 0.001)
        XCTAssertEqual(panel.minY, field.minY)
        XCTAssertEqual(panel.maxY, 700 - PadToolbarLayout.panelMargin, accuracy: 0.001)
    }

    func testTheAddressPanelStaysOnScreen() {
        let bounds = CGSize(width: 600, height: 400)
        let wide = PadToolbarLayout.addressPanelFrame(
            field: CGRect(x: -20, y: 9, width: 700, height: 44), bounds: bounds)
        XCTAssertGreaterThanOrEqual(wide.minX, PadToolbarLayout.panelMargin)
        XCTAssertLessThanOrEqual(wide.maxX, bounds.width - PadToolbarLayout.panelMargin + 0.001)
        let atEdge = PadToolbarLayout.addressPanelFrame(
            field: CGRect(x: 500, y: 9, width: 200, height: 44), bounds: bounds)
        XCTAssertLessThanOrEqual(atEdge.maxX, bounds.width - PadToolbarLayout.panelMargin + 0.001)
    }

    func testWithoutAFieldThePanelTakesTwoThirdsCentred() {
        let panel = PadToolbarLayout.addressPanelFrame(field: nil, bounds: CGSize(width: 900, height: 500))
        XCTAssertEqual(panel.width, 600, accuracy: 0.001)
        XCTAssertEqual(panel.midX, 450, accuracy: 0.001)
        XCTAssertEqual(panel.minY, PadToolbarLayout.panelMargin)
    }

    func testTheTabBarShowsFromTheSecondTab() {
        XCTAssertFalse(PadToolbarLayout.showsTabBar(tabCount: 0))
        XCTAssertFalse(PadToolbarLayout.showsTabBar(tabCount: 1))
        XCTAssertTrue(PadToolbarLayout.showsTabBar(tabCount: 2))
    }
}
