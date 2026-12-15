# "Open Tab in New Window" in 100 ms: measurements and plan

Status 2026-12-13 (steps 1-7 done, see the step sections; the window-per-process path is gone). User requirement (repeated): "Opening a tab in a new window is still too slow.
Target: 100 ms." Companion to [multi-window.md](multi-window.md) (root cause, options, Brave/Chromium
reference). This file holds the measurements of today's path, the options with numbers, the
recommended path and the ordered step list.

## How it was measured

- Instrumentation (kept, off by default): `AXION_TRACE_NEWWINDOW=1` logs one line per stage,
  `newwindow-trace pid=… stage=… t_ms=…`, in the source window and in the new window's process.
  `t_ms` counts from the click on a shared `CLOCK_REALTIME` timebase: the source passes the click
  time to the child in `AXION_TRACE_T0` (ns). `AXION_TRACE_NEWWINDOW_CLICK_MS=N` clicks "Open Tab in
  New Window" for the shown tab N ms after the first pump (from the pump, so it also works with a
  minimized test window). Code: `crates/axion-app/src/nwtrace.rs`, marks in `main.rs`,
  `Browser::new`, `gpu.rs`, `browser/handoff.rs`, the present in `browser.rs`.
- Setup: release build, throwaway `AXION_PROFILE_DIR` / `AXION_CONFIG_DIR` / `AXION_DEVICE_KEY_DIR` /
  `XDG_DATA_HOME`, private `XDG_RUNTIME_DIR` (0700), `general.desktop_integration = false`,
  `AXION_NO_FOCUS=1`, `AXION_CHROMIUM_SWITCHES=mute-audio,password-store=basic`. The tab is a local
  page (9 KB HTML, two cookies) served from 127.0.0.1. The profile was warm (one warm-up run).
- "Done" = the new window's first presented frame showing the tab's page
  (`adopt.first_frame_after_reveal`).
- The machine was shared with four other agents building (load average 2 to 6 during the runs):
  every number is the median of 5 runs; spreads were 30 to 60 ms.
- GPUs: NVIDIA RTX 3070 Ti on XWayland (`env -u WAYLAND_DISPLAY`, pages by software paint) and on
  native Wayland (pages as GPU frames); Radeon iGPU (`AXION_GPU=low`, RADV, software paint) on
  native Wayland only (it crashes under XWayland).

## Where the time goes today (median of 5, ms)

Durations of each stage; the last rows are totals since the click.

| Stage | X11 NVIDIA | Wayland NVIDIA | Wayland Radeon |
|---|---:|---:|---:|
| Source: record written, process spawned (`Command::spawn`) | 0.8 | 0.5 | 0.5 |
| Source: history, scroll position, cookies read, record marked ready | 1.2 (in parallel) | 1.2 | 1-34 |
| exec + dynamic linking (libcef) until `main` | 12.8 | 11.8 | 12.2 |
| winit event loop built | 6.8 | 1.6 | 1.6 |
| accounts, config, instance socket, keymap, watcher | 2.5 | 2.2 | 2.0 |
| winit window created | 0.4 | 9.5 | 9.9 |
| wgpu Vulkan instance (loader + ICDs) | 60.1 | 59.0 | 65.5 |
| adapters listed + picked | 5.7 | 6.6 | 6.1 |
| Vulkan device (`request_device`) | 83.0 | 69.7 | 2.0 |
| swapchain configured | 25.5 | 2.6 | 1.0 |
| hardware status, store open, workers | 1.2 | 1.3 | 1.0 |
| Shields (adblock engine) | 22.4 | 18.6 | 19.5 |
| CEF initialize (`cef_initialize`) | 83.4 | 88.2 | 96.1 |
| network route, downloads, page script | 1.4 | 1.5 | 1.5 |
| UI + fonts (`Ui::new`) | 6.9 | 7.1 | 7.0 |
| compositor pipelines (`Compositor::new`) | 19.3 | 15.3 | 4.9 |
| chrome build | 8.7 | 8.5 | 9.9 |
| vault, favicons, home, sheets | 7.3 | 7.5 | 7.8 |
| kit host (glass renderer) | 7.5 | 7.9 | 9.2 |
| struct, first layout, post-init | 1.1 | 1.4 | 1.3 |
| wait for the record to be ready | 0 | 0 | 0 |
| create the tab's view (`create_view`) | 8.1 | 7.2 | 8.1 |
| page loaded (renderer process start, load, first paint) | 159 | 161 | 175 |
| first page picture arrives | 37 | 42 | 22 |
| reveal gate: `tabs.new_window_reveal_settle_ms` (250 ms after the adoption) | 63 | 47 | 53 |
| reveal to first frame presented | 10.8 | 9.9 | 10.4 |
| **Process ready (Browser::new done)** | **365** | **329** | **267** |
| **New window shows the tab** | **635** | **589** | **528** |

Further findings:

- **A profile without cookies cost +600 ms** (before the fix below): Chromium never calls the cookie
  visitor for an empty store, the Cookies event never came, and the source marked the record ready
  only at `tabs.new_window_state_wait_ms` (600 ms); the new window sat in `wait_ready` from 330 to
  610 ms. Fixed (see "Implemented").
- **History replay**: the adopted tab rebuilds its back/forward list by loading every entry again,
  one after the other, and the window is revealed only after the last one (`Reveal::due` waits for
  `!loading` and no replay). With three local pages it added about 40 ms; with real sites it is one
  network load per entry (often seconds; capped by `new_window_reveal_timeout_ms` = 5 s).
- The settle gate (250 ms counted from the adoption) is on the critical path in every run: the page
  picture was there 50 to 60 ms earlier.
- Vulkan: loading only the NVIDIA ICD (`VK_LOADER_DRIVERS_SELECT`) saved about 5 ms; the NVIDIA
  driver itself costs about 130 ms (instance + device) in every new process. The Radeon device is
  cheap (2 ms).
- An idle Axion window (start page) is about **600-620 MB PSS** in 11 processes (browser process
  310-330 MB, GPU/utility/renderers the rest), measured with `smaps_rollup` after 12 s on X11.
- Desktop integration is skipped on test profiles; on the user's profile `ensure` is an up-to-date
  check (a few file reads) and not significant.

**Conclusion: a new process cannot reach 100 ms.** Even with every avoidable stage gone, the fixed
floor is exec (12) + Vulkan instance/device (65-145) + CEF initialize (85-95) + renderer start, load
and first paint of the page (about 160-200) = 320-450 ms.

## Options with numbers

### A. One process per account, windows inside it (approved; recommended)

Per new window, in a warm process (measured stages of the table that remain, no new process,
no new Chromium, no page load):

| Work | ms |
|---|---:|
| winit window | 0.5-10 |
| wgpu surface on the existing device + configure | 1-3 (Wayland), ~25 (X11) |
| UI, chrome build, kit host, first layout | ~25 (fonts and pipelines per window) / ~12 if shared |
| compositor for the window | 5-19 / ~1 with shared pipelines |
| move the tab: the `Tab` struct and its `ViewId` change owner, `engine.resize` + screen info | < 1 |
| first frame (shows the tab's last page frame at once, clipped/stretched until Chromium sends the resized frame 1-2 frames later) | ~10 |
| **total** | **~40-60 Wayland, ~65-85 X11; ~25-35 with shared pipelines/fonts** |

- Re-parenting is possible in OSR: a windowless CEF browser has no native parent. Its frames go
  to the `ViewContext` of its view (`OnPaint`/`OnAcceleratedPaint`), and whichever window draws
  that `ViewId` shows it. `GetViewRect`/`GetScreenInfo` read the view's own geometry
  (`ctx.geometry`, scale per view), so moving a view to a window with another size or scale is
  `engine.resize(view, size)` (it already calls `WasResized`/`NotifyScreenInfoChanged`). No reload,
  no lost page state (forms, scroll, video position, JS state), no history replay, no cookie copy.
  The PiP and document PiP windows already prove a second winit window + surface on the shared
  wgpu device in the same process, drawing a page's frames.
- Saves about 600 MB PSS per extra window and removes the cookie sync and its limits
  (localStorage, IndexedDB, service workers are shared for free).
- Meets the user's second requirement (the tab's own CEF browser becomes the window, the window
  grows from the tab rect with a spring, the source closes the tab at the same moment).
