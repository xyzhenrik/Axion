#!/usr/bin/env bash
# Launches Axion.app and takes screenshots of its windows (CI; works on any Mac too).
# Usage: apple/scripts/capture.sh APP OUT_DIR NAME light|dark [extra app arguments...]
#   e.g. capture.sh apple/build/Axion.app shots light-settings light --open-settings
# Writes OUT_DIR/NAME-*-inapp.png (drawn by the app itself, no permission needed),
# OUT_DIR/NAME-*.png (screencapture of each window) and OUT_DIR/NAME-fullscreen.png.
# The profile and settings are throwaway directories; the system appearance is restored after.
set -euo pipefail

app="$1"
out="$2"
name="$3"
mode="$4"
shift 4

mkdir -p "$out"
scratch="$(mktemp -d "${RUNNER_TEMP:-${TMPDIR:-/tmp}}/axion-capture.XXXXXX")"
previous="$(defaults read -g AppleInterfaceStyle 2>/dev/null || true)"

restore() {
  if [ -n "${pid:-}" ]; then kill "$pid" 2>/dev/null || true; fi
  if [ "$previous" = "Dark" ]; then
    defaults write -g AppleInterfaceStyle Dark
  else
    defaults delete -g AppleInterfaceStyle 2>/dev/null || true
  fi
  rm -rf "$scratch"
}
trap restore EXIT

if [ "$mode" = "dark" ]; then
  defaults write -g AppleInterfaceStyle Dark
else
  defaults delete -g AppleInterfaceStyle 2>/dev/null || true
fi

AXION_PROFILE_DIR="$scratch/profile" AXION_CONFIG_DIR="$scratch/config" \
  "$app/Contents/MacOS/AxionMac" --lang "${AXION_CAPTURE_LANG:-de}" --appearance "$mode" \
  --seed-demo --capture-dir "$out" --capture-prefix "$name" --capture-after 6 "$@" \
  >"$out/$name-app.log" 2>&1 &
pid=$!

listing="$out/$name-windows.txt"
for _ in $(seq 1 60); do
  [ -s "$listing" ] && break
  if ! kill -0 "$pid" 2>/dev/null; then
    echo "the app exited early; log:" >&2
    cat "$out/$name-app.log" >&2
    exit 1
  fi
  sleep 1
done
if [ ! -s "$listing" ]; then
  echo "no window listing after 60 s; log:" >&2
  cat "$out/$name-app.log" >&2
  exit 1
fi

while read -r number file; do
  screencapture -x -o -l "$number" "$out/$file.png" || echo "screencapture of window $number failed" >&2
done <"$listing"
screencapture -x "$out/$name-fullscreen.png" || echo "full-screen capture failed" >&2
ls -l "$out" | grep -- "$name" || true
