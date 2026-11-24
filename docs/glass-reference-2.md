# Liquid Glass reference 2: measured from the 2026-11-24 iPadOS 26 recording

Source: `ScreenRecording_11-24-2026 15-34-36_1.mov` (60.2 s, 960x720, 2849 frames, variable rate, mean 21.1 ms per frame = 47 fps;
115 frames are >40 ms apart, i.e. the recorder stalls now and then). Everything below was measured on
decoded frames (PIL-free numpy + ImageMagick). Timestamps are the video's own pts in seconds. The media file
was treated as data only. Key frames/strips are in [docs/design/glass-ref/](design/glass-ref/) (force-added, the
folder is otherwise gitignored). Extends [reference/safari-ipados26.md](reference/safari-ipados26.md); that file's
"Liquid Glass switch" section is confirmed and refined here.

Legend: **[M]** measured, **[V]** read visually from frames, **[G]** guess / inference. "px" = recording pixels.

## 0. What is (and is not) in this recording

Read this first, so nobody expects data that is not there.

| Time (s) | Content |
|---|---|
| 0.0 - 30.5 | Safari (windowed, dark mode, tab bar "separate"), the "Startseite anpassen" **sheet** already open: 6 toggles flipped repeatedly (toggle lens), rows reordered by drag, sheet content scrolled, sheet dragged |
| 30.5 - 31.0 | Sheet **slides in** after tapping "Bearbeiten" |
| 31.5 - 33.7 | Sheet **X** held/hovered, sheet dragged up/down by pointer |
| 34.4 - 34.65 | Sheet **dismissed** (slides down) |
| 35.6 - 36.3 | Safari window **minimises to the Dock** (home gesture), Dock/widget visible |
| 38.5 - 40.5 | Settings app opens from the Dock icon |
| 40.5 - 60.2 | Settings > Erscheinungsbild > **Liquid Glass** page: a *Transparent <-> Tinted* slider with a live preview (circle button + search pill over a photo). The slider is dragged end to end several times, which gives the cleanest glass data in the file |

**Not in the recording** (so no numbers; do not invent them): Safari page menu / any popover or context menu, the
address-field search dropdown, search-history list with remove-X, tab overview, "edit home screen" jiggle mode,
button hover on the main toolbar, press-and-hold on toolbar buttons. The closest things that *are* there: the sheet
(section C), the window-to-Dock card (C.4), the row drag in the sheet (E), the X button press (B.1) and the switch/slider lens (B.2, B.3).
If those need exact numbers the user has to record them (see section G).

**Scale.** The 960x720 frames are an iPad screenshot scaled down. The switch (57x25 px track) matches iOS 26's 64x28 pt
switch if 1 pt = 0.889 px (a 1080x810 pt iPad, 960/1080). With that, the sheet is 495 px = 557 pt wide and the close button
38 px = 43 pt (HIG: 44 pt). **[G]** the device is a 1080x810 pt iPad; all "pt" figures below are px / 0.889 and only as good as that guess.

**Which glass style was on.** The Liquid Glass slider rests at its *right* end (Tinted) at 42.4 s and at 59 s, so every frame before
46 s (Safari, sheet, Dock) is rendered in **Tinted** mode, not the default look. **[M]** Transparent exists only in the
preview card while the slider is pulled left. When matching "the" iPadOS glass, decide which of the two Axion's
`glass.style`/tint presets represent; probably both (see section A.4).

---

## A. Glass colour, tint, brightness, rim

### A.1 Transparent vs Tinted, same elements, same backdrop (the best data in the file)

Frames `f_0468` (t = 46.7 s, slider at far left) and `f_0587` (t = 58.6 s, slider at far right). Backdrop = photo of sky,
trees, a bright building ledge. Images: `lg-transparent.png`, `lg-tinted.png`, `lg-pill-zoom-transparent-vs-tinted.png`.

Round button (menu icon), 38 px circle (43 pt), over sky (backdrop rgb 169,195,219, lum 192) **[M]**:

| | rgb | lum | ratio vs backdrop |
|---|---|---|---|
| backdrop just outside | 169,195,219 | 192 | 1.00 |
| Transparent | 130,158,179 | 154 | 0.77 (R), 0.81 (G), 0.82 (B) |
| Tinted | 77,89,98 | 87 | 0.456 (R), 0.456 (G), 0.448 (B) |

