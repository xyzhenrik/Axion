#!/usr/bin/env bash
# Unattended Windows 11 installation into /home/henrik/axion-vm (see README.md).
# Run in the background:  nohup tools/windows-vm/create.sh > /home/henrik/axion-vm/install.log 2>&1 &
# The guest is OFFLINE during setup (QEMU user-net restrict=on). The finished disk is
# saved as the "clean" snapshot (disk-clean.raw + OVMF_VARS-clean.fd, reflink copies).
set -euo pipefail
. "$(dirname "$(readlink -f "$0")")/common.sh"

FORCE=0
[ "${1:-}" = "--force" ] && FORCE=1
log() { echo "[$(date +%H:%M:%S)] $*"; }

[ -f "$ISO" ] || { echo "ISO not found: $ISO" >&2; exit 1; }
[ -r /dev/kvm ] && [ -w /dev/kvm ] || { echo "/dev/kvm not usable" >&2; exit 1; }
find_ovmf
if vm_running; then echo "a VM is already running (pid $(cat "$PIDFILE")); stop it first" >&2; exit 1; fi
if [ -e "$DISK" ] && [ "$FORCE" != 1 ]; then
    echo "$DISK exists; use --force to overwrite it" >&2
    exit 1
fi

T0=$(date +%s)
log "creating $VM_DISK_SIZE sparse raw disk (no qemu-img on this host)"
rm -f "$DISK" "$VARS"
truncate -s "$VM_DISK_SIZE" "$DISK"
cp "$OVMF_VARS_TEMPLATE" "$VARS"
python3 "$VM_TOOLS_DIR/gen-unattend.py"

build_args install
log "starting QEMU (nice 19, ionice idle, $VM_SMP vCPUs, $VM_MEM), VNC 127.0.0.1:$((5900 + VNC_DISPLAY))"
VM_NET=0 launch_qemu
PID=$(cat "$PIDFILE")
log "qemu pid $PID"

# "Press any key to boot from CD or DVD": tap space for the first 12 s (longer would press setup buttons).
python3 "$VM_TOOLS_DIR/vm.py" spam-key spc 12 || true

log "waiting for setup to finish (the guest agent answers after the first logon)"
N=0
DEADLINE=$((T0 + 4 * 3600))
until python3 -c "import sys; sys.path.insert(0, '$VM_TOOLS_DIR'); import vm; sys.exit(0 if vm.agent_alive() else 1)"; do
    vm_running || { log "QEMU exited unexpectedly"; exit 1; }
    [ "$(date +%s)" -lt "$DEADLINE" ] || { log "timeout after 4 h"; exit 1; }
    N=$((N + 1))
    if [ $((N % 2)) = 0 ]; then
        python3 "$VM_TOOLS_DIR/vm.py" screenshot "$AXION_VM_DIR/shots/install-latest.png" >/dev/null 2>&1 || true
        log "still installing ($(( ($(date +%s) - T0) / 60 )) min), screenshot: shots/install-latest.png"
    fi
    sleep 60
done
T1=$(date +%s)
log "agent is up after $(( (T1 - T0) / 60 )) min; waiting 60 s for the desktop to settle"
sleep 60
python3 "$VM_TOOLS_DIR/vm.py" screenshot "$AXION_VM_DIR/shots/first-desktop.png" || true

log "shutting down (ACPI)"
python3 "$VM_TOOLS_DIR/vm.py" shutdown || true
if vm_running; then
    log "ACPI shutdown did not finish; killing recorded pid $PID"
    kill "$PID"
    sleep 3
fi
cp --reflink=auto "$DISK" "$AXION_VM_DIR/disk-clean.raw"
cp "$VARS" "$AXION_VM_DIR/OVMF_VARS-clean.fd"
log "clean snapshot saved. Total install time: $(( ($(date +%s) - T0) / 60 )) min"
