//! Modal dialogs (Material 3), file operation progress cards, snackbars and
//! the drag & drop ghost.

use crate::app::{App, Cmd, Dialog, DragPayload};
use crate::events::ConflictChoice;
use crate::i18n::{t, Lang};
use crate::settings::{Accent, ThemePref, ACCENTS};
use crate::ui::icons;
use crate::ui::theme;
use crate::ui::widgets;
use crate::util;
use egui::{pos2, vec2, Align2, Color32, Frame, Id, Margin, Modal, Rect, Sense, Stroke, StrokeKind, Ui};

fn dialog_frame(p: &theme::Palette) -> Frame {
    Frame::new()
        .fill(p.surface_container)
        .corner_radius(28)
        .inner_margin(Margin::same(24))
        .shadow(egui::Shadow {
            offset: [0, 12],
            blur: 40,
            spread: 0,
            color: p.shadow,
        })
}

fn title(ui: &mut Ui, icon: Option<icons::Icon>, text: &str) {
    let p = widgets::pal();
    ui.horizontal(|ui| {
        if let Some(i) = icon {
            ui.label(egui::RichText::new(i.codepoint).font(icons::font(i, 24.0)).color(p.primary));
        }
        ui.label(egui::RichText::new(text).font(theme::semibold(20.0)).color(p.on_surface));
    });
    ui.add_space(12.0);
}

fn buttons_right(ui: &mut Ui, f: impl FnOnce(&mut Ui)) {
    ui.add_space(16.0);
    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        f(ui);
    });
}

pub fn show(app: &mut App, ctx: &egui::Context) {
    conflict(app, ctx);
    let Some(dialog) = app.dialog.take() else {
        return;
    };
    let p = app.pal;
    let mut keep = true;
    let mut next: Option<Dialog> = None;
    let resp = Modal::new(Id::unique("modal-dialog"))
        .frame(dialog_frame(&p))
        .backdrop_color(p.scrim)
        .show(ctx, |ui| match &dialog {
            Dialog::ConfirmDelete { paths, permanent } => {
                ui.set_width(420.0);
                title(ui, Some(icons::ICON_DELETE_FOREVER), if *permanent { t("Delete permanently") } else { t("Delete") });
                let q = if paths.len() == 1 {
                    t("Are you sure you want to permanently delete this item?")
                } else {
                    t("Are you sure you want to permanently delete these items?")
                };
                ui.label(egui::RichText::new(q).color(p.on_surface_variant));
                ui.add_space(8.0);
                let what = if paths.len() == 1 {
                    util::file_name_of(&paths[0])
                } else {
                    format!("{} {}", paths.len(), t("items"))
                };
                ui.label(egui::RichText::new(what).font(theme::semibold(14.0)).color(p.on_surface));
                buttons_right(ui, |ui| {
                    if widgets::filled_button(ui, t("Yes")).clicked() || ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                        app.cmds.push(Cmd::DoDelete {
                            paths: paths.clone(),
                            permanent: *permanent,
                        });
                        keep = false;
                    }
                    if widgets::outlined_button(ui, t("No")).clicked() {
                        keep = false;
                    }
                });
            }
            Dialog::ConfirmPurge { all } => {
                ui.set_width(420.0);
                title(ui, Some(icons::ICON_DELETE_FOREVER), if *all { t("Empty Recycle Bin") } else { t("Delete permanently") });
                let q = if *all {
                    t("Are you sure you want to permanently delete all items in the Recycle Bin?")
                } else {
                    t("Are you sure you want to permanently delete these items?")
                };
                ui.label(egui::RichText::new(q).color(p.on_surface_variant));
                buttons_right(ui, |ui| {
                    if widgets::filled_button(ui, t("Yes")).clicked() || ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                        app.cmds.push(Cmd::DoPurge { all: *all });
                        keep = false;
                    }
                    if widgets::outlined_button(ui, t("No")).clicked() {
                        keep = false;
                    }
                });
            }
            Dialog::Error { title: tt, message } => {
                ui.set_width(440.0);
                title(ui, Some(icons::ICON_ERROR), tt);
                egui::ScrollArea::vertical().max_height(300.0).show(ui, |ui| {
                    ui.add(egui::Label::new(egui::RichText::new(message).color(p.on_surface_variant)).wrap());
                });
                buttons_right(ui, |ui| {
                    if widgets::filled_button(ui, t("OK")).clicked() || ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                        keep = false;
                    }
                });
            }
            Dialog::Properties(ps) => {
                ui.set_width(460.0);
                properties(ui, ps, &p);
                buttons_right(ui, |ui| {
                    if widgets::filled_button(ui, t("OK")).clicked() {
                        keep = false;
                    }
                });
            }
            Dialog::Options => {
                ui.set_width(560.0);
                options(app, ui);
                buttons_right(ui, |ui| {
                    if widgets::filled_button(ui, t("Close")).clicked() {
                        keep = false;
                    }
                });
            }
            Dialog::EditFavorite(idx) => {
                ui.set_width(460.0);
                title(ui, Some(icons::ICON_STAR), t("Customize favorite"));
                if !crate::ui::favbar::edit_ui(app, ui, *idx) {
                    keep = false;
                }
                buttons_right(ui, |ui| {
                    if widgets::filled_button(ui, t("Close")).clicked() || ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                        keep = false;
                    }
                });
            }
            Dialog::Shortcuts => {
                ui.set_width(520.0);
                title(ui, Some(icons::ICON_KEYBOARD), t("Keyboard shortcuts"));
                shortcuts(ui);
                buttons_right(ui, |ui| {
                    if widgets::filled_button(ui, t("Close")).clicked() {
                        keep = false;
                    }
                });
            }
        });
    if resp.should_close() {
        keep = false;
    }
    if let Dialog::Properties(ps) = &dialog {
        if !keep {
            ps.cancel.store(true, std::sync::atomic::Ordering::Relaxed);
        }
    }
    if keep {
        app.dialog = Some(dialog);
    } else if let Some(n) = next.take() {
        app.dialog = Some(n);
    }
}

