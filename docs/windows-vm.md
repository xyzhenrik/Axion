# Windows test VM

Scripts: `tools/windows-vm/` (see its README for usage). Purpose: verify the Windows port
(roadmap.md section 6) by seeing and driving a real Windows 11 desktop from the host.

- QEMU/KVM, UEFI (OVMF), NVMe disk, e1000e NIC, VGA 1920x1080: all inbox drivers, no virtio ISO.
- TPM / Secure Boot / RAM / CPU checks bypassed via `LabConfig` in the answer file (no swtpm).
- Offline install (`restrict=on`), unactivated, no product key, local admin `axiontest`
  (throwaway password in `/home/henrik/axion-vm/config.env`).
- Runs at `nice 19` / `ionice idle`, 4 vCPUs, 8 GB, headless; never opens a host window.
- Guest control: QMP (screendump, keyboard, absolute mouse) plus a small PowerShell HTTP agent
  (run commands, copy files) behind `127.0.0.1:2222`.
- Snapshots are reflink copies on btrfs: `reset.sh` restores `clean` in a moment.
