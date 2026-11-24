#!/usr/bin/env bash
# Regenerates the website's product screenshots with real `axion --capture` runs.
#
#   web/scripts/capture-screens.sh [--bin PATH] [--out DIR] [--monitor DP-3] [--only NAME] [--after SECS]
#
# - Uses throwaway config / profile / device-key directories (never your real ones).
# - Serves the demo pages in scripts/capture/demo/ on 127.0.0.1:8765 and generates wallpapers.
# - Windows open unfocused on the chosen monitor (X11/XWayland), audio muted.
# - Writes <shot>-<light|dark>.webp (1440x900, lossless-ish) into the output directory
#   (default web/src/assets/screenshots). The site picks them up through <Screenshot>.
#
# The UI is being redesigned: rerun this script when it lands, then rebuild the site.
set -euo pipefail

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
repo="$(cd "$here/../.." && pwd)"
bin="${AXION_BIN:-$repo/target/release/axion}"
out="$repo/web/src/assets/screenshots"
monitor="${AXION_MONITOR:-DP-3}"
after=9
only=""
port=8765

while [ $# -gt 0 ]; do
  case "$1" in
    --bin) bin="$2"; shift 2 ;;
    --out) out="$2"; shift 2 ;;
    --monitor) monitor="$2"; shift 2 ;;
    --only) only="$2"; shift 2 ;;
    --after) after="$2"; shift 2 ;;
    *) echo "unknown option $1" >&2; exit 2 ;;
  esac
done
[ -x "$bin" ] || { echo "axion binary not found: $bin (build with cargo build -p axion-app --release, or pass --bin)" >&2; exit 1; }
mkdir -p "$out"

work="$(mktemp -d)"
mkdir -p "$work/png"
server=""
cleanup() { [ -n "$server" ] && kill "$server" 2>/dev/null || true; rm -rf "$work"; }
trap cleanup EXIT

# demo site
(cd "$here/capture/demo" && exec python3 -m http.server "$port" --bind 127.0.0.1 >/dev/null 2>&1) &
server=$!
sleep 1
demo="http://127.0.0.1:$port"

run_shot() { # name theme extra-config-file-fragment -- axion args...
  local name="$1" theme="$2" cfgextra="$3"; shift 3
  [ -z "$only" ] || [ "$only" = "$name" ] || return 0
  local d="$work/$name-$theme"
  mkdir -p "$d/cfg/accounts/demo0001" "$d/prof" "$d/key" "$d/cfg/accounts/demo0001/home/backgrounds" "$d/prof/accounts/demo0001/home/backgrounds"
  cat > "$d/cfg/accounts.toml" <<EOF
last_used = "demo0001"

[[account]]
id = "demo0001"
name = "Alex"
color = "#1FC2DC"
created = 1760000000
EOF
  node "$here/capture/wallpapers.mjs" "$d/wp" >/dev/null
  cp "$d/wp/"*.jpg "$d/cfg/accounts/demo0001/home/backgrounds/"
  cp "$d/wp/"*.jpg "$d/prof/accounts/demo0001/home/backgrounds/"
  local wall="aurora.jpg"; [ "$theme" = "dark" ] && wall="dusk.jpg"
  cat > "$d/cfg/accounts/demo0001/config.toml" <<EOF
[general]
language = "en"

[appearance]
theme = "$theme"

[home]
background = "$wall"
background_dim = 0.1
clock_format = "24h"
$cfgextra
EOF
  echo "capturing $name ($theme)"
  env -u WAYLAND_DISPLAY AXION_MONITOR="$monitor" AXION_NO_FOCUS=1 \
    AXION_CHROMIUM_SWITCHES=mute-audio \
    AXION_CONFIG_DIR="$d/cfg" AXION_PROFILE_DIR="$d/prof" AXION_DEVICE_KEY_DIR="$d/key" \
    timeout 120 "$bin" "$@" --size=1440x900 --capture="$work/png/$name-$theme.png" --after="$after" >"$d/log" 2>&1 \
    || { echo "  failed, see $d/log" >&2; tail -5 "$d/log" >&2; }
}

float='[layout]
float_sidebar = true'
docked='[layout]
float_sidebar = false'
pages=("$demo/meridian.html" "$demo/studio.html" "$demo/notes.html" "$demo/atlas.html" "$demo/kiln.html" "$demo/pulse.html")

for theme in light dark; do
  run_shot start      "$theme" "$docked"
  run_shot page       "$theme" "$float"  "${pages[@]}" --open=sidebar
  run_shot compact    "$theme" "$float"  "${pages[@]}" --open=compact
  run_shot overview   "$theme" "$docked" "${pages[@]}" --overview
  run_shot shields    "$theme" "$float"  "${pages[@]}" --open=shields
  run_shot palette    "$theme" "$float"  "${pages[@]}" --open=palette
  run_shot settings   "$theme" "$docked" --open=appearance-settings
  run_shot reader     "$theme" "$float"  "$demo/meridian.html" --open=reader
done
node "$here/capture/to-webp.mjs" "$work/png" "$out"
echo "done: $out"
