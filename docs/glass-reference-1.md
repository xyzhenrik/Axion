# Glass reference 1: measurements from a real iPadOS 26 Safari recording

Source: `ScreenRecording_11-24-2026 15-32-28_1.mov` (111.6 s, 960x720, VFR nominally 48 fps, German UI,
Safari in a window on iPadOS 26, github.com pages). Frames were extracted with ffmpeg and sampled with
plain Python (rgb24 pipe, no numpy). All times are video time in seconds (`m:ss` where noted).
Key frames: `docs/design/glass-ref/` (the directory is gitignored, committed with `-f`).

Confidence tags: **[M]** measured from pixels, **[V]** read visually from frames (+-3 px / +-1 frame),
**[G]** guess/inference. Colours are sRGB 8-bit as seen in the (already tone-mapped, re-encoded) video.

## 0. Limits of this material (read first)

* Backdrops available: white GitHub (light, t 0 to 91), near-black GitHub (dark, from 1:31 to end), a
  dimmed (23 %) white page, small saturated spots (blue "OFFNEN" button, green "Code"/"Create repository"
  buttons, avatar photos). **No photo / busy wallpaper backdrop and no strongly colourful backdrop** exist
  in this recording, so "colourful" and "busy" glass behaviour is only inferred from the small blue/green
  bleed through menus (section 1.4). Ask for a second recording over a photo if exactness matters there.
* Safari here uses a **floating address pill + separate button groups**, no OS title bar; status bar is on top.
* Video compression flattens 1-2 level differences; treat deltas below 3 levels as noise.

## 1. Glass colour, tint, brightness, rim, shadow

### 1.1 What the glass is (summary)

iPadOS 26 Safari glass is **mostly a frosted white/black sheet with a little backdrop show-through**, not a
clear lens, when it sits at rest on large surfaces (menus, address pill, bars). Real refraction/magnification is
visible **only during morph animations** (section 3.2). At rest: soft shadow, 1 px hairline, almost no specular.

### 1.2 Light backdrop (white page, lum 255)

| Element | Sample (RGB / lum) | vs backdrop | Notes |
|---|---|---|---|
| Address pill, rest | 253 (t 1.0, **[M]**) | -2 levels | fill nearly white; bottom edge row 245 then shadow tail 229 -> 255 |
| Address pill, held/lifted | 255 | +2 | brightest, drop shadow under pill |
| Back/forward circle, rest | 248-250 centre, 246 near edge, outer hairline 235-243 (t 35.4 **[M]**) | -2.5 % | soft radial shading, visible grey ring + faint shadow |
| Back button, pressed/held | 255 fill, 1 px rim 237-241 (t 36.5, 36.9 **[M]**) | 0 | fill == page white, halo gone, only hairline rim |
| Right capsule (share, +, tabs) | 251 (t 1.0) | -4 | one capsule for three buttons |
| Tab bar track | 228-229 (-10.6 %) | | grey inset track, not glass-white |
| Active tab pill | 253 | | white pill, hairline 245/230 |
| Menu panel on un-dimmed page (page menu t 76.0) | 249-252, slight cool cast e.g. (249,249,249)..(252,252,252) | -1 % | almost opaque |
| Menu panel on dimmed page (long-press menu t 7.6) | 237,237,239 over backdrop 196 | **+41 levels, +21 %** | |
| Menu panel, edge pixel row | (229,228,233) shadow, **(207,206,211) hairline 1 px**, (236,235,240) AA, (251) interior | hairline -17 % vs interior | thin dark outline, **no bright specular rim** |
| Menu row highlight (pressed/hover row) | 217 on 252 (t 82.0) | **-14 % black** | rounded rect, inset ~6 px from panel edge **[V]** |
| Sidebar panel | (226,230,236) | cool blue-grey, -11 % | opaque-ish tinted material |
| Sidebar selected row | (231,231,231) + shadow above/below (196 -> 231 over ~18 px) | neutral, lifted | looks like a lifted glass chip |
| Form sheet ("Erweiterungen verwalten") | (239,238,245) on dimmed page 196 | opaque light lavender | **not translucent** (no show-through) |

Derived glass model (light, **[G] from the numbers**): fill = **white at ~0.70 alpha** over a heavily blurred
backdrop, because 0.70*255 + 0.30*196 = 237 matches the dimmed-page menu, and the same fill on a white
page yields 252-255. Blur radius is large (blue button behind the tab menu is smeared into a ~60 px soft haze).

