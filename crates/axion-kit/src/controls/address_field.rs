//! The address field: Safari's Smart Search field (spec §4.2, safari-chrome §3). (WP-C4)
//!
//! ```ignore
//! ui.address_field("address", &mut view.address_text)
//!     .url(&tab.url)
//!     .placeholder(tr("Search or enter website name"))
//!     .progress(tab.loading)                      // None when loaded
//!     .translate(tab.translatable)
//!     .on_submit(Msg::Go)
//!     .on_page_menu(Msg::PageMenu)
//!     .on_reload(Msg::Reload)
//!     .on_stop(Msg::Stop)
//!     .suggestions(|ui| suggestions(ui, view))    // built under the field while editing
//!     .grow(1.0);
//! ```
//!
//! A glass capsule (`layout.capsule_height`, chrome level). Its states:
//!
//! - **Idle:** the page-menu button at the left (the Reader button before it while Reader is
//!   offered), the **domain centred on the field** (no scheme, no `www.`), Translate (when
//!   offered) and Reload at the right. Without a URL: a magnifier and the placeholder, centred.
//!   `.idle_text(..)` shows other text in place of the domain (the words of a search).
//!   `.not_secure(label)` puts a warning and the label before the domain.
//! - **Hover:** no shine (a field, `Builder::no_shine`): the glass keeps its plain rim.
//! - **Loading:** a thin accent line along the bottom grows with the progress; Stop replaces
//!   Reload.
//! - **Focus** (a click, Tab, or `ui.set_focus`): the full URL, left aligned after a magnifier,
//!   **all selected**; the accent focus ring; a clear button once the text differs from the
//!   URL. The width never changes. Return pushes `on_submit` (the typed text is in the bound
//!   `String`) and ends editing; Esc or a click elsewhere ends it too and puts the URL back.
//!
//! The bound `String` is the text being edited: the field writes the URL into it when editing
//! starts and when it ends. `.suggestions(..)` builds a glass panel under the field, as wide as
//! it, while it is edited (the suggestions attach point); a press inside the panel keeps it
//! up until the press is released, so its rows get their clicks.

use axion_icons::{Icon, Weight};
use taffy::{AlignItems, Dimension, FlexDirection, JustifyContent, LengthPercentageAuto, Position};

use crate::controls::common::{glass_feedback, interaction};
use crate::controls::editor::{self, FieldConfig};
use crate::controls::search_field::clear_button;
use crate::draw::Level;
use crate::key::IntoKey;
use crate::node::{Corner, GlassSpec, Ink, NodeId, PaintOp, Role, Sense, TextAlign};
use crate::response::{Builder, Response, Widget};
use crate::theme::{ColorRole, TextRole};
use crate::ui::{CursorShape, Ui};

/// The tooltips of the field's own buttons (the kit has no strings of its own).
#[derive(Clone, Copy, Debug, Default)]
pub struct AddressTips<'a> {
    pub reader: &'a str,
    pub page_menu: &'a str,
    pub translate: &'a str,
    pub reload: &'a str,
    pub stop: &'a str,
}

/// The microphone button: (listening, tooltip range, click).
pub(crate) type VoiceButton<M> = (bool, Option<(u32, u32)>, Option<M>);
/// Builds the suggestions panel's rows.
type Suggestions<'a, M> = Box<dyn FnOnce(&mut Ui<M>) + 'a>;
/// Builds extra cells at the right end (indicators); returns how many it built.
type Trailing<'a, M> = Box<dyn FnOnce(&mut Ui<M>) -> usize + 'a>;

/// The address field (see [`Ui::address_field`]).
pub struct AddressField<'a, M> {
    text: &'a mut String,
    url: Option<(u32, u32)>,
    placeholder: Option<(u32, u32)>,
    not_secure: Option<(u32, u32)>,
    progress: Option<f32>,
    reader: Option<bool>,
    translate: bool,
    distractions_hidden: bool,
    on_submit: Option<M>,
    on_page_menu: Option<M>,
    on_reload: Option<M>,
    on_stop: Option<M>,
    on_reader: Option<M>,
    on_translate: Option<M>,
    suggestions: Option<Suggestions<'a, M>>,
    trailing: Option<Trailing<'a, M>>,
    favicon: Option<u64>,
    idle_text: Option<(u32, u32)>,
    /// Reader, page menu, Translate, Reload, Stop.
    tips: [Option<(u32, u32)>; 5],
    /// The microphone button shown while editing: (listening, tooltip, click).
    voice: Option<VoiceButton<M>>,
}

