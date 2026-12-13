#!/usr/bin/env python3
"""Generates Axion's built-in landscape wallpapers (assets/wallpapers/*.webp).

Everything is drawn procedurally from fixed seeds, so the output is reproducible and original:
no photograph or third-party image is used. Needs numpy and ImageMagick (`magick`) for the WebP
encoding.

    python3 tools/make-wallpapers.py [--out assets/wallpapers] [--only NAME ...] [--quality 80]

Each scene is layered the same way: a sky (gradient, sun glow, stars, aurora), then layers of
ridges, dunes or forests from far to near (each one hazier the farther away it is), then
optionally a lake that mirrors the scene above it. Film grain and dithering are added before
the 8 bit quantisation, so the smooth gradients do not band.
"""

import argparse
import subprocess
import sys
from pathlib import Path

import numpy as np

W, H = 2560, 1440


# ---- small helpers ----

def hexc(s):
    s = s.lstrip("#")
    return np.array([int(s[i:i + 2], 16) / 255.0 for i in (0, 2, 4)], dtype=np.float32)


def smooth(t):
    t = np.clip(t, 0.0, 1.0)
    return t * t * (3.0 - 2.0 * t)


def mix(a, b, t):
    return a + (b - a) * t


def vnoise1(n, scale, rng):
    """Smooth 1D value noise over `n` samples, one feature per `scale` samples, in 0..1."""
    cells = int(n / scale) + 3
    vals = rng.random(cells).astype(np.float32)
    xs = np.arange(n, dtype=np.float32) / scale
    i = xs.astype(np.int32)
    f = smooth(xs - i)
    return vals[i] * (1 - f) + vals[i + 1] * f


def fbm1(n, scale, octaves, rng, persistence=0.5, ridged=False):
    total = np.zeros(n, dtype=np.float32)
    amp, norm = 1.0, 0.0
    for _ in range(octaves):
        v = vnoise1(n, scale, rng)
        if ridged:
            v = 1.0 - np.abs(2.0 * v - 1.0)
        total += amp * v
        norm += amp
        amp *= persistence
        scale = max(scale / 2.0, 1.5)
    return total / norm


def vnoise2(h, w, sy, sx, rng):
    """Smooth 2D value noise (feature size sy x sx px) in 0..1."""
    gh, gw = int(h / sy) + 3, int(w / sx) + 3
    g = rng.random((gh, gw)).astype(np.float32)
    ys = np.arange(h, dtype=np.float32) / sy
    xs = np.arange(w, dtype=np.float32) / sx
    iy, ix = ys.astype(np.int32), xs.astype(np.int32)
    fy, fx = smooth(ys - iy)[:, None], smooth(xs - ix)[None, :]
    a = g[iy][:, ix]
    b = g[iy][:, ix + 1]
    c = g[iy + 1][:, ix]
    d = g[iy + 1][:, ix + 1]
    top = a * (1 - fx) + b * fx
    bot = c * (1 - fx) + d * fx
    return top * (1 - fy) + bot * fy


def box_blur(img, radius, axis):
    """Box blur along `axis` (edges clamped)."""
    if radius < 1:
        return img
    size = 2 * radius + 1
    pad = [(0, 0)] * img.ndim
    pad[axis] = (radius + 1, radius)
    padded = np.pad(img, pad, mode="edge")
    c = np.cumsum(padded, axis=axis, dtype=np.float64)
    hi = np.take(c, np.arange(size, c.shape[axis]), axis=axis)
    lo = np.take(c, np.arange(0, c.shape[axis] - size), axis=axis)
    return ((hi - lo) / size).astype(np.float32)


def blur(img, radius, axes=(0, 1), passes=3):
    for axis in axes:
        for _ in range(passes):
            img = box_blur(img, radius, axis)
    return img


def vgradient(stops, h=H, w=W, top=0.0, bottom=1.0):
    """A vertical gradient: stops are (position 0..1, colour) between `top` and `bottom` rows."""
    ys = (np.arange(h, dtype=np.float32) / h - top) / max(bottom - top, 1e-6)
    pos = [p for p, _ in stops]
    cols = np.stack([c for _, c in stops])
    out = np.stack([np.interp(ys, pos, cols[:, k]) for k in range(3)], axis=-1).astype(np.float32)
    return np.broadcast_to(out[:, None, :], (h, w, 3)).copy()


def glow(img, cx, cy, radius, color, strength, squash=1.0):
    ys, xs = np.mgrid[0:H, 0:W].astype(np.float32)
    d2 = ((xs - cx) / radius) ** 2 + (((ys - cy) / radius) * squash) ** 2
    g = np.exp(-d2 * 3.0)[..., None] * strength
    img += g * color
    return img


