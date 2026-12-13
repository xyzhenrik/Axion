#!/usr/bin/env python3
"""Drive the Axion Windows test VM like a human: screen, keyboard, mouse, commands, files.

Python API (no third-party packages):
    import vm
    vm.wait_for_boot()                      # until the guest agent answers
    vm.screenshot("/home/henrik/axion-vm/shots/a.png")
    vm.key("ctrl+shift+esc"); vm.key("win+r"); vm.type_text("notepad\\n")
    vm.mouse_click(960, 540); vm.mouse_drag(100, 100, 400, 300); vm.mouse_scroll(960, 540, -3)
    vm.run("ver")  -> (exit_code, output);  vm.run("axion.exe", detach=True)
    vm.copy_in("local.txt", r"C:\\axion-test\\x.txt"); vm.copy_out(r"C:\\axion-test\\x.txt", "back.txt")
Same things from the shell: `vm.py screenshot out.png`, `vm.py key win+r`, `vm.py type "text"`,
`vm.py click X Y`, `vm.py run "ver"`, `vm.py status` ...

Coordinates are guest pixels (the screen is normally 1920x1080). Typing assumes the guest
keyboard layout is German (de-DE); pass layout="us" for a US layout.
"""
import json
import os
import socket
import struct
import sys
import time
import urllib.error
import urllib.parse
import urllib.request
import zlib
from pathlib import Path

VM_DIR = Path(os.environ.get("AXION_VM_DIR", "/home/henrik/axion-vm"))
RUN_DIR = VM_DIR / "run"
QMP_SOCK = RUN_DIR / "qmp.sock"


def _config():
    cfg = {}
    p = VM_DIR / "config.env"
    if p.exists():
        for line in p.read_text().splitlines():
            line = line.split("#", 1)[0].strip()
            if "=" in line:
                k, v = line.split("=", 1)
                cfg[k.strip()] = v.strip()
    return cfg


CFG = _config()
AGENT_URL = f"http://127.0.0.1:{CFG.get('AGENT_PORT', '2222')}"
AGENT_TOKEN = CFG.get("AGENT_TOKEN", "")


# ---------------------------------------------------------------- QMP

def qmp(command, **arguments):
    """Send one QMP command (fresh connection) and return its `return` value."""
    s = socket.socket(socket.AF_UNIX)
    s.settimeout(30)
    s.connect(str(QMP_SOCK))
    f = s.makefile("rw")
    json.loads(f.readline())  # greeting
    f.write(json.dumps({"execute": "qmp_capabilities"}) + "\n")
    f.flush()
    json.loads(f.readline())
    f.write(json.dumps({"execute": command, "arguments": arguments}) + "\n")
    f.flush()
    while True:
        msg = json.loads(f.readline())
        if "return" in msg:
            s.close()
            return msg["return"]
        if "error" in msg:
            s.close()
            raise RuntimeError(f"QMP {command}: {msg['error']}")


def is_running():
    try:
        qmp("query-status")
        return True
    except (OSError, RuntimeError):
        return False


# ---------------------------------------------------------------- screen

_size = None


def screenshot(path):
    """Save the VM's screen as PNG (QMP screendump; never touches the host desktop)."""
    global _size
    path = str(Path(path).resolve())
    Path(path).parent.mkdir(parents=True, exist_ok=True)
    qmp("screendump", filename=path, format="png")
    deadline = time.time() + 10
    while time.time() < deadline:  # screendump is written by QEMU's thread
        if os.path.exists(path) and os.path.getsize(path) > 24:
            break
        time.sleep(0.05)
    with open(path, "rb") as f:
        head = f.read(24)
    if head[:8] == b"\x89PNG\r\n\x1a\n":
        _size = struct.unpack(">II", head[16:24])
    return path


def screen_size():
    global _size
    if _size is None:
        tmp = RUN_DIR / "size-probe.png"
        screenshot(tmp)
    return _size


# ---------------------------------------------------------------- keyboard

_NAMES = {
    "enter": "ret", "return": "ret", "esc": "esc", "escape": "esc", "tab": "tab", "space": "spc",
    "backspace": "backspace", "delete": "delete", "del": "delete", "insert": "insert",
    "home": "home", "end": "end", "pageup": "pgup", "pagedown": "pgdn",
    "up": "up", "down": "down", "left": "left", "right": "right",
    "ctrl": "ctrl", "control": "ctrl", "shift": "shift", "alt": "alt", "altgr": "alt_r",
    "win": "meta_l", "super": "meta_l", "meta": "meta_l", "menu": "menu",
    "capslock": "caps_lock", "printscreen": "sysrq",
}


def _qcode(name):
    n = name.lower()
    if n in _NAMES:
        return _NAMES[n]
    if len(n) >= 2 and n[0] == "f" and n[1:].isdigit():
        return n  # f1..f12
    return n  # single letters/digits are already qcodes


