//! WP-C4: text, secure, search and address fields (spec §4.2, safari-chrome §3). Behaviour is
//! read from the layout, the draw list and the bound strings; one test renders on the GPU and
//! measures the focused address field's pixels.

use axion_compositor::headless::HeadlessGpu;
use axion_compositor::kit::{KitCompositor, KitFrame};
use axion_compositor::kit_glass::glass_params;
use axion_config::{Config, GlassStyle, Scheme};
use axion_kit::controls::editor::{preedit_of, selection_of};
use axion_kit::{
    FrameInfo, InputEvent, KitTheme, Level, PointerButton, Prim, Rect, SharedText, TextEngine, Ui,
};

const SCALE: f32 = 2.0;
const DT: f32 = 1.0 / 120.0;
const URL: &str = "https://www.example.com/docs/index.html";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Msg {
    Go,
    Reload,
    Submit,
    Changed,
}

#[derive(Default)]
struct Model {
    address: String,
    name: String,
    password: String,
    query: String,
}

struct Harness {
    ui: Ui<Msg>,
    model: Model,
    time: f32,
    msgs: Vec<Msg>,
}

fn theme(style: GlassStyle, scheme: Scheme) -> KitTheme {
    let mut config = Config::default();
    config.glass.style = style;
    KitTheme::from_config(&config, scheme)
}

fn screen(ui: &mut Ui<Msg>, m: &mut Model) {
    ui.column("page", |ui| {
        // One button left (page menu), two right (translate, reload): the domain is still
        // centred on the field.
        ui.address_field("address", &mut m.address)
            .url(URL)
            .translate(true)
            .on_submit(Msg::Go)
            .on_reload(Msg::Reload)
            .width(500.0);
        ui.text_field("name", &mut m.name).on_submit(Msg::Submit).on_change(Msg::Changed).width(200.0);
        ui.secure_field("password", &mut m.password).width(200.0);
        ui.search_field("query", &mut m.query).width(200.0);
    })
    .padding(20.0)
    .gap(12.0);
}

impl Harness {
    fn new(style: GlassStyle, scheme: Scheme) -> Self {
        let mut h =
            Self { ui: Ui::new(theme(style, scheme)), model: Model::default(), time: 0.0, msgs: Vec::new() };
        h.frames(2);
        h
    }

    fn frame(&mut self) {
        let m = &mut self.model;
        let info = FrameInfo { viewport: [700.0, 300.0], scale: SCALE, time: self.time };
        self.ui.frame(info, |ui| screen(ui, m));
        self.msgs.extend(self.ui.drain_messages());
        self.time += DT;
    }

    fn frames(&mut self, n: usize) {
        for _ in 0..n {
            self.frame();
        }
    }

    fn rect(&self, path: &str) -> Rect {
        self.ui.rect_of(Ui::<Msg>::key_for(path)).unwrap_or_else(|| panic!("{path} was not built"))
    }

    fn built(&self, path: &str) -> bool {
        self.ui
            .rect_of(Ui::<Msg>::key_for(path))
            .is_some_and(|_| self.ui.key_paths().iter().any(|p| p == path))
    }

    fn click(&mut self, p: [f32; 2]) {
        self.ui.push_input(InputEvent::PointerMoved(p));
        self.ui.push_input(InputEvent::PointerButton { button: PointerButton::Primary, pressed: true });
        self.frame();
        self.ui.push_input(InputEvent::PointerButton { button: PointerButton::Primary, pressed: false });
        self.frames(30);
    }

    fn key(&mut self, chord: &str) {
        self.ui.push_input(InputEvent::Key { chord: chord.parse().expect("chord"), pressed: true });
        self.frames(2);
    }

    fn type_text(&mut self, text: &str) {
        self.ui.push_input(InputEvent::Text(text.into()));
        self.frames(2);
    }

    /// Text prims drawn inside `r` (pt): (text, rect in pt).
    fn texts_in(&self, r: Rect) -> Vec<(String, Rect)> {
        let list = self.ui.draw_list();
        list.prims()
            .filter_map(|p| match p {
                Prim::Text { rect, text, .. } => Some((list.text(*text).to_owned(), pt(*rect))),
                _ => None,
            })
            .filter(|(_, rect)| rect.center()[1] >= r.y && rect.center()[1] <= r.bottom())
            .collect()
    }
}