fn kv(ui: &mut Ui, k: &str, v: &str) {
    let p = widgets::pal();
    if v.is_empty() {
        return;
    }
    ui.horizontal_top(|ui| {
        ui.add_sized(vec2(130.0, 18.0), egui::Label::new(egui::RichText::new(k).color(p.on_surface_variant)));
        let g = widgets::wrapped(ui, v, theme::body(13.5), p.on_surface, ui.available_width(), 4);
        let (r, _) = ui.allocate_exact_size(g.size(), Sense::hover());
        ui.painter().galley(r.min, g, p.on_surface);
    });
    ui.add_space(4.0);
}

fn properties(ui: &mut Ui, ps: &crate::app::PropsState, p: &theme::Palette) {
    let (name, icon_entry) = match &ps.entry {
        Some(e) => (e.name.to_string(), Some(e.clone())),
        None => (format!("{} {}", ps.paths.len(), t("items")), None),
    };
    ui.horizontal(|ui| {
        let (r, _) = ui.allocate_exact_size(vec2(48.0, 48.0), Sense::hover());
        match &icon_entry {
            Some(e) => icons::paint_entry_icon(ui.painter(), r, e, p, 1.0),
            None => {
                icons::paint(ui.painter(), r.center(), icons::filled(icons::ICON_FOLDER_COPY), 40.0, p.folder);
            }
        }
        ui.add_space(8.0);
        ui.vertical(|ui| {
            ui.label(egui::RichText::new(&name).font(theme::semibold(16.0)).color(p.on_surface));
            ui.label(egui::RichText::new(t("Properties")).color(p.on_surface_variant));
        });
    });
    ui.add_space(12.0);
    ui.separator();
    ui.add_space(8.0);
    if let Some(e) = &ps.entry {
        kv(ui, t("Type"), &e.type_name());
        let loc = e
            .extra
            .as_ref()
            .map(|x| x.location.clone())
            .or_else(|| e.path.parent().map(|x| x.to_string_lossy().into_owned()))
            .unwrap_or_default();
        kv(ui, t("Location"), &loc);
    }
    let calc = if ps.done { String::new() } else { format!(" — {}", t("Calculating...")) };
    kv(ui, t("Size"), &format!("{}{}", util::format_size_exact(ps.size), calc));
    if ps.files + ps.dirs > 0 || ps.entry.as_ref().is_some_and(|e| e.is_dir) {
        kv(
            ui,
            t("Contains"),
            &format!("{} {}, {} {}", util::format_count(ps.files), t("Files"), util::format_count(ps.dirs), t("Folders")),
        );
    }
    if let Some((w, h)) = ps.dims {
        kv(ui, t("Dimensions"), &format!("{w} × {h}"));
    }
    if let Some(e) = &ps.entry {
        ui.add_space(4.0);
        ui.separator();
        ui.add_space(8.0);
        if let Some(x) = &e.extra {
            if x.deleted > 0 {
                kv(ui, t("Date deleted"), &util::format_date_long(x.deleted));
            }
        }
        kv(ui, t("Created"), &util::format_date_long(e.created));
        kv(ui, t("Modified"), &util::format_date_long(e.modified));
        if let Ok(md) = std::fs::metadata(&e.path) {
            if let Ok(a) = md.accessed() {
                kv(ui, t("Accessed"), &util::format_date_long(util::system_time_to_unix(a)));
            }
        }
        let mut attrs = Vec::new();
        if e.attrs & crate::model::ATTR_READONLY != 0 {
            attrs.push(t("Read-only"));
        }
        if e.is_hidden() {
            attrs.push(t("Hidden"));
        }
        if e.is_system() {
            attrs.push(t("System"));
        }
        kv(ui, t("Attributes"), &attrs.join(", "));
    }
    if !ps.done {
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(100));
    }
}

