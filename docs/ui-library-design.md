# Axion UI library and glass engine v2: design

Status: **proposal, no code**. Author: design pass requested by the user. Nothing here is built yet.
(plan.md and docs/design/ are not in this worktree; the audit below is from the code at `db6cdb3`.)

Five goals, in the user's words, turned into requirements:

1. **Glass connects only when told to.** Two ordinary buttons side by side never merge, not even
   tightly spaced. Merging is an explicit, opt-in *group*; distance is only the fillet inside a group.
2. **One declarative control library**, defined once per control and instantiated by one call, like
   `library:AddSwitch({...})` in Luau. State and callbacks go through the retained tree in `axion-ui`.
3. **Glass and the surface behind it move as one.** Glass never drags alone over a static plate.
4. **All icons are Phosphor** (MIT), embedded, weights regular/bold/fill.
5. **Over-screen windows** (popovers, menus, sheets, alerts, edit-home-screen mode) are *declared* and
   configured through the config, not hand-placed in each file.

---------------------------------------------------------------------------------------------------

## 1. Audit of the current code

### 1.1 How glass is merged today (why it merges too much)

* `axion-glass/src/glass.wgsl`: **every** shape of one pass is folded with `smin(d, sdf, k)`
  (`merge_k = glass.merge_distance`, default 20 px). Anything within ~k px of anything else in the
  same pass becomes one blob. The pass key is only `(level, fade, tint, dark, isolated)`
  (`axion-ui/src/lib.rs` `GlassGroup`, `flush`).
* The patches that exist to *stop* merging, i.e. merging is the default and each exception is a
  workaround:
  * `Widget::isolated` (6 call sites: network_popover x3, start_page x2, ...): own pass with
    `merge_smoothness = 0`.
  * heuristic in `paint_node` (lib.rs ~2249): glass with `action`, `depth >= 1`, `Thin` and no
    `glass_merge` is silently treated as isolated. So whether two buttons merge depends on their
    nesting depth and level, not on what the designer meant.
  * `Background::TintedGlass` forces `merge_smoothness = 0` in `flush` (primary buttons).
  * `SheetMorph`/`Popover` need a *bridge* node (`Widget::as_join`, `join_only`, `glass_merge`,
    `shape.merge`, `wide_from/wide_k` in the shader) to get a wider fillet than everything else.
* The places that *want* a merge are few: popover/menu <-> anchor glass (`popover.rs`, `morph.rs`
  proxy, `dropdown.rs`, `menu.rs` submenus), the segmented lens / switch knob lens against its
  track (`knob.rs`, `Widget::segmented`), the dragged tab lens near the bar (`tabdrag.rs`), and the
  find bar (`Popover::detached`). Everything else that merges today merges by accident.
* Config surface today: `glass.merge_distance`, `glass.popover_bridge_fillet`, `glass.squash`,
  `glass.drag_stretch_max`, `motion.liquid_*`. Flat mode zeroes them through accessors
  (`Glass::merge_distance()` etc.), which must stay the only read path.

### 1.2 How widgets are built today

* `axion-ui`: one 4.9 kLOC `lib.rs` (`Ui`: taffy tree of `Widget`, input, hit-test, paint, press/knob
  physics all in one `impl`), `widget.rs` (`Widget` = 40 public fields + ~35 `with_*` builder
  methods), `knob.rs`, `editor.rs`, `cover.rs`, `theme.rs`.
* `WidgetKind`: `Container, Label, Icon, TextField, Progress, Toggle, Slider{line}, Segmented, Image`.
  There is **no** Button kind: a button is `Widget::container()` + `.with_action(ActionId)` + a child
  `Widget::icon(...)` / label.
* Interaction is id based: `ActionId(u32)` (registry `app/action_ids.rs`), `Ui::handle(UiInput)` returns
  `Vec<UiEvent>`; the app matches ids in large `match` blocks (chrome.rs, settings.rs, ...).
  `Clicked`, `ValueChanged`, `Submitted`, `FocusChanged`, `Copy`, `PasteRequested`.
* Interaction state is *implicit*: `Ui.hover`, `Ui.pressed`, `Ui.dragging`, `press_scale: HashMap<NodeId, Press>`
  (swell + pull + stretch springs), `knobs: HashMap<NodeId, Knob>`, `retired_knobs` (a workaround that
  re-adopts a moving knob after the settings page is *rebuilt from scratch on every change*).
* Press visuals: a pressed glass button becomes its own lens (`Press { lens, held, scale, offset,
  distance }`) or, with `Widget::press_whole`, the whole container swells (nav capsule, address field,
  player controls, PiP). Content follows through `PressXf` / `transform_since` (a post-hoc
  transform of everything painted since a `Mark`).
* Counts (grep, `crates/`): `ui.add(` 844, `Widget::container()` 637, `Widget::icon(` 173,
  `add_label(` 256, `add_text_field(` 25, `Widget::toggle(` 11, `slider/line_slider(` 16, `segmented(` 10,
  `Widget::image(` 26, `Background::Glass` 168, `TintedGlass` 57, `Fill` 164, `Soft` 5,
  `with_tooltip` 21, `visual_frame` 49, `with_clip` 25, `pressed_whole` 11, `with_glass_density` 14.
  Roughly 60 files; the user's "~100 call sites" corresponds to ~100-150 *control* constructions once
  the 844 raw `add` calls are grouped into buttons/rows/fields (see section 11).

### 1.3 Popovers, menus, sheets

* `popover.rs` (`Popover`: glass node + bridge node + `Drip`), `drip.rs` (per-edge springs, classes
  Small/Sheet, flat/reduce-motion fade), `morph.rs` (`SheetMorph`: sheet in its own plane, drawn by a
  *proxy in the origin's plane* below `HANDOFF` growth so the smooth-min merges it), `menu.rs` (1.1 kLOC,
  `MenuItem`, `Placement`, `target_frame`, submenus), `dropdown.rs`, plus ~15 bespoke popovers
  (`shields_popover`, `downloads_popover`, `translate_popover`, `reader_popover`, `circuit_popover`,
  `network_popover`, `extensions_popover`, `playlist_popover`, `permission_prompt`, ...) and sheets
  (`list_sheet` 2.1 kLOC, `group_sheet`, `settings` 148 adds, `passwords`, `print_dialog`,
  `update_alert`, `onboarding`).
* Anchoring is by hand per file: each computes `target` frames, calls `popover.open(ui, config, anchor,
  target)`, tracks `set_covered_nodes`, `raise`, `contains` for outside-click.
* Over-screen behaviour is hard-coded: `SHEET_RADIUS/MARGIN/BACKDROP_DIM` consts in popover.rs,
  `ORIGIN_MAX`, `HANDOFF`.

### 1.4 Backing surfaces and drag

