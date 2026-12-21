//! Right pane: Preview pane (image / text) or Details pane (properties).

use crate::app::App;
use crate::preview::DocRes;
use crate::i18n::t;
use crate::model::{FileEntry, FileKind, Location};
use crate::ui::icons;
use crate::ui::theme;
use crate::ui::widgets;
use crate::util;
use egui::{pos2, vec2, Align2, Rect, ScrollArea, Sense, Ui};

pub fn show(app: &mut App, ui: &mut Ui) {
    let p = app.pal;
    let rect = ui.max_rect();
    // Claim the full panel so egui keeps its width (it sizes panels to their content).
    ui.expand_to_include_rect(rect);
    ui.painter().rect_filled(rect, 16, p.card);
    let inner = rect.shrink(16.0);
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(inner).layout(egui::Layout::top_down(egui::Align::Min)));
    let ui = &mut child;
    if app.s.preview_pane {
        preview(app, ui);
    } else {
        details(app, ui);
    }
}

fn centered_message(ui: &mut Ui, icon: icons::Icon, msg: &str) {
    let p = widgets::pal();
    let r = ui.max_rect();
    let c = r.center() - vec2(0.0, 30.0);
    icons::paint(ui.painter(), c, icons::outlined(icon), 44.0, p.on_surface_variant.gamma_multiply(0.6));
    let g = widgets::elided_centered(ui, msg, theme::body(13.0), p.on_surface_variant, r.width() - 20.0, 4);
    ui.painter().galley(pos2(widgets::center_x(&g, c.x), c.y + 36.0), g, p.on_surface_variant);
}

