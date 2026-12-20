# Changelog

## Unreleased

## 1.0.0

Axion 1.0: the browser now runs on iPhone and iPad, and the Mac app matches Axion on Linux and
Windows. The Apple apps are native (SwiftUI, system Liquid Glass, WebKit) over the same Rust core
as the desktop: Shields, the password vault, the Playlist, settings and sync are shared.

### Added

- **iPhone and iPad** (unsigned `.ipa`, install it yourself with a sideloading tool):
  - iPhone: a floating glass bar at the bottom that shrinks while scrolling, the large bar layout
    (More on the left, tab overview on the right), a surface behind the bar in the page's own
    bottom colour and a top edge in the page's top colour.
  - iPad: Safari's layout with a sidebar (tabs, Private, tab groups, Quick Access), a full-width
    address field that opens a floating panel with suggestions, and a tab bar from the second tab.
  - Tab overview with Safari's zoom into and out of each tab's card, search across tabs.
  - Start page with wallpapers (your own photos too), favourites as glass tiles, the Shields
    counter, bookmarks and the Reading List; edit mode for the tiles.
  - Shields: network blocking, cosmetic filters and scriptlets, debounce, HTTPS-first, pop-up and
    ad-redirect blocking with a notice, per-site settings.
  - Downloads into a Files folder of your choice, with pause/resume, notifications and a Live
    Activity on the Lock Screen.
  - Password vault with AutoFill on pages, cards, addresses, notes and a password check.
  - Playlist: add videos from a page, play them in the system player or the page's player, with
    queue, resume, Now Playing, downloads for offline playback and automatic downloads.
  - Page translation with Apple's on-device Translation, always-translate languages.
  - Voice search, Reader view, bookmarks with folders, History by day, Website Settings, Clear
    Browsing Data, an alternate dark app icon.
- **Mac**: everything above where it fits a Mac, plus the desktop's toolbar layout with its
  Customize Toolbar edit mode, the tab overview with the desktop's animation, page tools (zoom,
  find, print, screenshot, reader, inspector), import from Safari, Chromium-family browsers and
  Firefox, encrypted folder sync and a keyboard shortcut recorder.
- **All platforms**: offline voice input in the address field (whisper.cpp, nothing leaves the
  device), inline autocompletion, one combined and ranked suggestion section of bookmarks, history
  and open tabs.

### Fixed

- Copy buttons on pages (copy-to-clipboard style) work again: the copy event is seen even when the
  page stops it.
- Force dark detects dark pages from several points of the visible page and keeps the decision for
  single-page apps that switch themes.
- A page drag that lost its release no longer moves the page on the next click.

### Not included

- Android is not part of 1.0: it first needs its own glass rendering engine.
- Chrome extensions are not available on iPhone, iPad and Mac (WebKit does not support them).

## 0.9.3

A fix release for Windows: Axion starts again after it was closed maximized, and starting it while it
already runs brings its window to the front.

### Fixed

- Windows: Axion crashed at every start (a white window for a moment, then nothing) once it had been
  closed maximized: the window was shown before its accessibility support was set up. Windows are now
  created hidden, set up, then maximized and shown, and a failure of the accessibility support no
  longer stops the start.
- Windows: starting Axion (the icon, a link from another app) while it already runs no longer seems to
  do nothing. The new launch lets the running Axion take the foreground; its window is restored if
  minimized and brought to the front, or its taskbar button flashes. A launch without a link always
  raises the window.
- A tab that shows "Can't open page" has a crossed-out globe as its icon everywhere (tab bar, sidebar,
  tab overview, address field) instead of the icon of the site or of the page before it, and no icon
  is fetched for the address that failed.

### Changed

- Google is the default search engine (first in the list). Search engines chosen before are kept.
- The address field can remember recent searches (`address.recent_searches`, at most
  `address.recent_searches_max`); they are not kept in private windows.

## 0.9.2

A fix release: an Axion that hangs no longer blocks every later start (Windows especially).

### Fixed