* Today a "plate" behind glass is a sibling or parent `Background::Fill/Soft` (menus use `Soft` as a
  plate on their glass; sheets under popups turn to solid cards via `Covers`; flat mode paints a card
  where glass would be). Glass drag/press is applied by `PressXf` to the *subtree of the pressed
  node*, so a plate that is a *sibling* (or an ancestor's fill) does **not** move: the glass pulls
  toward the pointer over a static plate. `tests/glass_backing.rs` checks "no halo outside the glass"
  but not "plate moves with glass".

### 1.5 Icons

* `axion-compositor/src/icons.rs`: `icons!{ Name => "svg path d" }` macro, **86 Lucide** stroke paths in
  a 24x24 box, rasterised on demand with kurbo + tiny-skia into glyphon's atlas. Weight = stroke width
  (`IconWeight::{Regular 1.75, Bold 2.2, Heavy 2.6}` x `appearance.icon_stroke_light/dark` multiplier,
  cache key includes the multiplier). Custom drawings: `Bold(fixed)` for window close/minimize,
  `Solid` for zoom/restore arrows. Licence note in `THIRD_PARTY_LICENSES`.
* `app/svg_icons.rs`, `tile_icons.rs`, `engine_icons.rs` are **not UI icons**: they fetch/rewrite *site
  favicons* (dark-scheme SVG rewrite, tile icon cache with `.miss` files, search-engine icons).
  They stay untouched by the Phosphor switch; only `axion-compositor::Icon` is replaced.

---------------------------------------------------------------------------------------------------

## 2. Principles

1. **Default is separate.** A glass shape is a drop of its own. Connection needs a declared
   `MergeGroup`; the engine never infers it from distance or depth.
2. **One definition per control**, a `Spec` struct + `State` + a state machine; an app file never builds
   a button from `container + action + icon` again.
3. **Surface = transform node.** Glass and everything that backs it share one transform; there is no
   API to put a plate next to glass.
4. **Config over constants** for anything a user could see (placement, dim, motion class, fillets).
   Flat mode / Reduce Motion remain accessor-based (`Glass::*()`), never read raw.
5. **Incremental.** The old `Widget` API keeps compiling during migration (it becomes the lowering target
   of the library); the legacy merge heuristics run behind `glass.merge = "legacy"` until the last site
   is migrated, then are deleted.
6. Pure glass rule (CLAUDE.md) is encoded in the types: `Button` has no fill field; tint is a
   `GlassTint` parameter.

---------------------------------------------------------------------------------------------------

## 3. Crate and module layout

New crates are avoided where the dependency direction allows; `axion-ui` is split from one file into
modules, plus one new leaf crate for icons.

```
crates/
  axion-icons/            NEW leaf crate (no wgpu): Phosphor data + enum + path access
    build/                (no build.rs: generated source is checked in, see 9.3)
    svg/{regular,bold,fill}/*.svg   vendored subset, MIT licence file
    src/{lib.rs, generated.rs, weight.rs, replace.rs}
  axion-compositor/       icons.rs shrinks to the rasteriser (fill, no stroke); re-exports axion_icons::Icon
  axion-glass/            shape.rs/params.rs/renderer.rs/glass.wgsl: groups instead of merge/wide/isolated
  axion-ui/
    src/
      lib.rs              re-exports only
      tree.rs             Ui, NodeId plumbing, layout, hit-test           (from lib.rs)
      paint.rs            paint_node, flush, stacks                       (from lib.rs)
      input.rs            handle(), pointer capture, focus                (from lib.rs)
      interaction.rs      NEW: InteractionState machine + Press/Drag drivers (from Press, press_anchor)
      surface.rs          NEW: Surface transform node (section 7)
      merge.rs            NEW: MergeGroup registry (section 6)
      callback.rs         NEW: Callback, Bind<T>, Ctx, Outbox (section 4)
      overlay.rs          NEW: OverlaySpec, Presenter, Anchor (section 8)
      widget.rs           legacy Widget stays; library lowers to it
      lib/                NEW: the control library, one file per control
        mod.rs            Spec trait, Build scope, add_* methods
        button.rs bar.rs segmented.rs switch.rs slider.rs field.rs search.rs
        row.rs list.rs menu.rs popover.rs sheet.rs alert.rs toast.rs tooltip.rs
        picker.rs stepper.rs checkbox.rs ...
      knob.rs editor.rs cover.rs theme.rs   (unchanged, knob.rs used by switch/slider)
  axion-app/
    src/ui_kit/           NEW thin app layer: app-specific compounds built from the library
                          (tab item, address field, nav capsule, media controls)
    popover.rs drip.rs morph.rs  -> become implementation details of axion-ui::overlay (section 8)
```

Dependency direction is unchanged (`ui` -> `compositor`, `glass`, `config`; `icons` is a leaf used by
`compositor` and `ui`).

---------------------------------------------------------------------------------------------------

## 4. Core model: Spec, Build, Handle, Callback, Bind

### 4.1 The one-call instantiation

Rust has no named table arguments, so the idiom is a spec struct with `..Default::default()` and a
build scope. Both spellings exist; the second is sugar over the first:

```rust
// 1. direct: the exact Rust equivalent of  library:AddSwitch({Icon=..., Callback=...})
let sw = ui.build(parent).add_switch(SwitchSpec {
    label: Some(tr("Block trackers")),
    icon: Some(Icon::ShieldCheck),
    value: Bind::config(|c| &mut c.shields.block_trackers),
    on_change: cb(|cx, on: bool| cx.post(Msg::TrackersChanged(on))),
    ..Default::default()
});

// 2. builder sugar for the common fields
ui.build(parent).switch().icon(Icon::ShieldCheck).bind(Bind::config(..)).on_change(..).add();
```

```rust
pub trait Spec: Sized {
    type Handle;                       // typed handle returned to the caller
    fn build(self, b: &mut Build<'_>) -> Self::Handle;
}

pub struct Build<'a> {                 // a scope: parent node, theme, config, i18n, merge-group registry
    ui: &'a mut Ui,
    parent: NodeId,
    scope: ScopeId,                    // for stable keys, see reconcile below
}

impl Ui {
    pub fn build(&mut self, parent: NodeId) -> Build<'_>;
}
impl Build<'_> {
    pub fn add<S: Spec>(&mut self, spec: S) -> S::Handle;
    pub fn nested<R>(&mut self, node: NodeId, f: impl FnOnce(&mut Build<'_>) -> R) -> R;
    // generated by a macro, one per spec:
    pub fn add_button(&mut self, s: ButtonSpec) -> ButtonHandle { self.add(s) }
    pub fn add_switch(&mut self, s: SwitchSpec) -> SwitchHandle { self.add(s) }
    // ... add_slider, add_segmented, add_search_bar, add_text_field, add_row, add_menu, ...
}
```

Every handle is `Copy` (`NodeId` + type tag) and offers typed, state-aware operations instead of
`ui.widget_mut(node).unwrap()` poking:

```rust
impl SwitchHandle {
    pub fn node(self) -> NodeId;
    pub fn set(self, ui: &mut Ui, on: bool, animate: bool);
    pub fn get(self, ui: &Ui) -> bool;
    pub fn set_enabled(self, ui: &mut Ui, enabled: bool);
    pub fn state(self, ui: &Ui) -> Interaction;      // Rest/Hover/...
}
```

### 4.2 Callbacks and state

The app is one big struct that owns `Ui`, so closures cannot borrow `&mut App`. Callbacks therefore
receive a narrow context and talk to the app through a typed outbox (the "message" pattern), or mutate
a `State<T>` cell:

```rust
pub struct Ctx<'a> {
    pub ui: &'a mut Ui,
    pub config: &'a Config,
    outbox: &'a mut Outbox,
}
impl Ctx<'_> {
    pub fn post<M: Any>(&mut self, msg: M);          // drained by the app: outbox.drain::<Msg>()
    pub fn close_overlay(&mut self, id: OverlayId);
    pub fn haptic(&mut self);                         // reserved
}

pub struct Callback<A = ()>(Rc<dyn Fn(&mut Ctx<'_>, A)>);
pub fn cb<A>(f: impl Fn(&mut Ctx<'_>, A) + 'static) -> Callback<A>;
impl<A> From<ActionId> for Callback<A> {}             // migration: an ActionId still works (posts Clicked)

pub struct State<T>(Rc<RefCell<T>>);                  // shared mutable cell, change-notifying
pub struct Bind<T>(Rc<dyn BindImpl<T>>);
impl<T: Clone + 'static> Bind<T> {
    pub fn constant(v: T) -> Self;
    pub fn state(s: &State<T>) -> Self;
    pub fn get_set(get: impl Fn(&Config) -> T, set: impl Fn(&mut Config, T)) -> Self;
    pub fn config(path: fn(&mut Config) -> &mut T) -> Self;   // settings page: toggles write the config
}
```

Execution rule: `Ui::handle` records resolved events, finishes its own tree mutation, and then runs the
callbacks (so a callback may rebuild or remove the widget that fired it). `UiEvent::Clicked/ValueChanged`
remain for not-yet-migrated widgets.

### 4.3 Declarative trees and keyed reconcile (phase 3)

Settings pages are rebuilt from scratch per change today (hence `retired_knobs`). Add a second entry
point on top of the same specs:

```rust
pub enum View { Spec(Box<dyn ErasedSpec>), Group(GroupView), Keyed(Key, Box<View>) }
impl Ui { pub fn mount(&mut self, parent: NodeId, view: View) -> Mounted;
          pub fn reconcile(&mut self, m: &mut Mounted, next: View); }  // keyed diff keeps Knob/Press state
```

`reconcile` retires the knob-adoption hack and the "rebuild after every change" flicker. Optional until
the static-build API is in.

---------------------------------------------------------------------------------------------------

## 5. Element catalogue

### 5.1 Common state machine

Every interactive control owns an `Interaction` driven by `interaction.rs` (replaces `Ui.hover/pressed/
dragging/press_scale` bookkeeping; the springs stay):

```rust
pub enum Interaction { Rest, Hover, Pressed, Held, Dragging, Disabled }
pub struct Focus(pub bool);                       // orthogonal: keyboard/text focus ring

// Transitions (pointer p, config slop = glass.drag_slop, hold = motion.tap_hold):
// Rest     --enter--------------------------> Hover
// Hover    --leave--------------------------> Rest
// Hover    --down---------------------------> Pressed        (swell starts; lens for glass buttons)
// Pressed  --held for motion.hold_delay-----> Held           (long-press hooks: on_long_press)
// Pressed|Held --moved > drag_slop, draggable-> Dragging      (on_drag_start)
// Pressed|Held --up inside------------------> Hover          (fire on_click after tap_hold swell)
// Pressed|Held --up outside / cancel--------> Rest           (no callback)
// Dragging --up-----------------------------> Hover|Rest     (on_drag_end; spring back / fling)
// any      --set_enabled(false)-------------> Disabled       (absorbs input; dims; no hover)
```

`Dragging` is meaningful only for controls with `drag: Some(DragSpec)` (switch/slider knob, segmented
thumb, reorderable rows, tab item, sheet grabber). `Held` exists so a glass button can show the lens
instantly on `Pressed` while a long-press menu waits for `Held`.

Visual mapping is declared once per element in a `StyleSet` (not per call site):

```rust
pub struct StateStyle { pub scale: f32, pub glow: f32, pub tint_boost: f32, pub label: Paint, pub opacity: f32 }
pub struct StyleSet { pub rest: StateStyle, pub hover: StateStyle, pub pressed: StateStyle,
                      pub held: StateStyle, pub dragging: StateStyle, pub disabled: StateStyle }
```

Defaults come from `theme`/`axion-config` (`glass.button_opacity`, `motion.snappy`, ...). **No fill field
exists** (pure glass rule); hover is glow/tint, never a plate.

### 5.2 Shared spec pieces

```rust
pub enum Content { Icon(Icon), Label(String), IconLabel(Icon, String), Custom(NodeId) }
pub struct Common {
    pub id: Option<&'static str>,           // stable key (reconcile, tests, merge group lookup)
    pub tooltip: Option<Tooltip>,
    pub enabled: Bind<bool>,
    pub visible: Bind<bool>,
    pub merge: Merge,                        // section 6; default Merge::None
    pub layout: Style,                       // taffy
    pub a11y: Option<String>,
}
pub enum Merge { None, Group(GroupKey) }
pub enum GlassTint { Level, Button, Tinted(Paint), Primary, Destructive }
pub enum Weight { Regular, Bold, Fill }      // icon weight for this control
```

### 5.3 Controls (spec, handle, states used)

All specs are `Default`; `..Default::default()` is the norm.

```rust
// Button: the only clickable glass primitive. Replaces container+action+icon.
pub struct ButtonSpec {
    pub content: Content, pub weight: Weight, pub shape: ButtonShape,     // Circle | Capsule | Rounded(r)
    pub tint: GlassTint, pub size: ControlSize,                            // Compact | Regular | Large
    pub on_click: Callback, pub on_long_press: Option<Callback>, pub on_secondary: Option<Callback>,
    pub press_whole: Option<NodeId /*parent cluster*/>,                    // replaces Widget::press_whole
    pub toggled: Option<Bind<bool>>,                                       // "selected" look (sidebar toggle)
    pub common: Common,
}   // states: Rest Hover Pressed Held Disabled; lens on Pressed

// Button bar: ONE glass capsule holding N buttons (iOS toolbar cluster). Not a merge of N glasses.
pub struct ButtonBarSpec { pub items: Vec<BarItem>, pub separators: bool, pub press_whole: bool,
                           pub axis: Axis, pub common: Common }
pub enum BarItem { Button(ButtonSpec), Gap(f32), Spacer }

// Segmented control (+ icon segments)
pub struct SegmentedSpec { pub segments: Vec<Segment>, pub selected: Bind<usize>,
                           pub on_change: Callback<usize>, pub common: Common }
pub struct Segment { pub content: Content, pub enabled: bool }
//   states: segment Rest/Hover; pill Pressed->Held (lens), Dragging (slide to neighbour)

// Switch (51x31): knob = opaque white at rest, glass lens while Held/Dragging (existing Knob)
pub struct SwitchSpec { pub label: Option<String>, pub icon: Option<Icon>,
                        pub value: Bind<bool>, pub on_change: Callback<bool>, pub common: Common }

// Slider and line slider (media progress/volume)
pub struct SliderSpec { pub value: Bind<f32>, pub range: RangeInclusive<f32>, pub step: Option<f32>,
                        pub style: SliderStyle /* Knob | Line{track_px} */, pub ticks: Option<Vec<f32>>,
                        pub on_change: Callback<f32>, pub on_commit: Option<Callback<f32>>,
                        pub min_icon: Option<Icon>, pub max_icon: Option<Icon>, pub common: Common }

// Text field (single line; secure; numeric)
pub struct TextFieldSpec { pub text: Bind<String>, pub placeholder: String, pub kind: FieldKind,
                           pub on_change: Option<Callback<String>>, pub on_submit: Option<Callback<String>>,
                           pub on_cancel: Option<Callback>, pub leading: Option<Icon>, pub clear_button: bool,
                           pub select_all_on_focus: bool, pub common: Common }
pub enum FieldKind { Plain, Secure, Number{min:f64,max:f64}, Url }

// Search bar: field + magnifier + clear + optional scope Segmented + suggestions dropdown
pub struct SearchBarSpec { pub field: TextFieldSpec, pub suggestions: Option<Bind<Vec<Suggestion>>>,
                           pub scopes: Option<SegmentedSpec>, pub on_pick: Callback<Suggestion>,
                           pub placement: PopoverPlacement /* dropdown */, pub common: Common }

// Rows (settings / lists / menus share one family)
pub struct RowSpec { pub leading: Option<Leading /*Icon|Avatar|Favicon|Checkbox*/>, pub title: String,
                     pub subtitle: Option<String>, pub trailing: Trailing, pub on_click: Option<Callback>,
                     pub destructive: bool, pub separated: bool, pub drag: Option<DragSpec>,
                     pub swipe: Vec<SwipeAction>, pub common: Common }
pub enum Trailing { None, Chevron, Value(String), Switch(SwitchSpec), Slider(SliderSpec),
                    Segmented(SegmentedSpec), Field(TextFieldSpec), Picker(PickerSpec),
                    Check(Bind<bool>), Detail(String), Shortcut(Action), Button(ButtonSpec) }
pub struct SectionSpec { pub header: Option<String>, pub footer: Option<String>, pub rows: Vec<RowSpec>,
                         pub style: SectionStyle /* Inset | Plain | Card */, pub collapsible: Option<Bind<bool>> }
pub struct ListSpec { pub sections: Vec<SectionSpec>, pub scroll: ScrollSpec, pub reorder: Option<Callback<(usize,usize)>> }

// Picker / dropdown (existing dropdown.rs): button that opens a Menu of choices, filterable
pub struct PickerSpec { pub options: Vec<PickOption>, pub selected: Bind<usize>, pub filter: bool,
                        pub on_change: Callback<usize>, pub common: Common }

// Menu (+ context menu, submenus). Replaces menu.rs MenuItem/Placement.
pub struct MenuSpec { pub items: Vec<MenuItem>, pub overlay: OverlaySpec /* default Popover */ }
pub enum MenuItem { Action(ActionItem), Submenu(String, Vec<MenuItem>), Controls(Vec<ButtonSpec>),
                    Toggle(String, Bind<bool>), Section(String), Separator, Custom(View) }

// Popover / sheet / alert: section 8
pub struct PopoverSpec { pub content: View, pub overlay: OverlaySpec, pub arrow: bool }
pub struct SheetSpec   { pub title: Option<String>, pub content: View, pub detents: Vec<Detent>, pub grabber: bool,
                         pub toolbar: Option<ButtonBarSpec>, pub overlay: OverlaySpec }
pub struct AlertSpec   { pub title: String, pub message: Option<String>, pub actions: Vec<AlertAction>,
                         pub overlay: OverlaySpec }

// Feedback
pub struct ToastSpec   { pub text: String, pub icon: Option<Icon>, pub action: Option<ButtonSpec>, pub duration: Option<f32> }
pub struct TooltipSpec { pub text: String, pub action: Option<Action> }          // today Widget::with_tooltip

// Display
pub struct LabelSpec   { pub text: String, pub style: TextStyle, pub paint: Paint, pub lines: usize, pub align: Align }
pub struct ProgressSpec{ pub value: Bind<Option<f32> /* None = indeterminate */>, pub style: Bar | Ring }
pub struct ImageSpec   { pub source: ImageSource, pub fit: Fit, pub radius: f32 }   // thumbnails, favicons
pub struct BadgeSpec   { pub text: String, pub tint: GlassTint }
pub struct DividerSpec { pub inset: f32 }
```

### 5.4 Elements missing from the catalogue (and from the code today)

Needed by existing features but built ad hoc, or absent:

* **Checkbox / radio group** (permissions, shields lists, print dialog, import wizard).
* **Stepper** (zoom +/-, font size, tab limit) and **number field with spinner**.
* **Key-chord recorder** (keybinds remapping; settings currently hand-rolled).
* **Color picker / swatch row** (accent colour, tint, tab-group colours).
* **Token/chip field** (block-list domains, allowed languages) and **Chip** (filter pills).
* **Disclosure / expandable section** (settings, sidebar sections; today per-file chevron rotation).
* **Page control + paged scroll** (onboarding, start page pages).
* **Progress ring** and **Spinner** (the `LoaderCircle` + `spinner.rs` are separate).
* **Banner / inline notice** (restart pill, update alert are bespoke).
* **Context menu trigger** (`on_secondary`, long-press) as a first-class `Menu` anchor `Pointer`.
* **Reorderable list / grid** (tab drag, start-page tiles, edit-home-screen); one `Reorder` driver
  shared by `tabdrag.rs`, `overview.rs`, start tiles.
* **Swipe actions** on rows (tab close, history delete).
* **Scroll view** with rubber band + scroll bars as a spec (today `with_clip` + per-sheet scroll code).
* **Avatar** (accounts), **Key/Shortcut label** (`Trailing::Shortcut`).
* **Skeleton/placeholder** (list loading), **Empty state**.
* **Text area (multi-line)**, **Tab bar item** (as library element so tab strip, sidebar tabs, overview
  cards share state machine).

---------------------------------------------------------------------------------------------------

## 6. Merge engine v2: explicit groups

### 6.1 Concept (mirrors SwiftUI's `GlassEffectContainer` + `glassEffectUnion`, but explicit)

* Default: every glass shape is its own drop. Two buttons 2 px apart stay two buttons.
* A **MergeGroup** is declared by a stable key. Members opt in with `Merge::Group(key)`. Only members of
  the same group are smooth-unioned, with the group's **fillet** (px) = the distance within which they
  connect. Different groups, or group vs ungrouped, never connect even if they overlap (they are just
  composited in order).
* A group lives inside one plane, one nesting depth and one glass level. The library asserts this in
  debug builds (members must share the pass; mismatches log and degrade to unmerged).

```rust
pub struct GroupKey(&'static str);                       // interned to GroupId(u32) by Ui
pub struct MergeGroup {
    pub key: GroupKey,
    pub fillet: Fillet,                                  // how far apart members still connect
    pub tint: TintBlend,                                 // Blend (default) | KeepOwn
}
pub enum Fillet { Config(FilletKey), Px(f32) }           // Px is for tests only; app code uses config keys
pub enum FilletKey { Group, Bridge, Lens }               // glass.group_fillet, glass.bridge_fillet, glass.lens_fillet

impl Ui {
    pub fn declare_group(&mut self, g: MergeGroup) -> GroupKey;   // idempotent
    pub fn set_group_active(&mut self, key: GroupKey, active: bool); // false = members unmerge (spring k->0)
}
```

Group kinds that exist (the complete allow-list; anything else needs a design decision):

| Group key | Members | Why it merges | Fillet key |
|---|---|---|---|
| `popover:<id>` | anchor glass + `Bridge` + popover glass | the drip: popover is a drop of its anchor (menus, find bar, suggestions) | `glass.bridge_fillet` (today `popover_bridge_fillet`) |
| `sheet:<id>` | origin glass + sheet proxy glass while growth < HANDOFF | SheetMorph | bridge |
| `lens:<id>` | track/bar + held knob/segment lens | Switch/segmented lens while held | `glass.lens_fillet` |
| `drag:<id>` | dragged tab/row lens + target bar while within fillet | tab drag into the bar, reorder | group |
| `cluster:<id>` | explicit toolbar clusters that the design says morph (e.g. nav capsule splitting when sidebar opens) | opt-in per design board | group |

`Bridge` stays but becomes a typed role of a group instead of a flag soup:

```rust
pub enum GlassRole { Surface, Bridge /* no own tint, pointer passes through, joins group members */ }
```

### 6.2 Engine changes (`axion-glass`, `axion-compositor`, `axion-ui`)

`GlassShape`:

```rust
pub struct GlassShape {
    // ... centre, half_size, corner_radius, stretch, stretch_angle, tint_opacity, glow, shadow unchanged
    pub group: Option<GroupId>,          // replaces `merge: Option<f32>`; None = solo
    pub role: GlassRole,                 // replaces `join_only: bool`
}
```

GPU (`ShapeGpu`, 48 bytes today: `_pad` is free): `_pad: f32 -> group: u32` (0 = solo). Add one small
storage buffer `group_k: array<f32>` (index = group id). Renderer sorts shapes by `group` and removes
`wide_from/wide_k`, the "sorted last" trick and `isolated` passes.

Shader (glass.wgsl, both the distance loop at ~l.103 and the gradient loop at ~l.130):

```wgsl
var d = 1e9; var gd = 1e9; var g = 0u;
for (var i = 0u; i < params.shape_count; i++) {
    let s = shapes[i];
    if (s.group != g) { d = min(d, gd); gd = 1e9; g = s.group; }          // close the previous group
    let x = shape_sdf(s, p);
    gd = select(min(gd, x),                                               // solo: plain min
                smin(gd, x, group_k[s.group]), s.group != 0u);            // grouped: smooth union
}
d = min(d, gd);
```

Solo shapes and groups are folded with plain `min`, so refraction normals (gradient of the combined
field) are unchanged where nothing connects. Cost: same O(shapes) loop, no extra pass; actually fewer
passes than today (no isolated/tinted split passes), but **profile on `AXION_GPU=low`** before merging
(CLAUDE.md quality bar, 120 fps at 1440p). `bounds.rs::regions` uses per-group k for the padded boxes
(`shape_box(shape, FAR + k_of(shape))`, solo = 0, which also shrinks regions: a plus).

`axion-ui::paint`: `GlassItem` gets `group: Option<GroupId>` and loses `isolated`; the pass key
becomes `(level, fade, tint, dark)`. The `depth >= 1 && action && Thin => isolated` heuristic and
`TintedGlass => merge_smoothness = 0` are deleted. `Background::TintedGlass` keeps its own tint but no
longer influences merging.

`Widget` lowering: `merge_group: Option<GroupId>` replaces `glass_merge`, `isolated`, `join_only` (kept
as thin deprecated shims during migration, see 11).

### 6.3 Config

```toml
[glass]
merge = "explicit"        # "explicit" (new default) | "legacy" (old distance merge, removed after migration)
group_fillet = 14.0       # default fillet for cluster/drag groups (px); flat mode -> 0 via accessor
bridge_fillet = 30.0      # was popover_bridge_fillet (alias kept one release)
lens_fillet = 10.0        # held knob/segment lens to its track
# merge_distance: deprecated, read only when merge = "legacy"
```

Accessors `Glass::group_fillet()`, `bridge_fillet()`, `lens_fillet()` return 0 in flat mode (as
`merge_distance()` does today). Reduce Motion does not affect fillets.

### 6.4 Tests

* Pixel test (extends `tests/glass_backing.rs`): two glass buttons 2 px apart, no group => pixels
  between them equal the bare backdrop (nothing connects); same buttons in one group => bridge pixels
  differ. This is the regression test for the user's complaint.
* Unit: shader-free `fold_distance(shapes, groups, p)` reference in Rust (CPU) vs expectations.
* `flat_violations`-style lint `merge_violations(layers)`: a group with members in different passes.

---------------------------------------------------------------------------------------------------

## 7. Backing plates move 1:1 with their glass: `Surface`

### 7.1 Problem

A plate behind glass (menu `Soft` plate, sheet card under glass, flat-mode card, "scrim" under a glass
chip) is a different node than the glass, so the press/drag transform (`PressXf`, applied to the
pressed node's *subtree*) moves the glass but not a sibling plate.

### 7.2 Design

A `Surface` is a *transform node* that owns **both** the glass and its backing as children. The press /
drag / drip transform is stored on the Surface and applied to the whole subtree in paint. There is no
public API that adds a plate as a sibling of glass.

```rust
pub struct SurfaceSpec {
    pub glass: GlassSpec,                       // level, density, tint, radius, role, merge
    pub backing: Option<Backing>,               // None = pure glass
    pub drag: Option<DragSpec>,                 // surface itself draggable (sheet, floating card)
    pub press: PressBehaviour,                  // None | Swell | Lens | Whole
    pub flat: FlatRole,
    pub content: View,                          // laid out inside the glass; carried by the transform
    pub common: Common,
}
pub enum Backing {
    Soft { paint: Paint, opacity: f32, blur_px: f32 },   // menu plate
    Card { paint: Paint, opacity: f32 },                 // sheet under popup, flat-mode card
    Scrim { paint: Paint, opacity: f32 },                // dimming behind a modal; spans the window, does not drag
}
```

Rules:

1. Children of a `Surface`, in paint order: backing, glass, content. All three are painted under one
   `SurfaceXf { offset, scale, stretch, angle, lin, carry }` (generalisation of `PressXf`; `carry` is
   the existing visual-frame mapping used by popovers/drips). Backing quads and the glass shape get the
   same matrix, so the plate's edge stays glued to the glass's edge through swell, stretch, drag, drip
   growth and spring-back.
2. `Surface` is the *only* node type with `glass` + `backing`. `Widget::with_background(Glass)` plus a
   sibling `Fill` is forbidden for new code (clippy-style lint below).
3. A `Backing::Scrim` is the exception that spans the window; it is *not* part of the moving glass (a
   dim has no edge to stay glued to) and is owned by the `Overlay` (section 8), not the Surface.
4. Nested surfaces compose transforms (child transform applied after parent's), which is what happens
   today with a glass card inside a glass sheet.
5. Flat mode: the Surface paints one card (backing paint wins; glass becomes the card), transform
   unchanged (flat mode zeroes stretch/squash through the config accessors).

### 7.3 Enforcement

* `paint.rs` tags every quad and glass shape it pushes with `xf_id: u32` (the nearest Surface
  transform node). `Content` quads get `xf_id` too (compositor `Quad` gets one field).
* Test helper `backing_violations(layers) -> Vec<String>`: for each glass shape with `xf_id = X`, any
  quad that overlaps its bounds (> 1 px) and is a plate (`Quad` flagged `backing = true`) must have
  `xf_id == X`. Runs inside `flat_violations`'s harness and a pixel test: drag a surface by 80 px and
  compare plate-vs-glass edge distance before/after (must be constant).
* `Ui::add(Widget { background: Fill | Soft, .. })` as a *child of a glass widget's parent whose sibling
  is glass* logs a `tracing::warn!` in debug builds ("backing next to glass: use Surface").

---------------------------------------------------------------------------------------------------

## 8. Over-screen windows: Overlay, Anchor, Presenter

### 8.1 Goal

Popovers, menus, context menus, sheets, alerts, toasts and an **edit-home-screen mode** share one
presentation system. Placement, size, dim, dismissal and motion class come from `OverlaySpec`, which has
code defaults per presentation *and a config override per overlay id*.

```rust
pub struct OverlaySpec {
    pub id: OverlayId,                              // "settings", "page_menu", "shields", ...
    pub presentation: Presentation,
    pub anchor: Anchor,
    pub placement: Placement,
    pub size: SizeSpec,
    pub backdrop: Backdrop,
    pub dismiss: Dismiss,
    pub motion: MotionClass,                        // Small | Sheet | Fade | None  (maps to drip::Class)
    pub plane: Plane,                               // Bar (merge with bar glass) | Window (own plane above chrome)
    pub keep_focus: bool,                           // address suggestions keep the field's caret
    pub covers_sheets: bool,                        // popup_cover behaviour (glass.sheet_under_popup)
}
pub enum Presentation { Popover, Menu, ContextMenu, Sheet, Alert, Toast, Tooltip, EditMode, Fullscreen }
pub enum Anchor { Node(NodeId), Rect(Rect), Pointer, Screen /* centred */, Edge(Edge) }
pub enum Placement { Below, Above, Leading, Trailing, BelowEnd, BelowStart, AboveEnd, Centered,
                     Auto { prefer: Edge } }          // Auto flips on lack of space (menu::target_frame logic)
pub enum SizeSpec { Fit { min: Vec2, max: Vec2 }, Fraction { w: f32, h: f32, max: Vec2 }, Fixed(Vec2), Fill { margin: f32 } }
pub struct Backdrop { pub dim: f32, pub blur: f32, pub blocks_input: bool }
pub struct Dismiss { pub on_outside_click: bool, pub on_escape: bool, pub on_focus_lost: bool,
                     pub on_pointer_leave: Option<f32 /* grace s */>, pub swipe_down: bool }
pub struct Detent(pub f32 /* fraction of height */);
```

Anchoring (the logic now duplicated in `menu::target_frame`, `popover::bridge_frame`, per-popover
`target` math) lives in one pure function with tests:

```rust
pub fn place(window: Vec2, anchor: Rect, size: Vec2, p: Placement, gap: f32, safe: Insets) -> PlacedFrame;
pub struct PlacedFrame { pub frame: Rect, pub edge: Edge, pub arrow_x: Option<f32> }
```

Presenter, one per window, owns open overlays (z order, focus, outside click, escape, `set_covered_nodes`,
`raise`, `contains` that every popover file reimplements):

```rust
pub struct Presenter { /* stack of Open { spec, root: SurfaceHandle, drip: Drip, group: Option<GroupKey> } */ }
impl Presenter {
    pub fn present(&mut self, ui: &mut Ui, spec: OverlaySpec, content: View) -> OverlayHandle;
    pub fn dismiss(&mut self, ui: &mut Ui, id: OverlayId);
    pub fn dismiss_all(&mut self, ui: &mut Ui, except: &[OverlayId]);
    pub fn is_open(&self, id: OverlayId) -> bool;
    pub fn hit(&self, ui: &Ui, p: Vec2) -> Option<OverlayId>;
    pub fn animate(&mut self, ui: &mut Ui, dt: f32);
}
```

* `Drip` becomes an implementation detail (`axion-ui::overlay::drip`), unchanged physics.
* A `Popover` presentation on `Plane::Bar` creates group `popover:<id>` = {anchor glass, Bridge, popover
  Surface}; `Plane::Window` (sheets) uses the `SheetMorph` proxy path in group `sheet:<id>`.
  `unjoined`/`set_standalone` disappear: "standalone" = `group: None`.
* **EditMode** presentation (iPadOS "edit home screen"): window-wide `Backdrop {dim, blur}`, content
  items (start tiles, toolbar buttons, sidebar sections) enter a *jiggle* (a spring-driven +-`edit_jiggle_deg`
  rotation, per-item phase), each item shows a remove "minus" badge (`BadgeSpec`) and is a `Reorder`
  drag source; a `Done` capsule button (top trailing) and an `Add` button (top leading) are glass
  buttons in a `cluster:` group-free `ButtonBar`. Exit on Done / Escape. Drag uses the shared `Reorder`
  driver and the Surface transform (7), so the dragged item's glass and plate move together.
* Toasts and tooltips are `Presentation`s without backdrop/focus/outside-click.

### 8.2 Config: defaults in code, overrides in TOML

```toml
[overlay.default.sheet]          # presentation defaults
radius = 30.0
margin = 32.0                    # was SHEET_MARGIN
dim = 0.28                       # was SHEET_BACKDROP_DIM
size = { fraction = [0.82, 0.86], max = [1100.0, 820.0] }
dismiss = ["escape", "outside_click"]
motion = "sheet"

[overlay.default.popover]
gap = 8.0
radius = 22.0
motion = "small"
placement = "auto-below"
dismiss = ["escape", "outside_click"]

[overlay.settings]               # per-id override: any field of OverlaySpec
size = { fraction = [0.7, 0.8], max = [900.0, 700.0] }

[overlay.page_menu]
placement = "below-end"

[overlay.edit_mode]              # edit-home-screen style
dim = 0.35
blur = 16.0
jiggle_deg = 1.6                 # motion: Reduce Motion => 0
jiggle_period = 0.28
show_remove_badge = true
```

Schema lives in `axion-config` (`OverlayConfig { by_presentation: map, by_id: map }`), merged
`id > presentation default > code default`; invalid values fall back with a warning (existing
config-loading convention). Replaces the consts in popover.rs/morph.rs. Settings gets a small
"Windows & popups" page exposing the presentation defaults.

---------------------------------------------------------------------------------------------------

## 9. Icons: Phosphor pipeline

### 9.1 Source and licence

Phosphor Icons (phosphoricons.com), repo `phosphor-icons/core`, MIT. Per icon there are SVGs per weight
under `assets/<weight>/` (`regular/name.svg`, `bold/name-bold.svg`, `fill/name-fill.svg`; also thin,
light, duotone). 256x256 viewBox, single filled outline path(s) (strokes are pre-expanded), colour
`currentColor`. **Verify the layout and slugs against the checked-out core before generating** (this
document uses slugs from memory; the generator hard-fails on an unknown slug, so mistakes surface at
generation time, not at runtime). Add the MIT notice to `THIRD_PARTY_LICENSES`, remove the Lucide entry
once the last Lucide path is gone.

### 9.2 Embedding

* Vendor only the icons we use plus the per-weight files for them: `crates/axion-icons/svg/{regular,
  bold,fill}/`. A curated manifest `crates/axion-icons/icons.toml` lists slugs and the weights each
  needs. Keep thin/light/duotone out (feature `weights-extra` for later).
* `tools/gen-icons.rs` (a `cargo run -p xtask -- gen-icons`; no `build.rs` so builds need no network and
  the output is reviewable) reads `icons.toml`, parses each SVG with `kurbo` (`BezPath::from_svg` on the
  concatenated `d` of all `<path>` elements; `fill-rule` recorded because some Phosphor paths are
  even-odd) and writes `src/generated.rs`:

```rust
// generated: do not edit
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Icon { ArrowClockwise, ArrowLeft, CaretLeft, CaretRight, /* ... PascalCase of the slug ... */ }
impl Icon {
    pub const ALL: &'static [Icon] = &[/* ... */];
    pub const fn slug(self) -> &'static str;                     // "caret-left"
    pub const fn path(self, w: Weight) -> &'static GlyphPath;    // d + fill rule, 256-unit box
}
pub struct GlyphPath { pub d: &'static str, pub even_odd: bool }
pub enum Weight { Regular, Bold, Fill }                          // maps to IconWeight
```

  A weight a given icon lacks falls back to Regular and the generator warns, never panics at runtime.
  The generated file is checked in; CI runs `gen-icons --check` (diff must be empty). Binary growth:
  ~90 icons x 3 weights x ~0.8 KB path text ~ 220 KB; acceptable (full set of 1,500 x 3 would be
  ~4 MB, kept behind feature `all-icons` for the future picker).
* Names are an enum, not strings: `Icon::CaretLeft`. A `macro_rules! icon!("caret-left")` for
  config-driven icon names (user-defined toolbar buttons) resolves via `Icon::from_slug`.

### 9.3 Rasterisation (`axion-compositor/src/icons.rs`)

* The renderer becomes **fill-only**: `kurbo` path scaled 256 -> pixel size, `tiny-skia` fill with the
  recorded fill rule, mask into glyphon's atlas exactly as today. All stroke code (`IconWeight::stroke`,
  `Drawing::Stroked/Bold/Solid`, stroke multiplier, `stroke_key`) is deleted.
* Cache key: `(Icon, Weight, size_px)`.
* Custom (non-Phosphor) glyphs that remain: `WindowClose`, `WindowMinimize`, `ZoomArrows`,
  `RestoreArrows` (macOS-style window buttons, fixed bold shapes) move to `enum Glyph { Window(..) }`
  with their own tiny drawing path; they are chrome, not icon-set members. Spinner: Phosphor
  `circle-notch` rotated by the existing spinner.
* Optical size: Phosphor regular at 24 px is visibly lighter than Lucide 1.75. `appearance.icon_stroke_light/dark`
  (multiplier 1.2/1.0) is replaced by `appearance.icon_weight_light/dark = "regular" | "bold"`
  (migration: old value >= 1.3 -> `"bold"`, else `"regular"`; old keys read once, then ignored). Per-element
  override via `Weight` in specs (`Fill` for toggled/selected states, e.g. bookmark filled when
  bookmarked, which Lucide could not do).

### 9.4 Replacement table (Lucide `Icon` -> Phosphor slug)

Slugs from memory, verify on generation. Items marked `?` need a design look.

| Current `Icon` | Phosphor slug | Note |
|---|---|---|
| Back / Forward | `caret-left` / `caret-right` | Safari-style chevrons (regular, bold at toolbar) |
| Sidebar | `sidebar-simple` | |
| Shield | `shield-check` | `shield-check` fill when protection is on |
| Reload | `arrow-clockwise` | |
| Stop, Close | `x` | |
| Plus | `plus` | |
| Extensions | `puzzle-piece` | |
| Overview | `squares-four` | |
| TabGroup / NewTabGroup | `stack-simple` / `folder-simple-plus` | ? |
| Bookmark | `bookmark-simple` | `fill` weight when bookmarked |
| History | `clock-counter-clockwise` | |
| Media | `music-notes` | |
| Search | `magnifying-glass` | |
| Share | `export` | iOS share glyph |
| PictureInPicture | `picture-in-picture` | |
| Fullscreen / ExitFullscreen | `arrows-out-simple` / `arrows-in-simple` | |
| Volume / Muted | `speaker-high` / `speaker-x` | |
| Settings (sliders) | `sliders-horizontal` | |
| Gear | `gear` | |
| Pause / Play | `pause` / `play` | `fill` weight in the player |
| More | `dots-three` | |
| Lock | `lock-simple` | |
| ChevronDown / Up / Right | `caret-down` / `caret-up` / `caret-right` | |
| ChevronUpDown | `caret-up-down` | |
| Menu | `list` | |
| ZoomIn / ZoomOut | `magnifying-glass-plus` / `-minus` | |
| Book | `book-open` | |
| Glasses | `eyeglasses` | reader |
| Hand | `hand` | |
| Captions | `closed-captioning` | |
| SkipBack / SkipForward (10 s) | `arrow-counter-clockwise` / `arrow-clockwise` | ? clashes with Reload and History: check; alternative `rewind`/`fast-forward` |
| Previous / Next (track) | `skip-back` / `skip-forward` | |
| Gauge | `gauge` | |
| Check | `check` | |
| Download | `download-simple` | |
| File / Note | `file` / `note` | |
| Folder | `folder-simple` | |
| Key | `key` | |
| Card | `credit-card` | |
| Copy | `copy` | |
| Eye / EyeOff | `eye` / `eye-slash` | |
| Home | `house` | |
| Trash | `trash` | |
| Pencil | `pencil-simple` | |
| Pin | `push-pin` | |
| Minus | `minus` | |
| Globe | `globe` | |
| GlobeLock | `globe-simple` + `lock-simple` badge | ? no single glyph |
| Person / PersonAdd | `user` / `user-plus` | |
| Playlist / PlaylistAdd | `playlist` / `list-plus` | |
| Translate | `translate` | |
| TextSize | `text-aa` | |
| Moon | `moon` | |
| Shuffle / Repeat | `shuffle` / `repeat` | |
| Sort | `arrows-down-up` | ? or `sort-ascending` |
| Code | `code` | |
| Microphone / Camera | `microphone` / `camera` | |
| Screen | `monitor` | |
| Bell | `bell` | |
| Location | `map-pin` | |
| Clipboard | `clipboard` | |
| LoaderCircle | `circle-notch` | rotated by spinner |
| Info | `info` | |
| Network | `share-network` | |
| WifiOff | `wifi-slash` | |
| Route | `path` | |
| WindowClose / Minimize / ZoomArrows / RestoreArrows | custom `Glyph` | not Phosphor, see 9.3 |

`axion-icons::replace` holds this table as a `const` plus a test that every old name maps to an
existing generated variant, used during migration through a temporary alias module so `Icon::Back`
keeps compiling (`#[deprecated] pub use` aliases `Icon::Back = Icon::CaretLeft`) until each file is
touched. Favicon plumbing (`svg_icons.rs`, `tile_icons.rs`, `engine_icons.rs`) is unaffected.

---------------------------------------------------------------------------------------------------

## 10. New and changed config keys (summary)

```
glass.merge                 "explicit" | "legacy"       (default explicit; legacy removed later)
glass.group_fillet          14.0   px
glass.bridge_fillet         30.0   px  (alias of popover_bridge_fillet for one release)
glass.lens_fillet           10.0   px
glass.drag_slop             3.0    px  (was const DRAG_SLOP in knob.rs)
motion.hold_delay           0.35   s   (Pressed -> Held)
motion.edit_jiggle_deg      1.6
motion.edit_jiggle_period   0.28   s
appearance.icon_weight_light / _dark   "regular" | "bold"   (replaces icon_stroke_*)
overlay.default.<presentation>.*   and   overlay.<id>.*      (section 8.2)
ui.control_sizes.{compact,regular,large}   control heights (today scattered consts)
```

All read through accessors that return the flat/Reduce-Motion-safe value.

---------------------------------------------------------------------------------------------------

## 11. Migration plan (incremental; the app builds and ships after every step)

Counts are grep hits of raw construction (`ui.add`, `Widget::`, `Background::*`) per file at `db6cdb3`.

| Phase | Work | Sites | Risk |
|---|---|---|---|
| 0 | `axion-icons` crate + generator + alias module; swap rasteriser to fill-only; config key migration; THIRD_PARTY_LICENSES. Screenshots (`--capture`) of toolbar/menus on light and dark; optical-size review of the replacement table. | `compositor/icons.rs`, ~173 `Widget::icon` sites compile unchanged via aliases | low (visual only); medium for stroke-weight tuning |
| 1 | Engine v2 behind `glass.merge = "legacy"|"explicit"`: shader groups, `GlassShape.group/role`, `Widget.merge_group`. Port popover/menu/dropdown/morph to groups; delete `isolated`, depth heuristic, `wide_*`. Regression test "two close buttons never merge". `AXION_GPU=low --bench` before/after. | `popover.rs`, `morph.rs`, `menu.rs`, `dropdown.rs`, `lib.rs` paint; `with_isolated` x6 (network_popover x3, start_page x2, +1) become no-ops and are deleted; `as_join` x4 | **high** (shared shader and every glass pass; bench both GPUs) |
| 2 | `Surface` transform node + `backing_violations` lint; lower `Widget::press_whole` and `Background::Soft` plates onto it. Menus first (the `Soft` plate), then sheets, then flat-card path. | `menu.rs` (27), `popover.rs`, `morph.rs`, `list_sheet.rs` (36), `group_sheet.rs` (16), 11 `pressed_whole` (`chrome.rs` x4, `player.rs`, `pip.rs`, ...) | high (touches `PressXf`/`transform_since`; pixel tests) |
| 3 | Library core: `Spec`/`Build`/`Callback`/`Bind`/`Ctx`/`Outbox`, `Interaction` driver extracted from `Ui` (hover/pressed/dragging/press_scale). `Button`, `ButtonBar`, `Switch`, `Slider`, `Segmented`, `TextField` first (wrap existing `WidgetKind`s + Knob). Old `Widget` API keeps working. | ui crate internal; no app sites yet | medium (state-machine extraction; keep `tests/` and `examples/` green) |
| 4 | Migrate leaf-heavy, low-coupling pages first: `settings.rs` (148; toggles 11, sliders 16, segmented 10, fields via `Bind::config`) with keyed reconcile (retires `retired_knobs`), `onboarding.rs` (108), `passwords.rs` (78), `print_dialog` (19), `update_alert` (18), `lockscreen` (16), `permission_prompt` (46). Each file = one commit, `--capture` before/after. | ~490 raw adds | low-medium (mostly mechanical; i18n strings stay `tr()`) |
| 5 | Row/List/Section + Menu/Popover/Sheet/Alert specs and `Presenter`; port the bespoke popovers one by one: `shields_popover` (12), `downloads_popover` (16), `translate_popover` (10), `reader_popover` (14), `circuit_popover` (19), `network_popover` (17), `extensions_popover` (32), `playlist_popover` (15), `tab_search` (13), `find`, `suggestions`, `palette`. Overlay config schema + Settings page. | ~170 | medium (outside-click/focus bugs; keep one popover per commit) |
| 6 | Chrome and media, the high-risk interactive surfaces: `chrome.rs` (177), `player.rs` (33), `now_playing` (27), `pip` (24), `overview` (52), `tabdrag.rs` + `tabclose.rs` onto the shared `Reorder` driver, `start_page.rs` (132, EditMode), `playlist_page` (101), `screenshot` (22), `accounts` (19), `list_sheet` (2.1 kLOC, last). `chrome.rs` splits into `ui_kit/` compounds (tab item, address field, nav capsule). | ~650 | **high** (tab strip/drag, media must not regress: playback is priority 1, video frames never dropped for UI effects) |
| 7 | Delete the legacy: `glass.merge="legacy"`, deprecated `Widget` fields (`glass_merge`, `isolated`, `join_only`, `press_whole`), icon aliases, `merge_distance`, `popover_bridge_fillet` alias, `knob adoption`. Update CLAUDE.md conventions ("use the library; no `container+action`"). Add a clippy-style grep test forbidding raw `Widget::container().with_action(`. | cleanup | low |

Cross-cutting: keybinds stay via keymap (`ActionId` -> `Action` in callbacks, never matched in UI
code); every phase keeps `cargo fmt`, `clippy -D warnings`, `cargo test --workspace`, `--capture` on
light and dark backdrops for every new glass button, `--bench` on both GPUs for phases 1, 2 and 6.

---------------------------------------------------------------------------------------------------

## 12. Open decisions for the user (German questions per CLAUDE.md)

1. Soll der **Nav-Capsule** (Zurück/Vor) als eine einzige Glass-Kapsel (`ButtonBar`) bleiben oder sich
   beim Öffnen der Sidebar in zwei verbundene Tropfen teilen (`cluster:`-Gruppe)? Ich nehme "eine Kapsel".
2. Welche Stellen sollen im Design **zusammenfließen** außer Popover/Anker, Sheet/Ursprung,
   Knob-Lens/Track und Tab-Drag? (Die Tabelle in 6.1 ist die vollständige Allowlist.)
3. Icon-Gewicht: Toolbar `regular` hell / `bold` dunkel (wie bisher 1.2 vs 1.0), oder überall `regular`?
4. `SkipBack/SkipForward` (10 s) und `History`/`Reload` teilen sich Pfeil-Symbole in Phosphor: eigene
   Auswahl nötig (Tabelle 9.4, mit `?` markiert).
5. EditMode-Umfang: nur Startseiten-Kacheln, oder auch Toolbar-Buttons und Sidebar-Abschnitte?
6. Callback-Stil: Outbox/Nachrichten (empfohlen, siehe 4.2) oder direkte Closures mit
   `Rc<RefCell<App>>`?
