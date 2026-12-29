//! Address row (navigation buttons, breadcrumb bar, search button) and the
//! command bar (New, Cut, Copy, Paste, Rename, Delete, Sort, View, ...).

use crate::app::{Cmd, DragPayload, Shell};
use crate::i18n::t;
use crate::model::Location;
use crate::ui::field::Field;
use crate::ui::icons::{self, icon, Icon};
use crate::ui::menu::{self, Entry, Mark};
use crate::ui::menus;
use crate::ui::theme::{self, blend, u, SEMIBOLD};
use crate::ui::widgets::{self, shortcut, TipExt as _, Variant};
use crate::util;
use gpui_kit::component::input::{IndentInline, InputEvent, MoveDown, MoveUp};
use gpui_kit::prelude::*;
use gpui_kit::{deferred, div, px, AnyElement, ClickEvent, Context, Div, ExternalPaths, FontWeight, KeyDownEvent, MouseButton, SharedString, Stateful, TextRun, Window};
use std::path::{Component, PathBuf};
use std::rc::Rc;

pub const ADDRESS_HEIGHT: f32 = 48.0;
pub const COMMAND_HEIGHT: f32 = 50.0;

#[derive(Default)]
pub struct ToolbarUi {
    /// Address being typed in the tab with this id.
    address: Option<(u64, Field)>,
    /// Suggestion chosen with the arrows.
    suggestion: Option<usize>,
}

/// Width of a text on one line, in points.
fn text_width(text: &str, size: f32, weight: FontWeight, window: &Window) -> f32 {
    let style = window.text_style();
    let mut font = style.font();
    font.weight = weight;
    let run = TextRun { len: text.len(), font, color: style.color, background_color: None, underline: None, strikethrough: None };
    let text = SharedString::from(text.replace('\n', " "));
    f32::from(window.text_system().shape_line(text, u(size), &[run], None).width) / theme::scale()
}

/// Width of the window, in points.
fn window_width(window: &Window) -> f32 {
    f32::from(window.viewport_size().width) / theme::scale()
}

/// Click handler running a command; nothing if the button is disabled.
fn runs(button: Stateful<Div>, enabled: bool, cmd: Cmd, cx: &mut Context<Shell>) -> Stateful<Div> {
    button.when(enabled, |b| b.on_click(cx.listener(move |app, _, _, cx| app.run(cmd.clone(), cx))))
}

pub fn address_row(app: &mut Shell, window: &mut Window, cx: &mut Context<Shell>) -> AnyElement {
    let p = app.pal;
    let tab = app.tab();
    let (can_back, can_fwd, can_up) = (!tab.back.is_empty(), !tab.forward.is_empty(), tab.loc.parent().is_some());
    let reload = if tab.loading { icons::ICON_CLOSE } else { icons::ICON_REFRESH };
    let mut button = |id: &'static str, i: Icon, label: &'static str, keys: &str, enabled: bool, cmd: Cmd| {
        runs(widgets::icon_button(id, i, &format!("{} ({})", t(label), shortcut(keys)), enabled), enabled, cmd, cx)
    };
    let back = button("back", icons::ICON_ARROW_BACK, "Back", "Alt+←", can_back, Cmd::Back);
    let forward = button("forward", icons::ICON_ARROW_FORWARD, "Forward", "Alt+→", can_fwd, Cmd::Forward);
    let up = button("up", icons::ICON_ARROW_UPWARD, "Up", "Alt+↑", can_up, Cmd::Up);
    let refresh = button("refresh", reload, "Refresh", "F5", true, Cmd::Refresh);
    // The breadcrumb bar takes the whole row; search lives in the Ctrl+F find
    // bar and the Ctrl+K quick-search palette (button on the right).
    let bar = address_bar(app, window, cx);
    let search = widgets::icon_button_sized("quick-search", icons::ICON_SEARCH, 36.0, 20.0, &format!("{} ({})", t("Quick search"), shortcut("Ctrl+K")), true, app.palette.is_some())
        .on_click(cx.listener(|app, _, window, cx| {
            if app.palette.is_some() {
                app.palette = None;
                app.focus.focus(window, cx);
            } else {
                crate::ui::palette::open(app, "");
            }
            cx.notify();
        }));
    div()
        .flex_none()
        .w_full()
        .h(u(ADDRESS_HEIGHT))
        .px(u(10.0))
        .flex()
        .items_center()
        .gap(u(2.0))
        .bg(p.bg)
        .children([back, forward, up, refresh])
        .child(div().flex_1().min_w_0().mx(u(8.0)).child(bar))
        .child(search)
        .into_any_element()
}

