#!/usr/bin/env bash
# Launches the iOS app on a booted simulator and takes a screenshot (CI; works on any Mac).
# Usage: apple/scripts/ios-capture.sh UDID OUT_DIR NAME light|dark [extra app arguments...]
#   e.g. ios-capture.sh "$IPHONE" shots iphone-light-settings light --open-settings
#
# The app must be installed (ios-sim.sh prepare). Every launch starts the app fresh with
# `--lang` (AXION_CAPTURE_LANG, default de), `--appearance MODE` and `--seed-demo`; the
# simulator's own appearance is switched too. Waits AXION_CAPTURE_AFTER seconds (default 8;
# with --show-tabs/--quick-access/--open-settings/--scroll-demo/--demo-audio it waits for the app's
# `capture-ready` log line instead, max AXION_CAPTURE_READY_TIMEOUT s, default 60),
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

# Launch-option states (overview, sheets, scrolled page) are event-driven: the app prints
# `[axion-ios] capture-ready: NAME` once the state is on screen and settled. Everything else
# (and a missing marker after AXION_CAPTURE_READY_TIMEOUT seconds) uses the fixed delay.
ready_timeout="${AXION_CAPTURE_READY_TIMEOUT:-60}"
event_driven=0
for arg in "$@"; do
  case "$arg" in
    --show-tabs|--quick-access|--open-settings|--scroll-demo|--demo-audio) event_driven=1 ;;
  esac
done
if [ "$event_driven" = 1 ]; then
  waited=0
  until grep -qs "capture-ready:" "$out/$name-app.log" "$out/$name-stdout.log"; do
    if [ "$waited" -ge "$ready_timeout" ]; then
      echo "::warning::capture $name: no capture-ready marker after ${ready_timeout}s, taking the screenshot anyway"
      break
    fi
    sleep 1
    waited=$((waited + 1))
  done
  if [ "$waited" -lt "$ready_timeout" ]; then
    echo "capture $name: ready after ${waited}s, settling 2s"
    sleep 2
  fi
else
  sleep "$after"
fi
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