def _send_keys(qcodes, hold_ms=40):
    qmp("send-key", keys=[{"type": "qcode", "data": q} for q in qcodes], **{"hold-time": hold_ms})


def key(combo):
    """Press a combination such as "enter", "win+r", "ctrl+shift+t", "alt+f4", "f11"."""
    _send_keys([_qcode(p) for p in combo.split("+") if p])


# German layout: char -> (qcode, modifiers). The guest sees raw scancodes, so the
# layout of the *guest* decides what a key produces.
_DE = {}
_US = {}


def _build_maps():
    for c in "abcdefghijklmnopqrstuvwxyz":
        _US[c] = (c, ())
        _US[c.upper()] = (c, ("shift",))
        _DE[c] = (c, ())
        _DE[c.upper()] = (c, ("shift",))
    _DE["z"], _DE["y"] = ("y", ()), ("z", ())
    _DE["Z"], _DE["Y"] = ("y", ("shift",)), ("z", ("shift",))
    for d in "0123456789":
        _US[d] = _DE[d] = (d, ())
    for ch, q in {" ": "spc", "\n": "ret", "\t": "tab"}.items():
        _US[ch] = _DE[ch] = (q, ())
    de = {
        "!": ("1", "s"), '"': ("2", "s"), "§": ("3", "s"), "$": ("4", "s"), "%": ("5", "s"),
        "&": ("6", "s"), "/": ("7", "s"), "(": ("8", "s"), ")": ("9", "s"), "=": ("0", "s"),
        "?": ("minus", "s"), "ß": ("minus", ""), "`": ("equal", "s"), "´": ("equal", ""),
        "ü": ("bracket_left", ""), "Ü": ("bracket_left", "s"), "+": ("bracket_right", ""),
        "*": ("bracket_right", "s"), "ö": ("semicolon", ""), "Ö": ("semicolon", "s"),
        "ä": ("apostrophe", ""), "Ä": ("apostrophe", "s"), "#": ("backslash", ""),
        "'": ("backslash", "s"), "^": ("grave_accent", ""), "°": ("grave_accent", "s"),
        ",": ("comma", ""), ";": ("comma", "s"), ".": ("dot", ""), ":": ("dot", "s"),
        "-": ("slash", ""), "_": ("slash", "s"), "<": ("less", ""), ">": ("less", "s"),
        "@": ("q", "a"), "€": ("e", "a"), "{": ("7", "a"), "[": ("8", "a"), "]": ("9", "a"),
        "}": ("0", "a"), "\\": ("minus", "a"), "|": ("less", "a"), "~": ("bracket_right", "a"),
        "µ": ("m", "a"),
    }
    for ch, (q, m) in de.items():
        _DE[ch] = (q, tuple({"s": "shift", "a": "alt_r"}[x] for x in m))
    us = {
        "!": ("1", "s"), "@": ("2", "s"), "#": ("3", "s"), "$": ("4", "s"), "%": ("5", "s"),
        "^": ("6", "s"), "&": ("7", "s"), "*": ("8", "s"), "(": ("9", "s"), ")": ("0", "s"),
        "-": ("minus", ""), "_": ("minus", "s"), "=": ("equal", ""), "+": ("equal", "s"),
        "[": ("bracket_left", ""), "{": ("bracket_left", "s"), "]": ("bracket_right", ""),
        "}": ("bracket_right", "s"), "\\": ("backslash", ""), "|": ("backslash", "s"),
        ";": ("semicolon", ""), ":": ("semicolon", "s"), "'": ("apostrophe", ""),
        '"': ("apostrophe", "s"), ",": ("comma", ""), "<": ("comma", "s"), ".": ("dot", ""),
        ">": ("dot", "s"), "/": ("slash", ""), "?": ("slash", "s"), "`": ("grave_accent", ""),
        "~": ("grave_accent", "s"),
    }
    for ch, (q, m) in us.items():
        _US[ch] = (q, ("shift",) if m else ())


_build_maps()


def type_text(text, layout="de", delay=0.03):
    """Type text character by character (\\n = Enter). Characters outside the map raise."""
    table = _DE if layout == "de" else _US
    for ch in text:
        if ch not in table:
            raise ValueError(f"cannot type {ch!r} with layout {layout}")
        q, mods = table[ch]
        _send_keys(list(mods) + [q], hold_ms=30)
        time.sleep(delay)


# ---------------------------------------------------------------- mouse

def _abs(x, y):
    w, h = screen_size()
    return int(x * 32767 / max(w - 1, 1)), int(y * 32767 / max(h - 1, 1))


def _events(events):
    qmp("input-send-event", events=events)


