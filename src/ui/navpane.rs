//! Navigation pane: Home, Gallery, pinned folders, This PC tree with drives,
//! Recycle Bin. Folder children are listed asynchronously.

use crate::app::{App, Cmd, DragPayload};
use crate::i18n::t;
use crate::model::Location;
use crate::ui::icons::{self, Icon};
use crate::ui::theme;
use crate::ui::widgets;
use crate::util;
use egui::{pos2, vec2, Color32, Id, Rect, Sense, Stroke, Ui};
use std::path::PathBuf;

struct Row<'a> {
    id: Id,
    depth: usize,
    icon: Icon,
    icon_color: Color32,
    label: &'a str,
    loc: Location,
    expandable: Option<bool>,
    pinned: bool,
}

pub fn show(app: &mut App, ui: &mut Ui) {
    let p = app.pal;
    let rect = ui.max_rect();
    ui.painter().rect_filled(rect, 0, p.bg);
    egui::ScrollArea::vertical()
        .id_salt("navpane")
        .auto_shrink(false)
        .show(ui, |ui| {
            ui.add_space(6.0);
            ui.spacing_mut().item_spacing.y = 1.0;
            let home = t("Home").to_string();
            row(app, ui, Row {
                id: Id::unique("nav-home"),
                depth: 0,
                icon: icons::filled(icons::ICON_HOME),
                icon_color: p.primary,
                label: &home,
                loc: Location::Home,
                expandable: None,
                pinned: false,
            });
            let gallery = t("Gallery").to_string();
            row(app, ui, Row {
                id: Id::unique("nav-gallery"),
                depth: 0,
                icon: icons::filled(icons::ICON_PHOTO_LIBRARY),
                icon_color: p.tertiary,
                label: &gallery,
                loc: Location::Gallery,
                expandable: None,
                pinned: false,
            });
            separator(ui);

            let pins = app.pins.clone();
            for pin in &pins {
                let (icon, color) = match crate::fs::known::kind_of(pin) {
                    Some(k) => (icons::known_icon(k), icons::known_color(k, &p)),
                    None => (icons::filled(icons::ICON_FOLDER), p.folder),
                };
                let label = crate::fs::known::display_name_for(pin).unwrap_or_else(|| util::file_name_of(pin));
                let expanded = app.tree.expanded.contains(pin);
                let has_children = app.tree.children.get(pin).map(|c| !c.is_empty());
                row(app, ui, Row {
                    id: Id::unique(("nav-pin", pin)),
                    depth: 0,
                    icon,
                    icon_color: color,
                    label: &label,
                    loc: Location::Folder(pin.clone()),
                    expandable: if has_children == Some(false) { None } else { Some(expanded) },
                    pinned: true,
                });
                if expanded {
                    children(app, ui, pin, 1);
                }
            }
            separator(ui);

            let this_pc = t("This PC").to_string();
            let open = app.tree.this_pc_expanded;
            let r = row(app, ui, Row {
                id: Id::unique("nav-thispc"),
                depth: 0,
                icon: icons::filled(icons::ICON_COMPUTER),
                icon_color: p.primary,
                label: &this_pc,
                loc: Location::ThisPc,
                expandable: Some(open),
                pinned: false,
            });
            if r {
                app.tree.this_pc_expanded = !open;
            }
            if app.tree.this_pc_expanded {
                let drives = app.drives.clone();
                for d in drives {
                    let name = d.display_name();
                    let expanded = app.tree.expanded.contains(&d.path);
                    row(app, ui, Row {
                        id: Id::unique(("nav-drive", &d.path)),
                        depth: 1,
                        icon: icons::drive_icon(d.kind),
                        icon_color: p.on_surface_variant,
                        label: &name,
                        loc: Location::Folder(d.path.clone()),
                        expandable: Some(expanded),
                        pinned: false,
                    });
                    if expanded {
                        children(app, ui, &d.path, 2);
                    }
                }
            }
            separator(ui);
            let bin = t("Recycle Bin").to_string();
            row(app, ui, Row {
                id: Id::unique("nav-bin"),
                depth: 0,
                icon: icons::filled(icons::ICON_DELETE),
                icon_color: p.on_surface_variant,
                label: &bin,
                loc: Location::RecycleBin,
                expandable: None,
                pinned: false,
            });
            ui.add_space(12.0);
        });
}