impl<M> Ui<M> {
    /// The address (Smart Search) field editing `text`; see the module docs.
    pub fn address_field<'a>(
        &mut self,
        key: impl IntoKey,
        text: &'a mut String,
    ) -> Builder<'_, M, AddressField<'a, M>> {
        let node = self.add_node(&key);
        let n = self.node_mut(node);
        n.sense |= Sense::TEXT | Sense::DRAG;
        n.role = Role::TextInput;
        n.corner = Corner::Capsule;
        n.glass = Some(GlassSpec::new(1));
        // A field: its glass keeps the plain rim on hover, no shine.
        n.no_shine = true;
        let widget = AddressField {
            text,
            url: None,
            placeholder: None,
            not_secure: None,
            progress: None,
            reader: None,
            translate: false,
            distractions_hidden: false,
            on_submit: None,
            on_page_menu: None,
            on_reload: None,
            on_stop: None,
            on_reader: None,
            on_translate: None,
            suggestions: None,
            trailing: None,
            favicon: None,
            idle_text: None,
            tips: [None; 5],
            voice: None,
        };
        Builder::new(self, node, widget)
    }
}

impl<'a, M> Builder<'_, M, AddressField<'a, M>> {
    /// The page's address (empty: the start page).
    pub fn url(mut self, url: &str) -> Self {
        let range = self.ui().push_text(url);
        self.widget_mut().url = Some(range);
        self
    }

    /// Grey text of the start page and of an empty field.
    pub fn placeholder(mut self, text: &str) -> Self {
        let range = self.ui().push_text(text);
        self.widget_mut().placeholder = Some(range);
        self
    }

    /// An insecure page: a warning and `label` ("Not Secure") before the domain.
    pub fn not_secure(mut self, label: &str) -> Self {
        let range = self.ui().push_text(label);
        self.widget_mut().not_secure = Some(range);
        self
    }

    /// Loading progress (0–1), or `None` when the page has loaded.
    pub fn progress(mut self, progress: Option<f32>) -> Self {
        self.widget_mut().progress = progress.map(|p| p.clamp(0.0, 1.0));
        self
    }

    /// The Reader button, active or only offered.
    pub fn reader(mut self, active: bool) -> Self {
        self.widget_mut().reader = Some(active);
        self
    }

    /// The Translate button (translatable pages).
    pub fn translate(mut self, offered: bool) -> Self {
        self.widget_mut().translate = offered;
        self
    }

    /// The struck-through eye of hidden distracting items.
    pub fn distractions_hidden(mut self, hidden: bool) -> Self {
        self.widget_mut().distractions_hidden = hidden;
        self
    }

    /// Pushes `msg` when Return is pressed; the typed text is in the bound `String`.
    pub fn on_submit(mut self, msg: M) -> Self {
        self.widget_mut().on_submit = Some(msg);
        self
    }

    pub fn on_page_menu(mut self, msg: M) -> Self {
        self.widget_mut().on_page_menu = Some(msg);
        self
    }

    pub fn on_reload(mut self, msg: M) -> Self {
        self.widget_mut().on_reload = Some(msg);
        self
    }

    pub fn on_stop(mut self, msg: M) -> Self {
        self.widget_mut().on_stop = Some(msg);
        self
    }

    pub fn on_reader(mut self, msg: M) -> Self {
        self.widget_mut().on_reader = Some(msg);
        self
    }

    pub fn on_translate(mut self, msg: M) -> Self {
        self.widget_mut().on_translate = Some(msg);
        self
    }

    /// Extra cells at the idle field's right end, before Translate and Reload (indicators such
    /// as a speaker); `cells` returns how many it built, so the domain stays centred.
    pub fn trailing(mut self, cells: impl FnOnce(&mut Ui<M>) -> usize + 'a) -> Self {
        self.widget_mut().trailing = Some(Box::new(cells));
        self
    }

    /// The site's icon before the idle domain (an image registered with the compositor), as
    /// in Safari's compact tab bar.
    pub fn favicon(mut self, image: Option<u64>) -> Self {
        self.widget_mut().favicon = image;
        self
    }

    /// What the idle field shows in place of the domain (a search results page: the search
    /// words). Editing still starts with the full URL.
    pub fn idle_text(mut self, text: Option<&str>) -> Self {
        let range = text.filter(|t| !t.is_empty()).map(|t| self.ui().push_text(t));
        self.widget_mut().idle_text = range;
        self
    }

    /// A microphone button at the right end of the field while it is edited (voice search);
    /// while `listening` it is accent coloured and pulses.
    pub fn voice(mut self, listening: bool, tip: &str, msg: M) -> Self {
        let tip = (!tip.is_empty()).then(|| self.ui().push_text(tip));
        self.widget_mut().voice = Some((listening, tip, Some(msg)));
        self
    }

    /// The tooltips of the field's buttons.
    pub fn tooltips(mut self, tips: AddressTips<'_>) -> Self {
        let texts = [tips.reader, tips.page_menu, tips.translate, tips.reload, tips.stop];
        let ranges = texts.map(|t| (!t.is_empty()).then(|| self.ui().push_text(t)));
        self.widget_mut().tips = ranges;
        self
    }

    /// Rows of the suggestions panel shown under the field while it is edited.
    pub fn suggestions(mut self, rows: impl FnOnce(&mut Ui<M>) + 'a) -> Self {
        self.widget_mut().suggestions = Some(Box::new(rows));
        self
    }
}

