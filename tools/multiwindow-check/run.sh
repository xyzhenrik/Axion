#!/usr/bin/env bash
# Two windows of one account must share their logins, live (cookies).
#
#   tools/multiwindow-check/run.sh [path/to/axion] [scratch dir]
#
# Starts a test server, window A on /a (logs in as alice), then a second launch on /b, which the
# running Axion opens as a new window B in its process (`general.launch_new_window`). B must see
# alice's session; B logs out after 8 s (A must lose the session) and in as bob after 16 s (A
# must see bob); A logs in as carol 45 s after it started (B must see carol). Both windows share
# one Chromium profile, so localStorage is shared too (reported, information only). The launch
# must not leave an Axion process of its own. Everything runs on throwaway settings, profile and
# device key directories. Exit status 0: all checks passed.
set -u
here=$(cd "$(dirname "$0")" && pwd)
bin=${1:-$here/../../target/release/axion}
work=${2:-$(mktemp -d)}
mkdir -p "$work/config" "$work/profile" "$work/devkey"
port=$((18000 + RANDOM % 2000))
log="$work/server.log"
: >"$log"

cat >"$work/config/config.toml" <<'EOF'
[general]
onboarding_done = true
launch_new_window = true
default_browser_hint = false
desktop_integration = false
EOF

python3 -I "$here/server.py" "$port" >"$log" 2>"$work/server.err" &
server=$!
sleep 1

export AXION_CONFIG_DIR="$work/config" AXION_PROFILE_DIR="$work/profile" AXION_DEVICE_KEY_DIR="$work/devkey"
mkdir -p "$work/data" && mkdir -m 700 -p "$work/run"
export XDG_DATA_HOME="$work/data" XDG_RUNTIME_DIR="$work/run"
export AXION_NO_FOCUS=1 AXION_MONITOR=${AXION_MONITOR:-DP-3}
export AXION_CHROMIUM_SWITCHES=mute-audio,password-store=basic
run() { env -u WAYLAND_DISPLAY nice -n 19 "$bin" "$@"; }

run "http://127.0.0.1:$port/a" --quit-after=80 >"$work/a.log" 2>&1 &
a=$!
sleep 10
# The app's own path: a second launch is handed to A, which opens a new window for it in its
# process; the launch itself ends at once.
run "http://127.0.0.1:$port/b" >"$work/launch.log" 2>&1
echo "A=$a port=$port work=$work"
grep -q "already open" "$work/launch.log" && launch_ended=1 || launch_ended=0
sleep 55

wait "$a" 2>/dev/null
kill "$server" 2>/dev/null

python3 -I - "$log" "$launch_ended" <<'EOF'
import sys
launch_ended = sys.argv[2] == "1"
rows = [l.split() for l in open(sys.argv[1]) if l.strip()]
rows = [(float(t), w, s.split("=", 1)[1], ls.split("=", 1)[1]) for t, w, s, ls in rows]
b_rows = [r for r in rows if r[1] == "B"]
if not b_rows:
    print("FAIL: window B never reported"); sys.exit(1)
tb = b_rows[0][0]
def seen(window, start, end):
    return [r[2] for r in rows if r[1] == window and start <= r[0] < end]
def ls_seen(window, start, end):
    return sorted({r[3] for r in rows if r[1] == window and start <= r[0] < end})
checks = [
    ("the second launch handed its URL over and ended", launch_ended),
    ("B sees A's login (alice) when it opens", "alice" in seen("B", tb, tb + 7)),
    ("A loses the session after B logs out", "-" in seen("A", tb + 12, tb + 16)),
    ("A sees B's new login (bob)", "bob" in seen("A", tb + 20, tb + 30)),
    ("B sees A's new login (carol)", "carol" in seen("B", tb + 30, tb + 60)),
]
for name, ok in checks:
    print(("PASS" if ok else "FAIL") + ": " + name)
print("info: B localStorage at start:", ls_seen("B", tb, tb + 7), "A localStorage at the end:", ls_seen("A", tb + 20, tb + 60))
print("info: A sid over time:", [(round(r[0] - tb), r[2]) for r in rows if r[1] == "A" and r[0] >= tb - 2][::3])
sys.exit(0 if all(ok for _, ok in checks) else 1)
EOF