/// Width of [`address_bar`] in the row above.
fn bar_width(window: &Window) -> f32 {
    window_width(window) - 170.0 - 56.0
}

struct Segment {
    label: String,
    loc: Location,
}

fn segments(loc: &Location) -> Vec<Segment> {
    match loc {
        Location::Home => vec![Segment { label: t("Home").into(), loc: Location::Home }],
        Location::Gallery => vec![Segment { label: t("Gallery").into(), loc: Location::Gallery }],
        Location::ThisPc => vec![Segment { label: t("This PC").into(), loc: Location::ThisPc }],
        Location::RecycleBin => vec![Segment { label: t("Recycle Bin").into(), loc: Location::RecycleBin }],
        Location::Search { root, .. } => {
            let mut v = segments(root);
            v.push(Segment {
                label: format!("{} \"{}\"", t("Search Results in"), root.title()),
                loc: loc.clone(),
            });
            v
        }
        Location::Archive { archive, inner } => {
            let mut v = match archive.parent() {
                Some(p) => segments(&Location::Folder(p.to_path_buf())),
                None => Vec::new(),
            };
            v.push(Segment {
                label: util::file_name_of(archive),
                loc: Location::Archive { archive: archive.clone(), inner: String::new() },
            });
            let mut acc = String::new();
            for c in inner.split('/').filter(|c| !c.is_empty()) {
                if !acc.is_empty() {
                    acc.push('/');
                }
                acc.push_str(c);
                v.push(Segment {
                    label: c.to_string(),
                    loc: Location::Archive { archive: archive.clone(), inner: acc.clone() },
                });
            }
            v
        }
        Location::Folder(path) => {
            let mut v = vec![Segment { label: t("This PC").into(), loc: Location::ThisPc }];
            let mut acc = PathBuf::new();
            for comp in path.components() {
                match comp {
                    Component::Prefix(pfx) => {
                        acc.push(pfx.as_os_str());
                    }
                    Component::RootDir => {
                        acc.push(std::path::MAIN_SEPARATOR_STR);
                        v.push(Segment {
                            label: crate::fs::drives::drive_display_name(&acc),
                            loc: Location::Folder(acc.clone()),
                        });
                    }
                    Component::Normal(n) => {
                        acc.push(n);
                        let label = crate::fs::known::display_name_for(&acc)
                            .unwrap_or_else(|| n.to_string_lossy().into_owned());
                        v.push(Segment {
                            label,
                            loc: Location::Folder(acc.clone()),
                        });
                    }
                    _ => {}
                }
            }
            v
        }
    }
}

/// Breadcrumbs, or the field where the address is typed.
fn address_bar(app: &mut Shell, window: &mut Window, cx: &mut Context<Shell>) -> AnyElement {
    let id = app.tab().id;
    // Changing tab ends the edition of the address.
    if let Some((of, _)) = &app.ui_toolbar.address {
        let of = *of;
        if of != id || app.tab().address_edit.is_none() {
            let had_focus = app.ui_toolbar.address.take().is_some_and(|(_, f)| f.is_focused(window, cx));
            if let Some(tab) = app.tabs.iter_mut().find(|tab| tab.id == of && of != id) {
                tab.address_edit = None;
            }
            if had_focus {
                app.focus.focus(window, cx);
            }
        }
    }
    if app.tab().address_edit.is_some() {
        address_editor(app, window, cx)
    } else {
        breadcrumbs(app, window, cx)
    }
}

/// Goes from the breadcrumbs to the field.
fn edit_address(app: &mut Shell, cx: &mut Context<Shell>) {
    let tab = app.tab_mut();
    let root = tab.loc.search_root();
    tab.address_edit = Some(root.path().map(|p| p.to_string_lossy().into_owned()).unwrap_or_else(|| tab.loc.title()));
    tab.address_focus_pending = true;
    cx.notify();
}

const CHEVRON: f32 = 22.0;