def disc(img, cx, cy, radius, color):
    ys, xs = np.mgrid[0:H, 0:W].astype(np.float32)
    d = np.sqrt((xs - cx) ** 2 + (ys - cy) ** 2)
    a = np.clip(radius - d + 0.5, 0, 1)[..., None]
    return img * (1 - a) + color * a


# ---- layers ----

def ridge_profile(rng, base, amp, scale, octaves=5, ridged=True, tilt=0.0):
    """Pixel y of a ridge line for every column."""
    n = fbm1(W, scale, octaves, rng, 0.42, ridged)
    n = (n - n.min()) / max(float(n.max() - n.min()), 1e-6)
    tiltx = (np.arange(W, dtype=np.float32) / W - 0.5) * tilt
    return base * H - amp * H * (n + tiltx)


def forest_profile(rng, base, amp, scale, size):
    """A ridge covered with conifers: triangles of random height on a rolling base."""
    ridge = ridge_profile(rng, base, amp, scale, 5, False)
    xs = np.arange(W, dtype=np.float32)
    trees = np.full(W, -1e9, dtype=np.float32)
    x = -size
    while x < W + size:
        hgt = size * (0.8 + 0.9 * rng.random())
        half = hgt * (0.16 + 0.07 * rng.random())
        cone = hgt - np.abs(xs - x) * (hgt / half)
        trees = np.maximum(trees, cone)
        x += size * (0.16 + 0.22 * rng.random())
    return ridge - np.maximum(trees, 0.0)


def paint_layer(img, top, lit, shade, haze_col, haze, rng, depth_px=None, texture=0.06,
                snow=None, facet=0.18, valley_fog=0.0, light=1.0):
    """Fills everything below the ridge line `top` (a pixel y per column)."""
    ys = np.arange(H, dtype=np.float32)[:, None]
    t = (ys - top[None, :])
    depth_px = depth_px or H * 0.35
    cover = np.clip(t + 0.5, 0, 1)
    k = smooth(t / depth_px)
    col = mix(lit, shade, k[..., None])
    # lit and shadowed faces: the slope of the ridge decides, fading with depth
    slope = blur((top[1:] - top[:-1])[:, None].astype(np.float32), 14, axes=(0,), passes=3)[:, 0]
    slope = np.concatenate([slope, slope[-1:]])
    face = np.clip(slope * light / 1.5, -1, 1) * facet
    kf = smooth(t / (H * 0.09))
    col = col * (1.0 + (face[None, :] * (1.0 - kf))[..., None])
    # texture: broad, slightly streaked shading
    tex = vnoise2(H, W, 90, 160, rng) * 0.6 + vnoise2(H, W, 22, 40, rng) * 0.4
    col = col * (1.0 + (tex - 0.5)[..., None] * texture * 2.0)
    if snow is not None:
        snow_col, line, soft = snow
        # snow sits on the upper part of high peaks: where the ridge is above `line`
        high = smooth((line * H - top) / soft)[None, :]
        snow_amt = high * (1.0 - smooth(t / (H * 0.12)))
        snow_amt = snow_amt * (0.7 + 0.5 * vnoise2(H, W, 14, 26, rng))
        snow_amt = np.clip(snow_amt, 0, 1) * (0.55 + 0.45 * np.clip(face[None, :] / facet + 0.6, 0, 1))
        col = mix(col, snow_col, snow_amt[..., None])
    # atmosphere: farther layers fade into the haze; low parts of a layer fill with fog
    fog = haze + (1.0 - haze) * valley_fog * smooth(t / depth_px * 1.2)
    col = mix(col, haze_col, np.clip(fog, 0, 1)[..., None] if np.ndim(fog) else fog)
    cov = cover[..., None]
    return img * (1 - cov) + col * cov


def paint_dune(img, top, lit, shade, haze_col, haze, rng, light=1.0, ripple=0.03):
    """A dune: the side facing the light is bright, the other one in shadow, with sand ripples."""
    ys = np.arange(H, dtype=np.float32)[:, None]
    t = ys - top[None, :]
    cover = np.clip(t + 0.5, 0, 1)[..., None]
    slope = blur((top[1:] - top[:-1])[:, None].astype(np.float32), 40, axes=(0,), passes=3)[:, 0]
    slope = np.concatenate([slope, slope[-1:]])
    s = (0.5 + 0.5 * np.tanh(slope * light * 6.0))[None, :]
    # the shading is strongest at the crest and evens out toward the foot of the dune
    reach = 1.0 - 0.95 * smooth(t / (H * 0.07))
    s = 0.5 + (s - 0.5) * reach
    col = mix(shade, lit, smooth(s)[..., None])
    wob = vnoise2(H, W, 30, 70, rng)
    col = col * (1.0 + (wob - 0.5)[..., None] * ripple * 2.0)
    col = col * (1.0 - (smooth(t / (H * 0.3)) * 0.1)[..., None])
    col = mix(col, haze_col, haze)
    return img * (1 - cover) + col * cover