fn pt(r: Rect) -> Rect {
    Rect::new(r.x / SCALE, r.y / SCALE, r.w / SCALE, r.h / SCALE)
}

fn key(path: &str) -> axion_kit::KeyId {
    Ui::<Msg>::key_for(path)
}

#[test]
fn idle_address_shows_the_domain_centred_on_the_field() {
    let h = Harness::new(GlassStyle::Liquid, Scheme::Light);
    let field = h.rect("page/address");
    assert_eq!(field.h, h.ui.theme().layout.capsule_height, "capsule height");
    let domain = h.rect("page/address/centre/domain");
    let texts = h.texts_in(field);
    assert!(texts.iter().any(|(t, _)| t == "example.com"), "{texts:?}");
    assert!(!texts.iter().any(|(t, _)| t.contains("https")), "no scheme while idle: {texts:?}");
    assert!((domain.center()[0] - field.center()[0]).abs() < 0.5, "centred: {domain:?} in {field:?}");
    for b in ["page-menu", "translate", "reload"] {
        assert!(h.built(&format!("page/address/{b}")), "{b} button");
    }
    let page_menu = h.rect("page/address/page-menu");
    assert!(page_menu.x - field.x < 1.0, "page menu at the left");
    assert!(field.right() - h.rect("page/address/reload").right() < 1.0, "reload at the right");
    let glass = &h.ui.draw_list().layer(Level::CHROME).glass;
    assert_eq!(glass.shapes.len(), 1, "only the address field is glass");
}

/// A field never shines on hover (`Builder::no_shine`), not even under its buttons: the glass
/// keeps its plain rim, and no flat fill is drawn over it either.
#[test]
fn hovering_the_address_field_keeps_its_plain_rim() {
    let mut h = Harness::new(GlassStyle::Liquid, Scheme::Light);
    let shape = |h: &Harness| h.ui.draw_list().layer(Level::CHROME).glass.shapes[0];
    let rects = |h: &Harness| h.ui.draw_list().prims().filter(|p| matches!(p, Prim::Rect { .. })).count();
    let before = rects(&h);
    let field = h.rect("page/address");
    for p in [field.center(), h.rect("page/address/reload").center()] {
        h.ui.push_input(InputEvent::PointerMoved(p));
        h.frames(60);
        let s = shape(&h);
        assert!(s.tint.is_none(), "no hover tint: {:?}", s.tint);
        assert!(s.press.is_none(), "no shine on a field: {:?}", s.press);
    }
    h.ui.push_input(InputEvent::PointerMoved(field.center()));
    h.frames(60);
    assert_eq!(rects(&h), before, "no hover fill over the glass");
}

#[test]
fn focus_selects_the_whole_url_left_aligned_with_a_ring() {
    let mut h = Harness::new(GlassStyle::Liquid, Scheme::Light);
    let field = h.rect("page/address");
    h.click(field.center());
    assert_eq!(h.model.address, URL, "editing starts with the URL");
    assert_eq!(selection_of(&h.ui, key("page/address")), Some((URL.len(), Some(0))), "all selected");
    let texts = h.texts_in(field);
    let (_, url_rect) = texts.iter().find(|(t, _)| t == URL).expect("full URL shown");
    let cell = h.ui.theme().layout.toolbar_cell_width;
    assert!((url_rect.x - (field.x + cell)).abs() < 0.5, "left aligned after the magnifier: {url_rect:?}");
    assert!(!h.built("page/address/page-menu"), "buttons give way to the magnifier");
    assert!((h.rect("page/address").w - field.w).abs() < 0.01, "the width never changes");
    // Selection highlight and the ring (3 pt, 1 pt gap, accent at 50 %).
    let sel = h.rect("page/address/area/selection");
    assert!(sel.w > 100.0 && (sel.x - url_rect.x).abs() < 0.5, "{sel:?}");
    let ring = h.rect("page/address/ring");
    let rw = h.ui.theme().theme.controls.focus_ring.clone();
    let out = rw.gap + 0.5 * rw.width;
    assert!((ring.x - (field.x - out)).abs() < 0.01 && (ring.h - (field.h + 2.0 * out)).abs() < 0.01);
    let accent = h.ui.theme().color(axion_kit::ColorRole::Accent);
    let stroke = h.ui.draw_list().prims().any(|p| {
        matches!(p, Prim::Stroke { width, color, .. }
            if (*width - rw.width * SCALE).abs() < 0.01 && (color[3] - rw.opacity * accent[3]).abs() < 0.02)
    });
    assert!(stroke, "accent ring");
    assert!(h.ui.ime_area().is_some(), "the IME is placed while editing");
}