fn preview(app: &mut App, ui: &mut Ui) {
    let p = app.pal;
    let area = ui.max_rect();
    // Resolution for the next document preview (an A4 page fitted in the pane).
    let (factor, max_pixels) = app.s.pdf_render_params();
    let ppp = ui.ctx().pixels_per_point();
    let fit_long = (area.height() - 118.0).min(area.width() * 1.414).max(100.0);
    app.preview_res = DocRes { max_px: (fit_long * ppp * factor) as u32, max_pixels };

    let sel = app.tab().single_selected().cloned();
    let Some(e) = sel.filter(|e| !e.is_dir) else {
        centered_message(ui, icons::ICON_PREVIEW, t("Select a file to preview."));
        return;
    };
    if !app.s.preview_handlers {
        centered_message(ui, icons::ICON_PREVIEW, t("Preview handlers are turned off in Options."));
        return;
    }
    if app.editor.as_ref().is_some_and(|d| d.path == e.path) {
        editor(app, ui);
        return;
    }
    if let Some(tex) = app.preview.tex.clone() {
        let page = app.preview.page;
        let doc = page.is_some();
        let size = tex.size_vec2();
        let bottom = if doc { 118.0 } else { 50.0 };
        let view = Rect::from_min_max(area.min, pos2(area.max.x, area.max.y - bottom));
        let mut fit = (view.width() / size.x).min(view.height() / size.y);
        if !doc {
            fit = fit.min(2.0);
        }
        let fit_draw = size * fit;
        let zoom = if doc { app.preview.zoom.max(1.0) } else { 1.0 };
        let draw = fit_draw * zoom;
        if doc {
            sharpen(app, ui, page.map_or(0, |p| p.0), draw, factor, max_pixels);
        }
        let mut zoom_to: Option<(f32, Option<egui::Pos2>)> = None;
        let page_resp = if zoom <= 1.0 {
            let r = Rect::from_center_size(view.center(), draw);
            egui::Image::new((tex.id(), draw)).corner_radius(if doc { 2 } else { 8 }).paint_at(ui, r);
            app.preview.page_rect = Some(r);
            if doc {
                ui.painter().rect_stroke(r, 2, egui::Stroke::new(1.0, p.outline_variant), egui::StrokeKind::Outside);
            }
            Some(ui.interact(r, egui::Id::unique("preview-page"), Sense::click()))
        } else {
            // Zoomed page: scrolls in both directions, drag to move it.
            let mut sa = ScrollArea::both().id_salt("preview-zoom").auto_shrink(false);
            if let Some(off) = app.preview.pan_to.take() {
                sa = sa.scroll_offset(off);
            }
            let mut child = ui.new_child(egui::UiBuilder::new().max_rect(view).layout(egui::Layout::top_down(egui::Align::Min)));
            let out = sa.show(&mut child, |ui| {
                let content = vec2(draw.x.max(ui.available_width()), draw.y.max(ui.available_height()));
                let (rect, resp) = ui.allocate_exact_size(content, Sense::click_and_drag());
                let r = Rect::from_center_size(rect.center(), draw);
                egui::Image::new((tex.id(), draw)).corner_radius(2).paint_at(ui, r);
                ui.painter().rect_stroke(r, 2, egui::Stroke::new(1.0, p.outline_variant), egui::StrokeKind::Outside);
                app.preview.page_rect = Some(r);
                if resp.dragged() {
                    ui.scroll_with_delta(resp.drag_delta());
                    ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
                } else if resp.hovered() {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
                }
                resp
            });
            app.preview.offset = out.state.clamped_offset();
            Some(out.inner)
        };
        if doc {
            if let Some(resp) = &page_resp {
                if resp.double_clicked() {
                    // Double-click: fit <-> 200 % at the pointer.
                    let to = if zoom > 1.0 { 1.0 } else { 2.0 };
                    zoom_to = Some((to, resp.interact_pointer_pos()));
                }
            }
            // Ctrl + mouse wheel (or pinch) over the page.
            let hover = ui.input(|i| i.pointer.hover_pos()).filter(|pos| view.contains(*pos));
            let zd = ui.input(|i| i.zoom_delta());
            if hover.is_some() && (zd - 1.0).abs() > 1e-3 {
                zoom_to = Some((zoom * zd, hover));
            }
        }
        if app.preview.loading && !app.preview.rerender {
            if let Some(r) = app.preview.page_rect {
                ui.painter().rect_filled(r.intersect(view), 2, p.card.gamma_multiply(0.35));
            }
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(60));
        } else if app.preview.rerender {
            // Sharper page on its way: small spinner, the page stays visible.
            let sr = Rect::from_center_size(pos2(view.max.x - 18.0, view.min.y + 18.0), vec2(18.0, 18.0));
            ui.put(sr, egui::Spinner::new().size(16.0).color(p.primary));
        }
        let mut caption = e.name.to_string();
        if let (Some((w, h)), None) = (app.preview.dims, page) {
            caption = format!("{caption}\n{w} × {h}");
        }
        let g = widgets::elided_centered(ui, &caption, theme::body(12.0), p.on_surface_variant, area.width(), 2);
        ui.painter().galley(pos2(widgets::center_x(&g, area.center().x), area.max.y - 40.0), g, p.on_surface_variant);
        // PDF: zoom and page navigation.
        if let Some((cur, total)) = page {
            let zbar = Rect::from_center_size(pos2(area.center().x, area.max.y - 96.0), vec2(188.0, 30.0));
            ui.scope_builder(egui::UiBuilder::new().max_rect(zbar).layout(egui::Layout::left_to_right(egui::Align::Center)), |ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                if widgets::icon_button_sized(ui, icons::ICON_ZOOM_OUT, 28.0, 20.0, t("Zoom out"), zoom > 1.0, false).clicked() {
                    zoom_to = Some((zoom / 1.25, None));
                }
                let label = if zoom <= 1.0 { t("Fit").to_string() } else { format!("{:.0} %", zoom * 100.0) };
                let g = widgets::elided(ui, &label, theme::body(12.5), p.on_surface, 70.0, 1);
                let (lr, _) = ui.allocate_exact_size(vec2(70.0, 28.0), Sense::hover());
                ui.painter().galley(pos2(widgets::center_x(&g, lr.center().x), lr.center().y - g.size().y / 2.0), g, p.on_surface);
                if widgets::icon_button_sized(ui, icons::ICON_ZOOM_IN, 28.0, 20.0, t("Zoom in (Ctrl + mouse wheel)"), zoom < MAX_ZOOM, false).clicked() {
                    zoom_to = Some((zoom * 1.25, None));
                }
                if widgets::icon_button_sized(ui, icons::ICON_FIT_SCREEN, 28.0, 20.0, t("Fit to pane"), zoom > 1.0, false).clicked() {
                    zoom_to = Some((1.0, None));
                }
            });
            let bar = Rect::from_center_size(pos2(area.center().x, area.max.y - 62.0), vec2(220.0, 30.0));
            let mut go: Option<usize> = None;
            ui.scope_builder(egui::UiBuilder::new().max_rect(bar).layout(egui::Layout::left_to_right(egui::Align::Center)), |ui| {
                if widgets::icon_button_sized(ui, icons::ICON_CHEVRON_LEFT, 28.0, 20.0, t("Previous page"), cur > 0, false).clicked() {
                    go = Some(cur.saturating_sub(1));
                }
                let label = format!("{} {} / {}", t("Page"), cur + 1, total);
                let g = widgets::elided(ui, &label, theme::body(12.5), p.on_surface, 140.0, 1);
                let (lr, _) = ui.allocate_exact_size(vec2(140.0, 28.0), egui::Sense::hover());
                ui.painter().galley(pos2(widgets::center_x(&g, lr.center().x), lr.center().y - g.size().y / 2.0), g, p.on_surface);
                if widgets::icon_button_sized(ui, icons::ICON_CHEVRON_RIGHT, 28.0, 20.0, t("Next page"), cur + 1 < total, false).clicked() {
                    go = Some(cur + 1);
                }
            });
            if let Some(n) = go {
                app.preview.pan_to = Some(vec2(app.preview.offset.x, 0.0)); // top of the new page
                app.preview_page(n);
            }
        }
        if let Some((z, anchor)) = zoom_to {
            set_zoom(app, z, anchor, view, fit_draw);
        }
    } else if let Some(text) = app.preview.text.clone() {
        text_preview(app, ui, &e, &text);
    } else if app.preview.loading {
        ui.centered_and_justified(|ui| {
            ui.add(egui::Spinner::new().size(28.0).color(p.primary));
        });
    } else {
        let r = ui.max_rect();
        let ir = Rect::from_center_size(r.center() - vec2(0.0, 40.0), vec2(96.0, 96.0));
        icons::paint_entry_icon(ui.painter(), ir, &e, &p, 1.0);
        let g = widgets::elided_centered(ui, &format!("{}\n\n{}", e.name, t("No preview available.")), theme::body(13.0), p.on_surface_variant, r.width() - 20.0, 5);
        ui.painter().galley(pos2(widgets::center_x(&g, r.center().x), ir.max.y + 16.0), g, p.on_surface_variant);
    }
}

