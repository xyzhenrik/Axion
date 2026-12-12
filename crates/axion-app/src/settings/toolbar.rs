//! Settings › Toolbar: the second way to edit the toolbar, without dragging (the first is the
//! toolbar's own edit mode, `browser/screens/toolbar_edit.rs`, which "Customize in Toolbar…"
//! here opens). On top a preview of the toolbar (not interactive), below it one list per side
//! of the address field. Each row is one item: move it left or right (↑/↓; past the
//! field it changes sides), put it in a capsule with its neighbour or make it standalone again,
//! remove it. "Add Item…" opens a popover of every item not on the toolbar (grouped, with glyph
//! and description; the spaces always), "Reset to Default" puts the default back. Changes apply
//! at once. The model and its operations are `axion-config/src/toolbar.rs`; the items' looks
//! `crate::toolbar_items`.

use axion_config::{Toolbar, ToolbarEntry, ToolbarItem, ToolbarZone};
use axion_i18n::{tr, tr_mark};
use axion_kit::controls::picker::Hue;
use axion_kit::{Align, ColorRole, Corner, Icon, Response, TextRole, Ui};
use axion_ui::taffy::LengthPercentageAuto;

use super::schema::{Ctx, Pane, PaneId, bind, button, custom, section, switch};
use super::{Msg, Outcome};
use crate::toolbar_items::{self, Group};

/// Words search finds the pane's rows by.
const WORDS: &str = "customize toolbar buttons capsule pill symbolleiste anpassen schaltflächen";

/// The draft that holds which side's "Add Item" popover is open (`left`, `right`).
pub const ADDING: &str = "toolbar.adding";

pub fn pane() -> Pane {
    Pane::new(
        PaneId::Toolbar,
        tr_mark("Toolbar"),
        Icon::Toolbar,
        Hue::Graphite,
        vec![
            section(
                "preview",
                "",
                vec![
                    custom("toolbar.preview", "", preview).words(WORDS),
                    button(
                        "toolbar.customize",
                        tr_mark("Edit in the toolbar"),
                        tr_mark("Customize in Toolbar…"),
                        || Outcome::CustomizeToolbar,
                    )
                    .words(WORDS),
                ],
            )
            .note(tr_mark(
                "The address field stays in the middle. Items that do not fit move into the » menu.",
            )),
            section(
                "left",
                tr_mark("Left of the Address Field"),
                vec![custom("toolbar.left", "", left).words(WORDS)],
            ),
            section(
                "right",
                tr_mark("Right of the Address Field"),
                vec![custom("toolbar.right", "", right).words(WORDS)],
            ),
            section(
                "options",
                "",
                vec![
                    switch(tr_mark("Always show Downloads"), bind!(toolbar.always_show_downloads))
                        .help(tr_mark("Otherwise the button shows only while there are downloads."))
                        .words("downloads button"),
                    custom("toolbar.reset", tr_mark("Default toolbar"), reset).words(WORDS),
                ],
            ),
        ],
    )
}

// ---- the preview ----

/// The toolbar as configured, drawn with the toolbar's own glass buttons (no actions).
fn preview(ui: &mut Ui<Msg>, ctx: &mut Ctx<'_>) {
    let tokens = ui.theme().theme.controls.settings.clone();
    let toolbar = ctx.config.toolbar.clone();
    let (capsule_height, capsule_gap) = (ui.theme().layout.capsule_height, ui.theme().layout.capsule_gap);
    ui.form_row("preview", "", |ui| {
        ui.row("bar", |ui| {
            let left_flex = zone_preview(ui, &toolbar, ToolbarZone::Left);
            if !left_flex {
                ui.spacer();
            }
            ui.row("field", |ui| {
                ui.icon(Icon::Search).color(ColorRole::SecondaryLabel);
                ui.label(tr("Search or enter website name")).secondary().clip();
            })
            .gap(tokens.search_gap)
            .padding_x(tokens.toolbar_preview_inset)
            .width(tokens.toolbar_preview_field)
            .height(capsule_height)
            .shrink(0.0)
            .clip()
            .corner(Corner::Capsule)
            .fill(ColorRole::ContentBackground);
            let right_flex = toolbar.right.contains(&ToolbarEntry::Item(ToolbarItem::FlexibleSpace));
            if !right_flex {
                ui.spacer();
            }
            zone_preview(ui, &toolbar, ToolbarZone::Right);
        })
        .gap(capsule_gap)
        .align(Align::Center)
        .padding_x(tokens.toolbar_preview_inset)
        .padding_y(tokens.toolbar_preview_inset)
        .corner(Corner::Radius(tokens.glass_preview_radius))
        .fill(ColorRole::WindowBackground)
        .clip()
        .grow(1.0);
    });
}

