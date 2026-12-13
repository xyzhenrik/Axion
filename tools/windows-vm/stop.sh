#!/usr/bin/env bash
# Stop the VM: ACPI shutdown through QMP, then (only if needed or --force) kill the
# QEMU pid that start.sh/create.sh recorded. Never touches other processes.
set -euo pipefail
. "$(dirname "$(readlink -f "$0")")/common.sh"

vm_running || { echo "VM is not running"; rm -f "$PIDFILE"; exit 0; }
PID=$(cat "$PIDFILE")
grep -aq axion-win11 "/proc/$PID/cmdline" || { echo "pid $PID is not our QEMU, refusing" >&2; exit 1; }
if [ "${1:-}" != "--force" ]; then
    python3 "$VM_TOOLS_DIR/vm.py" shutdown || true
fi
if kill -0 "$PID" 2>/dev/null; then
    echo "killing QEMU pid $PID"
    kill "$PID"
    sleep 2
fi
rm -f "$PIDFILE"
echo "stopped"
