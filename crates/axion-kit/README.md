# axion-kit

Axion's UI kit. You describe the screen in a function. The kit remembers everything else.

## How it works

- You write a function that describes the screen: "a row, a button in it, a label".
- The kit calls it again whenever something changed: a click, a timer, a running animation,
  or your app's state.
- Every widget has a **name** (a key), like `Instance.Name` in Roblox. The name only has to be
  unique among its siblings. The full path, such as `toolbar/nav/back`, is the widget's id.
- Hover, press, focus and animations are stored under that id, so they carry over between
  calls. You never keep widget objects yourself.
- Sizes, colours and timings come from the theme (`axion-config`). In builder calls you write
  `ControlSize::Large` or `ColorRole::Accent`, not numbers. Numbers are only for layout:
  `width`, `height`, `gap`, `padding`, `grow`.

## Running a screen

```rust
use axion_kit::{FrameInfo, KitTheme, Ui};

#[derive(Clone, Copy)]
enum Msg { Back, NewTab }

let mut ui: Ui<Msg> = Ui::new(KitTheme::from_config(&config, scheme));

// In the event loop:
ui.push_input(event);                      // pointer, keys, text (window coordinates in pt)
if ui.wants_frame(now) {                   // false while nothing changes: idle costs nothing
    let list = ui.frame(FrameInfo { viewport, scale, time: now }, |ui| toolbar(ui, &state));
    // hand `list` to the compositor
    for msg in ui.drain_messages() {
        // handle Msg::Back, Msg::NewTab ...
    }
}
```

## A button

There are two ways to react to a click. Pick whichever reads better.

```rust
// 1. Send a message (like firing an event).
ui.button("back").icon(Icon::CaretLeft).on_click(Msg::Back);

// 2. Ask directly (like checking `.Activated`).
if ui.button("new-tab").icon(Icon::Plus).clicked() {
    state.tabs.open_new();
}
```

## A switch

Give it your value with `&mut`. A click flips it for you, and `ui.take_changed()` tells you
the settings need saving.

```rust
ui.toggle("borders", &mut config.preferences.accessibility.show_borders);
```

## A slider

```rust
ui.slider("glass", &mut config.glass.amount)
    .notches(3)
    .ends(Icon::GlassClear, Icon::GlassTinted);
```

## A menu

The menu is a function too. It only runs while the menu is open.

```rust
ui.button("groups").icon(Icon::CaretDown).menu(|m| {
    m.item("New Tab Group").on_click(Msg::NewGroup);
    m.separator();
    for group in &state.groups {
        m.item(&group.name).on_click(Msg::OpenGroup(group.id));
    }
});
```

`button`, `toggle`, `slider` and `menu` are the controls from Phase C of the plan
(`src/controls/`, shared helpers in `controls/common.rs`). The core
they are built on is here already, and you can use it directly:

```rust
ui.row("toolbar", |ui| {
    ui.glass_container("nav", |ui| {             // glass inside one container may merge
        ui.element("back")
            .width(36.0).height(36.0).capsule()
            .glass(Level::CHROME)                // toolbar glass
            .bounce()                            // the little click bounce
            .on_click(Msg::Back)
            .children(|ui| {
                ui.icon(Icon::CaretLeft).icon_size(IconSize::Toolbar);
            });
    });
    ui.spacer();                                 // takes the free space
    ui.label("Downloads").text_role(TextRole::Headline);
})
.gap(8.0);
```

## Things worth knowing

- **Lists:** use `("tab", id)` as the name: `ui.element(("tab", tab.id))`. That costs no
  string formatting.
- **Animations are built in.** Hover, press and focus animate by themselves. For your own
  values: `let w = ui.animated("sidebar-w", target, MotionToken::Layout);`.
- **Appearing and disappearing:** `.transition(Transition::Fade)` (or `Scale`, or
  `MorphFrom(key)` for popovers). When the widget is gone from your function, it fades out
  by itself.
- **Glass is a property:** `.glass(Level::CHROME)` for the toolbar, `.glass(Level::FLOATING)`
  for popovers and menus. Glass inside glass is a mistake; debug builds stop with a message.
- **Keyboard:** Tab and Shift-Tab move focus, Space and Enter click, and Esc closes the top
  popover (`.on_dismiss(Msg::Close)`).
- **Text** is Inter (bundled, `assets/fonts/`), shaped once by a `TextEngine` that layout and
  the compositor share: `ui.set_text_measure(Box::new(text.clone()))` with a `SharedText`.
- **Drawing** is `axion_compositor::kit::KitCompositor::render`: it draws only when something
  changed, and only the area that changed. An idle window draws nothing.
- **Colours on glass:** small glass turns light or dark with what is behind it. Paint with a
  `ColorRole` and the content follows; the app calls
  `ui.sync_glass_faces(|key| compositor.glass_face(key.0))` after `compositor.poll()` said yes.
- **Try it:** `cargo run -p axion-kit --example gallery -- --page render --capture out.png`
  (`--dark`, `--flat`, `--reduce-transparency`, `--bench 200`; `AXION_GPU=low` for the iGPU).