fn options(app: &mut App, ui: &mut Ui) {
    let p = app.pal;
    title(ui, Some(icons::ICON_TUNE), t("Folder Options"));
    let mut changed = false;
    let mut theme_changed = false;
    ui.set_max_width(560.0);
    egui::ScrollArea::vertical().max_height(520.0).max_width(560.0).show(ui, |ui| {
        ui.set_max_width(528.0);
        widgets::section_title(ui, t("Appearance"));
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.label(t("Theme"));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                for (pref, label, icon) in [
                    (ThemePref::Dark, t("Dark"), icons::ICON_DARK_MODE),
                    (ThemePref::Light, t("Light"), icons::ICON_LIGHT_MODE),
                    (ThemePref::System, t("System default"), icons::ICON_BRIGHTNESS_AUTO),
                ] {
                    let sel = app.s.theme == pref;
                    let v = if sel { widgets::Variant::Tonal } else { widgets::Variant::Text };
                    if widgets::pill_button(ui, Some(icon), label, false, true, v).clicked() && !sel {
                        app.s.theme = pref;
                        theme_changed = true;
                    }
                }
            });
        });
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.label(t("Accent color"));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                for &(r, g, b) in ACCENTS.iter().rev() {
                    let sel = app.s.accent == Accent::Rgb(r, g, b);
                    let (rect, resp) = ui.allocate_exact_size(vec2(26.0, 26.0), Sense::click());
                    ui.painter().circle_filled(rect.center(), 12.0, Color32::from_rgb(r, g, b));
                    if sel {
                        ui.painter().circle_stroke(rect.center(), 12.5, Stroke::new(2.5, p.on_surface));
                    }
                    if resp.clicked() {
                        app.s.accent = Accent::Rgb(r, g, b);
                        theme_changed = true;
                    }
                }
                if cfg!(windows) {
                    let sel = app.s.accent == Accent::System;
                    let v = if sel { widgets::Variant::Tonal } else { widgets::Variant::Text };
                    if widgets::pill_button(ui, Some(icons::ICON_PALETTE), "Windows", false, true, v).clicked() {
                        app.s.accent = Accent::System;
                        theme_changed = true;
                    }
                }
            });
        });
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.label(t("Language"));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                for (val, label) in [(Some(Lang::Fr), "Français"), (Some(Lang::En), "English"), (None, t("Automatic"))] {
                    let sel = app.s.lang == val;
                    let v = if sel { widgets::Variant::Tonal } else { widgets::Variant::Text };
                    if widgets::pill_button(ui, None, label, false, true, v).clicked() && !sel {
                        app.s.lang = val;
                        crate::i18n::set_lang(val.unwrap_or_else(crate::i18n::detect_system_lang));
                        changed = true;
                    }
                }
            });
        });
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.label(t("UI scale"));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                for s in [1.25f32, 1.1, 1.0, 0.9] {
                    let sel = (app.s.ui_scale - s).abs() < 0.01;
                    let v = if sel { widgets::Variant::Tonal } else { widgets::Variant::Text };
                    if widgets::pill_button(ui, None, &format!("{}%", (s * 100.0).round()), false, true, v).clicked() {
                        app.s.ui_scale = s;
                        changed = true;
                    }
                }
            });
        });
        ui.add_space(10.0);
        ui.separator();
        widgets::section_title(ui, t("View"));
        changed |= widgets::switch_row(ui, t("Hidden items"), &mut app.s.show_hidden);
        changed |= widgets::switch_row(ui, t("File name extensions"), &mut app.s.show_extensions);
        changed |= widgets::switch_row(ui, t("Item check boxes"), &mut app.s.checkboxes);
        changed |= widgets::switch_row(ui, t("Compact view"), &mut app.s.compact);
        changed |= widgets::switch_row(ui, t("Show thumbnails instead of icons"), &mut app.s.thumbnails);
        if cfg!(windows) {
            changed |= widgets::switch_row(ui, t("Use system file icons"), &mut app.s.system_icons);
        }
        ui.add_space(10.0);
        ui.separator();
        widgets::section_title(ui, t("Behavior"));
        changed |= widgets::switch_row(ui, t("Single-click to open an item"), &mut app.s.single_click);
        changed |= widgets::switch_row(ui, t("Display delete confirmation dialog"), &mut app.s.confirm_delete);
        ui.add_space(10.0);
        ui.separator();
        widgets::section_title(ui, t("Quick access"));
        ui.label(
            egui::RichText::new(t("Pinned folders go to Quick access, pinned files to the favorites bar."))
                .font(theme::body(12.0))
                .color(p.on_surface_variant),
        );
        ui.add_space(4.0);
        let r = widgets::pill_button(
            ui,
            Some(icons::ICON_PUSH_PIN),
            t("Import pinned items from Windows Explorer"),
            false,
            cfg!(windows),
            widgets::Variant::Outlined,
        );
        if r.clicked() {
            app.cmds.push(Cmd::ImportExplorerPins);
        }
        if !cfg!(windows) {
            r.on_disabled_hover_text(t("Only available on Windows"));
        }
        ui.add_space(10.0);
        ui.separator();
        widgets::section_title(ui, t("Search index"));
        let st = crate::index::status();
        let status = if let Some(r) = &st.crawling {
            format!("{} {} · {}", t("Indexing"), r.display(), util::format_count(st.crawled as u64))
        } else {
            format!("{} · {} {}", t("Index ready"), util::format_count(st.total as u64), t("files indexed"))
        };
        ui.label(egui::RichText::new(status).color(p.on_surface_variant));
        ui.add_space(4.0);
        ui.label(t("Indexed locations"));
        let mut remove = None;
        for (i, r) in app.s.index_roots.iter().enumerate() {
            ui.horizontal(|ui| {
                icons::paint(ui.painter(), ui.cursor().min + vec2(10.0, 12.0), icons::filled(icons::ICON_FOLDER), 18.0, p.folder);
                ui.add_space(24.0);
                let g = widgets::elided(ui, &r.to_string_lossy(), theme::body(13.5), p.on_surface, ui.available_width() - 40.0, 1);
                let (rr, _) = ui.allocate_exact_size(g.size(), Sense::hover());
                ui.painter().galley(rr.min, g, p.on_surface);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if widgets::icon_button_sized(ui, icons::ICON_CLOSE, 28.0, 16.0, t("Remove"), true, false).clicked() {
                        remove = Some(i);
                    }
                });
            });
        }
        let mut reindex = false;
        if let Some(i) = remove {
            app.s.index_roots.remove(i);
            reindex = true;
        }
        ui.horizontal(|ui| {
            let cur = app.tab().loc.path().map(|x| x.to_path_buf());
            if let Some(cur) = cur {
                if widgets::outlined_button(ui, t("Add current folder")).clicked()
                    && !app.s.index_roots.iter().any(|r| util::paths_equal(r, &cur))
                {
                    app.s.index_roots.push(cur);
                    reindex = true;
                }
            }
            if widgets::outlined_button(ui, t("Rebuild index")).clicked() {
                crate::index::rebuild();
            }
        });
        if reindex {
            crate::index::configure(app.s.index_roots.clone());
            crate::index::rebuild();
            changed = true;
        }
        ui.add_space(10.0);
        ui.separator();
        widgets::section_title(ui, t("Cache"));
        let db_path = crate::db::path().map(|p| p.display().to_string()).unwrap_or_default();
        kv(ui, t("Database"), &format!("{} ({})", db_path, util::format_size(crate::db::db_file_size())));
        kv(ui, t("Thumbnails"), &format!("{} {}", util::format_count(app.thumb_count.max(0) as u64), t("thumbnails cached")));
        if widgets::outlined_button(ui, t("Clear thumbnail cache")).clicked() {
            crate::db::send(crate::db::DbCmd::ClearThumbs);
            crate::thumbs::clear_memory();
            app.thumb_count = 0;
        }
    });
    if theme_changed {
        app.force_theme_refresh();
        changed = true;
    }
    if changed {
        for t in &mut app.tabs {
            t.view_dirty = true;
        }
        app.mark_settings_dirty();
    }
}