- An Axion that hangs no longer blocks every later start. Before, a new start handed its links to the
  frozen window and ended without a word, or (when the frozen process still held the profile) failed
  at every start until the process was ended by hand. Now the running Axion only takes a launch once
  its main thread responds; otherwise the new start asks whether to end the frozen process (with its
  helper processes) and then starts normally. Windows: a process that holds the profile is found with
  the Restart Manager and offered for ending too.
- Quitting can no longer leave a process behind when saving hangs: it ends at the latest 20 seconds
  after the window closed (`window.shutdown_timeout_ms` still applies first).

## 0.9.1

A fix release: Axion now keeps logs and tells you when it cannot start, pages that cannot be opened show
an error page, and three smaller problems are gone.

### Added

- Log files on every platform: `axion.log` (rotated; `logging.max_file_mb`, `logging.keep_files`) and
  Chromium's `chromium.log` in the log folder (Windows `%LOCALAPPDATA%\axion\logs`, Linux
  `~/.local/state/axion/logs`, macOS `~/Library/Logs/Axion`, or `AXION_LOG_DIR`). Every start writes a
  header (version, system, graphics cards, monitors) and a `startup:` line per stage, so the last stage
  in a log shows where a start died. `logging.level` / `AXION_LOG` set the detail. Settings › About has
  Show Logs and Copy Diagnostics. Nothing is ever sent anywhere.
- When Axion cannot start (an error, or a crash before the first frame) a dialog says what failed and where
  the log is, instead of the window just disappearing. A start after an unclean exit says so in the log
  and offers the log.
- Windows: a native crash writes a small minidump next to the log (`logging.minidumps`).
- Settings › Appearance › Websites › Skip pages that are already dark.

### Fixed

- A page that cannot be opened no longer leaves the tab on the page it came from (the start page,
  say) with the new address and a spinner. A load that fails (name not found, connection refused
  or reset, no network, a bad secure connection ...) shows Axion's own "Can't open page" with the
  reason, the address, Chromium's error name, Try Again and, for a name that was not found, a
  search for it; a server that never answers is given up on after
  `network.navigation_timeout_seconds` (default 30, Settings › General) with "The server isn't
  responding". Stop and Esc in the address field cancel such a load and bring back the previous
  page's address. A failed address is not recorded in the history or the top sites, and Chromium's
  automatic retries of the failed page no longer restart the load every few seconds.
- "Dark mode for websites" no longer darkens pages that are already dark a second time: on such pages
  (Discord, for one) it inverted SVG masks, SVG images and colours, which turned status dots into plain
  discs, distorted flags and made colours look wrong. Pages that paint their own dark background are
  skipped (switch above); light pages are darkened as before.
- A download whose last byte has arrived can no longer stay "running" for ever (for example after Save As
  with another file name): after `downloads.finish_watchdog_seconds` (default 5) the row is finished from
  the file on disk, or ended as not saved. Cancel and Pause on a row the engine has lost now end the row
  instead of doing nothing, and a Save As dialog is withdrawn when its page is closed.

## 0.9.0

The first release since 0.4.1. Axion now runs on Linux, Windows (experimental) and, as an unsigned
test download, macOS; native SwiftUI apps for macOS and iOS/iPadOS 26 share the Rust core. The
details are below under Added, Changed and Fixed.

### Added

- Responsive Design Mode, like Safari's (page menu, the toolbar item of the same name, the
  command palette or Ctrl+Shift+M, keymap action `toggle_responsive_mode`): the tab shows its
  page at the size of a phone, tablet or desktop screen, centred on a neutral canvas under a
  toolbar of its own, inside a device frame (`devtools.responsive_mode_show_frame`) with its
  size and scale under it. The toolbar picks the device (iPhone SE, 15, 15 Pro Max, Pixel 8,
  Galaxy S23, iPad mini, iPad Pro 11, Desktop 1366 × 768 and 1920 × 1080) or takes a typed
  width and height, rotates it, scales it (Fit, 100, 75, 50 %; a device that does not fit is
  scaled down), sets the pixel ratio, touch events, the user agent (the device's, the desktop's
  or a typed one), network throttling (Fast 4G, Slow 4G, 3G, Offline) and CPU throttling (4×,
  6×). The page is told through the DevTools protocol, so media queries, `devicePixelRatio`,
  `pointer: coarse` and touch events behave as on the device; clicks and drags become touches
  while touch is on (`ontouchstart` shows up after a reload, as in Chrome). Every tab keeps its own settings while the mode is on; the last device
  chosen becomes the default (`devtools.responsive_mode_default_preset`,
  `devtools.responsive_mode_remember`). Sizes are `layout.responsive_*`.
