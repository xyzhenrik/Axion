#!/usr/bin/env python3
"""Shutdown benchmark: starts Axion on a throwaway profile, sends a real window close
(WM_DELETE_WINDOW over X11/XWayland), and measures the time until the window is gone and until
the process has exited. Asserts that the median exit time stays below the limit and that no
Chromium child process is left behind.

usage: shutdown_bench.py [--bin PATH] [--runs N] [--limit-ms 450] [--settle S] [--gpu low|high]
                         [--url URL ...] [--keep-log DIR]
Needs an X11/XWayland display (WAYLAND_DISPLAY is removed for the child, so it opens on X11).
"""
import argparse
import ctypes
import ctypes.util
import os
import shutil
import signal
import statistics
import subprocess
import sys
import tempfile
import time

x11 = ctypes.CDLL(ctypes.util.find_library("X11"))
x11.XOpenDisplay.restype = ctypes.c_void_p
x11.XOpenDisplay.argtypes = [ctypes.c_char_p]
x11.XInternAtom.restype = ctypes.c_ulong
x11.XInternAtom.argtypes = [ctypes.c_void_p, ctypes.c_char_p, ctypes.c_int]
x11.XSendEvent.argtypes = [ctypes.c_void_p, ctypes.c_ulong, ctypes.c_int, ctypes.c_long, ctypes.c_void_p]
x11.XFlush.argtypes = [ctypes.c_void_p]


class ClientMessage(ctypes.Structure):
    _fields_ = [
        ("type", ctypes.c_int),
        ("serial", ctypes.c_ulong),
        ("send_event", ctypes.c_int),
        ("display", ctypes.c_void_p),
        ("window", ctypes.c_ulong),
        ("message_type", ctypes.c_ulong),
        ("format", ctypes.c_int),
        ("data", ctypes.c_long * 5),
    ]


class Attributes(ctypes.Structure):
    _fields_ = [
        ("x", ctypes.c_int), ("y", ctypes.c_int), ("width", ctypes.c_int), ("height", ctypes.c_int),
        ("border_width", ctypes.c_int), ("depth", ctypes.c_int), ("visual", ctypes.c_void_p),
        ("root", ctypes.c_ulong), ("klass", ctypes.c_int), ("bit_gravity", ctypes.c_int),
        ("win_gravity", ctypes.c_int), ("backing_store", ctypes.c_int), ("backing_planes", ctypes.c_ulong),
        ("backing_pixel", ctypes.c_ulong), ("save_under", ctypes.c_int), ("colormap", ctypes.c_ulong),
        ("map_installed", ctypes.c_int), ("map_state", ctypes.c_int), ("all_event_masks", ctypes.c_long),
        ("your_event_mask", ctypes.c_long), ("do_not_propagate_mask", ctypes.c_long),
        ("override_redirect", ctypes.c_int), ("screen", ctypes.c_void_p),
    ]


ERROR_HANDLER = ctypes.CFUNCTYPE(ctypes.c_int, ctypes.c_void_p, ctypes.c_void_p)
_quiet = ERROR_HANDLER(lambda d, e: 0)
x11.XSetErrorHandler(_quiet)
x11.XGetWindowAttributes.argtypes = [ctypes.c_void_p, ctypes.c_ulong, ctypes.c_void_p]
x11.XSync.argtypes = [ctypes.c_void_p, ctypes.c_int]


def visible(display, window):
    """True while the window is mapped (a hidden or destroyed window is gone for the user)."""
    attrs = Attributes()
    x11.XSync(display, 0)
    ok = x11.XGetWindowAttributes(display, window, ctypes.byref(attrs))
    return bool(ok) and attrs.map_state == 2


class Event(ctypes.Union):
    _fields_ = [("cm", ClientMessage), ("pad", ctypes.c_long * 24)]


def windows_of(pid):
    out = subprocess.run(["xdotool", "search", "--pid", str(pid)], capture_output=True, text=True)
    return [int(w) for w in out.stdout.split()]


def send_close(display, window):
    proto = x11.XInternAtom(display, b"WM_PROTOCOLS", 0)
    delete = x11.XInternAtom(display, b"WM_DELETE_WINDOW", 0)
    ev = Event()
    ev.cm.type = 33  # ClientMessage
    ev.cm.display = display
    ev.cm.window = window
    ev.cm.message_type = proto
    ev.cm.format = 32
    ev.cm.data[0] = delete
    x11.XSendEvent(display, window, 0, 0, ctypes.byref(ev))
    x11.XFlush(display)


def child_pids(pid):
    out = subprocess.run(["pgrep", "-P", str(pid)], capture_output=True, text=True).stdout.split()
    kids = [int(p) for p in out]
    for k in list(kids):
        kids += child_pids(k)
    return kids


def alive(pid):
    try:
        with open(f"/proc/{pid}/stat") as f:
            return f.read().rsplit(")", 1)[1].split()[0] != "Z"
    except OSError:
        return False


def log_time(line):
    import datetime
    stamp = line.strip().split()[0]
    return datetime.datetime.fromisoformat(stamp.replace("Z", "+00:00")).timestamp()


def request_delay(text, wall_close):
    for line in text.splitlines():
        if "close requested" in line:
            return (log_time(line) - wall_close) * 1000
    return float("nan")


def last_log_delay(text, wall_exit):
    marks = [l for l in text.splitlines() if "shutdown: shut down" in l]
    return (wall_exit - log_time(marks[-1])) * 1000 if marks else float("nan")