fn breadcrumbs(app: &mut Shell, window: &mut Window, cx: &mut Context<Shell>) -> AnyElement {
    let p = app.pal;
    let loc = app.tab().loc.clone();
    let (ic, color) = crate::ui::titlebar::location_icon(&loc);
    let segs = segments(&loc);
    let widths: Vec<f32> = segs.iter().map(|s| text_width(&s.label, 13.5, FontWeight::NORMAL, window).ceil().min(260.0) + 16.0).collect();
    let bar = bar_width(window);
    let start = first_visible(&widths, bar - 44.0 - 40.0);
    let mut row = div().size_full().min_w_0().overflow_hidden().flex().items_center().pl(u(13.0)).child(icon(ic, 18.0, color.unwrap_or(p.on_surface_variant))).child(div().flex_none().w(u(9.0)));
    let mut x = 40.0;
    if start > 0 {
        let hidden: Rc<Vec<(String, Location)>> = Rc::new(segs[..start].iter().rev().map(|s| (s.label.clone(), s.loc.clone())).collect());
        let button = crumb_button("crumb-overflow", 28.0, 28.0, 8.0, &p).mr(u(2.0)).child(icon(icons::ICON_KEYBOARD_DOUBLE_ARROW_LEFT, 18.0, p.on_surface_variant));
        row = row.child(menu::drop_down(button, "crumb-overflow", 240.0, None, cx, move |_, _| {
            hidden.iter().map(|(label, loc)| folder_line(label, loc.clone())).collect()
        }));
        x += 30.0;
    }
    for (i, s) in segs.iter().enumerate().skip(start) {
        if i > 0 {
            row = row.child(chevron(app, i, &segs[i - 1].loc, cx));
            x += CHEVRON;
        }
        let last = i + 1 == segs.len();
        row = row.child(crumb(i, s, widths[i], last, &p, cx));
        x += widths[i];
    }
    // Trailing chevron for children of the current folder.
    if matches!(loc, Location::Folder(_)) && x + CHEVRON - 2.0 < bar - 30.0 {
        row = row.child(chevron(app, segs.len(), &loc, cx));
    }
    // Click on empty space: edit mode.
    let hover = blend(p.surface_high, p.on_surface, 0.08);
    div()
        .id("crumb-bar")
        .w_full()
        .h(u(36.0))
        .rounded_full()
        .bg(p.surface_high)
        .hover(move |s| s.bg(hover))
        .on_click(cx.listener(|app, _, _, cx| edit_address(app, cx)))
        .child(row)
        .into_any_element()
}

/// First segment shown in `avail` points: the leading ones that do not fit
/// are dropped.
fn first_visible(widths: &[f32], avail: f32) -> usize {
    let mut start = 0;
    let mut total: f32 = widths.iter().map(|w| w + CHEVRON).sum();
    while total > avail && start + 1 < widths.len() {
        total -= widths[start] + CHEVRON;
        start += 1;
    }
    start
}

/// Small button inside the breadcrumb bar.
fn crumb_button(id: impl Into<gpui_kit::ElementId>, w: f32, h: f32, radius: f32, p: &theme::Palette) -> Stateful<Div> {
    let hover = p.hover();
    div().id(id).occlude().flex_none().w(u(w)).h(u(h)).rounded(u(radius)).flex().items_center().justify_center().hover(move |s| s.bg(hover))
}

/// Chevron after the segment of `parent`: menu of its sub-folders.
fn chevron(app: &Shell, i: usize, parent: &Location, cx: &mut Context<Shell>) -> Stateful<Div> {
    let p = app.pal;
    let id = ("crumb-chevron", i);
    let glyph = if menu::is_open(app, id) { icons::ICON_KEYBOARD_ARROW_DOWN } else { icons::ICON_CHEVRON_RIGHT };
    let button = crumb_button(id, CHEVRON - 2.0, 24.0, 6.0, &p).mr(u(2.0)).child(icon(glyph, 16.0, p.on_surface_variant));
    let parent = parent.clone();
    menu::drop_down(button, id, 240.0, Some(432.0), cx, move |app, _| subfolder_menu(app, &parent))
}

