//! Site permissions on the kit (E8; Safari's permission popover): the prompt under the address
//! field ("discord.com wants to use your microphone" with Don't Allow / Allow, Allow While
//! Visiting for microphone and camera), the screen picker (cards of the screens and windows to
//! share, the sound row), and the popover of the recording indicator in the address field (what
//! the tab records, with Stop buttons).
//!
//! The prompt is a popover that stays until it is answered: a click on the page leaves it open,
//! Esc dismisses it (the page hears "dismissed"). The capture popover is an ordinary popover.

use axion_engine::PermissionKind;
use axion_i18n::tr;
use axion_kit::{Align, ColorRole, ControlSize, Corner, Icon, Ink, PaintOp, Response, TextRole, Ui, Weight};

use super::{Browser, Msg as ScreenMsg, WindowView};
use crate::permission_prompt::{CAPTURE_KINDS, CaptureAction, capture_icon, kind_icon};
use crate::permissions::{Capture, Choice, kind_request, offers_visit};

/// What the prompt and the capture popover send.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Msg {
    Answer(Choice),
    /// The picker's card `i`.
    Source(usize),
    /// The picker's sound row.
    Audio,
    Capture(CaptureAction),
    CaptureClosed,
}

/// A source card of the screen picker.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Source {
    pub name: String,
    pub screen: bool,
    /// Its thumbnail's kit image.
    pub image: Option<u64>,
}

/// The screen picker as shown.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct PickerState {
    pub sources: Vec<Source>,
    pub selected: usize,
    pub audio_asked: bool,
    pub audio: bool,
    /// Thumbnail size (pt).
    pub thumbnail: (f32, f32),
}

/// The prompt as shown.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Prompt {
    pub host: String,
    pub kinds: Vec<PermissionKind>,
    pub private: bool,
    /// The desktop asks which screen to share after Allow.
    pub desktop_picker: bool,
    pub picker: Option<PickerState>,
}

/// What the permission popovers show.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct State {
    pub prompt: Option<Prompt>,
    /// The capture popover: the tab's host and what it records, and the indicator's key path.
    pub capture: Option<(String, Capture, String)>,
}

/// The kit image id of thumbnail `i` of the picker of request `id`.
fn thumbnail_id(request: u64, i: usize) -> u64 {
    0x7E1C_0000_0000_0000 ^ (request << 8) ^ i as u64
}

/// The address field's indicator button, where it was built.
fn indicator_path(b: &Browser) -> Option<String> {
    let ui = b.kit.ui_ref();
    super::popovers::button_paths(ui, "capture").into_iter().find(|p| {
        let key = Ui::<ScreenMsg>::key_for(p);
        ui.key_path(key).is_some() && ui.rect_of(key).is_some_and(|r| r.w > 0.0)
    })
}

pub(crate) fn state(b: &Browser) -> State {
    let p = &b.permissions.prompt;
    let prompt = p.request().map(|r| {
        let host = crate::url::display_host(&r.origin);
        Prompt {
            host: if host.is_empty() { r.origin.clone() } else { host },
            kinds: r.kinds.clone(),
            private: r.private,
            desktop_picker: p.desktop_picker(),
            picker: p.picker().map(|picker| PickerState {
                sources: picker
                    .data
                    .sources
                    .iter()
                    .enumerate()
                    .map(|(i, s)| Source {
                        name: s.name.clone(),
                        screen: s.screen,
                        image: s.image.as_ref().map(|_| thumbnail_id(r.id.0, i)),
                    })
                    .collect(),
                selected: picker.selected,
                audio_asked: picker.data.audio_asked,
                audio: picker.audio,
                thumbnail: picker.data.thumbnail,
            }),
        }
    });
    let capture = b.permissions.capture.view().and_then(|view| {
        let tab = find_tab_of(b, view)?;
        let capture = tab.1;
        Some((tab.0, capture, indicator_path(b)?))
    });
    State { prompt, capture }
}

/// The host and capture of tab `view`.
fn find_tab_of(b: &Browser, view: axion_engine::ViewId) -> Option<(String, Capture)> {
    let tab = super::find_tab(&b.tabs, &b.parked, view)?;
    Some((crate::url::display_host(&tab.url), tab.capture))
}

/// Registers the picker's thumbnails with the kit.
pub(crate) fn register_images(b: &mut Browser) {
    let Some(request) = b.permissions.prompt.request().map(|r| r.id.0) else { return };
    let views: Vec<(u64, wgpu::TextureView)> = b
        .permissions
        .prompt
        .picker()
        .map(|p| {
            p.data
                .sources
                .iter()
                .enumerate()
                .filter_map(|(i, s)| {
                    s.image.as_ref().map(|(view, _)| (thumbnail_id(request, i), view.clone()))
                })
                .collect()
        })
        .unwrap_or_default();
    for (id, view) in views {
        if b.permissions.images.insert(id) {
            let srgb = view.texture().format().is_srgb();
            b.kit.set_image(id, view, srgb);
        }
    }
}

