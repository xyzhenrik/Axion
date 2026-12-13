#!/usr/bin/env bash
# Shared settings and helpers for the Windows test VM scripts. Source, do not run.
# Everything that is machine specific or secret lives in $AXION_VM_DIR/config.env
# (created on first use, never committed).

AXION_VM_DIR="${AXION_VM_DIR:-/home/henrik/axion-vm}"
VM_TOOLS_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
mkdir -p "$AXION_VM_DIR" "$AXION_VM_DIR/run" "$AXION_VM_DIR/shots"

CONFIG="$AXION_VM_DIR/config.env"
if [ ! -f "$CONFIG" ]; then
    umask 077
    {
        echo "# Axion Windows VM settings (not in git). Edit freely."
        echo "ISO=/home/henrik/Dokumente/ISOs/Windows11_Client_x64_de-de_26300_9457.iso"
        echo "VM_SMP=4"
        echo "VM_MEM=8G"
        echo "VM_DISK_SIZE=80G"
        echo "VNC_DISPLAY=17          # VNC on 127.0.0.1:5900+N, localhost only"
        echo "AGENT_PORT=2222         # host side of the guest agent forward"
        echo "GUEST_USER=axiontest"
        echo "GUEST_PASSWORD=$(python3 -c 'import secrets,string;a=string.ascii_letters+string.digits;print("".join(secrets.choice(a) for _ in range(16)))')"
        echo "AGENT_TOKEN=$(python3 -c 'import secrets;print(secrets.token_hex(16))')"
        echo "IMAGE_INDEX=1           # edition index inside install.wim"
    } > "$CONFIG"
    umask 022
fi
# shellcheck disable=SC1090
. "$CONFIG"

DISK="$AXION_VM_DIR/disk.raw"
VARS="$AXION_VM_DIR/OVMF_VARS.fd"
RUN="$AXION_VM_DIR/run"
PIDFILE="$RUN/qemu.pid"
QMP_SOCK="$RUN/qmp.sock"
QEMU="${QEMU:-/usr/bin/qemu-system-x86_64}"

find_ovmf() {
    local d c
    for d in /usr/share/edk2/x64 /usr/share/OVMF /usr/share/edk2-ovmf/x64 /usr/share/edk2/ovmf; do
        for c in OVMF_CODE.4m.fd OVMF_CODE_4M.fd OVMF_CODE.fd; do
            if [ -f "$d/$c" ]; then
                OVMF_CODE="$d/$c"
                OVMF_VARS_TEMPLATE="$d/${c/CODE/VARS}"
                [ -f "$OVMF_VARS_TEMPLATE" ] && return 0
            fi
        done
    done
    echo "OVMF not found: install the pacman package edk2-ovmf" >&2
    return 1
}

vm_running() {
    [ -f "$PIDFILE" ] && kill -0 "$(cat "$PIDFILE")" 2>/dev/null
}

# Build the common QEMU argument list into the array QEMU_ARGS.
# $1 = "install" (ISO + unattend drive attached) or "run".
# VM_NET=1 opens the guest's network (default: restrict=on, no host/internet access).
build_args() {
    local mode="$1"
    find_ovmf || return 1
    local restrict=on
    [ "${VM_NET:-0}" = 1 ] && restrict=off
    QEMU_ARGS=(
        -name axion-win11
        -machine q35,accel=kvm
        -cpu host,hv-relaxed,hv-vapic,hv-time,hv-spinlocks=0x1fff
        -smp "$VM_SMP" -m "$VM_MEM"
        -drive "if=pflash,format=raw,readonly=on,file=$OVMF_CODE"
        -drive "if=pflash,format=raw,file=$VARS"
        -drive "file=$DISK,format=raw,if=none,id=sys,discard=unmap,aio=threads"
        -device "nvme,drive=sys,serial=axion0,bootindex=2"
        -device qemu-xhci,id=xhci
        -device usb-kbd -device usb-tablet
        -device "VGA,xres=${VM_XRES:-1920},yres=${VM_YRES:-1080},vgamem_mb=64"
        -netdev "user,id=n0,restrict=$restrict,hostfwd=tcp:127.0.0.1:$AGENT_PORT-:8765"
        -device e1000e,netdev=n0
        -rtc base=localtime
        -display none
        -vnc "127.0.0.1:$VNC_DISPLAY"
        -qmp "unix:$QMP_SOCK,server,nowait"
        -pidfile "$PIDFILE"
        -daemonize
    )
    if [ "$mode" = install ]; then
        QEMU_ARGS+=(
            -device ich9-ahci,id=ahci
            -drive "if=none,id=cd,media=cdrom,readonly=on,file=$ISO"
            -device ide-cd,drive=cd,bus=ahci.0,bootindex=1
            -drive "if=none,id=unat,format=raw,file=fat:rw:$AXION_VM_DIR/unattend"
            -device usb-storage,drive=unat,removable=on
        )
    fi
}

# Start QEMU at low priority. Refuses to start a second instance.
launch_qemu() {
    if vm_running; then echo "VM already running (pid $(cat "$PIDFILE"))" >&2; return 1; fi
    rm -f "$QMP_SOCK" "$PIDFILE"
    nice -n 19 ionice -c3 "$QEMU" "${QEMU_ARGS[@]}"
}