fn shortcuts(ui: &mut Ui) {
    let rows: &[(&str, &str)] = &[
        ("Ctrl+T / Ctrl+W", "New tab / Close tab"),
        ("Ctrl+Tab", "Next tab"),
        ("Ctrl+N", "Open in new window"),
        ("Alt+← / Alt+→ / Alt+↑", "Back / Forward / Up"),
        ("Backspace", "Back"),
        ("F5", "Refresh"),
        ("Ctrl+L, Alt+D, F4", "Address bar"),
        ("Ctrl+F, F3", "Find in this folder"),
        ("Ctrl+K, Ctrl+P", "Quick search"),
        ("Ctrl+Shift+P", "Commands"),
        ("Ctrl+Shift+N", "New folder"),
        ("F2", "Rename"),
        ("Del / Shift+Del", "Delete / Delete permanently"),
        ("Ctrl+C / Ctrl+X / Ctrl+V", "Copy / Cut / Paste"),
        ("Ctrl+Shift+C", "Copy as path"),
        ("Ctrl+Z", "Undo"),
        ("Ctrl+A", "Select all"),
        ("Alt+Enter", "Properties"),
        ("Alt+P / Alt+Shift+P", "Preview pane / Details pane"),
        ("Ctrl+Shift+1…8", "View"),
        ("Ctrl+Wheel", "View"),
    ];
    let p = widgets::pal();
    egui::Grid::new("shortcuts").num_columns(2).spacing(vec2(24.0, 6.0)).show(ui, |ui| {
        for (k, v) in rows {
            ui.label(egui::RichText::new(*k).font(theme::semibold(12.5)).color(p.primary));
            ui.label(egui::RichText::new(t_dyn(v)).color(p.on_surface));
            ui.end_row();
        }
    });
}

