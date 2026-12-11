//! Extensions (the puzzle piece beside the address field), Safari's extensions list: every
//! installed extension with its icon, what it can reach and an on/off switch. A click on a row
//! opens the extension's popup (else its details: every permission, Open Popup / Options /
//! Remove). At the bottom: install from a folder or a `.crx` file, Check for Updates, and a
//! Relaunch row while a change waits for a restart. A Web Store install that waits for the
//! user's yes (name, icon, every permission) replaces the list until it is answered.

use std::collections::HashSet;

use axion_i18n::{tr, tr_n};
use axion_kit::{Align, ColorRole, Corner, Icon, PaintOp, TextRole, Ui};

use super::{Kind, Msg, ScreenMsg, content, glyph, nav_row, note, send, separator};
use crate::browser::Browser;
use crate::extensions::{ExtensionView, access_summary, api_label};

const WIDTH: f32 = 320.0;
/// How many extensions the list shows (the rest are reachable from Settings).
pub(crate) const ROWS: usize = 8;
/// An extension's icon (pt).
const ICON: f32 = 28.0;
const ICON_RADIUS: f32 = 0.22 * ICON;
/// Permission lines the details show before "and N more".
const MAX_LINES: usize = 10;
/// The install question shows more: the user decides on what they see there.
const MAX_CONFIRM_LINES: usize = 16;

/// A click in the popover.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Action {
    InstallFolder,
    InstallPackage,
    Relaunch,
    /// Row `i` clicked: its popup opens (else its details).
    Activate(usize),
    /// Row `i`'s details button.
    Details(usize),
    /// Row `i`'s switch.
    Toggle(usize),
    /// Back from the details to the list.
    Back,
    /// The details' switch.
    DetailToggle,
    OpenPopup,
    OpenOptions,
    /// Removes the extension of the details (the first click only asks).
    Remove,
    /// The Web Store install may go ahead.
    ConfirmInstall,
    /// The Web Store install is cancelled.
    CancelInstall,
    /// Look for newer versions of the Web Store extensions now.
    CheckUpdates,
    /// A right click on row `i` at this point: its menu.
    RowMenu(usize, [i32; 2]),
}

/// An extension as a row shows it.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Row {
    pub name: String,
    /// What it can reach ("Files are missing" when broken).
    pub summary: String,
    /// It can read every site (the summary in red).
    pub broad: bool,
    pub enabled: bool,
    pub broken: bool,
    /// Its icon, registered with the kit.
    pub icon: Option<u64>,
}

