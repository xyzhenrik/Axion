#!/usr/bin/env bash
# Restore the working disk from a snapshot (default "clean"), or save one:
#   reset.sh [NAME]          restore disk.raw + OVMF vars from disk-NAME.raw
#   reset.sh --save NAME     save the current (stopped) disk as snapshot NAME
# Snapshots are reflink copies (instant and space-free on btrfs).
set -euo pipefail
. "$(dirname "$(readlink -f "$0")")/common.sh"

vm_running && { echo "stop the VM first" >&2; exit 1; }
if [ "${1:-}" = "--save" ]; then
    N="${2:?name}"
    cp --reflink=auto "$DISK" "$AXION_VM_DIR/disk-$N.raw"
    cp "$VARS" "$AXION_VM_DIR/OVMF_VARS-$N.fd"
    echo "saved snapshot $N"
    exit 0
fi
N="${1:-clean}"
[ -f "$AXION_VM_DIR/disk-$N.raw" ] || { echo "no snapshot $N" >&2; exit 1; }
rm -f "$DISK"
cp --reflink=auto "$AXION_VM_DIR/disk-$N.raw" "$DISK"
cp "$AXION_VM_DIR/OVMF_VARS-$N.fd" "$VARS"
echo "restored snapshot $N"
