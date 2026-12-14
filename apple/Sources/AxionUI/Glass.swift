import SwiftUI

// System Liquid Glass where the SDK and the OS have it (macOS 26 / iOS 26), a material
// otherwise. `#if compiler(>=6.2)` keeps the file building with Xcode 16 (no `glassEffect`
// in its SDK); `#available` picks the fallback at run time on older systems.

#if compiler(>=6.2)
    extension View {
        /// A glass background in `shape` (for floating controls only; forms are never glass).
        @ViewBuilder
        public func axionGlass<S: Shape>(in shape: S) -> some View {
            if #available(macOS 26.0, iOS 26.0, *) {
                self.glassEffect(.regular, in: shape)
            } else {
                self.background(.regularMaterial, in: shape)
            }
        }
    }
#else
    extension View {
        /// A glass background in `shape` (for floating controls only; forms are never glass).
        public func axionGlass<S: Shape>(in shape: S) -> some View {
            self.background(.regularMaterial, in: shape)
        }
    }
#endif
