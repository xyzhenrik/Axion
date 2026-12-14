#!/usr/bin/env bash
# Launches the iOS app on a booted simulator and takes a screenshot (CI; works on any Mac).
# Usage: apple/scripts/ios-capture.sh UDID OUT_DIR NAME light|dark [extra app arguments...]
#   e.g. ios-capture.sh "$IPHONE" shots iphone-light-settings light --open-settings
#
# The app must be installed (ios-sim.sh prepare). Every launch starts the app fresh with
# `--lang` (AXION_CAPTURE_LANG, default de), `--appearance MODE` and `--seed-demo`; the
# simulator's own appearance is switched too. Waits AXION_CAPTURE_AFTER seconds (default 8),
# then `simctl io screenshot` (works headless) writes OUT_DIR/NAME.png.
# The app's stderr goes to OUT_DIR/NAME-app.log and is printed into the job log.
# Exits 1 when no PNG was written.
set -euo pipefail

udid="$1"
out="$2"
name="$3"
mode="$4"
shift 4

bundle="${AXION_IOS_BUNDLE:-org.axionbrowser.Axion}"
after="${AXION_CAPTURE_AFTER:-8}"
lang="${AXION_CAPTURE_LANG:-de}"

mkdir -p "$out"
out="$(cd "$out" && pwd)"

xcrun simctl ui "$udid" appearance "$mode" || echo "could not switch the simulator appearance (optional)"
xcrun simctl terminate "$udid" "$bundle" >/dev/null 2>&1 || true

echo "capture $name: launching $bundle ($mode, $lang) $*"
xcrun simctl launch --stdout="$out/$name-stdout.log" --stderr="$out/$name-app.log" \
  "$udid" "$bundle" --lang "$lang" --appearance "$mode" --seed-demo "$@"

sleep "$after"
status=0
xcrun simctl io "$udid" screenshot --type=png "$out/$name.png" || status=1
xcrun simctl terminate "$udid" "$bundle" >/dev/null 2>&1 || true

echo "::group::app log $name"
cat "$out/$name-app.log" 2>/dev/null || true
cat "$out/$name-stdout.log" 2>/dev/null || true
echo "::endgroup::"

if [ ! -s "$out/$name.png" ]; then
  echo "::error::capture $name produced no PNG"
  exit 1
fi
exit "$status"