- Risks: one process for all windows of an account (a panic takes all of them down; renderer
  crashes stay per tab, as in Chrome); per-window frame pacing (one window's vsync wait must not
  block another's); GPU memory of several swapchains on the Radeon 610M budget.

What blocks it today (from the code):

1. `main.rs`: `App { browser: Option<Browser> }`, `window_event` routes only `is_main_window`
   (plus PiP), the loop exits when that window closes, `quit()`/`exit_now` assume one window.
2. `Browser::new` (browser.rs 814-1615) does process and window setup in one function; `Browser`
   (browser.rs 337-800, ~300 fields) is both.
3. The engine is owned by value (`engine: CefEngine`), with about 315 `self.engine.*` call sites in
   browser.rs and `browser/`; `pump_engine` drains the events of all views into this one window.
4. Process services owned by the window: wgpu instance/adapter/device/queue, store + list/suggest
   workers, Shields, network route (`net`), downloads, extensions, passwords/vault, favicons cache,
   internal-page hub, media service, updater, MPRIS, single-instance inbox (`launches`),
   `window_sync`, `link_window`, `handoff_*`, `window_profile`, `default_browser`, config watcher and
   config saving (`config_dirty_since`, `last_saved_config`), session save ("first window only").
5. Thread-locals that are per window in meaning but per thread in fact:
   `browser/screens/toolbar.rs` (`PILLS`, `FIELD` memo), `axion-kit` editor `SESSIONS`/`EDIT_KEYS`.
   Process-wide statics that are fine to share: engine `fetch::READY`, `request.rs` `LOGINS`/
   `CHALLENGES`, compositor icon `REGISTRY`, glass `RENDERERS_BUILT` (a counter).
6. Memory budget: `axion-tabs` planner and `MemoryMonitor` per `Browser` (must become one budget
   over all windows of the process).
7. Frame pacing: `frame_rate::wake_plan` takes one window's `redraw_at`; `queue.present` with Fifo
   can block the loop for a whole refresh.

### B. Prewarmed spare process

A hidden window process with config, GPU, CEF and UI done, idle until "Open Tab in New Window"
hands it the record.

- Time to window: create view + renderer start + load + first paint (160-200 ms, a Chromium spare
  renderer could cut 30-60 ms) + reveal and first frame (10 ms) = **~180-250 ms**, and the page
  **reloads** (state lost, history replayed by loading every entry, as today).
- Memory: **~600 MB PSS** held by the idle spare, always. Policy would have to tie it to
  `axion-tabs`' budget (no spare under memory pressure or on the 610M budget), spawn it after the
  first window was idle for N seconds, respawn after use, kill it on quit (and on crash its
  `window-profiles/<pid>` dir is pruned at the next start).
- Cookies: the spare must join the cookie sync as a member at once (hello + whole store) and keep
  reading every `window_cookie_sync_ms` while idle; localStorage still not shared.
- Wayland: a client cannot place its window, so the spare cannot appear "where the tab was".
- Misses 100 ms and the no-reload requirement; costs 600 MB for nothing most of the time.
  **Not recommended.**

### C. Instant placeholder window in the same process

Possible: the source process can open a second winit window + surface on its device (as PiP does,
~10-40 ms) showing the tab's last frame growing from the tab rect, then close it when the child
process reveals (500-650 ms later). But: it is a different OS window from the real one (on Wayland
the compositor places the real window wherever it wants, so the hand-over jumps), it is not
interactive for half a second or more (seconds with history replay), and it is throw-away work
once A lands. **Not recommended**, except as a perceived-latency stop-gap if A slips by months.

### D. Savings in the process-per-window path (quantified)

| Change | Saves | Risk |
|---|---:|---|
| Empty cookie store answers (implemented) | 600 (profiles without cookies) | low |
| Reveal without the settle gate when the page picture is there (`new_window_reveal_settle_ms` 250 -> ~100) | 50-60 | product decision (half-built first chrome frame) |
| Create the tab's view right after CEF initialize, before the UI is built (size from the record) | 50-80 | medium |
| GPU init on a worker thread in parallel with `cef_initialize` (render node passed by the source) | ~85 | medium (adapter/render node order) |
| Shields engine loaded on a thread in parallel with CEF initialize | ~20 | low-medium |
| wgpu `PipelineCache` on disk for compositor + glass pipelines | 5-15 | low |
| Only the needed Vulkan ICD (`VK_LOADER_DRIVERS_SELECT`) | ~5 | low |
| **All of them** | **from ~590-635 to ~330-400** | |

Still 3-4x the target: D only makes sense if A is far away.

## Recommendation

**Go with A** (one process per account, windows inside it) and do nothing more on the process path
beyond the cookie fix that is already in: every millisecond saved there is thrown away by A, and the
process path cannot get under ~330 ms. A gives ~40-60 ms on Wayland (under 100 ms with margin), no
reload and no lost page state, saves ~600 MB per window and deletes the cookie sync and the hand-off
record machinery for windows of one account.

## Step plan (each step leaves `main` working and shippable)

Merge rules while other agents edit browser.rs: move code first, behaviour later, in separate
commits; keep the names (`self.engine`, `self.store`, `self.config`, `self.shields` stay field names,
only their types change), so open branches of other agents still apply; new code goes in new files
(`browser/process.rs`, `windows.rs`), not into the middle of browser.rs; each mechanical move is
one short branch merged the same day (announce it, merge `main` into the other branches right
after); no reformatting of untouched code.

1. **Split `Browser::new`** into `Process::start(event_loop, options)` (accounts, config, instance
   claim, wgpu instance/adapter/device/queue, store + workers, Shields, extensions, downloads,
   `CefEngine::new`, network route, vault device key, media service, internal pages, updater,
   MPRIS, inbox) and `Browser::open(&Process, window options)` (window, surface, compositor, UI,
   chrome, kit, tabs). `Browser::new` calls both; one window as today. Pure move, tests unchanged.
2. **Shared handles, same names.** `Process` lives in an `Rc`; `Browser` holds handles:
   `engine: WindowEngine` (an `Rc<RefCell<CefEngine>>` + the window's id, implements `Engine` by
   forwarding, so the ~315 call sites stay), `store`/`shields`/`downloads`/`extensions`/
   `passwords`/`favicons` as `Rc`/`Rc<RefCell<…>>` with the same field names. Config: each window
   keeps its copy, the process is the single writer and every window applies changes through the
   existing live-reload path. Per-window thread-locals (toolbar `PILLS`/`FIELD`, kit editor
   sessions) move into the window's state. Still one window.
3. **Engine event routing.** `create_view`/`create_discarded_view`/popups/DevTools record the
   owning window (popups the opener's, DevTools the inspected view's); `pump` runs once per loop
   iteration and hands each window its views' events; view-less events (downloads, ProfileCookies,
   SiteData) go to the process. Add `WindowEngine::adopt_view(view)` (owner change + resize + screen
   info). Unit tests for the routing table.
4. **`App` holds the process and `Vec<Browser>`**: route `WindowEvent`s by `WindowId` (PiP windows
   stay per `Browser`), tick every window in `about_to_wait`, earliest redraw/wakeup over all,
   exit when the last window closes (quit saves all, then CEF shuts down once). Per-window frame
   pacing (present only windows that asked; no window's Fifo wait blocks another: acquire with a
   timeout or present from the window whose frame callback came). Still opens one window.
5. **In-process "Open Tab in New Window"** behind `window.in_process_windows` (default off at
   first): `Browser::open` on the shared process, move the `Tab` (struct + `ViewId`), the new window
   draws the tab's last frame at once and grows from the tab's rect (spring, `axion-anim`), the
   source closes the tab in the same frame. Measure with `AXION_TRACE_NEWWINDOW` (add marks for
   `open` stages); target < 100 ms on both GPUs; `--capture` checks. Then default on.
6. **Everything else in-process:** Cmd+N, `launch_new_window` (the instance inbox opens a window
   instead of spawning), private windows (private request context, already per engine), the link
   window, fullscreen link windows; memory budget over all windows (one planner, one
   `MemoryMonitor`); session with a window list; MPRIS follows the focused window; the window
   placement on X11 (offset) and the spring on Wayland.