fn t_dyn(s: &str) -> String {
    s.split(" / ")
        .map(|part| {
            // Translate the known command names that are in the table.
            let known: &[&'static str] = &[
                "New tab", "Close tab", "Back", "Forward", "Up", "Refresh", "Search", "New folder", "Rename", "Delete",
                "Delete permanently", "Copy", "Cut", "Paste", "Copy as path", "Undo", "Select all", "Properties",
                "Preview pane", "Details pane", "View", "Open in new window", "Find in this folder", "Quick search",
                "Commands",
            ];
            known
                .iter()
                .find(|k| **k == part)
                .map(|k| t(k).to_string())
                .unwrap_or_else(|| part.to_string())
        })
        .collect::<Vec<_>>()
        .join(" / ")
}

fn conflict(app: &mut App, ctx: &egui::Context) {
    let Some(c) = app.conflict.as_mut() else { return };
    let p = app.pal;
    let mut choice: Option<ConflictChoice> = None;
    let mut apply_all = c.apply_all;
    let src_name = util::file_name_of(&c.req.dst);
    let dst_dir = c.req.dst.parent().map(util::file_name_of).unwrap_or_default();
    let (ss, ds, sm, dm) = (c.req.src_size, c.req.dst_size, c.req.src_modified, c.req.dst_modified);
    Modal::new(Id::unique("conflict-dialog"))
        .frame(dialog_frame(&p))
        .backdrop_color(p.scrim)
        .show(ctx, |ui| {
            ui.set_width(480.0);
            title(ui, Some(icons::ICON_FILE_COPY), t("Replace or Skip Files"));
            ui.label(egui::RichText::new(format!("{} \"{}\" ({})", t("The destination already has a file named"), src_name, dst_dir)).color(p.on_surface_variant));
            ui.add_space(12.0);
            let opt = |ui: &mut Ui, icon: icons::Icon, label: &str, detail: &str| -> bool {
                let w = ui.available_width();
                let (r, resp) = ui.allocate_exact_size(vec2(w, 56.0), Sense::click());
                ui.painter().rect_filled(r, 14, if resp.hovered() { p.secondary_container } else { p.surface_high });
                icons::paint(ui.painter(), pos2(r.min.x + 26.0, r.center().y), icon, 22.0, p.primary);
                ui.painter().text(pos2(r.min.x + 52.0, r.center().y - 9.0), Align2::LEFT_CENTER, label, theme::semibold(13.5), p.on_surface);
                ui.painter().text(pos2(r.min.x + 52.0, r.center().y + 10.0), Align2::LEFT_CENTER, detail, theme::body(11.5), p.on_surface_variant);
                ui.add_space(6.0);
                resp.clicked()
            };
            let src_detail = format!("{} · {}", util::format_size(ss), util::format_date(sm));
            let dst_detail = format!("{} · {}", util::format_size(ds), util::format_date(dm));
            if opt(ui, icons::ICON_SWAP_HORIZ, t("Replace"), &src_detail) {
                choice = Some(ConflictChoice::Replace);
            }
            if opt(ui, icons::ICON_BLOCK, t("Skip"), &dst_detail) {
                choice = Some(ConflictChoice::Skip);
            }
            if opt(ui, icons::ICON_FILE_COPY, t("Keep both"), &src_name) {
                choice = Some(ConflictChoice::KeepBoth);
            }
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                widgets::switch(ui, &mut apply_all);
                ui.label(t("Do this for all conflicts"));
            });
            buttons_right(ui, |ui| {
                if widgets::outlined_button(ui, t("Cancel")).clicked() {
                    choice = Some(ConflictChoice::Cancel);
                }
            });
        });
    c.apply_all = apply_all;
    if let Some(ch) = choice {
        app.reply_conflict(ch);
    }
}

