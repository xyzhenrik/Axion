# Chromium / Chrome parity: research and gap analysis

Goal (user): Axion should eventually offer essentially every feature Chrome/Chromium has.
This file is the gap analysis and the split into parallel work packages. It is a plan, not a spec:
each package gets its own design pass (and a config key for every behaviour, see CLAUDE.md).

Basis: Chrome's settings pages (`chrome://settings/*`), its `chrome://` internal pages, its
toolbar/menu features, and Chromium's web-platform permission/chooser surface, compared with the
state of this repository (docs/settings.md, docs/features/*, `crates/*` audit, 2026-11). The audit
was a code and docs read, not a run: rows marked "verify" must be confirmed on a throwaway profile
before work starts. Status words: **done**, **partial**, **missing**, **n/a** (reason given).
Effort: S (days), M (about a week), L (multi-week). Priority: P1 daily-driver blocker or
security-relevant, P2 expected by Chrome users, P3 nice to have.

Caveat on engine support: Axion runs CEF off-screen with the Alloy-style runtime (plan.md section 9,
extensions note). Everything Chrome draws as *native browser UI* (bubbles, choosers, dialogs, WebUI
needing a Views host) does **not** appear by itself: Axion must implement the matching CEF handler
and draw its own UI. Pure renderer/content features (Web APIs, devtools) come for free.

## 1. Feature table

### 1.1 Appearance / UI

| Feature | Axion | Engine support needed | Effort | Prio |
|---|---|---|---|---|
| Theme light/dark/auto, accent colour | done | `set_color_scheme` | - | - |
| Custom themes / Web Store themes | partial (accent, start-page backgrounds) | none | S | P3 |
| Home button, bookmarks bar | done | - | - | - |
| Vertical tabs, side panel position | missing (sidebar left only) | none | M | P3 |
| Default zoom, per-site zoom, text size | done (`zoom.*`, `appearance.text_scale`) | `set_zoom_level` | - | - |
| Web content fonts (family, size, minimum size, encoding) | missing | `CefBrowserSettings` fonts, prefs `webkit.webprefs.*` | S | P2 |
| Force dark mode for web content | missing | Blink force-dark feature switch | S | P3 |
| Tab hover cards | missing | none (snapshots exist) | S | P3 |
| Tab search, tab groups, pin, mute site, duplicate, reopen closed | done | - | - | - |
| Split view | missing | second OSR view in layout | L | P3 |
| Name window, move tab to window, multiple windows | partial (single-instance, tab drag-out) | none | M | P2 |

### 1.2 Autofill and passwords

| Feature | Axion | Engine support | Effort | Prio |
|---|---|---|---|---|
| Password manager: save/fill/generate/import/export CSV | done (axion-vault) | page script | - | - |
| Password checkup (reuse/weak local; breach check via k-anonymity) | missing | none | M | P2 |
| Passkeys / WebAuthn (platform + security keys) | missing | no authenticator UI in CEF Alloy; spike | L | P1 |
| Payment cards autofill into forms | partial (stored in vault; form fill verify) | page script for `autocomplete=cc-*` | M | P2 |
| Address autofill into forms | partial (stored; form fill verify) | page script | M | P2 |
| Autofill popup under fields (form history, `<datalist>`) | missing | own popup (handler) | M | P2 |
| Credential Management API bridge | partial (renderer only) | bridge to vault | M | P2 |
| Payment Request API | missing | handler | L | P3 |

### 1.3 Privacy and security

| Feature | Axion | Engine support | Effort | Prio |
|---|---|---|---|---|
| Clear browsing data (range, history, cookies, cache, downloads) | done | `clear_data` | - | - |
| Clear: passwords, autofill, site settings; clear history/cache on exit | partial (cookies on exit only) | own | S | P2 |
| Third-party cookie controls | done (Shields) | content settings | - | - |
| Do Not Track / Global Privacy Control | missing | request header via request policy | S | P2 |
| Privacy Sandbox / Topics | n/a (confirm it is off) | switch | S | P3 |
| Safe Browsing | missing | needs Google API key or own list + interstitial | L | P1 |
| HTTPS-first / HTTPS-only | missing | prefs / HttpsUpgrades feature + interstitial | M | P1 |
| Secure DNS (DoH) setting | partial (forced off under proxy) | prefs `dns_over_https.*` | S | P2 |
| Certificate errors (interstitial, proceed, details) | missing (verify) | `CefRequestHandler::on_certificate_error` | M | P1 |
| Client certificates, certificate viewer | missing | `on_select_client_certificate`, SSL info | M | P2 |
| Page info popover (lock, connection, cert, permissions, cookies) | missing | `CefSSLStatus`, content settings | M | P1 |
| Mixed content / insecure form warning | missing | handler | M | P2 |
| HTTP auth dialog (401) | partial (proxy logins only) | `get_auth_credentials` | S | P1 |
| JS dialogs (alert/confirm/prompt) and beforeunload | missing (verify) | `CefJSDialogHandler` | M | P1 |
| File chooser (`<input type=file>`) | partial (verify) | `CefDialogHandler::on_file_dialog` | M | P1 |
| `<select>`, date and colour pickers | partial (verify) | popup handling | M | P2 |
| Per-site permissions: mic, camera, screen, notifications, location, clipboard, MIDI, sensors, fonts, window mgmt, idle | done | `set_site_permission` | - | - |
| Site settings: JavaScript, images, popups, ads, sound, autoplay, automatic downloads, insecure content, cookies per site | missing UI | `CefRequestContext::SetContentSetting` | M | P1 |
| Site settings: USB, serial, HID, Bluetooth, file system access, protocol handlers, payment handlers, zoom list | missing | content settings + choosers | M | P2 |
| Notifications delivery to desktop | partial (permission yes; delivery verify) | own bridge (portal/libnotify) | M | P1 |
| Geolocation provider | partial | GeoClue / provider key | S | P2 |
| Screen capture picker | done | `set_screen_picker` | - | - |
| Private browsing | done (locked private tabs) | - | - | - |
| Guest mode | missing | none | S | P3 |
| Reset settings | missing | own | S | P2 |

### 1.4 Search, startup, languages, downloads, system

| Feature | Axion | Engine support | Effort | Prio |
|---|---|---|---|---|
| Search engine manager (custom, keywords, `@` shortcuts) | partial (5 fixed engines) | none | M | P1 |
| Default browser | done | - | - | - |
| On startup (new tab / continue / specific pages) | partial | none | S | P1 |
| Languages: Accept-Language list | partial (UI language + translate only) | prefs `intl.accept_languages` | S | P2 |
| Spellcheck (languages, custom words, suggestions) | missing | spellcheck prefs, Hunspell dictionaries, `spell_check_suggestions` in context menu | M | P1 |
| Downloads: location, ask, open safe, list | done; pause/resume, dangerous-file warning partial | `CefDownloadItemCallback` | M | P2 |
| External protocols (`mailto:`, `magnet:`), `registerProtocolHandler`, "Open in app?" | missing | `on_protocol_execution`, own store | M | P1 |
| Performance: Memory Saver (own freeze/discard, stronger), exceptions UI | partial | none | S | P2 |
| Energy Saver / battery mode | missing | UPower + frame-rate cap | S | P3 |
| Hardware acceleration, proxy/VPN | done (own, beyond Chrome) | - | - | - |

### 1.5 Accessibility

| Feature | Axion | Engine support | Effort | Prio |
|---|---|---|---|---|
| Screen reader (AT-SPI) for pages and Axion's own UI | missing | `SetAccessibilityState`, `CefAccessibilityHandler`, `atspi` | L | P1 |
| Caret browsing (F7) | missing | pref `accessibility.browsing_caret` | S | P3 |
| Live Caption | n/a (Google model); caption style prefs missing | prefs | S | P3 |
| prefers-reduced-motion / contrast / forced colors for pages | partial (verify) | Chromium switches | S | P2 |
| Keyboard-only operation of the chrome | partial | none | M | P2 |
| Minimum font size, text-only zoom | partial | see 1.1 | S | P2 |

### 1.6 Page tools

| Feature | Axion | Engine support | Effort | Prio |
|---|---|---|---|---|
| Find in page | done | `find` | - | - |
| Print preview / Save as PDF | done (own dialog); real printers missing | `CefPrintHandler` + CUPS | M | P2 |
| PDF viewer (annotate, forms, save) | partial (verify) | pdf plugin | S | P2 |
| Save page as (HTML), MHTML | partial | `Page.captureSnapshot` | S | P3 |
| View source, devtools, inspect | done | - | - | - |
| Reader mode, reading list, translate | done | - | - | - |
| QR code for page | missing | own encoder crate | S | P2 |
| Share (system share, email) | partial | portal / `xdg-email` | S | P3 |
| Cast / Media Router | missing | not in CEF; own Cast protocol | L | P3 |
| Search by image (Lens-style, engine neutral) | missing | none | S | P3 |
| Install as app / PWA, create shortcut | missing | manifest + own app window | L | P2 |
| Side panel (companion) | partial (sidebar) | none | M | P3 |
| Task manager (Shift+Esc) | partial (per-tab memory) | `/proc`, renderer pids | M | P2 |
| EyeDropper API | missing | portal | S | P3 |
| Request desktop site / UA override | missing | `Emulation.setUserAgentOverride` | S | P2 |
| Fullscreen, pointer lock, keyboard lock | done | - | - | - |
| Picture in Picture (video); Document PiP | video done; document missing | own window | M | P3 |
| Media keys, Now Playing | done (MPRIS) | - | - | - |
| Web Share / Share Target | missing | handler | M | P3 |
| File System Access API | missing | handler + chooser | M | P2 |
| WebUSB / WebSerial / WebHID / Web Bluetooth choosers | missing | spike; Alloy may expose nothing | L | P2 |
| Drag and drop | done | - | - | - |
| Context menu parity (search selection, new window, spelling) | partial | `CefContextMenuHandler` | S | P2 |
| Text fragment links (`#:~:text=`), copy link to highlight | missing | Chromium feature | S | P3 |

### 1.7 Bookmarks, history, sync, profiles

| Feature | Axion | Engine support | Effort | Prio |
|---|---|---|---|---|
| Bookmarks, bar, import/export | done | - | - | - |
| Bookmark manager page | missing (sidebar only) | none | M | P2 |
| History page | done; other devices needs sync | - | - | - |
| Sync across devices | missing | own E2E sync (plan.md section 5) | L | P2 |
| Multiple profiles | done (accounts) | - | - | - |
| Import from other browsers | done | - | - | - |
| Session restore, recently closed | done | - | - | - |

### 1.8 Extensions, internal pages and developer

| Feature | Axion | Engine support | Effort | Prio |
|---|---|---|---|---|
| Chrome extensions (MV3), popups, Web Store, updates | done | - | - | - |
| Extensions page (details, permissions, site access, errors, pack) | partial (popover) | `CefExtensionHandler` | M | P2 |
| Extension shortcuts, side panel, omnibox, badge | partial (verify) | handler | M | P2 |
| DevTools | done (Chromium's own window) | - | - | - |
| `chrome://flags` | missing | map to enable/disable-features switches | M | P2 |
| `chrome://` pages (version, gpu, components, net-internals, webrtc-internals, media-internals, inspect, ...) | missing mapping | allow-list in `scheme.rs`, test each | M | P3 |
| Command-line passthrough | partial (`AXION_CHROMIUM_SWITCHES`) | - | S | P3 |
| Component updater (Widevine DRM) | missing | `CefRegisterWidevineCdm` | M | P1 |
| Enterprise policy | n/a | - | - | - |

### 1.9 Keyboard actions Chrome has that the keymap lacks

`new_window`, `new_private_tab`, `reopen_window`, `focus_toolbar`, `search_selection` (Ctrl+E),
`open_file` (Ctrl+O), `save_page`, `caret_browsing` (F7), `task_manager` (Shift+Esc), `bookmark_all_tabs`,
`home`, `duplicate_tab`, `mute_tab`, `move_tab_left/right`, `close_other_tabs`, `toggle_bookmarks_bar`
(Ctrl+Shift+B), `clear_data` (Ctrl+Shift+Del), `downloads` (Ctrl+J), `copy_url`, `cast`.
Effort S, P2. Axion's tab chords stay Alt-based (keyboard-shortcuts.md).

## 2. Not feasible or deliberately excluded

- Google-account services: Chrome Sync, Google Pay, Lens, Safe Browsing Enhanced, Google breach
  check, Live Caption and Select-to-speak models, Chrome Web Store sign-in. Axion offers local or own
  replacements where sensible.
- Enterprise policy, Chrome OS/Android-only settings, Flash, Chrome Apps.
- Privacy Sandbox surfaces stay off.

## 3. Work packages (disjoint files, for parallel agents)

Rules for every package: keybinds via the keymap, every behaviour a config key with a default (a new
section in its own file under `crates/axion-config/src/`, registered with one added line in
`schema.rs`; the main session merges those), UI strings through `tr("...")`, glass rules from
CLAUDE.md, a page under `docs/features/` and rows in `docs/settings.md`. No package edits another
package's files; shared registration points (`schema.rs`, `main.rs`, the CEF `client.rs` handler
list) get a single added line each and are resolved by the main session.

### WP1: Page dialogs and connection security
Scope (P1): JS dialogs and beforeunload, HTTP auth prompt, certificate error interstitial, client
certificates, `<input type=file>` and save dialogs via the portal, select/date/colour popups if OSR
lacks them, mixed content warning, **page info popover** (lock: connection, certificate viewer,
permission summary, cookies), HTTPS-first/HTTPS-only with interstitial, Safe Browsing decision
(spike: own phishing/malware list through Shields' list engine plus interstitial), DNT/`Sec-GPC`.
Files: new `crates/axion-engine/src/cef/dialogs.rs`, `cef/request.rs`, `crates/axion-engine/src/dialogs.rs`,
app `dialogs.rs`, `page_info.rs`, `interstitial.rs`, `crates/axion-config/src/security.rs`.
Brief: implement `CefJSDialogHandler`, `CefDialogHandler`, `CefRequestHandler::{get_auth_credentials,
on_certificate_error, on_select_client_certificate}`; expose as `EngineEvent` variants with answer
methods on `Engine`; draw glass sheets over the page. First verify what the current build does for
each (it may silently cancel). Verify with `--capture` and a throwaway self-signed `openssl` server.

### WP2: Web device choosers, passkeys, external handlers
Scope: WebAuthn/passkeys (spike first; USB security keys plus a vault-backed software passkey store,
P1), WebUSB/Serial/HID/Bluetooth chooser (P2, spike whether Alloy exposes the delegates), File System
Access prompts, `registerProtocolHandler` plus `mailto:`/`magnet:`/unknown scheme "Open in app?"
prompt via `xdg-open` (P1), Web Share (+Target), EyeDropper, Cast spike (document only).
Files: new `crates/axion-engine/src/cef/choosers.rs`, `cef/protocol.rs`, `crates/axion-engine/src/chooser.rs`,
app `choosers.rs`, `protocol_handlers.rs`, `passkeys.rs`, `crates/axion-vault/src/passkeys.rs`,
`crates/axion-config/src/devices.rs`.
Brief: one short spike report per API (does CEF fire a delegate, which switch), then implement what is
reachable; unreachable ones show "not supported" in Settings and docs. Never claim a passkey flow works
without testing it on a throwaway profile.

### WP3: Site settings, content settings, browser preferences UI
Scope: full Site settings (per-site and default: JavaScript, images, popups/redirects, ads, sound/autoplay,
automatic downloads, insecure content, cookies, protocol handlers list, zoom levels) with a per-site
details page and "reset for this site"; languages and **spellcheck** (Accept-Language, dictionaries,
custom words, suggestions in the context menu); fonts; on-startup chooser; **search engine manager**;
performance (Memory/Energy Saver exceptions, battery mode); Secure DNS; reset settings; force dark;
caret browsing; caption style; reduced-motion/contrast media queries; clear-data additions.
Files: new `crates/axion-app/src/settings/{site_settings,languages,fonts,startup,search_engines,performance,accessibility}.rs`
(existing `settings.rs`, `settings/search.rs` get one registration line), new
`crates/axion-engine/src/cef/prefs.rs`, `crates/axion-config/src/preferences.rs`.
Brief: add `Engine::set_content_setting(origin, kind, value)` and `set_preference(name, value)`; every
control live-applies from config. Expose `open_site_settings(origin)` in `site_settings.rs` for WP1's
page info popover (agree the stub first).

### WP4: Internal pages, task manager, flags, extensions manager
Scope: `chrome://` to `axion://` mapping (settings, history, bookmarks, downloads, extensions, flags,
about, version, gpu...) plus an allow-list of Chromium diagnostic pages that work without a Views host
(gpu, net-export, webrtc-internals, media-internals, inspect, histograms; test each); **task manager**
(Shift+Esc: per-tab/process CPU, PSS memory, network, End process; uses the `axion-tabs` PSS monitor);
**bookmark manager** page; **flags page** (curated list mapped to enable/disable-features, raw switches
field, relaunch); **extensions manager** page (permissions, site access, errors, load unpacked, pack,
shortcuts); shortcuts page; about/version; **components + Widevine** (`CefRegisterWidevineCdm`, P1 for DRM).
Files: new `crates/axion-app/src/internal/{mod,task_manager,bookmark_manager,flags,extensions_page,about,chrome_urls}.rs`,
`crates/axion-engine/src/cef/scheme.rs` (only this package edits it), `crates/axion-engine/src/components.rs`,
`crates/axion-config/src/flags.rs`.
Brief: native Axion pages or `axion://` HTML using the existing internal-pages mechanism; verify which
`chrome://` pages Alloy-OSR really serves before promising them.

### WP5: Page tools, context menus, sharing, app mode
Scope: QR code, share (portal/email), engine-neutral search by image, context-menu parity (search
selection, open in new window, copy link text, spelling rows from WP3 via a shared enum), request
desktop site / UA override with per-site presets, **PWA install** (manifest, own app window, desktop
entry), create shortcut, split view, vertical tabs option, tab hover cards, side panel position,
Document PiP, MHTML save, real printing (`CefPrintHandler`/CUPS), PDF viewer verification, name
window/move tab to window, guest mode, text-fragment links, all keymap actions of section 1.9.
Files: new `crates/axion-app/src/{qr_code,share,pwa,split_view,hover_card,guest}.rs`, existing
`page_menu.rs`, `context_menu.rs`, `menu.rs`, new `crates/axion-engine/src/cef/print.rs`, `cef/useragent.rs`,
`crates/axion-config/src/pagetools.rs` and `crates/axion-config/src/keymap.rs` (only this package edits
keymap defaults).
Brief: each tool an independent module with its own config section and docs row; reuse popover/sheet
widgets; PWA and split view are the two L items, ship S/M ones first.

### WP6: Autofill, password checkup, sync, accessibility
Scope: autofill into forms (addresses, cards, CVC prompt, form history, `<datalist>`, popup under
fields), password checkup (local reuse/weak; opt-in breach range check), Credential Management API
bridge, **encrypted sync** (user-hosted WebDAV/folder transport, key from the vault KDF; bookmarks,
history, tabs, settings, passwords; "other devices" lists), **accessibility** (AT-SPI bridge for page
and Axion chrome, focus order, Orca testing, high contrast; own milestone with a written spike first).
Files: `crates/axion-vault/src/{autofill,checkup}.rs`, app `autofill.rs`, `passwords.rs`,
`autofill_popup.rs`, new crate `crates/axion-sync/`, `crates/axion-store/src/sync.rs`,
`crates/axion-ui/src/a11y.rs`, `crates/axion-engine/src/cef/a11y.rs`, `crates/axion-config/src/sync.rs`.
Brief: sync never ships an unauthenticated or unencrypted transport; key material stays in the vault.

### Suggested order
WP1 and WP3 first (P1 correctness, biggest visible gaps), WP2 spikes in parallel, then WP4/WP5, then
WP6 (sync and accessibility are the longest). Confirm every "verify" row on a throwaway profile
(`AXION_PROFILE_DIR`, `AXION_CONFIG_DIR`, `AXION_DEVICE_KEY_DIR`) before a package starts.