/// The host of `url` as the idle field shows it: no scheme, user, port, path or `www.`.
/// Text that is no `scheme://` address comes back as it is (`about:blank`).
pub fn display_host(url: &str) -> &str {
    let Some((_, rest)) = url.split_once("://") else { return url };
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let authority = &rest[..end];
    let host = authority.rsplit_once('@').map_or(authority, |(_, h)| h);
    let host = if host.starts_with('[') {
        // An IPv6 literal keeps its colons.
        host.find(']').map_or(host, |i| &host[..=i])
    } else {
        host.split_once(':').map_or(host, |(h, _)| h)
    };
    let host = host.strip_prefix("www.").unwrap_or(host);
    if host.is_empty() { url } else { host }
}

/// What a button inside the field does; `tip` is its tooltip (a range of the frame's text).
fn cell<M>(ui: &mut Ui<M>, key: &'static str, icon: Icon, msg: Option<M>, tip: Option<(u32, u32)>) {
    let tip = tip.map(|(a, b)| ui.arena.text(a, b).to_owned());
    let b = ui.toolbar_button(key, icon);
    let b = match &tip {
        Some(text) => b.tooltip(text),
        None => b.no_tooltip(),
    };
    match msg {
        Some(msg) => drop(b.on_click(msg)),
        None => drop(b),
    }
}

/// The microphone button of the edited field.
pub(crate) fn voice_cell<M>(
    ui: &mut Ui<M>,
    field: NodeId,
    listening: bool,
    tip: Option<(u32, u32)>,
    msg: Option<M>,
) {
    let tip = tip.map(|(a, b)| ui.arena.text(a, b).to_owned());
    let ink = if listening {
        // A slow pulse, so it is clear that the microphone is open.
        ui.mark_animating();
        let phase = (ui.time() * std::f32::consts::TAU / 1.2).sin();
        Ink::from(ColorRole::Accent).opacity(0.65 + 0.35 * phase)
    } else {
        Ink::from(ColorRole::SecondaryLabel)
    };
    ui.with_parent(field, |ui| {
        let mut b = ui.toolbar_button("voice", Icon::Microphone).ink(ink);
        // Clicks only, no keyboard focus: the press must leave the field focused (and editing).
        let n = b.node();
        b.ui().node_mut(n).sense = Sense::CLICK;
        let b = match &tip {
            Some(text) => b.tooltip(text),
            None => b.no_tooltip(),
        };
        match msg {
            Some(msg) => drop(b.on_click(msg)),
            None => drop(b),
        }
    });
}