- Passwords on the Mac, iPhone and iPad: Quick Access › Passwords is the real password vault,
  unlocked with Face ID or Touch ID, else the device passcode (the Mac's account password), like
  other apps; there is no master password on Apple devices. The vault is the desktop's
  `vault.sqlite` format, keyed by a random 256-bit secret that lives in the Keychain behind
  biometrics or the passcode (never synced, bound to the device). The sheet lists the saved
  logins with their sites' icons, searches them, adds, edits and deletes them, shows and copies
  a password on demand (the clipboard clears itself after `passwords.clear_clipboard_seconds`),
  generates passwords like the desktop and imports a desktop Axion export or another browser's
  CSV. It locks when the app leaves the foreground and after the new
  `passwords.lock_after_minutes` without use (default 5; the desktop ignores it).

- The Reading List is real (Linux, macOS, iPhone and iPad share it through the profile's
  database). Save the shown page with "Add to Reading List" in the tab and address menus, the
  page menu, the page's context menu ("Add Page to Reading List", and "Add Link to Reading List"
  on a link), the Share button's menu, the Reading List entry's menu or the new keymap action
  `add_to_reading_list` (no default chord: Ctrl+Shift+D stays Add to Playlist). The sidebar's
  Reading List lists the unread pages first, each with a dot, the site's icon, title and host;
  a row opens its page and marks it read (`sidebar.reading_list_mark_read_on_open`), its button
  marks it read or unread, its × removes it, "Clear Read Items" removes the read ones, and its
  menu has Open, Open in New / Private Tab, Mark as Read / Unread, Copy Link and Remove.
  `sidebar.reading_list_show_read` hides the read pages, `sidebar.reading_list_rows` caps the
  list. A page is kept once, by its address without the `#section`; saving it again brings it
  back to the top as unread. Search Everything finds reading list pages. Axion's JSON bookmark
  export carries the reading list and importing such a file brings it back. On the Apple apps
  the Quick Access sheet lists the same pages (swipe to mark read or remove).

- Function-key shortcuts as in other browsers, all remappable in Settings › Keyboard: F1 opens
  Help (the About page), F2 renames the open tab group, F3 / Shift+F3 find next / previous,
  F5 reloads, Ctrl+F5 and Shift+F5 reload without the cache, F6 / Shift+F6 move the focus between
  page and controls, F10 focuses the toolbar, F12 and Ctrl+Shift+I open the developer tools
  (F11 toggles fullscreen as before). They are extra chords of existing actions (Reload, Hard
  reload, Find next / previous, Developer tools) or the new actions Open help, Rename tab group
  and Focus toolbar. A chord you set for an action replaces its extra ones; a chord you give to
  another action wins over a default.

- All windows of an account now run in one Axion process:
  "Open Tab in New Window" shows the new window in about 75 ms on Wayland (it was about 600 ms)
  with the tab's page as it was: no reload, a playing video keeps playing, forms, scroll position
  and page state stay. The page grows from where it was into the new window while the bars fade
  in. New Window, New Private Window and links from other apps that ask for a window open in the
  same process too; a launch for an account that is already open goes to the window used last
  and raises it. Each window saves its own size and place (`window.toml`, `window-2.toml`, ...).
  A page's open dialog (alert, confirm, "Leave site?", a login), file chooser or permission
  question moves with its tab. Search Everything and the address field's Open Tabs list the tabs
  of every window ("In Another Window"); choosing one brings its window to the front. Settings
  edited in two windows at once are merged key by key, so neither undoes the other. Windows on
  monitors with different refresh rates each keep their own frame rate, for the window and its
  pages. The session keeps every window with its tabs, groups and place (Settings › General ›
  "Reopen every window", `window.restore_windows`), also after a crash, and the memory budget
  covers the tabs of all windows. Known limit: a crash of the process closes all of its windows.