#[test]
fn typing_esc_and_return_in_the_address_field() {
    let mut h = Harness::new(GlassStyle::Liquid, Scheme::Light);
    let field = h.rect("page/address");
    h.click(field.center());
    h.type_text("rust lang");
    assert_eq!(h.model.address, "rust lang", "typing replaces the selected URL");
    assert!(h.built("page/address/clear"), "clear button once edited");
    // Esc ends editing and puts the URL back.
    h.key("Escape");
    assert_eq!(h.model.address, URL);
    assert!(h.built("page/address/centre/domain"), "idle again");
    assert!(h.ui.ime_area().is_none(), "no IME while idle");
    // Return submits with the typed text, then ends editing.
    h.click(field.center());
    h.type_text("axion");
    h.key("Enter");
    assert_eq!(h.msgs, [Msg::Go]);
    assert!(h.ui.focused().is_none());
    h.frames(2);
    assert_eq!(h.model.address, URL, "the URL is back after the app took the text");
}

#[test]
fn buttons_inside_the_field_click_without_focusing_it() {
    let mut h = Harness::new(GlassStyle::Liquid, Scheme::Light);
    let reload = h.rect("page/address/reload");
    h.click(reload.center());
    assert_eq!(h.msgs, [Msg::Reload]);
    assert_ne!(h.ui.focused(), Some(key("page/address")));
}

#[test]
fn text_field_editing_clipboard_and_undo() {
    let mut h = Harness::new(GlassStyle::Flat, Scheme::Light);
    let name = h.rect("page/name");
    h.click(name.center());
    assert_eq!(h.ui.focused(), Some(key("page/name")));
    h.type_text("hello world");
    assert_eq!(h.model.name, "hello world");
    assert!(h.msgs.contains(&Msg::Changed));
    // Select the last word and copy it.
    h.key("Ctrl+Shift+Left");
    h.key("Ctrl+C");
    h.key("End");
    h.type_text(" ");
    h.key("Ctrl+V");
    assert_eq!(h.model.name, "hello world world");
    h.key("Ctrl+Z");
    assert_eq!(h.model.name, "hello world ", "undo takes back the paste");
    h.key("Ctrl+Z");
    assert_eq!(h.model.name, "hello world", "then the typing");
    h.key("Ctrl+Shift+Z");
    assert_eq!(h.model.name, "hello world ");
    h.key("Enter");
    assert!(h.msgs.contains(&Msg::Submit));
    assert_eq!(h.ui.focused(), Some(key("page/name")), "a text field stays focused on Return");
    // A click puts the caret where it lands (the start here).
    h.click([name.x + 8.0, name.center()[1]]);
    assert_eq!(selection_of(&h.ui, key("page/name")), Some((0, None)));
    // Typed keys never reach the app's shortcuts; Ctrl chords it does not use do.
    h.ui.drain_unhandled_keys().for_each(drop);
    h.ui.push_input(InputEvent::Key { chord: "k".parse().expect("chord"), pressed: true });
    h.ui.push_input(InputEvent::Key { chord: "Ctrl+T".parse().expect("chord"), pressed: true });
    h.frame();
    let left: Vec<_> = h.ui.drain_unhandled_keys().collect();
    assert_eq!(left, ["Ctrl+T".parse().expect("chord")]);
}

#[test]
fn secure_field_shows_bullets_and_never_copies() {
    let mut h = Harness::new(GlassStyle::Flat, Scheme::Light);
    h.ui.set_clipboard_text("before");
    let pw = h.rect("page/password");
    h.click(pw.center());
    h.type_text("secret");
    assert_eq!(h.model.password, "secret");
    let texts = h.texts_in(pw);
    assert!(texts.iter().any(|(t, _)| t == "\u{2022}".repeat(6).as_str()), "{texts:?}");
    assert!(!texts.iter().any(|(t, _)| t.contains("secret")));
    h.key("Ctrl+A");
    h.key("Ctrl+C");
    h.key("Ctrl+X");
    assert_eq!(h.ui.clipboard_text().as_deref(), Some("before"));
    assert_eq!(h.model.password, "secret", "cut does nothing either");
}