/// Maximum document zoom, relative to "fit".
const MAX_ZOOM: f32 = 8.0;

/// Changes the document zoom, keeping the point under `anchor` (or the
/// center of the pane) in place.
fn set_zoom(app: &mut App, z: f32, anchor: Option<egui::Pos2>, view: Rect, fit_draw: egui::Vec2) {
    let old = app.preview.zoom.max(1.0);
    let new = z.clamp(1.0, MAX_ZOOM);
    if (new - old).abs() < 1e-3 {
        return;
    }
    let a = anchor.unwrap_or(view.center());
    let u = app
        .preview
        .page_rect
        .map(|r| ((a - r.min) / r.size()).clamp(vec2(0.0, 0.0), vec2(1.0, 1.0)))
        .unwrap_or(vec2(0.5, 0.5));
    let new_draw = fit_draw * new;
    let off = vec2(u.x * new_draw.x, u.y * new_draw.y) - (a - view.min);
    app.preview.zoom = new;
    app.preview.pan_to = Some(off.max(vec2(0.0, 0.0)));
}

/// Renders the page again when the zoom (or the pane size) needs another
/// resolution: sharp text at every zoom, within the quality option's limits.
fn sharpen(app: &mut App, ui: &Ui, page: usize, draw: egui::Vec2, factor: f32, max_pixels: u64) {
    let max_side = ui.input(|i| i.max_texture_side).min(8192) as f32;
    let want = (draw.max_elem() * ui.ctx().pixels_per_point() * factor).clamp(256.0, max_side) as u32;
    let have = app.preview.res.map_or(0, |r| r.max_px);
    let ratio = want as f32 / have.max(1) as f32;
    if (0.8..=1.25).contains(&ratio) || app.preview.loading {
        app.preview.res_changed = None;
        return;
    }
    let since = *app.preview.res_changed.get_or_insert_with(std::time::Instant::now);
    if since.elapsed() >= std::time::Duration::from_millis(200) {
        app.preview.res_changed = None;
        app.preview_render(page, DocRes { max_px: want, max_pixels }, true);
    } else {
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(210));
    }
}