- Safe Browsing: a warning page before sites on a list of known phishing, malware or
  unwanted-software hosts ("Deceptive site ahead", "Malware site ahead", "Unwanted software ahead"),
  with Back to safety, Details, a confirmed "Visit this site anyway" (this run, or for good with
  "Always allow this site"; private tabs keep it in memory only) and "Report a false positive"
  (a link to the list's issue tracker). Known-bad hosts are also kept out of frames, downloads from
  them are cancelled ("Blocked: known malware source" in the Downloads sheet) and the page-info
  popover says "Blocked by Safe Browsing" while an exception is in force. Lists are downloaded
  (Phishing.Database by default, editable in Settings › Privacy & Shields › Safe Browsing and
  `[safe_browsing]`) and matched **on this computer**: no address ever leaves it, no API key is
  needed. A conservative heuristic adds a gentle warning for addresses like
  `https://paypal.com@evil.example` and look-alike names (mixed scripts, Cyrillic or accented twins
  of well-known sites). `docs/features/safe-browsing.md` has the design, sizes and licences.
- Passkeys: sites can create a passkey and sign in with it (`navigator.credentials` with
  `publicKey`), which before hung forever (CEF has no WebAuthn UI). Axion is the platform
  authenticator: a prompt under the address field asks first, with the account password as user
  verification; the passkey (`none` attestation, ES256) is kept encrypted in the vault, listed
  under Passwords › Passkeys (search, delete; never exported) and loaded into Chromium's virtual
  authenticator only for the one sign-in the user confirmed. Sign-in fields marked
  `autocomplete="… webauthn"` offer the site's passkeys (conditional UI). Private windows ask
  before saving one. Settings › Passwords › Passkeys (`[passkeys]`). Hardware security keys
  (USB/NFC) still do not work: such requests now end with NotAllowedError at their timeout
  instead of blocking the page.

- Touchpad gestures: a two-finger (or three-finger) sideways swipe goes back and forward with the
  page sliding along, an arrow and a spring back or out; pinch zooms the page (Wayland), Ctrl and
  the wheel zoom in steps. Settings › Keyboard › Trackpad, `[input]` and `[input.gestures]`.
  (The README claimed swipes and pinching before; now it is true, with the platform limits listed.)

- A desktop notification (freedesktop `Notifications`) when a media download fails: "Download
  failed", the file and the reason, one notification for failures that arrive together, none for a
  download you cancelled, and a click shows the Downloads. This is the app's only notification;
  Settings › Media › "Notify when a download fails" (`media.download_failure_notification`,
  `media.download_failure_group_seconds`) turns it off.

- The Playlist shows a download under the video: a slim progress bar with percentage, bytes and
  speed and a cancel button (the failed one shows its reason and a button to try again); the rows
  show the same bar and a warning badge when their download failed.

- PDFs open in the tab with Chromium's built-in viewer (thumbnails, outline, search, fillable
  forms, annotations, password prompt), from `http(s)://` and `file://`. Settings › General ›
  Downloads › "Open PDF files" (`pdf.viewer = "inline" | "download"`) saves them as downloads instead.

### Fixed

- A link opened from another app now brings the Axion window to the front on KDE Plasma
  (Wayland) also when that app sends no activation token (Discord under XWayland, a terminal)
  or KWin refuses it: Axion then asks KWin directly (`window.raise_via_kwin`, on by default).
  `window.raise_on_external_link = false` leaves the window where it is.