#[test]
fn ime_composition_shows_underlined_then_commits() {
    let mut h = Harness::new(GlassStyle::Flat, Scheme::Light);
    let name = h.rect("page/name");
    h.click(name.center());
    h.type_text("Tokyo ");
    // As winit delivers it on Wayland: preedit updates, an empty preedit, then the commit.
    h.ui.push_input(InputEvent::Preedit { text: "とうきょう".into(), cursor: Some((15, 15)) });
    h.frames(2);
    assert_eq!(h.model.name, "Tokyo ", "the composition is not text yet");
    let pre = preedit_of(&h.ui, key("page/name")).expect("composing");
    assert_eq!(pre.text, "とうきょう");
    assert!(h.texts_in(name).iter().any(|(t, _)| t == "Tokyo とうきょう"));
    let underline = h.rect("page/name/area/preedit");
    assert!(underline.w > 20.0 && underline.h > 0.0, "{underline:?}");
    h.ui.push_input(InputEvent::Preedit { text: String::new(), cursor: None });
    h.ui.push_input(InputEvent::Text("東京".into()));
    h.frames(2);
    assert_eq!(h.model.name, "Tokyo 東京");
    assert!(preedit_of(&h.ui, key("page/name")).is_none());
    assert!(!h.built("page/name/area/preedit"));
    // Composing over a selection replaces it.
    h.key("Ctrl+A");
    h.ui.push_input(InputEvent::Preedit { text: "か".into(), cursor: Some((3, 3)) });
    h.frames(2);
    assert_eq!(h.model.name, "");
}

#[test]
fn search_field_clear_button_empties_and_keeps_focus() {
    let mut h = Harness::new(GlassStyle::Flat, Scheme::Light);
    let q = h.rect("page/query");
    h.click(q.center());
    h.type_text("tabs");
    let clear = h.rect("page/query/clear");
    let size = h.ui.theme().theme.controls.text_field.search.clear_size;
    assert_eq!((clear.w, clear.h), (size, size));
    h.click(clear.center());
    assert_eq!(h.model.query, "");
    assert_eq!(h.ui.focused(), Some(key("page/query")));
    assert!(!h.built("page/query/clear"));
}

#[test]
fn a_press_elsewhere_blurs_the_address_field_and_restores_the_url() {
    let mut h = Harness::new(GlassStyle::Liquid, Scheme::Light);
    let field = h.rect("page/address");
    h.click(field.center());
    h.type_text("rust lang");
    assert_eq!(h.ui.focused(), Some(key("page/address")));
    // Inside the field keeps focus.
    let inside = [field.x + 0.5 * field.w, field.center()[1]];
    h.click(inside);
    assert_eq!(h.ui.focused(), Some(key("page/address")), "a press inside keeps focus");
    // Empty space.
    h.click([650.0, 280.0]);
    assert!(h.ui.focused().is_none(), "empty space blurs");
    assert_eq!(h.model.address, URL, "the URL is back, nothing committed");
    assert!(h.msgs.is_empty(), "nothing committed: {:?}", h.msgs);
    assert!(h.built("page/address/centre/domain"), "idle again");
}

#[test]
fn a_press_on_another_widget_or_with_another_button_blurs_a_search_field() {
    let mut h = Harness::new(GlassStyle::Flat, Scheme::Light);
    let q = h.rect("page/query");
    h.click(q.center());
    assert_eq!(h.ui.focused(), Some(key("page/query")));
    // Another text field takes the focus.
    let name = h.rect("page/name");
    h.click(name.center());
    assert_eq!(h.ui.focused(), Some(key("page/name")));
    // A right press on empty space blurs too.
    h.ui.push_input(InputEvent::PointerMoved([650.0, 280.0]));
    h.ui.push_input(InputEvent::PointerButton { button: PointerButton::Secondary, pressed: true });
    h.frames(2);
    assert!(h.ui.focused().is_none());
    // A press on a non-clickable area (the page column's padding) blurs as well.
    h.click(q.center());
    assert_eq!(h.ui.focused(), Some(key("page/query")));
    h.click([2.0, 2.0]);
    assert!(h.ui.focused().is_none());
}