def aurora(img, rng, y0, strength=1.0, colors=None, width=1.0):
    ys = np.arange(H, dtype=np.float32)[:, None]
    xs = np.arange(W, dtype=np.float32)
    curve = y0 * H + (np.sin(xs / W * 5.0 + rng.random() * 6) * 0.05 + (fbm1(W, 400, 3, rng) - 0.5) * 0.18) * H
    dy = ys - curve[None, :]
    sharp = np.exp(-np.square(np.clip(dy, 0, None) / (0.018 * H)))
    soft = np.exp(np.clip(dy, None, 0) / (0.17 * H * width))
    prof = np.where(dy > 0, sharp, soft)
    rays = 0.45 + 0.55 * (vnoise2(H, W, 600, 16, rng) * 0.6 + vnoise2(H, W, 500, 5, rng) * 0.4)
    rays *= 0.6 + 0.4 * vnoise2(H, W, 300, 90, rng)
    inten = prof * rays
    c = colors or (hexc("#3dff9a"), hexc("#25c7c0"), hexc("#8a5cff"))
    t = smooth((curve[None, :] - ys) / (0.4 * H))
    col = np.where((t < 0.5)[..., None], mix(c[0], c[1], (t * 2)[..., None]), mix(c[1], c[2], ((t - 0.5) * 2)[..., None]))
    img += col * inten[..., None] * strength * 0.9
    return img


def stars(img, rng, count, horizon, strength=1.0):
    layer = np.zeros((H, W), dtype=np.float32)
    ys = (rng.random(count) ** 0.8 * horizon * H).astype(np.int32)
    xs = rng.integers(2, W - 2, count)
    br = rng.random(count).astype(np.float32) ** 2.6
    # fewer stars near the horizon
    br *= (1.0 - 0.8 * (ys / (horizon * H))) ** 1.5
    np.add.at(layer, (ys, xs), br * 1.8 + 0.2)
    big = br > 0.45
    for dy, dx in ((0, 1), (0, -1), (1, 0), (-1, 0)):
        np.add.at(layer, (ys[big] + dy, xs[big] + dx), br[big] * 0.45)
    layer = blur(layer, 1, passes=1)
    tint = np.array([0.88, 0.93, 1.0], dtype=np.float32)
    img += layer[..., None] * tint * strength
    return img


def milky_way(img, rng, strength=1.0, angle=-0.45, offset=0.35):
    ys, xs = np.mgrid[0:H, 0:W].astype(np.float32)
    d = (ys - H * offset) - angle * (xs - W * 0.5)
    d = d / np.sqrt(1 + angle * angle)
    band = np.exp(-np.square(d / (0.13 * H)))
    cloud = vnoise2(H, W, 120, 200, rng) * 0.6 + vnoise2(H, W, 40, 60, rng) * 0.3 + vnoise2(H, W, 12, 18, rng) * 0.1
    dust = smooth((cloud - 0.25) * 1.8)
    core = band * (0.25 + 0.75 * dust)
    img += core[..., None] * np.array([0.30, 0.34, 0.50], dtype=np.float32) * strength
    img += (band * np.exp(-np.square(d / (0.04 * H))) * dust * 0.25)[..., None] * np.array([0.5, 0.45, 0.4], dtype=np.float32) * strength
    return img


def clouds(img, rng, y0, y1, color, strength, streak=1.0):
    n = vnoise2(H, W, 90 * streak, 420 * streak, rng) * 0.55 + vnoise2(H, W, 30, 120, rng) * 0.3 + vnoise2(H, W, 10, 40, rng) * 0.15
    ys = np.arange(H, dtype=np.float32)[:, None]
    band = smooth((ys - y0 * H) / (0.12 * H)) * (1 - smooth((ys - (y1 - 0.12) * H) / (0.12 * H)))
    a = smooth((n - 0.46) * 3.0) * band * strength
    img[:] = mix(img, color, a[..., None])
    return img


