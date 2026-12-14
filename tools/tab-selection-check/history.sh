#!/usr/bin/env bash
# A tab the memory planner unloaded keeps its back/forward list, scroll position and (with
# `tabs.restore_form_state`) form contents: shown again, Back and Forward still go to the
# pages it had (the "kann nicht mehr zurück" report).
#
#   tools/tab-selection-check/history.sh [path/to/axion] [scratch dir]
#
# Starts the test server and Axion on /chain?n=1 with tabs unloaded after 15 s in the
# background, then (click probe): 3 s and 6 s follow the chain to page 3 (which scrolls down
# and fills its field), 9 s opens another page in a new tab (page 3's tab goes to the
# background and is unloaded), 30 s shows the chain's tab again (page 3 loads again), 36 s
# Back, 40 s Back, 44 s Forward, 48 s Forward, 54 s capture. Then a second launch on the same
# profile restores the session and goes Back twice. Everything runs on throwaway settings,
# profile and device key directories.
# Exit status 0: the tab was unloaded, came back on page 3 scrolled down with its field
# filled, Back/Back/Forward/Forward loaded pages 2, 1, 2, 3 in that order, and the restored
# session's tab went back to pages 2 and 1.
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
restore_form_state = true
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
# Chrome places (logical px in a 1440 px wide window with the sidebar docked): the first tab
# (its row in the sidebar), Back and Forward. A press and release on the spot is a click in
# the chrome.
first=${FIRST_TAB:-140,116}
back=${BACK:-301,30}
forward=${FORWARD:-343,30}
export AXION_CLICK_PROBE=${AXION_CLICK_PROBE:-"3:170,50;6:170,50;9:170,130;30:drag:$first>$first@0.1;36:drag:$back>$back@0.1;40:drag:$back>$back@0.1;44:drag:$forward>$forward@0.1;48:drag:$forward>$forward@0.1"}

env -u WAYLAND_DISPLAY nice -n 19 "$bin" "http://127.0.0.1:$port/chain?n=1" --size=1440x900 \
    --capture="$work/end.png" --after="${AFTER:-54}" >"$work/axion.log" 2>&1
status=$?
plain=$(sed 's/\x1b\[[0-9;]*m//g' "$work/axion.log")
echo "axion exit $status, work=$work"
echo "--- server"
cat "$work/server.log"
echo "--- tabs"
grep -E "tab lifecycle|restored tab|page state is kept" <<<"$plain" | cut -c1-220 | head -40
fail=0
check() {
    if eval "$2"; then echo "ok:   $1"; else echo "FAIL: $1"; fail=1; fi
}
# The chain pages in the order they were loaded.
loads=$(awk '$2 == "PAGE" && $3 ~ /^chain-loaded-/ { sub("chain-loaded-", "", $3); printf "%s", $3 }' "$work/server.log")
check "the chain's tab was unloaded" 'grep -q "state=Discarded" <<<"$plain"'
check "pages loaded 1 2 3, page 3 again, then 2 1 2 3 (got $loads)" '[ "$loads" = "12332123" ]'
check "page 3 came back scrolled down" '[ "$(grep -c "chain-3-scroll-1500" "$work/server.log")" -ge 2 ]'
check "page 3 came back with its field filled" '[ "$(grep -c "chain-3-field-typed-by-user" "$work/server.log")" -ge 2 ]'

# Second launch on the same profile: the session comes back on page 3 and keeps its list
# (10 s Back, 14 s Back: pages 2 and 1).
before=$(wc -l <"$work/server.log")
AXION_CLICK_PROBE="10:drag:$back>$back@0.1;14:drag:$back>$back@0.1" \
    env -u WAYLAND_DISPLAY nice -n 19 "$bin" --size=1440x900 \
    --capture="$work/session.png" --after=18 >"$work/axion-session.log" 2>&1
echo "--- server (second launch)"
tail -n +"$((before + 1))" "$work/server.log"
loads=$(tail -n +"$((before + 1))" "$work/server.log" |
    awk '$2 == "PAGE" && $3 ~ /^chain-loaded-/ { sub("chain-loaded-", "", $3); printf "%s", $3 }')
check "the restored session went back through pages 2 and 1 (got $loads)" '[ "$loads" = "321" ]'
exit $fail