fn crumb(i: usize, s: &Segment, width: f32, last: bool, p: &theme::Palette, cx: &mut Context<Shell>) -> Stateful<Div> {
    let drop_color = p.primary_container;
    let loc = s.loc.clone();
    crumb_button(("crumb", i), width, 28.0, 8.0, p)
        .when(last, |d| d.flex_shrink(1.0))
        .justify_start()
        .pl(u(8.0))
        .pr(u(4.0))
        .text_size(u(13.5))
        .text_color(p.on_surface)
        .child(widgets::elided(s.label.clone()))
        .on_click(cx.listener(move |app, _, _, cx| {
            // Not the edit mode of the bar.
            cx.stop_propagation();
            if !last {
                app.run(Cmd::Navigate(loc.clone()), cx);
            }
        }))
        .when_some(s.loc.path().filter(|_| matches!(s.loc, Location::Folder(_))).map(|d| d.to_path_buf()), |d, dest| {
            let external = dest.clone();
            d.drag_over::<DragPayload>(move |st, _, _, _| if last { st } else { st.bg(drop_color) })
                .on_drop(cx.listener(move |app, payload: &DragPayload, window, cx| {
                    let copy = window.modifiers().secondary(cx);
                    app.run(Cmd::Drop { paths: payload.paths.clone(), dest: dest.clone(), copy }, cx);
                }))
                // Files of another application.
                .drag_over::<ExternalPaths>(move |st, _, _, _| st.bg(drop_color))
                .on_drop(cx.listener(move |app, files: &ExternalPaths, window, cx| {
                    let paths = files.paths().to_vec();
                    let copy = window.modifiers().secondary(cx) || !crate::ui::content::same_volume(&paths, &external);
                    app.run(Cmd::Drop { paths, dest: external.clone(), copy }, cx);
                }))
        })
}

fn folder_line(label: &str, loc: Location) -> Entry {
    Entry::cmd(Some(icons::ICON_FOLDER), label.to_string(), None, true, Cmd::Navigate(loc))
}

fn subfolder_menu(app: &mut Shell, loc: &Location) -> Vec<Entry> {
    let note = |text: &str| vec![Entry::act(Mark::None, text.to_string(), None, false, |_, _, _| {})];
    let lines: Vec<Entry> = match loc {
        // Read in the background: this runs at every redraw while open.
        Location::Folder(p) => match crate::fs::probe::subdirs(p, app.s.show_hidden) {
            Some(dirs) => dirs.iter().take(500).map(|d| folder_line(&util::file_name_of(d), Location::Folder(d.clone()))).collect(),
            None => return note("…"),
        },
        Location::ThisPc => app.drives.iter().map(|d| folder_line(&d.display_name(), Location::Folder(d.path.clone()))).collect(),
        _ => Vec::new(),
    };
    if lines.is_empty() {
        return note(t("No sub-folder"));
    }
    lines
}

fn address_editor(app: &mut Shell, window: &mut Window, cx: &mut Context<Shell>) -> AnyElement {
    let p = app.pal;
    let tab = &mut app.tabs[app.active];
    let text = tab.address_edit.clone().unwrap_or_default();
    let ask_focus = std::mem::take(&mut tab.address_focus_pending);
    let created = app.ui_toolbar.address.is_none();
    if created {
        app.ui_toolbar.suggestion = None;
        app.ui_toolbar.address = Some((tab.id, Field::new(&text, "", window, cx, on_address)));
    }
    let Some((_, field)) = &app.ui_toolbar.address else { return div().into_any_element() };
    if ask_focus || created {
        if field.text(cx) != text {
            field.set(&text, window, cx);
        }
        field.focus(window, cx);
        field.select(0..text.len(), cx);
    }
    let list = suggestions(&text, app.s.show_hidden);
    let selected = app.ui_toolbar.suggestion.filter(|&i| i < list.len());
    let popup = (!list.is_empty()).then(|| {
        let mut col = div()
            .id("address-suggestions")
            .occlude()
            .w(u(bar_width(window)))
            .p(u(6.0))
            .rounded(u(12.0))
            .bg(p.surface_container)
            .border(px(1.0))
            .border_color(p.outline_variant.opacity(0.6))
            .shadow(theme::popup_shadow());
        for (i, s) in list.into_iter().enumerate() {
            let hover = p.hover();
            col = col.child(
                div()
                    .id(("suggestion", i))
                    .h(u(34.0))
                    .py(u(1.0))
                    // The field keeps the focus.
                    .on_mouse_down(MouseButton::Left, |_, window, cx| {
                        window.prevent_default();
                        cx.stop_propagation();
                    })
                    .child(
                        div()
                            .id("line")
                            .size_full()
                            .rounded(u(8.0))
                            .flex()
                            .items_center()
                            .px(u(12.0))
                            .when(selected == Some(i), |d| d.bg(hover))
                            .hover(move |st| st.bg(hover))
                            .child(div().flex_none().w(u(32.0)).child(icon(icons::ICON_FOLDER, 20.0, p.on_surface_variant)))
                            .child(widgets::elided(s.clone()).flex_1().text_size(u(13.5)).text_color(p.on_surface)),
                    )
                    .on_click(cx.listener(move |app, _: &ClickEvent, window, cx| {
                        app.focus.focus(window, cx);
                        go_to_typed(app, &s, cx);
                        cx.notify();
                    })),
            );
        }
        deferred(div().absolute().left_0().top(u(40.0)).child(col)).with_priority(35)
    });
    let Some((_, field)) = &app.ui_toolbar.address else { return div().into_any_element() };
    div()
        .id("address-edit")
        .relative()
        .w_full()
        .h(u(36.0))
        .rounded_full()
        .bg(p.surface_lowest)
        .border(u(2.0))
        .border_color(p.primary)
        .px(u(14.0))
        .flex()
        .items_center()
        .on_key_down(cx.listener(|app, ev: &KeyDownEvent, window, cx| {
            if ev.keystroke.key == "escape" {
                app.tab_mut().address_edit = None;
                app.focus.focus(window, cx);
                cx.stop_propagation();
                cx.notify();
            }
        }))
        .capture_action(cx.listener(|app, _: &IndentInline, window, cx| {
            cx.stop_propagation();
            complete(app, window, cx);
        }))
        .capture_action(cx.listener(|app, _: &MoveDown, _, cx| {
            cx.stop_propagation();
            choose_suggestion(app, false, cx);
        }))
        .capture_action(cx.listener(|app, _: &MoveUp, _, cx| {
            cx.stop_propagation();
            choose_suggestion(app, true, cx);
        }))
        .child(div().flex_1().min_w_0().child(field.input().appearance(false).text_size(u(13.5)).px_0().text_color(p.on_surface)))
        .children(popup)
        .into_any_element()
}

