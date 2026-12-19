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
| `Package.swift` | SwiftPM package (tools 6.2, Swift 5 language mode), macOS 26+ / iOS 26+ |
| `Sources/AxionFFI/` | the generated `axion_ffi.swift` (not committed, made by `build-core.sh`) |
| `Frameworks/AxionCore.xcframework` | `libaxion_ffi.a` per platform (macOS; with `AXION_APPLE_PLATFORMS` also iOS device and iOS Simulator) + header + module map (not committed) |
| `Sources/AxionKit/` | Swift wrappers with plain Swift types (`AxionProfile`, `AxionSettings`, `SettingsSchema`, `Shortcut`, the settings editors' logic in `SettingsEditors`, the site icon and thumbnail cache keys and files in `ImageCache`, the password vault `VaultStore` with its Keychain secret in `VaultSecretStore`, its other item kinds, password check and export in `VaultItems`, the page autofill in `PageAutofill`); the only target importing `AxionFFI` |
| `Sources/AxionUI/` | shared SwiftUI (macOS and iOS): `BrowserModel`, address field + suggestions, tab bar, start page, sidebar, Settings from the schema (`SettingsRootView`, `SettingsPane`), `PageHost` (page snapshots), `FaviconStore` + `FaviconView` (site icons), demo data, error banner |
| `Sources/AxionMac/` | the macOS app: scenes, menu commands (`AxionCommands`), toolbar, launch options, CI capture mode |
| `Sources/AxionMobile/` | the iOS/iPadOS app's views and launch logic, all inside `#if os(iOS)` (an empty module on macOS) |
| `AxionIOS/project.yml` | XcodeGen spec of the installable iOS app (`AxionIOS.xcodeproj` is generated, not committed) |
| `AxionIOS/Sources/` | the iOS app's `@main` shell only |
| `docs-parity.md` | what differs from the desktop browser because of the platform (Shields) |
| `Tests/AxionUITests/` | XCTest for `BrowserModel`'s tab logic (pin order, mute, `--demo-audio`) with a page host without an engine, and the bookmark and history editing over a temp profile (`BookmarkLibraryTests`) (SwiftPM, macOS) |
| `Tests/AxionKitTests/` | XCTest for the wrappers (temp profile, bookmarks, search everything, schema, settings read/write round trip, shortcuts, `tr`, the settings pickers computed from the user's own lists and the list editors' logic (`SettingsEditorsTests`), the bookmark folder tree, move rules and drag ordering, history day grouping and clear ranges, and the folder, import and export calls (`LibraryTests`), site icon keys and candidates, thumbnail file names, the image file cache, `VaultStore` with the in-memory secret store over the real vault, `VaultItemsTests` and `PageAutofillTests`) |
| `scripts/build-core.sh` | Rust static library, Swift bindings, xcframework |
| `scripts/bundle-app.sh` | `swift build` + `build/Axion.app` (ad-hoc signed) |
| `AppIcon/` | the app icon: `AppIcon.icon` (layered, Icon Composer), `Assets.xcassets` (what the builds use), `preview.png`; made by `scripts/make-app-icon.sh` |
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
  A picker whose choices are not fixed (the search engine: Axion's engines plus the user's own)
  is described as data too: `choices` are the fixed ones, `choices_from` names a list in the
  settings to add (`SettingEntry.allChoices(values:)`). A list key has an `editor` (`strings`,
  `search-engines`) the core assigns in `labels.rs`; the rules of an editor (is this engine
  valid?) are in the core and reach Swift through `axion-ffi` (`checkSearchEngine`), never
  duplicated in Swift. A Swift-only control kind is a bug in the schema path: add it to
  `labels.rs` and `export.rs` first.
- A key the Settings show must take effect. Keys that WebKit or the Apple apps cannot apply are
  hidden (`NOT_ON_APPLE` in `crates/axion-config/src/labels.rs`, with the reason; keys that only
  the iPhone and iPad use are `mobile_only`). Keys that web views follow are read once in
  `AppleSettings` (AxionKit) and mapped to WebKit values in `AppleSettings.policy(for:)`, with a
  site's own choices (the profile's per-site table, same as the desktop) on top;
  `AppleSettingsController` (AxionUI) applies them to every page host. The table of every key is
  in `docs-parity.md`. Adding a settings row means adding it to that table, or hiding it.
- Keyboard shortcuts come from the core's keymap (`AxionSettings.shortcuts()`, the Mac form of
  `[keymap]`: Ctrl is Command, Alt is Option, Super is Control, with Safari's own defaults where
  they differ, see `crates/axion-config/src/shortcuts.rs`). Never write a chord in Swift; only
  the system's own menu items (Settings, Hide, Quit, Minimize, Full Screen) keep macOS defaults.
- The page view is behind `PageHost`. `WebKitPageHost` is a **stand-in** so the skeleton can browse;
  the macOS engine (CEF in SwiftUI or WKWebView) is still an open decision (roadmap section 4).
- macOS 26 / iOS 26 / iPadOS 26 only (user decision): Liquid Glass and the newest SwiftUI are used
  directly, with no `#available` checks, `#if compiler` blocks or material fallbacks. Building needs
  Xcode 26 (the `macos-26` runner).

## App icon

The icon is the Axion mark (our own art, `assets/icons/source`) on a neutral grey background.
Everything lives in `AppIcon/` and is generated by `scripts/make-app-icon.sh` (needs
`rsvg-convert` and ImageMagick; edit the palette and sizes at the top of the script, then rerun
and commit the output; `AppIcon/preview.png` is a flat preview without glass).

- **Layers** (`AppIcon/AppIcon.icon`, an Icon Composer document): one background (the
  document's fill, a light and a dark grey gradient) and one foreground layer, the mark as an
  unmasked 1024 SVG with clean edges (`glyph.svg`, `glyph-dark.svg` for the dark appearance,
  `glyph-mono.svg` spare for a mono/tinted pass). No gloss, shadow, bevel or rounded mask in the
  art: the system adds glass, specular highlights and the corner mask.
- **Asset catalog** (`AppIcon/Assets.xcassets/AppIcon.appiconset`): the same art flattened, 1024
  px opaque PNGs for iOS (any, dark, tinted/greyscale; the system masks them) and the macOS sizes
  16 to 512 @1x/@2x (rounded tile baked in, since a catalog set has no layers). **This is what
  the builds use**: the iOS app (`AxionIOS/project.yml`: catalog in the resources,
  `ASSETCATALOG_COMPILER_APPICON_NAME = AppIcon`) and `scripts/bundle-app.sh` (`actool` makes
  `Assets.car` + `AppIcon.icns`, `iconutil` is the fallback; `Support/Info.plist` names it with
  `CFBundleIconFile` / `CFBundleIconName`). CI prints and checks the icon in both bundles.
- **Dark icon that switches itself** (iPhone and iPad): `AppIconDark.appiconset` in the same
  catalog holds the dark artwork as its only (any) image, made by the same script. The build
  settings `ASSETCATALOG_COMPILER_ALTERNATE_APPICON_NAMES = AppIconDark` and
  `ASSETCATALOG_COMPILER_INCLUDE_ALL_APPICON_ASSETS = YES` put it in the Info.plist under
  `CFBundleIcons > CFBundleAlternateIcons` (CI checks that and `Assets.car`). `AppIconSwitcher`
  (AxionMobile) calls `UIApplication.setAlternateIconName` (public API) when a window becomes
  active or its colour scheme changes: dark sets `AppIconDark`, light goes back to the primary
  `AppIcon`; only while the app is active, debounced, and only when it differs from
  `alternateIconName`. The decision is `AppIconPlan` (AxionUI, unit tested). Setting:
  `appearance.icon_follows_dark_mode` (default on, Settings > Appearance; turning it off resets to
  the primary icon once). Limit: iOS shows its own "You have changed the icon for Axion" alert at
  every change and the icon cannot change while the app is closed; the system's own dark/tinted
  Home Screen styles still work on the primary icon.
- **Not wired**: `AppIcon.icon` is not part of any build yet. Its `icon.json` was written from
  memory of Icon Composer's format and never opened in Icon Composer. To use it (real Liquid
  Glass layers on macOS 26 and iOS 26): open it in Icon Composer (it saves the file in its own
  schema if something differs), then in Xcode add it to the app target and set the primary app
  icon to `AppIcon` (remove the catalog set or rename one of them).

## Start page

`StartPage` (shared by the Mac window, the iPad and the iPhone) draws one of Axion's wallpapers
(`Sources/AxionUI/Resources/Wallpapers`, copies of `assets/wallpapers`, the same names as
`home.background` on the desktop) or the user's own photo, with the top sites (real icons from
`FaviconStore`, ranked from the history by `TopSites`), the bookmarks and the unread Reading List
over it; Edit, Show More and (user decision, 2026-12-18) the site tiles' plates are Liquid Glass. Edit opens `StartPageEditor`: wallpaper picker
(PhotosPicker on iOS, file importer on the Mac; photos are downscaled to 3072 px JPEG into
`<profile>/home/backgrounds/`, the desktop's directory) and the row switches. Settings are the
desktop's `home.*` keys (`show_top_sites`, `show_bookmarks`, `show_reading_list`, `background`,
`background_dim`, ...) read and saved through the core by `StartPageStore`. The privacy summary
card shows Shields' real lifetime numbers (`StartPageStore.privacySummary` from `ShieldsController`,
the `home.show_stats` switch); see `docs-parity.md` for how Shields works on WebKit. The wallpapers are procedurally drawn, so there is no photographer credit;
`StartWallpaper.credit` shows a footer line as soon as one has a name. The Mac bundle script copies
SwiftPM's `Axion_AxionUI.bundle` into `Contents/Resources`.

