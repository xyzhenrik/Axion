import CoreGraphics
import Foundation

/// A tab's link to the start page, as session restore keeps it (`TabStateArchive.homeMarks`).
/// The core's session tables know only addresses, so this lives next to WebKit's per-tab state.
public struct HomeMark: Codable, Hashable, Sendable {
    /// The tab's history began on the start page (Back from its first page returns there).
    public var startsAtHome: Bool
    /// The start page is shown now, over the tab's loaded page (Forward returns to the page).
    public var showsHome: Bool

    public init(startsAtHome: Bool, showsHome: Bool) {
        self.startsAtHome = startsAtHome
        self.showsHome = showsHome
    }
}

/// The iPhone's left-edge swipe that returns to the start page (WebKit's own back gesture has
/// nothing to go back to there).
public enum HomeSwipe {
    /// Whether a drag from the left edge that ended at `translation` points with `velocityX`
    /// points per second (in a page `width` points wide) returns to the start page.
    public static func commits(
        translation: CGFloat, velocityX: CGFloat, width: CGFloat, distanceFraction: CGFloat = 0.33,
        minimumVelocity: CGFloat = 600
    ) -> Bool {
        guard translation > 0 else { return false }
        if translation >= max(width, 1) * distanceFraction { return true }
        return velocityX >= minimumVelocity && translation >= 20
    }
}