fn send(msg: Msg) -> ScreenMsg {
    ScreenMsg::Permission(msg)
}

/// The prompt's and the capture popover's keys.
pub(crate) const PROMPT: &str = "permission-prompt";
pub(crate) const CAPTURE: &str = "capture-popover";

pub(crate) fn view(ui: &mut Ui<ScreenMsg>, s: &State, _window: &WindowView) {
    if let Some(prompt) = &s.prompt {
        let anchor = Ui::<ScreenMsg>::key_for(super::toolbar::ADDRESS);
        if ui.rect_of(anchor).is_some() {
            let anchor = Response { key: anchor, ..Response::default() };
            let mut open = true;
            ui.popover_sticky(PROMPT, &mut open, &anchor, |ui| match &prompt.picker {
                Some(picker) => picker_content(ui, prompt, picker),
                None => prompt_content(ui, prompt),
            });
            if !open {
                ui.send(send(Msg::Answer(Choice::Dismiss)));
            }
        }
    }
    if let Some((host, capture, path)) = &s.capture {
        let anchor = Response { key: Ui::<ScreenMsg>::key_for(path), ..Response::default() };
        let mut open = true;
        ui.popover(CAPTURE, &mut open, &anchor, |ui| capture_content(ui, host, *capture));
        if !open {
            ui.send(send(Msg::CaptureClosed));
        }
    }
}

/// A symbol of `size` pt in `ink`.
fn glyph(ui: &mut Ui<ScreenMsg>, key: &'static str, icon: Icon, size: f32, ink: Ink) {
    let n = ui.element(key).width(size).height(size).shrink(0.0).node();
    ui.paint(n, PaintOp::Icon { icon, weight: Weight::Regular, size, color: ink });
}

/// The head: a symbol, the site and what it asks.
fn head(ui: &mut Ui<ScreenMsg>, icon: Icon, ink: Ink, host: &str, asks: &str) {
    let size = ui.theme().theme.controls.dialogs.prompt_glyph;
    let gap = ui.theme().theme.controls.dialogs.line_gap * 2.0;
    ui.row("head", |ui| {
        glyph(ui, "symbol", icon, size, ink);
        ui.column("titles", |ui| {
            ui.label(host).text_role(TextRole::Headline).shrink(1.0);
            ui.label(asks).text_role(TextRole::Subheadline).secondary().shrink(1.0);
        })
        .grow(1.0)
        .shrink(1.0)
        .min_width(0.0);
    })
    .gap(gap)
    .align(Align::Center);
}

/// A note in secondary small text.
fn note(ui: &mut Ui<ScreenMsg>, text: &str) {
    ui.label(text).text_role(TextRole::Subheadline).secondary().shrink(1.0);
}

/// The column holding a popover's content.
fn content(ui: &mut Ui<ScreenMsg>, width: f32, children: impl FnOnce(&mut Ui<ScreenMsg>)) {
    let gap = ui.theme().theme.controls.dialogs.gap;
    ui.column("content", children).width(width).gap(gap).align(Align::Stretch);
}

/// A row of buttons at the right, `primary` the default one.
fn buttons(ui: &mut Ui<ScreenMsg>, key: &'static str, items: &[(&str, Choice, bool)]) {
    let gap = ui.theme().theme.controls.dialogs.line_gap;
    ui.row(key, |ui| {
        ui.spacer();
        for (i, (text, choice, primary)) in items.iter().enumerate() {
            let mut b = ui.button(("button", i)).label(text);
            if *primary {
                b = b.default_button();
            }
            b.on_click(send(Msg::Answer(*choice)));
        }
    })
    .gap(gap)
    .align(Align::Center);
}

