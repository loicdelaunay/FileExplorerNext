//! Special pages: Home (Quick access + Recent) and This PC (folders + drives).

use crate::app::{Cmd, DragPayload, PinDrag, Shell};
use crate::i18n::t;
use crate::model::{DriveInfo, DriveKind, FileEntry, Location};
use crate::ui::icons::{self, icon};
use crate::ui::menu::Entry;
use crate::ui::navpane::{accept_files, folder_name, item, on_menu, reorder};
use crate::ui::theme::{self, u, SEMIBOLD};
use crate::ui::widgets;
use crate::util;
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::prelude::*;
use gpui_kit::{canvas, div, px, relative, AnyElement, ClickEvent, Context, Div, ExternalPaths, Hsla, Pixels, ScrollHandle, Stateful, Window};
use std::path::{Path, PathBuf};

#[derive(Default)]
pub struct PagesUi {
    home: ScrollHandle,
    this_pc: ScrollHandle,
    /// Sections closed by the user.
    closed: Vec<Section>,
    /// Window width minus panes and page.
    around: Option<Pixels>,
}

#[derive(Clone, Copy, PartialEq)]
enum Section {
    QuickAccess,
    Recent,
    Folders,
    Drives,
}

/// Space on the sides of the page.
const MARGIN: f32 = 20.0;

fn page(id: &'static str, scroll: ScrollHandle, content: Div, cx: &mut Context<Shell>) -> AnyElement {
    let shell = cx.entity();
    // Measures the page: the number of columns depends on it.
    let measure = canvas(
        move |b, window, cx| {
            let app = shell.read(cx);
            let around = window.viewport_size().width - panes(app) - b.size.width;
            if app.ui_pages.around.is_none_or(|a| (a - around).abs() > px(0.5)) {
                let shell = shell.clone();
                cx.defer(move |cx| {
                    shell.update(cx, |app, cx| {
                        app.ui_pages.around = Some(around);
                        cx.notify();
                    })
                });
            }
        },
        |_, _, _, _| {},
    );
    div()
        .relative()
        .size_full()
        .child(measure.absolute().inset_0())
        .child(div().id(id).size_full().overflow_y_scroll().track_scroll(&scroll).child(content.flex_none().w_full().px(u(MARGIN)).pb(u(20.0))))
        .vertical_scrollbar(&scroll)
        .into_any_element()
}

/// Width of the panes on the sides.
fn panes(app: &Shell) -> Pixels {
    let nav = if app.s.nav_pane { app.s.nav_width } else { 0.0 };
    let side = if app.s.preview_pane || app.s.details_pane { app.s.pane_width } else { 0.0 };
    u(nav + side)
}

/// Clickable heading of a section, and whether the section is open.
fn header(app: &Shell, page: &mut Vec<AnyElement>, section: Section, text: &str, cx: &mut Context<Shell>) -> bool {
    let p = app.pal;
    let open = !app.ui_pages.closed.contains(&section);
    page.push(
        div()
            .id(("section", section as usize))
            .group("section")
            .mb(u(6.0))
            .h(u(36.0))
            .py(u(2.0))
            .child(
                div()
                    .size_full()
                    .rounded(u(8.0))
                    .group_hover("section", |s| s.bg(p.hover()))
                    .flex()
                    .items_center()
                    .pl(u(5.0))
                    .gap(u(7.0))
                    .child(icon(if open { icons::ICON_KEYBOARD_ARROW_DOWN } else { icons::ICON_CHEVRON_RIGHT }, 18.0, p.on_surface_variant))
                    .child(widgets::elided(text.to_string()).text_size(u(14.5)).font_weight(SEMIBOLD).text_color(p.on_surface)),
            )
            .on_click(cx.listener(move |app, _, _, cx| {
                let closed = &mut app.ui_pages.closed;
                match closed.iter().position(|s| *s == section) {
                    Some(i) => drop(closed.remove(i)),
                    None => closed.push(section),
                }
                cx.notify();
            }))
            .into_any_element(),
    );
    open
}

