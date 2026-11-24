# Internal pages and managers

Axion has pages of its own for the things Chrome keeps behind `chrome://`. They open in a normal
tab, look like the rest of Axion (they follow the accent, light and dark, and flat mode) and are
translated. Type the Chrome address or the Axion one in the address field.

| Page | Axion address | Chrome address | What it does |
|---|---|---|---|
| Task Manager | `axion://tasks/` | | Memory and CPU of every tab and process, **End process**. Shift+Esc. |
| Bookmarks | `axion://bookmarks/` | `chrome://bookmarks` | All bookmarks with folders: search, add, edit, delete, copy, export as HTML. |
| Flags | `axion://flags/` | `chrome://flags` | Chromium experiments and extra command-line switches. |
| Extensions | `axion://extensions/` | `chrome://extensions` | Permissions, site access, keyboard shortcuts, errors, on/off, options, remove, install. |
| Keyboard Shortcuts | `axion://shortcuts/` | `chrome://extensions/shortcuts` | Every shortcut, including remapped ones and the keys extensions suggest. |
| About | `axion://about/` | `chrome://version`, `chrome://about`, `about:version` | Version, engine, paths, active flags, links to Chromium's diagnostic pages. |
| Components | `axion://components/` | `chrome://components` | Widevine (DRM) status and the components Chromium keeps in the profile. |

Private tabs get the Task Manager, Keyboard Shortcuts and About only: the others show or change
the account's data.

## chrome:// addresses

With `internal.map_chrome_urls` on (the default) these `chrome://` addresses open Axion's own thing:

| Chrome | Opens |
|---|---|
| `chrome://settings` and `chrome://settings/<page>` | Axion's Settings on the matching page (`privacy`, `passwords`, `appearance`, `downloads`, `system`, `help` ...) |
| `chrome://history`, `chrome://downloads` | The History and Downloads sheets |
| `chrome://newtab` | The start page |
| `chrome://bookmarks`, `chrome://extensions`, `chrome://flags`, `chrome://version`, `chrome://components` | The pages above |

Chromium's diagnostic pages that work in Axion open as they are (`internal.allow_diagnostic_pages`):
`chrome://gpu`, `net-export`, `webrtc-internals`, `media-internals`, `histograms`,
`serviceworker-internals`, `indexeddb-internals`, `blob-internals`, `process-internals`, `tracing`,
`system` and `chrome-urls`. `chrome://inspect`, `quota-internals` and `net-internals` show nothing
useful in Axion's off-screen browser and are left out. Switched off, those addresses show About
instead. Every other `chrome://` address is left to Chromium.

## Task Manager

Press **Shift+Esc** (the `task_manager` action, rebindable in Settings > Keyboard) or open
`axion://tasks/`. Tabs are listed first with the memory (proportional set size, so memory that
processes share is split between them) and CPU of the process that shows them, then the browser's
own process and Chromium's helpers. Click a column to sort, double-click a tab to switch to it.

**End process** ends the renderer of the selected tab (its page then shows as crashed, like in
Chrome); with `internal.task_manager_confirm_end` on it asks first. The browser, the GPU process and
Chromium's services cannot be ended here. Tabs that show the same site can share one process: both
rows then show the same numbers and a *Shared process* badge. Frozen and discarded tabs show their
state; a discarded tab has no process.

Nothing is read while the page is closed.

## Flags

A curated list (parallel downloading, back/forward cache, overlay scrollbars, QUIC, GPU
rasterization ...), each *Default*, *Enabled* or *Disabled*, plus a field for other Chromium
switches. Changes are saved at once and apply after a restart (**Relaunch** in the banner). Switches
that would weaken the sandbox, move the profile, route traffic around Axion's network layer or open
Chromium to other programs (`--no-sandbox`, `--proxy-server`, `--remote-debugging-port`,
`--user-data-dir`, `--disable-web-security` ...) are ignored and listed under the field. Flags never
change Shields.

## Components and Widevine

Chromium downloads Widevine and its other components into the profile by itself (the first time a
page needs DRM); the Components page shows what is installed and whether Widevine is ready.
Playback of protected video was not part of this page's work and is not tested.

## Settings (`[internal]` in `config.toml`)

| Key | Meaning | Default |
|---|---|---|
| `map_chrome_urls` | Open Axion's pages for `chrome://` addresses. | `true` |
| `allow_diagnostic_pages` | Let Chromium's diagnostic pages through. | `true` |
| `task_manager_refresh_ms` | Milliseconds between two readings while the Task Manager is open (at least 500). | `2000` |
| `task_manager_confirm_end` | Ask before ending a tab's process. | `true` |
| `task_manager_show_helpers` | List the browser and helper processes. | `true` |
| `flags_enabled`, `flags_disabled` | Ids of flags switched on or off. | empty |
| `flags_raw_switches` | Extra Chromium switches. | empty |
