# Apple apps: parity with the desktop browser

What the SwiftUI apps (macOS, iOS, iPadOS; WKWebView) do compared with the Linux/Windows browser.
This file lists differences that come from the platform, not unfinished work.

## Shields

Core: `crates/axion-shields` (`webkit` module) and `crates/axion-ffi` (`ShieldsEngine`). Swift:
`AxionKit/AxionShields.swift` (wrapper), `AxionUI/ShieldsController.swift` (lists, compile, hosts),
`ShieldsScripts.swift`, `ShieldsLogic.swift`, `ShieldsPanel.swift`, `WebKitPageHost.swift`.

How it works: the app downloads the filter lists (`shields.lists`, `shields.update_interval_hours`)
with URLSession into `<profile>/shields/lists/` (the desktop's cache layout). The core converts them
with adblock-rust's content blocking converter into WebKit rule lists (`net`: third-party network
rules, `net-first-party`: their first-party counterparts, `cosmetic`: `css-display-none`, `cookies`:
`block-cookies` with the sign-in hosts excepted), at most 150 000 rules per list, named by a hash of
their content. `WKContentRuleListStore` compiles them off the main thread; a list already compiled
under its name is not compiled again. A tab has the lists of its site's level: Off none, Standard
`net` + `cosmetic` + `cookies`, Aggressive also `net-first-party`. Moving to a site with another level
swaps the lists in the navigation policy; changing the level in the panel swaps them and reloads.

| Shields key | Apple |
|---|---|
| `shields.default_level`, per-site level (profile, same table as the desktop) | works (lists per tab) |
| `shields.lists`, `shields.update_interval_hours` | works (URLSession download; reconverted when the texts change) |
| `shields.hide_ad_elements` | works as static `css-display-none` rules |
| `shields.block_third_party_cookies`, `shields.sign_in_hosts` | works as a `block-cookies` list with exceptions (WebKit's own tracking prevention applies as well) |
| `shields.strip_tracking_parameters` | works: top-level navigations are cancelled and reloaded without the parameters (`utm_` on Aggressive) |
| `shields.block_redirects` | partly: see below |
| `shields.block_popups` | pages cannot open windows at all in the stand-in host (no `createWebViewWith`); the core call `allowPopup` is ready for when that is added |
| `shields.resources_url` | not used (no scriptlets or redirect resources) |
| `shields.page_list_max` | works (hosts kept per page); `popover_list_rows` not used (the panel shows three) |
| `home.show_stats` | works: the privacy card shows when Shields exists |

### Blocked on Linux, not (or less) on Apple

WebKit applies content blockers itself and from static rules, with no per-request code:

- **Scriptlets and `$redirect` stand-ins** (uBlock Origin's anti-adblock and "neutered script" resources)
  are not applied. Pages that need a stand-in may break or show an adblock warning.
- **`$removeparam`, `$csp`, `$important`, `$badfilter` ordering, `$domain` with entity patterns, `$denyallow`,
  regex rules WebKit rejects**: whatever adblock-rust's converter cannot express is dropped. Standard's
  "first party stays alone unless the rule says `$important`" cannot be expressed, so `$important` rules
  are third-party only on Standard.
- **Cosmetic filters** are static: generic and domain-specific hiding (`css-display-none`), no procedural
  filters (`:has-text()`, `:upward()`), no style injection, no per-frame script.
- **Redirect blocking** is decided in `decidePolicyFor` for top-level navigations only. WebKit does not
  say whether a script navigation followed a click nor whether it was a server redirect, so only link
  and form activations count as a click: on Aggressive a script-driven cross-site navigation after a
  click can be refused. Frame-initiator redirects are not checked.
- A rule list WebKit refuses to compile (too big, an unsupported pattern) is skipped and the others
  stay: Shields then blocks less, silently. The list files are in `<profile>/shields/webkit/`.

### The blocked counter (honest accuracy)

WebKit gives no callback for content blocker blocks (and the private `_WKContentRuleListAction` is not
used). Counting works from the page's side: a script in an isolated content world reports `error`
events of `img`, `script`, `link`, `video`/`audio`/`source`, `embed`/`object` elements, the `src` of
iframes after load, and (through a small page-world helper that wraps `fetch`, `XMLHttpRequest`,
`sendBeacon` and `WebSocket`) their network failures. The core's own matcher (`ShieldsEngine.classifyBlocked`, the
same lists and level) keeps the failed requests Shields would block; each address counts once per page.

This is a **lower bound**: not seen are CSS `url()` images and fonts, `<link rel=preload>`, prefetches,
requests of elements that never enter the document without an error event (`new Image()` that is
never attached), and anything that fails without telling the page. An iframe is counted when the lists
would block it even if WebKit loaded it anyway (a rule WebKit did not take). A failed request that
Shields would have blocked but that failed for another reason (offline) is counted too; the page-world
helper makes pages that inspect `fetch.toString()` see a wrapped function.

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