7. **Remove** `window-profiles/`, `spawn_window` for windows (keep `--new-window` as "open a window
   in the running instance"), `cookie_sync.rs` + `browser/window_sync.rs`, the hand-off record path
   (`handoff.rs`, `browser/handoff.rs`, `--adopt-tab`, `tabs.drag_handoff*`/`new_window_*` keys into
   the removed-keys list), `tools/multiwindow-check` becomes an in-process check.

Rough size: steps 1-2 one focused session each (mechanical, conflict-heavy, needs a quiet slot in
browser.rs), 3-4 one session each, 5 one session, 6 two sessions, 7 half a session.

## Step 1 done: `Process::start` + `Browser::open` (2026-12-13)

`Browser::new` is now `Process::start(event_loop, &mut options)` followed by
`Browser::open(process, options)`. Code: `crates/axion-app/src/browser/process.rs` (the module docs
hold the process/window contract for steps 2-4), `Browser::new`/`Browser::open` in `browser.rs`.
`open` destructures the `Process` into locals with the old names, so the window part of the old
`new` and every `self.xxx` stayed as they were; `Browser` has no new field.

What moved (verbatim, `diff` checked):

- Old `new` lines 831-1191 (accounts, config, single-instance claim, keymap and watcher, desktop
  integration, the first window and its surface, GPU, perf log, hardware status, store and its
  workers, muted sites, Shields, Safe Browsing, downloads, extensions, spellcheck dictionary, CEF,
  request policy, network route, download options, page script) -> `Process::start`, unchanged order.
- From between the window's UI pieces, appended to `Process::start` in their old relative order:
  the vault (device key + `Passwords`, old 1218-1229), the media service and `internal::State`
  (old 1241-1255), the first update check time (old 1278-1279), the cookie sync `WindowSync`
  (old 1297-1302).
- From the `Browser` literal: `Updater::new`, `Mpris::start`, `MemoryMonitor::start`,
  `Passkeys::new`, `Exchanger::new`, `SyncRunner::new`, `Importer::new`,
  `DefaultBrowser::new` (literal order kept); the literal now names the locals.

Deviations from the step list above (all required by the code or by "no behaviour change"):

1. **The first window's winit window and surface are made in `Process::start`** and handed to
   `open` as `process::FirstWindow` (window, surface, surface config, format, surface alpha,
   present mode, perf log, saved `window.toml`, restore flag). `gpu::init` picks the adapter for
   that surface, the compositor uses the surface's format, and CEF's `max_frame_rate` is read from
   the window's monitor. Step 4/5 windows make their own window + surface on the process device.
2. **The internal-page chain** (`engine.set_internal_pages`) **stays in `open`**: it includes
   `home.service()` and `reading.engine_pages()`, and `HomePage`/`ReadingUi` are still built with
   the window (their start-page/translation services must be split out in step 2).
3. **Startup order:** process blocks keep their order among themselves, window blocks too; only
   the blocks moved out of the window part now run before `Ui::new` instead of between the UI
   pieces. Window construction has no effect outside the window, so the externally visible
   order (files, sockets, CEF, logs) is unchanged. The `AXION_TRACE_NEWWINDOW` marks are the same
   set; `new.vault` now comes right after `new.downloads_page_script` (before `new.ui`).
   `update_check_at` and the memory monitor's first tick are taken ~30 ms earlier.
4. **Log target:** the lines logged from the moved code print the target
   `axion::browser::process` instead of `axion::browser` (the target is the module path). Message,
   level, fields and order are unchanged, and `RUST_LOG=axion::browser=…` still covers them.
5. Session restore, onboarding, `adopt_at_startup`, the first tabs, `show_account` and the other
   post-init calls stay in `open` (they are `Browser` methods); in step 6 session restore must
   run only for the first window of the process.

Verification: `cargo test -p axion-app -- --test-threads 1` 1003 tests (1000 passed, 3 ignored)
before and after; clippy `-D warnings` and fmt clean. Captures on X11/NVIDIA with throwaway dirs
(start page x5, local video page x3, `--open=settings` x3 per binary): the startup log sequence
(INFO/WARN/ERROR until "first frame presented", timestamps/pids/ids stripped, target normalised,
background-thread lines excluded: worker DB opens, list updates, TPM) is identical in all 11 run
pairs; the video captures are pixel-identical. Main-to-first-frame median (ms), before / after:
start page 537 / 531, video 535 / 514, Settings 530 / 526 (noise).

### `Browser` fields by owner (work list for step 2)

P = process state, built by `Process::start` today: step 2 turns it into a shared handle
(`Rc`/`Rc<RefCell>`/`Arc`) under the same field name. S = shared later: built by `open` today, but
holds account data every window must see the same way (needs a process part + a window part, or
a handle). W = window state, stays per `Browser`. 262 fields.

**P (48):** `device`, `queue`, `instance`, `adapter` (the process GPU); `engine` (becomes
`WindowEngine`); `accounts`, `account_id`, `config` (each window a copy, process the writer),
`keymap`, `paths`, `profile_dir`, `watcher`, `config_dirty_since`, `last_saved_config` (config
saving: one writer); `launches` (instance inbox), `link_window`, `window_profile`, `window_sync`,
`handoff_dir` (removed in step 7 with the process-per-window path); `store`, `list_worker`,
`suggest_worker`, `shields`, `filter_status`, `safe`, `safe_status`, `net`, `downloads`,
`extensions`, `passwords`, `passkeys`, `media_service`, `internal`, `updater`, `update_check_at`,
`update_progress_at`, `update_progress_tick`, `update_phase`, `mpris`, `download_notice`, `memory`,
`lifecycle_checked` (one planner over all windows), `hardware_status`, `importer`, `exchanger`,
`sync`, `default_browser`, `muted_sites`.

**P, bookkeeping that becomes process-wide in step 6 (session, quit, relaunch) (14):**
`saved_session`, `session_checked`, `session_guard`, `session_fetch`, `session_retry_at`,
`session_rounds`, `session_waker`, `session_dumped` (one session with a window list),
`exit_flushed`, `shutdown_guard`, `quit_at`, `relaunch`, `renderer_reloads` (per view: follows the
view, keep it with the engine), `now_playing` (MPRIS/Now Playing pick over all windows).

**S (26):** `favicons` (cache + textures; `set_dark` per window), `home` (backgrounds library and
the `axion://home` service), `home_thumbnails`, `backgrounds_listed`, `reading` (translation
backends + models are process, popovers are window), `permissions` (decisions are process, prompt
is window), `site_prefs`, `site_zoom`, `playlist` (data; `playlist_ui` is W), `avatars` (texture
cache), `svg_icons`, `now_art` (artwork store), `lock` and `account_unlocked` (account unlock
state: one per process, every window follows), `autofill` (per-view form state follows the view,
popup/prompt are window), `page_colors` (per view colour), `replays` (per view), `page_ime` (per
view field state), `dialogs` (page dialogs are per view and HTTPS state is process; the popovers
are window), `desktop_theme`, `desktop_dark`, `clipboard`, `clipboard_reader`, `page_reads`
(page clipboard reads are per view), `bookmarks_changed` (a change must reach every window),
`engine_icons`.

**W (174):** `window`, `surface`, `surface_config`, `compositor`, `kit`, `kit_view`,
`kit_window_active`, `kit_ime_allowed`, `ime_area`, `toolbar_ui`, `address_typed`,
`kit_address_seen_focus`, `bar_drag`, `sidebar_drag`, `bar_drag_out`, `bar_settling`,
`toolbar_edit`, `tab_hold`, `kit_images`, `file_icons`, `sidebar_images`, `under`, `ui`, `chrome`,
`overview`, `suggestions`, `next_blocked_download`, `popovers`, `circuit_open`,
`circuit_refreshed`, `chip_shown`, `conf_chooser`, `downloads_ui`, `ext_popup`, `ext_popup_card`,
`extensions_details`, `extensions_confirm_remove`, `dropdown`, `select_list`, `web_select`,
`update_alert`, `print_dialog`, `shot`, `snap`, `gpu_confirm`, `sheet_delete_confirm`,
`about_icon`, `app_icon`, `tooltip`, `link_preview`, `panel_query`, `find`, `palette`,
`search_panel`, `panel_generation`, `search_sent`, `file_drop`, `drag_out`, `touch`,
`drag_out_tries`, `drag_out_tried_at`, `pointer_probe`, `file_drag_at`, `field_paste`,
`paste_and_go`, `player`, `player_cover_shown`, `page_fs`, `auto_pip_last`, `now_art_registered`,
`playlist_ui`, `start_ui`, `capture_frame`, `probe`, `click_probe`, `captured_frames`, `pip`,
`doc_pip`, `now_tick_at`, `now_pick_logged`, `site_click`, `pause_check`, `frame_stats`,
`settings`, `passwords_panel`, `history_sheet`, `suggest_generation`, `completion_wanted`,
`list_generation`, `list_keep_scroll`, `history_clear`, `menu_target`, `panel_urls`, `panel`,
`last_frame`, `tabs`, `parked`, `private_mode`, `add_account`, `group_sheet`, `context_group`,
`onboarding`, `photo_chooser`, `new_account_photo`, `lock_screen`, `lock_shown`, `pending_move`,
`sidebar_before`, `tab_drag`, `close_burst`, `context_menus`, `context_tab`, `page_context`,
`copy_image`, `load_hold`, `handoff_out`, `handoff_aid_at`, `adopt_pending`, `reveal_pending`,
`capture_at_reveal`, `private_window`, `last_adopted`, `drag_waker`, `window_state`,
`window_state_dirty`, `dark`, `modifiers`, `pointer`, `pointer_captured_by_ui`, `pointer_on_page`,
`clicks`, `frame`, `page_cursor`, `tabs_changed`, `layout_size`, `capture`, `window_tint`,
`bar_tint`, `overview_at`, `overview_flips`, `address_at`, `open_at`, `password_icons`, `sweep`,
`wheel_frames`, `fullscreen_reveal_at`, `resize_bench`, `shown_fingerprint`, `shown_textures`,
`page_view`, `overview_views`, `playlist_views`, `shown_layers`, `idle_redraw_at`,
`kit_focus_after_build`, `idle_skips`, `player_pointer_hidden`, `frame_interval`, `refresh_watch`,
`frames_skipped`, `frames_presented`, `pumped_page_frames`, `pending_window_size`, `page_pacer`,
`shown_size`, `paced_view`, `background_resize`, `resize_log`, `resize_log_enabled`,
`resize_counters`, `frame_times`, `perf_log`, `present_mode`, `revealed_trace`.

Notes for step 2: `Downloads::on_quit`, `restore_session`, `save_session_if_due` and
`flush_for_exit` use P fields from window methods (move them onto the process when several
windows exist). `settings` holds a copy of `hardware_status`. `handoff_*`, `load_hold`,
`window_sync`, `window_profile`, `link_window` disappear in step 7.

### Statics and thread-locals

Per window in meaning, per thread in fact (step 2 moves them into the window's state):

- `browser/screens/toolbar.rs`: `PILLS` (the pill keys the toolbar built last, the popovers'
  anchors) and `FIELD` (the address field's animation memo).
- `axion-kit/src/controls/editor.rs`: `SESSIONS` (text editing sessions of the kit's fields; two
  windows would share undo/selection sessions by key).
- `crate::desktop_icon::SHARED.first_frame` ("first presented frame": per process is fine, it only
  delays icon writes).

Process-wide and fine to share: `axion-kit` editor `EDIT_KEYS` (keymap for fields), engine
`cef/fetch.rs` `READY`/`NEXT`/`ACTIVE`, `cef/request.rs` `SEND_DNT`/`SEND_GPC`/`LOGINS`/`CHALLENGES`,
`cef/dialogs.rs` `NEXT_ID`/`STORE` (keyed by view), `cef/devtools_call.rs` `OBSERVED` (keyed by
view), `drm.rs` `LAST`/`CODECS`, compositor icon `REGISTRY`, glass `RENDERERS_BUILT` (a counter),
`axion-i18n` `CURRENT`/`GENERATION`/`CATALOGS`, `home.rs` `page_translations` `CACHE`,
`settings/schema.rs` `KEYS`/`PANES`, `autofill.rs` `NONCE`, `passkeys` `KEY`, `shutdown.rs`
`CLOSE_REQUESTED`, `stall.rs`, `nwtrace.rs`, `pip.rs` `ONCE`, `axion-net` tor `ONCE`/`NEXT`.
Test-only: `downloads.rs` `TRASHED`/`LAUNCHED`, `axion-kit` `ON`/`COUNT` (allocation counter).

## Step 2 done: shared handles, same names (2026-12-13)

The process state is shareable between windows; there is still one window and no behaviour
change. Code: `crates/axion-app/src/browser/` `process.rs` (module docs), `shared.rs`,
`window_engine.rs`, `config_hub.rs`, `process_work.rs`. Commits, one concern each: engine
wrapper + `Process` kept alive; store/workers/Shields/Safe Browsing/muted sites; the other
services; settings hub + GPU/profile/inbox; home/reading split; thread-locals; process work.

What changed:

- **`Process` lives for the whole run.** `Process::start` returns `(Process, Startup)`: the
  `Process` (held as `Rc<Process>` in `Browser::process`) owns every process service, `Startup`
  only what the first window takes once (`accounts_file`, `config_file`, the first `keymap` (its
  conflict warnings are logged once, at the old place) and `FirstWindow`). `Browser::new` is
  `Process::start` + `Browser::open(&Rc<Process>, Startup, Options)`.
- **Handle types** (`shared.rs`): `Handle<T>` (an `Rc<T>` that derefs: services with `&self`
  methods, so `self.shields.policy()` reads as before), `Shared<T>` (an `Rc<RefCell<T>>`:
  `self.downloads.borrow_mut().update(..)`; a conflicting borrow panics naming the handle and,
  in debug builds, where the outstanding mutable borrow was taken), `StoreHandle` (the database:
  `Rc<OnceCell<Store>>`, set once by the late session read). Borrows last one statement:
  `if let`/`match`/`for` scrutinees that held a borrow over their body were hoisted into locals
  (`let got = ...;`), and `Process::is_free()` is asserted at the start of every pump (debug).
  The compiler rejects a borrow held across a `&mut self` call; the audit for the remaining
  case (two borrows of one cell in one statement, or a guard held across a `&self` call) found
  none: the few explicit guards (`autofill.rs`, `screens.rs` kit frame, `default_browser.rs`,
  `window_sync.rs`) end before any call back into the window.
- **`WindowEngine`** (`window_engine.rs`): `Browser::engine` forwards every `Engine` method
  (and the `CefEngine` ones the window uses: `counters`, `frame_rate`, `is_accelerated`,
  `frame_memory`, `shutdown`, `set_close_timeout`) to the process's `Shared<CefEngine>`, one
  borrow per call (nothing the engine does calls back into a window). It registers the views it
  creates (`create_view`, `create_discarded_view`) and the popups their pages open
  (`PopupOpened`: the opener's window) in the process's **`ViewOwners`** (`ViewId -> WindowId`),
  and removes them on `close_view`. `WindowId` is the window's number in its process;
  `Browser::window_id()`. Events are still delivered as before (step 3).
- **`ConfigHub`** (`config_hub.rs`), the single writer of `config.toml`: each window keeps its
  `config` copy and marks it dirty as before; saving publishes the copy to the hub (generation
  + 1) and the hub writes it (`last_saved_config` and the watcher moved into the hub). The hub
  polls the watcher (hand edits: `Change::Reloaded`; an old `keymap.toml`: `Change::Keymap`) and
  every window applies changes newer than its `config_seen` generation through the old reload
  path (`apply_config_changes`). A change made in window A thus reaches window B at B's next
  frame. The process's own changes (the old background image migration) mark the hub dirty and
  are written by the process work after `CONFIG_SAVE_DELAY` (and at the quit).
- **Home and reader split**: `Process::start` moves an old background image into the
  backgrounds (`HomePage::migrate_legacy`), makes the start page's `HomeService` and the
  translation `ModelStore`, and gives the engine the chain of internal pages (hub, start page,
  media view, network pages, translation engine page) **once**. A window's `HomePage` is built on
  the process's service (`HomePage::with_service`) and its `ReadingUi` on the process's model
  store, so `Browser::open` registers nothing with the engine.
- **Process work** (`process_work.rs`): the first window claims the driver role
  (`Process::claim_driver`); the single-instance inbox, the hub's save/poll, the lifecycle
  planner, the session read and save, MPRIS commands, the failed-downloads notice and the
  session restore at the start run only where `Browser::drives_process()`. The first update
  check's time is a process `Cell`.
- **Thread-locals**: `axion-kit`'s `Ui` owns a `UiContext` with the text fields' editing
  sessions (were the thread-local `SESSIONS`) and app memos (`Ui::memo::<T>()` /
  `memo_ref`); the toolbar's `PILLS` and `FIELD` are a `ToolbarMemo` in the window's kit `Ui`.
  `editor::selection_of/preedit_of/set_text_selecting` and `popovers::button_paths` take the
  `Ui`. `EDIT_KEYS` stays per thread (it is the keymap's).
- `axion-store`: the session and playlist writes take `&self` (`unchecked_transaction`, as the
  other writes did). `ShieldsState` counts blocked requests through a `Cell` (`&self`).

Final classification (the step 1 table, updated; field names unchanged):

- **Process, by handle or clone in each window (P):** GPU `device`, `queue`, `instance`,
  `adapter` (clones of the process's); `engine` (`WindowEngine`); `account_id`, `profile_dir`,
  `window_profile`, `handoff_dir` (clones: fixed for the process's life); `paths` (`Handle`);
  `config` (window copy + `ConfigHub`), `keymap` (derived from the copy), `config_dirty_since`
  (the window's unsaved edits), `config_seen` (new); `launches` (`Shared<Option<Inbox>>`);
  `store` (`StoreHandle`); `list_worker`, `suggest_worker` (`Option<Handle<_>>`); `shields`
  (`Handle`); `safe`, `media_service` (`Arc`); `muted_sites`, `downloads`, `extensions`, `net`,
  `passwords`, `passkeys`, `updater`, `importer`, `exchanger`, `sync`, `default_browser`,
  `accounts`, `internal`, `hardware_status` (`Shared`); `mpris`, `window_sync`
  (`Option<Shared<_>>`); `memory` (`Handle`); `https_state` (its own shared handle); first
  update check time, home service, translation models, view owners, driver (process only).
- **Process bookkeeping still in the window, run by the driver** (moves to the `App` in step 4,
  becomes per process with a window list in step 6): `saved_session`, `session_*`,
  `exit_flushed`, `shutdown_guard`, `quit_at`, `relaunch`, `lifecycle_checked`,
  `update_progress_*`, `update_phase`, `filter_status`, `safe_status`, `download_notice`,
  `now_playing`, `renderer_reloads`.
- **Per view, follows its view when step 3 moves views** (window state today, moved with the
  view by `adopt_view`): `page_colors`, `page_ime`, `replays`, `autofill` (form state per view;
  popup/prompt are window), `dialogs` (per-view dialogs; the HTTPS state is the process's),
  `page_reads`, `reading` pages (`ReadingUi::pages`), `playlist.pending`.
- **Shared later, still per window** (account data; each window builds its own today and they
  stay in step only through the store, to be made process handles in step 6): `favicons`
  (cache + textures, `set_dark` per window), `permissions` (decisions; the prompt is window),
  `site_prefs`, `site_zoom`, `playlist` (data), `avatars`, `svg_icons`, `now_art`, `lock` and
  `account_unlocked`, `bookmarks_changed` (needs a process generation), `engine_icons`, the
  translation backends inside `ReadingUi` (`local` helper view, `endpoint`, `models` manager),
  the start page's weather/city fetches (`start_ui.widgets`) and background thumbnails
  (`HomePage::thumbs`), `desktop_theme`/`desktop_dark` (one watcher per window),
  `clipboard`/`clipboard_reader`.
- **Window (W):** the 174 fields of the step 1 list, unchanged.

Deviations and notes:

1. `Startup` keeps the first window's `keymap`, so its conflict warnings are logged at the same
   place as before; a later window calls `load_keymap` on its own copy.
2. The nwtrace mark `new.internal_pages` moved into `Process::start` with the registration
   (after `new.vault`); `new.home` stays in `open`. The old background migration runs during
   the process start (before the window's UI) and is written by the process ~250 ms later, as
   the window did; nothing else moved in time.
3. `Browser` drops its handles in field order only on a panic unwind (`quit()` still forgets
   the window); the process's services then drop with the last handle (the `process` field).
4. Shared workers (`list_worker`, `suggest_worker`, `importer`, `updater`, `downloads`, ...)
   are polled by the window that owns the call today; with two windows each poll would take
   the answers meant for the other. Step 3/4 must route them (answers carry a generation or
   channel today: add the window id) or poll them once per iteration from the process work.

Verification (release, X11/NVIDIA, throwaway profile/config/device-key dirs, throwaway
`XDG_DATA_HOME`, private `XDG_RUNTIME_DIR` (0700), `general.desktop_integration = false`,
`AXION_MONITOR=DP-3 AXION_NO_FOCUS=1 AXION_CHROMIUM_SWITCHES=mute-audio,password-store=basic`,
old and new binary alternating, one instance at a time):

- Tests: `cargo test -p axion-app -- --test-threads 1` 1007 passed, 3 ignored (1000 + 7 new:
  handles, view owners, config hub); `axion-store` 68 passed; `axion-kit` lib 138 passed +
  1 new (per-`Ui` memos/sessions), integration 52 passed; the kit's
  `lint::no_numeric_literals_in_builder_calls_in_axion_app` fails before and after (four
  `Msg::Confirm(0)` in `passkey_prompt.rs`, not touched). Clippy `-D warnings` and fmt clean.
- Log sequence (INFO/WARN/ERROR, timestamps/pids/ids/paths/numbers stripped, target
  normalised, background-thread lines dropped): identical up to "first frame presented" and for
  the whole run in every pair: start page x5, local video page x3, `--open=settings` x3, a
  download from a local server (file saved in both), tab groups across a restart (`groups=1`
  back in both), kill -9 after the session debounce (the group and tabs come back in both).
  Video captures are pixel-identical; Settings differs only in the random start page landscape
  behind the sheet (as between two runs of one binary).
- `AXION_TRACE_NEWWINDOW` main-to-first-frame, start page, median of 5: 533.6 ms (before) /
  532.7 ms (after); an earlier round 529.8 / 505.6. Noise.
- Shutdown bench (`tools/shutdown-bench`, 5 runs): median exit 182 ms (before) / 127 ms
  (after), limit 450, no orphans.

What step 3 needs:

- Route `pump`'s events by owner: `WindowEngine::pump` today returns every event; make the
  process pump once per loop iteration (`Process::pump`), split events by
  `ViewOwners::owner(view)` (view-less ones: downloads, `ProfileCookies`, `SiteData` ... to the process/driver), and give each window its queue. DevTools
  windows have no owner (Chromium's own windows).
- `WindowEngine::adopt_view(view)`: `ViewOwners::insert(view, self.window)` + `resize` +
  screen info; move the per-view state listed above with it (a `ViewState` bundle out of
  the source window: page colour, IME, autofill form, replays, dialogs, reader page tools,
  playlist pending) and the `Tab` struct.
- Shared polls (note 4) and the "shared later" caches before a second window exists.
- `Browser::open` for a second window: its own winit window + surface on the process device
  (the `FirstWindow` part), `process.config_hub.config()` as its copy, `load_keymap`, no
  `restore_session`, no driver role.

## Step 3 done: windows in the process, behind `window.in_process` (2026-12-13)

Plan steps 3 and 4 and the core of 5 in one go, behind a switch that is **off by default**
(`[window] in_process = false`): with it off every window is still a process of its own and the
behaviour is the old one (same code path, same log lines; checked against a start-page run of the
main binary: the INFO/WARN sequence matches up to the step 1 log-target change and the
background threads' order). Step 5 flips the default. Code: `crates/axion-app/src/main.rs`
(`App`), `browser/windows.rs` (module docs: the whole flow), `browser/shared.rs` (`ViewOwners`
routing), `browser/window_engine.rs` (`pump`), `browser/process.rs` (`Process::open_window`),
`worker_port.rs`. Commits: event routing; windows in the process; last-tab fix and test aids.

What changed:

- **Engine events are routed by owner.** `EngineEvent::view()` (axion-engine) names the view
  an event is about (the opener for `NewViewRequested`/`PopupOpened`, none for downloads,
  `ProfileCookies`, `SiteData`). The driver window drains the engine once per loop iteration
  (`WindowEngine::pump`; the `App` pumps the driver first) and `ViewOwners::route` sorts every
  event into its owner window's queue; view-less events and views without an owner (DevTools,
  closed views) go to the driver; a popup is registered for its opener's window; a closed view
  leaves the table with its `Closed` event (which still reaches the window that had it). Each
  window's existing event loop (`pump_engine`) now takes its queue instead of the whole drain.
  This is the plan's `Process::pump` in effect (one drain per iteration, one place), kept inside
  the driver's pump so one window behaves exactly as before. Unit tests for the table.
- **`App` holds the windows** (`Vec<Browser>`): window events by winit `WindowId` (main window,
  PiP, Document PiP), `about_to_wait` ticks every window (driver first) and sleeps until the
  earliest wakeup of all (any window that wants to run at once makes the loop poll). Exit rules:
  the last window closing, Quit (`quit_app`), an account switch or update relaunch quit the
  process (every window hides, the driver quits as before: `flush_for_exit` once, CEF shuts
  down once); any other window close (its close button, Close Window, its last tab moved or
  closed, `--quit-after`) closes only that window (`Browser::close_window`): its settings are
  published, its playlist positions flushed, every view it owns closed, its `ViewOwners`
  entries and worker answers forgotten, and the window dropped (surface, compositor, UI). When
  the driver closes, the next window takes the role with the session bookkeeping
  (`saved_session`, the session guard, the late read in flight, retries, recovery dump state,
  the link window, the download notice, lifecycle tick, `window.toml` state).
- **New windows in the process** (`window.in_process = true`): Open Tab in New Window, New
  Window, New Private Window and launches that ask for a window (`launch_new_window`,
  `launch_empty_new_window` through the instance inbox) push a `WindowRequest`; the loop opens
  it in the same iteration (`Browser::open_requested`): `Process::open_window` makes the winit
  window (same attributes, app id `axion`, custom decorations, transparency, icon; size and
  place from the source as the process path did: `new_window_size`, `offset_place`, maximized
  where it was) and its surface on the process's instance/adapter/device (format and alpha
  picked as for the first window, `AutoVsync`), then `Browser::open` builds the window on the
  shared process with a settings copy from the `ConfigHub`, its own keymap, its own UI trees,
  compositor and kit host; it is not the driver and restores no session.
- **Moving a tab (`adopt_view`)**: `detach_tab` in the source takes the `Tab` out
  (`Tabs::take`: no "reopen closed tab" entry), ends PiP / page fullscreen / Find for it, moves
  the per-view state (page colour, page IME, autofill forms, reader tools, dialogs' clicked
  through certificates and flood guard, history replay, start page URL, renderer reload stamp,
  playlist pending/sniffed/tracked) to the target and fixes the source's selection without
  hiding the moved view; `adopt_moved_tab` in the target registers the view for it, inserts
  the tab and runs the usual "active tab changed" path, which unhides the view, resizes it to
  the new window's page rect and scale (`WasResized` + `NotifyScreenInfoChanged`) and focuses
  it, then asks for a frame. No reload: the renderer, video position, form contents, scroll and
  JS state stay. The source closes when the tab was its only one. Private tabs move into a
  private window. **Page textures are not copied:** a page frame is a `wgpu::Texture` on the
  process's one device (dmabuf import and software upload alike), the engine hands it out per
  view (`engine.frame(view)`), and every window's compositor makes its own view/bind group of
  it, so the new window draws the tab's last frame in its first present (stretched for the one
  or two frames until Chromium sends one at the new size). The grow-from-the-tab spring is not
  done (step 5).
- **Shared polls**: the list and suggestion workers answer the window that asked: each window
  holds a port (`ListPort`/`SuggestPort`), its requests carry the window in the top bits of the
  generation (`worker_port::tag`; window 0's generations are unchanged), the workers keep the
  newest request per window (and channel), and the polling port keeps other windows' answers for
  them. Services whose answers belong to a user action (downloads' events, extensions, importer,
  export, folder sync, updater, default-browser check, passkeys) are polled by one window per
  iteration: the one the user focused last, else the driver (`Browser::polls_services`); their
  settings changes reach the other windows through the hub. The driver alone hands the engine
  the preferences, sites' choices and remembered permissions, polls the network route and the
  window-process cookie sync, and runs the vault's clipboard timer.
- **Account caches** (the minimal safe set): **site permissions** (`SitePermissions`: decisions
  and per-view permission state, so it follows a moved view by itself) and **site zoom** are
  process handles (`Process::site_permissions`, `site_zoom`); the sites' own settings rows are
  re-read when another window changed them (`Process::site_rows` generation); the lock state
  already followed the shared vault (`sync_account_lock`). Per window and fine that way: pure
  caches that fill themselves (favicons from disk, avatars, svg icons, now-playing art), the
  desktop theme watcher, the clipboard, translation helper views and the start page's weather
  and thumbnail workers. A second window's playlist only reads the list (the driver owns the
  running downloads' reset at the start).
- **Test aids** (for windows opened in the process): `AXION_INPROC_CAPTURE=png`
  (+`_AFTER_MS`, the process keeps running), `AXION_INPROC_OPEN=steps` (+`_AFTER_MS`, the
  `--open` steps, plus `toggle-background-links` which flips a setting as its switch does),
  `AXION_INPROC_QUIT_AFTER_MS`, `AXION_INPROC_TYPE_PROBE`. New nwtrace marks: `inproc.requested`,
  `inproc.open`, `inproc.window_created`, `inproc.surface_configured`, `inproc.window_built`,
  `inproc.adopted`; "done" is `adopt.first_frame_after_reveal` (the new window's first present).

### Measurements (release, switch on, median of 5, ms since the click)

Throwaway profile/config/device key/`XDG_DATA_HOME`, private `XDG_RUNTIME_DIR`,
`desktop_integration = false`, `AXION_NO_FOCUS=1`, mute-audio; a local video page (two tabs, the
playing video moves).

| Stage (since click) | X11 NVIDIA | Wayland NVIDIA (GPU frames) | Wayland Radeon |
|---|---:|---:|---:|
| winit window created | 0.6 | 10.6 | 11.0 |
| surface configured | 41.7 | 15.1 | 13.4 |
| UI + fonts (`new.ui`) | 49.9 | 23.2 | 21.7 |
| compositor | 54.3 | 28.0 | 25.4 |
| chrome, sheets, kit host | 79.7 | 54.0 | 51.8 |
| window built + tab adopted | 80.6 | 54.9 | 52.8 |
| **first frame with the page** | **100.8** | **75.3** | **74.2** |
| runs | 92.7-105.8 | 67.5-76.0 | 65.7-76.3 |

Old process path in the same setup (switch off): 623 ms (one run, X11 NVIDIA). Target 100 ms:
met on Wayland with ~25 ms margin, at the line on X11 (the X11 swapchain costs ~40 ms there;
the process path measured 25 ms for it on an idle machine). What is left of the time: ~26 ms to
build the chrome, sheets and kit host per window (fonts, glass pipelines, chrome tree: shared
pipelines/fonts would save ~15-20), and ~20 ms from the adoption to the first present (one loop
iteration with layout of a fresh UI).

### Test evidence (switch on, X11 NVIDIA unless noted)

- Video moved while playing: the page's title (`currentTime`, a per-load counter in
  `sessionStorage`, an input's value) went `t=4.4 ... t=4.9 ... t=18.9` across the move, always
  `loads=1` (no reload); also on Wayland NVIDIA with GPU frames (dmabuf path).
- Typing in the second window: the typing probe typed `hello` into the moved page's field; the
  title showed `f=hello` and the capture shows it.
- Settings in the second window (`toggle-background-links`) -> the first window logged
  `applying settings changed in another window window=0 generation=1` 250 ms later.
- First window closed (`--quit-after`) while the second stayed: `closing a window window=0`,
  `the process's work moves to another window from=0 to=1`, the process went on (video still
  advancing); the last window closed -> `shut down ms=38` (limit 450); restart restored the
  moved tab (`session restored tabs=1`: the new driver's session).
- `kill -9` with both windows open, after the session debounce: restart restored the driver's
  tab (the other window's tab is lost: step 6).
- Captures of both windows (`--capture` for the first, `AXION_INPROC_CAPTURE` for the second):
  layouts correct, no overlap, the second shows the moved video page at full size.
- Switch off: Open Tab in New Window still spawns the window process and hands the tab off
  (623 ms), tests: axion-app 1028 passed (3 ignored), axion-kit 139 + integration, axion-config
  105; clippy `-D warnings` and fmt clean.

### Known gaps and risks (for steps 4-7)

- **Frame pacing**: every surface is `AutoVsync` (Fifo); a window's acquire can block the loop
  for up to a refresh when its swapchain is full. With both windows on one monitor this paces
  the loop at the refresh as before; windows on monitors with different rates, or a hidden
  window whose present blocks, are not handled yet (Mailbox per window, or acquire with a
  timeout).
- **Session**: the driver's tabs only (a non-driver window never writes it); a crash loses the
  other windows' tabs. Step 6: a window list.
- **Memory budget / lifecycle planner**: the driver's tabs only. Step 6: one planner.
- The engine-wide frame rate follows the last window that set it (monitor refresh, Energy
  Saver); `set_color_scheme` likewise.
- Not moved with a tab: pending page dialogs, page clipboard reads, an open autofill popup or
  permission prompt (they stay with/close in the source), private tabs' favicons (not on disk).
- Search Everything's open-tabs source is replaced by each window's own list (last writer
  wins). Two windows with unsaved settings edits at once: the later one's copy wins (the earlier
  window's unsaved edit is overwritten when it applies the other's). The shared "link window"
  for fullscreen links, focus raise of a window opened for a launch, and the X11 offset/Wayland
  spring placement are step 6. Window state (`window.toml`) is the driver's.
- Captures of a minimized second window on native Wayland are not taken (no frame callbacks
  for a minimized surface); captures work on X11.
- One process for all windows: a panic takes every window down (as planned).

## Steps 4 and 5 done: robust windows, on by default (2026-12-13)

`window.in_process` is **on by default**; `false` keeps the process-per-window path (spawned
window process, hand-off record, cookie sync) as the fallback for one release (checked: Open Tab
in New Window with the switch off still spawns the window process and hands the tab off).
Settings > Advanced > Performance > "Open windows in the same process (faster)" ("Fenster im
selben Prozess öffnen (schneller)"). Nothing to migrate; CHANGELOG entry under Unreleased.
Nothing was removed (step 7). Commits, one concern each, on top of 8ee554f.

What changed, by point of the step 4/5 brief:

- **(a) Frame pacing.** Present mode stays `AutoVsync` per surface (FifoRelaxed where the
  surface has it, else Fifo): Mailbox was not taken because on X11 nothing but Fifo's wait
  paces a window (no frame callbacks), and software pacing on Mailbox loses the refresh phase
  (video judder). Instead, with more than one window in the loop, a window that its display
  server does not pace (X11; detected from its raw window handle) draws its next frame no
  sooner than `ui.multi_window_pace` (0.9, 0 = off) of **its own monitor's** refresh after its
  last frame **got its swapchain image** (`frame_rate::shared_loop_due`, `Browser::redraw_at`,
  `Browser::paced_until`). With Fifo the image is freed at the display's refresh, so this keeps
  each window in phase with its own display and its acquire waits at most the remaining tenth
  of a refresh; a window on a 144 Hz monitor is due sooner than one on 60 Hz. Wayland windows
  stay paced by their frame callbacks (winit only delivers `RedrawRequested` after one), and a
  hidden Wayland window gets none, so it never blocks. One window: unchanged (Fifo's wait paces
  it as before). Idle windows sleep as before (unchanged-frame skip, idle interval). Every
  window writes its own `AXION_PERF_LOG` line (`window=N`).
- **(b) Per-window engine settings.** `Engine::set_view_display(view, ViewDisplay { frame_rate,
  dark })`: a view's own page frame rate (`SetWindowlessFrameRate`) and colour scheme (DevTools
  emulation), stored in the view's geometry (a popup starts with its opener's; re-created and
  restored views keep it). `WindowEngine` holds its window's values and applies them to every
  view it owns whenever `set_frame_rate`/`set_color_scheme` change them (monitor refresh,
  Energy Saver, scheme) and to every view it creates or adopts (`WindowEngine::adopt_view`);
  only the driver also sets the engine-wide values (DevTools, the profile's own scheme). Screen
  info (scale) was already per view (`ViewGeometry::scale`, `resize` on adoption).
- **(c) What moves with a tab.** Queued page dialogs (alert, confirm, prompt, beforeunload,
  HTTP logins, certificate errors, client certificates) and open file choosers move to the
  target and show there once the tab is shown (the source's sheet closes); login retry counts
  too. The window's screen picks and clipboard-read questions for the view move; the
  permission requests themselves are the process's (`SitePermissions`), so the prompt
  re-opens in the target. The autofill Save/verify prompt and a pending submit move; an open
  fill popup closes (it hangs off a field), the vault's login prompt for it closes. Page
  clipboard reads in flight go to the target's reader (answered by view, so they still
  arrive when the source closes). A private tab's site icon (never on disk) is copied into the
  target's cache (`Favicons::share_site`; same GPU device, no upload).
- **(d) Search across windows.** Every window publishes its tabs to the process
  (`ViewOwners::publish_tabs`, on every tab change; dropped when the window closes). Search
  Everything and the address field's Open Tabs list the other windows' tabs of the same kind
  (private with private) with the detail "In Another Window"; the shared index is told right
  before each question, so each window's list is its own. Choosing one pushes
  `WindowRequest::ShowTab`; the loop finds the owning window, which selects the tab (switching
  private/normal group if needed) and raises itself. The palette has no tab list; the tab
  overview's search stays per window (as Safari's).
- **(e) Settings merged by key.** A window publishes its copy with the settings its edits
  started from (`config_base`); the hub applies only the keys it changed onto the process's
  settings (`config_hub::merge_edits`: a three-way merge over the TOML tree, removed keys
  included; lists are values; an invalid result falls back to the window's copy). A window
  with unsaved edits that sees another window's change rebases its edits onto it instead of
  being overwritten. If a merge brought in another window's keys, the publishing window applies
  the result through the reload path. Same key edited in both: the later save wins.
- **(f) Placement, focus, raise.** A new window cascades from its source
  (`tabs.new_window_offset`), kept on the source's monitor (X11; on Wayland the compositor
  places it). A window the user opened takes the focus: `focus_window` (X11) and, on Wayland,
  an xdg-activation token the focused source asks for (`request_activation_token`; the token
  arrives as `ActivationTokenDone` and the new window raises itself with it). A launch's own
  token goes into the new window's attributes (`with_activation_token`). Launches go to the
  window used last (`ViewOwners::services_window`): their links open there and it is raised
  with the launcher's token; a `--new-window` launch (the desktop's New Window action) is now a
  window request to the running process instead of a window process of its own
  (`--private-window` still spawns one until step 6).
  KWin (2026-12-15, checked in a nested `kwin_wayland --virtual` 6.8.4): a forwarded token
  activates the running window (`wl_keyboard.enter` 3 ms after `activate`), and KDE's
  `xdg-open` -> `kde-open` -> KIO chain passes the calling app's token on. Many launchers
  have none (XWayland apps such as Discord, terminals), and KWin refuses tokens without an input
  serial or older than the user's last input; then the window only gets attention. On Plasma
  `window.raise_via_kwin` (default on) asks KWin with a one-shot KWin script instead: at once
  without a token, or when the focus has not come `window.raise_check_ms` after activating
  with one. `window.raise_on_external_link = false` leaves the window where it is.
- **(g) `window.toml` per window.** Each window has a place (`ViewOwners::take_slot`, lowest
  free, released on close) and saves its geometry to `window.toml` (place 0) or
  `window-N.toml` (place N-1; `WindowState::path_of_slot`). The first window restores
  `window.toml`; new windows cascade (panels from the account's `window.toml`). A window saves
  when it closes. If the first window closes before another, `window.toml` keeps the closed
  window's geometry (the next start opens there).
- **(h) Opening animation.** The new window starts with the moved page picture where the page
  was on the screen (X11: from the source's inner position and page rect and the new window's
  requested position; Wayland: from `motion.scale_transition_from` of its page area) and
  springs it into its page area (`motion.window_grow`, 0.26 s, critically damped: lands in
  about 0.22 s) while the bars fade in under a ground-coloured cover
  (`motion.window_grow_chrome`, 0.2 s). The page layers move into the planes above the kit
  for the animation (`windows::GrowIn`, `Browser::grow_frame`); the clock starts at the first
  drawn frame, so that frame shows the picture exactly where it was. Off under Reduce Motion.
  The source removes the tab in the same loop iteration (its tab strip's own layout spring).
  Fix found by the captures: a new window used to start a desktop-theme watcher of its own,
  so its first frame had the light scheme for one frame; the process now has one watcher
  (`Process::desktop_theme`) and a new window knows the scheme at once.
- **(i)** Default on, settings row, German string, CHANGELOG (above).
- **(j)** Nothing removed.
- Also: every window runs the tab lifecycle planner on its own tabs against the process's
  memory use (before only the driver's tabs were frozen/unloaded; each window process used to
  plan its own, so this keeps that behaviour until one planner in step 6).

### Measurements (release, throwaway dirs, `AXION_NO_FOCUS=1`, mute-audio, local pages)

"Open Tab in New Window" until the new window's first frame (`adopt.first_frame_after_reveal`,
ms since the click), a local video page moving (two tabs), switch on by default:

| | runs | median |
|---|---|---:|
| Wayland NVIDIA (GPU frames) | 77.5, 83.0, 79.5, 78.4, 77.3 | **78.4** |
| Wayland Radeon (`AXION_GPU=low`, 3 runs) | 80.9, 79.0, 80.7 | **80.7** |
| X11 NVIDIA | 116.7, 111.7, 105.9, 94.7, 91.6 | **105.9** |

Wayland is under 100 ms with ~20 ms margin. X11 is over the line (step 3: 101): the X11
swapchain configure alone took 31-53 ms in these runs (load average ~1-2); the profile of these
runs held 14 restored tabs. Window built (UI, chrome, kit host) at 57-62 ms on Wayland.

Two windows animating at once (X11 NVIDIA, 60 Hz, perf log per window, a page animation at
60 fps in window 0, the moved video plus Settings opening in window 1):

| | window 0 fps | window 0 acquire avg/max | window 1 fps | window 1 acquire avg/max | worst redraw gap | CPU main / Chromium |
|---|---:|---:|---:|---:|---:|---:|
| without working pacing (first version: due from the frame's start) | 59 | 14.5 / 17.0 ms | 42-52 | 0.01 / 0.02 ms | 35-46 ms (window 1) | 8-22 % / 12-19 % |
| with the pacing (due from the acquire) | 58-60 | 0.01-2.3 / 2.0 ms | 59-60 | 0.7-1.6 / 2.4 ms | 18-26 ms | 13-24 % / 14-17 % |

(Window 0 alone before the second window opened: acquire 15.8 ms per frame, as always with one
window: Fifo's wait.) Wayland pacing was not measured with the perf log: minimized test windows
get no frame callbacks there; its path is unchanged (frame callbacks).

Memory (PSS of the whole process tree, X11, 12 s after start): one window with a video page
**720 MB** in 14 processes; three windows (video, two animation pages) **873 MB** in 17
processes, about +75 MB per window with its page's renderer (the old path: ~600 MB per window).

Shutdown: Quit with three windows open: windows hidden at 0 ms, loop ended at 82 ms, Chromium
down at 166 ms after the close request (limit 450). Single windows: 54-145 ms.

### Test evidence (switch on by default, X11 NVIDIA unless noted)

- **Video moved while playing**: the page reported `t=0.4 ... 4.4, 5.4, 6.4 ... 38.4` every
  second across the move at 5 s, always `loads=1`, never paused (no reload, continuous).
- **Opening animation as a frame sequence** (`AXION_INPROC_CAPTURE` at 0 ms +
  `AXION_CAPTURE_FRAMES=16`, read back image by image): frame 0 shows the video picture at the
  source page's screen place (242,72) on the dark ground, no bars; over the next ~6 frames
  (15 ms apart) the sidebar and toolbar fade in (toolbar pixel 31 -> 33 -> 36 -> 39 of the dark
  theme) while the picture slides ~30 px into its page area (271,60) and stops; no blank frame,
  no jump, nothing pops in late; the video keeps advancing (03.967 -> 04.067 -> ... 04.267). The
  first capture round showed a one-frame light flash (the light scheme on the first frame):
  fixed (shared desktop-theme watcher), the second round is dark from frame 0.
- **Pending dialog moves**: a page calling `confirm()` 300 ms after load in window 0, moved at
  3 s: the capture of the new window shows the "127.0.0.1:18750 meldet / Keep this page?" sheet
  over the page, the new window's sidebar lists only the moved tab.
- **Search Everything across windows** (fresh profile): window 0 asked "loads"; its open-tabs
  list held `("t=4.9 loads=1", "In einem anderen Fenster", view 1)`; picking row 0 logged
  `showing a tab chosen in another window view=ViewId(1) window=1`.
- **Launch routing**: with the switch on, two `axion --new-window URL` launches opened windows
  1 and 2 in the process (86 / 79 ms, "a window was asked for: the running Axion opens it in
  its process"); a third plain `axion URL` launch opened in window 2, the window used last
  (`AXION_INPROC_FRONT=1` stands in for the focus test windows never get). The raise itself is
  skipped under `AXION_NO_FOCUS` (as before), so it was not observed.
- **Closing orders**: second window first then the first (the process quits with the last);
  first window first (`the process's work moves to another window from=0 to=1`, the second
  went on, video advancing); Quit with three windows (all three hide at once, `closing a
  window` for 1 and 2, the driver quits once).
- **Settings edited at once in both windows** (fresh profile): window 0 flipped
  `tabs.open_links_in_background`, window 1 flipped `address.suggest_history` 32 ms later
  (both unsaved at the same time); both windows logged the other's change and `config.toml`
  holds both (`open_links_in_background = false`, `suggest_history = false`).
- **kill -9** with two windows (a tab moved into the second) after the session debounce:
  no Chromium helper left; the next start restored the first window's 2 tabs, the second
  window's tab is lost (as in step 3: the session is the driver's until step 6).
- **Switch off**: Open Tab in New Window spawned the window process and handed the tab off
  (`tab hand-off: a new window was started for the tab`).
- Tests: `cargo test -p axion-app -p axion-kit -- --test-threads 1`: axion-app 1035 passed
  (3 ignored; new: dialogs move, open tabs of other windows, window places, settings merge x2,
  pacing, opening animation), axion-kit 139 + integration; axion-config 106 (window state
  files per place); axion-i18n catalog. `cargo fmt`, `cargo clippy --workspace --all-targets
  -D warnings` clean.

### Risks and what steps 6-7 still need

- One process for all windows of an account: a panic or a GPU device loss takes every window
  down (renderer crashes stay per tab).
- **Session** still holds the driver's tabs only: a crash or kill loses the other windows'
  tabs (a normal quit too, unless their tabs are in the driver window). Step 6: one session with
  a window list (each window's tabs, groups, geometry from its `window-N.toml` place), restored
  as several windows.
- **Memory budget**: every window plans its own tabs against the process's total memory use
  (two windows over budget both unload); step 6: one planner over all windows.
- **X11 new-window time** is ~95-115 ms (swapchain configure 30-50 ms on NVIDIA X11): sharing
  fonts/glass pipelines between windows (~15-20 ms) and building the kit host lazily would
  bring it under 100 ms.
- An outside `--private-window` launch and the fullscreen link window still spawn window
  processes; MPRIS follows the driver; the Wayland raise of a user-opened
  window relies on the compositor honouring the source's token (not observable in the test
  setup).
- Grow animation on Wayland starts from a scaled rect (no window positions there); the
  picture of a background tab (not the shown one) uses the source's page rect as its origin.
- The tab overview's search stays per window; the palette lists no tabs.
- Step 7 removes the old path: `window-profiles/`, `spawn_window` for windows, `cookie_sync.rs`
  and `browser/window_sync.rs`, the hand-off record path (`handoff.rs`, `browser/handoff.rs`,
  `--adopt-tab`, `tabs.drag_handoff*`/`new_window_*` keys into the removed-keys list), and
  `window.in_process` itself (into the removed keys) once the fallback release is out;
  `tools/multiwindow-check` becomes an in-process check.

## Step 6 done: one session, one planner, everything in the process (2026-12-13)

Code: `crates/axion-app/src/browser/process_windows.rs` (module docs: the process's state about
all windows), `browser/windows.rs` (restore, link window, first frame), `browser.rs` (session,
lifecycle, MPRIS), `axion-store/src/session_windows.rs`, `axion_tabs::Board`. Nothing of the old
path was removed (step 7).

- **Session with a window list.** New store table `session_windows` (migration 21): one JSON
  document per window besides the first (tabs, groups with the window's own ids, fold flag,
  place: outer position, inner size, maximized). The first window stays in `session_tabs` /
  `session_groups`, so an older build still restores that one. Every window that is not the
  driver publishes its part to the process once a second (`publish_session_if_due`; private
  windows publish none); the driver writes its own tabs as the first window plus the others in
  ONE transaction (`Store::save_session_windows`), compared as a whole with what was written
  last. A window the user closes leaves the session with its tabs (Safari); when the process
  quits, every window publishes once more before it closes, so Quit keeps all windows. If the
  driver is a private window the first published window becomes the session's first window. At
  the start the driver restores its tabs and asks the loop for one window per saved window
  (`WindowRequest::Restore`): its place from the saved bounds (clamped to the monitors connected
  now, as `window.toml`), its tabs and groups through the same `apply_session`, then it publishes
  at once. The session guard is unchanged: nothing is written until the whole session (windows
  included) was read; the late background read also reopens the other windows; recovery dumps
  hold the windows (`"windows"` in the JSON). New key `window.restore_windows` (default on;
  Settings > General "Reopen every window", German "Alle Fenster wieder öffnen", shown for Last
  Session with windows in the process): off, or tabs not restored, the other windows' tabs (as
  the startup setting says) and groups merge into the first window, so nothing is lost.
- **One planner.** Each window publishes its tabs' lifecycle info every check; the driver plans
  once over all of them against the process's memory (`axion_tabs::Board`: over budget one
  discard per check over ALL windows, the tab hidden longest; a planned tab's published state
  is updated so it is not planned twice) and queues each window its transitions; the window
  carries them out only if the tab still fits (hidden, not active/discarded, not playing).
- **Private windows and the link window in the process.** `--private-window` (with or without
  `--new-window`) is a window request to the running Axion: the instance protocol got a
  `private 1` line (older receivers ignore it) and the running process opens a private window
  in-process. With no Axion running it is the first window, private (session neither read nor
  written, as before). A private window opened with pages no longer shows an extra homepage tab.
  Links that arrive while a window is fullscreen (`fullscreen-only`) share one window of the
  process (`LinkWindow`: none / opening / open(id); links that come while it opens wait and
  join it; it is forgotten when it closes).
- **MPRIS follows the focused window.** Every window publishes its track (`MprisRouter`); the
  controls show the front window's track if it has one, else the one that started playing last,
  and the window shown takes the commands (media keys, Raise). Key
  `media.desktop_controls_follow_focus` (default on; off: always the last player).
- **Account caches**: bookmarks changes bump a process generation (`bookmarks_generation`), so
  every window's start page reloads its bookmark tiles (was: only the window that changed them).
  The others stayed per window (pure caches or already shared, see step 3).
- **New-window time on X11**: the system font database is loaded once per process (axion-ui's
  `FontSystem` and the kit's `TextEngine` start from a copy: `new.ui` 8 -> 0.2 ms, kit host
  ~8 -> 2 ms), the start page's app glyph PNGs are decoded once (`new.favicons` 7.7 -> 0.1 ms),
  and on X11 a window made for a moved tab draws its first frame inside `open_requested`
  instead of on the loop's next round. Pipelines are still built per window (compositor ~5 ms,
  chrome tree ~10-14 ms); not shared (would need the compositors' pipelines behind `Arc`s).
- Test aids: `--open` steps `front` (this window counts as the focused one) and `wait`.

### Measurements (release, X11 NVIDIA, throwaway dirs, `AXION_NO_FOCUS=1`, mute-audio)

Open Tab in New Window (video page, `AXION_TRACE_NEWWINDOW_CLICK_MS`), ms since the click:

| run | surface configured | chrome built | window built | first frame |
|---|---:|---:|---:|---:|
| 1 | 61.7 | 75.4 | 78.0 | 96.3 |
| 2 | 49.5 | 64.3 | 67.9 | 88.6 |
| 3 | 61.7 | 75.4 | 77.9 | 95.7 |
| 4 | 51.9 | 65.9 | 68.5 | 86.5 |
| 5 | 51.2 | 67.1 | 70.0 | 88.6 |

Median **88.6 ms** (steps 4-5: 105.9; one run before the changes in this session: 100.8). The
X11 swapchain configure is still 40-50 ms of it (driver). Wayland was not re-measured (the
font and glyph savings apply there too).

### Test evidence (X11 NVIDIA)

- **kill -9 with three windows** (a1+a2; b1-b3 and c1 opened by `--new-window` launches): the
  database held 2 first-window tabs and 2 windows (3 and 1 tabs, with their bounds); the next
  start logged `session restored tabs=2`, `the last session had more windows count=2`, and
  brought both windows back (`a window of the last session is back window=1 tabs=3`, `window=2
  tabs=1`, 50-60 ms each); captures of the windows show their tabs. No Chromium helper left
  after the kill. A capture run's quit kept both windows in the session too.
- **Private window from outside**: `axion --private-window URL` while Axion ran: the launch
  ended at once ("already open ... the URLs went to its window"), the process logged `opening a
  private window for another launch` and opened window 1 in-process (64 ms); no window process
  (no `window-profiles`, no extra Axion pid).
- **Link window**: a page in fullscreen, three outside launches (two back to back, one 3 s
  later): one window opened in the process (`opening the link window in this process`), all
  three pages are its tabs (capture).
- **One planner, two windows over budget** (budget 100 MB, check 2 s, three tabs each): one
  discard per check over both windows, oldest-hidden first: window 0 view 2, window 0 view 3,
  window 1 view 5, window 1 view 6 at 2 s spacing; nothing after that (only shown tabs left).
- **MPRIS** (private `dbus-run-session` bus, a playing video in each window): window 1 front ->
  `busctl` Metadata title "video vb"; the `front` step in window 0 -> "video va"; the log names
  each switch (`the desktop's media controls follow a window window=0 front=0`).
- Tests: axion-app 1039 passed (3 ignored), axion-kit 139 + integration, axion-store 70
  (window documents round trip, damaged row skipped), axion-tabs 16 (`Board`), axion-config
  106, axion-i18n; `cargo fmt`, `cargo clippy --workspace --all-targets -D warnings` clean.

### Risks and what step 7 needs

- A window's session part reaches the database up to ~3 s after a change (1 s publish + 2 s
  save debounce); a kill inside that loses the last change of a non-driver window.
- Lifecycle plans for other windows are up to one check old; each window re-checks a tab before
  carrying out a plan, so a tab shown meanwhile is never frozen, but a plan can be skipped.
- A first window started as a private window (`--private-window`, nothing running) never reads
  the session, so later normal windows of that process do not write it either (as before).
- MPRIS's "front" is the window focused last (`ViewOwners::front`), the driver until any focus.
- Pipelines and the chrome tree are still built per window (~15-20 ms on X11).
- Step 7 unchanged (see above).

## Step 7 done: the window-per-process path is removed (2026-12-13)

Every window of an account is a window of its one process; nothing else remains. Commits, one
concern each, on top of d48d3c4.

Removed:

- **Window processes**: `instance::spawn_window`, `new_window_args`, `window_profile_dir`,
  `prune_window_profiles`, `window_socket`, `listen_as_window`, `forward`, `hub_running`; the
  "extra window" role of `--new-window` (`Process::window_profile`, the Chromium directory under
  `window-profiles/<pid>`, its removal at quit, the extra window's spellcheck dictionary copy,
  its session/window-state/folder-sync exclusions). `--new-window` and `--private-window` are
  only requests to the running process now (with none running the launch is the first window;
  with `general.single_instance = false` a plain first window).
- **Tab hand-off records**: `handoff.rs`, `browser/handoff.rs`, `--adopt-tab`,
  `AXION_ADOPT_CAPTURE(_DELAY_MS)`, the unseen-until-revealed window (`reveal_pending`), the
  back/forward list replay (`replays`), `handoff_wakeup`. "Open Tab in New Window" lives in
  `windows.rs` (`open_tab_in_new_window`, `offset_place`, `closes_with_last_tab`).
- **Cookie sync**: `cookie_sync.rs`, `browser/window_sync.rs`, the `AXION-SYNC 1` socket message
  (`Inbox::drain_sync`, `send_sync`), the held first pages of an extra window (`load_hold`,
  `open_held_tab`). The instance socket speaks only `AXION-OPEN 1`.
- **The pid-based link window** (`external_links::LinkWindow`, `link_target`,
  `flush_link_window`): the link window is `process_windows::LinkWindow`.
- **Engine APIs only the old path used**: `request_nav_history` / `EngineEvent::NavHistory` /
  `NavEntry` (`cef/history.rs`), `request_profile_cookies` / `EngineEvent::ProfileCookies`,
  `remove_cookies`. `request_cookies` and `set_cookies` stay (playlist downloads, test aids).
- **Settings**: `window.in_process`, `general.window_cookie_sync`, `window_cookie_sync_ms`,
  `window_cookie_wait_ms`, `tabs.drag_handoff`, `drag_handoff_history(_max)`,
  `drag_handoff_cookies(_max)`, `drag_handoff_private`, `drag_handoff_new_window_ack_ms`,
  `new_window_state_wait_ms`, `new_window_reveal_timeout_ms`, `new_window_reveal_settle_ms` are
  in `REMOVED_KEYS` (test: an old file with them loads and saves without them). The Performance
  row "Open windows in the same process (faster)" and its German string are gone; "Reopen every
  window" shows for Last Session without it. `tabs.new_window_offset` stays (cascade).
- `nwtrace`: no child timebase (`AXION_TRACE_T0`); stages count from the click in the process.

Kept on purpose: the single-instance socket and its `window`/`private` lines, account switching
and update relaunches (`Relaunch`), first launch, session restore with the window list and
crash recovery, late links after quit. A start removes what older versions left
(`instance::remove_old_window_dirs`: `handoff/`, and `window-profiles/<pid>` of processes that
are gone; a still-running old window process keeps its own). `tools/multiwindow-check` is an
in-process check now (the second launch must end at once; window B is in A's process).

### Verification (release build in the worktree, X11 NVIDIA, throwaway dirs, mute-audio)

- **Open Tab in New Window** with a playing video (`AXION_TRACE_NEWWINDOW_CLICK_MS=5000`): first
  frame at **80.2, 85.0, 83.5 ms** (surface configured 41.6, window built 59.6). The page
  reported `t=1.0 ... 13.0` every second across the move, `loads=1`, never paused; the capture of
  the new window shows the video tab alone, the source window keeps the other tab.
- **Three windows** (`--new-window` with two pages, `--private-window`, `--new-window`): each
  launch ended at once ("already open ... the URLs went to its window"); one Axion main process
  (15 processes in all with Chromium's), the private one opened in-process. Leftover
  `window-profiles/4000000000` and `handoff/` (made before the start) were removed.
- **kill -9** of the main process 6 s after the last window: 0 Axion processes left 4 s later.
  The next start: `session restored tabs=2`, `the last session had more windows count=2
  as_windows=true`, windows 1 (2 tabs) and 2 (1 tab) back; the private window not (as before).
- **Quit with three windows** (`--open=quit-app`, two videos): windows hidden at 0 ms, event loop
  ended at 65-67 ms, Chromium down at **106-110 ms** (limit 450); no process left.
- Tests: `cargo test -p axion-app -p axion-kit -p axion-store -p axion-config -p axion-i18n
  -p axion-tabs -- --test-threads 1` all pass (axion-app 1006, 3 ignored); `cargo fmt`,
  `cargo clippy --workspace --all-targets -- -D warnings` clean.

## Implemented now

- `AXION_TRACE_NEWWINDOW` instrumentation (above), kept.
- Cookie reads of a view answer also for an empty store (`axion-engine/src/cef/cookies.rs`): the
  answer is sent when Chromium releases the visitor if the visitor never saw a last cookie. On a
  profile without cookies the record is now ready after ~1 ms instead of 600 ms (new window ~600 ms
  sooner; also playlist downloads that waited for cookies). Profiles with cookies were not affected.
