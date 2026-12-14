#!/usr/bin/env bash
# A tab a page opened (a link with target=_blank, a sign-in popup: Chromium keeps its opener)
# must stay one tab, the selected one when shown, also after the memory planner unloaded it
# (the "tabs glitch, reload and no tab is selected any more after forms reached via links"
# reports).
#
#   tools/tab-selection-check/run.sh [path/to/axion] [scratch dir]
#
# Starts a test server and Axion on its opener page with tabs unloaded after 15 s in the
# background, then (click probe): 6 s clicks a link to a form in a new tab, 9 s shows the
# opener again (its tab in the tab bar), 30 s shows the form's tab again (it was unloaded:
# it loads again), 34 s presses the form's Sign in (POST, 303), 40 s capture. Everything runs
# on throwaway settings, profile and device key directories.
# Exit status 0: the window kept two tabs, the form's page was opened once by the link (and
# loaded again on restore), the sign-in went through, and no selection repair was needed.
set -u
here=$(cd "$(dirname "$0")" && pwd)
bin=${1:-$here/../../target/release/axion}
work=${2:-$(mktemp -d)}
mkdir -p "$work/config" "$work/profile" "$work/devkey" "$work/data"
mkdir -m 700 -p "$work/run"
port=$((20000 + RANDOM % 2000))

cat >"$work/config/config.toml" <<'EOF'
[general]
onboarding_done = true
default_browser_hint = false
desktop_integration = false

[tabs]
freeze_after_minutes = 0.1
discard_after_minutes = 0.25
check_interval_seconds = 1.0
EOF

python3 -I "$here/server.py" "$port" >"$work/server.log" 2>"$work/server.err" &
server=$!
trap 'kill $server 2>/dev/null' EXIT
sleep 1

export AXION_CONFIG_DIR="$work/config" AXION_PROFILE_DIR="$work/profile" AXION_DEVICE_KEY_DIR="$work/devkey"
export XDG_DATA_HOME="$work/data" XDG_RUNTIME_DIR="$work/run"
export AXION_NO_FOCUS=1 AXION_MONITOR=${AXION_MONITOR:-DP-3}
export AXION_CHROMIUM_SWITCHES=mute-audio,password-store=basic
export RUST_LOG=${RUST_LOG:-info,axion_app::browser=debug,axion_engine=debug}
# Tab bar places (logical px in a 1440 px wide window with the sidebar docked): first tab at
# 570,80, second at 1150,80. A press and release on the spot is a click in the chrome.
first=${FIRST_TAB:-570,80}
second=${SECOND_TAB:-1150,80}
export AXION_CLICK_PROBE=${AXION_CLICK_PROBE:-"6:170,50;9:drag:$first>$first@0.1;30:drag:$second>$second@0.1;34:170,170"}

env -u WAYLAND_DISPLAY nice -n 19 "$bin" "http://127.0.0.1:$port/" --size=1440x900 \
    --capture="$work/end.png" --after=40 >"$work/axion.log" 2>&1
status=$?
plain=$(sed 's/\x1b\[[0-9;]*m//g' "$work/axion.log")
echo "axion exit $status, work=$work"
echo "--- server"
cat "$work/server.log"
echo "--- tabs"
grep -E "not the selected tab|tab lifecycle|popup|page asks for a window|a page's window|tab opened" <<<"$plain" | cut -c1-220 | head -40
fail=0
check() {
    if eval "$2"; then echo "ok:   $1"; else echo "FAIL: $1"; fail=1; fi
}
check "no selection repair" '! grep -q "not the selected tab of the shown set" <<<"$plain"'
check "the form's tab was given one tab" '[ "$(grep -c "a page opened a window: new tab" <<<"$plain")" = 1 ]'
check "the form's tab was unloaded" 'grep -q "state=Discarded" <<<"$plain"'
check "the sign-in went through" 'grep -q "POST /submit?n=blank" "$work/server.log"'
exit $fail
