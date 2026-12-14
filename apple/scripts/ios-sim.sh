#!/usr/bin/env bash
# iOS Simulator helpers for CI (works on any Mac with Xcode).
#   ios-sim.sh pick iphone|ipad      print "UDID<TAB>NAME<TAB>RUNTIME" of an available simulator:
#                                    the newest iOS runtime the selected Xcode's SDK supports,
#                                    a Pro/Air model when there is one
#   ios-sim.sh prepare UDID APP      boot UDID, wait until it is up, set a clean status bar and
#                                    install APP (an .app built for the simulator)
#   ios-sim.sh shutdown UDID         shut it down again
set -euo pipefail

command="${1:-}"
shift || true

case "$command" in
  pick)
    kind="${1:?usage: ios-sim.sh pick iphone|ipad}"
    sdk="$(xcrun --sdk iphonesimulator --show-sdk-version 2>/dev/null || echo 99.0)"
    xcrun simctl list devices available -j | python3 -c '
import json, re, sys

kind, sdk = sys.argv[1], sys.argv[2]

def version(text):
    numbers = [int(n) for n in re.findall(r"\d+", text)[:2]]
    return tuple(numbers + [0] * (2 - len(numbers)))

limit = version(sdk)
devices = json.load(sys.stdin)["devices"]
runtimes = [r for r in devices if "SimRuntime.iOS-" in r]
runtimes.sort(key=lambda r: version(r.split("iOS-", 1)[1].replace("-", ".")), reverse=True)
usable = [r for r in runtimes if version(r.split("iOS-", 1)[1].replace("-", ".")) <= limit] or runtimes
preferred = {
    "iphone": ["iPhone 16 Pro", "iPhone 17 Pro", "iPhone 16", "iPhone 17", "iPhone 15 Pro", "iPhone"],
    "ipad": ["iPad Pro 11", "iPad Pro (11", "iPad Air 11", "iPad Air (5", "iPad Air", "iPad Pro", "iPad"],
}[kind]
for runtime in usable:
    available = [d for d in devices[runtime] if d.get("isAvailable", True)]
    for prefix in preferred:
        for device in available:
            if device["name"].startswith(prefix):
                print(device["udid"], device["name"], runtime, sep="\t")
                sys.exit(0)
sys.stderr.write("no available %s simulator (SDK %s); runtimes: %s\n" % (kind, sdk, ", ".join(runtimes)))
sys.exit(1)
' "$kind" "$sdk"
    ;;
  prepare)
    udid="${1:?usage: ios-sim.sh prepare UDID APP}"
    app="${2:?usage: ios-sim.sh prepare UDID APP}"
    xcrun simctl boot "$udid" 2>/dev/null || echo "simulator $udid was already booted"
    xcrun simctl bootstatus "$udid" -b
    xcrun simctl status_bar "$udid" override --time "9:41" --batteryState charged --batteryLevel 100 \
      --cellularBars 4 --wifiBars 3 || echo "status bar override failed (optional)"
    xcrun simctl install "$udid" "$app"
    echo "installed $app on $udid"
    ;;
  shutdown)
    udid="${1:?usage: ios-sim.sh shutdown UDID}"
    xcrun simctl shutdown "$udid" || true
    ;;
  *)
    echo "usage: ios-sim.sh pick iphone|ipad | prepare UDID APP | shutdown UDID" >&2
    exit 2
    ;;
esac
