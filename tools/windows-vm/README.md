# Windows 11 test VM (QEMU/KVM)

Scripted rig to test Axion's Windows port like a human would: see the screen, move the
mouse, type, run commands, copy files. See also `docs/windows-vm.md`.

Everything lives outside the repo in `/home/henrik/axion-vm/` (override: `AXION_VM_DIR`):
`disk.raw`, snapshots `disk-NAME.raw`, `config.env` (guest password, agent token, CPU/RAM;
generated on first use, never committed), `install.log`, `shots/`, `run/`.

## Host requirements

- `qemu-system-x86_64` (package `qemu-system-x86`), `/dev/kvm` usable, `edk2-ovmf`, Python 3
  (stdlib only), `7z` is not needed. No `qemu-img`, `swtpm`, `xorriso` needed:
  the disk is a sparse raw file, snapshots are `cp --reflink` copies (btrfs/xfs), the TPM
  and Secure Boot checks are bypassed with `LabConfig` values, the unattend files travel on
  a QEMU virtual FAT USB drive.
- The VM runs under `nice -n 19` + `ionice -c3`, 4 vCPUs / 8 GB by default (`VM_SMP`,
  `VM_MEM` in `config.env`), no window (`-display none`), VNC only on 127.0.0.1:5917.

## Scripts

| Script | Purpose |
|---|---|
| `create.sh [--force]` | unattended install (offline), then saves the `clean` snapshot. Run with `nohup`, log to `install.log`. |
| `start.sh [--snapshot NAME] [--net]` | boot headless; `--snapshot` restores first; `--net` opens the guest network (default: isolated) |
| `stop.sh [--force]` | ACPI shutdown via QMP, then kill only the recorded QEMU pid |
| `reset.sh [NAME]` / `reset.sh --save NAME` | restore / save a snapshot (VM stopped) |
| `vm.py` | Python API and CLI (below) |
| `selftest.py` | boots clean, screenshot, `ver`, file round trip, Notepad via keyboard, shutdown |

## Driving the guest (`vm.py`)

```python
import sys; sys.path.insert(0, "tools/windows-vm"); import vm
vm.wait_for_boot()                       # waits for the guest agent
vm.screenshot("/home/henrik/axion-vm/shots/a.png")   # QMP screendump, PNG
vm.key("win+r"); vm.type_text("notepad\n")           # German layout; layout="us" available
vm.mouse_click(960, 540); vm.mouse_drag(1, 1, 300, 200); vm.mouse_scroll(960, 540, -3)
vm.run("ver")                            # -> (exit, output) via cmd.exe
vm.run(r"C:\axion-test\axion.exe", detach=True)      # GUI app on the visible desktop
vm.copy_in("a.txt", r"C:\axion-test\a.txt"); vm.copy_out(r"C:\axion-test\a.txt", "b.txt")
```

CLI: `vm.py screenshot out.png | key win+r | type "text" | click X Y | run "ver" | status`.

The guest agent (`guest/agent.ps1`, an HTTP server on guest port 8765, token protected) is
reached through the QEMU forward `127.0.0.1:2222`. OpenSSH Server is a Feature on Demand
and needs the internet, so the agent replaces it. It runs elevated in the logged-in session.

## Installing Axion's dependencies later (not done yet)

Use `start.sh --net` once for downloads, or copy files in with `vm.copy_in`.
- Build on the host: `x86_64-pc-windows-gnu` is the installed rustup target (the MSVC target
  needs the MSVC SDK, build it in the guest or via cargo-xwin). A GNU build needs no VC++
  redistributable; an MSVC build needs `vc_redist.x64.exe` in the guest.
- wgpu: DX12 works on the VM's basic display adapter through WARP (software); Vulkan has no
  driver there, so run Axion with the DX12 backend (`WGPU_BACKEND=dx12`) or ship lavapipe/SwiftShader.
- CEF: the Windows x64 "standard distribution" binaries next to `axion.exe` (libcef.dll, resources, locales).
- Copy into `C:\axion-test` (Defender exclusion exists there).