fn prompt_content(ui: &mut Ui<ScreenMsg>, p: &Prompt) {
    let d = ui.theme().theme.controls.dialogs.clone();
    let screen = p.kinds.contains(&PermissionKind::ScreenShare);
    let first = p.kinds.first().copied().unwrap_or(PermissionKind::Microphone);
    content(ui, d.prompt_width, |ui| {
        head(ui, kind_icon(first), ColorRole::Accent.into(), &p.host, tr("wants to:"));
        ui.column("kinds", |ui| {
            for (i, &kind) in p.kinds.iter().enumerate() {
                // A shared screen's sound is said in the screen's line.
                if kind == PermissionKind::ScreenAudio && screen {
                    continue;
                }
                let text = if kind == PermissionKind::ScreenShare
                    && p.kinds.contains(&PermissionKind::ScreenAudio)
                {
                    tr("Share your screen and its sound")
                } else {
                    tr(kind_request(kind))
                };
                ui.row(("kind", i), |ui| {
                    glyph(ui, "symbol", kind_icon(kind), d.kind_glyph, ColorRole::SecondaryLabel.into());
                    ui.label(text).shrink(1.0);
                })
                .gap(d.line_gap * 2.0)
                .align(Align::Center);
            }
        })
        .gap(d.line_gap);
        let text = if screen {
            Some(if p.desktop_picker {
                tr("Your desktop asks next which screen or window to share.")
            } else {
                tr("The whole screen is shared, including other windows.")
            })
        } else if p.private {
            Some(tr("Decisions in private tabs are forgotten when Axion quits."))
        } else {
            None
        };
        if let Some(text) = text {
            note(ui, text);
        }
        if screen {
            buttons(
                ui,
                "buttons",
                &[(tr("Don't Allow"), Choice::Block, false), (tr("Share"), Choice::Allow, true)],
            );
        } else if offers_visit(&p.kinds) {
            buttons(ui, "visit", &[(tr("Allow While Visiting"), Choice::AllowWhileVisiting, true)]);
            buttons(
                ui,
                "buttons",
                &[(tr("Don't Allow"), Choice::Block, false), (tr("Always Allow"), Choice::Allow, false)],
            );
        } else {
            buttons(
                ui,
                "buttons",
                &[(tr("Don't Allow"), Choice::Block, false), (tr("Allow"), Choice::Allow, true)],
            );
        }
    });
}

fn picker_content(ui: &mut Ui<ScreenMsg>, p: &Prompt, picker: &PickerState) {
    let d = ui.theme().theme.controls.dialogs.clone();
    let columns = d.picker_columns.max(1) as usize;
    let (tw, th) = picker.thumbnail;
    let card = tw + 2.0 * d.picker_card_padding;
    let width = columns as f32 * card + (columns as f32 - 1.0) * d.line_gap;
    content(ui, width, |ui| {
        head(ui, Icon::Screen, ColorRole::Accent.into(), &p.host, tr("wants to share a screen or window:"));
        if picker.sources.is_empty() {
            note(ui, tr("No screens or windows to share were found."));
        }
        for (r, chunk) in picker.sources.chunks(columns).enumerate() {
            ui.row(("cards", r), |ui| {
                for (c, source) in chunk.iter().enumerate() {
                    let i = r * columns + c;
                    let selected = i == picker.selected;
                    let mut b = ui
                        .column(("card", i), |ui| {
                            let mut t = ui
                                .element("thumb")
                                .width(tw)
                                .height(th)
                                .corner(Corner::Radius(d.picker_thumb_radius));
                            let n = t.node();
                            match source.image {
                                Some(id) => t.ui().paint(n, PaintOp::Image { id, opacity: 1.0 }),
                                None => {
                                    t.ui().paint(
                                        n,
                                        PaintOp::Fill { color: ColorRole::Fill2.into(), inset: 0.0 },
                                    );
                                    let icon = if source.screen { Icon::Screen } else { Icon::Globe };
                                    let size = d.prompt_glyph;
                                    let ink = ColorRole::SecondaryLabel.into();
                                    t.ui().paint(
                                        n,
                                        PaintOp::Icon { icon, weight: Weight::Regular, size, color: ink },
                                    );
                                }
                            }
                            drop(t);
                            ui.row("name", |ui| {
                                if selected {
                                    glyph(ui, "check", Icon::Check, d.kind_glyph, ColorRole::Accent.into());
                                }
                                ui.label(&source.name).text_role(TextRole::Subheadline).shrink(1.0);
                            })
                            .gap(d.line_gap)
                            .align(Align::Center)
                            .min_width(0.0)
                            .clip();
                        })
                        .width(card)
                        .padding(d.picker_card_padding)
                        .gap(d.line_gap)
                        .corner(Corner::Radius(d.picker_thumb_radius + d.picker_card_padding))
                        .sense(axion_kit::Sense::CLICK);
                    if selected {
                        b = b.fill(ColorRole::Fill2);
                    }
                    b.on_click(send(Msg::Source(i)));
                }
            })
            .gap(d.line_gap);
        }
        if picker.audio_asked && !picker.sources.is_empty() {
            let mut audio = picker.audio;
            ui.checkbox("sound", &mut audio, tr("Share the sound of your computer"));
            if audio != picker.audio {
                ui.send(send(Msg::Audio));
            }
        }
        let mut items = vec![(tr("Cancel"), Choice::Dismiss, false)];
        if !picker.sources.is_empty() {
            items.push((tr("Share"), Choice::Allow, true));
        }
        buttons(ui, "buttons", &items);
    });
}