def reflect(img, wl, rng, tint, tint_amt, ripple=6.0, dark=0.82, glitter=None):
    """Turns everything below row `wl*H` into the mirror image of what is above it."""
    wy = int(wl * H)
    ys = np.arange(wy, H)
    src = np.clip(2 * wy - ys, 0, H - 1)
    refl = img[src].copy()
    depth = ((ys - wy) / (H - wy)).astype(np.float32)
    # horizontal ripple: every row is shifted a little, more with distance
    shifts = (fbm1(len(ys), 3, 3, rng) - 0.5) * 2 * ripple * (0.3 + 1.4 * depth)
    xs = np.arange(W)
    for i in range(len(ys)):
        refl[i] = np.roll(refl[i], int(round(float(shifts[i]))), axis=0)
    # soften with distance
    refl = box_blur(refl, 2, 1)
    streak = vnoise2(len(ys), W, 2.5, 140, rng)
    refl *= (1.0 + (streak - 0.5)[..., None] * 0.12)
    amt = (tint_amt * (0.6 + 0.6 * depth))[:, None, None]
    refl = mix(refl * dark, tint[None, None, :], amt)
    if glitter is not None:
        gx, gcol, gs = glitter
        g = np.exp(-np.square((xs[None, :] - gx) / (60 + 500 * depth[:, None]))) * (0.2 + streak) * gs
        refl += g[..., None] * gcol
    # a soft edge at the shoreline
    edge = smooth(np.arange(len(ys)) / 3.0)[:, None, None]
    img[wy:] = mix(img[wy:], refl, edge)
    return img


def finish(img, rng, grain=1.1, vignette=0.12):
    ys, xs = np.mgrid[0:H, 0:W].astype(np.float32)
    v = ((xs / W - 0.5) ** 2 + (ys / H - 0.5) ** 2) * 2.0
    img *= (1.0 - vignette * v)[..., None]
    # grain (one noise for luminance, a quieter one for colour) and triangular dither
    lum = rng.standard_normal((H, W)).astype(np.float32)[..., None]
    chroma = rng.standard_normal((H, W, 3)).astype(np.float32)
    img = img + (lum * grain + chroma * grain * 0.35) / 255.0
    tri = (rng.random((H, W, 1), dtype=np.float32) - rng.random((H, W, 1), dtype=np.float32)) / 255.0
    img = img + tri
    return np.clip(img, 0, 1)


# ---- scenes ----

def ranges(img, rng, specs, haze_col):
    """specs: far-to-near dicts for paint_layer plus base/amp/scale for the profile."""
    for i, s in enumerate(specs):
        top = ridge_profile(rng, s["base"], s["amp"], s["scale"], s.get("oct", 5), s.get("ridged", True), s.get("tilt", 0.0))
        img = paint_layer(img, top, s["lit"], s["shade"], haze_col, s["haze"], rng,
                          depth_px=s.get("depth"), snow=s.get("snow"), valley_fog=s.get("fog", 0.0),
                          texture=s.get("texture", 0.06), facet=s.get("facet", 0.18), light=s.get("light", 1.0))
    return img


def forests(img, rng, specs, haze_col):
    for s in specs:
        top = forest_profile(rng, s["base"], s["amp"], s["scale"], s["size"])
        img = paint_layer(img, top, s["lit"], s["shade"], haze_col, s["haze"], rng,
                          depth_px=s.get("depth", H * 0.3), texture=0.03, facet=0.0, valley_fog=s.get("fog", 0.0))
    return img


def dunes(img, rng, specs, haze_col, light):
    xs = np.arange(W, dtype=np.float32)
    for s in specs:
        top = np.zeros(W, dtype=np.float32)
        p = rng.random(4) * 6.28
        for k, (f, a) in enumerate(((1.0, 1.0), (2.3, 0.45), (4.7, 0.18), (9.1, 0.07))):
            top += a * np.sin(xs / W * 6.28 * f * s["freq"] + p[k])
        top += (fbm1(W, 160, 3, rng) - 0.5) * 0.6
        # crest lines: |sin| gives sharp ridges
        top = s["base"] * H - s["amp"] * H * (0.5 + 0.5 * top / 1.7)
        img = paint_dune(img, top, s["lit"], s["shade"], haze_col, s["haze"], rng, light=light)
    return img