fn on_address(app: &mut Shell, ev: &InputEvent, text: SharedString, window: &mut Window, cx: &mut Context<Shell>) {
    // Of the tab being edited, not of the one just selected.
    let Some((of, field)) = &app.ui_toolbar.address else { return };
    if app.tab().id != *of || app.tab().address_edit.is_none() {
        return;
    }
    match ev {
        InputEvent::Change => {
            app.tab_mut().address_edit = Some(text.to_string());
            app.ui_toolbar.suggestion = None;
        }
        InputEvent::PressEnter { .. } => {
            let chosen = app.ui_toolbar.suggestion.and_then(|i| suggestions(&text, app.s.show_hidden).into_iter().nth(i));
            app.focus.focus(window, cx);
            go_to_typed(app, &chosen.unwrap_or_else(|| text.to_string()), cx);
        }
        // Not when another window becomes active.
        InputEvent::Blur if !field.is_focused(window, cx) => app.tab_mut().address_edit = None,
        _ => {}
    }
}

/// Arrows: goes through the suggestions, and back to the typed text.
fn choose_suggestion(app: &mut Shell, back: bool, cx: &mut Context<Shell>) {
    let n = suggestions(app.tab().address_edit.as_deref().unwrap_or_default(), app.s.show_hidden).len();
    if n == 0 {
        return;
    }
    app.ui_toolbar.suggestion = match (app.ui_toolbar.suggestion, back) {
        (None, false) => Some(0),
        (None, true) => Some(n - 1),
        (Some(i), false) => Some(i + 1).filter(|&i| i < n),
        (Some(i), true) => i.checked_sub(1),
    };
    cx.notify();
}

/// Tab: writes the chosen suggestion (the first one by default), ready to
/// type the next folder.
fn complete(app: &mut Shell, window: &mut Window, cx: &mut Context<Shell>) {
    let list = suggestions(app.tab().address_edit.as_deref().unwrap_or_default(), app.s.show_hidden);
    let Some(s) = list.get(app.ui_toolbar.suggestion.unwrap_or(0)) else { return };
    let text = format!("{s}{}", std::path::MAIN_SEPARATOR);
    if let Some((_, field)) = &app.ui_toolbar.address {
        field.set(&text, window, cx);
        field.select(text.len()..text.len(), cx);
    }
    app.ui_toolbar.suggestion = None;
    app.tab_mut().address_edit = Some(text);
    cx.notify();
}