/// Progress cards for running file operations (bottom-right).
pub fn progress(app: &mut App, ctx: &egui::Context) {
    let ops = crate::fs::ops::active();
    if ops.is_empty() {
        return;
    }
    let p = app.pal;
    let screen = ctx.content_rect();
    egui::Area::new(Id::unique("ops-progress"))
        .order(egui::Order::Foreground)
        .anchor(Align2::RIGHT_BOTTOM, vec2(-20.0, -44.0))
        .show(ctx, |ui| {
            for op in ops {
                let (title, frac, current, cancel, scanning, elapsed, done_b, total_b) = {
                    let s = op.lock();
                    let frac = if s.total_bytes > 0 {
                        Some(s.done_bytes as f32 / s.total_bytes as f32)
                    } else if s.total_items > 0 && !s.scanning && matches!(s.kind, crate::fs::ops::OpKind::Delete) {
                        Some(s.done_items as f32 / s.total_items as f32)
                    } else {
                        None
                    };
                    (s.title.clone(), frac, s.current.clone(), s.cancel.clone(), s.scanning, s.started.elapsed(), s.done_bytes, s.total_bytes)
                };
                if elapsed.as_millis() < 400 {
                    continue; // quick operations don't flash a card
                }
                Frame::new()
                    .fill(p.surface_high)
                    .corner_radius(16)
                    .inner_margin(Margin::same(16))
                    .shadow(egui::Shadow {
                        offset: [0, 6],
                        blur: 24,
                        spread: 0,
                        color: p.shadow,
                    })
                    .show(ui, |ui| {
                        ui.set_width(340.0f32.min(screen.width() - 40.0));
                        ui.horizontal(|ui| {
                            ui.label(egui::RichText::new(&title).font(theme::semibold(13.0)).color(p.on_surface));
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if widgets::icon_button_sized(ui, icons::ICON_CLOSE, 26.0, 16.0, t("Cancel"), true, false).clicked() {
                                    cancel.store(true, std::sync::atomic::Ordering::Relaxed);
                                }
                            });
                        });
                        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 6.0), Sense::hover());
                        widgets::progress_bar(ui, r, frac, p.primary, p.surface_highest);
                        let sub = if scanning {
                            t("Preparing...").to_string()
                        } else if total_b > 0 {
                            let speed = done_b as f64 / elapsed.as_secs_f64().max(0.1);
                            let remain = if speed > 0.0 { (total_b - done_b.min(total_b)) as f64 / speed } else { 0.0 };
                            format!(
                                "{} / {} · {}/s · {} s {} · {}",
                                util::format_size(done_b),
                                util::format_size(total_b),
                                util::format_size(speed as u64),
                                remain.round(),
                                t("remaining"),
                                current
                            )
                        } else {
                            current
                        };
                        let g = widgets::elided(ui, &sub, theme::body(11.5), p.on_surface_variant, ui.available_width(), 1);
                        ui.add_space(4.0);
                        let (r, _) = ui.allocate_exact_size(g.size(), Sense::hover());
                        ui.painter().galley(r.min, g, p.on_surface_variant);
                    });
                ui.add_space(8.0);
            }
        });
}