def mouse_move(x, y):
    ax, ay = _abs(x, y)
    _events([{"type": "abs", "data": {"axis": "x", "value": ax}},
             {"type": "abs", "data": {"axis": "y", "value": ay}}])


def _button(name, down):
    _events([{"type": "btn", "data": {"down": down, "button": name}}])


def mouse_click(x, y, button="left", double=False):
    mouse_move(x, y)
    time.sleep(0.05)
    for _ in range(2 if double else 1):
        _button(button, True)
        time.sleep(0.04)
        _button(button, False)
        time.sleep(0.06)


def mouse_drag(x1, y1, x2, y2, steps=20, button="left"):
    mouse_move(x1, y1)
    time.sleep(0.1)
    _button(button, True)
    for i in range(1, steps + 1):
        mouse_move(x1 + (x2 - x1) * i / steps, y1 + (y2 - y1) * i / steps)
        time.sleep(0.02)
    time.sleep(0.1)
    _button(button, False)


def mouse_scroll(x, y, clicks):
    """Positive = scroll up, negative = down (clicks of the wheel)."""
    mouse_move(x, y)
    name = "wheel-up" if clicks > 0 else "wheel-down"
    for _ in range(abs(clicks)):
        _button(name, True)
        _button(name, False)
        time.sleep(0.05)


# ---------------------------------------------------------------- guest agent

def _http(method, path, data=None, timeout=30):
    req = urllib.request.Request(AGENT_URL + path, data=data, method=method,
                                 headers={"X-Token": AGENT_TOKEN})
    with urllib.request.urlopen(req, timeout=timeout) as r:
        return r.read()


def agent_alive():
    try:
        return _http("GET", "/ping", timeout=3) == b"ok"
    except (OSError, urllib.error.URLError):
        return False


def wait_for_boot(timeout=300, poll=3):
    """Block until the guest agent answers (the desktop is up and logged in)."""
    t0 = time.time()
    while time.time() - t0 < timeout:
        if agent_alive():
            return time.time() - t0
        time.sleep(poll)
    raise TimeoutError("guest agent did not answer")


def run(cmd, timeout=60, detach=False):
    """Run a cmd.exe command line in the guest. Returns (exit_code, output).
    detach=True starts it without waiting (GUI programs show up on the VM screen)."""
    q = f"/run?timeout={int(timeout)}&detach={1 if detach else 0}"
    r = json.loads(_http("POST", q, cmd.encode("utf-8"), timeout=timeout + 15).decode("utf-8"))
    return r["exit"], r["out"]


def copy_in(host_path, guest_path):
    _http("PUT", "/file?path=" + urllib.parse.quote(guest_path, safe=""), Path(host_path).read_bytes(), timeout=600)


def copy_out(guest_path, host_path):
    data = _http("GET", "/file?path=" + urllib.parse.quote(guest_path, safe=""), timeout=600)
    Path(host_path).write_bytes(data)


# ---------------------------------------------------------------- power

def shutdown(timeout=120):
    """ACPI shutdown through QMP; returns True once QEMU has exited."""
    qmp("system_powerdown")
    t0 = time.time()
    while time.time() - t0 < timeout:
        if not is_running():
            return True
        time.sleep(2)
    return False


# ---------------------------------------------------------------- CLI

def main(argv):
    if len(argv) < 2:
        print(__doc__)
        return 1
    cmd, a = argv[1], argv[2:]
    if cmd == "screenshot":
        print(screenshot(a[0] if a else VM_DIR / "shots" / f"shot-{int(time.time())}.png"))
    elif cmd == "key":
        key(a[0])
    elif cmd == "type":
        type_text(a[0].replace("\\n", "\n"))
    elif cmd == "click":
        mouse_click(int(a[0]), int(a[1]), double="--double" in a)
    elif cmd == "move":
        mouse_move(int(a[0]), int(a[1]))
    elif cmd == "drag":
        mouse_drag(*map(int, a[:4]))
    elif cmd == "scroll":
        mouse_scroll(int(a[0]), int(a[1]), int(a[2]))
    elif cmd == "run":
        code, out = run(a[0], detach="--detach" in a)
        sys.stdout.write(out)
        return code if code >= 0 else 1
    elif cmd == "copy-in":
        copy_in(a[0], a[1])
    elif cmd == "copy-out":
        copy_out(a[0], a[1])
    elif cmd == "wait":
        print(f"agent up after {wait_for_boot(int(a[0]) if a else 300):.0f} s")
    elif cmd == "status":
        print("qemu:", "running" if is_running() else "stopped", "| agent:", "up" if agent_alive() else "down")
    elif cmd == "shutdown":
        print("stopped" if shutdown() else "still running")
    elif cmd == "spam-key":  # used by create.sh: press a key every second for N seconds
        end = time.time() + float(a[1])
        while time.time() < end:
            key(a[0])
            time.sleep(1)
    else:
        print(__doc__)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