/// One extension in detail (the details page, or the install question).
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Detail {
    pub row: Row,
    /// "1.2 · abcdef…", "1.1 → 1.2 · Chrome Web Store".
    pub ident: String,
    pub store: bool,
    pub description: String,
    /// Permission lines, and whether each is a warning.
    pub lines: Vec<(String, bool)>,
    /// "May ask later: …".
    pub optional: Option<String>,
    pub popup: bool,
    pub options: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Page {
    List {
        rows: Vec<Row>,
        needs_restart: bool,
        installing: bool,
        checking: bool,
        store: bool,
    },
    Details {
        detail: Detail,
        confirm_remove: bool,
    },
    Confirm {
        detail: Detail,
        /// An update that asks for more than before.
        update: bool,
        /// Network request APIs were switched off in the copy.
        stripped: bool,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct State {
    pub page: Page,
}

/// The kit image id of an extension's icon.
fn icon_id(key: &str) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    "extension-icon".hash(&mut h);
    key.hash(&mut h);
    h.finish()
}

fn row_of(ext: &ExtensionView, icon: Option<u64>) -> Row {
    Row {
        name: ext.name.clone(),
        summary: if ext.broken {
            tr("Files are missing").to_owned()
        } else {
            access_summary(&ext.permissions)
        },
        broad: ext.permissions.broad(),
        enabled: ext.enabled,
        broken: ext.broken,
        icon,
    }
}

/// Every permission of `ext`, one line each (sites in red when that is all of them), at most
/// `limit` and "and N more"; and what it may ask for later.
fn permission_lines(ext: &ExtensionView, limit: usize) -> (Vec<(String, bool)>, Option<String>) {
    let permissions = &ext.permissions;
    let mut lines: Vec<(String, bool)> = Vec::new();
    if permissions.broad() {
        lines.push((tr("Read and change your data on all websites").to_owned(), true));
    }
    lines.extend(
        permissions
            .hosts
            .iter()
            .filter(|h| !axion_extensions::is_broad_host(h))
            .map(|h| (format!("{} {h}", tr("Read and change data on")), false)),
    );
    lines.extend(permissions.apis.iter().map(|p| (api_label(p), false)));
    // Several permissions say the same in words ("webRequest", "webNavigation"): once.
    let mut seen = HashSet::new();
    lines.retain(|(text, _)| seen.insert(text.clone()));
    if lines.is_empty() {
        lines.push((tr("It asks for no permissions").to_owned(), false));
    }
    let more = lines.len().saturating_sub(limit);
    lines.truncate(limit);
    if more > 0 {
        lines.push((tr_n("and {n} more", "and {n} more", more), false));
    }
    let optional = (!permissions.optional.is_empty()).then(|| {
        let names = permissions.optional.iter().map(|p| api_label(p)).collect::<Vec<_>>().join(", ");
        format!("{} {names}", tr("May ask later:"))
    });
    (lines, optional)
}

fn detail_of(ext: &ExtensionView, icon: Option<u64>, ident: String, limit: usize) -> Detail {
    let (lines, optional) = permission_lines(ext, limit);
    Detail {
        row: row_of(ext, icon),
        ident,
        store: ext.store,
        description: ext.description.clone(),
        lines,
        optional,
        popup: ext.popup.is_some(),
        options: ext.options_page.is_some(),
    }
}

/// The extension icons the popover shows: kit image id and texture (`register_images`).
fn icons(b: &Browser) -> Vec<(String, Option<wgpu::TextureView>)> {
    let x = &b.extensions;
    let get = |key: String, path: Option<std::path::PathBuf>| {
        let image = b.avatars.get(&key, || path).map(|i| i.0);
        (key, image)
    };
    match x.pending() {
        Some(p) => {
            vec![get(format!("extension-pending:{}:{}", p.view.id, p.view.version), p.view.icon.clone())]
        }
        None => x.views().iter().map(|e| get(format!("extension:{}", e.id), e.icon.clone())).collect(),
    }
}

/// Registers the icons the popover shows with the kit (each once).
pub(super) fn register_images(b: &mut Browser) -> bool {
    let mut changed = false;
    for (key, view) in icons(b) {
        let id = icon_id(&key);
        if let Some(view) = view
            && b.popovers.images.insert(id)
        {
            let srgb = view.texture().format().is_srgb();
            b.kit.set_image(id, view, srgb);
            changed = true;
        }
    }
    changed
}

/// Gathers the popover.
pub(super) fn state(b: &Browser) -> State {
    let x = &b.extensions;
    let ids: Vec<Option<u64>> =
        icons(b).iter().map(|(key, view)| view.as_ref().map(|_| icon_id(key))).collect();
    let page = if let Some(p) = x.pending() {
        let id = ids.first().copied().flatten();
        let source = tr("Chrome Web Store");
        let ident = match (p.update, p.replaces.as_deref()) {
            (true, Some(old)) => format!("{old} → {} · {source}", p.view.version),
            _ if p.view.version.is_empty() => source.to_owned(),
            _ => format!("{} · {source}", p.view.version),
        };
        Page::Confirm {
            detail: detail_of(&p.view, id, ident, MAX_CONFIRM_LINES),
            update: p.update,
            stripped: !p.unsupported().is_empty(),
        }
    } else {
        let views = x.views();
        match b.extensions_details.as_deref().and_then(|id| views.iter().position(|e| e.id == id)) {
            Some(i) => {
                let e = &views[i];
                let version = if e.version.is_empty() { String::new() } else { format!("{} ", e.version) };
                Page::Details {
                    detail: detail_of(
                        e,
                        ids.get(i).copied().flatten(),
                        format!("{version}· {}", e.id),
                        MAX_LINES,
                    ),
                    confirm_remove: b.extensions_confirm_remove,
                }
            }
            None => Page::List {
                rows: views.iter().zip(&ids).take(ROWS).map(|(e, id)| row_of(e, *id)).collect(),
                needs_restart: x.needs_restart(),
                installing: x.is_installing(),
                checking: x.is_checking(),
                store: x.has_store_extensions(),
            },
        }
    };
    State { page }
}

/// An extension's icon (its picture, else the puzzle piece).
fn icon_of(ui: &mut Ui<ScreenMsg>, row: &Row) {
    match row.icon {
        Some(id) => {
            let n = ui
                .element("icon")
                .width(ICON)
                .height(ICON)
                .shrink(0.0)
                .corner(Corner::Radius(ICON_RADIUS))
                .node();
            ui.paint(n, PaintOp::Image { id, opacity: if row.enabled { 1.0 } else { 0.5 } });
        }
        None => {
            let color =
                if row.enabled && !row.broken { ColorRole::Accent } else { ColorRole::SecondaryLabel };
            glyph(ui, "icon", Icon::Extensions, ICON, color.into());
        }
    }
}

fn click(action: Action) -> ScreenMsg {
    ScreenMsg::Popover(Msg::Extensions(action))
}

pub(super) fn view(ui: &mut Ui<ScreenMsg>, s: &State) {
    content(ui, WIDTH, |ui| match &s.page {
        Page::List { rows, needs_restart, installing, checking, store } => {
            ui.label(tr("Extensions")).text_role(TextRole::Headline);
            if rows.is_empty() {
                note(ui, tr("No extensions installed"));
            }
            ui.column("rows", |ui| {
                for (i, row) in rows.iter().enumerate() {
                    extension_row(ui, i, row);
                }
            });
            separator(ui, "actions-line");
            ui.column("actions", |ui| {
                if *needs_restart && nav_row(ui, "relaunch", None, tr("Relaunch to Apply Changes"), None) {
                    send(ui, Msg::Extensions(Action::Relaunch));
                }
                let (folder, package) = if *installing {
                    (tr("Installing…"), tr("Installing…"))
                } else {
                    (tr("Install from Folder…"), tr("Install from .crx File…"))
                };
                if nav_row(ui, "folder", None, folder, None) {
                    send(ui, Msg::Extensions(Action::InstallFolder));
                }
                if nav_row(ui, "package", None, package, None) {
                    send(ui, Msg::Extensions(Action::InstallPackage));
                }
                if *store {
                    let text =
                        if *checking { tr("Checking for Updates…") } else { tr("Check for Updates") };
                    if nav_row(ui, "updates", None, text, None) {
                        send(ui, Msg::Extensions(Action::CheckUpdates));
                    }
                }
            });
        }
        Page::Details { detail, confirm_remove } => {
            let back = ui
                .list_row("back", |ui| {
                    ui.icon(Icon::ChevronLeft).color(ColorRole::Accent);
                    icon_of(ui, &detail.row);
                    ui.label(&detail.row.name).text_role(TextRole::Headline).shrink(1.0);
                })
                .response();
            if back.clicked() {
                send(ui, Msg::Extensions(Action::Back));
            }
            note(ui, &detail.ident);
            if detail.store {
                note(ui, tr("Installed from the Chrome Web Store"));
            }
            if !detail.description.is_empty() {
                ui.label(&detail.description).text_role(TextRole::Subheadline).shrink(1.0);
            }
            if !detail.row.broken {
                ui.row("enabled", |ui| {
                    ui.label(tr("Enabled")).shrink(1.0);
                    ui.spacer();
                    let mut on = detail.row.enabled;
                    ui.switch("switch", &mut on).control_size(axion_kit::ControlSize::Mini);
                    if on != detail.row.enabled {
                        send(ui, Msg::Extensions(Action::DetailToggle));
                    }
                })
                .align(Align::Center);
            }
            separator(ui, "permissions-line");
            permissions(ui, detail);
            separator(ui, "actions-line");
            ui.column("actions", |ui| {
                if !detail.row.broken && detail.row.enabled {
                    if detail.popup && nav_row(ui, "popup", None, tr("Open Popup in a Tab"), None) {
                        send(ui, Msg::Extensions(Action::OpenPopup));
                    }
                    if detail.options && nav_row(ui, "options", None, tr("Open Options"), None) {
                        send(ui, Msg::Extensions(Action::OpenOptions));
                    }
                }
            });
            let remove = if *confirm_remove { tr("Click Again to Remove") } else { tr("Remove Extension") };
            ui.button("remove").label(remove).destructive().fill_width().on_click(click(Action::Remove));
        }
        Page::Confirm { detail, update, stripped } => {
            ui.row("head", |ui| {
                icon_of(ui, &detail.row);
                ui.label(&detail.row.name).text_role(TextRole::Headline).shrink(1.0);
            })
            .gap(10.0)
            .align(Align::Center);
            note(ui, &detail.ident);
            if !detail.description.is_empty() {
                ui.label(&detail.description).text_role(TextRole::Subheadline).shrink(1.0);
            }
            separator(ui, "permissions-line");
            ui.label(if *update {
                tr("This update asks for more permissions. It can:")
            } else {
                tr("If you add it, it can:")
            });
            permissions(ui, detail);
            if *stripped {
                note(ui, tr("Network request APIs are off in Axion"));
            }
            note(ui, tr("It starts after Axion is relaunched."));
            ui.row("buttons", |ui| {
                ui.spacer();
                ui.button("cancel").label(tr("Cancel")).on_click(click(Action::CancelInstall));
                let add = if *update { tr("Update Extension") } else { tr("Add Extension") };
                ui.button("add").label(add).default_button().on_click(click(Action::ConfirmInstall));
            })
            .gap(8.0);
        }
    });
}

/// A row of the list: icon, name and reach, a settings button and the switch.
fn extension_row(ui: &mut Ui<ScreenMsg>, i: usize, row: &Row) {
    let mut settings = false;
    let mut toggled = false;
    let r = ui
        .list_row(("extension", i as u32), |ui| {
            icon_of(ui, row);
            ui.column("text", |ui| {
                ui.label(&row.name).shrink(1.0);
                let summary = ui.label(&row.summary).text_role(TextRole::Subheadline).shrink(1.0);
                if row.broad || row.broken {
                    drop(summary.color(ColorRole::Destructive));
                } else {
                    drop(summary.secondary());
                }
            })
            .grow(1.0)
            .shrink(1.0)
            .min_width(0.0);
            settings = ui.button("settings").icon(Icon::Gear).borderless().tooltip(tr("Settings")).clicked();
            if !row.broken {
                let mut on = row.enabled;
                ui.switch("switch", &mut on).control_size(axion_kit::ControlSize::Mini);
                toggled = on != row.enabled;
            }
        })
        .response();
    if let Some(p) = r.context_click() {
        send(ui, Msg::Extensions(Action::RowMenu(i, [p[0].round() as i32, p[1].round() as i32])));
    } else if settings {
        send(ui, Msg::Extensions(Action::Details(i)));
    } else if toggled {
        send(ui, Msg::Extensions(Action::Toggle(i)));
    } else if r.clicked() {
        send(ui, Msg::Extensions(Action::Activate(i)));
    }
}

/// The permission lines of `detail`.
fn permissions(ui: &mut Ui<ScreenMsg>, detail: &Detail) {
    ui.column("permissions", |ui| {
        for (text, warning) in &detail.lines {
            let line = ui.label(&format!("•  {text}")).text_role(TextRole::Subheadline).shrink(1.0);
            if *warning {
                drop(line.color(ColorRole::Destructive));
            } else {
                drop(line.secondary());
            }
        }
        if let Some(optional) = &detail.optional {
            note(ui, optional);
        }
    })
    .gap(3.0);
}

impl Browser {
    /// Opens or closes the extensions popover (the toolbar's puzzle piece).
    pub(crate) fn toggle_extensions_popover(&mut self) {
        if self.popover_open(Kind::Extensions) {
            self.close_popover(Kind::Extensions);
            return;
        }
        self.extensions_confirm_remove = false;
        if self.extensions_details.as_ref().is_some_and(|id| self.extensions.get(id).is_none()) {
            self.extensions_details = None;
        }
        self.open_popover(Kind::Extensions);
    }
}