#[test]
fn the_window_losing_focus_blurs_the_field() {
    let mut h = Harness::new(GlassStyle::Flat, Scheme::Light);
    let q = h.rect("page/query");
    h.click(q.center());
    assert_eq!(h.ui.focused(), Some(key("page/query")));
    h.ui.push_input(InputEvent::WindowFocused(false));
    h.frames(2);
    assert!(h.ui.focused().is_none());
}

#[test]
fn escape_and_tab_still_move_focus_as_before() {
    let mut h = Harness::new(GlassStyle::Flat, Scheme::Light);
    let q = h.rect("page/query");
    h.click(q.center());
    h.key("Escape");
    assert!(h.ui.focused().is_none(), "Esc blurs");
    h.click(q.center());
    h.key("Tab");
    assert_ne!(h.ui.focused(), Some(key("page/query")), "Tab moves on");
}

#[test]
fn the_caret_blinks_after_a_pause_and_wakes_the_ui() {
    let mut h = Harness::new(GlassStyle::Flat, Scheme::Light);
    let name = h.rect("page/name");
    h.click(name.center());
    let tokens = h.ui.theme().theme.controls.text_field.clone();
    h.type_text("x");
    assert!(h.built("page/name/area/caret"), "solid right after typing");
    let wake = h.ui.next_wake().expect("a blink timer");
    assert!(wake > h.time, "{wake}");
    // Into the off half of the first blink.
    let off = tokens.caret_blink_delay + 0.6 * tokens.caret_blink_period;
    let frames = (off / DT).ceil() as usize;
    h.frames(frames);
    assert!(!h.built("page/name/area/caret"), "off");
    h.frames((0.5 * tokens.caret_blink_period / DT).ceil() as usize);
    assert!(h.built("page/name/area/caret"), "on again");
}

// ---------------------------------------------------------------------------------------------
// GPU

struct Capture {
    width: u32,
    rgba: Vec<u8>,
}

impl Capture {
    fn px(&self, x: f32, y: f32) -> [i32; 3] {
        let (x, y) = ((x * SCALE) as u32, (y * SCALE) as u32);
        let i = (4 * (y * self.width + x)) as usize;
        [i32::from(self.rgba[i]), i32::from(self.rgba[i + 1]), i32::from(self.rgba[i + 2])]
    }
}

fn capture_focused() -> Option<(Capture, Rect, KitTheme)> {
    let gpu = HeadlessGpu::new()?;
    let theme = theme(GlassStyle::Flat, Scheme::Light);
    let text = SharedText::new(TextEngine::bundled());
    text.borrow_mut().set_theme(&theme);
    let mut h = Harness::new(GlassStyle::Flat, Scheme::Light);
    h.ui.set_text_measure(Box::new(text.clone()));
    h.frames(2);
    let field = h.rect("page/address");
    h.click(field.center());
    let mut compositor = KitCompositor::new(&gpu.device, &gpu.queue);
    let params = glass_params(h.ui.theme(), SCALE);
    let frame = KitFrame { list: h.ui.draw_list(), pages: &[], pages_changed: false, glass: Some(&params) };
    compositor.render(frame, &mut text.borrow_mut());
    let _ = gpu.device.poll(wgpu::PollType::wait_indefinitely());
    let (width, _, rgba) = compositor.read_back()?;
    Some((Capture { width, rgba }, field, theme))
}

#[test]
fn focused_address_field_pixels() {
    let Some((c, field, theme)) = capture_focused() else {
        eprintln!("no GPU adapter: skipped");
        return;
    };
    let ring = &theme.theme.controls.focus_ring;
    let blue = |p: [i32; 3]| p[2] - p[0] > 60;
    // Down the field's centre line: the ring sits gap … gap + width outside the capsule.
    let x = field.center()[0];
    let ring_mid = field.y - ring.gap - 0.5 * ring.width;
    assert!(blue(c.px(x, ring_mid)), "ring at {ring_mid}: {:?}", c.px(x, ring_mid));
    assert!(!blue(c.px(x, field.y - ring.gap - ring.width - 1.0)), "nothing outside the ring");
    assert!(!blue(c.px(x, field.y + 2.0)), "the capsule inside is not the ring");
    // The selection behind the URL: a light accent wash, not the ring's blue.
    let cell = theme.layout.toolbar_cell_width;
    let sel = c.px(field.x + cell + 3.0, field.center()[1] - 6.0);
    assert!(sel[2] > sel[0] + 20 && sel[0] > 120, "selection wash {sel:?}");
}