Search pill, 43 px high (48 pt), over sky above/trees below **[M]**:

| | interior mean rgb | lum | texture std (backdrop show-through) |
|---|---|---|---|
| Transparent | 62,83,93 (mid) / 42,63,73 (right end) | 80 / 60 | 23.6 / 16.6 |
| Tinted | 50,60,66 (mid) / 40,57,69 (right end) | 59 / 55 | 5.3 / 9.2 |

Vertical profile through the pill at x = 820 (lum, every 2 px, top to bottom, y = 122 .. 166) **[M]**:

- Tinted: 90 | 60 57 55 52 52 53 52 52 51 52 51 51 51 53 56 58 59 66 68 | **102** (rim) | 64. The body is a flat dark slate (about 51-59);
  where the backdrop under it is the bright ledge (lum 216, just below the pill) the pill still only reaches 66-68.
  Bottom edge has a **1-2 px light rim** at lum 102 (+34 over the body). The top edge has no distinct rim, only the step 90 -> 60.
- Transparent: 114 (top rim, 2 px) | 89 84 82 80 79 78 80 79 | 56 54 49 49 51 52 52 49 47 49 47 53 | **116** (bottom rim) | 66. Both edges carry a 1-2 px
  bright rim (+25 .. +60 lum over the body), the body keeps the backdrop's structure.

Fit from the two button/pill points **[G, two data points]**: Tinted out ~ 0.35 * backdrop + 0.65 * (~31, a neutral dark grey rgb ~30,32,34), i.e. a
~65 % opaque dark-grey fill with heavy blur. Transparent out ~ 0.76 * backdrop + 0.24 * (~31), ~24 % tint and **almost no blur** (std 24 vs 5).

**Refraction (Transparent), visible in `lg-pill-zoom-...png`:** the inside of the pill is *not* a blurred copy of the backdrop. About 12-15 px along the
left edge the building facade is bent and mirrored (an S-shaped fold, the ledge curve appears twice), further in the content is
slightly magnified and sharp; a milky haze of a few percent covers it. The round button shows the same inward-bent rim. This is a lens profile
with strong edge displacement (about 15-25 % of the pill height at the very edge), not a constant offset. **[V]** Tinted: the same shapes, but the displaced
content is blurred into a gradient (std 5), only brightness drifts (darker towards the top-left, brighter bottom right, see tinted pill). **[V]**

Intermediate slider positions (pill interior, same pixel box; v = slider fraction, estimated from the fill end) **[M]**:

| v | 0.0 | 0.15 | 0.3 | 0.5 | 0.7 | 0.9 | 1.0 |
|---|---|---|---|---|---|---|---|
| texture std | 18.2 | 16.2 | 13.7 | 11.8 | 8.1 | 5.2 | 3.6 |
| mean rgb | 53,65,69 | 54,68,72 | 57,72,78 | 59,75,82 | 52,67,73 | 48,60,66 | 47,56,62 |

The blend is **continuous** (opacity and blur rise together), not two presets. Note the mean *brightness* barely changes (63 -> 55): Tinted does not make
the glass brighter or "frostier", it darkens a little and removes detail. **[M]**

### A.2 Safari toolbar in Tinted, dark mode, over a dark red wallpaper

Frame `f_0290` (28.9 s), crop `safari-toolbar-tinted.png`. **[M/V]**

- Capsules/circles are dark and nearly equal to the wallpaper: interior lum 44-50 vs wallpaper 39-44 right beside them, i.e. only **+5 .. +10 lum**.
  Disabled Back circle: 44 (rgb 50,41,50) with a dim chevron. So on a dark backdrop Tinted glass is *not* a lighter plate; the shape is carried by a
  **1 px lighter rim (outer edge, top brighter than bottom)** and a faint inner top highlight.
- Layout (separate tab bar): row 1 = sidebar circle (38 px), back circle (38 px, 10 px gap), address capsule (345 px wide x 40 px, 308..652), right group = **one** capsule (share, +, tabs, 3 icons, no
  separators) ; row 2 = full-width tab strip capsule (~28 px high) with a dark **inset** selected segment ("Startseite") and a hairline divider between inactive tabs.
