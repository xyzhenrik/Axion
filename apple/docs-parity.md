# Apple apps: parity with the desktop browser

What the SwiftUI apps (macOS, iOS, iPadOS; WKWebView) do compared with the Linux/Windows browser.
This file lists differences that come from the platform, not unfinished work.

## Shields

Core: `crates/axion-shields` (`webkit`, `cosmetic`, `debounce` modules) and `crates/axion-ffi`
(`ShieldsEngine`). Swift: `AxionKit/AxionShields.swift` (wrapper), `AxionUI/ShieldsController.swift`
(lists, compile, hosts), `ShieldsMessageHandler.swift` (`ShieldsPageSession`: page scripts, message
handlers, counter, address cleaning), `ShieldsRequestScript.swift`, `ShieldsStatsScript.swift`,
`ShieldsCosmeticScript.swift`, `ShieldsScripts.swift` (failure reporter), `ShieldsMessages.swift` and
`ShieldsURLCleaning.swift` (pure logic, tested), `ShieldsLogic.swift`, `ShieldsPanel.swift`,
`WebKitPageHost.swift`.

Shields on Apple has four layers, like Brave's iOS Shields:

1. **Content blockers** (static, WebKit applies them): the filter lists (`shields.lists`,
   `shields.update_interval_hours`, downloaded with URLSession into `<profile>/shields/lists/`, the
   desktop's cache layout) become WebKit rule lists with adblock-rust's converter: `net` (third-party
   network rules; its last rule in every chunk is Brave's first-party protection: an
   `ignore-previous-rules` for first-party loads), `net-first-party` (Aggressive only), `cosmetic`
   (`css-display-none`), `cookies` (`block-cookies`, sign-in hosts excepted) and `mixed-content`
   (always attached, every level: `make-https` for `http://` subresources of `https://` pages, local
   addresses excepted; it needs `if-top-url`). At most 150 000 rules per list (the export chunks
   instead of truncating), named by a hash of their content; `WKContentRuleListStore` compiles them
   (completion-handler APIs) and a list already compiled under its name is not compiled again, so only
   changed list texts recompile. A tab has the lists of its site's level (Off: only `mixed-content`);
   a navigation to a site with another level swaps them in the navigation policy.
2. **Request blocking from script** (`ShieldsRequestScript`, page world, all frames): `fetch`,
   asynchronous `XMLHttpRequest`, `navigator.sendBeacon` and `WebSocket` ask the core over a
   reply message handler before the request goes out; a blocked `fetch` rejects with
   `TypeError('Load failed')`, a blocked XHR ends with `error`/`loadend`. Answers are cached per page.
   Messages carry the page's random token (a ring of recent tokens is valid; pages cannot spoof the
   handler); requests to the page's own host are only asked about on Aggressive.
3. **Stats** (`ShieldsStatsScript`, isolated world): cross-origin `script`, `img` and `iframe` addresses
   at load and from a MutationObserver, batched every 500 ms; the core re-checks each address (frame
   and page aware) and counts those it would block, once per address. Reports of frames whose site
   (eTLD+1) is neither the tab's nor that of an iframe the page showed are dropped. The old failure
   reporter (`error` events of `link`, `video`, `object` ...) stays as a second source.
