# Reference: tab overview in Safari on iPadOS 26

Source: the user's screen recording `ScreenRecording_11-24-2026 15-46-04_1.mov` (50.6 s,
960x720, 44 fps; Safari in a windowed iPad session with the sidebar open). Extends
`docs/reference/safari-ipados26.md` ("Tab overview"). Frames were extracted with ffmpeg and
looked at; measurements are by eye on 960x720 frames (+-2 px) and single-pixel colour samples.
**Guess** marks anything not directly observed. Pixel numbers are recording pixels; the
logical iPad size is unknown (**guess**: 1024x768 logical, i.e. multiply by ~1.07).

Key frames are in `docs/design/overview-ref/` (file names carry the video timestamp):

| File | What |
|---|---|
| `open-morph-t3.07-every-frame.png` | page -> overview, every frame (22.7 ms apart), t=3.07-3.57 s |
| `exit-morph-t42.1-every-frame.png` | overview -> page, every frame, t=42.1-42.7 s (morph in the last 5 tiles) |
| `grid-3tabs-t4.50.png` | steady 3-card grid with the full chrome |
| `drag-reorder-t20.0-8fps.png` | dragging a card, 8 fps, t=20.0-23.2 s |
| `close-reflow-t39.8-8fps.png` | closing the middle card, 8 fps, t=39.8-42.8 s |
| `search-git-t15.50.png` | search field + keyboard, filtered to one card |
| `menu-t27.00.png` | the "..." menu |
| `private-locked-t36.00.png`, `private-empty-t47.50.png` | private mode locked / empty |
| `two-tab-grid-t41.50.png`, `single-card-t48.50.png` | 2-tab and 1-tab grids |

## 1. Entering and leaving

- Entered by the tab-overview button (rightmost icon of the toolbar, at t=3.0 s). No visible
  intermediate state: the first changed frame is t=3.11 s.
- **Open morph (t=3.07-3.30 s, ~220-300 ms total):**
  1. t=3.07: the whole page window (toolbar + page) is already a rounded card with a drop
     shadow, scaled to ~0.8 and offset up-left (frame 1 of the strip). The page is still drawn
     live; the toolbar is inside the card and fades with the page content.
  2. Frames 2-5 (t=3.09-3.16): the card slides right/down to the active tab's slot, shrinking
     from ~0.8 to slot size (~0.3). The motion is front-loaded (largest step between frames 1-3,
     then it eases) = a critically-damped/slightly under-damped spring, response ~0.2 s
     (**guess** from the step sizes: ~125, 100, 55, 30, 15 px per frame).
  3. Simultaneously the **other cards fade in** (blurred first, frame 3-5, sharp by frame 6),
     the grid sits already in its final place (no slide-in of the other cards), the header
     (segmented control, "...", +/search/check) fades in from frame 3 and is solid at frame 6.
  4. The backdrop goes from page to the pale pink wallpaper blur within ~4 frames.
  5. The active card is the topmost one while morphing, with an X badge that appears with it.
  Nothing overshoots on open; settled by t=3.30 s (frame ~10), the strip stays static after.
- **Close/exit morph (t=42.36-42.50 s, only ~120-150 ms, the strip shows it in 4-5 frames):**
  the tapped card grows to full window size (frame 3 of the exit is already larger than the
  viewport; the **other card slides off to the left** while it grows and fades), the header
  fades out, the page below is blurred then sharp. Faster than the open (no settle phase).
  (The sidebar is *not* part of the morph; it stays put. In the recording the sidebar is
  blurred for a few frames while the page card passes over it.)
- The segmented control's second segment shows the **tab group's name** ("3 Tabs", "2 Tabs";
  "Startseite" when the group is the single start page tab). So the label is the current tab
  group, not always "N Tabs". The sidebar row follows ("3 Tabs" -> "2 Tabs" -> "Startseite").

## 2. Layout (steady state, `grid-3tabs-t4.50.png`)

