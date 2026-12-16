#!/usr/bin/env python3
"""Prints (and optionally asserts) pixel colours of a --capture PNG, without third-party modules.

  pixel.py shot.png X,Y [X,Y ...]               print the RGB at each point
  pixel.py shot.png X,Y=R,G,B[~TOL] [...]       assert it (default tolerance 2), exit 1 on a miss

Recipe (svg-mask.html, window 1440x900, sidebar docked, page area starts at about x=272, y=60):
  tools/render-tests/serve.py 8765 &
  env -u WAYLAND_DISPLAY AXION_MONITOR=DP-3 axion http://127.0.0.1:8765/svg-mask.html \
      --capture=out.png --mute-audio      (throwaway AXION_CONFIG_DIR / PROFILE_DIR / DEVICE_KEY_DIR)
  pixel.py out.png 320,140=240,178,50 459,272=255,206,0
With `preferences.accessibility.force_dark = true`, load svg-mask.html?dark: the moon cut-outs and
the flag must keep their colours (the page paints its own dark background).
"""
import struct
import sys
import zlib


def load(path):
    data = open(path, "rb").read()[8:]
    pos, idat = 0, b""
    while pos < len(data):
        length, kind = struct.unpack(">I4s", data[pos : pos + 8])
        chunk = data[pos + 8 : pos + 8 + length]
        pos += 12 + length
        if kind == b"IHDR":
            width, height, _depth, colour = struct.unpack(">IIBB", chunk[:10])
        elif kind == b"IDAT":
            idat += chunk
    bpp = {2: 3, 6: 4}[colour]
    raw, stride, rows, prev, i = zlib.decompress(idat), width * bpp, [], bytearray(width * bpp), 0
    for _ in range(height):
        f, line = raw[i], bytearray(raw[i + 1 : i + 1 + stride])
        i += 1 + stride
        for x in range(stride):
            a = line[x - bpp] if x >= bpp else 0
            b = prev[x]
            c = prev[x - bpp] if x >= bpp else 0
            if f == 1:
                line[x] = (line[x] + a) & 255
            elif f == 2:
                line[x] = (line[x] + b) & 255
            elif f == 3:
                line[x] = (line[x] + (a + b) // 2) & 255
            elif f == 4:
                pa, pb, pc = abs(b - c), abs(a - c), abs(a + b - 2 * c)
                line[x] = (line[x] + (a if pa <= pb and pa <= pc else b if pb <= pc else c)) & 255
        rows.append(line)
        prev = line
    return rows, bpp


rows, bpp = load(sys.argv[1])
failed = False
for arg in sys.argv[2:]:
    point, _, want = arg.partition("=")
    x, y = map(int, point.split(","))
    got = tuple(rows[y][x * bpp : x * bpp + 3])
    if not want:
        print(point, got)
        continue
    want, _, tol = want.partition("~")
    want = tuple(map(int, want.split(",")))
    ok = all(abs(g - w) <= int(tol or 2) for g, w in zip(got, want))
    failed |= not ok
    print("ok  " if ok else "FAIL", point, "got", got, "want", want)
sys.exit(1 if failed else 0)