- The tab strip shows the wallpaper *blurred* through it (colours survive, detail does not): blur radius larger than 8 px **[G]**.
- Icons/text on the glass are plain white at ~100 % (selected) or ~60 % (inactive/disabled).
- The "Bearbeiten" button on the page is a dark translucent capsule: lum 97 (text included) vs 58 backdrop, no press state is visible in the 6 frames around the tap. **[V]**

### A.3 Sheet, Dock, widget (Tinted)

- Sheet ("Startseite anpassen"): the **header band** (title + X, ~y 40..120) is translucent and shows the red page (rgb ~63,38,39 at y 100; lum 43) while the body
  below is opaque neutral dark (25,24,27) (lum 24). Rows are cards (rgb ~37,36,40) on that body, 12 px radius **[M]**. The header goes into the content with a soft fade:
  rows that scroll under it are blurred and faded (`sheet-row-reorder` in the contact strip, rows "Favoriten" at the top at 24.6-25 s) = scroll-edge effect. **[V]**
- X button, rest: circle 38 px, fill lum 39-41 (backdrop 22), glyph white 1.5 px stroke. **[M]**
- Back button on the Liquid Glass settings page: 38 px circle, flat rgb 29,29,29 on a pure black page, 1 px lighter rim, white chevron. **[M]**
- Dock: one long rounded glass capsule (full width minus ~10 px, ~70 px high), brighter rim, content visible blurred (colour only); Dock widget (battery rings): dark translucent card lum ~32 vs 38 outside (x0.85), 22 px radius. **[V, coarse]**

### A.4 What this means for Axion's two modes **[G]**

The preview's Transparent end = Axion's current "refractive, low-tint" glass; the Tinted end = a ~65 % dark-grey fill + strong blur + rim.
iPadOS exposes this as one continuous slider; Axion should expose one continuous `glass.tint_amount`-style control that scales **fill alpha (0.24 -> 0.65),
blur (~0 -> large) and refraction visibility together** rather than two modes. The measured values are in A.1.

---

## B. Press / hover / drag behaviour

### B.1 Round glass button (sheet X): press or pointer-down

Frames 1498-1530 (31.41-32.04 s), strip `x-button-hover.png`. **[M]**

| | rest | pressed/hover |
|---|---|---|
| diameter | 37-38 px (42 pt) | **53 px** (60 pt), **x1.40** |
| fill (lum over backdrop 22) | 39-41 | **81 -> 103** (peak 107 after 0.5 s), i.e. **+64 .. +66 lum, 2.6x** |
| glyph | white, 1.5 px | stays white and scales with the circle (about x1.35) |

Timing (frame by frame, 19-20 ms per frame): frame 1500 (31.472) fill 43 (unchanged); **frame 1501 (31.490) fill already 81 and diameter 41-43**; then diameter
41 -> 45 -> 47 -> 49 -> 51 -> 53 over frames 1501-1506 (**about 95 ms, close to linear ~2 px/frame, then a hard stop at 53, no visible overshoot**); fill 81 -> 91 -> 97 -> 99 -> 101 -> 103.
**The brightness jumps within one frame (<=20 ms); the size follows over ~100 ms.** After ~0.4 s the fill creeps 103 -> 107 (still held).
Release (frames 1612-1630, 33.60-33.94 s): diameter 52 -> 48 -> 45 -> 43 -> 40 -> 39 -> 37 over frames 1612-1619 (**~120 ms**), fill 80 -> 75 -> ... -> 58 -> ~41 over ~0.35 s (a slower fade than the size).
Press is a *scale + lighten* only; the circle stays a circle (w = h within 1 px), no squash, no extra rim in the video. **[M]**
Caveat: the video cannot tell trackpad-hover from pointer-down; the hold lasted 2.1 s while the sheet was dragged, so it is a press. A pure hover would likely be weaker (the user
wants this checked: see G). The dismissing tap at 34.40 s shows the X at rest (frames 1648-1654), so a *quick* tap needs no visible pre-press.

### B.2 Switch (toggle): the lens

Strip `toggle-lens-sequence.png` (frames 405-470, every 2nd). Track 57x25 px (64x28 pt), knob 34x22 px (38x25 pt). **[M]**

Timeline of one press-hold-release (toggle Datenschutzbericht, press ~8.49 s, release ~9.06 s):