fn separator(ui: &mut Ui) {
    let p = widgets::pal();
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 13.0), Sense::hover());
    ui.painter().hline(r.x_range().shrink(16.0), r.center().y, Stroke::new(1.0, p.outline_variant));
}

fn children(app: &mut App, ui: &mut Ui, path: &PathBuf, depth: usize) {
    if depth > 24 {
        return;
    }
    let p = app.pal;
    match app.tree.children.get(path).cloned() {
        None => {
            app.request_tree(path);
            let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 26.0), Sense::hover());
            ui.painter().text(
                pos2(r.min.x + 16.0 + depth as f32 * 16.0 + 28.0, r.center().y),
                egui::Align2::LEFT_CENTER,
                "…",
                theme::body(12.0),
                p.on_surface_variant,
            );
        }
        Some(kids) => {
            for k in kids {
                let name = util::file_name_of(&k);
                let expanded = app.tree.expanded.contains(&k);
                let has_children = app.tree.children.get(&k).map(|c| !c.is_empty());
                let (icon, color) = match crate::fs::known::kind_of(&k) {
                    Some(kk) => (icons::known_icon(kk), icons::known_color(kk, &p)),
                    None => (icons::filled(icons::ICON_FOLDER), p.folder),
                };
                row(app, ui, Row {
                    id: Id::unique(("nav-dir", &k)),
                    depth,
                    icon,
                    icon_color: color,
                    label: &name,
                    loc: Location::Folder(k.clone()),
                    expandable: if has_children == Some(false) { None } else { Some(expanded) },
                    pinned: false,
                });
                if expanded {
                    children(app, ui, &k, depth + 1);
                }
            }
        }
    }
}