/// Material snackbars (bottom-center).
pub fn toasts(app: &mut App, ctx: &egui::Context) {
    if app.toasts.is_empty() {
        return;
    }
    let p = app.pal;
    let inverse_bg = if p.dark { p.on_surface } else { Color32::from_rgb(0x31, 0x30, 0x33) };
    let inverse_fg = if p.dark { p.surface } else { Color32::from_rgb(0xF4, 0xEF, 0xF4) };
    egui::Area::new(Id::unique("toasts"))
        .order(egui::Order::Tooltip)
        .anchor(Align2::CENTER_BOTTOM, vec2(0.0, -48.0))
        .show(ctx, |ui| {
            for (msg, _) in app.toasts.iter() {
                Frame::new()
                    .fill(inverse_bg)
                    .corner_radius(8)
                    .inner_margin(Margin::symmetric(16, 12))
                    .show(ui, |ui| {
                        ui.label(egui::RichText::new(msg).color(inverse_fg));
                    });
                ui.add_space(6.0);
            }
        });
}

/// Ghost following the pointer while dragging items.
pub fn drag_ghost(app: &App, ctx: &egui::Context) {
    let Some(payload) = egui::DragAndDrop::payload::<DragPayload>(ctx) else { return };
    let Some(pos) = ctx.pointer_latest_pos() else { return };
    let p = app.pal;
    let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Tooltip, Id::unique("drag-ghost")));
    let copy = ctx.input(|i| i.modifiers.command);
    let n = payload.paths.len();
    let label = if n == 1 {
        util::file_name_of(&payload.paths[0])
    } else {
        format!("{} {}", n, t("items"))
    };
    let verb = if copy { t("Copy") } else { "→" };
    let text = format!("{verb}  {label}");
    let galley = painter.layout_no_wrap(text, theme::body(12.5), p.on_primary_container);
    let r = Rect::from_min_size(pos + vec2(14.0, 14.0), galley.size() + vec2(44.0, 16.0));
    painter.rect_filled(r.translate(vec2(0.0, 3.0)), 12, p.shadow);
    painter.rect_filled(r, 12, p.primary_container);
    icons::paint(&painter, pos2(r.min.x + 18.0, r.center().y), icons::filled(if n > 1 { icons::ICON_FILE_COPY } else { icons::ICON_DRAFT }), 16.0, p.on_primary_container);
    painter.galley(pos2(r.min.x + 32.0, r.center().y - galley.size().y / 2.0), galley, p.on_primary_container);
    if n > 1 {
        let b = pos2(r.max.x - 2.0, r.min.y + 2.0);
        painter.circle_filled(b, 10.0, p.primary);
        painter.text(b, Align2::CENTER_CENTER, n.to_string(), theme::semibold(11.0), p.on_primary);
    }
    let _ = StrokeKind::Inside;
}