| t (s) | frame | what |
|---|---|---|
| 8.490 | 405 | opaque white knob (255,255,255) on green track (43,200,75) |
| 8.528 | 407 | unchanged (press registered but nothing visible yet, ~2 frames) |
| **8.567** | 409 | knob goes **translucent/milky** (white ~50 % over green, no size change yet) |
| **8.603** | 411 | grey frosted lens, ~1.1x, the track begins to show through |
| 8.642-8.680 | 413-415 | lens grows to full size, dark U-shaped inner rim appears (track dark background magnified), outer drop shadow to the right |
| 8.72 - 9.06 | 417-435 | **hold**: size constant, the lens does not breathe |
| 9.057 | 435 | release: lens shrinks, frosted/milky again |
| 9.095-9.170 | 437-441 | knob-size milky pill, track green -> grey crossfade runs (green width 49 -> 0 between 9.188 and 9.227) |
| 9.208-9.283 | 443-447 | pill turns white and travels to the new end (3 frames) |
| 9.30-9.47 | 448-456 | white knob settles (x 48 -> 45), done at ~9.47 s |

Press-to-full-lens **~0.19 s (frames 409->415)**, release-to-rest **~0.4 s**. **Lens size** at hold: about 51-58 px wide, 34 px tall = **x1.5-1.7 wide, x1.5 tall** vs the knob
(width measured with the dark rim, height 34 vs 22 px). The lens is centred on the knob, the right edge sticks out past the track by ~17 px. Inside the lens the green track is lighter and
**magnified** (rgb 48,200,81 vs 43,200,75 outside; inside std 8.6, i.e. the refracted track shows an edge), a **dark left inner rim** (lum 95 -> 137 over 3 px) and the
outer **dark drop shadow** (lum 53 -> 32 over 16 px on the right). Frosting (milky white) is the *transition material* before and after the clear lens. Matches the older
`safari-ipados26.md` description (1.45x/1.4x) to within measurement error; take **x1.5 / x1.5**.

### B.3 Slider thumb (same lens, different place: Liquid Glass page)

Strips `slider-press.png` (43.55-44.5 s), `slider-release.png` (56.9-58.0 s), `slider-drag.png` (45.65-46.7 s). **[M/V]**

- Rest: opaque white pill 33x22 px (37x25 pt), soft dark halo around it. Track 4 px blue (#0A84FF-like, rgb ~10,132,255) fill, dark-grey remainder.
- **Press (t = 43.72 -> 43.83):** frame 1988 white, frame 1991 (43.77) white, **frame 1994 (43.83) already a clear glass lens ~45 px wide**, frame 1997 (43.89) full size
  **~51x34 px (x1.5)**. The white -> glass change is a **cross-frame jump (<=1-2 frames, ~20-40 ms)**, not a slow fade, and the lens appears as it grows. Inside the lens the blue fill is
  magnified/brighter (stroke about 2x thicker) and a small dot (the previous knob centre) shows at the bottom.
- **Drag:** the lens centre sits on the value (fill end = lens centre, offset <= 3-6 px at ~1100 px/s), the lens keeps a constant rounded-rectangle shape (no measurable stretch/squash along the drag at that
  speed), the **track stays still**: only the lens moves over it. The lens can be pushed onto the far end; the blue line then **thins** (hairline at the end stop, `slider-release.png`
  row 2) = tension feedback. **[V]**
- **Release (t = 57.24 -> 57.55):** lens shrinks while it frosts (milky blue-grey at 57.28), reaches knob size at ~57.40 (milky), is the opaque white knob again by ~57.55-57.60. **~0.30 s** lens -> knob,
  mirrors the switch (B.2). During this the knob first appears *light blue-grey* (the track colour mixing in), the white completes last.

### B.4 Sheet / window drag (the "does the surface behind move 1:1?" question)

- The **sheet follows the pointer rigidly**: the X button keeps a constant offset to the title (title y 151 -> X centre y 169, 171 -> 191, 178 -> 198; 18-20 px every time). Between 32.1 and 33.6 s the title
  moves 90 -> 189 -> 79 -> 140 -> 90 px: it is dragged down 99 px, **springs past the rest position by 11 px upwards (79 vs 90)** when released/pulled, then settles at 90 by 33.61 s. **[M]**
- Content **behind** the sheet does not move at all (page, tab bar, shield card stay put) and is not re-blurred/dimmed by the sheet's position. The scrim behind the sheet is a constant darkening (the whole page
  goes from lum ~44 to ~28 while the sheet is up: x0.65, **[G]** from two coarse samples). 
