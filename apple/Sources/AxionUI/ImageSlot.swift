import Observation

#if os(macOS)
    import AppKit
#else
    import UIKit
#endif

/// One observed picture (a tab's thumbnail, a site's icon). Stores keep one slot per key in a
/// dictionary that is not observed itself, so a view showing one picture redraws when that
/// picture changes and not when any other one arrives (one observed `[key: image]` dictionary
/// redrew every card and icon on screen for each new picture).
@MainActor
@Observable
final class ImageSlot {
    var image: PlatformImage?

    init(image: PlatformImage? = nil) {
        self.image = image
    }
}