## Liquid Glass on the Mac (decisions)

The window follows Safari on macOS 26 and Apple's rule that glass belongs to the navigation layer,
never to content:

- **Window**: `Window` scene with `.windowToolbarStyle(.unified(showsTitle: false))` and
  `.toolbar(removing: .title)` (the window keeps its title for the Window menu and VoiceOver);
  the system draws the rounded corners.
- **Sidebar**: `NavigationSplitView` with the system's floating glass sidebar (`LibrarySidebar`),
  with the desktop sidebar's content and order (`crates/axion-app/src/browser/screens/sidebar.rs`):
  New Tab Group in the sidebar's toolbar; "N Tabs" (the tabs outside every group), "Private"
  (purple hand) while that set or the private one is shown, "Tab Groups" (each in its own
  colour); every set row has a fold chevron (Hide Tabs / Show Tabs), the shown set's row is in the
  accent (a group's colour) on a faint wash, its tabs are indented under it with close on hover.
  "Quick Access": Bookmarks (blue), Reading List (purple), History (pink), Playlist (red),
  Downloads (orange), Passwords (yellow), Settings (green); all but Settings open a sheet
  (`QuickAccessView`). Bookmarks, Reading List, History, Playlist and Downloads list the core's
  data (Reading List: the desktop's table, unread pages first under "Unread" / "Read", each row
  with the unread dot, the site's icon, title and host; a tap opens it and marks it read, swipe
  right marks it read or unread, swipe left removes it, the menu has Open, Mark as Read / Unread,
  Copy Link and Remove from Reading List, the toolbar Clear Read Items; Playlist: see "Playlist
  playback" below; Downloads: see "Downloads" below).
  Bookmarks (`BookmarksView`): the folders as an outline under "Favourites" (the top level, which the
  start page's Bookmarks tiles show), search, new / rename / move / delete folders (a folder never goes
  into its own subtree), drag a row onto a folder or in front of another bookmark (Mac, iPad), Edit
  mode `onMove` and "Move to…" (iPhone), Edit and Add Bookmark sheet with a folder picker (Command-D
  through the keymap's `bookmark_page`, also the toolbar button), "Open All in Tabs", import and export
  of Netscape HTML (and JSON on import) through the core (`importBookmarks(text:)`,
  `exportBookmarksHTML()`). History (`HistoryView`): grouped by day (Today, Yesterday, dates), search,
  delete one page or all of a site, "Clear History…" by Safari's ranges (`HistoryRange`); private tabs
  record nothing. Pure logic is in `AxionKit` (`BookmarkTree`, `BookmarkOrdering`, `HistoryGrouping`);
  differences from the desktop are in `docs-parity.md`.
  Passwords is the password vault (see Passwords below). "Add to Reading List" is in
  every tab menu (`TabMenuItems`, web pages), the Bookmarks menu (keymap action
  `add_to_reading_list`, no default chord), the Mac's and iPad's toolbar and the iPhone's More
  menu. `--quick-access NAME` opens a sheet at launch on
  the Mac too. Tabs, groups and
  private tabs are local to the app (no tab FFI yet); private tabs record no history. An empty
  `safeAreaBar` at the bottom gives the list its inset and the soft edge effect under the panel's
  rounded corners. `--hide-sidebar` starts with the sidebar hidden (`columnVisibility`).
- **Toolbar**: real toolbar items in system glass groups, driven by the core's `[toolbar]` layout (the
  desktop's keys: zones, capsules, spaces, `always_show_downloads`; `AxionKit/ToolbarLayout.swift`,
  `ToolbarModel`, `ToolbarItemView`). The default is the desktop's: Sidebar + Tab Groups, Back/Forward,
  Home, a flexible space, Shields | the Smart Search field (`.principal`, its own glass capsule with
  `.sharedBackgroundVisibility(.hidden)`, Reload/Stop at its end unless the layout has a Reload item;
  while not editing the address is elided in the middle, at least 200 pt wide) | Share, New Tab (and
  Downloads while there are some). The field's width follows the detail column (so the toolbar never
  folds items into its overflow menu). Hover and press come from the system. **Customize Toolbar…**
  (View menu, button context menus) is the desktop's edit mode: wiggling buttons with red minus
  badges, a glass tray with the layout row (drag to reorder, across the field, into capsules) and
  the palette of missing items, Reset to Default, Done; saved at once. Items WebKit cannot run yet
  are listed in `docs-parity.md` (Toolbar). Each toolbar zone is ONE `ToolbarItem` whose content is a
  plain `ForEach` of glass capsules (`ZoneView`): a `ForEach` of toolbar content does not type-check
  in a non-customizable toolbar, so never put one in `.toolbar { }`.
- **Page tools and windows**: Zoom, Find on Page, Print, Screenshot, Reader view, Web Inspector toggle,
  New Window (`WindowGroup`, a `BrowserModel` per window), the Tab Groups capsule, the sidebar's and
  the start page's edit modes and the shortcut recorder in Settings > Keyboard; see `docs-parity.md`
  (Page tools and windows, edit modes, Keyboard shortcut recorder, Remaining gaps). Reader view and
  the recorder call the core (`axion-reader`, `axion-config` keymap) through the FFI.
- **Tab bar**: `TabStrip` is a `safeAreaBar` at the top of the detail column (the start page
  scrolls under it with the soft edge effect) with the shown set's tabs. One
  `GlassEffectContainer` whose blend spacing (2) is below the capsules' gap (6), so they never
  melt into one shape; every tab a capsule of equal width with a `glassEffectID` (opening,
  closing and selecting morph; no animation with Reduce Motion): the selected one regular glass
  with a faint accent tint and medium-weight text, the others clear glass. The site's icon (star
  for the start page, a spinner while loading; see Site icons below), title cut with "…", close on hover and on the
  selected tab; below 96 pt a capsule shows only its icon. New Tab is a glass circle right after
  the last tab.