All numbers at 960x720; content area = right of the sidebar (x 285-960, 675 wide).

- **Backdrop:** the sidebar and the content share one very pale warm-pink wallpaper blur,
  no dark dim (our overview dims/blurs the window): sampled `#D7C4C9` mid, `#E1C8CB` at top
  left, `#D4C3CA` bottom right, so a faint vertical/diagonal gradient from the wallpaper. The
  sidebar is the same colour, only separated by its own selected row (grey pill).
- **Header row** (y 28-68, centre 48): left to right
  - sidebar-area circles at x 187-226 and 237-276 (glass circles, 39 px, white ~85 % with
    thin grey ring; belong to the window toolbar, not the overview);
  - "..." glass circle at x 293-332 (39 px) = the **tab-group/overview menu** (see 5);
  - **segmented capsule [Privat | N Tabs] centred on the whole window (centre x = 480), not on
    the content area (centre x = 622)**: x 397-563 (166 wide), 40 tall; track is pale
    translucent white, selected segment a slightly lighter/pinker pill, 80 wide, labels
    ~17 px, selected label black, unselected grey;
  - right group: one white glass capsule 810-903 x 28-68 holding "+" and magnifier (icon
    centres at 831 and 880, no divider), then the **blue check circle** (39 px, `#0078F7`,
    white check) at 912-951. Right margin of the window is only ~9 px.