- Glass **inside** a moving surface (the X) moves with it and keeps its press state. No stretch/squash of the sheet or the X at the speeds in this clip (peak ~2000 px/s). **[V]**
- Row reorder inside the sheet (24.2-26 s): the lifted row gets a **lighter card** (about +10 lum) with a soft shadow, the neighbours slide to make room in ~150-200 ms (3-4 frames at 10 fps). Contents
  scrolled under the header blur and fade. **[V]**

---

## C. Sheets, menus, windows: appear / morph / dismiss

Only one sheet and the window/app transitions exist in the file.

### C.1 Page sheet appears (Bearbeiten -> sheet)

Frames 1465-1492 (30.60-31.11 s). Title y (px) per frame, measured: 1468: 341, 1469: 294, 1470: 254, 1471: 221, 1472: 194, 1473: 172, 1474: 139, 1476: 121, 1478: 109, 1480: 101,
1482: 95, 1484: 93, 1486: 92, 1488: 91, 1492: 90 (rest). **[M]**

- **Slides up from below the screen edge**, no scale and no fade; its width is the final width (495 px = 557 pt) from the first frame, the corners are already round. Origin is the bottom edge, *not* the "Bearbeiten" button
  (no morph from the button).
- Deceleration: remaining distance 164 -> 104 -> 49 -> 31 -> 19 -> 11 -> 5 -> 3 -> 2 px, ratio ~0.6 per 38 ms = exponential decay with **tau ~75 ms**; **no overshoot**
  (monotonic) -> critically damped spring, ω ~ 13 rad/s (**[G]** from the decay rate, response ~0.4 s from fully off-screen to within 1 px).
  Initial velocity about 2500 px/s (47 px / 19 ms) at the first visible frames.
- The page behind dims in step with the sheet **[V]**.

### C.2 Sheet dismissed (X)

Frames 1654-1667 (34.397-34.64 s), strip `sheet-dismiss.png`. Title y: 90 (34.397) -> ~180 (34.415) -> 246 (.433) -> 336 (.453) -> [recorder stall of 3 equal frames] -> 387 (.528) -> 471 (.547) -> 528 (.567) -> 576 (.585) -> 621 (.603) ->
684 (.623) -> off-screen (.64). **[M, ±8 px]**
Slides straight down off-screen in **~0.24 s** (one 60 ms stall excluded) at a roughly constant **2500-3500 px/s** (an ease-in: no slow start, no deceleration), page undims in step. No fade, no scale.
Dismiss is **faster and more linear than the appear**.

### C.3 Settings opening from the Dock icon (and "windowed" iPadOS)

Frames at 10 fps (38.4-40.0 s): the Settings icon grows from its Dock slot (~60 px) to a ~180 px rounded icon card first, then the app surface is black for ~0.7 s (loading), then
the sidebar and detail fade in (~0.25 s); an 8 px dark placeholder "card" with a skewed (perspective) left edge appears at 39.0 s. **[V]** The app content is fully opaque, no glass is involved.

### C.4 Window shrinks into the Dock

Frames 1706-1722 (35.60-35.96 s), 10 fps contact in the video: the Safari window **drops, shrinks and becomes a frosted rounded translucent card** (blur + slight tint, ~30 px corner radius, the page
is no longer readable) while the wallpaper (red tree) fades in around it; the card then collapses to the Safari **icon** (~80 px rounded square), which slides left along the Dock and shrinks into its slot while the neighbouring icons
make room. Total ~0.6 s; card -> icon at ~35.78 s. **[V]** This is the only moment where a *window* is glass; the card keeps its aspect until it is ~210x140 px. **[G]** spring with high damping.

### C.5 Menus / popovers / context menus

**Not in the recording.** (Prior knowledge, unverified here, not to be treated as measured: iPadOS 26 menus morph from the tapped button.) Record one and fill this in; see G.

---

## D. What merges / connects

All observations **[V]** unless noted.