def scene_dawn_peaks(rng):
    sky = vgradient([(0, hexc("#2c3a6b")), (0.45, hexc("#a46a9c")), (0.8, hexc("#f2a37c")), (1, hexc("#ffd9a3"))], top=0, bottom=0.62)
    img = sky.copy()
    img = glow(img, W * 0.68, H * 0.52, H * 0.55, hexc("#ffc78a"), 0.55)
    img = disc(img, W * 0.68, H * 0.5, 38, hexc("#fff0d0"))
    img = clouds(img, rng, 0.12, 0.48, hexc("#ffb9a0"), 0.35)
    haze = hexc("#f0b08f")
    img = ranges(img, rng, [
        dict(base=0.58, amp=0.22, scale=330, lit=hexc("#9a7aa8"), shade=hexc("#6d5b8f"), haze=0.62, fog=0.3),
        dict(base=0.66, amp=0.24, scale=260, lit=hexc("#7d6590"), shade=hexc("#51477a"), haze=0.42, fog=0.35),
        dict(base=0.76, amp=0.26, scale=210, lit=hexc("#5c4d7c"), shade=hexc("#38325f"), haze=0.24, fog=0.3),
        dict(base=0.9, amp=0.22, scale=170, lit=hexc("#352f58"), shade=hexc("#1d1b3a"), haze=0.08, fog=0.15),
    ], haze)
    return img


def scene_golden_dunes(rng):
    img = vgradient([(0, hexc("#3f7bc2")), (0.5, hexc("#9fc4e0")), (0.85, hexc("#ffe2b0")), (1, hexc("#ffd08a"))], top=0, bottom=0.55)
    img = glow(img, W * 0.22, H * 0.36, H * 0.6, hexc("#fff0c0"), 0.6)
    img = disc(img, W * 0.22, H * 0.34, 44, np.array([1.6, 1.6, 1.5], dtype=np.float32))
    img = clouds(img, rng, 0.05, 0.32, hexc("#fff3dc"), 0.3, streak=2.0)
    haze = hexc("#f7d9a8")
    img = dunes(img, rng, [
        dict(base=0.55, amp=0.06, freq=1.3, lit=hexc("#ddb27a"), shade=hexc("#a8744a"), haze=0.55),
        dict(base=0.66, amp=0.10, freq=1.0, lit=hexc("#e8b878"), shade=hexc("#a1623a"), haze=0.3),
        dict(base=0.78, amp=0.14, freq=0.8, lit=hexc("#f0bd76"), shade=hexc("#8f4f2c"), haze=0.15),
        dict(base=0.92, amp=0.14, freq=0.6, lit=hexc("#f6c273"), shade=hexc("#7a3f23"), haze=0.0),
    ], haze, light=1.0)
    return img


def scene_alpine_lake(rng):
    img = vgradient([(0, hexc("#2d6fb7")), (0.6, hexc("#8fc0e6")), (1, hexc("#e4f1f7"))], top=0, bottom=0.6)
    img = clouds(img, rng, 0.08, 0.5, hexc("#ffffff"), 0.55, streak=1.4)
    haze = hexc("#cfe3ee")
    snow = (hexc("#f4f9fc"), 0.35, H * 0.05)
    img = ranges(img, rng, [
        dict(base=0.6, amp=0.30, scale=300, lit=hexc("#7fa0bf"), shade=hexc("#5b7ea2"), haze=0.5, snow=snow, fog=0.3),
        dict(base=0.62, amp=0.22, scale=230, lit=hexc("#587a5f"), shade=hexc("#34553f"), haze=0.3, fog=0.35),
    ], haze)
    img = forests(img, rng, [
        dict(base=0.605, amp=0.04, scale=180, size=60, lit=hexc("#2f5a45"), shade=hexc("#1c3d2e"), haze=0.12, depth=H * 0.08),
    ], haze)
    img = reflect(img, 0.62, rng, hexc("#2a5b86"), 0.28, ripple=5.0, dark=0.9)
    shore = ridge_profile(rng, 0.97, 0.05, 200, 5, False)
    img = paint_layer(img, shore, hexc("#142c24"), hexc("#0c1c17"), haze, 0.0, rng, texture=0.02, facet=0.0)
    return img


