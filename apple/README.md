# Axion for Apple platforms

Native SwiftUI apps over the UI-free Rust core (`crates/axion-ffi`, UniFFI). This folder holds
the macOS app (0.9.0, phase 2: settings and shortcuts from the core) and the iOS/iPadOS app
(1.0.0, phase 1: browsing, tabs, library and Settings on iPhone and iPad), both on the same
Swift package.
Design: Safari for the browser chrome, System Settings for the settings (see the macOS design
spec in the local docs).

## Layout

| Path | What |
|---|---|
| `Package.swift` | SwiftPM package, macOS 14+ / iOS 17+ |
| `Sources/AxionFFI/` | the generated `axion_ffi.swift` (not committed, made by `build-core.sh`) |
| `Frameworks/AxionCore.xcframework` | `libaxion_ffi.a` per platform (macOS; with `AXION_APPLE_PLATFORMS` also iOS device and iOS Simulator) + header + module map (not committed) |
| `Sources/AxionKit/` | Swift wrappers with plain Swift types (`AxionProfile`, `AxionSettings`, `SettingsSchema`, `Shortcut`); the only target importing `AxionFFI` |
| `Sources/AxionUI/` | shared SwiftUI (macOS and iOS): `BrowserModel`, address field + suggestions, tab bar, start page, sidebar, Settings from the schema (`SettingsRootView`, `SettingsPane`), `PageHost`, demo data, error banner |
| `Sources/AxionMac/` | the macOS app: scenes, menu commands (`AxionCommands`), toolbar, launch options, CI capture mode |
| `Sources/AxionMobile/` | the iOS/iPadOS app's views and launch logic, all inside `#if os(iOS)` (an empty module on macOS) |
| `AxionIOS/project.yml` | XcodeGen spec of the installable iOS app (`AxionIOS.xcodeproj` is generated, not committed) |
| `AxionIOS/Sources/` | the iOS app's `@main` shell only |
| `Tests/AxionKitTests/` | XCTest for the wrappers (temp profile, bookmarks, search everything, schema, settings read/write round trip, shortcuts, `tr`) |
| `scripts/build-core.sh` | Rust static library, Swift bindings, xcframework |
| `scripts/bundle-app.sh` | `swift build` + `build/Axion.app` (ad-hoc signed) |
| `scripts/capture.sh` | launches the macOS app and takes screenshots |
| `scripts/ios-sim.sh` | picks, boots and prepares an iPhone or iPad simulator |
| `scripts/ios-capture.sh` | launches the iOS app on a simulator and takes a screenshot (`simctl io`) |

Rules carried over from the Rust side:
- Interface strings are English and go through the core: `@Environment(\.localizer) var t`,
  then `t("Bookmarks")` (German comes from `crates/axion-i18n/locales/de.toml`). The catalog
  scanner reads `apple/Sources` too: every literal `t("...")` and `localizer("...")` is a key, so
  `cargo test -p axion-i18n` fails until it is in `de.toml` (`cargo run -p axion-i18n --example
  extract -- de` adds it empty; fill in the German). Write the literal at the call site
  (`t("New Tab")`), never pass English through a variable, or the scanner cannot see it.
- Settings rows are generated from `configSchemaJson()` (labels, panes, boxes, pickers and slider
  ranges come from `crates/axion-config/src/labels.rs`); never hand-write a settings row for a key.
  Values are read and saved through `AxionSettings` (the core's `Settings`: same `config.toml`,
  validation and key-by-key merge as the desktop browser).
- Keyboard shortcuts come from the core's keymap (`AxionSettings.shortcuts()`, the Mac form of
  `[keymap]`: Ctrl is Command, Alt is Option, Super is Control, with Safari's own defaults where
  they differ, see `crates/axion-config/src/shortcuts.rs`). Never write a chord in Swift; only
  the system's own menu items (Settings, Hide, Quit, Minimize, Full Screen) keep macOS defaults.
- The page view is behind `PageHost`. `WebKitPageHost` is a **stand-in** so the skeleton can browse;
  the macOS engine (CEF in SwiftUI or WKWebView) is still an open decision (roadmap section 4).
- System Liquid Glass via `axionGlass(in:)`: `glassEffect` with the macOS 26 SDK on macOS 26,
  a material otherwise. Forms are never glass.

## Iterating without a Mac (CI)

The only place this code compiles is the `Apple app` workflow (`.github/workflows/apple-app.yml`)
on a GitHub macOS runner. It runs on every push that touches `apple/**` or `crates/axion-ffi/**`,
or by hand:

```sh
gh workflow run apple-app.yml --ref my-branch                       # macos-15, newest Xcode
gh workflow run apple-app.yml --ref my-branch -f runner=macos-26    # real Liquid Glass
gh run list --workflow apple-app.yml --limit 3
gh run watch RUN_ID
gh run download RUN_ID -n axion-mac-screenshots -D shots
gh run download RUN_ID -n axion-mac-build-logs -D logs
```