fn go_to_typed(app: &mut Shell, text: &str, cx: &mut Context<Shell>) {
    let ti = app.active;
    app.tabs[ti].address_edit = None;
    let trimmed = text.trim();
    let lower = trimmed.to_lowercase();
    let loc = match lower.as_str() {
        "" => return,
        "home" | "accueil" => Some(Location::Home),
        "this pc" | "ce pc" | "computer" => Some(Location::ThisPc),
        "recycle bin" | "corbeille" | "shell:recyclebinfolder" => Some(Location::RecycleBin),
        "gallery" | "galerie" => Some(Location::Gallery),
        _ => None,
    };
    if let Some(l) = loc {
        app.run(Cmd::Navigate(l), cx);
        return;
    }
    // Checked in the background (a dead share takes seconds to fail).
    let path = util::expand_user_path(trimmed);
    app.check_and_open(ti, path, Some(trimmed.to_string()));
}

fn suggestions(text: &str, show_hidden: bool) -> Vec<String> {
    let text = text.trim();
    if text.is_empty() {
        return Vec::new();
    }
    let path = util::expand_user_path(text);
    let (dir, prefix) = if text.ends_with(['\\', '/']) {
        (path.clone(), String::new())
    } else {
        match (path.parent(), path.file_name()) {
            (Some(d), Some(f)) => (d.to_path_buf(), f.to_string_lossy().to_lowercase()),
            _ => return Vec::new(),
        }
    };
    // Read in the background: this runs at every redraw while typing.
    let Some(dirs) = crate::fs::probe::subdirs(&dir, show_hidden) else {
        return Vec::new();
    };
    dirs.iter()
        .filter(|d| util::file_name_of(d).to_lowercase().starts_with(&prefix))
        .filter(|d| !util::paths_equal(d, &path))
        .take(12)
        .map(|d| d.to_string_lossy().into_owned())
        .collect()
}

// ---------------------------------------------------------------------------

/// Tool bar being filled from the left; keeps the width used so far.
struct Bar {
    items: Vec<AnyElement>,
    used: f32,
}

impl Bar {
    const GAP: f32 = 4.0;

    fn push(&mut self, item: impl IntoElement, width: f32) {
        self.items.push(item.into_any_element());
        self.used += width + Bar::GAP;
    }

    fn separator(&mut self) {
        self.push(widgets::vsep(34.0), 9.0);
    }

    /// Round icon button.
    fn icon(&mut self, id: &'static str, i: Icon, tip: &str, enabled: bool, cmd: Cmd, cx: &mut Context<Shell>) {
        self.push(runs(widgets::icon_button(id, i, tip, enabled), enabled, cmd, cx), 36.0);
    }

    /// Button with a text, disabled if it has no command.
    fn pill(&mut self, i: Icon, label: &'static str, variant: Variant, cmd: Option<Cmd>, window: &Window, cx: &mut Context<Shell>) {
        let mut button = widgets::pill_button(label, Some(i), label, false, cmd.is_some(), variant);
        if let Some(cmd) = cmd {
            button = runs(button, true, cmd, cx);
        }
        self.push(button, pill_width(label, false, window));
    }
}

/// Width of a [`widgets::pill_button`] with an icon.
fn pill_width(label: &str, chevron: bool, window: &Window) -> f32 {
    if label.is_empty() {
        return if chevron { 70.0 } else { 52.0 };
    }
    text_width(label, 13.0, SEMIBOLD, window) + if chevron { 76.0 } else { 58.0 }
}

/// Room for what ends the command bar: "Sort" and "View" (with their text or
/// not), "...", and the two buttons on the right.
fn tail(texts: bool, window: &Window) -> f32 {
    let pill = |s: &'static str| pill_width(if texts { t(s) } else { "" }, true, window) + Bar::GAP;
    2.0 * (9.0 + Bar::GAP) + pill("Sort") + pill("View") + 3.0 * (36.0 + Bar::GAP)
}