def scene_forest_mist(rng):
    img = vgradient([(0, hexc("#9db3b8")), (0.6, hexc("#cdd9d6")), (1, hexc("#eef0e6"))], top=0, bottom=0.7)
    img = glow(img, W * 0.5, H * 0.3, H * 0.6, hexc("#fffbea"), 0.4)
    haze = hexc("#dfe6e0")
    img = forests(img, rng, [
        dict(base=0.50, amp=0.12, scale=420, size=34, lit=hexc("#9db4a6"), shade=hexc("#8aa397"), haze=0.62, fog=0.5),
        dict(base=0.60, amp=0.14, scale=360, size=48, lit=hexc("#7b9a8a"), shade=hexc("#66877a"), haze=0.5, fog=0.5),
        dict(base=0.72, amp=0.16, scale=300, size=66, lit=hexc("#587a6b"), shade=hexc("#406455"), haze=0.34, fog=0.45),
        dict(base=0.86, amp=0.14, scale=260, size=96, lit=hexc("#35564a"), shade=hexc("#23413a"), haze=0.16, fog=0.2),
        dict(base=1.02, amp=0.12, scale=200, size=140, lit=hexc("#1e3a31"), shade=hexc("#122a23"), haze=0.0),
    ], haze)
    return img


def scene_aurora_night(rng):
    img = vgradient([(0, hexc("#030a1d")), (0.55, hexc("#0a1d3c")), (1, hexc("#1a3a55"))], top=0, bottom=0.72)
    img = milky_way(img, rng, 0.5, angle=0.3, offset=0.28)
    img = stars(img, rng, 2600, 0.6)
    img = aurora(img, rng, 0.34, 1.0)
    img = aurora(img, rng, 0.45, 0.45, colors=(hexc("#58ffc0"), hexc("#30b0d8"), hexc("#7a70ff")), width=1.3)
    haze = hexc("#16344f")
    snow = None
    img = ranges(img, rng, [
        dict(base=0.74, amp=0.16, scale=300, lit=hexc("#2c4a68"), shade=hexc("#1c3a58"), haze=0.2, snow=snow, fog=0.1),
        dict(base=0.84, amp=0.16, scale=230, lit=hexc("#162c42"), shade=hexc("#0e2036"), haze=0.1, fog=0.1),
    ], haze)
    img = forests(img, rng, [
        dict(base=0.95, amp=0.06, scale=220, size=90, lit=hexc("#06121c"), shade=hexc("#040c14"), haze=0.0),
    ], haze)
    return img


def scene_dusk_ridges(rng):
    img = vgradient([(0, hexc("#1b1a4a")), (0.45, hexc("#6a3a8a")), (0.8, hexc("#e0627c")), (1, hexc("#ffb47a"))], top=0, bottom=0.66)
    img = glow(img, W * 0.35, H * 0.62, H * 0.5, hexc("#ffa070"), 0.5, squash=1.6)
    img = clouds(img, rng, 0.15, 0.55, hexc("#f48a8a"), 0.35, streak=2.2)
    img = stars(img, rng, 500, 0.25, strength=0.6)
    haze = hexc("#e57f86")
    img = ranges(img, rng, [
        dict(base=0.62, amp=0.12, scale=420, lit=hexc("#9b5a8d"), shade=hexc("#74457f"), haze=0.55, fog=0.4),
        dict(base=0.7, amp=0.16, scale=340, lit=hexc("#74457f"), shade=hexc("#533475"), haze=0.4, fog=0.4),
        dict(base=0.8, amp=0.17, scale=270, lit=hexc("#4c2f6b"), shade=hexc("#322157"), haze=0.26, fog=0.35),
        dict(base=0.9, amp=0.17, scale=210, lit=hexc("#2c1e50"), shade=hexc("#1a1238"), haze=0.12, fog=0.2),
        dict(base=1.02, amp=0.15, scale=160, lit=hexc("#150d2e"), shade=hexc("#0b0720"), haze=0.0),
    ], haze)
    return img


def scene_snow_peaks(rng):
    img = vgradient([(0, hexc("#3b82cf")), (0.55, hexc("#8fc2ee")), (1, hexc("#dcecf8"))], top=0, bottom=0.6)
    img = glow(img, W * 0.8, H * 0.22, H * 0.5, hexc("#ffffff"), 0.35)
    img = clouds(img, rng, 0.08, 0.5, hexc("#ffffff"), 0.5, streak=1.2)
    haze = hexc("#cfe3f4")
    snow = (hexc("#f6fbff"), 0.55, H * 0.1)
    img = ranges(img, rng, [
        dict(base=0.64, amp=0.38, scale=360, lit=hexc("#a9c3e0"), shade=hexc("#7f9fc6"), haze=0.45, snow=snow, fog=0.3, light=-1.0),
        dict(base=0.76, amp=0.36, scale=280, lit=hexc("#8caad0"), shade=hexc("#5f81b0"), haze=0.28, snow=snow, fog=0.3, light=-1.0),
        dict(base=0.9, amp=0.26, scale=220, lit=hexc("#6b8cb8"), shade=hexc("#41608f"), haze=0.12, snow=snow, fog=0.1, light=-1.0),
        dict(base=1.02, amp=0.16, scale=170, lit=hexc("#eef6fd"), shade=hexc("#b4cde6"), haze=0.0, light=-1.0),
    ], haze)
    return img