/// An icon in a box `width` wide (no input).
fn glyph<M>(ui: &mut Ui<M>, key: &'static str, icon: Icon, width: f32, color: ColorRole) {
    let size = ui.theme().theme.controls.toolbar.glyph_size;
    let n = ui.add_node(&key);
    let s = ui.style_mut(n);
    s.size = taffy::Size { width: Dimension::length(width), height: Dimension::percent(1.0) };
    s.flex_shrink = 0.0;
    ui.paint(n, PaintOp::Icon { icon, weight: Weight::Regular, size, color: color.into() });
}

impl<M> Widget<M> for AddressField<'_, M> {
    fn finish(&mut self, ui: &mut Ui<M>, node: NodeId, response: &mut Response) {
        let layout = ui.theme().layout.clone();
        let tokens = ui.theme().theme.controls.text_field.clone();
        let addr = tokens.address.clone();
        let (height, cell_w) = (layout.capsule_height, layout.toolbar_cell_width);
        let style = ui.style_mut(node);
        style.flex_direction = FlexDirection::Row;
        style.align_items = AlignItems::CENTER;
        style.position = Position::Relative;
        style.size.height = Dimension::length(height);
        style.min_size.width = LengthPercentageAuto::length(0.0);
        let look = interaction(ui, node);
        glass_feedback(ui, node, look);
        // Screen readers: named by the placeholder, the page's address (or the search) as the
        // value; while editing, the field's text replaces it (`editor::field`).
        {
            let (placeholder, shown) = (self.placeholder, self.idle_text.or(self.url));
            let a = ui.a11y_mut(node);
            if let Some(range) = placeholder {
                a.placeholder = Some(range);
                a.name = a.name.or(Some(range));
            }
            if let Some(range) = shown {
                a.value = Some(range);
            }
        }

        let key = response.key;
        let url = self.url.map(|(a, b)| ui.arena.text(a, b).to_owned()).unwrap_or_default();
        let focused = ui.focused() == Some(key) && response.enabled;
        let was = editor::was_editing(ui, node);
        let panel_key = key.child(&"suggestions");
        let holding = ui.input.press.is_some()
            && ui
                .pointer()
                .zip(ui.rect_of(panel_key))
                .is_some_and(|(p, r)| p[0] >= r.x && p[1] >= r.y && p[0] < r.right() && p[1] < r.bottom());

        if focused && !was && *self.text != url {
            // Editing starts with the page's address (all selected by the editor).
            self.text.clear();
            self.text.push_str(&url);
            ui.mark_changed();
        }

        let mut editing = focused;
        if focused {
            let edited = !self.text.is_empty() && *self.text != url;
            ui.with_parent(node, |ui| {
                glyph(ui, "magnifier", Icon::MagnifyingGlass, cell_w, ColorRole::SecondaryLabel)
            });
            let area = editor::text_area(ui, node);
            let right = if self.voice.is_some() {
                0.0
            } else if edited {
                0.5 * (height - tokens.search.clear_size)
            } else {
                addr.padding_x
            };
            editor::padding_x(ui, node, 0.0, right);
            let cfg = FieldConfig {
                vertical_to_app: true,
                secure: false,
                role: TextRole::Chrome,
                select_all_on_click: true,
                placeholder: self.placeholder,
                placeholder_color: ColorRole::SecondaryLabel,
                idle_align: TextAlign::Start,
                bullet: tokens.secure_bullet,
            };
            let events = editor::field(ui, node, area, response, self.text, &cfg);
            if edited && clear_button(ui, node, &tokens.search) {
                self.text.clear();
                ui.mark_changed();
                ui.set_focus(Some(key));
            }
            if let Some((listening, tip, msg)) = self.voice.take() {
                voice_cell(ui, node, listening, tip, msg);
            }
            if events.submitted {
                if let Some(msg) = self.on_submit.take() {
                    ui.send(msg);
                }
                ui.set_focus(None);
            }
        } else if was && holding {
            // A press in the suggestions keeps them until it is released.
            editing = true;
            self.idle(ui, node, &url, cell_w, response);
        } else {
            if editor::stop_editing(ui, node) && *self.text != url {
                self.text.clear();
                self.text.push_str(&url);
                ui.mark_changed();
            }
            self.idle(ui, node, &url, cell_w, response);
        }
        editor::focus_ring(ui, node, Corner::Capsule, focused);

        if let Some(p) = self.progress.filter(|_| !focused) {
            ui.with_parent(node, |ui| {
                let track = ui.add_node(&"progress");
                let s = ui.style_mut(track);
                s.position = Position::Absolute;
                s.inset.left = LengthPercentageAuto::length(addr.progress_inset);
                s.inset.right = LengthPercentageAuto::length(addr.progress_inset);
                s.inset.bottom = LengthPercentageAuto::length(0.0);
                s.size.height = Dimension::length(addr.progress_height);
                ui.with_parent(track, |ui| {
                    let bar = ui.add_node(&"bar");
                    ui.node_mut(bar).corner = Corner::Capsule;
                    let s = ui.style_mut(bar);
                    s.size = taffy::Size { width: Dimension::percent(p), height: Dimension::percent(1.0) };
                    ui.paint(bar, PaintOp::Fill { color: ColorRole::Accent.into(), inset: 0.0 });
                });
            });
        }

        if editing
            && let Some(rows) = self.suggestions.take()
            && response.rect.w > 0.0
        {
            let rect = ui.visual_rect_of(response.key).unwrap_or(response.rect);
            let at = [rect.x, rect.bottom() + addr.suggestions_gap];
            let dark = ui.theme().theme.scheme == axion_config::Scheme::Dark;
            let flat = !ui.theme().liquid();
            let border = tokens.border_width;
            ui.with_parent(node, |ui| {
                let panel = ui.add_node(&"suggestions");
                let mut spec = GlassSpec::new(Level::FLOATING.index() as u8);
                // Flat: a surface that stands off the window in both schemes, with a border.
                spec.flat = if dark { ColorRole::Fill3 } else { ColorRole::ContentBackground };
                if flat {
                    let color = ColorRole::Separator.into();
                    ui.paint(panel, PaintOp::Stroke { color, width: border, inset: 0.5 * border });
                }
                let n = ui.node_mut(panel);
                n.floating = Some(at);
                n.glass = Some(spec);
                n.corner = Corner::Radius(addr.suggestions_radius);
                // Takes the clicks that miss a row, so they never reach the field.
                n.sense |= Sense::CLICK;
                let s = ui.style_mut(panel);
                s.flex_direction = FlexDirection::Column;
                s.size.width = Dimension::length(rect.w);
                ui.take_events(panel_key);
                ui.with_parent(panel, rows);
            });
        }
    }
}

