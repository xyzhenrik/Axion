# "Open Tab in New Window" in 100 ms: measurements and plan

Status 2026-12-13. User requirement (repeated): "Opening a tab in a new window is still too slow.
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

## Implemented now

- `AXION_TRACE_NEWWINDOW` instrumentation (above), kept.
- Cookie reads of a view answer also for an empty store (`axion-engine/src/cef/cookies.rs`): the
  answer is sent when Chromium releases the visitor if the visitor never saw a last cookie. On a
  profile without cookies the record is now ready after ~1 ms instead of 600 ms (new window ~600 ms
  sooner; also playlist downloads that waited for cookies). Profiles with cookies were not affected.