/// Cards at least `min_w` points wide, sharing the width of the page.
fn grid(app: &Shell, window: &Window, min_w: f32) -> Div {
    // Before the first measure: borders and margins of the window.
    let around = app.ui_pages.around.unwrap_or(u(18.0));
    let w = f32::from(window.viewport_size().width - panes(app) - around) / theme::scale() - 2.0 * MARGIN;
    let gap = 10.0;
    let cols = ((w + gap) / (min_w + gap)).floor().max(1.0) as u16;
    div().grid().grid_cols(cols).gap(u(gap)).pt(u(4.0)).pb(u(30.0))
}

/// Card with its round icon; the caller adds the texts.
fn card(id: impl Into<gpui_kit::ElementId>, height: f32, ic: icons::Icon, circle: f32, size: f32, color: Hsla, tint: f32) -> Stateful<Div> {
    let p = widgets::pal();
    let hover = theme::blend(p.surface_low, p.on_surface, 0.08);
    div()
        .id(id)
        .relative()
        .min_w_0()
        .h(u(height))
        .flex()
        .items_center()
        .pl(u(11.0))
        .rounded(u(14.0))
        .bg(p.surface_low)
        .border(px(1.0))
        .border_color(p.outline_variant.opacity(0.6))
        .hover(move |s| s.bg(hover))
        .drag_over::<DragPayload>(move |s, _, _, _| s.bg(p.primary_container))
        .drag_over::<ExternalPaths>(move |s, _, _, _| s.bg(p.primary_container))
        .child(div().flex_none().size(u(circle)).rounded_full().bg(color.opacity(tint)).flex().items_center().justify_center().child(icon(ic, size, color)))
}

/// `pin`: index of a Quick access card (drag to reorder the pinned folders).
fn folder_card(app: &Shell, path: &Path, subtitle: String, pinned: bool, pin: Option<usize>, cx: &mut Context<Shell>) -> AnyElement {
    let p = app.pal;
    let (ic, color) = match crate::fs::known::kind_of(path) {
        Some(k) => (icons::known_icon(k), icons::known_color(k, &p)),
        None => (icons::filled(icons::ICON_FOLDER), p.folder),
    };
    let name = folder_name(path);
    let id = gpui_kit::SharedString::from(path.to_string_lossy().into_owned());
    let el = card(id, 64.0, ic, 44.0, 24.0, color, 0.16)
        .child(
            div()
                .flex_1()
                .min_w_0()
                .pl(u(10.0))
                .pr(u(13.0))
                .child(widgets::elided(name.clone()).text_size(u(13.5)).font_weight(SEMIBOLD).text_color(p.on_surface))
                .child(widgets::elided(subtitle).pr(u(16.0)).pt(u(2.0)).text_size(u(11.5)).text_color(p.on_surface_variant)),
        )
        .when(pinned, |d| d.child(div().absolute().top(u(10.0)).right(u(10.0)).child(icon(icons::outlined(icons::ICON_PUSH_PIN), 14.0, p.on_surface_variant))));
    let el = open_on_click(el, path.to_path_buf(), cx);
    let el = accept_files(el, path.to_path_buf(), cx);
    let el = match pin {
        Some(index) => reorder(el, app, PinDrag { index, name }, true, cx),
        None => el,
    };
    let path = path.to_path_buf();
    on_menu(el, 240.0, cx, move |_| {
        vec![
            item(icons::ICON_OPEN_IN_NEW, t("Open"), Cmd::Navigate(Location::Folder(path.clone()))),
            item(icons::ICON_TAB, t("Open in new tab"), Cmd::OpenInNewTab(path.clone())),
            item(icons::ICON_WEB_ASSET, t("Open in new window"), Cmd::NewWindow(Some(path.clone()))),
            Entry::Sep,
            if pinned {
                item(icons::ICON_PUSH_PIN, t("Unpin from Quick access"), Cmd::Unpin(path.clone()))
            } else {
                item(icons::ICON_PUSH_PIN, t("Pin to Quick access"), Cmd::Pin(path.clone()))
            },
            Entry::Sep,
            item(icons::ICON_INFO, t("Properties"), Cmd::Properties(vec![path.clone()])),
        ]
    })
    .into_any_element()
}

