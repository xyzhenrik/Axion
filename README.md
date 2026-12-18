<div align="center">

# Axion

**A web browser for Linux - built in Rust on Chromium (CEF).**

[![License](https://img.shields.io/badge/license-see%20LICENSE-blue)](LICENSE)
[![Rust](https://img.shields.io/badge/rust-stable%20%7C%202024%20edition-orange?logo=rust)](https://www.rust-lang.org/)
[![Platform](https://img.shields.io/badge/platform-Linux-informational?logo=linux&logoColor=white)](#requirements)
[![Status](https://img.shields.io/badge/status-early%20alpha-yellow)](#status-and-roadmap)

[Features](#features) ·
[Screenshots](#screenshots) ·
[Install](#install) ·
[Build and run](#build-and-run) ·
[Documentation](#documentation) ·
[Configuration](#configuration) ·
[Shortcuts](#keyboard-shortcuts) ·
[Architecture](#architecture) ·
[Contributing](#contributing)

</div>

---

Axion is a desktop browser with a sidebar, a compact tab bar and a tab overview grid. It runs the
Chromium engine (through the Chromium Embedded Framework) and ships with built-in content blocking
on par with the best privacy browsers, memory controls for people with many tabs, and its own media
player.

Everything is drawn by Axion itself on the GPU with [wgpu](https://wgpu.rs/): web pages arrive as
textures, and the interface and the page are composited in a single frame. The interface is
currently plain and static; it is being rebuilt, modelled on macOS (Safari for the browser chrome,
System Settings for the settings).

> [!NOTE]
> Axion is in **early development** (version 0.x). It is usable day to day on the author's machine,
> but expect rough edges, missing features and breaking changes. See [Status and roadmap](#status-and-roadmap).

## Features

### Interface

- **Layout** - choose a *separate* tab row below the address bar or a *compact* single row where the
  current tab holds the address. The sidebar can dock next to the page or float over it. The chrome
  can flip between light and dark to match the page.
- **Tab overview** - a grid of live tab thumbnails with a Private / tabs switch and search.
- **Tab groups and tab search** - name and colour groups of tabs (right-click a tab); they show in
  the sidebar, the tab bar and the overview, fold away, and come back after a restart.
  `Ctrl+Shift+A` searches open tabs by title, address or group.
- **Command palette** - `Ctrl+K` finds any action by name and shows its shortcut.
- **Link preview** - a small bubble shows where the link under the pointer leads.
- **Sidebar** - tab groups, a locked *Private* section, Bookmarks, Reading List, History, Playlist,
  Downloads and Passwords, plus the account switcher at the bottom.
- **Start page** - clock and greeting, search field, your top sites, Shields statistics (trackers
  blocked, bandwidth and time saved) and your own backgrounds, including animated and **video live
  wallpapers**.
- **Context menus**, address-bar suggestions, find on page, page zoom (remembered per site), share,
  downloads popover, toasts and alerts - all native Axion UI, not web content.
- **Light, dark or automatic** theme, accent colours, text scale, icon weight and corner radius.
- **English and German** interface.
- **First-run tour** - a short introduction that lets you pick language, theme, accent, tab bar
  style and sidebar mode (replayable from Settings).

### Privacy and security

- **Shields** - network and cosmetic filtering with Brave's
  [`adblock-rust`](https://github.com/brave/adblock-rust) (EasyList, EasyPrivacy, uBlock lists,
  auto-updating, user-addable lists), plus Axion's own popup blocking, redirect and tab-under
  protection, and tracking-parameter stripping. Per-site levels (Off / Standard / Aggressive) from a
  popover on the shield in the address bar; per-site exceptions instead of weakening defaults.
- **Safe Browsing** - a warning page before known phishing, malware and unwanted-software sites,
  and cancelled downloads from them, matched **locally** against downloaded lists (no URL ever
  leaves the device, no API key), with conservative lookalike and deceptive-address checks, per-site
  exceptions and editable lists.
- **Private browsing** - private tabs live in a separate in-memory profile and can be **locked
  behind your account password**.
- **Password manager** - logins, cards, addresses and secure notes in an encrypted vault
  (XChaCha20-Poly1305 per item). The vault key needs two factors: your master password (Argon2id)
  *and* a device secret, which is sealed in the **TPM** when one is available (otherwise a key file
  outside the profile). Copying the profile to another machine does not expose the vault.
- **Passkeys** - sites can create passkeys and sign in with them (WebAuthn, platform
  authenticator): Axion asks every time, with your account password as user verification, and
  keeps the passkeys in the vault on this device (never exported). Conditional UI in sign-in
  fields works; hardware security keys (USB/NFC) do not work yet. See
  [passkeys](docs/features/passkeys.md).
- **Network & VPN** - send an account's tabs, its private tabs or single sites through an upstream
  proxy (SOCKS5, HTTP, HTTPS), a **WireGuard** VPN (userspace, no root) or **Tor** (built in, with
  a circuit view that shows the hops of the current site). A kill switch blocks instead of falling
  back to a direct connection, and leak protection switches off WebRTC leaks and Chromium's
  background services while a route is active. Tor here is not Tor Browser: it adds no
  fingerprinting resistance. See [Network & VPN](docs/network.md).
- **Local accounts** - every account is a fully separate profile (tabs, history, bookmarks,
  downloads, passwords, website data, settings, keymap) with an avatar and its own password.
  Switching accounts relaunches Axion into the other profile.

### Performance and memory

- **Tab lifecycle** - background tabs are *frozen* after a configurable idle time and *discarded*
  after a longer one or when you exceed your **memory budget**. Pinned tabs, tabs playing audio,
  tabs with active downloads and exempt sites are never touched. All thresholds are settings.
- **Playback comes first** - media tabs are never frozen and video frames are never dropped for UI
  effects. The compositor targets 120 fps on an integrated GPU.
- **GPU frame sharing** (dma-buf) with an automatic CPU fallback; the Chromium GPU process is pinned
  to the same GPU as the compositor.

### Media

- **Own media player** - when a video goes fullscreen, Axion's controls take over: play/pause,
  seek, volume, speed, captions, Picture-in-Picture, and keyboard control (`Space`, `J`/`K`/`L`,
  `M`, `F`, `C`, `<`/`>`...).
- **Picture-in-Picture** window and **MPRIS** integration (media keys, desktop media widgets).
- **Playlist** - save videos for later (`Ctrl+Shift+D`) and optionally download them for offline
  viewing. A dedicated page with a thumbnail list, search, sorting, shuffle/repeat, speed, sleep
  timer, remembered positions and "continue watching". Playback shows only the video, never the
  surrounding site.

### Reading, extensions and everyday tools

- **Chrome extensions** - Manifest V3 extensions from the Chrome Web Store, a `.crx` file or an
  unpacked folder, with a permission review before anything is installed, an extensions button
  and popover, and automatic updates. See [Chrome extensions](docs/features/extensions.md) for
  what works and what does not.
- **Reader View and translation** - a distraction-free reader with its own text and colour
  options, and page translation that runs on your computer (Bergamot, WebAssembly); an optional
  LibreTranslate server can be set instead.
- **Print or Save as PDF** with paper, orientation, margins and scale choices, and a
  **screenshot tool** (selection, visible area or the full page) with copy and save.
- **Site permissions** for microphone, camera, screen sharing, notifications and location, with
  a recording indicator.

### Productivity and developer tools

- **Bookmarks and history** in SQLite, with session restore, and import of both from Chrome,
  Chromium, Brave, Edge, Vivaldi, Opera, Firefox, LibreWolf, Zen and Waterfox (also Flatpak and Snap
  installs, and exported bookmark files), in Settings and in the first-run tour.
- **PDF viewer** - PDFs open in the tab (Chromium's viewer: thumbnails, outline, search, forms,
  annotations, saving), or download instead with one setting.
- **Downloads** list with progress and a popover.
- **DevTools** - Chromium's own developer tools (`F12`, console on `Ctrl+Shift+J`, view source on
  `Ctrl+U`).
- **Fully remappable shortcuts** (`keymap.toml`) and a settings UI for everything, including memory
  budgets and the tab-freezing policy.
- **Updater** - checks the project's GitHub releases and can update an AppImage in place or a source
  checkout via `git pull --ff-only` and a rebuild. Nothing else is ever sent (no telemetry).

## Screenshots

_New screenshots follow with the interface rebuild._

## Documentation

User documentation lives in [`docs/`](docs/README.md):

- [Getting started](docs/getting-started.md) - first launch, tabs, sidebar, start page, private tabs.
- [Settings reference](docs/settings.md) - every setting, with defaults and config keys.
- [Keyboard shortcuts](docs/keyboard-shortcuts.md) - defaults and how to remap them.
- [Network & VPN](docs/network.md) - proxies, WireGuard, Tor, the kill switch and the threat model.
- [Features](docs/README.md#features) - [Shields](docs/features/shields.md), [Safe Browsing](docs/features/safe-browsing.md),
  [tabs and memory](docs/features/tabs-and-memory.md) (including tab groups),
  [accounts and privacy](docs/features/accounts-and-privacy.md), [passwords](docs/features/passwords.md),
  [passkeys](docs/features/passkeys.md),
  [media and Playlist](docs/features/media-and-playlist.md),
  [reading and translation](docs/features/reading-and-translation.md),
  [Chrome extensions](docs/features/extensions.md),
  [site permissions](docs/features/site-permissions.md),
  [appearance](docs/features/appearance.md),
  [hardware acceleration](docs/features/hardware-acceleration.md), [updates](docs/features/updates.md).
- [Configuration files](docs/configuration.md) and [Troubleshooting](docs/troubleshooting.md).

## Install

Download the AppImage or the tarball from the
[releases page](https://github.com/xyzhenrik/Axion/releases), then:

```bash
chmod +x Axion-*.AppImage && ./Axion-*.AppImage            # AppImage: one file, updates itself
tar -xzf Axion-*-linux-x86_64.tar.gz && cd Axion-*-linux-x86_64 && ./install.sh   # per-user install
```

No root needed. The installer puts Axion in `~/.local/opt/axion`, adds `~/.local/bin/axion`, a menu
entry and the icons (`./install.sh --uninstall` removes them again). What your system needs, the
sandbox on Ubuntu 24.04 and how releases are made: [docs/install.md](docs/install.md).

## Requirements

The **official releases** (AppImage and tarball, x86_64) need glibc 2.39 or newer (Ubuntu 24.04,
Debian 13, Fedora 40, Arch and newer) and a Vulkan-capable GPU with its driver; the full list is in
[docs/install.md](docs/install.md#what-your-system-needs).

To **build from source** you need:

- **Linux** with **Wayland** (primary) or **X11**. Windows and macOS are not supported.
- A **Vulkan-capable GPU** (NVIDIA, AMD or Intel; integrated GPUs are a design target).
- **Rust** stable, 1.90 or newer (2024 edition), plus `cmake`, `ninja` and a C++ compiler.
- Roughly **1 GB of disk space** for the Chromium Embedded Framework download (fetched automatically
  on the first build into `third_party/cef`, which is git-ignored).
- Common desktop fonts; the interface uses Inter when installed and falls back to system fonts.
- Optional: `libtss2` and access to `/dev/tpmrm0` (group `tss`) to seal the password vault's device
  key in the TPM. Without it Axion uses a key file under `~/.local/share/axion`.

## Build and run

```bash
git clone https://github.com/xyzhenrik/Axion.git
cd Axion
cargo run -p axion-app --release -- [url]
```

The first build downloads CEF (~1 GB) and compiles a large dependency tree, so be patient. Run
`cargo test --workspace` to execute the tests.

Building without the TPM backend (no `libtss2` installed):

```bash
cargo run -p axion-app --release --no-default-features -- [url]
```

### Desktop entry and icon

On Wayland, compositors take the window icon from a desktop entry, not from the window. To install
one for your user (idempotent; add `--uninstall` to remove it again):

```bash
tools/install-desktop.sh [--bin PATH]
```

### H.264 / AAC codecs (optional)

The prebuilt CEF has no proprietary codecs, so H.264/AAC video will not play. `tools/build-cef.sh`
builds a matching CEF with `proprietary_codecs=true`. **This takes hours and about 100 GB of disk
space**, so run it in the background (`CEF_BUILD_DIR` selects the work directory, default
`~/cef-build`). VP8/VP9/AV1 and Opus/Vorbis work out of the box. The release builds use this CEF.
Check what a build plays with `axion --open=drm-probe` (or Settings > Media > Protected Video and
Codecs: "H.264 and AAC"). HEVC (H.265) is not played either way: Chromium decodes it only through
the graphics card's video decoder.

### Protected video (Widevine DRM)

Netflix, Disney+, Prime Video and Spotify's web player need Google's Widevine module, which no
Chromium-based engine ships. **Axion never downloads it** (Google's licence only allows Chrome and
Chromium's own component updater to fetch it). Instead, at every start Axion looks for a copy that
another browser already has (Chrome, Chromium, Brave, Edge, Vivaldi, Opera, Flatpak/Snap builds, a
distribution's `chromium-widevine` package) and points the profile at it. To get one: install Chrome,
Brave or `chromium-widevine`, open a Widevine page once so it fetches the module, then restart Axion.
Or set `widevine_path` under `[media]` to a folder with `manifest.json` and
`_platform_specific/linux_x64/libwidevinecdm.so`. Firefox's copy (`gmp-widevinecdm`) lacks the manifest
entries Chromium needs and cannot be used. `axion --open=drm-probe` (`axion://drm/`) shows the module,
where it came from, and what this Chromium reports for key systems and codecs.

### Command line

```text
axion [url...] [--account=ID] [--size=1440x900] [--position=X,Y] [--maximized]
      [--overview] [--onboarding] [--capture=out.png] [--after=SECONDS]
axion --check-update      # ask the update source once, print the answer and exit
```

`--capture=out.png` renders the window to a PNG after a few seconds (`--after=` changes the delay)
and quits - handy for screenshots and visual regression checks without touching your desktop.

### Environment variables

| Variable | Effect |
|---|---|
| `AXION_GPU=low` | Use the integrated GPU (the performance budget case). |
| `AXION_OSR=software\|gpu` | Force page frame sharing off or on. Default: GPU (dma-buf) import on NVIDIA only; the AMD path is still being investigated, so do not force `gpu` there. |
| `AXION_CONFIG_DIR` | Base directory for settings (default `~/.config/axion`). |
| `AXION_IMPORT_HOME` | A fake home directory the import from other browsers looks in instead of `$HOME` (tests and captures; `cargo run -p axion-import --example fake_home -- DIR` writes one). |
| `AXION_PROFILE_DIR` | Base directory for browsing data (history, cookies, ...). |
| `AXION_DEVICE_KEY_DIR` | Where the password vault's device key lives (default `~/.local/share/axion`). |
| `AXION_MONITOR=HDMI-A-1` | Open the window on that monitor (X11/XWayland only: run with `env -u WAYLAND_DISPLAY`). |
| `AXION_CHROMIUM_SWITCHES=a=b,c` | Extra Chromium command-line switches, comma-separated. |
| `AXION_NO_SANDBOX=1` | Disable Chromium's sandbox (for containers and test runs). |
| `AXION_STALL_LOG=1` | Log every freeze of the main thread over 150 ms (or `=<ms>`) with what it was doing; `AXION_STALL_STACK=1` adds its stack (see [Troubleshooting](docs/troubleshooting.md#axion-freezes-for-a-moment)). |

For throwaway test runs, point `AXION_CONFIG_DIR`, `AXION_PROFILE_DIR` and `AXION_DEVICE_KEY_DIR` at
temporary directories so your real profile and vault key are never touched.

## Configuration

Settings are edited in the app (**Settings**, `Ctrl+,`) and live in TOML files, reloaded live:

```text
~/.config/axion/
  accounts.toml                # the list of local accounts
  accounts/<id>/config.toml    # settings of that account (partial files are fine)
  accounts/<id>/keymap.toml    # shortcuts of that account
```

Browsing data lives per account under `~/.local/share/axion/` (or `AXION_PROFILE_DIR`). Every
user-facing behaviour has a key with a sensible default; anything missing from a file falls back to
it. A few examples:

```toml
# ~/.config/axion/accounts/<id>/config.toml
[general]
language = "en"              # "system" | "en" | "de"
search_url = "https://www.google.com/search?q={}"

[appearance]
theme = "dark"               # "light" | "dark" | "auto"
accent = "#F2742B"

[layout]
tab_bar = "separate"         # "separate" | "compact"
float_sidebar = true

[tabs]
freeze_after_minutes = 5
discard_after_minutes = 30
limit_memory = true
memory_budget_mb = 3072

[home]
show_clock = true
background = "my-wallpaper.jpg"
```

```toml
# keymap.toml - an entry replaces that action's default chords
focus_address_bar = ["Alt+D", "Ctrl+E"]
toggle_sidebar = ["Ctrl+Shift+L"]
tab_overview = []            # unbind
```

## Keyboard shortcuts

Everything about tabs is `Alt`+key (or an F-key); browser and system actions are `Ctrl`+key.
Pages keep `Ctrl+W` and `Ctrl+T`. All of these can be remapped in Settings or `keymap.toml`.

| Action | Default |
|---|---|
| New tab / close tab / reopen closed tab | `Alt+T` / `Alt+Q` / `Alt+Shift+T` |
| Next / previous tab | `Alt+Down`, `Alt+PageDown`, `Ctrl+Tab` / `Alt+Up`, `Alt+PageUp`, `Ctrl+Shift+Tab` |
| Select tab 1-8 / last tab | `Alt+1`...`Alt+8` / `Alt+9` |
| Pin or unpin tab | `Alt+P` |
| Tab overview | `Alt+O`, `F9` |
| Address bar | `Alt+D`, `F6` |
| Command palette | `Ctrl+K` |
| Back / forward | `Alt+Left`, `Ctrl+[` / `Alt+Right`, `Ctrl+]` |
| Reload / hard reload | `Ctrl+R`, `F5` / `Ctrl+Shift+R`, `Ctrl+F5` |
| Toggle sidebar | `Ctrl+Shift+L` |
| Bookmark page / bookmarks / history | `Ctrl+D` / `Ctrl+B` / `Ctrl+H` |
| Playlist: open / add video | `Ctrl+Shift+P` / `Ctrl+Shift+D` |
| Passwords | `Ctrl+Alt+P` |
| Lock private tabs and password filling | `Ctrl+L` |
| Find / next / previous | `Ctrl+F` / `Ctrl+G`, `F3` / `Ctrl+Shift+G`, `Shift+F3` |
| Zoom in / out / reset | `Ctrl++` / `Ctrl+-` / `Ctrl+0` |
| Paste / paste as plain text | `Ctrl+V` / `Ctrl+Shift+V` |
| Settings | `Ctrl+,`, `Ctrl+S` |
| Fullscreen | `F11` |
| DevTools / console / view source | `F12`, `Ctrl+Shift+I` / `Ctrl+Shift+J` / `Ctrl+U` |
| Quit | `Ctrl+Q` |

While a video plays fullscreen with Axion's controls: `Space`/`K` play/pause, `Left`/`J` and
`Right`/`L` seek, `Up`/`Down` volume, `M` mute, `F` or `Esc` leave fullscreen, `C` captions,
`Shift+,` / `Shift+.` slower / faster.

### Touchpad gestures

| Gesture | What it does | Where it works |
|---|---|---|
| Two-finger swipe sideways | Back / forward; the page slides with your fingers, an arrow shows the target, let go past 30 % of the width or with a flick to go, else it springs back | Wherever the touchpad scrolls sideways (X11 and Wayland); only when the page does not scroll sideways itself there (`overscroll-behavior-x` is respected) |
| Three-finger swipe sideways | The same, with `input.swipe_fingers = 3` | Wayland, if the compositor hands three-finger swipes to apps (GNOME and KDE keep them by default) |
| Pinch | Zooms the page live; the zoom is remembered for the site on release, like `Ctrl++` | Wayland (pointer-gestures protocol); not on X11, where the toolkit gets no pinch events |
| `Ctrl` + scroll wheel | Zooms in steps | Everywhere |

Start page, settings and other native views are not zoomed by a pinch. What each gesture does is
the `[input.gestures]` table (`swipe_right = "back"`, `swipe_left = "forward"`, `swipe_up`,
`swipe_down`, `pinch = "zoom"`; the other actions are `none`, `tab_overview`, `previous_tab`,
`next_tab`). Thresholds, speeds and springs are `[input]` and `[motion]` settings; Settings ›
Keyboard › Trackpad has the common ones. The swipe follows the system's scroll direction: with
"natural scrolling" off the page moves against the fingers.

## Architecture

Axion is a Cargo workspace. Dependencies point downwards: `axion-app` depends on everything; the
non-rendering crates (`engine`, `shields`, `tabs`, `store`, `config`, `accounts`, `vault`, `update`,
`media`) never depend on the UI or rendering crates.

| Crate | Purpose |
|---|---|
| `axion-app` | The `axion` binary: window, input routing, tabs, chrome (bar and sidebar), settings, player, playlist, wiring. |
| `axion-engine` | `Engine` trait and the Chromium (CEF) backend: off-screen rendering, dma-buf frames, input, popups, downloads, DevTools. |
| `axion-compositor` | Builds a frame from layers (page textures, quads, text, icons) and measures the page's colour. |
| `axion-ui` | Retained widget tree, `taffy` layout, `glyphon` text, hit-testing, focus and editing. |
| `axion-config` | Settings schema with design-token defaults, TOML load/save, live reload, keymap. |
| `axion-shields` | `adblock-rust` engine, filter-list cache, popup/redirect/cookie policy, tracking parameters. |
| `axion-store` | SQLite storage: history, bookmarks, session, downloads, top sites, playlist, per-site settings. |
| `axion-import` | Reads bookmarks and history of other browsers (Chromium and Firefox families, exported files) and writes them into the store. |
| `axion-accounts` | Local accounts, per-account directories and migration. |
| `axion-vault` | The password manager's encrypted, device-bound vault (Argon2id, XChaCha20-Poly1305, TPM sealing). |
| `axion-tabs` | Tab lifecycle planner (freeze/discard by idle time and memory budget) and the memory monitor. |
| `axion-media` | The media bridge script and protocol; MPRIS lives in the app. |
| `axion-i18n` | Gettext-style translations (English source text is the key; German catalog included). |
| `axion-net` | Network routes: upstream proxies, userspace WireGuard, Tor (Arti), the local relays, kill switch and leak protection. |
| `axion-extensions` | Chrome extension manifests, ids, permissions and `.crx`/`.zip` unpacking. |
| `axion-reader` | The reader-view article extractor and its page script. |
| `axion-translate` | Local page translation (Bergamot WASM) and the optional LibreTranslate endpoint. |
| `axion-update` | Release checks (GitHub or a manifest), checksum verification, AppImage and Git updates. |

**Rendering model.** CEF renders each visible tab off-screen and hands frames over as dma-buf
textures (or CPU buffers as a fallback). The compositor draws an ordered list of layers: textures
and content (rounded rectangles, text and icons).

## Status and roadmap

Axion is **early alpha**. What works today:

- The full browsing chrome (tabs, address bar, sidebar, tab overview, menus, find,
  zoom, downloads, settings), light and dark.
- Shields, per-site settings, private tabs, accounts, the password manager, bookmarks, history,
  session restore, the start page with backgrounds, DevTools.
- Tab freezing and discarding with a memory budget.
- The media player, fullscreen, Picture-in-Picture, MPRIS and the Playlist with offline downloads.
- The first-run tour, English and German UI, and the updater.
- Tab groups and tab search, the command palette, link preview, Reader View, local page
  translation, print/PDF and the screenshot tool.
- Chrome extensions (Manifest V3) with Chrome Web Store installs.
- Network & VPN: proxies, WireGuard and Tor, per account, private tab or site.

Known gaps and ideas:

- **H.264/AAC** requires a self-built CEF (see above); some streaming sites will not play without it.
- HLS/DASH streams cannot be downloaded for offline viewing (they can be watched online).
- Switching accounts relaunches Axion instead of switching in-process.
- Share sheet, reading-list entries beyond the basics, a few page-menu items (request mobile site).
- Extensions: only Manifest V3 runs, and Chromium loads extensions at start, so a change needs a restart (see [Chrome extensions](docs/features/extensions.md)).
- Tor is not Tor Browser: no fingerprinting resistance (see [Network & VPN](docs/network.md)).
- Touch-screen polish; touchpad and mouse are the primary inputs.
- Packaging (AUR, Flatpak, AppImage) and crash handling.
- Later: encrypted sync, an alternative engine behind
  the `Engine` trait (for example Servo), and other operating systems.

## Updating

**Settings > About & Updates** checks the releases of
[`xyzhenrik/Axion`](https://github.com/xyzhenrik/Axion) once a day (configurable) and tells you when
a newer version is available. Depending on how Axion was installed it can:

- replace an **AppImage** in place after verifying its SHA-256 checksum,
- update a **source checkout** (`git pull --ff-only`, then `cargo build -p axion-app --release`; only
  when the working tree is clean and the remote matches the configured repository), or
- open the release page for other installations (packages update through their package manager).

You can skip a version, be reminded later, switch to pre-releases or turn update checks off. Every
action that changes anything asks for confirmation first, and nothing but a plain HTTP request is
sent. `axion --check-update` does the same check from the command line.

## Contributing

Issues and pull requests are welcome. Before sending a change, please make sure that

```bash
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

all pass, and keep to the project conventions:

- Code, comments, commit messages and UI strings are in **English** (user-visible strings go through
  `axion-i18n`).
- Errors: `thiserror` in library crates, `anyhow` only in `axion-app`. Logging with `tracing`, no
  `println!`.
- No `unwrap()`/`expect()` in non-test code unless the invariant is documented in a comment.
- `unsafe` only in `axion-engine` (CEF FFI) and GPU interop, each block with a `// SAFETY:` comment.
- Every user-facing behaviour gets a setting in `axion-config` with a sensible default - no magic
  numbers for timings, sizes or limits. Shortcuts go through the keymap, never matched in UI code.
- Visual changes are verified with `--capture`; performance changes with `--bench` on both a discrete and an integrated GPU (`AXION_GPU=low`).
- Never weaken a Shields default to make a site work; add a per-site exception instead.

## License

Licensed under the terms in the [LICENSE](LICENSE) file.

## Acknowledgements

Axion stands on the shoulders of many projects, among them
the [Chromium Embedded Framework](https://bitbucket.org/chromiumembedded/cef) and the
[Chromium](https://www.chromium.org/) project, [`cef-rs`](https://github.com/tauri-apps/cef-rs),
[wgpu](https://wgpu.rs/), [winit](https://github.com/rust-windowing/winit),
[taffy](https://github.com/DioxusLabs/taffy), [glyphon](https://github.com/grovesNL/glyphon),
Brave's [adblock-rust](https://github.com/brave/adblock-rust),
[rusqlite](https://github.com/rusqlite/rusqlite) and SQLite, [hls.js](https://github.com/video-dev/hls.js)
(Apache-2.0)
and the wider Rust ecosystem.

Axion's design is inspired by Apple's Safari, but it contains **no Apple assets, code or
branding**. Safari is a trademark of Apple Inc. Axion is an independent project and is not
affiliated with, endorsed by or sponsored by Apple Inc., Google LLC or Brave Software, Inc.
