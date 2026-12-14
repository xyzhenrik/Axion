# Axion for Apple platforms

Native SwiftUI apps over the UI-free Rust core (`crates/axion-ffi`, UniFFI). This folder holds
the macOS app (0.9.0, phase 1: skeleton) and the views the iOS/iPadOS app (1.0.0) will reuse.
Design: Safari for the browser chrome, System Settings for the settings (see the macOS design
spec in the local docs).

## Layout

| Path | What |
|---|---|
| `Package.swift` | SwiftPM package, macOS 14+ / iOS 17+ |
| `Sources/AxionFFI/` | the generated `axion_ffi.swift` (not committed, made by `build-core.sh`) |
| `Frameworks/AxionCore.xcframework` | `libaxion_ffi.a` + header + module map (not committed) |
| `Sources/AxionKit/` | Swift wrappers with plain Swift types; the only target importing `AxionFFI` |
| `Sources/AxionUI/` | shared SwiftUI: `BrowserModel`, address field + suggestions, tab bar, start page, sidebar, Settings from the schema, `PageHost` |
| `Sources/AxionMac/` | the macOS app: scenes, toolbar, launch options, demo data, CI capture mode |
| `Tests/AxionKitTests/` | XCTest for the wrappers (temp profile, bookmarks, search everything, schema, `tr`) |
| `scripts/build-core.sh` | Rust static library, Swift bindings, xcframework |
| `scripts/bundle-app.sh` | `swift build` + `build/Axion.app` (ad-hoc signed) |
| `scripts/capture.sh` | launches the app and takes screenshots |

Rules carried over from the Rust side:
- Interface strings are English and go through the core: `@Environment(\.localizer) var t`,
  then `t("Bookmarks")` (German comes from `crates/axion-i18n/locales/de.toml`). Strings that the
  catalog does not have yet stay English: the catalog scanner only reads Rust sources so far.
- Settings rows are generated from `configSchemaJson()`; never hand-write a settings row for a key.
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
  `light-page` (example.org loaded) in German and `en-light-settings` in English. The app draws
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
`--seed-demo`, `--url URL`, `--capture-dir DIR` (+ `--capture-after S`, `--capture-prefix P`,
`--capture-linger S`, `--capture-timeout S`; see `LaunchOptions.swift`). The profile lives in `~/Library/Application Support/Axion/Profile`
unless `AXION_PROFILE_DIR` / `AXION_CONFIG_DIR` point elsewhere (use throwaway ones for tests).

## Not done yet (phase 1 limits)

- Settings show the schema defaults; edits stay in memory (needs config read/write in axion-ffi).
- No keyboard shortcuts: keybinds must come from the core keymap, not yet exported.
- One window; tab bar without drag, pinning, overflow; no favicons; no tab overview.
- Only `aarch64-apple-darwin` (no Intel slice, no iOS build yet).