def scene_desert_dusk(rng):
    img = vgradient([(0, hexc("#27235b")), (0.45, hexc("#a44a7c")), (0.8, hexc("#f2845c")), (1, hexc("#ffc27a"))], top=0, bottom=0.55)
    img = glow(img, W * 0.78, H * 0.55, H * 0.45, hexc("#ffb070"), 0.6, squash=1.5)
    img = stars(img, rng, 700, 0.22, strength=0.7)
    img = clouds(img, rng, 0.1, 0.42, hexc("#e98a7a"), 0.3, streak=2.5)
    haze = hexc("#e49064")
    img = dunes(img, rng, [
        dict(base=0.57, amp=0.06, freq=1.5, lit=hexc("#c97258"), shade=hexc("#7a3d4f"), haze=0.5),
        dict(base=0.68, amp=0.10, freq=1.1, lit=hexc("#c0644e"), shade=hexc("#633049"), haze=0.3),
        dict(base=0.8, amp=0.13, freq=0.8, lit=hexc("#a64e45"), shade=hexc("#4a2543"), haze=0.15),
        dict(base=0.93, amp=0.14, freq=0.6, lit=hexc("#7d3a3f"), shade=hexc("#30193a"), haze=0.0),
    ], haze, light=-1.0)
    return img


def scene_lake_sunrise(rng):
    img = vgradient([(0, hexc("#3a5ba0")), (0.5, hexc("#e48f86")), (0.85, hexc("#ffc88a")), (1, hexc("#ffe2a8"))], top=0, bottom=0.62)
    img = glow(img, W * 0.5, H * 0.6, H * 0.55, hexc("#ffd49a"), 0.75, squash=1.4)
    img = disc(img, W * 0.5, H * 0.575, 52, hexc("#fff4d2"))
    img = clouds(img, rng, 0.1, 0.5, hexc("#ffc6a0"), 0.4, streak=2.0)
    haze = hexc("#f2b48d")
    img = ranges(img, rng, [
        dict(base=0.62, amp=0.14, scale=320, lit=hexc("#9a7a96"), shade=hexc("#7a6291"), haze=0.5, fog=0.35),
        dict(base=0.625, amp=0.09, scale=250, lit=hexc("#6d5b7b"), shade=hexc("#4c4469"), haze=0.3, fog=0.3),
    ], haze)
    img = reflect(img, 0.63, rng, hexc("#c9708a"), 0.25, ripple=6.0, dark=0.88,
                  glitter=(W * 0.5, hexc("#ffe0a0"), 0.5))
    shore = ridge_profile(rng, 0.97, 0.05, 240, 5, False)
    img = paint_layer(img, shore, hexc("#241b36"), hexc("#150f25"), haze, 0.0, rng, texture=0.02, facet=0.0)
    return img


def scene_pine_golden(rng):
    img = vgradient([(0, hexc("#5a8ed0")), (0.5, hexc("#b8d4e8")), (0.9, hexc("#ffe7b5")), (1, hexc("#ffdf9e"))], top=0, bottom=0.62)
    img = glow(img, W * 0.3, H * 0.4, H * 0.55, hexc("#fff0c0"), 0.55)
    img = clouds(img, rng, 0.06, 0.4, hexc("#fff6e0"), 0.35, streak=1.6)
    haze = hexc("#f1d9a8")
    img = ranges(img, rng, [
        dict(base=0.55, amp=0.16, scale=380, lit=hexc("#9ab0a8"), shade=hexc("#7b978f"), haze=0.62, fog=0.4),
    ], haze)
    img = forests(img, rng, [
        dict(base=0.62, amp=0.1, scale=330, size=40, lit=hexc("#7a9a6a"), shade=hexc("#5d8060"), haze=0.5, fog=0.4),
        dict(base=0.73, amp=0.13, scale=280, size=58, lit=hexc("#5c8352"), shade=hexc("#406a47"), haze=0.34, fog=0.4),
        dict(base=0.86, amp=0.14, scale=240, size=84, lit=hexc("#3f6a3f"), shade=hexc("#264d32"), haze=0.16, fog=0.2),
        dict(base=1.02, amp=0.12, scale=200, size=130, lit=hexc("#234a30"), shade=hexc("#143626"), haze=0.0),
    ], haze)
    return img