### 1.3 Dark backdrop (page rgb (8,9,14))

| Element | Sample | Delta |
|---|---|---|
| Menu panel (t 91.0) | (21,22,27), (20,21,26) | **+13 levels** over backdrop = ~+5 % white, slight blue bias (+5 B) |
| Menu hairline | outer 1 px (6,7,12) darker, then (15,16,21), then (21,22,27) | edge is darker than backdrop by ~2 levels |
| Menu selected row | (32,33,37) | +11 over panel |
| Toolbar area | (11,14,19) | |
| "Menue anpassen" sheet | (15,19,15)..(19,18,21); inner grouped cards (38,37,40) | opaque dark sheet |
| Dimming of dark page when sheet opens | none measurable (page stays (8,9,14)) | black dim has no visible effect |

Dark glass = backdrop + ~5 % white, much less tinted than light glass. Text white.

### 1.4 Colourful backdrop (only small samples)

Tab menu over the blue "OFFNEN" button (dimmed page, t 13.5): through-glass colour (200,227,253) next to plain
glass (235,239,243). A pure blue button (0,122,255, dimmed x0.77) therefore shows as a **pale blue haze, about
25-30 % colour weight**, spatially blurred. Green button behind the long-press menu (t 7.6): (231,238,234) vs
(237,237,239): only ~3 % green weight at that blur. So colour bleed exists but is faint and wide.

### 1.5 Shadow

* Menu on white page: below the bottom edge lum 230 at the edge rising to 255 over **~27 px** (peak ~ -10 %
  black); left side 240 -> 228 over ~30 px. => blur radius ~28-30 px, y-offset small positive (~+6 px **[G]**),
  peak alpha ~0.10.
* Menu on dimmed page: 187 -> 196 (-4.6 %) over ~25 px, same shape.
* Lifted address pill on dimmed page: 171 vs 196 backdrop = -13 % directly under the pill.

### 1.6 Page dimming under context menus (important)

Black overlay with **alpha 0.231** (white 255 -> 196, tab track 228 -> 170-175, **[M]**), **no blur** on the
page. The **source element is lifted above the dim** and stays at full brightness: address pill, selected tab
pill (255 at t 13.5 while the bar is 196). Dim fade-in: 6.866 -> 7.054 = **~190 ms ease-out** (251, 244, 229,
222, 215, 209, 202, 200, 197, 196 at ~21 ms steps **[M]**). A preceding mild stage exists: while the long-press
is still held (6.15 -> 6.36) the page goes to 235 (-8 %) in ~200 ms, then jumps to 196 when the menu appears.

**Which popups dim:** long-press / context menus (address field t 7, tab t 13, sidebar tab t 57 and 1:03,
sheets t 72 and t 97 light only). **No dim:** pull-down menus from a button tap/hold (the "+" menu t 19.5, the
page-menu "=" at t 76, the back-button history list t 33.5). Sheets dim at 0.231 (196) as well.

## 2. Hover / press / hold / drag

The user touches an iPad (no hover). What the video shows:

### 2.1 Press-and-hold of the back button, then drag (t 35.4 to 38.6)

* Rest: circle **40 px** diameter (measured), fill 249.
* Held (t 36.3): **55 px** wide, 53 tall = **x1.35-1.38**; fill goes to pure white 255 with 1 px rim 237; shadow
  halo disappears **[M]**. The glyph turns from black-grey (fading in, t 36.3 grey, t 36.5 solid black) and
  is also larger (x1.3 **[V]**).
* While the finger moves the glass **follows the finger** (glyph centre moves 77 -> 101 px in x, 45 -> 60 in y
  across ~0.75 s) and **stretches along the motion**: t 36.9 and t 37.75 are ellipses **65 x 44 px**
  (x1.62 wide, x1.08 tall); in between (t 36.5, t 37.15) it is a near-circle **53 x 54**. Area is nearly
  conserved (65*44 = 2860, 53*54 = 2862): **area-preserving stretch/squash** **[M]**. Oscillation period
  ~0.75 s (wide at 36.9, 37.75, 38.55; round at 36.5, 37.15, 38.0) - this is the finger path, the glass
  wobble itself is not separable, but there is **no visible overshoot ring-down after release** in this clip
  (release at ~38.4, button returns to 40 px within ~1 frame set, t 38.46 glyph at 74,45 **[V]**).