/// Click: opens the folder; middle click: in a new tab.
fn open_on_click(el: Stateful<Div>, path: PathBuf, cx: &mut Context<Shell>) -> Stateful<Div> {
    let middle = path.clone();
    el.on_click(cx.listener(move |app, _, _, cx| app.run(Cmd::Navigate(Location::Folder(path.clone())), cx))).on_aux_click(cx.listener(
        move |app, ev: &ClickEvent, _, cx| {
            if ev.is_middle_click() {
                app.run(Cmd::OpenInNewTab(middle.clone()), cx);
            }
        },
    ))
}

fn hint(text: &str) -> AnyElement {
    div().pt(u(4.0)).pb(u(20.0)).text_color(widgets::pal().on_surface_variant).child(text.to_string()).into_any_element()
}

pub fn home(app: &mut Shell, window: &mut Window, cx: &mut Context<Shell>) -> AnyElement {
    let app = &*app;
    let mut out = Vec::new();
    if header(app, &mut out, Section::QuickAccess, t("Quick access"), cx) {
        if app.pins.is_empty() {
            out.push(hint(t("Folders you pin will show up here.")));
        } else {
            let cards = app.pins.iter().enumerate().map(|(i, path)| {
                let sub = match path.parent() {
                    _ if crate::fs::known::kind_of(path).is_some() => t("Pinned").to_string(),
                    Some(parent) => parent.to_string_lossy().into_owned(),
                    None => String::new(),
                };
                folder_card(app, path, sub, true, Some(i), cx)
            });
            out.push(grid(app, window, 230.0).children(cards).into_any_element());
        }
    }
    // Folder option "Show recently used files".
    if app.s.show_recent && header(app, &mut out, Section::Recent, t("Recent"), cx) {
        if app.recent.is_empty() {
            out.push(hint(t("Files you've opened recently will show up here.")));
        } else {
            out.push(recent_header(app));
            for (i, r) in app.recent.iter().enumerate() {
                out.push(recent_row(app, i, &r.path, r.ts, cx));
            }
        }
    }
    page("home", app.ui_pages.home.clone(), div().children(out), cx)
}

/// Columns of the recent files: name, date, location.
fn columns(cells: [Div; 3]) -> Div {
    let [name, date, location] = cells;
    div()
        .size_full()
        .flex()
        .items_center()
        .child(name.flex_none().w(relative(0.45)).pr(u(10.0)))
        .child(date.flex_none().w(relative(0.2)).pr(u(6.0)))
        .child(location.flex_none().w(relative(0.35)).pr(u(10.0)))
}

fn recent_header(app: &Shell) -> AnyElement {
    let p = app.pal;
    div()
        .mt(u(4.0))
        .mb(u(6.0))
        .h(u(30.0))
        .border_b(px(1.0))
        .border_color(p.outline_variant.opacity(0.6))
        .text_size(u(12.5))
        .text_color(p.on_surface_variant)
        .child(columns([widgets::elided(t("Name")).pl(u(44.0)), widgets::elided(t("Date modified")), widgets::elided(t("Location"))]))
        .into_any_element()
}