def scene_misty_valley(rng):
    img = vgradient([(0, hexc("#a9b9d3")), (0.6, hexc("#d6dfea")), (1, hexc("#f1f2f2"))], top=0, bottom=0.65)
    img = glow(img, W * 0.7, H * 0.3, H * 0.6, hexc("#ffffff"), 0.4)
    haze = hexc("#e3e8ef")
    img = ranges(img, rng, [
        dict(base=0.55, amp=0.2, scale=380, lit=hexc("#a9b5ca"), shade=hexc("#97a6bf"), haze=0.62, fog=0.55, texture=0.03),
        dict(base=0.66, amp=0.22, scale=320, lit=hexc("#8e9db8"), shade=hexc("#7889a8"), haze=0.5, fog=0.55, texture=0.03),
        dict(base=0.78, amp=0.22, scale=260, lit=hexc("#71829f"), shade=hexc("#5a6d8f"), haze=0.36, fog=0.5, texture=0.03),
        dict(base=0.92, amp=0.2, scale=200, lit=hexc("#52647f"), shade=hexc("#3b4d6c"), haze=0.2, fog=0.3, texture=0.03),
        dict(base=1.04, amp=0.16, scale=170, lit=hexc("#364660"), shade=hexc("#243349"), haze=0.04),
    ], haze)
    return img


def scene_starry_lake(rng):
    img = vgradient([(0, hexc("#02060f")), (0.6, hexc("#0a1a38")), (1, hexc("#1e3a5e"))], top=0, bottom=0.62)
    img = milky_way(img, rng, 0.9, angle=-0.5, offset=0.3)
    img = stars(img, rng, 3200, 0.6)
    haze = hexc("#1b3558")
    img = ranges(img, rng, [
        dict(base=0.63, amp=0.12, scale=340, lit=hexc("#1a2c48"), shade=hexc("#101d33"), haze=0.4, fog=0.3),
    ], haze)
    img = forests(img, rng, [
        dict(base=0.625, amp=0.03, scale=200, size=50, lit=hexc("#07101c"), shade=hexc("#050b14"), haze=0.1, depth=H * 0.08),
    ], haze)
    img = reflect(img, 0.64, rng, hexc("#0b1a30"), 0.3, ripple=3.0, dark=0.9)
    shore = ridge_profile(rng, 0.975, 0.04, 260, 5, False)
    img = paint_layer(img, shore, hexc("#04080f"), hexc("#02050a"), haze, 0.0, rng, texture=0.0, facet=0.0)
    return img


SCENES = {
    "dawn-peaks": (scene_dawn_peaks, 11),
    "golden-dunes": (scene_golden_dunes, 22),
    "alpine-lake": (scene_alpine_lake, 33),
    "forest-mist": (scene_forest_mist, 44),
    "aurora-night": (scene_aurora_night, 55),
    "dusk-ridges": (scene_dusk_ridges, 66),
    "snow-peaks": (scene_snow_peaks, 77),
    "desert-dusk": (scene_desert_dusk, 88),
    "lake-sunrise": (scene_lake_sunrise, 99),
    "pine-golden": (scene_pine_golden, 110),
    "misty-valley": (scene_misty_valley, 121),
    "starry-lake": (scene_starry_lake, 132),
}


def encode(img, path, quality):
    rgb = (img * 255.0 + 0.5).astype(np.uint8)
    header = f"P6\n{W} {H}\n255\n".encode()
    cmd = ["magick", "ppm:-", "-quality", str(quality), "-define", "webp:method=6",
           "-define", "webp:sns-strength=50", "-define", "webp:filter-strength=20", str(path)]
    subprocess.run(cmd, input=header + rgb.tobytes(), check=True)


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--out", default=str(Path(__file__).resolve().parent.parent / "assets" / "wallpapers"))
    ap.add_argument("--only", nargs="*")
    ap.add_argument("--quality", type=int, default=88)
    args = ap.parse_args()
    out = Path(args.out)
    out.mkdir(parents=True, exist_ok=True)
    names = args.only or list(SCENES)
    total = 0
    for name in names:
        if name not in SCENES:
            sys.exit(f"unknown scene {name}")
        scene, seed = SCENES[name]
        rng = np.random.default_rng(seed)
        img = scene(rng).astype(np.float32)
        img = finish(img, np.random.default_rng(seed + 1000))
        path = out / f"{name}.webp"
        encode(img, path, args.quality)
        size = path.stat().st_size
        total += size
        print(f"{path.name}: {size / 1024:.0f} KiB")
    print(f"total: {total / 1024 / 1024:.2f} MiB")


if __name__ == "__main__":
    main()