fn text_preview(app: &mut App, ui: &mut Ui, e: &FileEntry, text: &str) {
    let p = app.pal;
    ui.horizontal(|ui| {
        let w = ui.available_width() - 100.0;
        let g = widgets::elided(ui, &e.name, theme::semibold(13.5), p.on_surface, w, 1);
        let (r, _) = ui.allocate_exact_size(vec2(w, 30.0), Sense::hover());
        ui.painter().galley(pos2(r.min.x, r.center().y - g.size().y / 2.0), g, p.on_surface);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let editable = e.size <= crate::textedit::EDIT_MAX;
            if widgets::pill_button(ui, Some(icons::ICON_EDIT), t("Edit"), false, editable, widgets::Variant::Tonal)
                .on_hover_text(t("Edit this file here (Ctrl+S to save)"))
                .clicked()
            {
                open_editor(app, ui.ctx(), &e.path);
            }
        });
    });
    ui.add_space(6.0);
    ScrollArea::both().id_salt("preview-text").auto_shrink(false).show(ui, |ui| {
        ui.add(egui::Label::new(egui::RichText::new(text).monospace().size(12.0).color(p.on_surface)).wrap_mode(egui::TextWrapMode::Extend));
    });
}

fn editor_id() -> egui::Id {
    egui::Id::unique("preview-editor")
}

fn open_editor(app: &mut App, ctx: &egui::Context, path: &std::path::Path) {
    match crate::textedit::load(path) {
        Ok(doc) => {
            app.editor = Some(doc);
            ctx.memory_mut(|m| m.request_focus(editor_id()));
        }
        Err(msg) => app.toast(msg),
    }
}

/// Saves the edited text; asks before overwriting a file changed on disk.
pub fn save_editor(app: &mut App, force: bool) {
    let Some(doc) = app.editor.as_mut() else { return };
    match crate::textedit::save(doc, force) {
        Ok(note) => {
            let (path, text) = (doc.path.clone(), doc.text.clone());
            if let Some(n) = note {
                app.toast(n);
            }
            // The preview shows the saved text once the editor closes.
            if app.preview.path.as_ref() == Some(&path) {
                app.preview.text = Some(text);
            }
        }
        Err(crate::textedit::SaveError::Changed) => app.dialog = Some(crate::app::Dialog::EditConflict),
        Err(crate::textedit::SaveError::Io(m)) => {
            app.dialog = Some(crate::app::Dialog::Error { title: t("Save").to_string(), message: m });
        }
    }
}