fn recent_row(app: &Shell, i: usize, path_s: &str, ts: i64, cx: &mut Context<Shell>) -> AnyElement {
    let p = app.pal;
    let path = PathBuf::from(path_s);
    let entry = FileEntry {
        name: util::file_name_of(&path).into_boxed_str(),
        ext: util::ext_of(path_s).into_boxed_str(),
        path: path.clone(),
        is_dir: false,
        size: 0,
        modified: ts,
        created: ts,
        attrs: 0,
        extra: None,
    };
    let folder = path.parent().map(|x| x.to_string_lossy().into_owned()).unwrap_or_default();
    let name = div()
        .min_w_0()
        .flex()
        .items_center()
        .gap(u(12.0))
        .pl(u(12.0))
        .child(icons::entry_icon(&entry, 20.0, &p, 1.0))
        .child(widgets::elided(entry.name.to_string()).flex_1().text_size(u(13.0)).text_color(p.on_surface));
    let el = div()
        .id(("recent", i))
        .mb(u(6.0))
        .h(u(34.0))
        .rounded(u(8.0))
        .hover(|s| s.bg(p.hover()))
        .text_size(u(12.5))
        .text_color(p.on_surface_variant)
        .child(columns([name, widgets::elided(util::format_date(ts)), widgets::elided(folder)]));
    let el = {
        let path = path.clone();
        el.on_click(cx.listener(move |app, ev: &ClickEvent, _, cx| {
            if ev.click_count() == 2 {
                app.run(Cmd::OpenPath(path.clone()), cx);
            }
        }))
    };
    let path_s = path_s.to_string();
    on_menu(el, 240.0, cx, move |_| {
        vec![
            item(icons::ICON_OPEN_IN_NEW, t("Open"), Cmd::OpenPath(path.clone())),
            item(icons::ICON_FOLDER_OPEN, t("Open file location"), Cmd::OpenLocation(path.clone())),
            Entry::Sep,
            item(icons::ICON_HISTORY, t("Remove from Recent"), Cmd::RemoveRecent(path_s.clone())),
            item(icons::ICON_DELETE_SWEEP, t("Clear recent files"), Cmd::ClearRecent),
        ]
    })
    .into_any_element()
}

pub fn this_pc(app: &mut Shell, window: &mut Window, cx: &mut Context<Shell>) -> AnyElement {
    let app = &*app;
    let mut out = Vec::new();
    if header(app, &mut out, Section::Folders, t("Folders"), cx) {
        let cards = crate::fs::known::known_folders().iter().map(|k| {
            let pinned = app.pins.iter().any(|x| util::paths_equal(x, &k.path));
            folder_card(app, &k.path, t("System Folder").to_string(), pinned, None, cx)
        });
        out.push(grid(app, window, 230.0).children(cards).into_any_element());
    }
    if header(app, &mut out, Section::Drives, t("Devices and drives"), cx) {
        let cards = app.visible_drives().into_iter().enumerate().map(|(i, d)| drive_card(app, i, d, cx));
        out.push(grid(app, window, 300.0).children(cards).into_any_element());
    }
    page("this-pc", app.ui_pages.this_pc.clone(), div().children(out), cx)
}

fn drive_card(app: &Shell, i: usize, d: DriveInfo, cx: &mut Context<Shell>) -> AnyElement {
    let p = app.pal;
    let mut text = div()
        .flex_1()
        .min_w_0()
        .h_full()
        .pt(u(11.0))
        .pl(u(12.0))
        .pr(u(13.0))
        .child(widgets::elided(d.display_name()).h(u(18.0)).text_size(u(13.5)).font_weight(SEMIBOLD).text_color(p.on_surface));
    let small = |s: String| widgets::elided(s).text_size(u(11.5)).text_color(p.on_surface_variant);
    if d.total > 0 {
        let used = 1.0 - d.free as f32 / d.total as f32;
        let color = if used > 0.9 { p.error } else { p.primary };
        text = text
            .child(div().pt(u(11.0)).child(widgets::progress_bar("used", Some(used), 6.0, color, p.surface_highest)))
            .child(small(format!("{} {} {}", util::format_size(d.free), t("free of"), util::format_size(d.total))).pt(u(9.0)));
    } else if d.kind == DriveKind::CdRom {
        text = text.child(small(d.fs.clone()).pt(u(10.0)));
    }
    let el = card(("drive", i), 78.0, icons::drive_icon(d.kind), 48.0, 26.0, p.primary, 0.12).child(text);
    let el = accept_files(open_on_click(el, d.path.clone(), cx), d.path.clone(), cx);
    let path = d.path;
    on_menu(el, 220.0, cx, move |_| {
        vec![
            item(icons::ICON_OPEN_IN_NEW, t("Open"), Cmd::Navigate(Location::Folder(path.clone()))),
            item(icons::ICON_TAB, t("Open in new tab"), Cmd::OpenInNewTab(path.clone())),
            item(icons::ICON_TERMINAL, t("Open in Terminal"), Cmd::OpenTerminal(path.clone())),
            Entry::Sep,
            item(icons::ICON_INFO, t("Properties"), Cmd::Properties(vec![path.clone()])),
        ]
    })
    .into_any_element()
}
