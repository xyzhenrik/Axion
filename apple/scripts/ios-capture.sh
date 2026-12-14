#!/usr/bin/env bash
# Launches the iOS app on a booted simulator and takes a screenshot (CI; works on any Mac).
# Usage: apple/scripts/ios-capture.sh UDID OUT_DIR NAME light|dark [extra app arguments...]
#   e.g. ios-capture.sh "$IPHONE" shots iphone-light-settings light --open-settings
#
# The app must be installed (ios-sim.sh prepare). Every launch starts the app fresh with
# `--lang` (AXION_CAPTURE_LANG, default de), `--appearance MODE`, `--seed-demo` and
# `--fresh-session` (the tabs of an earlier capture are not restored); the simulator's own
# appearance is switched too.
# Session restore test: AXION_CAPTURE_PRELAUNCH="ARGS" first launches the app with ARGS (and
# --fresh-session), waits for its `session saved` log line plus AXION_CAPTURE_PRELAUNCH_SETTLE
# seconds (default 10: the pages load and their titles are saved), terminates it, then launches
# it again in the same data container WITHOUT --fresh-session and waits for
# `capture-ready: restored-session`. The first launch's log is OUT_DIR/NAME-first-app.log.
# Waits AXION_CAPTURE_AFTER seconds (default 8;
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

ready_timeout="${AXION_CAPTURE_READY_TIMEOUT:-60}"
fresh="--fresh-session"
event_driven=0
if [ -n "${AXION_CAPTURE_PRELAUNCH:-}" ]; then
  first_log="$out/$name-first-app.log"
  echo "capture $name: first launch (session to restore): $AXION_CAPTURE_PRELAUNCH"
  # Word splitting of the argument list is intended.
  # shellcheck disable=SC2086
  xcrun simctl launch --stdout="$out/$name-first-stdout.log" --stderr="$first_log" \
    "$udid" "$bundle" --lang "$lang" --appearance "$mode" --seed-demo --fresh-session $AXION_CAPTURE_PRELAUNCH
  waited=0
  until grep -qs "session saved:" "$first_log"; do
    if [ "$waited" -ge "$ready_timeout" ]; then
      echo "::warning::capture $name: the first launch logged no saved session after ${ready_timeout}s"
      break
    fi
    sleep 1
    waited=$((waited + 1))
  done
  sleep "${AXION_CAPTURE_PRELAUNCH_SETTLE:-10}"
  # The same app and data container: the next launch reads what this one saved.
  xcrun simctl terminate "$udid" "$bundle" >/dev/null 2>&1 || true
  echo "::group::first launch log $name"
  cat "$first_log" 2>/dev/null || true
  echo "::endgroup::"
  sleep 2
  fresh=""
  event_driven=1
fi

echo "capture $name: launching $bundle ($mode, $lang) $fresh $*"
# $fresh is one word or empty (then no argument at all).
# shellcheck disable=SC2086
xcrun simctl launch --stdout="$out/$name-stdout.log" --stderr="$out/$name-app.log" \
  "$udid" "$bundle" --lang "$lang" --appearance "$mode" --seed-demo $fresh "$@"

# Launch-option states (overview, sheets, scrolled page, restored session) are event-driven: the
# app prints `[axion-ios] capture-ready: NAME` once the state is on screen and settled.
# Everything else (and a missing marker after AXION_CAPTURE_READY_TIMEOUT seconds) uses the
# fixed delay.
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