impl<M> AddressField<'_, M> {
    /// The idle look: buttons, and the domain (or the placeholder) centred on the field.
    fn idle(&mut self, ui: &mut Ui<M>, node: NodeId, url: &str, cell_w: f32, response: &Response) {
        let loading = self.progress.is_some();
        let [reader_tip, menu_tip, translate_tip, reload_tip, stop_tip] = self.tips;
        let reload = if loading {
            (Icon::X, self.on_stop.take(), stop_tip)
        } else {
            (Icon::ArrowClockwise, self.on_reload.take(), reload_tip)
        };
        let mut left = 0;
        let mut right = 0;
        ui.with_parent(node, |ui| {
            if self.reader.is_some() {
                cell(ui, "reader", Icon::BookOpen, self.on_reader.take(), reader_tip);
                left += 1;
            }
            if !url.is_empty() {
                cell(ui, "page-menu", Icon::PageMenu, self.on_page_menu.take(), menu_tip);
                left += 1;
            }
            if self.distractions_hidden {
                glyph(ui, "distractions", Icon::EyeSlash, cell_w, ColorRole::SecondaryLabel);
                left += 1;
            }
            // Free space between the buttons; the centre box below ignores it.
            let gap = ui.add_node(&"space");
            ui.style_mut(gap).flex_grow = 1.0;
            if let Some(cells) = self.trailing.take() {
                right += cells(ui);
            }
            if self.translate {
                cell(ui, "translate", Icon::Translate, self.on_translate.take(), translate_tip);
                right += 1;
            }
            if !url.is_empty() {
                cell(ui, "reload", reload.0, reload.1, reload.2);
                right += 1;
            }
        });

        // The centre box: symmetric around the field's centre, as wide as the buttons allow.
        let side = cell_w * left.max(right) as f32;
        let addr_pad = ui.theme().theme.controls.text_field.address.padding_x;
        let side = side.max(addr_pad);
        let host = match self.idle_text {
            Some((a, b)) => ui.arena.text(a, b).to_owned(),
            None => display_host(url).to_owned(),
        };
        let label_w = if url.is_empty() { 0.0 } else { editor::text_width(ui, &host, TextRole::Chrome) };
        let overflow = response.rect.w > 0.0 && label_w > response.rect.w - 2.0 * side;
        let (placeholder, not_secure, favicon) = (self.placeholder, self.not_secure, self.favicon);
        ui.with_parent(node, |ui| {
            let centre = ui.add_node(&"centre");
            ui.node_mut(centre).clip = true;
            let s = ui.style_mut(centre);
            s.position = Position::Absolute;
            s.inset = taffy::Rect {
                left: LengthPercentageAuto::length(side),
                right: LengthPercentageAuto::length(side),
                top: LengthPercentageAuto::length(0.0),
                bottom: LengthPercentageAuto::length(0.0),
            };
            s.flex_direction = FlexDirection::Row;
            s.align_items = AlignItems::CENTER;
            s.justify_content = if overflow { JustifyContent::FLEX_START } else { JustifyContent::CENTER };
            let gap = taffy::LengthPercentage::length(ui.theme().theme.controls.text_field.search.icon_gap);
            ui.style_mut(centre).gap = taffy::Size { width: gap, height: gap };
            ui.with_parent(centre, |ui| {
                let body = ui.theme().text_style(TextRole::Chrome).size;
                if url.is_empty() {
                    let n = ui.add_node(&"magnifier");
                    let s = ui.style_mut(n);
                    s.size = taffy::Size { width: Dimension::length(body), height: Dimension::length(body) };
                    s.flex_shrink = 0.0;
                    ui.paint(
                        n,
                        PaintOp::Icon {
                            icon: Icon::MagnifyingGlass,
                            weight: Weight::Regular,
                            size: body,
                            color: ColorRole::SecondaryLabel.into(),
                        },
                    );
                    if let Some(range) = placeholder {
                        label(ui, "placeholder", range, ColorRole::SecondaryLabel);
                    }
                } else {
                    if let Some(range) = not_secure {
                        let n = ui.add_node(&"warning");
                        let s = ui.style_mut(n);
                        s.size =
                            taffy::Size { width: Dimension::length(body), height: Dimension::length(body) };
                        s.flex_shrink = 0.0;
                        ui.paint(
                            n,
                            PaintOp::Icon {
                                icon: Icon::Warning,
                                weight: Weight::Regular,
                                size: body,
                                color: ColorRole::SecondaryLabel.into(),
                            },
                        );
                        label(ui, "not-secure", range, ColorRole::SecondaryLabel);
                    }
                    if let Some(id) = favicon {
                        let n = ui.add_node(&"favicon");
                        let s = ui.style_mut(n);
                        s.size =
                            taffy::Size { width: Dimension::length(body), height: Dimension::length(body) };
                        s.flex_shrink = 0.0;
                        ui.node_mut(n).corner = Corner::Radius(0.22 * body);
                        ui.paint(n, PaintOp::Image { id, opacity: 1.0 });
                    }
                    let range = ui.push_text(&host);
                    label(ui, "domain", range, ColorRole::Label);
                }
            });
        });
        if response.hovered {
            ui.set_cursor(CursorShape::Default);
        }
    }
}

/// A one-line label of `range` that never shrinks.
fn label<M>(ui: &mut Ui<M>, key: &'static str, range: (u32, u32), color: ColorRole) {
    let n = ui.add_node(&key);
    let widget = crate::response::Label {
        text: range,
        role: TextRole::Chrome,
        color,
        emphasized: false,
        align: TextAlign::Start,
        ink: None,
    };
    ui.style_mut(n).flex_shrink = 0.0;
    drop(Builder::new(ui, n, widget));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_idle_field_shows_only_the_host() {
        assert_eq!(display_host("https://www.apple.com/mac/"), "apple.com");
        assert_eq!(display_host("http://user:pw@example.org:8080/a?b#c"), "example.org");
        assert_eq!(display_host("https://[::1]:3000/"), "[::1]");
        assert_eq!(display_host("about:blank"), "about:blank");
        assert_eq!(display_host("https://wwwhat.com"), "wwwhat.com");
    }
}
