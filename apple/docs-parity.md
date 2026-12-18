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
| `shields.block_popups` | pages cannot open windows at all in the stand-in host (no `createWebViewWith`); the core call `allowPopup` is ready for when that is added |
| `shields.page_list_max` | works (hosts kept per page); `popover_list_rows` not used (the panel shows three) |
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
| `downloads.directory` | Mac: the folder (empty: Downloads). iOS and iPadOS: ignored, files go to `Documents/Downloads` (visible in the Files app) |
| `downloads.ask_where_to_save` | Mac: a save panel for each file. iOS and iPadOS: ignored. Note: the shared default is on, so the Mac asks every time until it is switched off |
| `downloads.save_without_dialog` | desktop only (hidden) |
| `downloads.open_safe_files` | Mac: images, PDFs, text, audio and video open when done. Not on iOS |
| `downloads.remove_list_items`, `downloads.list_limit` | applied when the list is read at launch ("on quit" = at the next start) |
| `downloads.notify_when_finished` | new key (default on): local notification when a download finishes or fails |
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
  (the stand-in host opens no windows).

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