4. **Cosmetic filtering and scriptlets** (`ShieldsCosmeticScript`): per frame the core gives the
   selectors to hide, procedural filters (`:has-text`, `:upward`, `:matches-css`, `:xpath` with
   `:remove`, `:style`, `:remove-attr`, `:remove-class`; this needs adblock-rust's `css-validation`
   feature, which is now on for the desktop too), the exceptions and the scriptlets. Hiding is one
   constructed stylesheet (a `<style>` where unsupported); generic hiding is lazy (classes and ids are
   collected, throttled to 100 ms, the core says which generic selectors matter; above 1000 added
   nodes the script polls every second). Aggressive also ignores the sites' `$generichide` opt-outs.
   Scriptlets run in the page world: for the main frame as a user script prepared for the address
   the tab is about to load (so they run at document start, guarded by the host name), for other
   frames over `evaluateJavaScript(in:)` right after the frame's script asked (a moment after the
   document started, so scriptlets that must beat the page's first script can lose the race there).
   The resources are the embedded uBlock Origin set plus the extra set (`shields.resources_url`,
   Brave's by default) that the app downloads next to the lists, like the desktop.

Address cleaning of top-level navigations (all done by cancelling and loading the cleaned request with
the click's Referer kept): tracking redirectors are skipped (`shields.debounce_redirects`, the
embedded rule set `crates/axion-shields/resources/debounce.json` in Brave's rule shape, only when the
site eTLD+1 changes; the desktop uses the same rules for document requests), tracking parameters
are stripped (`shields.strip_tracking_parameters`), and `http://` goes to `https://` first
(`security.https_mode`, as on the desktop: First falls back to `http://` after `security.https_fallback_s`
seconds or a connection failure and remembers the host for `security.https_fallback_minutes`; Only does not
fall back and shows WebKit's error page, there is no interstitial yet; local hosts, IPs and addresses with a
port are not upgraded).

| Shields key | Apple |
|---|---|
| `shields.default_level`, per-site level (profile, same table as the desktop) | works (lists, scripts and cleaning per tab) |
| `shields.lists`, `shields.update_interval_hours` | works (URLSession download; reconverted when the texts change) |
| `shields.resources_url` | works (downloaded next to the lists; scriptlets and `$redirect` resources) |
| `shields.hide_ad_elements` | works: static `css-display-none` rules, cosmetic script, scriptlets |
| `shields.block_third_party_cookies`, `shields.sign_in_hosts` | works as a `block-cookies` list with exceptions (WebKit's own tracking prevention applies as well) |
| `shields.strip_tracking_parameters` | works (`utm_` on Aggressive) |
| `shields.debounce_redirects` | new key (default on); Apple and desktop |
| `security.https_mode`, `https_fallback_s`, `https_fallback_minutes` | works for top-level navigations |
| `shields.block_redirects` | partly: see below |
| `shields.block_popups` | works for windows a page opens (`createWebViewWith`, opened as a tab): `allowPopup` decides unless the site own pop-up choice (Website Settings) says otherwise; see the Settings section below |
| `shields.page_list_max` | works (hosts kept per page); `popover_list_rows` not used (the panel shows three) |
| `shields.page_counter_update_ms` | works (Apple only: how often a page's blocked counter reaches the chrome) |
| `shields.popup_notice_seconds` | works (Apple only: the "Pop-up blocked" notice goes away after this many seconds, default 8; 0: it stays) |
| `home.show_stats` | works: the privacy card shows when Shields exists |

Not done (no equivalent setting on the desktop either): fingerprinting protection (farbling) and a
cookie-blocking script.

### Differences that come from the platform

- **Content blockers are static**: `$important` rules are third-party only on Standard, and whatever
  adblock-rust's converter cannot express (`$removeparam`, `$csp`, `$badfilter` ordering, entity
  patterns, regexes WebKit rejects) is dropped from the lists. The script layers above catch part of it
  (requests made from script, cosmetics), not loads of the page itself (images, scripts in markup).
- **Async answers**: request blocking costs one message round trip per distinct request (cached); a
  `sendBeacon` to an address not asked about yet returns `true` and is sent after the answer, and goes out
  unasked while the page is hidden. Wrapped `fetch`/`XMLHttpRequest` are visible to a page that
  inspects `fetch.toString()`. A WebSocket to an address not asked about yet connects and is closed
  when the answer is "blocked".
- **Cosmetic and scriptlets in subframes** arrive after the document started (see above); the page's
  main frame is prepared in the navigation policy and runs at document start, unless a redirect changes
  the host (then it falls back to the late path; IDN hosts compare as WebKit spells them).
- **Redirect blocking** is decided in `decidePolicyFor` for top-level navigations only. WebKit does not
  say whether a script navigation followed a click nor whether it was a server redirect, so only link
  and form activations count as a click: on Aggressive a script-driven cross-site navigation after a
  click can be refused. Frame-initiator redirects are not checked.
- A rule list WebKit refuses to compile (too big, an unsupported pattern) is skipped and the others
  stay: Shields then blocks less, silently. The list files are in `<profile>/shields/webkit/`.

### The blocked counter (honest accuracy)

WebKit gives no callback for content blocker blocks (and the private `_WKContentRuleListAction` is not
used). The counter is made of: addresses the request script had blocked (certain), cross-origin
script, image and iframe addresses the core's matcher would block (Brave's way: it counts what the
lists say, which can include a request WebKit let through because the static list could not express the
rule), and failed loads of other elements. Each address counts once per page.

This is not exact in either direction: CSS `url()` images, fonts, `<link rel=preload>`, prefetches and
requests of elements that never enter the document are not seen; a request the matcher would block but
that failed for another reason counts too.

Totals are the desktop's counter (`shields.blocked_total` in the profile database); bandwidth and time
saved are the desktop's estimates (50 KiB and 50 ms per blocked request).

## Downloads

Core: `crates/axion-store` (`downloads` table, migration 24) and `crates/axion-ffi` (`library.rs`:
`downloads`, `beginDownload`, `updateDownload`, `clearDownloads`). Swift: `AxionUI/DownloadsController.swift`,
`DownloadsLogic.swift`, `DownloadNotifier.swift`, `DownloadsView.swift`, `WebKitPageHost.swift`.

| Key | Apple |
|---|---|
| `downloads.directory` | Mac: the folder (empty: Downloads). iOS and iPadOS: hidden (`not_on_mobile`); files go to the Files folder the user grants once (Settings > Download Location), else `Documents/Downloads` |
| `downloads.ask_where_to_save` | Mac: a save panel for each file. iOS and iPadOS: hidden (`not_on_mobile`), no question per download (the folder is granted once). Note: the shared default is on, so the Mac asks every time until it is switched off |
| `downloads.save_without_dialog` | desktop only (hidden) |
| `downloads.open_safe_files` | Mac: images, PDFs, text, audio and video open when done. Not on iOS |
| `downloads.remove_list_items`, `downloads.list_limit` | applied when the list is read at launch ("on quit" = at the next start) |
| `downloads.notify_when_finished` | new key (default on): local notification when a download finishes or fails |
| `privacy.lock_private_with_device`, `privacy.lock_private_after_minutes` | new keys (default off, 0): private tabs and their overview cards are covered until Face ID / Touch ID / passcode (Mac: Touch ID or account password); also covered in the app switcher; relocks on entering the private set and after N minutes in the background |
| `downloads.live_activity` | new key (default on, iPhone and iPad only): download progress as a Live Activity on the Lock Screen and in the Dynamic Island; updates only while the app runs. Hidden on the Mac |
| `appearance.icon_follows_dark_mode` | new key (default on, iPhone and iPad only): the app sets its alternate icon `AppIconDark` in Dark Mode and the primary icon in Light Mode while it is open; iOS shows a notice at each change. Hidden on the Mac |
| `downloads.show_site_icons`, `downloads.drag_out`, `downloads.finish_watchdog_seconds` | not used |
| `pdf.viewer = download` | PDFs are saved instead of shown |

Differences that come from the platform:

- **Pause** only keeps the bytes when the server and WebKit give resume data (`Accept-Ranges`, a
  validator). Without them Resume starts over. `blob:` and `data:` downloads cannot be retried.
- WebKit gives no per-download speed: the speed and the time left come from the bytes seen twice a
  second and are smoothed.
- A download stops when the app is quit; the list shows it as failed ("Interrupted when Axion quit")
  and Retry starts it again (a paused one resumes). iOS may also suspend a backgrounded app: downloads
  continue only while the system keeps the app running (no background `URLSession` yet).
- The page's `window.open(blobUrl)` and downloads started by `createWebViewWith` pages are not caught
  (the host opens such windows as plain tabs, which download nothing by themselves).

## Bookmarks and History

Core: `crates/axion-store` (`bookmark_folders.rs`: folder tree, move, order; `delete_history_host`),
`crates/axion-import` (Netscape HTML reader and writer, reused) and `crates/axion-ffi` (`bookmarks.rs`).
Swift: `AxionKit/BookmarkTree.swift` (folder paths, tree, move rules, drag ordering),
`AxionKit/HistoryGrouping.swift` (days, clear ranges, site host), `AxionKit/AxionProfile+Library.swift`
(wrappers), `AxionUI/BrowserModel+Bookmarks.swift`, `BookmarksView.swift` (panel, Add/Edit sheet, Move to
sheet), `HistoryView.swift`.

| Desktop (bookmark manager, History sheet) | Apple |
|---|---|
| Folders as paths ("Dev / Rust") in `bookmarks.folder_path`, no folder table | same data; create, rename, move, delete (with its bookmarks), nesting. A folder without bookmarks is remembered in the `meta` key `bookmark_folders` (the desktop ignores it) |
| Top level = "bookmarks bar" | called **Favourites** on Apple; its bookmarks are the start page's "Bookmarks" tiles (the desktop's start page ranks all bookmarks by visits instead) |
| Edit title, address, folder; the address of another bookmark is refused | Edit sheet (same fields and rule), Add Bookmark sheet with folder picker and "New Folder…"; a page that is bookmarked already opens its edit form |
| Search | filters title, address and folder (every word) |
| Order of bookmarks (`position`) | drag a row in front of another or onto a folder (`draggable` / `dropDestination`, Mac and iPad), `onMove` in Edit mode (iPhone), "Move to…" sheet and swipe on every device; a folder cannot go into its own subtree (refused in Swift and in the core) |
| Export HTML | Netscape HTML through `fileExporter` (Favourites go in the Bookmarks Bar folder); JSON and CSV export stay desktop only |
| Import HTML / JSON | `fileImporter` (Netscape HTML, Chromium JSON, Firefox backup, Axion JSON), merged by address, summary alert; the file's site icons are not imported |
| Open all | "Open All in Tabs" on a folder and on Favourites (web pages only, subfolders after the folder's own bookmarks; the first tab is shown) |
| History by day, search | one row per page and day under Today / Yesterday / dates; the day is the user's (the core gets the UTC offset of the moment, so a day across a DST change can be an hour off at its edge) |
| Delete one entry, delete a site | "Delete" removes the page with all its visits (every day, as on the desktop); "Delete All from {site}" removes the site's pages (`www.` ignored, a port counts) |
| Clear history by range | Safari's four: the last hour, today, today and yesterday, all time (`clear_history_since`; a page also visited before the range stays, with its last visit corrected) |
| Private tabs record nothing | same rule (`BrowserModel.pageChanged`) |
| Command-D (`bookmark_page`) | opens the Add Bookmark sheet (Mac menu, iPad keyboard, iPhone More menu); the Mac's Bookmarks and History menus also list "Show All Bookmarks" / "Show All History" (`show_bookmarks`, `show_history`) |

Differences that come from the platform:

- The panels are sheets (Quick Access), not pages; there is no separate bookmark manager window.
- On iOS and iPadOS reordering by `onMove` needs the Edit button; the Mac drags directly.
- Files go through the system file importer and exporter (no fixed file name or folder).

## Settings: every key shown on Apple takes effect

Rule: a key the Apple Settings show must change behaviour; a key that cannot apply to WebKit or the
Apple apps is hidden. Hidden keys are `desktop_only` in the schema (`NOT_ON_APPLE` in
`crates/axion-config/src/labels.rs` lists each with its reason, a Rust test keeps the list honest);
keys without a row are hidden too, except `APPLE_RAW_KEYS` (the "Show All Keys" list of Advanced
shows only those). `mobile_only` keys (the iPhone toolbar) show on iOS and iPadOS only
(`SettingsSchema(mobile:)`).

How it is wired: `AppleSettings` (`AxionKit/AppleSettings.swift`) is the snapshot of `config.toml`;
`AppleSettings.policy(for:)` maps it and a site's own choices (`SiteOverrides`, the profile's
per-site table, read through `axion-ffi` `sites.rs`) to plain values (`PagePolicy`), which
`WebKitPageHost` applies. `AppleSettingsController` (`AxionUI`, one per profile) holds the snapshot,
the sites' table and the compiled content rule lists, and tells the page hosts on every change
(`BrowserModel.appleSettingsChanged()`, called next to `shields.settingsChanged()` by the Mac app and
`MobileSession`). The mapping is pure and tested in `AppleSettingsTests`.

