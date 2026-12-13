# CEF / Chromium bump runbook

Chromium ships a security release about every four weeks, and Axion's page engine is Chromium
(CEF). A bump is the most important recurring maintenance job: aim to ship within days of a
Chromium stable security release. This runbook is the whole procedure; roadmap WP3.

## 1. Where the version is pinned

Three places have to agree. If they do not, the build links against the wrong headers or the
codec build does not match the `cef` crate.

| What | Where | Example now |
|---|---|---|
| The `cef` crate (Rust bindings, downloads the stock CEF when `CEF_PATH` has none) | `Cargo.toml`, `[workspace.dependencies]`: `cef = { version = "156.2", ... }`, resolved in `Cargo.lock` (`cef`, `cef-dll-sys`) | `156.2.0+156.0.14` |
| The CEF commit and Chromium branch of the custom codec build | `tools/build-cef.sh`: `CEF_COMMIT` and `CEF_BRANCH` | `4fa4ab5`, `8078` |
| The distribution cargo links and `package.sh` ships | `CEF_PATH` (default `third_party/cef`, see `.cargo/config.toml`); layout `<CEF_PATH>/<cef version>/cef_linux_x86_64` | `156.0.14` |

Rules:

- The crate version is `<crate version>+<CEF version>`. The part after `+` is the CEF version
  (`156.0.14` = Chromium 156). It must equal the version in `tools/build-cef.sh`
  (`156.0.14+g4fa4ab5+chromium-156.0.8078.48`: the comment next to `CEF_COMMIT` says so).
- `cef` crate releases lag CEF releases by days. If no crate for the new Chromium exists yet,
  wait, or pin a git revision of the `cef-rs` repository (note it in the commit).
- The shown version at runtime is `axion://about/` ("Chromium (CEF ...)", from
  `axion_engine::cef::cef_version`), and `axion --open=drm-probe` shows the codec state.
- CI (`.github/workflows/ci.yml`, `release.yml`) reads the version from `Cargo.lock`
  (`cef-dll-sys`) for its cache key, so a bumped lock file invalidates the CEF cache by itself.

## 2. Steps

Work in a worktree or branch (`git worktree add`), and keep the CPU free for the user:
`nice -n 19 ionice -c3`, `-j3`. Use throwaway profile directories for every test run (below).

1. **Find the target.** Look up the new stable Chromium release and the matching CEF build on
   <https://cef-builds.spotifycdn.com/index.html> (Linux 64-bit, "minimal" distribution) and
   the `cef-rs` crate on crates.io. Note: Chromium version, CEF version
   (`MAJOR.MINOR.PATCH+g<commit>+chromium-<full version>`), the CEF branch number (the
   Chromium build number, e.g. `8078` of `156.0.8078.48`).
2. **Bump the crate.** Edit the `cef` version in `Cargo.toml`, run `cargo update -p cef`
   (then check `git diff Cargo.lock`: only `cef`, `cef-dll-sys` and their direct deps move).
3. **Build against the stock CEF first** (fast, no codecs). With `CEF_PATH` unset the build
   script downloads the stock minimal distribution into `third_party/cef` (about 330 MB):
   `nice -n 19 ionice -c3 cargo build --release -p axion-app -j3`.
   Fix API breaks: the usual places are `crates/axion-engine/src/cef/*` (handlers are
   `wrap_*!` macros, signatures change between majors), `crates/axion-engine/src/cef/mod.rs`
   (command line switches: Chromium removes and renames switches) and the OSR/dmabuf paths in
   `client.rs`. `cargo check -p axion-engine` is the quick loop.
4. **Run the checklist (section 4) on the stock build.** Everything but H.264/AAC must pass.
5. **Rebuild the custom codec build** (section 3) for the same CEF commit, unless the release is
   urgent and you accept shipping without H.264/AAC for one release (do not: say so in the
   release notes if you must).