| Pair | Observed |
|---|---|
| Round button + search pill in the Liquid Glass preview, gap ~10 px (button right edge 596, pill left ~606) | **Never merge**, in Transparent and in Tinted, even though the two lenses' edge folds almost touch in Transparent. Each is its own glass shape. |
| Safari sidebar circle + back circle (gap ~10 px) | separate shapes |
| Safari toolbar, share + "+" + tabs | **one** capsule (a pre-grouped control, not a runtime merge) with three glyphs and no dividers |
| Address capsule vs the circles/groups left and right (gap 20+ px) | separate |
| Tab strip vs toolbar row (gap ~10 px) | separate |
| Sheet X vs the sheet | separate shape; the X is an independent glass that moves rigidly with the sheet |
| Switch lens vs track | the lens is *its own glass layer* over the track (no smooth-min with anything) |
| Slider lens vs the track icons at each end | separate |

So in this recording **nothing ever fuses or "drips"**; no element came within a merge distance of another during motion, and the user-requested rule "buttons side by side never connect"
is confirmed for 10 px gaps. The only fusing seen is *by design* (the grouped share/+/tabs capsule). Axion's `merge_distance`/bridge logic should therefore default to **off between sibling buttons**
and only act for menu-from-button (not verifiable here, see C.5).

---

## E. "Edit home screen" style over-screen windows and the search-history list

- **Edit-home-screen jiggle mode / over-screen windows:** not recorded. The only over-screen surfaces are the page sheet (C), the Settings window and the minimise card (C.4).
- **Search history list with remove-X:** not recorded. The address field is visible (placeholder "Website suchen oder öffnen", puzzle + mic icons) but never focused.
- **Row reorder / drag handles** (the "≡" at the right of each sheet row; the lifted row = lighter card, +10 lum, a few px of vertical lift): B.4.

---

## F. Mapping to Axion (suggested defaults, nothing was changed)

| Finding | Suggested handling |
|---|---|
| Circle button press: x1.40 scale, +64 lum, brightness leads size by ~80 ms, release 120 ms/350 ms | `glass.press_scale = 1.4` for **small round** controls (<= 44 px), smaller for wide pills (unmeasured); brightness a separate fast spring/step. |
| Lens for switch/slider: 1.5x, white knob -> milky -> clear lens in ~0.19 s, back in ~0.3-0.4 s, track colour crossfade 0.15-0.2 s | Already modelled; use these durations/sizes as test targets. |
| Tinted vs Transparent: one continuous control, alpha 0.24 -> 0.65, blur ~0 -> heavy | single `glass.tint_amount` 0..1 driving fill alpha, blur radius and refraction contrast |
| Tinted fill is neutral dark grey (~rgb 30,32,34) over the backdrop on a dark theme | do not tint from the page; keep neutral |
| 1-2 px rim: lighter on the bottom in Tinted (+34), both edges in Transparent (+25 .. +60) | rim strength scales with transparency (more rim when more transparent) |
| Sheet: slides from bottom, critically damped ω ~ 13 rad/s (~0.4 s), close ~0.24 s ease-in | popup/sheet spring config for overlays that are not button-anchored |
| Sheets follow the pointer 1:1; X inside keeps a fixed offset; backdrop content never moves | drag handler on the sheet only |
| Sibling glass buttons never merge at >= 10 px | keep `merge_distance` effectively < 10 px for plain siblings |

---

## G. Gaps to record next (cheap, 30 s each)

1. A **Safari page menu (≡) and the "…" share menu**: popover origin/scale, size, stagger, dismiss. (C.5 empty.)
2. The **address field focused** with the suggestions dropdown, and the **history list with the remove-X** (E empty).
3. **Pointer hover vs click** on a toolbar button in the *main* toolbar (B.1 cannot separate them).
4. Press on a **wide pill** (e.g. the address field, the tab strip) and a long-press on a tab (context menu).
5. The whole Liquid Glass slider in **Transparent** mode (everything in this clip before 46 s is Tinted), Safari toolbar + sheet + Dock.
6. Tab overview open/close.

## H. Files

`docs/design/glass-ref/` (all PNG, 1.2 MB total): `lg-transparent`, `lg-tinted`, `lg-pill-zoom-transparent-vs-tinted` (A.1), `toggle-lens-sequence` (B.2), `slider-press`, `slider-release`, `slider-drag` (B.3),
`x-button-hover` (B.1), `sheet-slide-in`, `sheet-dismiss` (C.1, C.2), `safari-toolbar-tinted` (A.2), `safari-sheet-rest` (A.3).