fn capture_content(ui: &mut Ui<ScreenMsg>, host: &str, capture: Capture) {
    let d = ui.theme().theme.controls.dialogs.clone();
    content(ui, d.prompt_width, |ui| {
        let (icon, color) =
            capture_icon(capture).unwrap_or((Icon::Microphone, crate::permission_prompt::MICROPHONE_COLOR));
        head(ui, icon, Ink::Rgba(axion_kit::rgba(color)), host, tr("is recording:"));
        let mut rows = 0;
        ui.list("kinds", |ui| {
            for (i, kind) in CAPTURE_KINDS.into_iter().enumerate() {
                let (on, name, color) = match kind {
                    PermissionKind::Microphone => {
                        (capture.microphone, tr("Microphone"), crate::permission_prompt::MICROPHONE_COLOR)
                    }
                    PermissionKind::Camera => {
                        (capture.camera, tr("Camera"), crate::permission_prompt::CAMERA_COLOR)
                    }
                    _ => (capture.screen, tr("Screen"), crate::permission_prompt::SCREEN_COLOR),
                };
                if !on {
                    continue;
                }
                rows += 1;
                ui.list_row(("kind", i), |ui| {
                    glyph(ui, "symbol", kind_icon(kind), d.kind_glyph, Ink::Rgba(axion_kit::rgba(color)));
                    ui.label(name).shrink(1.0);
                    ui.spacer();
                    ui.button("stop")
                        .label(tr("Stop"))
                        .size(ControlSize::Small)
                        .destructive()
                        .on_click(send(Msg::Capture(CaptureAction::Stop(kind))));
                });
            }
        });
        if rows > 1 {
            ui.row("all", |ui| {
                ui.spacer();
                ui.button("stop-all")
                    .label(tr("Stop All"))
                    .destructive()
                    .default_button()
                    .on_click(send(Msg::Capture(CaptureAction::StopAll)));
            });
        }
    });
}

impl Browser {
    pub(super) fn permission_message(&mut self, msg: Msg) {
        match msg {
            Msg::Answer(choice) => self.answer_permission_prompt(choice),
            Msg::Source(i) => self.permissions.prompt.select_source(i),
            Msg::Audio => self.permissions.prompt.toggle_audio(),
            Msg::Capture(action) => self.capture_action(action),
            Msg::CaptureClosed => self.permissions.capture.close(),
        }
        self.kit.invalidate();
        self.idle_redraw_at = None;
    }
}

#[cfg(test)]
mod tests {
    use axion_config::Config;
    use axion_kit::controls::window_buttons::WindowButtonColors;
    use axion_kit::{FrameInfo, InputEvent, KitTheme, PointerButton};
    use glam::Vec2;

    use super::*;

    fn build(ui: &mut Ui<ScreenMsg>, s: &State, w: &WindowView) {
        ui.row("toolbar", |ui| {
            ui.row("content", |ui| {
                ui.element("address").width(400.0).height(36.0);
            })
            .padding(200.0);
        });
        view(ui, s, w);
    }

    /// The microphone prompt hangs under the address field with Allow While Visiting; a click
    /// outside leaves it open, Esc dismisses it.
    #[test]
    fn the_prompt_stays_until_answered() {
        let config = Config::default();
        let mut ui: Ui<ScreenMsg> = Ui::new(KitTheme::from_config(&config, axion_config::Scheme::Light));
        let w = WindowView {
            size: Vec2::new(1000.0, 700.0),
            fullscreen: false,
            button_colors: WindowButtonColors::from_config(&config.window),
        };
        let s = State {
            prompt: Some(Prompt {
                host: "meet.example".into(),
                kinds: vec![PermissionKind::Microphone, PermissionKind::Camera],
                private: false,
                desktop_picker: false,
                picker: None,
            }),
            capture: None,
        };
        let info = |t: f32| FrameInfo { viewport: [1000.0, 700.0], scale: 1.0, time: t };
        for t in [0.0, 0.1, 0.3, 1.0] {
            ui.frame(info(t), |ui| build(ui, &s, &w));
        }
        let paths = ui.key_paths();
        assert!(paths.iter().any(|p| p.ends_with("visit/button-0")), "{paths:?}");
        // A click far outside.
        ui.push_input(InputEvent::PointerMoved([900.0, 650.0]));
        for pressed in [true, false] {
            ui.push_input(InputEvent::PointerButton { button: PointerButton::Primary, pressed });
        }
        ui.frame(info(1.1), |ui| build(ui, &s, &w));
        assert!(ui.drain_messages().next().is_none(), "a click outside does not answer");
        for pressed in [true, false] {
            ui.push_input(InputEvent::Key { chord: "Escape".parse().expect("chord"), pressed });
        }
        ui.frame(info(1.2), |ui| build(ui, &s, &w));
        let messages: Vec<_> = ui.drain_messages().collect();
        assert!(messages.contains(&send(Msg::Answer(Choice::Dismiss))), "{messages:?}");
    }
}