/// Text editor in the preview pane (Ctrl+S saves, Esc leaves when saved).
fn editor(app: &mut App, ui: &mut Ui) {
    let p = app.pal;
    let Some(doc) = app.editor.as_ref() else { return };
    let dirty = doc.dirty();
    let name = doc.name();
    let info = format!("{} · {}", doc.encoding.label(), if doc.crlf { "CRLF (Windows)" } else { "LF" });
    let (mut save, mut close) = (false, false);
    ui.horizontal(|ui| {
        let w = ui.available_width() - 150.0;
        let label = if dirty { format!("• {name}") } else { name };
        let col = if dirty { p.primary } else { p.on_surface };
        let g = widgets::elided(ui, &label, theme::semibold(13.5), col, w, 1);
        let (r, _) = ui.allocate_exact_size(vec2(w, 30.0), Sense::hover());
        ui.painter().galley(pos2(r.min.x, r.center().y - g.size().y / 2.0), g, col);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            if widgets::icon_button_sized(ui, icons::ICON_CLOSE, 30.0, 18.0, t("Close the editor"), true, false).clicked() {
                close = true;
            }
            let v = if dirty { widgets::Variant::Filled } else { widgets::Variant::Tonal };
            if widgets::pill_button(ui, Some(icons::ICON_SAVE), t("Save"), false, dirty, v).on_hover_text("Ctrl+S").clicked() {
                save = true;
            }
        });
    });
    ui.label(egui::RichText::new(info).font(theme::body(11.0)).color(p.on_surface_variant));
    ui.add_space(4.0);
    if ui.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::S)) {
        save = true;
    }
    let rows = ((ui.available_height() - 12.0) / 16.0).max(4.0) as usize;
    let mut esc = false;
    if let Some(doc) = app.editor.as_mut() {
        ScrollArea::vertical().id_salt(("preview-editor", &doc.path)).auto_shrink(false).show(ui, |ui| {
            let out = egui::TextEdit::multiline(&mut doc.text)
                .id(editor_id())
                .code_editor()
                .font(egui::FontId::monospace(12.5))
                .text_color(p.on_surface)
                .desired_width(f32::INFINITY)
                .desired_rows(rows)
                .lock_focus(true)
                .show(ui);
            esc = out.response.has_focus() && ui.input(|i| i.key_pressed(egui::Key::Escape));
        });
    }
    if esc && !dirty {
        close = true;
    }
    if save && dirty {
        save_editor(app, false);
    }
    if close {
        if let Some(doc) = app.editor.take() {
            if doc.dirty() {
                app.dialog = Some(crate::app::Dialog::UnsavedEdit { doc: Box::new(doc), quit: false });
            }
        }
    }
}

fn prop_row(ui: &mut Ui, label: &str, value: &str) {
    if value.is_empty() {
        return;
    }
    let p = widgets::pal();
    ui.add_space(4.0);
    ui.label(egui::RichText::new(label).font(theme::body(11.5)).color(p.on_surface_variant));
    let g = widgets::wrapped(ui, value, theme::body(13.0), p.on_surface, ui.available_width(), 6);
    let (r, _) = ui.allocate_exact_size(g.size(), Sense::hover());
    ui.painter().galley(r.min, g, p.on_surface);
}