- Windows: downloads were cancelled because the file chooser only existed for Linux's desktop
  portal. Save dialogs, `<input type=file>` (one file, several files, folders) and Axion's own
  pickers now use the native Windows file dialogs. On any system without a file dialog, a
  download that should ask saves under its suggested name in the download folder and opens the
  downloads list instead of being cancelled (Settings › General › "Save to the download folder
  when there is no file dialog", `downloads.save_without_dialog`).

- Ctrl+scroll (and a touchpad pinch) over a chart, map or editor that zooms itself (TradingView,
  maps, design tools) zoomed the whole page instead. The page now gets the wheel event first, as in
  Chromium, and Axion zooms the page only when the page did not use the event, per event: over
  the chart the chart zooms, over the page margin the page does. A small script reports whether
  the page consumed each event (`input.ctrl_wheel_verdict_timeout_ms`, 30 ms: pages that never
  answer, like internal pages and the PDF viewer, zoom as before). Settings › Keyboard › Trackpad
  has "Let pages use Ctrl+scroll first" (`input.ctrl_wheel_page_first`) to restore the old
  behaviour. The keyboard zoom shortcuts (Ctrl+plus, Ctrl+minus, Ctrl+0) still zoom the page
  without asking it first.
- Saving a PDF "with my changes" (a filled form, annotations) from the PDF viewer crashed the
  browser: the viewer's old save path needs a native window that an off-screen tab lacks. It now
  saves through the desktop's file chooser.
- Playlist downloads no longer fail with "HTTP 403" on hosters that check more than the Referer:
  the downloads and the Playlist's own player now fetch through Chromium's network stack (its TLS,
  user agent, client hints, proxy settings and cookie store with the `SameSite` rules) and replay the
  headers the page's own player sent (`Origin`, `Accept`, custom ones) on the manifest and every
  segment and key. A refusal is retried once with the page's address as the Referer; a refusal
  that stays says it happened even with the page's own headers, and a login wall (401) says to
  sign in. Protected (DRM) streams are still refused.

- The Playlist's player shows a spinner whenever the video can't play yet or is buffering
  (whatever its play state), with the thumbnail only faint behind it; a video that never loads
  gives up after `playlist.load_timeout_seconds` with "The video could not be loaded", the reason
  and Retry.

### Changed

- The interface is plain and static: all glass, visual effects (including hover and press effects),
  animations and physics are gone, ahead of a rebuild modelled on macOS. Popovers, menus and sheets
  appear at once on solid surfaces; switches and sliders change instantly.

- The welcome tour is rebuilt as a large modal panel in the browser window, like Settings and
  Passwords: Welcome, Look (appearance, accent, glass amount), Layout (tab bar), Privacy (Shields,
  search engine), Import and a closing page with three tips. Esc or the round X skips it;
  Settings › About › Welcome tour shows it again. The language and account steps are gone (both
  live in Settings); `ui.onboarding_max_width`, `onboarding_max_height` and `onboarding_dim` are
  replaced by `[controls.onboarding]`.

- The Now Playing card in the sidebar is for music only: audio elements, sound without a picture, media a
  page describes with an album, and the sites in `media.music_sites` (YouTube Music, Spotify,
  SoundCloud, Bandcamp, ...). Videos (YouTube, Twitch, clips) no longer get a card; their fullscreen,
  Picture in Picture and desktop media keys are unchanged. Settings › Media › "Show videos in Now
  Playing" (`media.now_playing_video`) brings the old behaviour back.

### Removed

- The bookmarks bar under the toolbar (its chips, overflow menu and context menu) and the
  `layout.bookmarks_bar` setting; the page now starts directly below the tab bar or toolbar.
  Bookmarks stay in the sidebar, the Bookmarks manager and on the start page. Older config files
  still load.
- The Liquid Glass settings page, the glass/flat choice, Reduce Motion / Reduce Transparency, the
  tab-closing animation, the scrolling Now Playing title and the welcome tour's glass step.
- The `[glass]` and `[motion]` config sections and the related keys. Older config files still load.
- Dragging a tab out of its window (tear-off into a new window, dropping it on another window's tab
  strip, dragging its link into other apps). A dragged tab only reorders within its own tab bar or
  sidebar list; "Open Tab in New Window" stays. The `tabs.drag_tear_window`, `tabs.drag_out_links`,
  `drag_out_new_window`, `drag_out_distance`, `drag_out_image`, `tabs.tear_*`, `tabs.drop_on_other_windows`, `tabs.window_geometry_ms` and `tabs.merge_*` keys are
  gone; older config files still load.
- The process per window: windows no longer start Axion processes of their own with a Chromium
  profile under `window-profiles/`, tabs no longer travel as hand-off records (`--adopt-tab`), and
  windows no longer sync cookies with each other (all windows share one profile now). The
  `window.in_process`, `general.window_cookie_*`, `tabs.drag_handoff*`,
  `tabs.new_window_state_wait_ms` and `tabs.new_window_reveal_*` keys and the Performance row "Open
  windows in the same process" are gone; older config files still load, and leftover
  `window-profiles/` and `handoff/` folders are removed at the next start.

### New
- **System notifications**: finished and failed downloads, updates, connection changes, imports and
  extension installs are announced by the desktop instead of an in-window toast. Closed tabs and
  cleared data offer "Undo" (clearing waits `notifications.undo_seconds`). Without a notification
  server, in private browsing and with `notifications.system = "never"` the toast remains. Config:
  `[notifications]`; `updates.desktop_notification_when_focused` is gone.
- **Drag downloads out**: a finished download's row can be dragged into a file manager or another
  app (a copy; the file stays). Config: `downloads.drag_out`.
- **Internal pages and managers**: a task manager (Shift+Esc, `axion://tasks/`) with memory and CPU per
  tab and process and End process; a bookmark manager (`axion://bookmarks/`: folders, search, add,
  edit, delete, export); a flags page (`axion://flags/`: curated Chromium experiments, raw switches,
  relaunch); an extensions manager (`axion://extensions/`: permissions, site access, shortcuts,
  on/off, options, remove, install); a keyboard shortcuts page; About and Components pages with the
  Widevine status. Chrome's `chrome://settings`, `history`, `downloads`, `bookmarks`, `extensions`,
  `flags`, `version`, `components` and `newtab` open Axion's own pages, and the Chromium diagnostic
  pages that work (`chrome://gpu`, `net-export`, `webrtc-internals` ...) are let through
  (`[internal]`). See docs/features/internal-pages.md.

## 0.4.1

### New
- **Welcome tour**: the language step uses the same glass dropdown as Settings (search, native names).

## 0.4.0

### Fixed
- **Updater (source checkout)**: clicking "Update from Git" in the confirmation sheet did nothing
  visible: the sheet's buttons shared their action ids (9200-9202) with the tab overview's header,
  so the click opened a new tab behind the sheet and the sheet never closed. The update only ran
  when the app was restarted by hand.

- **Sign-in with Google and other OAuth/SSO flows** returned nowhere: `window.open` popups became
  unrelated tabs without `window.opener`. Popups are now real Chromium popups with an opener
  (`postMessage`, `window.close()` work; `tabs.popups_keep_opener`), and sign-in provider iframes
  keep their cookies (`shields.sign_in_hosts`).
- **Copy**: copy buttons on websites (`navigator.clipboard`, `execCommand`, `ClipboardItem`), Ctrl+C,
  Ctrl+X and the context-menu Copy now reach the desktop clipboard on Wayland (`clipboard.page_copy`).
- **Second launch showed the Chromium UI** (and crashed the first instance): launching Axion again,
  or opening a link from another app, now opens it as a tab in the running window of that profile
  (`general.single_instance`).
- **Downloads "Open folder"** did nothing: the password eye buttons shared their action ids with the
  sidebar rows. Three more latent id collisions fixed, and a table test guards all id blocks.
- **Video previews** (hover tiles, autoplay cards) no longer count as playback for the Playlist add
  button, the page menu or the pause check.
- **Translate offer** shows once per page load, a dismissal is final (`translation.offer_once_per_page`).
- **Onboarding** with an existing account no longer asks for an 8-character password.
- **Glass of a freshly opened popover, menu or sheet** can no longer leap on its first frame
  (`motion.open_step_max_ms`, `motion.open_guard_frames`).
- **History and Downloads** lag: the list builds only the visible rows, older days are folded, the store
  runs on a worker thread, and rows can be selected (checkboxes, Shift/Ctrl+click, whole days) and deleted.
- **Performance**: no full layout shaping for hidden labels, async address-bar suggestions, cached
  start page top sites, dirty-rect page uploads, slower idle redraw, bounded site-icon memory, scissored
  glass blur (29 ms to 9.7 ms per frame on the Radeon iGPU in liquid mode). See docs/performance-notes.md.
- **Glass nested in an opening popover** (e.g. the Shields settings button) now follows the popover's animation.
- **Start page**: tiles keep their real icons (and fetch missing ones), stats sit in a glass card, the engine
  menu shows each engine's icon without the connecting neck, and sheets no longer reveal an old tab behind them.
- **Window frame**: Axion draws its own traffic-light buttons instead of the KDE title bar
  (`window.decorations = "custom"`, `"system"` brings the desktop frame back).
- **Language change** asks for a restart (inline row and toast); live switching is not implemented.
- **Reduce Motion** keeps the glass stretch while dragging; only springs and drift are reduced.
- **Address bar suggestions** could not be clicked with the mouse (the press blurred the field and closed the
  card); popovers no longer count as window-drag area.
- **Screenshot** review card: the Close button did nothing.
- **Closing a tab** with the pointer over the tab row no longer keeps the row wide
  (`tabs.keep_width_while_closing`, off by default).
- **Address field** is centred on the toolbar's centre line (`layout.address_max_width`).
- **Glass stays glass** under popups (`glass.sheet_under_popup`, default `keep`).

### New
- **Network**: **Use X for this session** in the address-bar chip routes all tabs through a
  connection until switched off (`network.session_route_persist`). Connection secrets are encrypted
  with the device key, so connecting needs no vault password; old vault secrets migrate on unlock.
- **Tab bar** hides while exactly one plain tab is open (`layout.hide_single_tab_bar`); right-click on
  the address field opens the tab menu; closing actions are red.
- **History and Downloads** are glass sheets like Settings and Passwords (`general.list_sheets`);
  downloads show the site icon.
- **Context menus everywhere** through one registry (sidebar rows, toolbar buttons, overview cards,
  start page tiles, settings rows, extensions, network chip, media player); Menu key / Shift+F10.
- **Default browser**: Settings > General, an onboarding step and an optional startup hint.
- **Languages**: Spanish, French, Turkish, Japanese, Portuguese (Brazil), Italian, Russian, Simplified
  Chinese, Korean, Dutch, Polish (machine-translated, review welcome), a picker in Settings, and all
  58 Mozilla page-translation languages as translation targets.
- **New app icon** (glass globe with orbit ring).
- **Native start page** (`home.native`, on by default; set it to false for the HTML page): the start page rendered by Axion with
  real glass. Not yet on par with the HTML page (no video wallpaper, no IME, no zoom/find).
- **Updater**: the sheet closes at once when you confirm; progress (step, newest output line, bar,
  **Cancel**), the result ("Updated to X", **Restart Axion** / **Later**) and failures (reason, last
  output, **Try again**) are on Settings > Info & Updates. The version line says "restart to finish
  the update" instead of showing the stale build. Only changes to tracked files block a Git update
  (untracked files no longer do), the dirty files are listed, and a checkout ahead of or diverged
  from the remote gets a clear message.
- **Updater (tarball / portable installs)**: downloads and checks the release tarball, unpacks it
  next to the install folder and swaps it in at the restart (old folder kept as `.old-<version>`).
  See docs/features/updates.md.
- **Desktop notification** when an update is found while the window is in the background
  (`updates.desktop_notification`, Settings > Info & Updates > Notify me about updates).

## 0.3.0

### New
- **Network & VPN**: route an account, private tabs or single sites through a connection, with a
  **kill switch** (a down connection blocks instead of falling back to direct, with an explanation
  page), leak protection (WebRTC, DNS, background services), a connection chip with a per-site
  popover in the address field, and the `toggle_network` shortcut. Passwords and keys live in the
  password vault. See docs/network.md.
  - **Proxy** (SOCKS5, HTTP, HTTPS; with login).
  - **WireGuard**: import a `.conf`; a fully userspace client (boringtun + smoltcp: no root, no TUN
    device) with DNS inside the tunnel, AllowedIPs enforcement and a failure reason in the
    connection list. TCP only (no UDP/QUIC through the tunnel).
  - **Tor** (built-in Arti client, not Tor Browser): per-site circuits, `.onion` support, plain
    bridges, bootstrap progress in the chip, and a **circuit display** (route button in the address
    field) listing the guard, middle and exit relays of the site with country and IP, plus "New Tor
    circuit for this site" and "New Tor identity".
- **Link preview**: hovering a link shows where it leads (host emphasised, middle-ellipsis, moves
  out of the way of the pointer and of toasts).
- **Import site icons** from Chromium-family browsers, Firefox and HTML bookmark exports.
- **Fullscreen player**: the title, channel and site on top (`Title - Channel - Site`), YouTube
  livestreams are recognised as live, and the video fills the window when YouTube's chat is open.
- **New app logo** and refreshed README screenshots.

### Fixed
- Video previews (YouTube grids, hover previews) no longer count as playback in the mini player.
- Muting a Playlist video no longer unloads it; a live stream's timer starts at 0:00.
- The fullscreen player hides the pointer together with its controls.
- Glass pills that sit close together (for example in the network popover) no longer merge into one blob.
- Tor shutdown and restart no longer block the interface; background work runs at low priority.
- Reduce Transparency no longer covers the label under a slider or segmented knob.

### Notes
- `rusqlite` went back to 0.40 (required by Arti). The `priority-queue` crate is used under MPL-2.0
  (see docs/third-party.md).

## 0.2.0

### New
- **Chrome extensions** (Manifest V3) with the **Chrome Web Store**: install from the store's own
  "Add to Chrome" button (our confirmation dialog lists the permissions), from a folder or a
  `.crx`. Popups open as a glass overlay under the extensions button. CRX3 signature and id are
  verified; installed store extensions update automatically. Tampermonkey runs (`chrome.userScripts`).
  Extensions that use `webRequest` / `declarativeNetRequest` have those APIs switched off in Axion's
  copy (they stall page loads in this engine); Shields does the blocking.
- **Tab groups** (named, coloured; sidebar, tab bar and overview), **tab search**
  (`Ctrl+Shift+A`), per-tab **sound indicator and mute**, middle-click closes tabs, an animated tab
  close, and dragging a tab out of the window to paste its link into other apps (with a drag image).
- **Command palette** (`Ctrl+K`), **per-site zoom**, "Share…" and search for selected text.
- **Reader view** (page menu) and **local page translation** (Bergamot, 23 languages, no server;
  models are downloaded on demand).
- **Print / Save as PDF** (`Ctrl+P`; Passwords moved to `Ctrl+Alt+P`) and a **screenshot tool**
  (`Ctrl+Shift+S`: selection, visible area, full page).
- **Screen sharing picker**, DevTools on native Wayland, window size/position and panel state restored
  after relaunch.
- **New logo** and **Lucide** icons throughout; the start page uses the chrome's neutral ground colour.

### Media
- Playlist: videos load through a proxy (CORS, cookies, referer, range requests), Twitch live streams,
  loading ring, error state with retry, audio-only items show their cover, mute no longer unloads the
  video, speed/sleep menus open as clean cards above their buttons.
- Picture-in-Picture resizes smoothly from any edge or corner at the video's aspect ratio and
  remembers its size; fullscreen/PiP controls are pure glass.
- The mini player keeps its card while paused, drops it when the page is left, and ignores muted
  autoplay previews; Pause and Stop work reliably (also from MPRIS).
- Live streams show a full timeline; Discord and call streams are ignored.

### Liquid Glass and motion
- Springs and the drag rubber band follow Apple's published parametrisation (`docs/physics.md`).
  Dragged glass stretches with resistance; icons and nested glass deform with it exactly.
- Glass buttons are pure glass: no drop shadow, no hover/press plate, grey fills replaced.
- Switches are faster; toasts avoid open popovers.

### Stability
- GPU errors are logged instead of panicking, panics are written to `last-panic.txt`, crashed
  renderers reload, shutdown is bounded by a watchdog, and the database no longer blocks the UI.
- Fixed a crash when a tab drag started after the tab list was rebuilt.

### Known limits
- Extension installs and toggles need a relaunch; ad-blocking extensions do not work.
- Hardware video decoding on native Wayland with NVIDIA can show a black picture on some systems:
  try `AXION_OSR=software` or turn hardware decoding off in Settings › Media.
- The scalable app icon is a raster wrapper (no vector master yet).
