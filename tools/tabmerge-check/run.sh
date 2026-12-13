#!/usr/bin/env bash
# A tab dropped on another window of the account joins it (see src/window_registry.rs).
#
#   tools/tabmerge-check/run.sh [path/to/axion] [scratch dir]
#
# The capture harness cannot drag between processes, so window B plays the dragged tab's window
# with `AXION_MERGE_AID=S` (extra windows only): S seconds after it started it reads the
# registry, "hovers" over the first other window's tab zone, lets go there 1.5 s later and, once
# that window answers, closes. Window A (the hub) must then show B's tab (screenshot
# `after.png`, taken at the end) and B's process must be gone. Checks, from A's log:
#   1. A published itself and B hovered over A       ("tab merge aid: hovering")
#   2. B offered its tab                              ("tab merge: offering the tab")
#   3. A adopted it                                   ("tab merge: a tab was dropped on this window")
#   4. B closed only after A's answer                 ("the other window has the tab")
#   5. B's process exited
# Everything runs on throwaway settings, profile and device key directories (and never grabs
# the focus: AXION_NO_FOCUS). Exit status 0: all checks passed.
set -u
here=$(cd "$(dirname "$0")" && pwd)
bin=${1:-$here/../../target/release/axion}
work=${2:-$(mktemp -d)}
mkdir -p "$work/config" "$work/profile" "$work/devkey" "$work/site"
port=$((20000 + RANDOM % 2000))

cat >"$work/config/config.toml" <<'EOF'
[general]
onboarding_done = true
launch_new_window = true
default_browser_hint = false
desktop_integration = false

[layout]
hide_single_tab_bar = false
EOF
echo '<title>Page A</title><h1>A</h1>' >"$work/site/a.html"
echo '<title>Page B</title><h1>B</h1>' >"$work/site/b.html"

(cd "$work/site" && exec python3 -I -m http.server "$port" --bind 127.0.0.1) >"$work/server.log" 2>&1 &
server=$!
sleep 1

export AXION_CONFIG_DIR="$work/config" AXION_PROFILE_DIR="$work/profile" AXION_DEVICE_KEY_DIR="$work/devkey"
export AXION_NO_FOCUS=1 AXION_MONITOR=${AXION_MONITOR:-DP-3} RUST_LOG=${RUST_LOG:-info}
export AXION_CHROMIUM_SWITCHES=mute-audio,password-store=basic
# Window B (started by A, so it inherits these) acts after this many seconds and lets go after
# AXION_MERGE_HOLD ms (default 1500; with AFTER=<s> the screenshot can catch A's gap open).
export AXION_MERGE_AID=${AXION_MERGE_AID:-9}
run() { env -u WAYLAND_DISPLAY nice -n 19 "$bin" "$@"; }

run "http://127.0.0.1:$port/a.html" "http://127.0.0.1:$port/a.html?second" --quit-after=70 --capture="$work/after.png" --after=${AFTER:-45} >"$work/a.log" 2>&1 &
a=$!
sleep 10
run "http://127.0.0.1:$port/b.html" >"$work/launch.log" 2>&1
find_b() {
    for p in $(pgrep -f -- "--new-window"); do
        [ "$p" != "$a" ] && grep -qz "AXION_PROFILE_DIR=$work/profile" "/proc/$p/environ" 2>/dev/null && echo "$p"
    done | head -1
}
b=
for _ in 1 2 3 4 5 6 7 8 9 10; do
    sleep 1
    b=$(find_b)
    [ -n "$b" ] && break
done
echo "A=$a B=${b:-none} port=$port work=$work"
# B hovers after its own start + the aid delay, lets go 1.5 s later and closes on the answer.
sleep 40
b_alive=no
[ -n "${b:-}" ] && kill -0 "$b" 2>/dev/null && b_alive=yes
wait "$a" 2>/dev/null
kill "$server" 2>/dev/null
[ "$b_alive" = yes ] && kill "$b" 2>/dev/null

fail=0
check() {
    if grep -q -- "$2" "$work/a.log"; then echo "ok   $1"; else echo "FAIL $1 (no \"$2\" in a.log)"; fail=1; fi
}
check "B hovered over A's strip" "tab merge aid: hovering"
check "B offered its tab" "tab merge: offering the tab"
check "A adopted the tab" "tab merge: a tab was dropped on this window"
check "B closed after A's answer" "the other window has the tab"
if [ "$b_alive" = no ]; then echo "ok   B's process exited"; else echo "FAIL B's process still ran"; fail=1; fi
[ -s "$work/after.png" ] && echo "screenshot: $work/after.png" || { echo "FAIL no screenshot"; fail=1; }
exit $fail