fn details(app: &mut App, ui: &mut Ui) {
    let p = app.pal;
    let tab = app.tab();
    let sel_count = tab.sel_count;
    let entry: Option<FileEntry> = if sel_count == 1 { tab.single_selected().cloned() } else { None };
    ScrollArea::vertical().id_salt("details-pane").auto_shrink(false).show(ui, |ui| {
        match (&entry, sel_count) {
            (Some(e), _) => {
                let w = ui.available_width();
                let (r, _) = ui.allocate_exact_size(vec2(w, 170.0), Sense::hover());
                let ir = Rect::from_center_size(r.center(), vec2(150.0, 150.0));
                match &app.preview.tex {
                    Some(tex) => {
                        let size = tex.size_vec2();
                        let scale = (ir.width() / size.x).min(ir.height() / size.y);
                        egui::Image::new((tex.id(), size * scale))
                            .corner_radius(8)
                            .paint_at(ui, Rect::from_center_size(ir.center(), size * scale));
                    }
                    None => {
                        if let Some(tex) = crate::thumbs::get(e, app.s.system_icons).filter(|_| app.s.thumbnails) {
                            let size = tex.size_vec2();
                            let scale = (ir.width() / size.x).min(ir.height() / size.y);
                            egui::Image::new((tex.id(), size * scale))
                                .corner_radius(8)
                                .paint_at(ui, Rect::from_center_size(ir.center(), size * scale));
                        } else {
                            icons::paint_entry_icon(ui.painter(), ir.shrink(30.0), e, &p, 1.0);
                        }
                    }
                }
                ui.add_space(8.0);
                ui.add(egui::Label::new(egui::RichText::new(e.name.to_string()).font(theme::semibold(15.0)).color(p.on_surface)).wrap());
                ui.label(egui::RichText::new(e.type_name()).font(theme::body(12.5)).color(p.on_surface_variant));
                ui.add_space(10.0);
                ui.separator();
                ui.label(egui::RichText::new(t("Details")).font(theme::semibold(13.5)).color(p.on_surface));
                if !e.is_dir {
                    prop_row(ui, t("Size"), &util::format_size_exact(e.size));
                }
                if let Some((w, h)) = app.preview.dims {
                    prop_row(ui, t("Dimensions"), &format!("{w} × {h}"));
                }
                if let Some(x) = &e.extra {
                    if x.deleted > 0 {
                        prop_row(ui, t("Original location"), &x.location);
                        prop_row(ui, t("Date deleted"), &util::format_date_long(x.deleted));
                    } else {
                        prop_row(ui, t("Location"), &x.location);
                    }
                } else if let Some(parent) = e.path.parent() {
                    prop_row(ui, t("Location"), &parent.to_string_lossy());
                }
                if e.extra.as_ref().is_none_or(|x| x.deleted == 0) {
                    prop_row(ui, t("Modified"), &util::format_date_long(e.modified));
                    prop_row(ui, t("Created"), &util::format_date_long(e.created));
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
                prop_row(ui, t("Attributes"), &attrs.join(", "));
                let _ = FileKind::Other;
            }
            (None, n) if n > 1 => {
                let sum = app.tab().sel_summary();
                let total = sum.size;
                let entries: Vec<FileEntry> = sum.first.iter().flatten().filter_map(|&i| app.tab().entries.get(i as usize).cloned()).collect();
                let w = ui.available_width();
                let (r, _) = ui.allocate_exact_size(vec2(w, 140.0), Sense::hover());
                // Stacked icons.
                for (k, e) in entries.iter().enumerate().rev() {
                    let off = k as f32 * 14.0;
                    let ir = Rect::from_center_size(r.center() + vec2(off - 14.0, -off + 14.0), vec2(80.0, 80.0));
                    icons::paint_entry_icon(ui.painter(), ir, e, &p, 1.0 - k as f32 * 0.2);
                }
                ui.label(egui::RichText::new(format!("{} {}", n, t("items selected"))).font(theme::semibold(15.0)).color(p.on_surface));
                ui.add_space(8.0);
                prop_row(ui, t("Size"), &util::format_size_exact(total));
            }
            _ => {
                let loc = app.tab().loc.clone();
                let w = ui.available_width();
                let (r, _) = ui.allocate_exact_size(vec2(w, 140.0), Sense::hover());
                let (icon, color) = crate::ui::titlebar::location_icon(&loc);
                icons::paint(ui.painter(), r.center(), icon, 80.0, color.unwrap_or(p.on_surface_variant));
                ui.add(egui::Label::new(egui::RichText::new(loc.title()).font(theme::semibold(15.0)).color(p.on_surface)).wrap());
                let n = app.tab().view.len();
                ui.label(
                    egui::RichText::new(format!("{} {}", util::format_count(n as u64), if n == 1 { t("item") } else { t("items") }))
                        .color(p.on_surface_variant),
                );
                if let Location::Folder(path) = &loc {
                    prop_row(ui, t("Location"), &path.to_string_lossy());
                }
                ui.add_space(12.0);
                ui.label(
                    egui::RichText::new(t("Select a single file to get more information and share your cloud content."))
                        .font(theme::body(12.0))
                        .color(p.on_surface_variant),
                );
            }
        }
    });
    let _ = Align2::CENTER_CENTER;
}