- **Cards:** the grid starts at y=82 (14 px below the header's bottom edge at 68), left edge
  299 (14 px from the sidebar edge 285), right edge 945 (15 px from the window edge).
  3 cards: x 299-505, 520-725, 740-945 -> **width ~206, column gap ~15, no row-gap
  observed (only one row; vertical gap estimated at ~20 from the title row, guess)**.
  - thumbnail 206 x 184 -> **aspect (h/w) ~0.89** (ours 0.625). The thumbnail is the page's
    *top part* scaled to the card width (content cropped at the bottom, not squeezed).
  - **corner radius ~14 px** on thumbnails (ours 12), continuous (squircle-like) corners.
  - **no border**; a very soft shadow is only visible on light thumbnails (white Google card
    sits on the pink backdrop, edge defined by a 1 px darker rim from the glass-material, **guess**).
  - **X badge:** 16 px circle, top-right, inset ~8 px from the card's top and right edges;
    grey translucent fill (`#D0D0D4`-like, **guess**), dark-grey x. Visible on all cards.
  - **title row:** centred under the card, ~14 px below the thumbnail bottom (text centre at
    y=280, card bottom 266), 13 px semibold dark text, a 14 px favicon (globe for generic,
    GitHub mark, grid icon for the start page) directly left of the title, the pair is
    centred as one unit. Titles truncate at the card width with an ellipsis (also seen in the
    private tabs: "Orangenblüteneis - The Mentalist (7) - Burning Series:...").
- **Columns by count, not by min width (observed):** with the same 675 px content width the
  card width is 206 for 3 tabs (3 columns), 316 for 2 tabs (2 columns, x 300-616 / 630-946)
  and 448 for 1 tab (centred, x 396-844, height ~214 = aspect 0.96 for a different page).
  So **few tabs -> fewer, bigger cards that fill the width**; the card aspect follows the
  window aspect (~0.9-0.96), i.e. the thumbnail is a live scaled-down window, not a fixed ratio.
  (Max columns beyond 3 and the cap are unknown: **guess** 4-5 columns when more tabs.)
- Cards sit at the **top** of the content area (no vertical centring). The grid is scrollable
  (not exercised in the recording, **guess** standard vertical scroll; the title row and the
  header stay).

## 3. Interactions

### Reorder by drag (`drag-reorder-t20.0-8fps.png`)
- Press-drag directly on a card (no long-press visible; t=20.4 s the card follows the finger
  within one frame). The **lifted card turns semi-transparent** (~60-70 % opacity, the card
  below shows through), scale ~1.0-1.05 (**guess**: slight), a soft large shadow; its X badge
  stays with it. The origin slot is **empty immediately** (the neighbours do not wait for
  the drop).
- While the held card passes over a neighbour, that neighbour **slides one slot** (smooth,
  ~0.2 s ease/spring) to make room - classic insertion reorder, reflow is live (tiles 5-9).
- The held card can be dragged out of the grid (over the left/sidebar edge at t=21.4-22 s)
  and returns; it is clipped by the content edge, not by the window.
- Drop: the card settles into the slot with opacity back to 1 (tile 13-16 show the held
  card at the right slot while a ghost of Startseite fades into place).

### Closing a card (`close-reflow-t39.8-8fps.png`)
- Tap the X (t=41.1 s). The closed card **fades to ~40 % grey and shrinks/fades out in place
  (~150 ms)**; there is no swipe; the title stays until gone.
- The remaining cards then **grow and slide to their new column positions at once** (3 cols
  -> 2 cols, 206 -> 316 wide), ~250-350 ms, a width+position animation (cards keep their
  content cropping, the thumbnail simply scales). The segmented control's label updates
  "3 Tabs" -> "2 Tabs" immediately (pill resizes).

### Selecting / tap
- Tap on a card = exit morph (1). No hover/press state is visible (touch).

### Search (`search-git-t15.50.png`)
- Tapping the magnifier (t≈12 s): the segmented control + "+"/magnifier/check are replaced by
  **one search capsule at the top right** (x 355-470 of 640-scale = ~530-705 at 960, ~175 wide;
  placeholder "Tabs durchsuchen", magnifier left, mic right) while the rest of the header
  fades; the **cards blur and dim heavily** (gaussian ~12 px + ~20 % dark) behind the keyboard.
  Typing "git" filters to the matching card only, which is **sharp again, centred and bigger**
  (448 px class), the others disappear. The blue check disappears while searching (the
  capsule has an x clear button at the right). Closing the search (clear button / Escape) fades
  the cards back in.

### "..." menu (`menu-t27.00.png`)
- Glass popover dropping from the "..." circle (white ~90 % material, radius ~18 px):
  Tabgruppen verwalten, Tabs auswählen (= **selection/edit mode**, not opened in the recording),
  --- Tabs anordnen nach ›, "2 Links kopieren", "Lesezeichen für 2 Tabs hinzufügen". Icons at
  the left of each row, divider between groups. The "..." circle goes dim while open.

### Private (`private-locked-*`, `private-empty-*`)
- Tapping "Privat" in the segmented control: cards slide out to the left while the (private)
  set slides in from the right (horizontal page-style transition, t=33-34 s), pill moves with a
  spring. The backdrop becomes **greyer/darker** (cool grey-pink, ~`#C9BFC4`) in private.
  Locked: lock icon, text, blue "Entsperren" capsule (already in the older doc).
  Unlocked and empty: grey hand icon, **"Privates Surfen"** title and a 3-line grey
  explanation text. With tabs: the same grid, cards wider (2 tabs = 316 px, aspect 0.9).
- The sidebar row "Privat" highlights while private is active.

## 4. Glass elements and colours

| Element | Look |
|---|---|
| header circles, +/search capsule | white glass, ~85 % white, faint 1 px grey ring, subtle drop shadow; icons black |
| segmented capsule | same white glass; selected pill is a *darker/pinker* inner pill (`~#E9D5D8`) on the pale capsule |
| check | solid `#0078F7`, white check, no visible glass edge |
| X badges | small grey translucent circle |
| menu | white glass, radius ~18, soft shadow |
| keyboard (search) | system keyboard, not ours |

## 5. Unusual things

- The "..." circle is a menu for the whole group: manage groups, **select tabs** (checkbox
  edit mode), sort by (Title / Website, **guess** from the ›), copy links, bookmark all.
- The overview is a *full-window* layer including behind the sidebar? No: the sidebar stays
  visible and unblurred, only the content area transforms.
- There is no "new tab" card; "+" in the header creates it (new tab then opens, **guess**).
- Page thumbnails of loading tabs (Burning Series) are live: spinner visible in the card.

## 6. Comparison with Axion (`crates/axion-app/src/overview.rs`, read-only)

Ordered by visual impact.

1. **Card aspect and sizing.** Ours: `THUMB_ASPECT = 0.625` (233/373 from the design board),
   min width 300, max 420, max 4 columns, so a 3-tab window shows tall-narrow cards at half
   the size. Safari: aspect ~0.9 (follows the page area), width = content/columns with
   **columns chosen by tab count first** (1 -> 1 big card, 2 -> 2 cards, 3 -> 3, more tabs
   -> more columns), cards fill the width. Fix: `thumb_aspect = page_area.aspect().clamp(..)`
   (new `overview.card_aspect` config, 0 = follow window) and a column rule
   `cols = min(count, max_cols_by_min_width)`.
2. **Gaps and margins.** Ours: column gap 40, row gap 36, side margin >= 48. Safari: gap ~15,
   side margin ~14 (same as gap). Make `overview.gap` ~16 and `overview.margin` ~14-16.
3. **Backdrop.** Ours: dimmed + blurred window. Safari: the pale pink-grey *wallpaper blur*
   (light, `#D7C4C9`-like), sidebar included, no dark dim, in private a greyer variant. Check
   `appearance` tokens; in Axion this means a lighter, adaptive scrim (`overview.backdrop`).
4. **Open/close morph timing and path.** We have a single zoom spring (0.32 s, damping 0.86)
   and fade (0.22 s) for both directions. Safari: open ~220-300 ms, front-loaded, no overshoot,
   other cards fade in sharp *in place*; close ~120-150 ms, the other cards slide out
   sideways. Use separate open/close springs (config), close faster, and slide the non-chosen
   cards away on close. (Existing note "overshooting a hair" on close was not visible here.)
5. **Header geometry.** Safari: the segmented control is centred on the *window*; we centre
   it on the content (ok when no sidebar). Right group is a **single capsule containing +
   and search**, followed by the blue check; ours are three separate circles
   (`SIDE_GROUP_WIDTH = 3*44 + 2*18`). Safari circles are 39 px with ~9 px gaps (ours 44 px,
   gap 18). "..." circle menu (select tabs, sort, copy links, bookmark all) is missing from
   our header (only a left spacer, **verify** in `rebuild`).
6. **Drag-reorder is missing** in the overview (`overview.rs` has no drag state). Needed:
   press-drag on a card, lifted card ~65 % opacity + shadow, live insertion reflow with the
   `slide` spring, drop animation. Spring/stretch from `axion-physics`.
7. **Close reflow.** We already ghost-shrink the closed card (`Dying`, `Kind::Card`) and slide
   neighbours (`slide_spring`); missing: **column count/width change** animation when the tab
   count crosses a column threshold (cards grow/shrink with the slide, not just translate)
   and the live segment label update ("2 Tabs", group name).
8. **Search mode.** Safari swaps the header for a single right-aligned capsule, heavily
   blurs+dims the cards, and the filtered result card is enlarged and centred; ours toggles
   visibility only and keeps the grid layout. Add the blur/dim on the cards, hide the check,
   re-layout the single result with the 1-column rule from (1).
9. **Segment label = group name.** Second segment shows the group name / "N Tabs"; ours uses
   `tr_n("N Tabs")` only (**check** group header handling).
10. **Card detail.** Radius 14 (ours 12), X badge 16 px at 8 px inset (check ours), title
    13 px semibold with favicon centred as one unit, 14 px below the card (ours `LABEL_GAP`
    12, `LABEL_HEIGHT` 32).
11. **Private view.** Greyer backdrop, empty state icon + "Privates Surfen" explanation text
    (we have the locked view only), horizontal slide when switching Privat/Normal.
12. **Selection mode** ("Tabs auswählen") and sort menu: not in Axion; design needed (not
    observed in the recording, only the menu entries).