/// One zone of the preview; returns whether it has a flexible space.
fn zone_preview(ui: &mut Ui<Msg>, toolbar: &Toolbar, zone: ToolbarZone) -> bool {
    let cell = ui.theme().layout.toolbar_cell_width;
    let mut flex = false;
    let side = if zone == ToolbarZone::Left { "l" } else { "r" };
    for (i, entry) in toolbar.zone(zone).iter().enumerate() {
        let key = (side, i as u64);
        match entry {
            ToolbarEntry::Item(ToolbarItem::FlexibleSpace) => {
                flex = true;
                ui.spacer();
            }
            ToolbarEntry::Item(ToolbarItem::FixedSpace) => drop(ui.element(key).width(cell).height(0.0)),
            ToolbarEntry::Item(item) => drop(preview_button(ui, *item)),
            ToolbarEntry::Pill(items) => {
                let group = ui.glass_group(key, |ui| {
                    for item in items {
                        preview_button(ui, *item);
                    }
                });
                if items.iter().any(|i| matches!(i, ToolbarItem::Back | ToolbarItem::Forward)) {
                    drop(group.dividers());
                }
            }
        }
    }
    flex
}

fn preview_button(ui: &mut Ui<Msg>, item: ToolbarItem) -> Response {
    let icon = match item {
        // The chevron while there are no groups (as in a fresh window).
        ToolbarItem::TabGroups => Icon::ChevronDown,
        _ => toolbar_items::info(item).icon,
    };
    ui.toolbar_button(item.id(), icon).tooltip(tr(toolbar_items::info(item).label)).response()
}

// ---- the lists ----

fn left(ui: &mut Ui<Msg>, ctx: &mut Ctx<'_>) {
    zone_list(ui, ctx, ToolbarZone::Left);
}

fn right(ui: &mut Ui<Msg>, ctx: &mut Ctx<'_>) {
    zone_list(ui, ctx, ToolbarZone::Right);
}

/// What a row asked for.
enum Edit {
    Move(usize, bool),
    Pill(usize),
    Remove(usize),
    Add(ToolbarEntry),
}

/// The rows of one side: an item per row with its buttons, then "Add Item…".
fn zone_list(ui: &mut Ui<Msg>, ctx: &mut Ctx<'_>, zone: ToolbarZone) {
    let toolbar = ctx.config.toolbar.clone();
    let slots = toolbar.slots();
    let last = slots.len().saturating_sub(1);
    let mut edit = None;
    let mut any = false;
    let indent = 2.0 * ui.theme().layout.capsule_gap;
    let form = ui.theme().theme.controls.form.clone();
    for (i, slot) in slots.iter().enumerate().filter(|(_, s)| s.zone == zone) {
        any = true;
        let info = toolbar_items::info(slot.item);
        let in_pill = slot.joined || slots.get(i + 1).is_some_and(|n| n.joined);
        let note = if slot.item.is_space() {
            tr(info.description).to_owned()
        } else if in_pill {
            pill_text(&slots, i)
        } else {
            tr("Standalone button").to_owned()
        };
        // A row like the form's (`form_row` puts everything but its title at the right).
        let row = ui.row(("slot", i as u64), |ui| {
            // A capsule's later cells are indented under its first.
            if slot.joined {
                ui.element("indent").width(indent).height(0.0);
            }
            ui.icon(info.icon).color(ColorRole::SecondaryLabel);
            ui.column("text", |ui| {
                ui.label(tr(info.label));
                ui.label(&note).secondary().text_role(TextRole::Footnote);
            })
            .shrink(1.0)
            .min_width(0.0);
            ui.spacer();
            let pill = if in_pill { tr("Make Standalone") } else { tr("Put in Capsule") };
            if ui.button("pill").label(pill).enabled(toolbar.can_toggle_pill(i)).clicked() {
                edit = Some(Edit::Pill(i));
            }
            let first = i == 0;
            let up = ui.button("up").icon(Icon::ChevronUp).borderless().enabled(!first);
            if up.tooltip(tr("Move Left")).clicked() {
                edit = Some(Edit::Move(i, true));
            }
            let down = ui.button("down").icon(Icon::ChevronDown).borderless().enabled(i < last);
            if down.tooltip(tr("Move Right")).clicked() {
                edit = Some(Edit::Move(i, false));
            }
            if ui.button("remove").icon(Icon::Trash).borderless().tooltip(tr("Remove")).clicked() {
                edit = Some(Edit::Remove(i));
            }
        });
        let node = row.gap(form.control_gap).padding_x(form.row_padding_x).align(Align::Center).node();
        ui.style_mut(node).min_size.height = LengthPercentageAuto::length(form.row_height);
    }
    if !any {
        ui.form_row("empty", tr("No items"), |_| {});
    }
    ui.form_row("add", "", |ui| {
        ui.spacer();
        let name = if zone == ToolbarZone::Left { "left" } else { "right" };
        let r = ui.button("add").label(tr("Add Item…")).response();
        let mut open = ctx.drafts.get(ADDING).is_some_and(|z| z == name);
        if r.clicked() {
            open = !open;
        }
        let tokens = ui.theme().theme.controls.settings.clone();
        ui.popover("add-popover", &mut open, &r, |ui| {
            if let Some(entry) = add_list(ui, &toolbar, &tokens) {
                edit = Some(Edit::Add(entry));
            }
        });
        if edit.as_ref().is_some_and(|e| matches!(e, Edit::Add(_))) {
            open = false;
        }
        match (open, ctx.drafts.get(ADDING).is_some_and(|z| z == name)) {
            (true, false) => drop(ctx.drafts.insert(ADDING, name.to_owned())),
            (false, true) => drop(ctx.drafts.remove(ADDING)),
            _ => {}
        }
    });
    if let Some(edit) = edit {
        let t = &mut ctx.config.toolbar;
        match edit {
            Edit::Move(i, up) => drop(t.move_slot(i, up)),
            Edit::Pill(i) => drop(t.toggle_pill(i)),
            Edit::Remove(i) => t.remove_slot(i),
            Edit::Add(entry) => t.add(zone, entry),
        }
        ui.mark_changed();
        ui.invalidate();
    }
}