6. **Re-run the checklist on the custom build**, plus the codec probe.
7. **Release** with the normal release process (`tools/package.sh` with `--cef-path` the
   custom distribution; version bump, `CHANGELOG.md` entry "Chromium updated to X", `gh release
   create`; cancel the CI release run, which would overwrite the local files with stock-CEF
   ones: see the release notes in the maintainer's checklist). Mention the Chromium version
   and the security fixes (link to the Chrome Releases blog post) in the changelog.

## 3. Rebuilding the custom codec build (H.264/AAC)

The prebuilt CEF has no proprietary codecs and ffmpeg is linked into `libcef.so`, so it cannot be
swapped: it is built from source with `tools/build-cef.sh`. It takes hours and about 100 GB of
disk, so run it in the background, at low priority, and not while the machine is needed:

```bash
# 1. Edit tools/build-cef.sh: CEF_COMMIT (short hash of the CEF commit for the new version) and
#    CEF_BRANCH (the Chromium build number). They are in the CEF build index of step 1.
# 2. Run it (the default build directory is ~/cef-build; CEF_BUILD_DIR overrides it):
nice -n 19 ionice -c3 tools/build-cef.sh
# 3. The distribution ends up under $CEF_BUILD_DIR/code/chromium_git/chromium/src/cef/binary_distrib/
#    as cef_binary_<version>_linux64_minimal.tar.bz2. Unpack it to
#    third_party/cef/<cef version>/cef_linux_x86_64 (keep the stock one next to it, as
#    cef_linux_x86_64.stock, so both can be tried).
```

The GN defines (`proprietary_codecs=true ffmpeg_branding=Chrome`, official build, no CFI/PGO
phases, `use_sysroot=true`) are in the script; change them only on purpose. After a Chromium
major update, `automate-git.py` may need a newer depot_tools or a different sysroot: the
script downloads the current `automate-git.py` from the CEF repository on first run.

Verify the result before using it:

- `axion --open=drm-probe` must read "H.264 and AAC" supported.
- Play an H.264 MP4 and an AAC stream (a local test file is enough).
- Widevine is not part of this build: Axion registers a module another browser installed
  (see `axion --open=drm`). A new Chromium may need a newer Widevine; check a DRM test page.

Build against it: `CEF_PATH=$PWD/third_party/cef cargo build --release -p axion-app`, and package with the
same value (`tools/package.sh --cef-path ...`; the script warns when the two differ).

## 4. Test checklist

Use throwaway state for every run, never the real profile or vault:

```bash
export AXION_PROFILE_DIR=$SCRATCH/profile AXION_CONFIG_DIR=$SCRATCH/config \
       AXION_DEVICE_KEY_DIR=$SCRATCH/key XDG_DATA_HOME=$SCRATCH/data
export XDG_RUNTIME_DIR=$SCRATCH/run   # private, mode 0700
# a test window on the second monitor, unfocused, silent:
env -u WAYLAND_DISPLAY AXION_MONITOR=DP-3 AXION_NO_FOCUS=1 \
    AXION_CHROMIUM_SWITCHES=mute-audio,password-store=basic \
    target/release/axion URL --capture=out.png
```

(Set `general.desktop_integration = false` in the throwaway config so the run does not write
a desktop entry.) Look at every capture yourself.

Must pass:

1. **Starts and renders**: `--capture` of `https://example.org` on native Wayland and under
   XWayland; no black or stale frame; `axion://about/` shows the new version.
2. **Both GPUs**: the same on the NVIDIA GPU and with `AXION_GPU=low` (the Radeon 610M is the
   budget case). Never force `AXION_OSR=gpu` on the AMD iGPU (it has caused a GPU context loss).
3. **Frame path**: `--bench` on both GPUs, compare with the previous release (regressions over
   10 % need a reason). dmabuf import still works on NVIDIA (log line about GPU frame sharing).
4. **Input**: typing latency probe (`AXION_TYPE_PROBE`, see CLAUDE.md), scrolling, touchpad
   pinch and swipe, IME composition, drag and drop, context menu, select lists, file chooser.
5. **Media**: a local H.264/AAC file, a WebM/VP9 file, `axion --open=drm-probe`, picture in
   picture, fullscreen, MPRIS controls, audio indicator on the tab.
6. **Shields**: a page with ads and trackers (counts rise, page works), a per-site exception,
   cosmetic filtering, Safe Browsing warning page (`axion://warning/`), HTTPS-first.
7. **Extensions**: load an unpacked MV3 extension and one MV2 case (content script, popup,
   `declarativeNetRequest` rule, side panel). Chromium removes extension APIs without notice.
8. **Passkeys / WebAuthn**: `tools/webauthn-rp` against the throwaway profile.
9. **Printing and PDF**: open a PDF, print to PDF and the print dialog.
10. **Downloads, permissions, certificate errors**: a download, a camera/microphone/location
    prompt (denied is fine), a self-signed certificate page.
11. **Tabs and memory**: 20 tabs, freeze and discard (`tabs` settings with short timeouts), the
    task manager (`axion://tasks/`) maps tabs to processes (the `axt-<id>` renderer marker
    still works), "End process" shows the crash page (`axion://crashed/`) and Reload recovers.
12. **Windows and shutdown**: `tools/multiwindow-check`, `tools/shutdown-bench` (quit time
    under budget, no orphaned `axion` helper processes afterwards: `pgrep -af` for the PIDs you
    started only).
13. **Updater**: `axion --check-update` against `tools/update-mock`, unchanged behaviour.
14. **Workspace**: `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`,
    `cargo test --workspace -- --test-threads 1` (the `-j3` and one-test-thread rule applies).

Chromium behaviours that changed in the past and deserve a second look after any major bump:
command line switches that vanish (`ozone-platform`, `render-node-override`, dmabuf flags),
the sandbox and zygote layout (the task manager and GPU watcher read `/proc` and classify
`--type=` processes, see `axion-tabs/src/processes.rs`), the extension Web Store block,
`window.open` popup handling, and dark mode handling.

## 5. Rollback

A bump is one commit (or a few) that touches `Cargo.toml`, `Cargo.lock` and
`tools/build-cef.sh`. Keep the previous custom CEF distribution (`third_party/cef/<old
version>/`) until the new release has been out for a week.

- **Before release**: `git revert` (or reset the branch) the bump commits, set `CEF_PATH` back to
  the old version's folder, rebuild.
- **After release**: ship a fixed release as quickly as a normal one (a Chromium security
  rollback is not an option, only a fix forward or the previous Axion release). Mark the
  broken release as a pre-release on GitHub so the updater (`updates.channel = "stable"`) stops
  offering it; pull the asset if it is dangerous. Users on AppImage keep the previous binary as
  `<name>.old` next to the new one (`axion_update::swap_in`) and can start that by hand; a
  tarball install keeps `<dir>.old-<version>`.
- Profiles stay compatible across a one-major rollback in the normal case (Chromium
  migrates profile data forward only; a rollback of one major usually works but has no
  guarantee, so say "use a fresh profile" in the notes if the new version migrated something).

## 6. Cadence and ownership

- Subscribe to the Chrome Releases blog (stable channel updates for desktop). A security
  update marked "High" or "Critical" with exploits in the wild: do the stock-CEF build and
  checks the same day, and release the codec build as soon as it exists.
- Every four weeks even without an announcement: check for a new CEF build and bump.
- Record each bump in `CHANGELOG.md` ("Chromium 156.0.8078.48").
