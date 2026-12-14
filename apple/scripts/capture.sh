#!/usr/bin/env bash
# Launches Axion.app in its capture mode and collects screenshots (CI; works on any Mac too).
# Usage: apple/scripts/capture.sh APP OUT_DIR NAME light|dark [extra app arguments...]
#   e.g. capture.sh apple/build/Axion.app shots light-settings light --open-settings
#
# The app draws its own windows (no screen-recording permission needed) and quits by itself:
#   OUT_DIR/NAME-N-TITLE-inapp.png, -layer.png, -cgwindow.png   (see WindowSnapshot.swift)
#   OUT_DIR/NAME-capture.log                                    (the app's step log)
#   OUT_DIR/NAME-app.log                                        (stdout and stderr)
# While it lingers, `screencapture` adds NAME-N-TITLE.png and NAME-fullscreen.png; those are
# optional and may fail without the permission.
# Exits 1 when the app wrote no PNG for NAME. The log is printed into the job log either way.
# The profile and settings are throwaway directories; the system appearance is restored after.
# AXION_CAPTURE_PROFILE=DIR uses DIR/profile and DIR/config instead and keeps them (the session
# restore test launches twice with the same profile).
set -euo pipefail

app="$1"
out="$2"
name="$3"
mode="$4"
shift 4

after="${AXION_CAPTURE_AFTER:-6}"
linger="${AXION_CAPTURE_LINGER:-4}"
timeout_s="${AXION_CAPTURE_TIMEOUT:-90}"

mkdir -p "$out"
scratch="$(mktemp -d "${RUNNER_TEMP:-${TMPDIR:-/tmp}}/axion-capture.XXXXXX")"
profile_base="${AXION_CAPTURE_PROFILE:-$scratch}"
mkdir -p "$profile_base"
previous="$(defaults read -g AppleInterfaceStyle 2>/dev/null || true)"
pid=""

restore() {
  if [ -n "$pid" ]; then kill "$pid" 2>/dev/null || true; fi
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

log="$out/$name-app.log"
listing="$out/$name-windows.txt"
rm -f "$listing"
echo "capture $name: launching $app ($mode)"
AXION_PROFILE_DIR="$profile_base/profile" AXION_CONFIG_DIR="$profile_base/config" \
  "$app/Contents/MacOS/AxionMac" --lang "${AXION_CAPTURE_LANG:-de}" --appearance "$mode" \
  --seed-demo --capture-dir "$out" --capture-prefix "$name" --capture-after "$after" \
  --capture-linger "$linger" --capture-timeout "$timeout_s" "$@" \
  -NSAppSleepDisabled YES -ApplePersistenceIgnoreState YES \
  >"$log" 2>&1 &
pid=$!

# Wait for the app to quit (it does so after capturing). While it lingers, try screencapture.
shot=0
deadline=$((SECONDS + timeout_s + 15))
while kill -0 "$pid" 2>/dev/null && [ "$SECONDS" -lt "$deadline" ]; do
  if [ "$shot" = 0 ] && [ -s "$listing" ]; then
    shot=1
    while read -r number file; do
      screencapture -x -o -l "$number" "$out/$file.png" 2>/dev/null ||
        echo "screencapture of window $number failed (optional)"
    done <"$listing"
    screencapture -x "$out/$name-fullscreen.png" 2>/dev/null || echo "full-screen capture failed (optional)"
  fi
  sleep 1
done

status=0
if kill -0 "$pid" 2>/dev/null; then
  echo "the app is still running after $((timeout_s + 15)) s; killing it"
  kill "$pid" 2>/dev/null || true
  status=124
fi
wait "$pid" 2>/dev/null || status=$?
pid=""
echo "capture $name: app exit status $status"

echo "::group::app log $name"
cat "$log" || true
echo "::endgroup::"

ls -l "$out" | grep -- "$name" || true
if ! compgen -G "$out/$name-*-inapp.png" >/dev/null && ! compgen -G "$out/$name-*-cgwindow.png" >/dev/null &&
  ! compgen -G "$out/$name-*-layer.png" >/dev/null; then
  echo "::error::capture $name produced no PNG"
  exit 1
fi