/// "In a capsule with Back, Forward" for slot `i` of a pill.
fn pill_text(slots: &[axion_config::ToolbarSlot], i: usize) -> String {
    let mut start = i;
    while start > 0 && slots[start].joined {
        start -= 1;
    }
    let mut end = i + 1;
    while slots.get(end).is_some_and(|s| s.joined) {
        end += 1;
    }
    let names: Vec<&str> =
        (start..end).filter(|j| *j != i).map(|j| tr(toolbar_items::info(slots[j].item).label)).collect();
    axion_i18n::tr_fmt!("In a capsule with {items}", items = names.join(", "))
}

/// The "Add Item" popover: every choice, grouped in columns. Returns the clicked one.
fn add_list(
    ui: &mut Ui<Msg>,
    toolbar: &Toolbar,
    tokens: &axion_config::SettingsWindow,
) -> Option<ToolbarEntry> {
    let choices = toolbar_items::choices(toolbar);
    let mut picked = None;
    // Three columns: navigation and tabs | the page | library, tools and spaces.
    let columns: [&[Group]; 3] =
        [&[Group::Navigation, Group::Tabs], &[Group::Page], &[Group::Library, Group::Tools, Group::Spaces]];
    ui.label(tr("Add Item")).emphasized();
    ui.row("columns", |ui| {
        for (c, groups) in columns.iter().enumerate() {
            ui.column(("column", c as u64), |ui| {
                for group in *groups {
                    let in_group: Vec<_> = choices.iter().filter(|ch| ch.group == *group).collect();
                    if in_group.is_empty() {
                        continue;
                    }
                    ui.label(tr(group.title())).secondary().text_role(TextRole::Footnote);
                    ui.list(("group", *group as u64), |ui| {
                        for choice in in_group {
                            let key =
                                choice.entry.items().iter().map(|i| i.id()).collect::<Vec<_>>().join("+");
                            let r = ui
                                .list_row(key, |ui| {
                                    ui.icon(choice.icon).color(ColorRole::Accent);
                                    ui.column("text", |ui| {
                                        ui.label(tr(choice.label));
                                        ui.label(tr(choice.description))
                                            .secondary()
                                            .text_role(TextRole::Footnote)
                                            .clip();
                                    })
                                    .shrink(1.0)
                                    .min_width(0.0);
                                })
                                .response();
                            if r.clicked() {
                                picked = Some(choice.entry.clone());
                            }
                        }
                    });
                }
            })
            .width(tokens.toolbar_add_column)
            .gap(tokens.search_gap);
        }
    })
    .gap(tokens.toolbar_add_gap)
    .align(Align::Start);
    picked
}

/// "Reset to Default" (only while the toolbar differs from it).
fn reset(ui: &mut Ui<Msg>, ctx: &mut Ctx<'_>) {
    let default =
        Toolbar { always_show_downloads: ctx.config.toolbar.always_show_downloads, ..Toolbar::default() };
    let changed = ctx.config.toolbar != default;
    if ui.button("reset").label(tr("Reset to Default")).enabled(changed).clicked() {
        ctx.config.toolbar = default;
        ui.mark_changed();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::schema::search;

    #[test]
    fn search_finds_the_toolbar_pane() {
        let found = search("customize toolbar", 40);
        assert!(found.settings.iter().any(|(p, _)| p.id == PaneId::Toolbar));
    }

    #[test]
    fn the_pill_text_names_the_other_cells() {
        let slots = Toolbar::default().slots();
        let back = slots.iter().position(|s| s.item == ToolbarItem::Back).unwrap_or(0);
        assert_eq!(pill_text(&slots, back), "In a capsule with Forward");
    }
}
