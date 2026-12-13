#!/usr/bin/env bash
# Start the installed VM headless (nice 19, ionice idle, VNC on localhost only).
#   start.sh                    continue with the current disk
#   start.sh --snapshot NAME    first restore snapshot NAME ("clean" is made by create.sh), then boot
#   start.sh --net              open the guest's network (default: isolated, no internet)
set -euo pipefail
. "$(dirname "$(readlink -f "$0")")/common.sh"

SNAP=""
VM_NET=0
while [ $# -gt 0 ]; do
    case "$1" in
        --snapshot) SNAP="$2"; shift 2 ;;
        --net) VM_NET=1; shift ;;
        *) echo "usage: start.sh [--snapshot NAME] [--net]" >&2; exit 2 ;;
    esac
done
export VM_NET
vm_running && { echo "VM already running (pid $(cat "$PIDFILE"))" >&2; exit 1; }
[ -n "$SNAP" ] && "$VM_TOOLS_DIR/reset.sh" "$SNAP"
[ -f "$DISK" ] || { echo "no disk yet: run create.sh first" >&2; exit 1; }
build_args run
launch_qemu
echo "VM started, pid $(cat "$PIDFILE"); VNC 127.0.0.1:$((5900 + VNC_DISPLAY)); wait with: vm.py wait"
