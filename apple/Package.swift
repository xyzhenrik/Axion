// swift-tools-version:6.2
//
// Axion's Apple frontends: SwiftUI over the UI-free Rust core (crates/axion-ffi, UniFFI).
//
// Before building, `scripts/build-core.sh` must have produced
//   Frameworks/AxionCore.xcframework   (libaxion_ffi.a + the C header and module map)
//   Sources/AxionFFI/axion_ffi.swift   (the generated UniFFI bindings)
// Neither is committed. See README.md.
//
// Targets:
//   AxionFFI   the generated bindings (nothing hand-written)
//   AxionActivity  the download Live Activity's attributes and content state (iOS; plain values
//              elsewhere), shared by the app and the widget extension
//   AxionKit   Swift wrappers with plain Swift types; the only target that imports AxionFFI
//   AxionUI    SwiftUI views and view models shared by macOS and iOS/iPadOS
//   AxionMac   the macOS app (an executable; scripts/bundle-app.sh wraps it into Axion.app)
//   AxionMobile  the iOS/iPadOS app's views and launch logic (all inside `#if os(iOS)`, so it
//              is an empty module on macOS). The installable app is the Xcode project made
//              from AxionIOS/project.yml (XcodeGen); it holds only the `@main` shell.
//
// macOS 26 / iOS 26 only (user decision): the apps use Liquid Glass and the newest SwiftUI
// without fallbacks. Tools 6.2 is needed for the `.v26` platforms; the code stays in the
// Swift 5 language mode (no strict concurrency checking yet).

import PackageDescription

let package = Package(
    name: "Axion",
    platforms: [.macOS(.v26), .iOS(.v26)],
    products: [
        .library(name: "AxionActivity", targets: ["AxionActivity"]),
        .library(name: "AxionKit", targets: ["AxionKit"]),
        .library(name: "AxionUI", targets: ["AxionUI"]),
        .library(name: "AxionMobile", targets: ["AxionMobile"]),
        .executable(name: "AxionMac", targets: ["AxionMac"]),
    ],
    targets: [
        .binaryTarget(name: "AxionCore", path: "Frameworks/AxionCore.xcframework"),
        .target(
            name: "AxionFFI",
            dependencies: ["AxionCore"],
            linkerSettings: [
                // System libraries the Rust static library may reference (TLS roots, proxy
                // settings, DNS). Linking one that is not used costs nothing.
                .linkedFramework("Security"),
                .linkedFramework("SystemConfiguration"),
                .linkedFramework("CoreFoundation"),
                .linkedLibrary("resolv"),
                .linkedLibrary("iconv"),
            ]
        ),
        .target(name: "AxionActivity"),
        .target(name: "AxionKit", dependencies: ["AxionFFI"]),
        // The start page's wallpapers (Resources/Wallpapers: copies of assets/wallpapers, about
        // 0.9 MB in all) are a resource folder of this target.
        .target(
            name: "AxionUI", dependencies: ["AxionKit", "AxionActivity"],
            resources: [.copy("Resources/Wallpapers")]),
        .target(name: "AxionMobile", dependencies: ["AxionKit", "AxionUI", "AxionActivity"]),
        .executableTarget(name: "AxionMac", dependencies: ["AxionKit", "AxionUI"]),
        .testTarget(name: "AxionKitTests", dependencies: ["AxionKit"]),
        // BrowserModel's tab logic (pin order, mute) with a page host without an engine.
        .testTarget(name: "AxionUITests", dependencies: ["AxionKit", "AxionUI", "AxionActivity"]),
    ],
    swiftLanguageModes: [.v5]
)
