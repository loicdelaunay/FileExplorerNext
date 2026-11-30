//! User interface (egui) with a Material 3 look and the Windows 11 Explorer layout.

pub mod content;
pub mod dialogs;
pub mod favbar;
pub mod findbar;
pub mod fonts;
pub mod icons;
pub mod menus;
pub mod navpane;
pub mod pages;
pub mod palette;
pub mod sidepane;
pub mod statusbar;
pub mod theme;
pub mod titlebar;
pub mod toolbar;
pub mod widgets;

use crate::app::App;
use egui::{CentralPanel, Frame, Margin, Panel, Ui};

pub fn root(app: &mut App, ui: &mut Ui) {
    let p = app.pal;
    Panel::top("titlebar")
        .exact_size(titlebar::HEIGHT)
        .frame(Frame::NONE)
        .show_separator_line(false)
        .resizable(false)
        .show(ui, |ui| titlebar::show(app, ui));
    Panel::top("address")
        .exact_size(toolbar::ADDRESS_HEIGHT)
        .frame(Frame::NONE)
        .show_separator_line(false)
        .resizable(false)
        .show(ui, |ui| toolbar::address_row(app, ui));
    Panel::top("commands")
        .exact_size(toolbar::COMMAND_HEIGHT)
        .frame(Frame::NONE)
        .show_separator_line(false)
        .resizable(false)
        .show(ui, |ui| toolbar::command_bar(app, ui));
    Panel::bottom("status")
        .exact_size(statusbar::HEIGHT)
        .frame(Frame::NONE)
        .show_separator_line(false)
        .resizable(false)
        .show(ui, |ui| statusbar::show(app, ui));
    if app.s.nav_pane {
        let r = Panel::left("nav")
            .resizable(true)
            .default_size(app.s.nav_width)
            .size_range(150.0..=520.0)
            .frame(Frame::NONE.fill(p.bg).inner_margin(Margin { left: 0, right: 0, top: 6, bottom: 0 }))
            .show_separator_line(false)
            .show(ui, |ui| navpane::show(app, ui));
        let w = r.response.rect.width();
        if (w - app.s.nav_width).abs() > 1.0 && ui.input(|i| i.pointer.any_released()) {
            app.s.nav_width = w;
            app.mark_settings_dirty();
        }
    }
    if app.s.fav_bar && !app.s.favorites.is_empty() {
        Panel::right("favbar")
            .exact_size(favbar::WIDTH)
            .resizable(false)
            .frame(Frame::NONE.fill(p.bg).inner_margin(Margin { left: 0, right: 2, top: 6, bottom: 0 }))
            .show_separator_line(false)
            .show(ui, |ui| favbar::show(app, ui));
    }
    if app.s.preview_pane || app.s.details_pane {
        let r = Panel::right("sidepane")
            .resizable(true)
            .default_size(app.s.pane_width)
            .size_range(200.0..=900.0)
            .frame(Frame::NONE.fill(p.bg).inner_margin(Margin { left: 0, right: 8, top: 8, bottom: 0 }))
            .show_separator_line(false)
            .show(ui, |ui| sidepane::show(app, ui));
        let w = r.response.rect.width();
        if (w - app.s.pane_width).abs() > 1.0 && ui.input(|i| i.pointer.any_released()) {
            app.s.pane_width = w;
            app.mark_settings_dirty();
        }
    }
    let right = if app.s.preview_pane || app.s.details_pane || (app.s.fav_bar && !app.s.favorites.is_empty()) { 6 } else { 10 };
    CentralPanel::default()
        .frame(Frame::NONE.fill(p.bg).inner_margin(Margin {
            left: if app.s.nav_pane { 4 } else { 10 },
            right,
            top: 8,
            bottom: 0,
        }))
        .show(ui, |ui| {
            let r = ui.max_rect();
            ui.painter().rect_filled(r, 16, p.card);
            let mut child = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(r.shrink2(egui::vec2(2.0, 6.0)))
                    .layout(egui::Layout::top_down(egui::Align::Min)),
            );
            child.set_clip_rect(r.shrink(1.0));
            content::ctrl_wheel(app, &child);
            content::show(app, &mut child);
            findbar::show(app, ui.ctx(), r);
        });
}