* Release: scale returns x1.35 -> x1.0 in **~100-150 ms** [V], fill returns to 249 and shadow returns.
* Before the hold (t 35.9 to 36.2) the button content fades out while the history list is open (list covers it).

### 2.2 Address pill long-press (t 5.9 to 7.1)

* Pill rest ~345 x ~38 px (**[V]**), fill 253. On touch-down it whitens to 255 and **grows slowly while held**:
  ~350 (5.95), ~360 (6.3), ~365 (6.6), **370 x 42 at menu open (7.6)** => x1.07 wide, x1.10 tall over ~0.8 s,
  with a drop shadow appearing (bottom edge shadow ~ -13 % on dimmed page). Growth keeps going while held;
  no discrete step. Easing looks like a slow ease-out/linear creep **[V]**.

### 2.3 Button groups: no per-button hover scale seen

The three right buttons (share, +, tabs) sit in one capsule. A press greys the glyph (tabs glyph fades to
~25 % opacity when the tab overview is disabled/pressed, t 18.3 and 102.4) rather than scaling a chip.
Alpha fade of glyph ~150 ms **[V]**. No clean tap-down frame sequence of those buttons exists in this clip.

### 2.4 Sidebar row press (t 59.0 to 59.9)

Selected/pressed row "2 Tabs": neutral (231,231,231) rounded lifted chip with 18 px soft shadow, same y
position, not scaled noticeably (**[V]**, width 275 -> 275).

### 2.5 Tab drag (t 2.1 to 4.4)

* The dragged tab becomes a **separate glass pill that leaves the tab bar**: size ~480 x 32 px (tab was
  468 x 40; **height shrinks ~20 %**), white, soft shadow, **translucent** (page text "Watch/Fork" readable
  through it at ~25 % contrast, t 2.65 **[V]**). A green "+" badge appears at its top-right (~18 px) when
  it is over the page (copy/new-window drop), and shrinks to ~8 px (t 3.1) when back over the tab bar.
* **The surface behind does NOT move with the glass.** The tab bar track stays still; the dragged tab's slot
  shows a **ghost placeholder** (faint tab label, t 3.1) and the neighbouring tab slides sideways (t 3.2 to
  4.3) to make room. Only the lifted pill follows the finger, **with a ~1-2 frame lag**, not rigidly 1:1 **[V]**.
* Pill is dragged across ~600 px in ~1.1 s with no visible stretch (shape stays a pill, slight vertical
  squash only).

### 2.6 Stretch/spring summary for the implementation (**[G]** where marked)

| Quantity | Value |
|---|---|
| Held scale for a round toolbar button | x1.35 (measured) |
| Held scale for long pills (address, tab) | x1.07 (w) / x1.10 (h) (measured) |
| Stretch while moving | up to x1.6 along motion, x1.08 across, **area constant** |
| Press-in time to full scale | ~120-180 ms [V, not frame accurate: first held frame is 36.23] |
| Release time | ~100-150 ms [V] |
| Overshoot | none seen on release; sheets and menus also show **no overshoot** (section 3) **[M/V]** |

## 3. Popups, menus, sheets

### 3.1 Menus (UIMenu style)

* **Long-press menu on the address pill** (t 6.85 to 7.10; 48 fps frames, `07-menu-open-48fps.png`):
  anchored **top-centre under the pill, 19 px gap** (pill bottom y 88, menu top y 107), final size **209 x 311 px**
  (x 376-585), corner radius ~26 px. Growth: tiny faint rounded rect at t 6.891; width/height ratio of final:
  t 6.933 w0.83 h0.64, t 6.954 w0.90 h0.75, t 6.975 w0.93 h0.85, t 6.995 w0.98 h0.96, **t 7.016 = 1.0**
  **[V]**. => total **~125 ms** (6.89 -> 7.02), **ease-out, no overshoot**, **scales anisotropically
  (height lags width), top edge fixed (transform-origin top centre)**. Content inside is blurred and sharpens
  within the same window; opacity 0 -> ~1 over the first ~60 ms.
* **Tab context menu** (t 12.40 to 12.66): anchored under the tab's right end, **right-aligned to the tab pill**
  (menu right edge x 942 = pill right edge), top y 127, final **212 x 301 px** (x 733-942 **[V]**). Same envelope
  (small faint at 12.408, full by ~12.62: ~200 ms).