- **Audio, mute and pin** (the desktop's tab rows, `crates/axion-app/src/browser/screens/sidebar.rs`):
  a tab that plays audio shows a speaker (`speaker.wave.2.fill`) in the sidebar row, its tab bar
  capsule and its iPhone tab card; a tap mutes it (`speaker.slash.fill`, tooltip and VoiceOver
  "Mute Tab" / "Unmute Tab"); a muted tab keeps its crossed-out speaker. `tabs.show_audio_indicator`
  (the desktop's key) hides the speakers. Every tab's context menu has the desktop's rows for
  these: Mute Tab / Unmute Tab, Pin Tab / Unpin Tab (not for private tabs) and Close Tab.
  Pinned tabs (`BrowserTab.isPinned`) come first in their set (a newly pinned one at the end of
  the pinned ones, an unpinned one right after them), are small icon-only capsules in the tab bar,
  show a pin in the sidebar and on their card, and have no close button (Unpin first, or Close
  Tab in the menu). Pins are saved with the session (see Session restore below). WebKit's public API has neither an "audible" flag nor a per-view mute, so
  `WebKitPageHost` runs a script in an isolated content world in every frame: it reports media
  elements that play with sound (not paused or ended, volume above 0, not muted by the page;
  `WKScriptMessageHandler`) and, while the tab is muted, sets `muted` on every media element
  (new ones through a MutationObserver that only runs while muted). Web Audio and media
  elements never put into the document are not seen.
- **Content**: the start page's lists are content, but its site tiles are interactive glass plates by user decision (2026-12-18; one `GlassEffectContainer` per row group, the favicon on a continuous rounded square, labels keep their shadow); its background has
  `backgroundExtensionEffect()` so it continues under the floating sidebar and toolbar. Floating
  messages (suggestions under the field, the error banner) are `glassEffect(.regular)`.
- **Site icons** (`AxionUI/FaviconStore.swift`, keys and disk cache in `AxionKit/ImageCache.swift`):
  every site shows its real icon (start page Favourites and Recently Visited, the tab bar, the
  sidebar's tab rows, Bookmarks and History, the address suggestions, the tab overview's cards).
  `FaviconStore.shared` keeps them per site (host without `www.`, plus a non-default port), in
  memory and in `Caches/Axion/Favicons` (at most 600 files). A loaded page's declared icons come
  first (`<link rel="icon">`, Apple touch icons, the largest first, no SVG), then the site's
  `/apple-touch-icon.png` and `/favicon.ico`; requests use an ephemeral session without cookies.
  Icons found in private tabs stay in memory only. Sites not visited yet are only asked when
  `home.fetch_missing_site_icons` (the desktop's key) is on. Until an icon is there, or when a
  site has none or the network is off, the globe symbol stands in; a Favourites tile shows a touch
  icon filling the tile and a small favicon in its middle. No letter tiles anywhere.
- **Settings**: the `Settings` scene with System Settings' layout: sidebar list (search in the
  sidebar, no sidebar toggle) and grouped `Form` panes.
- **Accessibility**: Reduce Transparency, Increase Contrast and Reduce Motion are handled by the
  system glass and styles; the tab bar also drops its animations with Reduce Motion. Selection is
  not shown by glass alone (text weight and colour, VoiceOver "selected" trait).

## Iterating without a Mac (CI)

The only place this code compiles is the `Apple app` workflow (`.github/workflows/apple-app.yml`)
on a GitHub macOS runner. It runs on every push that touches `apple/**` or `crates/axion-ffi/**`,
or by hand:

```sh
gh workflow run apple-app.yml --ref my-branch                       # macos-26, newest Xcode
gh run list --workflow apple-app.yml --limit 3
gh run watch RUN_ID
gh run download RUN_ID -n axion-mac-screenshots -D shots
gh run download RUN_ID -n axion-mac-build-logs -D logs
```

Artifacts:
- `axion-mac-screenshots`: per run `light-main`, `light-settings`, `dark-main`, `dark-settings`,
  `light-page` (example.org loaded) in German and `en-light-settings` in English, the Quick Access
  sheets `light-reading-list`, `light-playlist`, `light-downloads`, `dark-downloads`,
  `light-passwords-locked`, `light-passwords`, `dark-passwords` (`--vault-test-mode`; the sheet is
  in the `*-fullscreen.png`), and in
  `settings/` one shot per Settings pane (`settings-general`, `settings-tabs`, ...,
  `settings-advanced-all` with every key listed), light, German, and in `layout/` the window
  with four tabs (the second selected) at about 1300 and 700 points wide, light and dark
  (`light-wide-tabs`, `light-narrow-tabs`, `dark-wide-tabs`, `dark-narrow-tabs`), with the sidebar
  hidden (`light-wide-no-sidebar`, `light-narrow-no-sidebar`), the narrow start page
  (`light-narrow-start`) and `light-wide-audio` (`--demo-audio`: tab 2 with its speaker, tab 3
  pinned). The runner's display can be smaller than the wide window: the in-app
  snapshots still draw the whole window, the capture log has the frame it got. The app draws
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
`--seed-demo`, `--url URL` (repeat for more tabs), `--demo-tabs` (four demo sites),
`--select-tab N`, `--demo-audio` (tab 2 marked as playing audio, nothing plays; tab 3 pinned),
`--hide-sidebar`, `--vault-test-mode` and `--vault-unlocked` (debug builds only, see Passwords), `--window-size WxH` (capture mode), `--capture-dir DIR` (+ `--capture-after S`, `--capture-prefix P`,
`--capture-linger S`, `--capture-timeout S`; see `LaunchOptions.swift`). The profile lives in `~/Library/Application Support/Axion/Profile`
unless `AXION_PROFILE_DIR` / `AXION_CONFIG_DIR` point elsewhere (use throwaway ones for tests).

## iOS and iPadOS (1.0.0, phase 1)

The same package, a second app: `AxionMobile` (views and launch logic) over `AxionUI` and
`AxionKit`, pages in **WKWebView** (mandatory on iOS, see below), and a tiny Xcode app target made
from `AxionIOS/project.yml` with [XcodeGen](https://github.com/yonaskolb/XcodeGen) (a SwiftPM
executable cannot be installed on iOS; a generated project keeps nothing hand-edited in git).
iOS 26 / iPadOS 26 only (user decision).

The apps behave like the Linux browser: the same sidebar content (tab sets, Private, Tab Groups,
Quick Access with the same accents), the same sheets and dialogs. The only differences: Apple's
own Liquid Glass replaces our glass engine, and Apple's adaptive components give the iPhone its
form of the same content.

- **iPad** (regular width): the Mac window. `NavigationSplitView` with `LibrarySidebar`, toolbar
  items in system glass groups (sidebar toggle, Home, Back/Forward; the Smart Search field centred
  in its own glass capsule, showing only the site's host until tapped, then the whole address
  selected, with the microphone and Reload; one bubble with Share, New Tab and the tab overview;
  `PadToolbarLayout`), `TabStrip(flat: true)` (neutral, no accent) as a `safeAreaBar` at the top of
  the detail column. Toolbar and tab bar sit on one solid chrome surface (`PadBrowserView.chrome`).
  Context menus (long press, right click): `TabMenuItems` / `GroupMenuItems` / `LinkMenuExtras`
  (rows decided by `TabMenuPlan`, `AddressMenuPlan`, `LinkMenuPlan`), the address field's menu,
  bookmark, history, reading list, playlist and start page tile menus. Several
  windows (explicit Info.plist from project.yml with UIApplicationSupportsMultipleScenes, checked in CI; `WindowGroup`, each window with its own tabs over the shared profile and settings),
  resizable in iPadOS windowing; a narrow window gets the iPhone layout. The menu bar
  (`MobileCommands`, with a hardware keyboard or pointer) has New Tab, New Private Tab, New
  Window, Close Tab, History, Bookmarks and Tabs with the keymap's shortcuts (the Mac form, as on
  macOS), acting on the focused window (`focusedSceneValue`).
- **iPhone** (compact width): Safari on iOS 26. The bottom bar is Liquid Glass bubbles **floating
  over the page** (no `safeAreaBar`, no plate behind them): the web view extends under the bar to
  the screen's bottom (its scroll view keeps a bottom inset the height of the bar, so the last
  lines scroll clear of it; `BrowserModel.setBottomObscuredInset`), the start page scrolls under it
  and keeps its Edit button above it. One `GlassEffectContainer` with a `glassEffectID` per bubble
  morphs everything as one piece (Motion tokens `swap` and `addressFocus`). Two styles,
  `layout.phone_bar_style` (Settings > Tabs > iPhone toolbar, applied live): **compact** (default):
  Back, the Smart Search field (`AddressField`, the site's name while idle, the whole address while
  editing) and one bubble with More (left, a sheet: Settings first, page actions, the sidebar's
  Quick Access rows) and the tab overview (right; long press: New Tab, New Private Tab, Close
  Tab); **large**: the field in a capsule of its own with three bubbles below it: Back | Forward,
  Share | Bookmarks, More | Tabs. While the field is edited only the field stays (a tap on the list ends the editing, no Cancel) and the
  suggestion list covers the whole screen, behind the keyboard too, with the field above the
  keyboard. The horizontal bar swipe (`BarSwipe`) works in both styles (the large bar's catcher
  strip is taller) and on the minimized capsule (only on the capsule, not on the page beside it).
  **Scrolling** as in Safari: a page scrolled down minimizes the bar to a small capsule with the
  site's name near the bottom edge (the field's glass morphs into it); scrolling up, the top of the
  page, a new page or tab, or a tap brings it back. The rule is `BarScrollTracker` (hysteresis,
  tunables `layout.phone_bar_minimize_distance`, `layout.phone_bar_restore_distance`,
  `layout.phone_bar_top_zone`, Settings > Advanced). `WebKitPageHost` feeds it from the scroll
  view's `contentOffset` (KVO), clamped to the scrollable range (rubber banding is not a direction)
  and only while the finger or its momentum drives the scroll (a page's own scripted scrolls are
  ignored; reaching the top always counts).
  The tab overview follows Safari on the iPad frame by frame: one picture of the whole visible
  page (`BrowserModel.captureHero`, `PageHost.takeVisibleSnapshot`, aspect kept) shrinks with one
  critically damped spring (0.28 s, no bounce) into its own card, corner radius 0 to the card's;
  the backdrop and bars fade in during the first 100 ms, the other cards fade and grow (0.9 to 1)
  in place from 100 ms, the titles come last; choosing a card is the reverse (0.2 s). Constants
  and grid maths are in `AxionUI/TabOverviewLayout.swift` (tested). `OverviewPresenter` is an
  overlay, not a `fullScreenCover` (the system's zoom scales the whole presented view); both ends
  of the zoom are in its own space (cards through `OverviewCardAnchors`, the page through
  `OverviewGeometry`, which the page views report into) and one animated value places the picture
  (`HeroFrame`). The grid is laid out and scrolled to the card invisibly before the zoom starts;
  Reduce Motion, a new tab or a card out of view only fade. iPad: landscape cards with the page's
  aspect, the overview covers the page's column (the sidebar stays), every control at the top
  (sidebar button while the sidebar is hidden, "...", the Tabs | Private segmented control in the
  middle, New Tab, search growing into a field, Done in the accent colour). iPhone: portrait
  cards, search and tab groups at the top, New Tab, Private | N Tabs and Done at the bottom. A
  horizontal swipe on the grid switches the set; the grid slides in from the segment's side.
- **Tab pictures** (iPhone layout only; the iPad's regular layout and the Mac have no tab
  overview, so they take none): each card shows a picture of its page (`PageHost.takeSnapshot`,
  WKWebView `takeSnapshot` of the page's top, 240 pt wide), drawn at the card's width (aspect
  kept, never stretched) and top aligned; the start page
  tab shows the live start page scaled down; a page not pictured yet shows its own background
  colour, blank. `BrowserModel` pictures the shown page 1.5 s after a load ends and after
  scrolling stops, when the tab is switched away from and when the overview opens. Tabs in the
  background are drawn one at a time behind the shown page (a web view draws only inside a
  window; `BrowserModel.backgroundRenderTab`), the shown set's first, and pictured once loaded.
  Pictures are JPEG in memory (`BrowserModel.thumbnail(of:)`, one observed slot per tab); non-private tabs' also go to
  `Caches/Axion/Thumbnails` (named after the page address, at most 120 files, removed with the
  tab), so after a relaunch a tab with the same page shows its picture at once. Private tabs'
  pictures never touch the disk. No settings key: the desktop has no matching one.
- **Settings** (user decision 2026-12-18, replacing the earlier system Settings app page: there
  is no `Settings.bundle` any more): the settings live **inside the app**, the same panes as the
  Mac and the desktop browser. More > Settings on iPhone and the sidebar's Settings row and the
  toolbar on iPad open `MobileSettingsView`: a `NavigationStack` with the list of panes (General,
  Appearance, ..., Advanced, with the Mac's icons and a search field) that pushes `SettingsPane`,
  the same grouped form the Mac's Settings window shows, generated from the core's schema
  (`configSchemaJson()`): pickers, switches, sliders, text fields, and the list editors below.
  `--open-settings` (with `--settings-pane ID`) opens it for the CI shots. Changes are saved to
  `config.toml` at once. The `Settings` item of the iPad's app menu opens the same screen. What
  each pane has compared with the desktop is in [docs-parity.md](docs-parity.md).
- The profile and settings live in the app container (`Application Support/Axion`), or where
  `AXION_PROFILE_DIR` / `AXION_CONFIG_DIR` point.

App options (`xcrun simctl launch DEVICE org.axionbrowser.Axion ARGS...`; environment variables
as `SIMCTL_CHILD_NAME=value`): `--lang de`, `--appearance light|dark`, `--seed-demo`,
`--url URL` (repeat for more tabs), `--demo-tabs` (four demo sites), `--select-tab N`,
`--demo-audio` (tab 2 marked as playing audio, nothing plays; tab 3 pinned; says capture-ready
`--sheet-after` seconds after the window appeared), `--show-tabs` (the iPhone's tab overview), `--load-all-tabs` (before the overview opens, every
tab's page is drawn and pictured, at most `--load-all-tabs-timeout S` seconds, default 12),
`--quick-access bookmarks|reading-list|history|playlist|downloads|passwords`, `--open-settings`
(Axion's Settings screen), `--scroll-demo` (scrolls the shown page down; the iPhone's bar
minimizes), `--hide-sidebar` (iPad), `--sheet-after S` (when the launch sheet, overview or scroll
happens; see `Sources/AxionMobile/MobileLaunchOptions.swift`), `--vault-test-mode` and
`--vault-unlocked` (debug builds only, see Passwords). The app writes a few `[axion-ios]`
lines to stderr (also whether the system allows several windows). Screenshots are taken from
outside with `xcrun simctl io DEVICE screenshot` (no capture mode inside the app).

### Performance rules

`BrowserModel` is one `@Observable` object, so what a view reads decides how often it redraws:

- The chrome reads `selectedTab` (a stored copy, written only when the selected tab itself
  changed), never `tabs`; only lists of tabs (overview grid, tab bar, sidebar) read `tabs`.
- Pictures (tab thumbnails, site icons) live in one observed `ImageSlot` per key, so a new
  picture redraws its own card or icon, not every one on screen.
- Model writes that run often (`syncAddress`, `endEditing`, the bar's minimize state, a page's
  state) only write when the value changed: a write can redraw its readers even when the value
  is the same (always for a mutation through a collection subscript, such as `tabs[i].page`).
- A page's Shields counter reaches the chrome and the lifetime numbers (a database write) at most
  every `shields.page_counter_update_ms` (`UpdateThrottle`); scrolling only moves the thumbnail's
  deadline (`SettleDeadline`) instead of starting a task per offset.
- Database calls through the core that are not needed for the next frame (recording a visit, the
  start page's top sites, the lifetime numbers) and thumbnail files run off the main thread; the
  address field's own search stays synchronous (inline completion needs it in the same edit).
- The tab overview's cards are `Equatable` (only what they show is compared) and the start page
  card does not read `tabs`; the zoom draws the tab's values taken when it started.

### Iterating without a Mac (CI)

`.github/workflows/apple-ios.yml` (`Apple iOS`) runs on every push that touches `apple/**`,
`crates/axion-ffi/**`, `crates/axion-config/**` or `crates/axion-i18n/**`, or by hand:

```sh
gh workflow run apple-ios.yml --ref my-branch                       # macos-26, iOS 26 SDK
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
- `axion-ios-screenshots`: `iphone/` (`iphone-light-main`, `iphone-dark-main`: the start page;
  `iphone-light-page`, `iphone-dark-page`: four demo tabs, the second shown;
  `iphone-light-tabs`, `iphone-dark-tabs`: the tab overview with every tab pictured
  (`--load-all-tabs`); `iphone-light-tabs-audio` (the overview with `--demo-audio`); `iphone-light-bookmarks`,
  `iphone-dark-bookmarks`, `iphone-light-history`, `iphone-light-reading-list`,
  `iphone-light-playlist`, `iphone-light-downloads`, `iphone-dark-downloads`: Quick Access
  sheets; `iphone-light-passwords-locked`, `iphone-light-passwords`, `iphone-dark-passwords`:
  the Passwords sheet locked and unlocked (`--vault-test-mode`, the step fails when the log has
  no `vault test mode: unlocked, 4 entries`); `iphone-light-settings`, `iphone-dark-settings`: Axion's Settings screen;
  `iphone-light-scrolled`, `iphone-light-page-scrolled`: the minimized bar; `en-iphone-light-main`,
  `en-iphone-light-tabs`, `en-iphone-light-bookmarks`, `en-iphone-light-passwords-locked`, `en-iphone-light-settings`,
  `en-iphone-dark-scrolled`) and `ipad/` (`ipad-light-main`, `ipad-dark-main`: four demo tabs;
  `ipad-light-start`, `ipad-dark-start`; `ipad-light-no-sidebar`; `ipad-light-audio`
  (`--demo-audio`: tab 2 with its speaker, tab 3 pinned); `ipad-light-bookmarks`,
  `ipad-light-history`, `ipad-light-reading-list`, `ipad-light-playlist`, `ipad-light-downloads`;
  `ipad-light-passwords-locked`, `ipad-light-passwords`; `ipad-light-settings`, `ipad-dark-settings`;
  `en-ipad-light-main`, `en-ipad-dark-start`, `en-ipad-light-settings`), German unless the name
  starts with `en-`; each with `NAME-app.log` (the app's stderr).
- `axion-ios-build-logs`: `build-core.log`, `xcodebuild-list.log`, `xcodebuild-ios-sim.log`,
  `xcodebuild-ios-test.log`, `xcodebuild-ios-device.log`, and the simulator runtimes and devices.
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
- **Website data**: normal tabs use one persistent store per account (`WebsiteDataManager`,
  `WKWebsiteDataStore(forIdentifier:)`, id in the profile folder), private tabs a non-persistent one per
  private session; Shields via `WKContentRuleList`. Clear Browsing Data and Website Data are in
  Settings > Privacy. How Axion's accounts map to Apple's profiles is still open.

### Not done yet (iOS phase 1 limits)

- No reader, page share sheet or pull-to-refresh; private tabs are local to the window and
  never saved. (Downloads are real: see Downloads below.)
- Demo data (`--seed-demo`, `--demo-tabs`) is CI-only: the Playlist's YouTube entry and the
  download list's `example.org` files are made-up addresses (their rows show file and status
  glyphs, never a page or icon); the Reading List's four pages are real sites (their favicons
  load), one of them read; the Passwords demo vault (`--vault-test-mode`) is in memory only.
- `WebKitPageHost` is the stand-in engine (comments only; nothing in the UI says so).
- The shortcuts are read-only and there are no per-site settings yet; most settings rows are
  not read by the apps yet (see docs-parity.md).
- No UI tests (XCUITest) yet; the screenshots only show launch states.

## Address field: suggestions and voice search (macOS, iPadOS, iOS)

- **Private tabs use black glass** (`PrivateGlass.swift`): while the shown tab is private the iPhone's
  bottom bar bubbles and the minimized capsule, the address field (Mac toolbar, iPad toolbar, iPhone) and
  the iPad's toolbar and tab bar are black: `Glass.regular.tint(black 0.6)`, the content in the dark colour
  scheme (white icons and text) in light and dark mode, the iPad's chrome surface near black
  (`PrivateGlass.surface`, `toolbarColorScheme(.dark)`). Switching between a normal and a private tab
  animates (`PrivateGlass.switchDuration`, `.animation(value:)`).

- **Suggestion list** (`SuggestionsPanel`, plan in `AddressBarLogic.swift`): tapping the field
  lists "Recent Searches" (magnifier, arrow to put one into the field, "Clear All") and "Recently
  Visited" sites; typing lists, in Safari's order: the **Top Hit** (a big row, icon, title and
  site; it is the entry the inline completion chose, else the core's best hit), "Search for ...",
  the matching recent searches, the **search engine's suggestions**, then ONE combined section
  (no header, as in Safari) of bookmarks, history and open tabs ranked by the core's score (tabs,
  then bookmarks first on ties; one row per site; "Switch to Tab" rows select that tab; a private
  tab lists private tabs only, a normal one its own set), at most `address.suggest_mixed_max` (5)
  rows (`address.suggest_tabs` turns the tabs off). Site rows
  show the real icon (`FaviconView`); only search rows have a magnifier.
- **Search engine suggestions** (`SearchSuggestions.swift`; the Linux desktop has none, so the
  keys are new): `address.search_suggestions` (default on), `address.search_suggestions_max`
  (5) and `address.search_suggestions_debounce_ms` (150). The endpoint follows the current engine
  (`general.search_url`): Google `https://www.google.com/complete/search?client=firefox&q=`,
  DuckDuckGo `https://duckduckgo.com/ac/?type=list&q=`, Brave `https://search.brave.com/api/suggest?q=`,
  Startpage `https://www.startpage.com/osuggestions?q=`, Ecosia `https://ac.ecosia.org/autocomplete?type=list&q=`;
  all answer `["query", ["suggestion", ...]]` (`SearchSuggestionParser`). A custom engine has no
  endpoint, so no suggestions. `SearchSuggester` waits the debounce time after the last keystroke,
  cancels the request under way on each new one and drops answers for old text; the fetcher is an
  ephemeral `URLSession` (no cookies, cache or credentials, 4 s timeout; `SearchSuggestionFetching`
  is the test seam). Never asked in a private tab, nor for text that looks like an address, holds
  an `@` or `://`, is empty or longer than 100 characters (`SearchSuggestionPolicy`). Visited sites (Recently Visited, History hits) are one row per site:
  `mangoclient.com` and `mangoclient.com/blog` collapse into one row (`SuggestionPlan.collapsingSites`:
  the site's front page when it was visited, else its most recent page; the row shows the site's
  name under the title, and the Top Hit's site is not repeated); recent searches are not collapsed.
  On the iPhone it covers the whole screen (opaque, behind the keyboard too) with its rows above the
  field's bar, on the Mac and iPad
  it is a glass card under the field (`axionAnimation(.popover)`).
- **Inline completion** (`InlineCompletion` in `AddressBarLogic.swift`, `address.inline_autocomplete`,
  default on, also read by the Linux desktop): typing `mango` with `mangoclient.com` in the history
  or bookmarks makes the field `mango|client.com`, the added part selected
  (`TextField(selection:)`); Enter opens it, more typing refines it, Backspace removes the
  completion first. Only at the start of a host (also after `www.`), never inside a word, never
  once the text has a space (`mango client` is a search), a host-only text completes to a host and
  a text with a path to the page; the first candidate wins (the hits of the typed text in the
  core's score order, then the recent history). Private tabs complete from bookmarks only unless
  `address.private_suggest_history` is on. Voice input and recent searches never complete.
- **Field buttons** (`AddressFieldIcons`): lock/globe and Reload are 17 pt (14 pt on the Mac) and
  `.primary`. A speaker left of the lock while the tab plays sound or is muted (the desktop's
  `tabs.show_audio_indicator` rule): tap mutes or unmutes the tab, waves run while it plays,
  `replace` transition to `speaker.slash.fill`. When the media script (`axion-media` world,
  `WebKitPageHost`) finds a `<video>`/`<audio>` with a web address and a finite duration
  (`PageMedia`), "Add to Playlist" (`text.badge.plus`, left of Reload) saves the page, the media
  address, title and duration to the Playlist and morphs into a checkmark; the page's More
  menu (iPhone sheet, iPad menu, Mac Bookmarks menu) has the same entry. No thumbnail is made
  on Apple yet (the row shows the core's thumbnail file when an item has one).
- **Playlist playback** (no player UI of Axion's own, user decision: the system's player plays).
  `BrowserModel+Playlist.swift` owns the queue (`PlaylistQueue` in AxionKit: Play All, Next,
  Previous, Shuffle, Repeat Off / All / One, a removed item's place is taken by the next; as on the
  desktop (`step_index`) Repeat One replays a video only when it ends (even with `playlist.autoadvance`
  off), a manual Next moves on and wraps around at the end, and Shuffle also picks Previous at random;
  Shuffle and Repeat are per window and not saved, as on the desktop), the rules
  are in `AxionKit/PlaylistPlayback.swift` (`MediaRouting`, `PlaylistPolicy`, `PlaylistProgress`,
  `PageVideoReport`, `PlaybackCookies`, `PlaylistOrdering`, all tested in `PlaylistPlaybackTests`).
  A row (or Play All, in the shown rows' order) plays by `MediaRouting.route` (extension, then MIME):
  a plain media file or HLS stream (`mp4 m4v mov m3u8 mp3 m4a aac wav aif caf flac ...`) goes to
  `PlaylistPlayer` (`AVPlayer`) shown by `AVPlayerViewController` in a full screen cover (iPhone,
  iPad; PiP, AirPlay, the system controls) or `AVPlayerView` in a sheet (Mac); WebM, Ogg, Matroska
  and addresses without an extension are probed first (`AVURLAsset.isPlayable`); a `blob:` address,
  a manifest AVFoundation cannot read (`.mpd`) and a page (YouTube) open in a tab, where the page's
  own player plays and the media script reports position and end (only while a Playlist item is
  tracked, `WebKitPageHost.reportsVideo`; a report counts when its address or length (within 5 %)
  is the item's, so an advertisement does not). The site's cookies (from the account's
  `WKWebsiteDataStore`) and a `Referer` go into the `AVURLAsset` options; an asset that fails or is
  not ready after `playlist.load_timeout_seconds` falls back to opening the page. Keys applied:
  `playlist.resume_playback`, `playlist.autoadvance`, `playlist.watched_fraction`,
  `playlist.position_save_seconds`, `playlist.min_resume_seconds`, `playlist.resume_rewind_seconds`,
  `playlist.load_timeout_seconds`, `playlist.sort` and `playlist.continue_on_top` (Settings > Media >
  Playlist: Sort By Newest First / Oldest First / Custom Order, "Continue watching on top"; the
  rules are the desktop's `order_items`, `PlaylistOrdering.order`: the most recently played
  unfinished video goes first, it is pulled up when the list is read again, not while it plays;
  moving rows by hand makes the order Custom, as the desktop's Edit mode does)
  (`playlist.remember_volume` stays hidden: the system player keeps the volume).
  **Thumbnails** (`BrowserModel+PlaylistThumbnails.swift`): when an item is added, its picture is
  downloaded as on the desktop (the video's poster from the media report, else the page's
  `og:image` / `twitter:image`, tried in that order; with the page as referer and the account's
  cookies, `playlist.thumbnail_wait_seconds` per try) and the core keeps it
  (`set_playlist_thumbnail` in `axion-ffi`: decoded, scaled to `playlist.thumbnail_max_px`, a PNG in
  `<profile>/playlist/thumbs/<id>.png`, the path on the item). A row shows that picture, else the
  site's icon (`FaviconView`); the playing and watched states are small badges on it. Not done: the
  desktop's last fallback, a frame of the video.
  **Final position**: a page-played item saves the video's last position when its document unloads
  (the media script's `pagehide` report) and when its tab closes (the model asks the page for the
  video's state first); nothing is saved before the video has reported itself once. The position is saved while playing (`setPlaylistProgress`), a finished video starts
  over, resuming rewinds `resume_rewind_seconds`. Rows: swipe right or the menu marks watched /
  unwatched, drag to reorder (not while a search filters; iPhone and iPad: Edit), the menu has
  Play, Open Page, Remove; the playing row shows a speaker. iOS: `AVAudioSession` `.playback` and
  `UIBackgroundModes: audio` (project.yml) keep audio going, the Now Playing card has Play, Pause,
  Next, Previous and scrubbing (`MPRemoteCommandCenter`); closing a video's window stops it unless
  Picture in Picture runs, a sound goes on.
- **iPad toolbar** (`PadToolbarLayout`): the field is 44 pt tall; as the window narrows Bookmark
  and Reading List, then New Tab, move into a More menu (which also has Settings); the trailing
  button is the tab overview. The tab bar shows from the second tab and slides in and out with a
  spring.
- **Recent searches** live in the profile (`meta.recent_searches` in `axion.sqlite`, core
  `recent_searches`, `add_recent_search`, `remove_recent_search`, `clear_recent_searches` in
  `crates/axion-ffi/src/library.rs`). Keys: `address.recent_searches` (on/off, Settings >
  Search), `address.recent_searches_max` (cap). Private tabs neither remember nor list them.
- **Voice search** (`VoiceInput.swift`): a microphone in the field while it is edited. Tap, speak,
  the words appear in the field, a pause (`address.voice_silence_seconds`) or a second tap
  submits; nothing said for `address.voice_start_timeout_seconds` ends it. `SFSpeechRecognizer`
  with on-device recognition where the language supports it, `AVAudioEngine` for the input, the
  language from the app's language. Permission prompts need `NSMicrophoneUsageDescription` and
  `NSSpeechRecognitionUsageDescription` (AxionIOS/project.yml and Support/Info.plist, German in
  the `InfoPlist.strings`); a denial shows a message. `address.voice_input` hides the button.
  The recogniser is behind `SpeechRecognizing`, so the tests fake it. `VoiceMicButton` is the
  reusable button for another text field.

## Passwords (macOS, iPadOS, iOS)

User decision: the passwords unlock with Face ID or Touch ID, else the device passcode (on the
Mac the account password), as other apps do. There is no master password on Apple devices.

- **Storage**: the same `vault.sqlite` in the profile and the same core (`axion-vault`) as the
  desktop: every item encrypted on its own with XChaCha20-Poly1305. The Apple apps use the
  vault's format 3 (`crates/axion-vault/src/lib.rs`, "System-held secret"): the vault key is
  HKDF-SHA256 over a random 256-bit secret, no Argon2id and no device key file. A desktop vault
  (format 1/2, master password) is never opened with a secret, and a format 3 vault never with a
  password.
- **The secret** (`AxionKit/VaultSecretStore.swift`, `KeychainSecretStore`): made with
  `SecRandomCopyBytes` on first use, stored as a generic password item (service
  `org.axionbrowser.Axion.vault`, account per profile) with `SecAccessControl` `.userPresence`
  (biometrics, else the passcode; the system decides) and
  `kSecAttrAccessibleWhenPasscodeSetThisDeviceOnly` (never synced, never restored to another
  device, deleted by the system when the passcode is turned off). It is read through an
  `LAContext` (`.deviceOwnerAuthentication`, the prompt's reason in the interface language), off
  the main thread; the bytes go to the core, which copies them into wiped-on-drop memory and
  zeroes the passed buffer. macOS builds without the keychain entitlement (unsigned, ad-hoc:
  CI, `swift run`) get `errSecMissingEntitlement` from the data protection keychain; there the
  item goes into the login keychain without an access control and `LAContext.evaluatePolicy`
  asks first (same prompt, but the item itself is not bound to it). Signed builds always use the
  protected item. iOS needs `NSFaceIDUsageDescription` (`AxionIOS/project.yml`, translated in
  `AxionIOS/Resources/<lang>.lproj/InfoPlist.strings`; CI fails when the built plist lacks it).
- **Lock**: when the app leaves the foreground (iOS `didEnterBackgroundNotification`, not
  `.inactive`, which the Face ID prompt itself causes; macOS when hidden or quit) and after
  `passwords.lock_after_minutes` without use (default 5; 0: only when leaving the app; the
  desktop ignores the key, its passwords unlock with the account). Locking wipes the vault key,
  the decrypted items and the index key in the core; the next unlock asks the system again. The
  core checks the idle time on every call too.
- **Sheet** (`AxionUI/PasswordsView.swift`, Quick Access › Passwords): locked, "Unlock with Face
  ID / Touch ID / Optic ID / Passcode" (Mac: Password) after what the device has; no passcode set:
  it says to set one. Unlocked: the logins with their sites' real icons (`FaviconView`), host and
  user name, search (site and user name, never passwords), swipe or menu to delete, Copy User
  Name / Copy Password; a row opens the login (password hidden until Show Password, Copy,
  Edit, Delete). Add and Edit have the desktop's generator (`passwords.generator_length`,
  `passwords.generator_symbols`). The ⋯ menu has Import Passwords… (a desktop Axion export with
  its account password, or another browser's CSV) and Lock Passwords. Lists never hold
  passwords: one is read from the core only when shown, copied or edited. Copied passwords leave
  the clipboard after `passwords.clear_clipboard_seconds` (iOS: an expiring, device-local
  pasteboard item, no Universal Clipboard; macOS: marked `org.nspasteboard.ConcealedType` and
  cleared unless something else was copied since).
- **Lost secret**: a vault whose Keychain item is gone (passcode turned off, Keychain reset)
  cannot be read by anyone. The sheet says so and offers Delete Passwords and Start Over (asks
  first); no new secret is ever made over an existing vault.
- **CI** (`--vault-test-mode`, parsed only in `#if DEBUG` builds, so no release build can reach
  it): an in-memory vault with an in-memory secret (`MemorySecretStore`) and four demo logins on
  real sites (`DemoData.passwords`), locked unless `--vault-unlocked`. Shots: Mac
  `light-passwords-locked`, `light-passwords`, `dark-passwords`; iPhone and iPad see above.
  XCTests: `AxionKitTests/VaultStoreTests` (first use, add, reveal, search, edit, delete, lock and
  unlock, cancelled prompt, idle lock, lost secret, another secret) over the real core.
- **Cards, addresses, secure notes** (`VaultItems.swift`, `VaultItemViews.swift`): a picker
  above the list switches between Passwords, Cards, Addresses and Secure Notes (the desktop's
  four sections; `VaultStore.selectedKind`, `items`). Lists show a title and a second line that is
  never a secret (a card: its last four digits). A card's number and security code (and editing a
  card) ask for Face ID / Touch ID / the passcode again every time while
  `autofill.card_requires_unlock_each_time` is on (default); a cancelled prompt shows nothing.
  Notes and addresses are read on demand and wiped when the view or the lock goes.
- **Password check** (⋯ › Password Check…): reused (grouped by the logins that share one), weak
  and commonly used passwords, computed in the core on the unlocked vault
  (`PasswordVault.securityIssues`, `passwords.weak_length` / `strong_length`); nothing is looked up
  online and the desktop has no breach lookup either.
- **Export** (⋯ › Export Passwords…): a warning, a password the user chooses for the file, one more
  Face ID / Touch ID, then the desktop's encrypted export format (everything: logins, cards,
  addresses, notes); the desktop restores it with "Add from an export". There is no plain-text
  (CSV) export on either platform. CSV import (Chrome, Edge, Brave, Firefox, Bitwarden) stays.
- **AutoFill in pages** (`PageAutofill.swift`, `WebKitPageHost`, `AutofillBar.swift`, rules in
  `crates/axion-ffi/src/autofill.rs`): a page script in the isolated content world
  `axion-autofill` runs in the top frame only and reports the sign-in forms through a message
  handler the page cannot see (nothing reaches frames of other origins; `AutofillMessageGate`
  also checks the message's frame origin against the tab's URL). The core's form parser decides
  what is a sign-in, sign-up or change-password form. A sign-in form shows a bar (above the
  keyboard on iOS, at the top of the page on the Mac) with this site's saved logins
  (`passwords.related_domains` widen "this site"); while locked it shows a key button that asks
  for Face ID / Touch ID only when tapped. Choosing a login hands the page a fill script built
  for that login and host; a login of another site is never filled. After a submit the core
  judges whether the sign-in worked (the form is gone, no error shown, the page navigated); only
  then "Save Password?" / "Update Password?" appears ("Not Now" is remembered for
  `passwords.decline_memory_seconds`). A wrong password is never offered. A new-password field
  shows "Use Strong Password" (the generator's rules, `passwords.generator_length` / `generator_symbols`)
  and fills the confirmation field too. Keys: `passwords.autofill`, `offer_to_save`,
  `two_step_memory_seconds`, `decline_memory_seconds`, `fill_recent_seconds`,
  `login_check_seconds`, `submit_settle_ms`. XCTests: `AxionKitTests/PageAutofillTests`,
  `VaultItemsTests`; the rules are Rust tests in `axion-ffi`'s `autofill.rs`.
- **Parity and gaps**: see [docs-parity.md](docs-parity.md). Still open: AutoFill of addresses and
  cards in pages, passkeys, the AutoFill credential provider extension, and a popup anchored under
  the focused field.

## Session restore (macOS, iPadOS, iOS)

The open tabs survive a relaunch, in the SAME session format as the desktop browser
(`axion-store`'s `session_tabs`, `session_groups`, `session_windows`, through
`Profile.loadSession`/`saveSession` of `axion-ffi`), so one profile restores the same tabs on
every platform.

- **What is saved**: per window the tabs (address, title, pin, group, the selected tab of each set,
  when each was last shown, its back/forward entries cut to `tabs.restore_history_max`; none with
  `tabs.restore_history` off), the groups (name, colour key; the desktop's icon and fold flag are
  written back unchanged), the selected tab and the fold of the tabs outside every group. Private
  tabs are never saved. The start page is stored as `axion://home/`, as on the desktop.
- **When**: `SessionKeeper` (AxionUI) saves one second after the first change of tabs, groups,
  pins, selection or a page's address or title (changes in between go together), and at once when
  the app quits (macOS `applicationWillTerminate`, i.e. `NSApplication.willTerminateNotification`,
  also when it stops being the active app) or a window leaves the foreground (iOS scene phase
  `.inactive`/`.background`; `UIApplication.willTerminateNotification` too).
- **Write guard** (the desktop's): nothing is written before the session was read at launch; a
  read that fails (busy or damaged database) pauses saving for the launch, copies the rows to
  `session_tabs_backup` and shows the error; tabs that cannot be written go to
  `session-recovery-<time>.json` in the profile.
- **Restore**: at launch, before the first window shows, when the desktop's startup plan says so
  (`tabs.restore_session`, default on, unless `preferences.startup.open_pages` names pages;
  `--fresh-session` skips it). Restored tabs start unloaded and load when first shown; the shown
  tab loads at once. Launch addresses (`--url`, `--demo-tabs`) open in new tabs after them.
- **Back/forward and scroll**: WebKit's `interactionState` (public since iOS 15 / macOS 12) of
  every loaded tab is archived in Caches/Axion/TabState/<profile key>/<tab id>.state, with
  `session.json` listing the saved tabs' ids and addresses (the core's tables have no tab ids: a
  tab takes its old id only when the address at its place still matches). A tab restored with it
  gets its exact back/forward list and scroll position; without it (cleared caches, or the desktop
  wrote the session since) it loads its stored address, and the stored entries stay in the
  session until it has loaded (the core keeps URL/title entries for the other platforms).
- **Windows**: iPadOS: every saved window comes back as a window of its own (each scene the
  system brings back takes the next saved window; the first window opens the rest with
  `openWindow`, and what still has no window comes back in the first one). iPhone (one scene) and
  the Mac app (one browser window for now) put every saved window's tabs and groups into the one
  window, as the desktop does with `window.restore_windows` off; that key also merges on the iPad.
  Saved windows no window has taken yet stay in the session when it is saved.
- **CI**: `apple-app.yml` (step Session restore: `capture.sh` with `AXION_CAPTURE_PROFILE`, two
  launches over one profile, `restore-2-restored` must log `session: restored`) and
  `apple-ios.yml` (`AXION_CAPTURE_PRELAUNCH` in `ios-capture.sh`: a first launch with the demo
  tabs, `simctl terminate`, a second launch in the same data container that must log
  `[axion-ios] capture-ready: restored-session`; shots `iphone-light-restored`,
  `ipad-light-restored`). Every other iOS capture passes `--fresh-session`. XCTests:
  `AxionKitTests.testSessionRoundTripAndWriteGuard` and `AxionUITests/SessionRestoreTests`.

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
- Tables and unset optional keys show as read-only text; the search engine list and the text
  line lists (sites, languages, words) have editors (core `editor` in the schema).
- One window; tab bar without drag or overflow. The Mac has a tab overview (see below).
- `backgroundExtensionEffect()` is only on the start page; web pages (an AppKit view) do not
  extend under the sidebar.
- Only arm64 slices: `aarch64-apple-darwin`, `aarch64-apple-ios`, `aarch64-apple-ios-sim` (no Intel
  Mac, no Intel simulator).

## Downloads (macOS, iPadOS, iOS)

Files the page saves instead of showing are real downloads. Code: `AxionUI/DownloadsController.swift`
(the list, `WKDownloadDelegate`, pause / resume / cancel / retry, persistence), `DownloadsLogic.swift`
(pure: file names, which responses download, state transitions, speed and time left, `downloads.*`
settings, list policy, status lines), `DownloadNotifier.swift` (UserNotifications),
`DownloadsView.swift` (the row and the Mac toolbar button), `WebKitPageHost.swift` (the policies).

- **What becomes a download** (`WebKitPageHost`): a navigation action with `shouldPerformDownload`
  (`<a download>`, "Download Linked File", `blob:` and `data:` links the page made) and a response with
  `Content-Disposition: attachment`, a type WebKit cannot show (main frame only), or a PDF while
  `pdf.viewer = download`. Each answers `.download` and arrives through `didBecome download`.
- **Where it goes**: the Mac: the system's Downloads folder, or `downloads.directory`; with
  `downloads.ask_where_to_save` a save panel (sheet on the window) asks for each file. iOS and iPadOS
  (`DownloadFolder.swift`, `AxionMobile/DownloadFolderPicker.swift`): never a question per file. The
  first download shows the system's folder picker (`UIDocumentPickerViewController`, folders only) once;
  the folder (Files > On My iPhone/iPad > Downloads, as in Safari) is kept as a security-scoped bookmark
  in `<profile>/downloads/folder.bookmark`. WebKit writes to a staging folder in the temporary directory;
  when the download is complete `DownloadFolderGrant.deliver` moves the file into the folder (scope opened
  around the write, a taken name gets ` 2`). A stale or unreadable bookmark, a folder that cannot be opened
  or written, or a cancelled picker falls back to Axion's own `Documents/Downloads` and the next download
  asks again. Settings > General has "Download Location" (the folder's name) with "Change...".
  `downloads.ask_where_to_save` and `downloads.directory` are hidden on iOS (`not_on_mobile` in the schema
  export, `NOT_ON_MOBILE` in `labels.rs`). iOS has no public address of the Files app's Downloads folder,
  so the picker starts at the granted folder or the app's own and the user taps Downloads. The iOS
  `Info.plist` has `UIFileSharingEnabled` and `LSSupportsOpeningDocumentsInPlace`, so the fallback files show in
  the Files app under On My iPhone > Axion > Downloads. A taken name gets ` 2`, ` 3`... (`DownloadNames`,
  the Finder's way; names are made safe first: no `/`, `:`, control characters, leading dots).
- **The list** is the core's `downloads` table, the desktop's (migration 24 adds `received`, `started`
  and `resume_path`; the desktop's own list query skips running and paused rows). `Profile.beginDownload`
  and `updateDownload` write progress (at most every two seconds, and at every state change);
  `Profile.downloads` returns all rows; `clearDownloads` drops only ended ones. At launch a download
  that was running is failed ("Interrupted when Axion quit"), a paused one stays paused;
  `downloads.list_limit` and `downloads.remove_list_items` (after one day, on quit = at the next start)
  trim the ended entries.
- **Pause** cancels the `WKDownload` and keeps its resume data in `<profile>/downloads/resume/<id>.resume`;
  **Resume** (and **Retry** of a failed download that has resume data) feeds it to
  `WKWebView.resumeDownload(fromResumeData:)`. Without resume data, Resume and Retry start the address
  again (`startDownload(using:)`); a `blob:` or `data:` download cannot be retried (its page is gone).
  **Cancel** deletes the partial file and the resume data. Resuming gives WebKit a free destination:
  an empty placeholder is removed, a file with content gets a new name.
- **UI**: the Downloads screen (sidebar row, iPhone More sheet, iPad sidebar) shows a progress bar,
  size, speed and time left, the site, and Pause / Resume / Cancel / Retry buttons; Show in Finder
  (Mac), Quick Look and Share (iOS), Copy Address, Remove from List and Clear List (ended entries only).
  The Mac toolbar has a downloads button with a progress ring once the list has an entry; a click opens
  the list in a popover, which also opens when a download starts. The iPhone's More sheet shows the
  number of downloads that are running or paused.
- **Notifications** (`downloads.notify_when_finished`, default on): the system's permission prompt
  appears when the first download starts, not at launch. A finished or failed download posts a local
  notification (no banner while the app is in front); a tap opens the file (Mac) or the Downloads screen.
  `UNUserNotificationCenter` is only touched when the process is a `.app` bundle, so `swift run` and the
  tests never ask.
- **Live Activity** (iOS, `downloads.live_activity`, default on, `mobile_only`): download progress on the
  Lock Screen and in the Dynamic Island (compact: ring and percent; expanded: name, bar, "x of y MB · z min
  left" and a Pause/Resume button). `AxionMobile/DownloadLiveActivity.swift` observes
  `DownloadsController` (`items`, `live`, `settings`), starts one activity for all running downloads, sends
  an update at most once a second, ends with a "Download Complete" (or "Download Failed") state that stays
  4 s, and ends at once on cancel or when the setting goes off. The rules (mapping, outcome, throttling) are
  pure code in `AxionUI/DownloadActivityLogic.swift` (`DownloadActivityMapper`, tested in
  `DownloadActivityTests`). The attributes and content state are the package target `AxionActivity`; the
  widget extension target `AxionWidgets` (`AxionIOS/AxionWidgets`, embedded in `PlugIns`, bundle id
  `org.axionbrowser.Axion.AxionWidgets`) draws the views from the content state; the texts come ready
  translated from the app. The Pause button is `AxionIOS/Shared/DownloadsPauseIntent.swift`, a
  `LiveActivityIntent` compiled into both targets: the system runs it in the app's process, where it posts
  a notification the coordinator turns into pause/resume. Limits: no push server, so the activity updates
  **only while the app runs** (iOS suspends it soon after it leaves the foreground; the activity then keeps
  its last state, and an activity left by a killed run is ended at the next launch). Sideloading: the
  extension is one more App ID (`<app id>.AxionWidgets`); a free Apple ID allows 10 App IDs per week, and
  the IPA must keep `Payload/AxionIOS.app/PlugIns/AxionWidgets.appex` (both workflows check it).
- The demo downloads (`--seed-demo`) are CI-only and stay behind that flag; nothing seeds the list
  otherwise.

## Playlist downloads (macOS, iPadOS, iOS)

Playlist videos can be saved for offline use like on the desktop. Code: core `crates/axion-ffi/src/mediadl.rs`
(over `axion-mediadl`), `AxionKit/MediaDownloads.swift`, `URLSessionMediaFetcher.swift`,
`PlaylistDownloadLogic.swift` (pure rules), `AxionUI/PlaylistDownloads.swift` (the controller),
`BrowserModel+PlaylistDownloads.swift`, `QuickAccessView.swift` (the row).

- **Where**: the Playlist row's context menu (long-press) has Download, Cancel Download, Retry Download
  (a failed one continues from the pieces on disk) and Delete Download (the video stays on the Playlist).
  The row shows Queued, Preparing, "Downloading 40 %" with a bar, Merging, "Downloaded - 12 MB" or why it
  failed; a stream that can never be saved (DRM, live, assembled by the page) says so and offers nothing.
  `playlist.auto_download` (Settings > Media > Playlist, "Download playlist items") downloads a video as soon
  as it is added.
- **Storage**: `playlist.directory` (config key), default `<profile>/playlist` inside the app (never the
  Downloads folder, as on the desktop; no folder grant or picker is involved). The state is the core's
  `playlist.dl_*` columns (`none`, `queued`, `downloading`, `merging`, `done`, `failed`, `streaming`), the same
  the desktop writes. A download that was running when the app ended is reset to "not downloaded" at the next
  launch (downloading again continues). `playlist.keep_downloads_days` and `playlist.remove_watched_downloads`
  delete old or watched files (the items stay); removing an item deletes its file while
  `playlist.delete_files_on_remove` is on (default). The absolute path in the database can change when iOS
  moves the app's container, so a stored path that is gone is looked up by file name in the current folder.
- **Playing**: a downloaded item plays from its file in the system's player (offline). A `.ts` join is tried
  first as a probe and falls back to the page when AVFoundation refuses it.
- **Network**: the core builds no TLS stack for Apple (`axion-mediadl` without its `ureq` feature). Every
  request goes through the app's `URLSessionMediaFetcher` (a UniFFI foreign trait `MediaFetcher`: `open`,
  `read`, `close`), one GET per call, redirects not followed (the core follows them so each hop carries the
  cookies of its own host), body streamed in chunks with back-pressure. Cookies (the web view's store), the
  page as `Referer` (and the page's own address as the retry after a 401/403), the page's WebKit user agent
  and `Accept-Language` come from the app; the core builds the browser-like headers.
- **What is saved**: plain files (mp4, mov, webm, mp3 ...) with resume of a `.part`; HLS (`.m3u8`) and
  DASH (`.mpd`): best variant under `media.download_max_height`, segments in parallel with retries
  (`media.download_parallel`, `download_retries`, `download_retry_seconds`), AES-128, init segments, byte
  ranges. **Without ffmpeg** (an iOS app cannot start programs): fragmented MP4 (CMAF) with one track is saved
  as `.mp4` and plays; MPEG-TS is saved as `.ts` (AVPlayer often cannot play a bare `.ts`, the page plays it
  then); a separate audio track is not joined (video only, the row's note says so). DRM and live streams are
  refused with a reason.
- **Running**: `run` blocks a thread of its own (a dispatch queue, not the main thread or the Swift pool);
  progress is polled twice a second (`MediaDownload.progress`), Cancel sets the core's flag and cancels the
  URLSession tasks. iOS suspends a backgrounded app after a short grace period
  (`beginBackgroundTask`); the download then stops and has to be started again. There is no Live
  Activity or notification for Playlist downloads and the rows are not in the Downloads list (they are the
  Playlist's, as on the desktop).

## Back to the start page

A tab whose first page was opened from the start page (a tile, the address field, a suggestion;
`BrowserTab.startsAtHome`) can go Back to it: `BrowserModel.goBack()` shows the start page over the
loaded page (`showsHome`; the web view and its back/forward list stay alive) and Forward shows the
page again; `canGoBack`/`canGoForward` include that step. Tabs made for an address (`newTab(url:)`)
have no start page behind them, and opening a site from the start page again starts a new history.
`BrowserPageView` slides the page off to the right (and back) with `AxionMotion.selection`; on the
iPhone a left-edge pan (`EdgeBackCatcher`, a `UIScreenEdgePanGestureRecognizer` on the window,
only active while WebKit has nothing to go back to) pulls the page along with the finger
(`homeSwipeOffset`) and commits by distance or speed (`HomeSwipe.commits`). Session restore: the
core's tables know nothing of this, so the two flags are saved per tab id in the tab state archive
(`home.json`, `TabStateArchive.homeMarks`).

## Search in every list, collapsible History, private-tab lock, Settings links

- **List search.** History, Bookmarks, Downloads, Reading List, Playlist, Passwords, Website Data,
  the Website Settings site list (when no page is open), Settings and the tab overview all search.
  One rule, `AxionKit/ListFilter.swift`: every word of the query must be found (case and
  diacritics ignored) in the title, the address or the host; an empty result shows
  `ContentUnavailableView.search`. The field is `.listSearchable` (`AxionUI/ListSearch.swift`):
  always visible in the navigation bar on iPhone and iPad, in the toolbar on the Mac. The tab
  overview keeps its own Safari-style magnifier that grows into a field (it uses `ListFilter` too);
  History searches through the core (`historyByDay(query:)`, all pages, not only the loaded 1000).
- **History days.** Each day is a `DisclosureGroup` with its count; only today starts open, older
  days open on a tap, and while searching every day with a match is open (`HistoryDayExpansion`).
- **Lock Private Tabs** (`privacy.lock_private_with_device`, default off; label "Face ID" on iOS,
  "Touch ID or Password" on the Mac; `privacy.lock_private_after_minutes`, default 0). Entering the
  private set (tab overview, new private tab, selecting a private tab) always locks. Returning
  from the background locks when the app was away at least N minutes (0: always). While locked, and
  while the app is inactive (the app switcher snapshot), `.privateTabLock(model)` covers the whole
  window with a blur and an Unlock button (LocalAuthentication `.deviceOwnerAuthentication`, the
  vault's policy: biometrics with passcode or account-password fallback; it asks once by itself).
  "Show Normal Tabs" leaves without unlocking. No passcode: stays locked and says so. The state
  machine is `AxionKit/PrivateLock.swift` (`PrivateLockState`, XCTests in `ListSearchTests.swift`
  and `SettingsLinkAndLockTests.swift`). The desktop's own `privacy.lock_private_tabs` (account
  password) is separate and stays desktop only.
- **Settings links.** `model.openSettings(pane: SettingsPaneID, key:)` queues a
  `SettingsDestination`; the window selects the pane (`SettingsModel.open`: the Mac's sidebar, the
  iPhone's and iPad's pushed pane), scrolls to the key and highlights it for a moment
  (`SettingsLinkResolver` picks the key's own pane if the given one does not hold it). Used by the
  Shields panel (Privacy & Shields, `shields.default_level`), Website Settings ("Website Defaults
  in Settings", Websites), Downloads ("Download Settings", `downloads.ask_where_to_save`) and
  Passwords ("Password Settings", `passwords.autofill`). The plain gear buttons open Settings as
  before.

## Mac tab overview

`AxionMac/MacTabOverview.swift` draws the desktop's tab overview over the window (sidebar and page,
under the toolbar). State and actions are `BrowserModel.showsTabOverview`, `toggleTabOverview()`,
`chooseFromOverview(_:)` (`AxionUI/MacTabOverviewModel.swift`); the layout is the iPad's
`TabOverviewLayout`, the Tabs | Private switch `OverviewSets`. The toolbar item `tab_overview` and
the Tabs menu item (keymap action `tab_overview`) toggle it, Done or Escape closes it. Thumbnails are
switched on (`capturesThumbnails`) the first time it opens; `BrowserWindow` draws the background
render host behind the page so other tabs can be pictured.

## Import from other browsers (Mac)

File > Import from Another Browser... and Settings > General > Import open `ImportSheet`
(`AxionUI/BrowserImportViews.swift`). `BrowserImporter` (state: scan, choices, one profile after the
other, result) talks to the core through `ImportBackend`; `ProfileImportBackend` is the real one
(`importScanSources` and `Profile.importFromSource` in `crates/axion-ffi/src/import.rs`, over
`axion-import`). The reading runs off the main thread. Safari needs Full Disk Access (the sheet says
so and opens the pane). Tests: `cargo test -p axion-import -p axion-ffi` (a fake `~/Library/Safari`,
the fixture home of the other browsers), `BrowserImportRulesTests`, `BrowserImporterTests`.

## Sync (Mac)

Settings > Account > Sync drives the core's folder sync (`axion-sync`): `SyncEngine` in
`crates/axion-ffi/src/sync.rs` keeps this device's replica (`sync-state.json` in the profile) and the
passphrase in memory and runs one blocking round (`sync_now`), reading `sync.*` from `config.toml`.
`SyncController` (AxionUI) owns the status, runs the round off the main thread, starts due rounds from
a 5 s tick (`SyncSchedule`) and tells the library and Settings when a round brought something in.
Pure logic is in `AxionKit/AxionSync.swift` (`SyncStatusText`, `SyncSchedule`, `SyncPassphraseCheck`).
Tests: `cargo test -p axion-ffi` (two profiles through a folder, wrong passphrase, missing folder,
stop), `SyncControllerTests`, `SyncStatusTextTests`, `SyncScheduleTests`.

## Page translation (macOS, iPadOS, iOS)

A page in another language than the interface (or `translation.target_language`) gets a glass bar
"Translate this page?" over the page; the toolbar item `translate` (Mac), the View menu, the More
sheet (iPhone), the More menu (iPad) and the address field's long-press menu translate it or show the
original. The work is the system's Translation framework (on this device, free; it asks to download
language data): `PageTranslationController` takes the batches of text the desktop's `page.js` finds in
the visible part of the page, a `.translationTask` session (`pageTranslationSession`, attached once in
`PageHost.swift`) translates them, and the script puts the text back and translates text that appears
later (`translation.translate_changes`). The page's language comes from `<html lang>`, else a guess of
the script. Rules (`translation.*`, same file as the desktop): `offer`, `target_language`, `never_sites`
(and subdomains), `known_languages` ("Never translate <Language>"), `always_languages` ("Always translate
<Language>", Apple-only: translates by itself when the language data is installed; never lists win);
"Always translate on this site" is the profile's `translate_auto`. The "translated" bar fades out after
`translation.bar_hide_seconds` (4; 0: stays), the offer bar stays until answered. The Mac toolbar item
`translate` has a menu (like Reader's) with the language, site and target choices.
Tests: `PageTranslationTests` (rules, protocol, script filter rules, batches, state) and
`PageTranslationControllerTests` (offer and start flow with a fake host; the framework session itself
needs a device).