/// Draws one tree row. Returns true when the row was clicked and it has no
/// path (used by "This PC" to toggle).
fn row(app: &mut App, ui: &mut Ui, r: Row) -> bool {
    let p = app.pal;
    let h = if app.s.compact { 28.0 } else { 32.0 };
    let w = ui.available_width();
    let (rect, resp) = ui.allocate_exact_size(vec2(w, h), Sense::click());
    let row_rect = rect.shrink2(vec2(8.0, 0.0));
    let current = app.tab().loc.search_root() == &r.loc;
    let drag = egui::DragAndDrop::has_payload_of_type::<DragPayload>(ui.ctx());
    let is_drop = drag && resp.contains_pointer() && matches!(r.loc, Location::Folder(_));
    let painter = ui.painter();
    if is_drop {
        painter.rect_filled(row_rect, 16, p.primary_container);
    } else if current {
        painter.rect_filled(row_rect, 16, p.secondary_container);
    } else if resp.hovered() {
        painter.rect_filled(row_rect, 16, p.hover());
    }
    let indent = 12.0 + r.depth as f32 * 16.0;
    let chev_c = pos2(row_rect.min.x + indent + 8.0, rect.center().y);
    let mut chevron_clicked = false;
    if let Some(expanded) = r.expandable {
        let cr = Rect::from_center_size(chev_c, vec2(20.0, 20.0));
        let cresp = ui.interact(cr, r.id.with("chev"), Sense::click());
        let col = if cresp.hovered() { p.on_surface } else { p.on_surface_variant };
        icons::paint(ui.painter(), chev_c, if expanded { icons::ICON_KEYBOARD_ARROW_DOWN } else { icons::ICON_CHEVRON_RIGHT }, 18.0, col);
        if cresp.clicked() {
            chevron_clicked = true;
            if let Location::Folder(path) = &r.loc {
                app.cmds.push(Cmd::ExpandTree(path.clone()));
            }
        }
    }
    let painter = ui.painter();
    let fg = if current { p.on_secondary_container } else { p.on_surface };
    icons::paint(painter, pos2(chev_c.x + 22.0, rect.center().y), r.icon, 19.0, r.icon_color);
    let text_x = chev_c.x + 38.0;
    let max_w = row_rect.max.x - text_x - if r.pinned { 26.0 } else { 8.0 };
    let font = if current { theme::semibold(13.0) } else { theme::body(13.0) };
    let g = widgets::elided(ui, r.label, font, fg, max_w, 1);
    painter.galley(pos2(text_x, rect.center().y - g.size().y / 2.0), g, fg);
    if r.pinned && resp.hovered() {
        icons::paint(painter, pos2(row_rect.max.x - 14.0, rect.center().y), icons::outlined(icons::ICON_PUSH_PIN), 15.0, p.on_surface_variant);
    }

    let mut toggled = false;
    if resp.clicked() && !chevron_clicked {
        if matches!(r.loc, Location::ThisPc) && app.tab().loc == Location::ThisPc {
            toggled = true;
        } else {
            app.cmds.push(Cmd::Navigate(r.loc.clone()));
            if matches!(r.loc, Location::ThisPc) {
                app.tree.this_pc_expanded = true;
            }
        }
    }
    if resp.double_clicked() {
        if let Location::Folder(path) = &r.loc {
            if r.expandable.is_some() {
                app.cmds.push(Cmd::ExpandTree(path.clone()));
            }
        }
    }
    if resp.middle_clicked() {
        app.cmds.push(Cmd::NewTab(Some(r.loc.clone())));
    }
    if let (Some(payload), Location::Folder(dest)) = (resp.dnd_release_payload::<DragPayload>(), &r.loc) {
        let copy = ui.input(|i| i.modifiers.command) || !crate::ui::content::same_volume(&payload.paths, dest);
        let copy = copy && !ui.input(|i| i.modifiers.shift);
        app.cmds.push(Cmd::Drop {
            paths: payload.paths.clone(),
            dest: dest.clone(),
            copy,
        });
    }
    let loc = r.loc.clone();
    let pinned = r.pinned;
    resp.context_menu(|ui| {
        widgets::menu_frame(ui, 240.0);
        if widgets::menu_item(ui, Some(icons::ICON_OPEN_IN_NEW), t("Open"), None, true).clicked() {
            app.cmds.push(Cmd::Navigate(loc.clone()));
        }
        if widgets::menu_item(ui, Some(icons::ICON_TAB), t("Open in new tab"), None, true).clicked() {
            app.cmds.push(Cmd::NewTab(Some(loc.clone())));
        }
        if let Location::Folder(path) = &loc {
            if widgets::menu_item(ui, Some(icons::ICON_WEB_ASSET), t("Open in new window"), None, true).clicked() {
                app.cmds.push(Cmd::NewWindow(Some(path.clone())));
            }
            widgets::menu_separator(ui);
            let is_pinned = pinned || app.pins.iter().any(|x| util::paths_equal(x, path));
            if is_pinned {
                if widgets::menu_item(ui, Some(icons::ICON_PUSH_PIN), t("Unpin from Quick access"), None, true).clicked() {
                    app.cmds.push(Cmd::Unpin(path.clone()));
                }
            } else if widgets::menu_item(ui, Some(icons::ICON_PUSH_PIN), t("Pin to Quick access"), None, true).clicked() {
                app.cmds.push(Cmd::Pin(path.clone()));
            }
            let paste_ok = app.clip.is_some() || app.clipboard_has_files;
            if widgets::menu_item(ui, Some(icons::ICON_CONTENT_PASTE), t("Paste"), None, paste_ok).clicked() {
                app.cmds.push(Cmd::PasteInto(path.clone()));
            }
            if widgets::menu_item(ui, Some(icons::ICON_TERMINAL), t("Open in Terminal"), None, true).clicked() {
                app.cmds.push(Cmd::OpenTerminal(path.clone()));
            }
            if widgets::menu_item(ui, Some(icons::ICON_STAR), t("Add to favorites"), None, true).clicked() {
                app.cmds.push(Cmd::AddFavorite(path.clone()));
            }
            widgets::menu_separator(ui);
            if widgets::menu_item(ui, Some(icons::ICON_INFO), t("Properties"), None, true).clicked() {
                app.cmds.push(Cmd::Properties(vec![path.clone()]));
            }
        } else if matches!(loc, Location::RecycleBin) {
            widgets::menu_separator(ui);
            if widgets::menu_item(ui, Some(icons::ICON_DELETE_FOREVER), t("Empty Recycle Bin"), None, true).clicked() {
                app.cmds.push(Cmd::EmptyTrash);
            }
        }
    });
    toggled
}