* **"+" button pull-down menu** (t 19.0 to 19.5): right-aligned to the screen padding, top **y 30 (it covers the
  button group)**, size 207 x 265. The first row ("Neuer Tab") is pre-highlighted (14 % row tint).
  No page dim.
* **Page menu** (the "=" button inside the address pill, t 76): top-left under the "=" glyph at x 288, y 72, size
  210 x 462, dark 1 px hairline, no dim, no lifted pill. Rows are 34-48 px, section dividers 1 px (~ -6 % black).
  Submenus open **to the right**, offset ~10 px lower than their parent row, ~120 ms, same fade/scale.
* Menu rows: 24 px glyph, 17 px label, red destructive rows (#FF3B30-like, (255,59,48) **[V]**).
* Dismiss of a long-press menu: reverse of open, ~100 ms; dim fades back in ~150 ms (t 11.0 for the first menu).

### 3.2 The morph (the actual "liquid glass" moment)

* **Back-button history list** (t 33.17 to 33.45 open, t 35.09 to 35.22 close; `09/10-*.png`): the list is born
  **as a small lens at the back button's position (centre ~ (77,48))**, grows into a **teardrop / blob 45 x 70 ->
  60 x 90 -> 70 x 100 -> 100 x 120 px** (steps at 33.20, 33.24, 33.26, 33.28), **magnifying and strongly blurring
  the page text inside while growing** (content horizontally stretched, motion-blur-like), and ends as the
  final list **200 x 258 px** (x 52-253, y 27-285, radius ~28) at ~33.45. Open ~**280 ms**. Close is the reverse
  but faster, **~130 ms**: panel fades (alpha ~0.5 at 35.112), content blurs, panel shrinks into a droplet at
  the button (t 35.216), then the button re-appears (button content fade-in 36.2).
* So menus **do** have a refractive lens look - but only mid-transition; at rest the panel is the frosted
  material of section 1.
* The menu "drips" from the source (small blob then expansion); no separate bridge/neck was seen.

### 3.3 Sheets

* **Form sheet** (t 72.15 to 72.45 open, t 73.78 to 74.20 close, `Erweiterungen verwalten`): centred, **510 x 546 px**
  (x 228-738, y 111-657), radius ~34 px, opaque (239,238,245), slides up from the bottom edge. Dim 0.231
  reached within **<=90 ms** (at 72.15 none, at 72.19 full). Slide-up ~250-300 ms ease-out, no overshoot;
  slide-down ~420 ms ease-in (dim fades out with it). A blue check button top-right, close/confirm.
* **Customise sheet** (dark, t 96.65 to 97.10): top edge y by frame (full px): 495, 270, 189, 144, 108, 99, 93, 90, 81
  at 50 ms steps => monotonic ease-out, **~450 ms** to settle, no overshoot. Before it, the page menu does a
  **150 ms blur-dissolve** (96.40 to 96.50: menu goes grey, blurred, shrinks, disappears).

### 3.4 Sidebar (docked, t 50.43 to 51.1)

Slides in from the left edge in **~300 ms ease-out** (page content pushed right in sync, not overlaid); final
width **285 px**. Top row gets two separate circle buttons (new tab group, sidebar), each ~40 px, gap ~10 px.

## 4. What merges / connects

Observed in the recording:

| Case | Connected? |
|---|---|
| Sidebar button, back/forward capsule, address pill, share/+/tabs capsule | **Separate** (never visually merge; gaps 12-40 px) |
| Back + forward | **One shared capsule** (static group, 80 x 40) once forward is available; before, only a single circle (t 35.4); **grouped, not a merge animation** |
| Share + "+" + tabs | **One shared capsule** (~120 x 40), fixed group |
| Two sidebar circle buttons (t 51+) | **Separate circles**, 10 px gap, never merge |
| Control Center tiles (t 89-91, system UI) | **Separate** rounded tiles |
| Menu and its source button | **Morph (one lens becomes the panel)**, no neck, never a standing connection |
| Address pill vs. its menu while open | **Not connected** (19 px gap, pill sits above the dim) |
| Dragged tab pill vs. tab bar | **Not merged**; ghost placeholder remains |

Conclusion: **no metaball merging between neighbouring buttons exists in this footage.** The only
"connect" is the source -> popup morph (transient) and static capsule groups. A dragged back button reached
x=101 while the sidebar button sat at x 28 (gap > 30 px), so a close-approach merge was **not tested** by the
clip **[G: assume none]**.

## 5. Lists, X affordances, edit-mode sheets

* **Back-button history** (t 33.5): 5 rows (title 15 px dark + URL 12 px grey 2-line), row height ~49 px, no X, no
  separators (whitespace only), panel 200 px wide.
* **Close-X on tabs:** the active tab has a **black filled circle with a white x** (14 px) at the left end of the pill
  (t 13.5 at x 466, tab bar y 92); inactive tabs show a favicon tile instead (grey 'G' tile). Same black-circle
  x on the active row in the sidebar tab list (t 1:00 to 1:08).
* **Edit mode sheet "Menue anpassen"** (t 97.1, dark, **iPad "edit home screen"-style rows**): left **red minus
  circle (20 px, (255,59,48)-ish)** and **green plus circle (20 px)** per row, glyph, label, and **drag-handle
  (=) at the right** in the "Favoriten" group; sections "Favoriten", "Tab-Aktionen", "Datenschutz & Sicherheit"
  as grouped cards (38,37,40) with 1 px dividers; **close x glass circle top-right (~28 px)**; the sheet
  scrolls. Rows do not jiggle (that effect is only for the home screen, not seen here).
* **Control Center in dark** (t 89-91): tiles are **light-tinted glass** (white tiles (245) when active, dark tiles
  (40,42,50) when inactive) with the dark page blurred behind; the slider tiles show a **white fill (light)
  on a dark glass track**. A system element, included only for the dark/light glass contrast.

## 6. Ten findings that matter most

1. Rest-state glass is a **frosted sheet: ~70 % white (light) or ~5 % white (dark) over a strongly blurred backdrop**; nearly opaque; hairline 1 px edge, soft shadow, no bright specular rim.
2. **Context menus dim the page 23.1 % black, no blur, and lift the source element above the dim**; button pull-down menus do not dim.
3. **Menu open ~125 ms** (long-press) / **~280 ms** (back-button list); ease-out, **no overshoot**; anisotropic scale, top-fixed; content blurred then sharp.
4. **Real refraction/magnification appears during the morph from the source button** (teardrop lens, magnified blurry content, 45x70 -> 200x258 px) and in reverse on dismiss (~130 ms).
5. **Pressed round button: x1.35, fill goes to pure white, shadow disappears**, 1 px grey rim; on a white backdrop its fill is brighter (249 -> 255).
6. **Dragging a held glass shape stretches it along the motion up to x1.6, squashes across ~x1.08, area preserved; the glass follows the finger.**
7. **The surface behind does not move with the glass** (tab bar stays; ghost placeholder remains; neighbours slide to make room). Only the lifted pill moves.
8. **No neighbour merging** of buttons; groups are static shared capsules (back/forward, share/+/tabs); only popup<->source morph connects.
9. Sheets: opaque light/dark form sheets (not glass), 510 x 546 px centred, slide up ~250-300 ms (customise sheet ~450 ms) without overshoot, dim 0.231 in <=90 ms.
10. Edit mode (customise menu) uses red minus / green plus circles + drag handles inside grouped dark cards; close-x in a glass circle top-right; tab close-X is a black circle with white x on the active tab.

## 7. Suggested Axion parameter mapping (not implemented)

* Light glass fill alpha 0.70 white (regular) over 28-30 px blur; dark 0.05 white. Hairline 1 px at -12 % (light) / -2 levels (dark). Shadow: blur 28-30 px, y +6, alpha 0.10.
* Context-menu dim: black alpha 0.231, ease-out ~190 ms; lift the source.
* Press: scale x1.35 (round) / x1.07-1.10 (pill), fill -> white, drop shadow off, 120-180 ms spring (critically damped, no overshoot).
* Drag stretch: along-motion factor up to 1.6, across 1.08 (volume-preserving).
* Menu open spring: ~125 ms, no overshoot, origin top-centre/top-right of source; morph via lens + blur when the source is a button (~280 ms).

## 8. Reproduction notes

Scratch scripts live outside the repo (`tools/seg.sh`, `fr.py`): frame contact sheets via ffmpeg `crop/scale/drawtext`,
pixel sampling via raw rgb24. Reproduce by sampling the coordinates quoted in the tables at the quoted times.