def one_run(args, work):
    prof = tempfile.mkdtemp(dir=work)
    env = dict(os.environ)
    if not args.wayland:
        env.pop("WAYLAND_DISPLAY", None)
    env.update(
        {
            "AXION_PROFILE_DIR": prof + "/profile",
            "AXION_CONFIG_DIR": prof + "/config",
            "AXION_DEVICE_KEY_DIR": prof + "/key",
            "AXION_NO_FOCUS": "1",
            "NO_COLOR": "1",
            "AXION_CHROMIUM_SWITCHES": "mute-audio,password-store=basic",
            "RUST_LOG": "info,wgpu_core=warn,wgpu_hal=warn",
        }
    )
    env.setdefault("AXION_MONITOR", "DP-3")
    if args.gpu:
        env["AXION_GPU"] = args.gpu
    if args.config:
        # The first start migrates a settings file in the config base to the new account.
        os.makedirs(prof + "/config", exist_ok=True)
        with open(prof + "/config/config.toml", "w") as f:
            f.write(args.config)
    logpath = os.path.join(prof, "log.txt")
    with open(logpath, "w") as log:
        p = subprocess.Popen([args.bin, *args.url, *([f"--quit-after={args.settle}"] if args.wayland else [])], env=env, stdout=log, stderr=subprocess.STDOUT, start_new_session=True)
    display = None if args.wayland else x11.XOpenDisplay(None)
    try:
        if args.wayland:
            # No window to send a close to: the quit action fires after `--quit-after`, the
            # same path as the close button after the event loop. The time runs from the
            # log line of the request to the process exit.
            time.sleep(max(args.settle - 1, 0))
            kids = child_pids(p.pid)
            p.wait(timeout=60)
            wall_exit = time.time()
            time.sleep(0.5)
            orphans = [k for k in kids if alive(k)]
            for k in orphans:
                try:
                    os.kill(k, signal.SIGKILL)
                except OSError:
                    pass
            with open(logpath) as f:
                text = f.read()
            for line in text.splitlines():
                if "close requested" in line:
                    ms = (wall_exit - log_time(line)) * 1000
                    text += f"\nTIMING last-log-to-exit {last_log_delay(text, wall_exit):.0f} ms"
                    return ms, ms, orphans, text
            raise SystemExit("no close request in the log")
        t0 = time.time()
        while time.time() - t0 < 30 and p.poll() is None and not windows_of(p.pid):
            time.sleep(0.2)
        if p.poll() is not None or not windows_of(p.pid):
            raise SystemExit("no window appeared")
        time.sleep(args.settle)
        wins = windows_of(p.pid)
        kids = child_pids(p.pid)
        shown = [w for w in wins if visible(display, w)]
        t_close = time.monotonic()
        wall_close = time.time()
        for w in wins:
            send_close(display, w)
        gone = None
        while p.poll() is None:
            if gone is None and not any(visible(display, w) for w in shown):
                gone = time.monotonic() - t_close
            time.sleep(0.001)
        exit_t = time.monotonic() - t_close
        wall_exit = time.time()
        if gone is None:
            gone = exit_t
        time.sleep(0.5)
        orphans = [k for k in kids if alive(k)]
        for k in orphans:  # our own children only, by pid
            try:
                os.kill(k, signal.SIGKILL)
            except OSError:
                pass
        with open(logpath) as f:
            text = f.read()
        if args.keep_log:
            os.makedirs(args.keep_log, exist_ok=True)
            shutil.copy(logpath, os.path.join(args.keep_log, f"run-{time.time_ns()}.log"))
        text += f"\nTIMING close-sent-to-request {request_delay(text, wall_close):.0f} ms, last-log-to-exit {last_log_delay(text, wall_exit):.0f} ms"
        return gone * 1000, exit_t * 1000, orphans, text
    finally:
        if p.poll() is None:
            p.kill()
        shutil.rmtree(prof, ignore_errors=True)


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--bin", default=os.environ.get("AXION_BIN", "target/release/axion"))
    ap.add_argument("--runs", type=int, default=5)
    ap.add_argument("--limit-ms", type=float, default=450)
    ap.add_argument("--settle", type=float, default=6.0)
    ap.add_argument("--gpu")
    ap.add_argument("--url", action="append", default=[])
    ap.add_argument("--keep-log")
    ap.add_argument("--config", help="settings TOML to start with (a first start migrates it)")
    ap.add_argument("--wayland", action="store_true", help="native Wayland window, closed through --quit-after")
    ap.add_argument("--no-assert", action="store_true")
    args = ap.parse_args()
    work = tempfile.mkdtemp(prefix="axion-shutdown-")
    gones, exits, bad = [], [], 0
    try:
        for i in range(args.runs):
            g, e, orphans, text = one_run(args, work)
            print(f"run {i + 1}: window hidden {g:.0f} ms, process exited {e:.0f} ms, orphans {orphans}")
            for line in text.splitlines():
                if any(k in line for k in ("shutdown:", "Chromium shut", "TIMING")):
                    print("    " + line[:220])
            gones.append(g)
            exits.append(e)
            bad += len(orphans)
    finally:
        shutil.rmtree(work, ignore_errors=True)
    mg, me = statistics.median(gones), statistics.median(exits)
    print(f"median window gone {mg:.0f} ms, median exit {me:.0f} ms (limit {args.limit_ms:.0f}), orphans {bad}")
    if not args.no_assert and (me >= args.limit_ms or bad):
        sys.exit(1)


main()