Legend: "before" is what happened at the start of this work (saved to `config.toml`, no effect unless
noted); "now" is applied.

### Applied

| Key | Before | Now |
|---|---|---|
| `preferences.fonts.size` | ignored | page zoom x size/16 (`WKWebView.pageZoom`), together with the zoom |
| `preferences.fonts.minimum_size` | ignored | `WKPreferences.minimumFontSize` |
| `preferences.accessibility.force_dark` | ignored | the web view's appearance is dark: pages that follow `prefers-color-scheme` turn dark (WebKit has no forced dark mode) |
| `zoom.default_percent`, `zoom.remember_per_site` | ignored | default zoom; a site's own zoom (Website Settings) when remembered |
| `tabs.open_links_in_background` | ignored | `target=_blank` links and pages' `window.open` after a click open a tab (`createWebViewWith`); in the background unless off |
| `network.navigation_timeout_seconds` | ignored | `URLRequest.timeoutInterval` of loads the app starts (0: WebKit's limit) |
| `general.language` | ignored (the system's) | the interface language, live (Mac: scenes read it; iOS: `MobileSession.localizer`); `--lang` wins |
| `input.swipe_navigation` | ignored | `allowsBackForwardNavigationGestures` |
| `input.pinch_zoom` | ignored | Mac `allowsMagnification`, iOS the scroll view's pinch recogniser |
| `address.suggest_history`, `address.suggest_bookmarks` | ignored | the suggestion list (`SuggestionPlan`) leaves those hits and the recently visited row out |
| `address.suggest_tabs` | ignored | the "Switch to Tab" rows (open tabs of the shown tab's set) |
| `address.search_suggestions`, `address.search_suggestions_max`, `address.search_suggestions_debounce_ms` | new keys (the Linux desktop has no online suggestions yet) | the current engine's suggest endpoint is asked while typing (never in a private tab, never for addresses); at most `_max` rows, `_debounce_ms` after the last keystroke |
| `preferences.search_engines.keywords` | ignored | `@keyword query` in the address field searches that engine (built-in and the user's own, `SearchKeyword`) |
| `security.send_gpc` | ignored | `navigator.globalPrivacyControl` is true (user script in every frame). WKWebView cannot add the `Sec-GPC` header |
| `safe_browsing.enabled` | ignored | `WKPreferences.isFraudulentWebsiteWarningEnabled` (WebKit's own check; `axion-safebrowsing` is not in `axion-ffi`) |
| `data.clear_cookies_on_quit` | works | the account's persistent store (not WebKit's shared default) is emptied when the app quits (the main run loop waits up to 3 s for WebKit) and again at the next launch before a page loads, in case the quit was cut short |
| `data.clear_range`, `data.clear_history`, `data.clear_cookies`, `data.clear_cache`, `data.clear_downloads` | works | remembered choices of Settings > Privacy > Clear Browsing Data |
| `devtools.enabled` | ignored | `WKWebView.isInspectable` (Safari's Develop menu) |
| `preferences.site.javascript` + per site | ignored | `WKWebpagePreferences.allowsContentJavaScript` per navigation (reload to apply) |
| `preferences.site.images` + per site | ignored | content rule list (`block`, image and svg-document) with `if-top-url` / `unless-top-url` for the sites |
| `preferences.site.cookies` + per site | ignored | content rule list (`block-cookies`) the same way. Shields' third-party rule stays on top |
| `preferences.site.popups` + per site | ignored | `allow`: script popups open too (`javaScriptCanOpenWindowsAutomatically`); an own `block` shows the notice "Pop-up blocked on site" (Open / Always Allow); otherwise Shields decides (`shields.block_popups`, `allowPopup`) and a click opens |
| `preferences.site.autoplay` | ignored | `mediaTypesRequiringUserActionForPlayback`; read when a tab's web view is made, so open tabs keep the old value. Not per site (the configuration cannot change) |
| `permissions.camera`, `permissions.microphone` + per site | ignored | `requestMediaCapturePermissionFor`: a remembered yes grants, no or default Block denies, Ask is WebKit's own prompt (as in Safari). Needs `NSCameraUsageDescription` (added to both plists) |
| `permissions.location` + per site | ignored | Block (or a site's no): a script makes the page's geolocation fail with PERMISSION_DENIED. Ask: WebKit's / the system's prompt. A site's yes only skips the script |

Per-site "Website Settings" (new): the View menu on the Mac, the More sheet on iPhone, a toolbar
button on iPad. It edits the same per-site table as the desktop's Settings › Websites
(`content.javascript`, `content.images`, `content.popups`, `content.cookies`, `zoom` as Chromium's
zoom level, and the remembered camera, microphone and location decisions) plus an Apple-only
`content.desktop_site` (`desktop` / `mobile`: `preferredContentMode`, default: the system's choice).
"Reset Website" removes them. Not offered per site: autoplay (see above), images are applied by a
rule list, so a change reloads the page.

### Applied before this work (unchanged)

`general.search_url` and `preferences.search_engines.custom` (+ `max_custom`), `address.recent_searches`
(+ `_max`), `address.suggest_per_section`, `address.voice_*`, `tabs.show_audio_indicator`,
`tabs.restore_session`, `window.restore_windows`, `home.show_top_sites`, `home.show_bookmarks`,
`home.bookmark_count`, `home.show_reading_list`, `home.show_stats`, `home.background*`,
`home.top_sites_*`, `home.max_backgrounds`, `home.fetch_missing_site_icons`,
`sidebar.reading_list_mark_read_on_open`, `passwords.lock_after_minutes`, `passwords.generator_*`,
`passwords.clear_clipboard_seconds`, `layout.phone_bar_*` (iOS only now), the `shields.*` and
`security.https_*` keys (table above), the `downloads.*` keys and `pdf.viewer` (table above).

### Hidden on Apple (and why)

| Keys | Why |
|---|---|
| `general.homepage`, `links.external_in_new_window`, `preferences.languages.spellcheck` | no Home button; the system opens links from other apps; WKWebView has no spell checking switch |
| `preferences.fonts.standard`, `serif`, `sans_serif`, `fixed`, `fixed_size` | WKWebView cannot change a page's font families or the fixed-width size |
| `preferences.accessibility.force_dark_skip_dark_pages`, `increase_contrast`, `reduce_motion`, `announce_downloads` | WebKit cannot tell dark pages; contrast and motion follow the system's switches; the system announces notifications |
| `layout.tab_bar`, `layout.hide_single_tab_bar` (the iPad's tab bar always hides for a single tab), `tabs.keep_width_while_closing`, `middle_click_closes_tab`, `new_tab_joins_group`, `group_chips_in_bar`, `remember_site_mute` | the Apple tab bar has one layout; desktop tab strip behaviour |
| `tabs.close_after_days` | tabs keep no last-used date yet (a follow-up: `lastViewed` is in the session) |
| `tabs.freeze_after_minutes`, `discard_after_minutes`, `limit_memory`, `keep_media_awake`, `preferences.performance.energy_saver` | WebKit and the system suspend, free and power-manage pages |
| `home.show_search`, `show_clock`, `clock_format`, `show_notes`, `show_weather`, `weather_*`, `show_greeting`, `greeting_variety`, `background_rotation`, `live_wallpapers`, `neutral_ground` | the Apple start page has favourites, bookmarks, reading list, Shields statistics and one background |
| `safe_browsing.check_subframes`, `heuristics` | WebKit's own check has no such options |
| `privacy.lock_private_tabs`, `privacy.prompt_unlock_on_open` | the desktop's account-password lock; Apple uses the two keys below |
| `passwords.offer_to_save`, `passwords.autofill`, `autofill.*`, `passkeys.*` | no page AutoFill on Apple yet; passkeys are the system's |
| `permissions.screen_sharing`, `notifications`, `clipboard`, `other`, `preferences.site.insecure_content` | WKWebView has no screen sharing or web notifications; WebKit asks for the clipboard itself and always blocks insecure active content |
| `media.*` (skip, speed, captions, previews, fullscreen title, controls, download failure notifications), `playlist.*` (volume, quick action), `media.now_playing_*`, `media.auto_pip_on_tab_switch` | the player is the system's; Axion's own player, Now Playing sidebar card and the page-wide "Download Video" action are desktop features (Playlist playback and Playlist downloads work, see the next rows) |
| `playlist.resume_playback`, `playlist.autoadvance`, `playlist.watched_fraction`, `playlist.position_save_seconds`, `playlist.min_resume_seconds`, `playlist.resume_rewind_seconds`, `playlist.load_timeout_seconds`, `playlist.sort`, `playlist.continue_on_top`, `playlist.thumbnail_wait_seconds`, `playlist.thumbnail_max_px` | yes: the Playlist plays in the system's player (AVKit) or the page's own player, is ordered and given its thumbnails like the desktop's, see README "Playlist playback" (`sort` and `continue_on_top` have Settings rows on Apple too) |
| `playlist.auto_download`, `playlist.keep_downloads_days`, `playlist.remove_watched_downloads`, `playlist.delete_files_on_remove`, `media.download_max_height`, `media.download_parallel`, `media.download_retries`, `media.download_retry_seconds` | yes: Playlist downloads for offline use through `axion-mediadl` (README "Playlist downloads"). Rows in Settings > Media > Playlist: auto download, remove after a week/month, remove watched downloads, quality; the rest are config keys. `playlist.directory` works as a config key (default `<profile>/playlist`); `media.download_use_ffmpeg` and `ffmpeg_path` do nothing (iOS cannot start programs) |
| `address.suggest_downloads` | the Apple list has no such section |
| `input.ctrl_scroll_zoom`, `input.ctrl_wheel_page_first` | no Ctrl+scroll zoom in WKWebView |
| `network.*` (kill switch, leak protection, route, QUIC, DNS, IP check), `preferences.secure_dns.mode` | no routing layer on Apple; the system's DNS applies |
| `reader.remember_per_site` | the Reader look is one for every site on Apple |
| every key without a row except `APPLE_RAW_KEYS` | tuning values of the desktop UI and engine |

### Not covered

- Page UI (`WKUIDelegate`, in `WebKitPageHost`): `alert`, `confirm` and `prompt` are native alerts per tab
  (title: the page's host, queued; from the third dialog on the alert offers "Don't Allow More Dialogs
  from This Page", which holds until the tab navigates), `window.close()` closes the tab, device motion and
  orientation ask first, element fullscreen (video) is on. `<input type=file>`: macOS shows an
  `NSOpenPanel` (several files and folders as the page allows); on iOS WebKit's own picker needs only the
  usage strings (`NSCameraUsageDescription`, `NSPhotoLibraryUsageDescription`; saving a page's image
  needs `NSPhotoLibraryAddUsageDescription`). Link menus: macOS adds Open Link in New Tab / in Background,
  Copy Link, Share Link and Save Image to Downloads to WebKit's menu (the page's `contextmenu` event says
  what was clicked); the iOS long-press on a link shows Open, Open in New Tab / Background, Copy Link,
  Share. Images on iOS keep WebKit's own menu (Save to Photos, Copy). Not done: Save Image fetches the
  image without the page's cookies (`blob:` images are skipped); camera and microphone keep the system
  prompt (Settings > Websites decides the default).
- A pop-up a script opens without a click is dropped by WebKit with no signal, so there is no notice
  for it (unless popups are allowed). A window the app opens for `window.open` is a plain tab: the
  opener cannot script it, and `window.open('')` (about:blank) is ignored.
- Website data: normal tabs of an account share ONE persistent `WKWebsiteDataStore(forIdentifier:)`
  (the UUID is kept in `website-data-store-id` in the account's profile folder, so accounts stay apart);
  cookies, logins, local storage, IndexedDB and caches survive tabs and launches. Private tabs share one
  non-persistent store per private session, dropped when the last private tab closes. Settings >
  Privacy has Clear Browsing Data (a range: last hour, 24 hours, today, last week, all time; history,
  cookies and site data, cache, download list) and Manage Website Data (per site, remove). The choices
  are the desktop's `data.clear_*` keys.

## Password manager (`axion-vault`, `crates/axion-ffi/src/passwords.rs` and `autofill.rs`)

The vault is the desktop's `vault.sqlite` format. It unlocks with Face ID, Touch ID or the device
passcode (a random 256-bit Keychain secret instead of a master password; user decision), so
there is no master password to set, change or confirm on Apple.

| Feature | Linux | Apple | Notes |
|---|---|---|---|
| Logins: list, search, add, edit, delete, reveal, copy | yes | yes | clipboard clears after `passwords.clear_clipboard_seconds` |
| Secure notes | yes | yes | list, add, edit, delete; text shown on demand, never searched |
| Payment cards | yes | yes | list shows the last four digits; number and security code only after the system asked the user again (`autofill.card_requires_unlock_each_time`) |
| Addresses | yes | yes | list, add, edit, delete |
| AutoFill of logins in pages | yes | yes | isolated `WKContentWorld`, top frame only; offered in a bar (above the keyboard on iOS, top of the page on the Mac) |
| Save Password? / Update Password? | yes | yes | only after the page showed the sign-in worked (the core's `submission::judge`); "Not Now" is remembered (`passwords.decline_memory_seconds`) |
| Two-step sign-ins (user name first) | yes | yes | `passwords.two_step_memory_seconds` |
| Related domains (google.com / youtube.com ...) | yes | yes | `passwords.related_domains` |
| Strong password suggestion in new-password fields | yes (generator) | yes | same generator and `passwords.generator_length` / `generator_symbols`; fills the new and the confirmation field |
| Password generator in the editor | yes | yes | |
| Password check: weak, reused, commonly used | yes | yes | local only; `passwords.weak_length` / `strong_length` |
| Breach lookup | no | no | the desktop has none either |
| Import: CSV (Chrome, Edge, Brave, Firefox, Bitwarden) | yes | yes | logins and Bitwarden notes |
| Import: Axion export | yes | yes | asks for the export's password |
| Export: encrypted Axion export | yes | yes | Apple has no master password, so the user picks a password for the file; the desktop restores it with "Add from an export" |
| Export: plain CSV | no | no | deliberately absent on both: it would write every secret in clear text |
| Per-site AutoFill off (`autofill.sites_off`) | addresses and cards only | no | |
| AutoFill of addresses and cards in pages | yes | **gap** | the core has it (`axion_vault::formfill`); the Apple page script for it is not wired yet. The `autofill.addresses`, `cards`, `allow_insecure`, `highlight_filled` and `offer_to_save` settings do nothing on Apple until then |
| Passkeys | yes | **gap** | the core stores them (`axion_vault::passkey`) but WebKit has its own passkey UI; `passkeys.*` settings do nothing on Apple |
| Field-anchored popup (under the focused field) | yes | **gap** | the page script reports no field rectangles, so the bar sits at the top of the page (Mac) or above the keyboard (iOS) |
| Sign-in request status (fetch / XHR) | yes | no | the page script's request wrappers only see the isolated world's own requests in WebKit; the login check uses the form disappearing and the navigation instead |
| Private tabs | same as normal | same as normal | the Apple apps do not treat private tabs specially for passwords yet |

### How it fits together

- `PageAutofill.swift` (`AutofillController`): one per profile. The page script and the
  `axionVault` message handler live in the isolated world `axion-autofill`
  (`WebKitPageHost`); a message is passed on only from the main frame, from the tab's own
  origin and on an http(s) page (`AutofillMessageGate`, tested).
- `crates/axion-ffi/src/autofill.rs` (`LoginAutofill`): the state machine ported from
  `axion-app/src/passwords.rs` (offers, two-step memory, decline memory, the login check, update
  versus save). Rust-tested; Swift only shows what it returns. A password never travels to the
  page except inside a fill script built after the user chose a login (and never to a login of
  another site).
- A locked vault shows a key button, not a Face ID prompt: nothing asks for the user until they
  tap it.

## Toolbar and its edit mode (macOS)

The Mac toolbar follows the desktop's `[toolbar]` layout (`crates/axion-config/src/toolbar.rs`):
`left` and `right` zones around the fixed Smart Search field, an entry being an item id or a list of
ids (one capsule), `flexible_space` / `fixed_space`, and `always_show_downloads`. The same
`config.toml` means the same toolbar on every platform. Swift side: `AxionKit/ToolbarLayout.swift`
(a port of the Rust model: reorder, remove, add, capsules, drop targets), `ToolbarItemInfo.swift`
(symbol, label, group, Mac support), `ToolbarRendering.swift` (what the toolbar draws, the drag
payload), `AxionSettings.toolbarLayout()` (the core's `toolbar_json` / `set_toolbar_json`),
`AxionUI/ToolbarModel.swift`, `ToolbarItemView.swift`, `ToolbarEditTray.swift`,
`AxionMac/BrowserWindow.swift`. The look stays native: glass groups per capsule, `ToolbarSpacer`
for spaces.

Edit mode: "Customize Toolbar…" in the View menu and in every toolbar button's context menu (the
desktop has no keymap action for it either). The real buttons wiggle (subtle rotation, still with
Reduce Motion) and show red minus badges; a glass tray under the toolbar shows the whole layout as a
row (left zone, the field, right zone) whose items drag to reorder (also across the field, into and
out of capsules), with a context menu (Move Left/Right, Group with Neighbor, Hide Button), and the
palette of every item not on the toolbar, grouped as on the desktop (click: added at the end of the
right zone; drag: dropped where wanted; dropping a toolbar item on the palette removes it).
"Reset to Default" and "Done" (or Esc). Every change is saved at once.

| Item | Mac |
|---|---|
| sidebar, back, forward, home, reload, new_tab, share, copy_link, add_bookmark, bookmarks, history, reading_list, playlist, passwords, settings, fullscreen, mute, page_menu, flexible_space, fixed_space | yes |
| shields | yes (the Shields panel as a popover) |
| downloads | yes (progress ring; only while there are downloads, or `always_show_downloads`) |
| tab_groups | yes: a capsule with the shown group's glyph (in its colour) and name, a menu to switch, make, ungroup and close groups |
| private_window | opens a private tab in this window |
| reader, zoom_in, zoom_out, print, find, screenshot, devtools, new_window | yes, see "Page tools and windows" below |
| tab_overview | yes: toggles the Mac tab overview (Tabs menu item, keymap action `tab_overview`, Safari's Shift-Command-Backslash) |
| translate | yes: a click translates the page or shows the original (disabled on the start page and on a page already in the target language); see "Page translation" below |
| extensions, responsive_mode | gaps (work packages below): they stay in the file (shared with the desktop), are not drawn on the Mac, are dimmed in the tray and not offered by the palette |

Not done: dragging inside the real toolbar (the tray's row is the drag surface; NSToolbar items
do not take drops), the desktop's breathing outlines, the start page and sidebar share of "edit
mode" (the start page and the sidebar have their own edit modes, see below), and the iOS/iPadOS toolbars (they use their own layouts).

## Page tools and windows (macOS)

Swift: `AxionUI/PageTools.swift` (pure rules: `ZoomSteps`, `FindProgress`, `ScreenshotNaming`,
`ReaderPageState`, `TabGroupsCapsule`, the `PageToolsHost` protocol), `PageToolsModel.swift` (one per
window, `BrowserModel.tools`), `WebKitPageHost+Tools.swift` (the WebKit side), `PageToolsViews.swift`
(Find bar, notice, menu items), `ReaderController.swift`, `AxionMac/MacWindows.swift`.

| Feature | Mac |
|---|---|
| Zoom In / Out / Actual Size (toolbar, View menu, `zoom_in` / `zoom_out` / `zoom_reset`) | steps through Chromium's presets (25 to 500 %); with `zoom.remember_per_site` the level is the site's (the per-site table, same as Website Settings), else the tab's alone; a notice shows the level |
| Find on Page (`find`, `find_next`, `find_previous`) | WebKit's `find` (select and scroll, wraps), match count from a script over `innerText` (so "3 of 12" is approximate: text WebKit hides from `innerText` is not counted), Match Case, Escape closes |
| Print (`print`) | `printOperation` (macOS), `UIPrintInteractionController` (iOS code path, no item there) |
| Screenshot (`screenshot`) | the visible part as PNG, "Screenshot of Entire Page" as a one-page PDF (`createPDF`), both saved to Downloads with a Show in Finder link |
| Reader (`toggle_reader`, `reader.*`) | the desktop's own `reader.js` through the core (`Settings.reader_*_script`), injected into every top-level document in an isolated content world; its console hook is replaced by a message handler. Menu on the toolbar item: font, theme, text size, column width, line spacing (limits from `reader.min_*` / `max_*` / `*_step`), saved at once to `reader.*`. `reader.remember_per_site` is not used (one look for every site) |
| Web Inspector (`devtools`, `devtools.enabled`) | toggles `isInspectable`; WebKit has no API to open the inspector inside the app, so it opens from Safari's Develop menu (a notice says so) |
| New Window (`new_window`, File menu, toolbar) | a `WindowGroup` scene: each window has its own `BrowserModel` (tabs, groups, tools) over the shared profile, settings, vault, Shields and downloads; the session saves every window; menu commands act on the focused window (`@FocusedValue`). Not restored by the system's window restoration; the saved session still comes back in the first window |

Not covered: Responsive Design Mode and "console" / "view source" shortcuts (`devtools_console`,
`view_source`, `toggle_responsive_mode`).

## Start page and sidebar edit modes (macOS)

The start page's "Edit Tiles" button makes the Favourites and Bookmarks tiles wiggle with red minus
badges, as the toolbar edit mode does. Favourites tiles are removed (hidden for good until "Restore
Removed Sites") and reordered by dragging; a reorder pins the row in its new order. This is the
desktop's own `top_sites` table (`pin_top_site`, `hide_top_site`, ... through the FFI), so both
browsers show the same Favourites. A removed Bookmarks tile deletes the bookmark. `StartPageStore`,
`TopSites.applying` / `moving`.

The sidebar's edit mode ("Customize Sidebar..." in the View menu and the Quick Access header's menu)
reorders (drag, or Move Up / Down) and hides the Quick Access rows, with a plus to bring hidden rows
back, Reset and Done. The layout is the new key `sidebar.quick_access` (`AxionKit/SidebarLayout.swift`,
`AxionUI/SidebarModel.swift`); the desktop's sidebar ignores it. The tab sets (Tabs, Private, Tab
Groups) are not configurable. iOS and iPadOS have no edit modes (user decision) but read the key.

## Keyboard shortcut recorder (macOS)

Settings > Keyboard: click a shortcut, press the keys. The rules are the core's (`capture` and
`check_binding` of `axion-config` through `capture_shortcut`): Escape cancels, Delete clears, a key that
types needs a modifier, reserved chords are refused. A chord another action has moves to the new one
(a notice says from which action). `[keymap]` is written at once (a Mac default is not written);
Reset puts the default back. `ShortcutRecorder.swift`, `SettingsModel.recordKey`.

## Remaining gaps (work packages)

Everything the Linux and Windows browser has that the Mac app does not yet, with what it needs:

1. **Translate**: done with Apple's Translation framework, see "Page translation" below.
2. **Extensions** (`extensions`): WebKit takes Safari Web Extensions (`WKWebExtension`, macOS 15.4+),
   not Chrome `.crx`. Package: load Safari-format extensions from a folder with `WKWebExtensionController`,
   the extensions toolbar item and popup. Chrome extensions need conversion and are out of scope.
3. **Own media player and Picture in Picture**: the page's `<video>` uses WebKit's player (element
   fullscreen, system PiP button). Done for the Playlist: media files and streams play in the
   system's player (`AVPlayerViewController` / `AVPlayerView`, PiP, AirPlay, background audio, Now
   Playing and remote commands), pages play in a tab with queue advance (README "Playlist
   playback"); thumbnails of added items, sort and continue-watching follow the desktop; repeat /
   shuffle are per window and not saved on the desktop either. Not done: the `media.*` keys (skip,
   speed, captions), the video-frame fallback for a thumbnail. Playlist downloads are done (README
   "Playlist downloads").
4. **Sync** (`axion-sync`): done on the Mac (`crates/axion-ffi/src/sync.rs` `SyncEngine`,
   `AxionKit/AxionSync.swift`, `AxionUI/SyncController.swift`, `SyncViews.swift`). Settings > Account >
   Sync: choose a folder (any folder, also iCloud Drive, Syncthing, a USB drive; the same folder can be
   shared with the Linux and Windows browser), the passphrase (memory only, asked again at each launch,
   twice on a new device), Sync Now, Stop Syncing and the status line ("Last synced 3 minutes ago",
   "Wrong passphrase", "Folder not available"); the rows under it are `sync.bookmarks`, `sync.history`,
   `sync.settings`. A round runs every `sync.interval_seconds` while the app is open (checked every 5 s),
   off the main thread; bookmarks, history and site settings go into the profile database, settings,
   search engines and the toolbar layout into `config.toml` (Settings reads the file again, the library
   lists reload). Differences: passwords are not synced (the core does not read the vault either; the
   `sync.include_passwords` key does nothing); no sync while the app is not running (no background
   task); a folder is used by its path (the Mac app is not sandboxed), no security-scoped bookmark;
   iOS and iPadOS have no Sync pane (the three rows are hidden there, `NOT_ON_MOBILE`).
5. **Import from other browsers**: done on the Mac (`crates/axion-ffi/src/import.rs`,
   `axion-import` with a new Safari reader, `AxionKit/BrowserImport.swift`,
   `AxionUI/BrowserImporter.swift`, `BrowserImportViews.swift`). File > "Import from Another Browser..."
   and Settings > General > Import open one sheet: the installed browsers found under
   `~/Library/Application Support` (Chrome, Chrome Beta, Chromium, Brave, Edge, Vivaldi, Opera, Firefox,
   LibreWolf, Zen, Waterfox, Floorp, every profile) and Safari, with checkboxes, Bookmarks and History
   toggles, a progress bar ("2 of 3"), and a result summary. Bookmarks already there (by address) are
   kept; Safari's Reading List comes with its bookmarks. Safari's `~/Library/Safari` (Bookmarks.plist,
   History.db) is behind Full Disk Access: the sheet shows the lock, a button that opens Privacy &
   Security and "Check Again". Differences: passwords are not read from the other browsers (the
   desktop does not either: use the CSV import in Passwords); site icons are not imported (the Apple
   icon cache is the app's own); the `import.*` limits of `config.toml` apply (icon keys unused);
   iOS and iPadOS have no import (other apps' data is not readable there).
6. **Accounts**: the desktop's one-process-per-account with relaunch to switch; the Mac app opens the
   account given by `--account` or the last one. Package: the account list and "Switch Account"
   (relaunch) in the menu and Settings, add and remove accounts.
7. **Tab Overview**: done on the Mac (`AxionMac/MacTabOverview.swift`, `BrowserModel.showsTabOverview`):
   a full-window grid of the shown set (landscape cards from `TabOverviewLayout`, thumbnails from
   `takeSnapshot`, the live start page, close button on hover, pin for pinned tabs, the tab menu on
   right click), the Tabs | Private switch, tab groups and New Tab Group in the "..." menu, search,
   New Tab, Done (Escape), toolbar item `tab_overview`, Tabs menu item with the keymap chord.
   Differences: the page does not zoom into its card (the cards fade and grow in); thumbnails
   (`capturesThumbnails`) are only made once the overview was opened for the first time in a window, so
   the first opening shows blank cards (the page's colour) for tabs not pictured yet; there is no
   keymap action `search_tabs` wiring yet.
8. **Responsive Design Mode** and the **task manager**: no WebKit API; Safari's own tools cover them.
9. **Per-site Reader look** (`reader.remember_per_site`).

## Page translation (Mac, iPadOS, iOS)

Free and on this device, with the system's Translation framework (`import Translation`; the
language data is the system's, it asks the person to download it). The desktop's own engine
(Bergamot WASM models, the LibreTranslate endpoint) is not used on Apple; its page script is.

| Desktop | Apple |
|---|---|
| `page.js` (finds visible text in batches, puts translations back, restores the original, translates later changes) | the same script, from the core (`axion-translate` without its `net` feature, `crates/axion-ffi/src/translate.rs`), in its own content world |
| Bergamot models, consent to download | the system's `LanguageAvailability`, `prepareTranslation()` and its download sheet |
| the Translate popover offer | a glass bar over the page (`PageTranslationBar`): "Translate this page?" with Translate, Not Now, "Always translate on this site", "Never for this site"; while working "Translating..." and Show Original; a failure with Try Again |
| `translation.offer`, `target_language`, `never_sites`, `known_languages`, `translate_changes`, batch sizes, `scope`, `viewport_margin`, `first_pieces`, `inflight_batches`, `detect_min_chars` | read from `config.toml`; Settings > General has `offer`, `target_language` (the languages the system translates into; empty: the interface language), and the two language lists below |
| Apple-only keys `translation.always_languages` (list of codes), `translation.bar_hide_seconds` (default 4, 0: the bar stays) | General rows: "Always translate these languages" (a text list with remove), "Hide the translated bar after". A page whose language is listed translates by itself once its language data is on the device (else the bar asks); `known_languages` ("Never translate these languages", the desktop's never-offer list) beats it, as does `never_sites`; a site's `translate_auto` pair wins over both. The "translated" bar fades out after `bar_hide_seconds`; the offer bar stays until answered |
| site key `translate_auto` (`de>en`) | same key; "Reset for this site" clears it; an auto site translates by itself only when the language data is on the device, else the bar asks |
| Translate button, page menu, address menu | Mac: toolbar item `translate` (click translates or shows the original; its menu: Translate Page / Show Original, Always / Never translate <Language>, Always translate on this site, Never for this site, Translate Into submenu; the bar's ... menu has the language and site items too), View > Translate Page / Show Original (keymap action `translate_page`), Page Menu; iPhone: More sheet; iPad: More menu; both: the address field's long-press menu |

Not on Apple: `translation.backend`, `endpoint_url`, `endpoint_api_key`, `models_*`, `engine_*`,
`prewarm` (they stay in the file, no row). Pages in a language the system does not translate get no
offer; the Translate item shows "This language isn't available.". "Never for this site" writes `never_sites`
(no editor yet, file only); "Always / Never translate <Language>" write `always_languages` and `known_languages`
(Settings > General edits both lists; a language is on one list at most).
Files: `AxionKit/PageTranslation.swift` (offer rule, messages, batches), `TranslationTabState.swift`,
`AxionUI/PageTranslationController.swift` (session, queue, offer), `PageTranslationViews.swift`,
`WebKitPageHost+Translation.swift`.