Artifacts:
- `axion-mac-screenshots`: per run `light-main`, `light-settings`, `dark-main`, `dark-settings`,
  `light-page` (example.org loaded) in German and `en-light-settings` in English, and in
  `settings/` one shot per Settings pane (`settings-general`, `settings-tabs`, ...,
  `settings-advanced-all` with every key listed), light, German. The app draws
  its own windows (capture mode, no screen-recording permission needed) and quits by itself:
  `NAME-N-TITLE-cgwindow.png` (the window server's image of the window, faithful),
  `NAME-N-TITLE-inapp.png` (`cacheDisplay`, materials and web content may look flat),
  `NAME-N-TITLE-layer.png` (layer tree, a second opinion), `NAME-capture.log` (every step) and
  `NAME-app.log`. `NAME-N-TITLE.png` and `NAME-fullscreen.png` come from `screencapture` and are
  only there when the runner allows it. The logs are also printed in the job log.
- `axion-mac-build-logs`: `swift-build.log`, `swift-test.log`, `xcodebuild.log` (the xcodebuild
  step may fail without failing the job; SwiftPM is the gate).
- `axion-mac-app`: `Axion-debug.zip`, the ad-hoc signed debug app to try on a Mac
  (`xattr -dr com.apple.quarantine Axion.app` after unzipping, then open it).

When a run fails: the first error in `swift-build.log` or the job log is what to fix; Swift
reports errors per file and line, so read the log, change the file, push, run again.

## On a Mac

```sh
rustup target add aarch64-apple-darwin
apple/scripts/build-core.sh
apple/scripts/bundle-app.sh debug
cd apple && swift test
open apple/build/Axion.app
```

`open apple/Package.swift` opens the package in Xcode (run the `AxionMac` scheme).

App options (all optional): `--lang de`, `--appearance light|dark`, `--open-settings`,
`--settings-pane ID` (`general`, `tabs`, `start-page`, ...), `--show-all-keys`,
`--seed-demo`, `--url URL`, `--capture-dir DIR` (+ `--capture-after S`, `--capture-prefix P`,
`--capture-linger S`, `--capture-timeout S`; see `LaunchOptions.swift`). The profile lives in `~/Library/Application Support/Axion/Profile`
unless `AXION_PROFILE_DIR` / `AXION_CONFIG_DIR` point elsewhere (use throwaway ones for tests).

## iOS and iPadOS (1.0.0, phase 1)

The same package, a second app: `AxionMobile` (views and launch logic) over `AxionUI` and
`AxionKit`, pages in **WKWebView** (mandatory on iOS, see below), and a tiny Xcode app target made
from `AxionIOS/project.yml` with [XcodeGen](https://github.com/yonaskolb/XcodeGen) (a SwiftPM
executable cannot be installed on iOS; a generated project keeps nothing hand-edited in git).

- **iPhone** (compact width): Safari's layout. The page fills the screen; the Smart Search field
  floats at the bottom in a glass capsule (`axionGlass`: `glassEffect` with the iOS 26 SDK on
  iOS 26, a material before), the toolbar under it (back, forward, Bookmarks, tabs, more). Sheets:
  tab switcher (grid of cards, New Tab, Done), Bookmarks/History (segmented, swipe to delete a
  bookmark), Settings.
- **iPad** (regular width, also wide Split View): the Mac layout. Sidebar with tabs, Bookmarks
  and History (`LibrarySidebar`), toolbar with the address field, tab bar (`TabStrip`). Every
  scene (iPad window) has its own tabs over the shared profile and settings.
- **Settings**: a searchable list of panes in a sheet (like the Settings app), each pane the same
  generated `SettingsPane` as on the Mac, saved to `config.toml` through the core.
- The profile and settings live in the app container (`Application Support/Axion`), or where
  `AXION_PROFILE_DIR` / `AXION_CONFIG_DIR` point.

App options (`xcrun simctl launch DEVICE org.axionbrowser.Axion ARGS...`; environment variables
as `SIMCTL_CHILD_NAME=value`): `--lang de`, `--appearance light|dark`, `--seed-demo`,
`--url URL` (repeat for more tabs), `--show-tabs`, `--show-library`, `--show-history`,
`--open-settings`, `--settings-pane ID`, `--show-all-keys`, `--sheet-after S` (see
`Sources/AxionMobile/MobileLaunchOptions.swift`). The app writes a few `[axion-ios]` lines to
stderr. Screenshots are taken from outside with `xcrun simctl io DEVICE screenshot` (no capture
mode inside the app).

### Iterating without a Mac (CI)

`.github/workflows/apple-ios.yml` (`Apple iOS`) runs on every push that touches `apple/**`,
`crates/axion-ffi/**`, `crates/axion-config/**` or `crates/axion-i18n/**`, or by hand:

```sh
gh workflow run apple-ios.yml --ref my-branch                       # macos-15, newest Xcode
gh workflow run apple-ios.yml --ref my-branch -f runner=macos-26    # iOS 26 SDK: real Liquid Glass
gh run list --workflow apple-ios.yml --limit 3
gh run download RUN_ID -n axion-ios-screenshots -D shots-ios
gh run download RUN_ID -n axion-ios-build-logs -D logs-ios
```

Steps: Rust core with the macOS, iOS and iOS Simulator slices (`AXION_APPLE_PLATFORMS="macos ios
ios-sim"`), `xcodegen generate`, `xcodebuild build` for `generic/platform=iOS Simulator`
(`ARCHS=arm64`, `CODE_SIGNING_ALLOWED=NO`, then an ad-hoc signature), the AxionKit XCTests on an
iPhone simulator (`xcodebuild test`, the `AxionKitTestsIOS` bundle in the same scheme), an
unsigned device build (allowed to fail), then screenshots on an iPhone and an iPad simulator
(`ios-sim.sh pick` takes the newest runtime the SDK supports).

Artifacts:
- `axion-ios-screenshots`: `iphone/` (`iphone-light-main`, `iphone-dark-main`, `iphone-light-page`,
  `iphone-light-tabs`, `iphone-dark-tabs`, `iphone-light-library`, `iphone-light-history`,
  `iphone-light-settings`, `iphone-dark-settings`, `iphone-light-settings-general`,
  `iphone-light-settings-tabs`, `en-iphone-light-settings`, `en-iphone-light-main`) and `ipad/`
  (`ipad-light-main`, `ipad-dark-main`, `ipad-light-page`, `ipad-dark-page`,
  `ipad-light-settings`, `ipad-dark-settings-general`, `ipad-light-library`), German unless the
  name starts with `en-`; each with `NAME-app.log` (the app's stderr).
- `axion-ios-build-logs`: `build-core.log`, `xcodebuild-list.log`, `xcodebuild-ios-sim.log`,
  `xcodebuild-ios-test.log`, `xcodebuild-ios-device.log`, the simulator runtimes and devices.
- `axion-ios-app`: `AxionIOS-simulator.zip`, the simulator build (drag it onto a booted
  simulator, or `xcrun simctl install booted AxionIOS.app`).

When a run fails, the first `error:` in `xcodebuild-ios-sim.log` is what to fix. Shared code
must keep compiling for both platforms: guard platform API with `#if os(iOS)` / `#if os(macOS)`;
the `Apple app` workflow (macOS) runs on the same pushes and must stay green.

### On a Mac

```sh
rustup target add aarch64-apple-darwin aarch64-apple-ios aarch64-apple-ios-sim
AXION_APPLE_PLATFORMS="macos ios ios-sim" apple/scripts/build-core.sh
brew install xcodegen
cd apple/AxionIOS && xcodegen generate && open AxionIOS.xcodeproj   # run the AxionIOS scheme
```

To run on a device, pick your team under Signing & Capabilities (or set `DEVELOPMENT_TEAM` in
`project.yml` locally); the committed spec has no team.

### Open product decisions (not decided here)

- **Engine in the EU**: WKWebView is mandatory outside the EU. Inside the EU, Apple's browser
  engine entitlement could allow another engine (roadmap: "EU browser-engine entitlement for iOS:
  do we apply?"). The app only talks to `PageHost`, so a second host could be added later.
- **Signing and distribution**: Apple Developer team, App Store vs. TestFlight only, the bundle id
  (`org.axionbrowser.Axion` is used for both the Mac and the iOS app for now, which allows a
  universal purchase but is not settled), the default-browser entitlement
  (`com.apple.developer.web-browser`) and its review, privacy labels.
- **Website data**: the stand-in `WebKitPageHost` keeps no website data (non-persistent store), so
  logins do not survive a relaunch. A real browser needs a persistent store per account, plus
  Shields via `WKContentRuleList`; how they map to Axion's accounts is open.
- **Minimum iOS version**: the package says iOS 17; the roadmap names iOS/iPadOS 27+ for 1.0.0.
- **Settings presentation on iPad**: a sheet with a pane list for now (as on iPhone); a
  full-screen split view like the Mac's `SettingsRootView` is the alternative.

### Not done yet (iOS phase 1 limits)

- Tab cards show a monogram, not a snapshot of the page; no tab groups, private tabs, reader,
  downloads, share sheet or pull-to-refresh; the bar does not hide while scrolling.
- Settings shortcuts are listed but have no effect on iOS (no hardware-keyboard commands yet).
- No UI tests (XCUITest) yet; the screenshots only show the launch states.

## Settings: where they open (to confirm)

The Mac app uses the standard macOS Settings scene (its own window, Command-comma), like Safari
and System Settings. The desktop decision in the local macOS docs (decisions.md, item 2) is
different: nothing of ours is an extra OS window, Settings is a large modal panel centred in the
browser window. Which of the two the Mac app should follow is **open: the user should confirm**.
Moving to a panel means showing `SettingsRootView` in a sheet of `BrowserWindow` instead of the
`Settings` scene; the views do not change.

## Not done yet (phase 2 limits)

- Shortcuts are listed in Settings › Keyboard but changed only in `config.toml` (`[keymap]`);
  no recorder yet.
- Lists, tables and unset optional keys show as read-only text.
- One window; tab bar without drag, pinning, overflow; no favicons; no tab overview.
- Only arm64 slices: `aarch64-apple-darwin`, `aarch64-apple-ios`, `aarch64-apple-ios-sim` (no Intel
  Mac, no Intel simulator).