pub fn command_bar(app: &mut Shell, window: &mut Window, cx: &mut Context<Shell>) -> AnyElement {
    let p = app.pal;
    let width = window_width(window) - 24.0;
    let tab = app.tab();
    let loc = tab.loc.clone();
    let has_sel = tab.sel_count > 0;
    let single = tab.sel_count == 1;
    let can_paste = loc.target_dir().is_some() && (app.clip.is_some() || app.clipboard_has_files);
    let keys = |label: &'static str, keys: &str| format!("{} ({})", t(label), shortcut(keys));
    let mut bar = Bar { items: Vec::new(), used: 0.0 };

    if matches!(loc, Location::RecycleBin) {
        let full = !tab.entries.is_empty();
        bar.pill(icons::ICON_DELETE_FOREVER, t("Empty Recycle Bin"), Variant::Tonal, full.then_some(Cmd::EmptyTrash), window, cx);
        bar.separator();
        if width - bar.used > 980.0 {
            bar.pill(icons::ICON_RESTORE_FROM_TRASH, t("Restore all items"), Variant::Text, full.then_some(Cmd::RestoreAll), window, cx);
            bar.pill(icons::ICON_RESTORE, t("Restore the selected items"), Variant::Text, has_sel.then_some(Cmd::RestoreSelected), window, cx);
        } else {
            bar.icon("restore-all", icons::ICON_RESTORE_FROM_TRASH, t("Restore all items"), full, Cmd::RestoreAll, cx);
            bar.icon("restore", icons::ICON_RESTORE, t("Restore the selected items"), has_sel, Cmd::RestoreSelected, cx);
        }
        bar.separator();
        bar.icon("purge", icons::ICON_DELETE, t("Delete"), has_sel, Cmd::Delete { permanent: true }, cx);
    } else if let Location::Archive { archive, .. } = &loc {
        // Archives are read-only: extract, copy out.
        bar.pill(icons::ICON_UNARCHIVE, t("Extract all"), Variant::Tonal, Some(Cmd::ExtractAll(archive.clone())), window, cx);
        bar.separator();
        bar.icon("copy", icons::ICON_CONTENT_COPY, &keys("Copy", "Ctrl+C"), has_sel, Cmd::Copy, cx);
        bar.icon("copy-path", icons::ICON_LINK, &keys("Copy as path", "Ctrl+Shift+C"), has_sel, Cmd::CopyPath, cx);
    } else {
        let can_create = loc.target_dir().is_some();
        // Like Explorer: "Extract all" appears when an archive is selected.
        let archive = tab.single_selected().filter(|e| !e.is_dir && crate::archive::is_archive(&e.path)).map(|e| e.path.clone());
        // The last text to go in a narrow window.
        let icons = if archive.is_some() { 7.0 } else { 6.0 };
        let rest = icons * (36.0 + Bar::GAP) + 2.0 * (9.0 + Bar::GAP) + tail(false, window);
        let new_label = if pill_width(t("New"), true, window) + rest <= width { t("New") } else { "" };
        let new = widgets::pill_button("new", Some(icons::ICON_ADD), new_label, true, can_create, Variant::Tonal).when(new_label.is_empty(), |b| b.tip(t("New")));
        let new = if can_create { menu::drop_down(new, "new", menus::NEW_WIDTH, None, cx, menus::new_menu) } else { new };
        bar.push(new, pill_width(new_label, true, window));
        bar.separator();
        bar.icon("cut", icons::ICON_CONTENT_CUT, &keys("Cut", "Ctrl+X"), has_sel, Cmd::Cut, cx);
        bar.icon("copy", icons::ICON_CONTENT_COPY, &keys("Copy", "Ctrl+C"), has_sel, Cmd::Copy, cx);
        bar.icon("paste", icons::ICON_CONTENT_PASTE, &keys("Paste", "Ctrl+V"), can_paste, Cmd::Paste, cx);
        bar.icon("rename", icons::ICON_DRIVE_FILE_RENAME_OUTLINE, &keys("Rename", "F2"), single, Cmd::Rename, cx);
        bar.icon("copy-path", icons::ICON_LINK, &keys("Copy as path", "Ctrl+Shift+C"), has_sel, Cmd::CopyPath, cx);
        bar.icon("delete", icons::ICON_DELETE, &keys("Delete", "Del"), has_sel, Cmd::Delete { permanent: false }, cx);
        if let Some(a) = archive {
            bar.separator();
            if bar.used + pill_width(t("Extract all"), false, window) + tail(false, window) <= width {
                bar.pill(icons::ICON_UNARCHIVE, t("Extract all"), Variant::Text, Some(Cmd::ExtractAll(a)), window, cx);
            } else {
                bar.icon("extract", icons::ICON_UNARCHIVE, t("Extract all"), true, Cmd::ExtractAll(a), cx);
            }
        }
    }
    // "Sort" and "View" lose their text in a narrow window.
    let wide = bar.used + tail(true, window) <= width;
    let label = |s: &'static str| if wide { t(s) } else { "" };
    bar.separator();
    let browsing = !matches!(loc, Location::Home | Location::ThisPc);
    let sort = widgets::text_button("sort", Some(icons::ICON_SWAP_VERT), label("Sort"), true, browsing).when(!wide, |b| b.tip(t("Sort")));
    let sort = if browsing { menu::drop_down(sort, "sort", menus::SORT_WIDTH, None, cx, menus::sort_menu) } else { sort };
    bar.push(sort, pill_width(label("Sort"), true, window));
    let view = widgets::text_button("view", Some(menus::view_icon(app.tab().mode)), label("View"), true, true).when(!wide, |b| b.tip(t("View")));
    bar.push(menu::drop_down(view, "view", menus::VIEW_WIDTH, None, cx, menus::view_menu), pill_width(label("View"), true, window));
    bar.separator();
    let more = widgets::icon_button("more", icons::ICON_MORE_HORIZ, "", true);
    bar.push(menu::drop_down(more, "more", menus::MORE_WIDTH, None, cx, menus::more_menu), 36.0);

    // Right side: details / preview pane toggles, from right to left.
    let mut right = Vec::new();
    let mut free = width - bar.used - 36.0 - Bar::GAP;
    let preview = widgets::icon_button_sized("preview-pane", icons::ICON_VERTICAL_SPLIT, 36.0, 20.0, &keys("Preview pane", "Alt+P"), true, app.s.preview_pane);
    right.push(runs(preview, true, Cmd::TogglePreview, cx).into_any_element());
    let details = if free > 150.0 {
        free -= pill_width(t("Details"), false, window) + Bar::GAP;
        let variant = if app.s.details_pane { Variant::Tonal } else { Variant::Text };
        widgets::pill_button("details-pane", Some(icons::ICON_INFO), t("Details"), false, true, variant)
    } else {
        free -= 36.0 + Bar::GAP;
        widgets::icon_button_sized("details-pane", icons::ICON_INFO, 36.0, 20.0, "", true, app.s.details_pane)
    };
    right.push(runs(details.tip(keys("Details pane", "Alt+Shift+P")), true, Cmd::ToggleDetails, cx).into_any_element());
    // Index status
    let st = crate::index::status();
    if let Some(root) = st.crawling.filter(|_| free > 260.0) {
        let txt = format!("{} {} · {}", t("Indexing"), util::file_name_of(&root), util::format_count(st.crawled as u64));
        right.push(widgets::elided(txt).mr(u(8.0)).text_size(u(11.5)).text_color(p.on_surface_variant).into_any_element());
        right.push(widgets::spinner("indexing", 14.0));
    }
    div()
        .flex_none()
        .w_full()
        .h(u(COMMAND_HEIGHT))
        .bg(p.bg)
        .border_b(px(1.0))
        .border_color(p.outline_variant.opacity(0.5))
        .px(u(12.0))
        .flex()
        .items_center()
        .gap(u(Bar::GAP))
        .children(bar.items)
        .child(div().flex_1().min_w_0().flex().flex_row_reverse().items_center().gap(u(Bar::GAP)).children(right))
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn leading_segments_leave_first() {
        let w = [50.0, 50.0, 50.0];
        assert_eq!(first_visible(&w, 1000.0), 0);
        assert_eq!(first_visible(&w, 216.0), 0);
        assert_eq!(first_visible(&w, 215.0), 1);
        assert_eq!(first_visible(&w, 100.0), 2);
        // The current folder stays, however narrow the window.
        assert_eq!(first_visible(&w, 10.0), 2);
        assert_eq!(first_visible(&[], 10.0), 0);
    }

    #[cfg(unix)]
    #[test]
    fn segments_of_a_folder_and_an_archive() {
        let folder = segments(&Location::Folder("/a/b".into()));
        assert_eq!(folder.last().map(|s| s.label.as_str()), Some("b"));
        assert!(folder[1].loc == Location::Folder("/".into()));
        let inner = segments(&Location::Archive { archive: "/a/x.zip".into(), inner: "one/two".into() });
        let n = inner.len();
        assert_eq!(inner[n - 3].label, "x.zip");
        assert!(inner[n - 2].loc == Location::Archive { archive: "/a/x.zip".into(), inner: "one".into() });
        assert_eq!(inner[n - 1].label, "two");
    }
}
