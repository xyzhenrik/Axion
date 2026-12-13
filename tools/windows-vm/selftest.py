#!/usr/bin/env python3
"""Smoke test of the whole rig: boot from the clean snapshot, look at the desktop, run
commands, copy files both ways, drive Notepad with keyboard and mouse, shut down."""
import os
import subprocess
import sys
import tempfile
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import vm  # noqa: E402

shots = vm.VM_DIR / "shots"
t0 = time.time()
subprocess.run([HERE / "start.sh", "--snapshot", "clean"], check=True)
boot = vm.wait_for_boot(600)
print(f"agent up {boot:.0f} s after start")
time.sleep(15)  # let the desktop finish drawing
print("screenshot:", vm.screenshot(shots / "selftest-desktop.png"), vm.screen_size())

print("ver ->", vm.run("ver"))
code, out = vm.run('systeminfo | findstr /B /C:"OS Name" /C:"Betriebssystemname"', timeout=120)
print("systeminfo ->", code, out.strip())

with tempfile.TemporaryDirectory(dir=os.environ.get("TMPDIR", "/tmp")) as d:
    src, back = Path(d, "in.bin"), Path(d, "out.bin")
    src.write_bytes(os.urandom(300_000))
    vm.copy_in(src, r"C:\axion-test\in.bin")
    vm.copy_out(r"C:\axion-test\in.bin", back)
    assert src.read_bytes() == back.read_bytes(), "file round trip differs"
    print("file round trip ok")

vm.key("win+r")
time.sleep(1.5)
vm.type_text("notepad\n")
time.sleep(3)
vm.type_text("Hallo Axion! Test: ä ö ü ß @ € {} [] \\ | ~ <> 123\n")
vm.mouse_click(960, 540)
time.sleep(4)  # the guest drains queued input slowly at nice 19
print("screenshot:", vm.screenshot(shots / "selftest-notepad.png"))

vm.run("taskkill /F /IM notepad.exe")
print("shutdown:", vm.shutdown())
print(f"selftest finished in {time.time() - t0:.0f} s")
