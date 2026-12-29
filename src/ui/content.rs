//! The file views: Details, List, Small to Extra large icons, Tiles and
//! Content.
//!
//! A view knows where every item is ([`Geo`]) and only builds the visible
//! ones, so a folder of 200 000 files costs the same as a small one. The
//! pointer is handled for the whole view at once: the items are only drawn.

mod geo;
mod header;
mod items;
mod rename;
mod scroll;

use crate::app::{Cmd, DragPayload, Shell};
use crate::i18n::t;
use crate::model::{Location, ViewMode};
use crate::tab::{LayoutInfo, Marquee};
use crate::ui::icons::{self, icon};
use crate::ui::theme::{self, u, SEMIBOLD};
use crate::ui::{menu, menus, pages, searchpanel, widgets, FileDragExt as _};
use crate::util;
use geo::{Geo, Rect};
use gpui_kit::component::scroll::{ScrollableElement as _, ScrollbarAxis};
use gpui_kit::prelude::*;
use gpui_kit::{
    canvas, container_query, div, px, relative, AnyElement, ClickEvent, Context, DispatchPhase, DragMoveEvent, ExternalPaths, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels,
    Point, ScrollEvent, Size, Window,
};
use scroll::Scroll;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// Views keep their own scroll position.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Kind {
    Details,
    List,
    Grid,
}

impl Kind {
    fn of(mode: ViewMode) -> Kind {
        match mode {
            ViewMode::Details => Kind::Details,
            ViewMode::List => Kind::List,
            _ => Kind::Grid,
        }
    }
}

/// Left button held down.
struct Press {
    at: Point<Pixels>,
    /// Point of the content.
    from: (f64, f64),
    /// Entry pressed; none: the background.
    item: Option<u32>,
    check_box: bool,
    /// Went too far for a click: a drag or a selection rectangle.
    moved: bool,
}

/// What the last frame showed, to know what is under the pointer.
struct Frame {
    tab: u64,
    geo: Geo,
    scroll: Scroll,
}

#[derive(Default)]
pub struct ContentUi {
    /// By tab.
    scroll: HashMap<(u64, Kind), Scroll>,
    frame: Option<Frame>,
    /// Pointer over the view.
    mouse: Option<Point<Pixels>>,
    /// Entry under it.
    hover: Option<u32>,
    press: Option<Press>,
    /// Folder that would receive the dragged files.
    drop_on: Option<u32>,
    /// Files of another application are over the view: copied or moved?
    external: Option<bool>,
    auto_scroll: bool,
    rename: Option<rename::Editor>,
    last_zoom: Option<Instant>,
}

/// Movement of the pointer (points) that makes a click a drag.
const DRAG_THRESHOLD: f32 = 5.0;

pub fn same_volume(paths: &[PathBuf], dest: &Path) -> bool {
    let Some(first) = paths.first() else { return true };
    #[cfg(windows)]
    {
        let root = |p: &Path| p.components().next().map(|c| c.as_os_str().to_string_lossy().to_lowercase());
        root(first) == root(dest)
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let dev = |p: &Path| std::fs::metadata(p).map(|m| m.dev()).ok();
        let parent = first.parent().unwrap_or(first);
        dev(parent) == dev(dest)
    }
    #[cfg(not(any(windows, unix)))]
    {
        let _ = (first, dest);
        true
    }
}

pub fn render(app: &mut Shell, window: &mut Window, cx: &mut Context<Shell>) -> AnyElement {
    let body = match app.tab().loc {
        Location::Home => pages::home(app, window, cx),
        Location::ThisPc => pages::this_pc(app, window, cx),
        _ => files(app, window, cx),
    };
    div()
        .id("content")
        .relative()
        .size_full()
        // Ctrl + wheel: next view mode, larger or smaller.
        .on_scroll(cx.listener(|app, ev: &ScrollEvent, _, cx| {
            let dy = f32::from(ev.delta.pixel_delta(px(16.0)).y);
            if ev.modifiers.secondary(cx) && dy.abs() > 2.0 {
                zoom(app, dy > 0.0, cx);
            }
        }))
        .on_pinch(cx.listener(|app, ev: &gpui_kit::PinchEvent, _, cx| {
            if ev.delta.abs() > 0.01 {
                zoom(app, ev.delta > 0.0, cx);
            }
        }))
        .child(body)
        .when_some(app.tab().loc.target_dir().map(Path::to_path_buf), |d, dest| external_drop(app, d, dest, cx))
        .into_any_element()
}

fn zoom(app: &mut Shell, larger: bool, cx: &mut Context<Shell>) {
    if app.ui_content.last_zoom.is_some_and(|at| at.elapsed() < Duration::from_millis(180)) {
        return;
    }
    app.ui_content.last_zoom = Some(Instant::now());
    let order = [ViewMode::ExtraLargeIcons, ViewMode::LargeIcons, ViewMode::MediumIcons, ViewMode::SmallIcons, ViewMode::List, ViewMode::Details];
    let cur = app.tab().mode;
    let i = order.iter().position(|m| *m == cur).unwrap_or(5);
    let to = if larger { i.saturating_sub(1) } else { (i + 1).min(order.len() - 1) };
    if order[to] != cur {
        app.run(Cmd::SetView(order[to]), cx);
    }
}

/// Whether files of another application are copied (or moved) here.
fn copies(paths: &[PathBuf], dest: &Path, window: &Window, cx: &gpui_kit::App) -> bool {
    !same_volume(paths, dest) || window.modifiers().secondary(cx)
}

/// Files dragged from other applications, into `dest`.
fn external_drop(app: &mut Shell, d: gpui_kit::Stateful<gpui_kit::Div>, dest: PathBuf, cx: &mut Context<Shell>) -> gpui_kit::Stateful<gpui_kit::Div> {
    let p = widgets::pal();
    if !cx.has_active_drag() {
        app.ui_content.external = None;
    }
    let hint = app.ui_content.external.map(|copy| {
        div()
            .absolute()
            .inset(u(8.0))
            .rounded(u(16.0))
            .border(u(2.0))
            .border_color(p.primary)
            .bg(p.primary_container.opacity(0.5))
            .flex()
            .items_center()
            .justify_center()
            .text_size(u(16.0))
            .font_weight(SEMIBOLD)
            .text_color(p.on_primary_container)
            .child(widgets::elided(format!("{} → {}", if copy { t("Copy") } else { t("Move") }, util::file_name_of(&dest))))
    });
    d.children(hint)
    .on_drag_move(cx.listener({
        let dest = dest.clone();
        move |app, ev: &DragMoveEvent<ExternalPaths>, window, cx| {
            let over = ev.bounds.contains(&ev.event.position);
            if over != app.ui_content.external.is_some() {
                app.ui_content.external = over.then(|| copies(ev.drag(cx).paths(), &dest, window, cx));
                cx.notify();
            }
        }
    }))
    .on_drop(cx.listener(move |app, paths: &ExternalPaths, window, cx| {
        let paths: Vec<PathBuf> = paths.paths().iter().filter(|p| !p.as_os_str().is_empty()).cloned().collect();
        if !paths.is_empty() {
            let copy = copies(&paths, &dest, window, cx);
            app.run(Cmd::Drop { paths, dest: dest.clone(), copy }, cx);
        }
    }))
}

fn files(app: &mut Shell, window: &mut Window, cx: &mut Context<Shell>) -> AnyElement {
    rename::prepare(app, window, cx);
    let p = app.pal;
    let tb = app.tab();
    // Thin bar at the top.
    let deep = matches!(&tb.loc, Location::Search { mode, .. } if mode.deep);
    let since = tb.load_started.elapsed();
    let bar = tb.loading && !deep && since > Duration::from_millis(120);
    let message = tb.view.is_empty().then(|| message(app)).flatten();
    if app.tab().loading && since <= Duration::from_millis(250) {
        app.wake_after(Duration::from_millis(60), cx);
    }
    let message = message.map(|(i, text)| message_element(app, i, text, window, cx));
    let shell = cx.entity();
    div()
        .relative()
        .size_full()
        .overflow_hidden()
        .child(container_query(move |size, window, cx| shell.update(cx, |app, cx| view(app, size, window, cx))))
        .when(bar, |d| d.child(div().absolute().top_0().left(u(16.0)).right(u(16.0)).child(widgets::progress_bar("loading", None, 3.0, p.primary, gpui_kit::transparent_black()))))
        .children(message)
        .into_any_element()
}

/// What to say when there is nothing to show.
fn message(app: &Shell) -> Option<(icons::Icon, String)> {
    let tb = app.tab();
    if let Some(e) = &tb.error {
        return Some((icons::ICON_ERROR, format!("{}\n\n{}", t("Location is not available"), e)));
    }
    if tb.loading {
        let searching = tb.loc.is_search() || matches!(tb.loc, Location::Gallery);
        let text = if searching { t("Searching...") } else { t("Working on it...") };
        return (tb.load_started.elapsed() > Duration::from_millis(250)).then(|| (icons::ICON_HOURGLASS_EMPTY, text.to_string()));
    }
    let filtered = tb.find.as_deref().is_some_and(|f| !f.trim().is_empty()) && !tb.entries.is_empty();
    let text = if tb.loc.is_search() {
        t("No items match your search.")
    } else if filtered {
        t("No items in this folder match your search.")
    } else if matches!(tb.loc, Location::RecycleBin) {
        t("Recycle Bin is empty.")
    } else if matches!(tb.loc, Location::Gallery) {
        t("Your photos will show up here.")
    } else {
        t("This folder is empty.")
    };
    Some((icons::ICON_FOLDER_OPEN, text.to_string()))
}

fn message_element(app: &mut Shell, i: icons::Icon, text: String, window: &mut Window, cx: &mut Context<Shell>) -> AnyElement {
    let p = app.pal;
    // Nothing found: offer to search every sub-folder (and contents).
    let tb = app.tab();
    let query = match &tb.loc {
        Location::Search { query, mode, .. } => Some((query.clone(), !mode.deep)),
        _ => tb.find.clone().filter(|f| !f.trim().is_empty() && !tb.entries.is_empty()).map(|f| (f, true)),
    };
    let query = query.filter(|_| !tb.loading && tb.error.is_none());
    let controls = query.map(|(q, deeper)| searchpanel::deep_controls(app, window, cx, &q, deeper));
    // Only the controls take the clicks: the background keeps its menu.
    div()
        .absolute()
        .left_0()
        .right_0()
        .top(relative(0.38))
        .mt(u(-64.0))
        .flex()
        .flex_col()
        .items_center()
        .child(icon(icons::outlined(i), 48.0, p.on_surface_variant.opacity(0.6)))
        .child(div().mt(u(16.0)).max_w(relative(0.7)).text_center().text_size(u(14.0)).text_color(p.on_surface_variant).line_clamp(6).text_ellipsis().child(text))
        .children(controls.map(|c| div().mt(u(14.0)).max_w_full().h(u(40.0)).flex().items_center().justify_center().child(c)))
        .into_any_element()
}

/// Places the items for a view of this size, then builds the visible ones.
fn view(app: &mut Shell, size: Size<Pixels>, window: &mut Window, cx: &mut Context<Shell>) -> AnyElement {
    let k = theme::scale() as f64;
    let (vw, vh) = (f64::from(size.width) / k, f64::from(size.height) / k);
    let ti = app.active;
    let mode = app.tabs[ti].mode;
    let kind = Kind::of(mode);
    let tab_id = app.tabs[ti].id;
    let n = app.tabs[ti].view.len();
    let compact = app.s.compact;
    let cols = if kind == Kind::Details { header::columns(app) } else { Vec::new() };
    let style = items::grid_style(mode, compact, vw);

    let (geo, content, layout) = match kind {
        Kind::Details => {
            let row_h = if compact { 26.0 } else { 32.0 };
            let total = header::start(app) + cols.iter().map(|c| c.width(&app.s.columns) as f64).sum::<f64>() + 24.0;
            // Free space stays before the rows, below them and to the right
            // of the columns, like in Explorer: it is "the folder", for its
            // menu, the selection rectangle and deselecting.
            let content = (total.max(vw), (header::HEIGHT + (n as f64 + 2.0) * row_h).max(vh));
            let geo = Geo::Rows { top: header::HEIGHT, row_h, left: header::GUTTER, right: (total - 16.0).min(content.0) };
            let bar = if content.0 > vw { 14.0 } else { 0.0 };
            let rows = ((vh - header::HEIGHT - bar) / row_h).floor().max(1.0) as usize;
            (geo, content, LayoutInfo { cols: 1, rows_per_page: rows, column_major: false })
        }
        Kind::List => {
            let (row_h, col_w, pad) = (if compact { 24.0 } else { 28.0 }, 280.0, (16.0, 10.0));
            let rows = (((vh - pad.1 * 2.0 - 12.0) / row_h).floor() as usize).max(1);
            let ncols = n.div_ceil(rows).max(1);
            let content = ((pad.0 * 2.0 + ncols as f64 * col_w).max(vw), vh);
            (Geo::Columns { pad, col_w, row_h, rows }, content, LayoutInfo { cols: ncols, rows_per_page: rows, column_major: true })
        }
        Kind::Grid => {
            let pad = (16.0, 10.0);
            let avail = vw - pad.0 * 2.0 - 4.0;
            let cell = style.cell;
            let cols = ((avail / cell.0).floor() as usize).max(1);
            // Icons share the free width.
            let w = if style.vertical || mode == ViewMode::Content { (avail / cols as f64).max(cell.0).min(cell.0 * 1.25) } else { cell.0 };
            let content = (vw, (pad.1 * 2.0 + n.div_ceil(cols) as f64 * cell.1 + 24.0).max(vh));
            let rows = (vh / cell.1).floor().max(1.0) as usize;
            (Geo::Grid { pad, cell: (w, cell.1), cols }, content, LayoutInfo { cols, rows_per_page: rows, column_major: false })
        }
    };

    let ui = &mut app.ui_content;
    if ui.scroll.len() > app.tabs.len() * 3 {
        ui.scroll.retain(|(id, _), _| app.tabs.iter().any(|t| t.id == *id));
    }
    let scroll = ui.scroll.entry((tab_id, kind)).or_default().clone();
    let tab = &mut app.tabs[ti];
    tab.layout = layout;
    let ppp = window.scale_factor() as f64 * k;
    scroll.layout((vw, vh), content, ppp);
    // Not before the items are in their final order.
    if !tab.view_dirty {
        if std::mem::take(&mut tab.reset_scroll) {
            scroll.reset();
        }
        if std::mem::take(&mut tab.scroll_to_focus) {
            if let Some(pos) = tab.focus_pos() {
                let mut r = geo.cell(pos);
                if kind == Kind::Details {
                    r.y0 -= header::HEIGHT;
                    if content.0 > vw {
                        r.y1 += 14.0; // above the horizontal scroll bar
                    }
                    // Not sideways: rows are often wider than the view.
                    (r.x0, r.x1) = (scroll.at().0, scroll.at().0 + vw);
                }
                scroll.reveal(r);
            }
        }
        scroll.layout((vw, vh), content, ppp);
    }
    app.ui_content.frame = Some(Frame { tab: tab_id, geo, scroll: scroll.clone() });
    if let Some(mouse) = &mut app.ui_content.mouse {
        *mouse = window.mouse_position();
    }
    app.ui_content.hover = under_pointer(app, cx);
    if !cx.has_active_drag() {
        app.ui_content.drop_on = None;
    }

    let at = scroll.at();
    let painter = items::Painter::new(app, window, &geo, at, &style, &cols, cx);
    // Items with a longer name when selected or under the pointer go on top.
    let (mut below, mut above) = (Vec::new(), Vec::new());
    for pos in geo.hits(scroll.visible(), n) {
        let (el, raised) = painter.item(app, pos);
        if raised { &mut above } else { &mut below }.push(el);
    }
    let editor = rename::element(app, &geo, at, &style, &cols, cx);
    let header = (kind == Kind::Details).then(|| header::render(app, &cols, at.0, content.0, cx));

    let p = app.pal;
    let tab = &app.tabs[ti];
    let marquee = tab.marquee.as_ref().map(|m| {
        let r = Rect::between(m.start, m.cur).moved(-at.0, -at.1);
        place(r).rounded(u(4.0)).border_1().border_color(p.primary).bg(p.primary.opacity(0.16))
    });
    let press = app.ui_content.press.as_ref();
    let payload = press.filter(|p| p.moved && !matches!(tab.loc, Location::RecycleBin)).and_then(|p| p.item).filter(|_| !cx.has_active_drag()).map(|_| DragPayload { paths: tab.selected_paths() });
    let hand = app.s.single_click && app.ui_content.hover.is_some();
    let line = window.line_height();
    let axis = match kind {
        Kind::Details => ScrollbarAxis::Both,
        Kind::List => ScrollbarAxis::Horizontal,
        Kind::Grid => ScrollbarAxis::Vertical,
    };
    let track = track(scroll.clone(), press.is_some(), cx);
    div()
        .id(("files", tab_id))
        .relative()
        .size_full()
        .overflow_hidden()
        .when(hand, |d| d.cursor_pointer())
        .on_hover(cx.listener(|app, on: &bool, _, cx| {
            if !on {
                app.ui_content.mouse = None;
                if app.ui_content.hover.take().is_some() {
                    cx.notify();
                }
            }
        }))
        .on_mouse_move(cx.listener(|app, ev: &MouseMoveEvent, _, cx| {
            app.ui_content.mouse = Some(ev.position);
            let hover = under_pointer(app, cx);
            if hover != app.ui_content.hover {
                app.ui_content.hover = hover;
                cx.notify();
            }
        }))
        .on_mouse_down(MouseButton::Left, cx.listener(press_left))
        .on_mouse_down(MouseButton::Middle, cx.listener(|app, ev: &MouseDownEvent, _, cx| {
            let tab = app.tab();
            if let Some(e) = entry_at(app, ev.position).and_then(|i| tab.entries.get(i as usize)).filter(|e| e.is_dir) {
                let path = e.path.clone();
                app.run(Cmd::OpenInNewTab(path), cx);
            }
        }))
        .on_mouse_down(MouseButton::Right, cx.listener(press_right))
        .on_click(cx.listener(click))
        .on_scroll(cx.listener(move |app, ev: &ScrollEvent, _, cx| {
            if ev.modifiers.secondary(cx) {
                return; // see `render`
            }
            let mut d = ev.delta.pixel_delta(line);
            if kind == Kind::List && d.x == px(0.0) {
                d.x = d.y;
            }
            // Fingers do not move straight.
            if d.x.abs() > d.y.abs() {
                d.y = px(0.0);
            } else if kind != Kind::List {
                d.x = px(0.0);
            }
            let Some(f) = &app.ui_content.frame else { return };
            if f.scroll.by(-f64::from(d.x) / k, -f64::from(d.y) / k) {
                cx.notify();
            }
        }))
        .on_drag_move(cx.listener(|app, ev: &DragMoveEvent<DragPayload>, _, cx| {
            let over = if ev.bounds.contains(&ev.event.position) { entry_at(app, ev.event.position) } else { None };
            let target = over.filter(|i| app.tab().entries.get(*i as usize).is_some_and(|e| e.is_dir && !ev.drag(cx).paths.contains(&e.path)));
            if target != app.ui_content.drop_on {
                app.ui_content.drop_on = target;
                cx.notify();
            }
        }))
        .on_drop(cx.listener(drop_files))
        .when_some(payload, |d, payload| d.drag_files(payload))
        .child(track)
        .children(below)
        .children(above)
        .children(editor)
        .children(marquee)
        .children(header)
        .scrollbar(&scroll, axis)
        .into_any_element()
}

/// An element at this place of the view.
fn place(r: Rect) -> gpui_kit::Div {
    div().absolute().left(u(r.x0 as f32)).top(u(r.y0 as f32)).w(u(r.w() as f32)).h(u(r.h() as f32))
}

// ---------------------------------------------------------------------------
// Pointer

/// Entry at this place of the window.
fn entry_at(app: &Shell, at: Point<Pixels>) -> Option<u32> {
    let f = app.ui_content.frame.as_ref()?;
    let tab = app.tab();
    if f.tab != tab.id || !f.scroll.bounds().contains(&at) {
        return None;
    }
    let pos = f.geo.at(f.scroll.content_point(at), tab.view.len())?;
    tab.view.get(pos).copied()
}

/// Entry to highlight.
fn under_pointer(app: &Shell, cx: &gpui_kit::App) -> Option<u32> {
    if cx.has_active_drag() || app.tab().marquee.is_some() {
        return None;
    }
    entry_at(app, app.ui_content.mouse?)
}

fn press_left(app: &mut Shell, ev: &MouseDownEvent, window: &mut Window, cx: &mut Context<Shell>) {
    // The keyboard is for the files again.
    app.focus.focus(window, cx);
    let item = entry_at(app, ev.position);
    let Some(f) = &app.ui_content.frame else { return };
    let from = f.scroll.content_point(ev.position);
    let left = item.and_then(|i| app.tab().pos(i)).map_or(0.0, |pos| f.geo.item(pos).x0);
    app.ui_content.press = Some(Press { at: ev.position, from, item, check_box: item.is_some() && app.s.checkboxes && from.0 < left + 30.0, moved: false });
    cx.notify();
}

fn press_right(app: &mut Shell, ev: &MouseDownEvent, window: &mut Window, cx: &mut Context<Shell>) {
    match entry_at(app, ev.position) {
        Some(idx) => {
            if !app.tab().is_selected(idx) {
                app.tab_mut().select_only(idx);
                app.update_preview();
            }
            menu::open(app, ev.position, 300.0, menus::item_menu);
        }
        None => {
            background_click(app, ev.modifiers.secondary(cx));
            menu::open(app, ev.position, 260.0, menus::background_menu);
        }
    }
    app.focus.focus(window, cx);
    cx.notify();
}

fn click(app: &mut Shell, ev: &ClickEvent, _: &mut Window, cx: &mut Context<Shell>) {
    let Some(press) = app.ui_content.press.take().filter(|p| !p.moved) else { return };
    cx.notify();
    let m = ev.modifiers();
    let ctrl = m.secondary(cx);
    let Some(idx) = press.item.filter(|i| (*i as usize) < app.tab().entries.len()) else {
        background_click(app, ctrl);
        return;
    };
    let single = app.s.single_click;
    let double = ev.click_count() == 2;
    let tab = app.tab_mut();
    let mut open = false;
    if press.check_box {
        tab.toggle(idx);
    } else if double && !single {
        tab.select_only(idx);
        open = true;
    } else {
        tab.click_select(idx, ctrl, m.shift);
        open = single && !ctrl && !m.shift;
    }
    app.kb_focus_visible = false;
    app.update_preview();
    if open {
        app.run(Cmd::OpenSelected { new_tab: false }, cx);
    }
}

fn background_click(app: &mut Shell, ctrl: bool) {
    if !ctrl {
        app.tab_mut().clear_selection();
        app.update_preview();
    }
    app.kb_focus_visible = false;
}

/// Follows the pointer everywhere while the button is down.
fn track(scroll: Scroll, pressed: bool, cx: &mut Context<Shell>) -> impl IntoElement {
    let shell = cx.entity();
    canvas(
        move |b, _, _| scroll.set_bounds(b),
        move |_, _, window, _| {
            if !pressed {
                return;
            }
            let up = shell.clone();
            window.on_mouse_event(move |ev: &MouseMoveEvent, phase, window, cx| {
                if phase == DispatchPhase::Capture {
                    shell.update(cx, |app, cx| pointer_moved(app, ev, window, cx));
                }
            });
            window.on_mouse_event(move |ev: &MouseUpEvent, phase, _, cx| {
                if phase == DispatchPhase::Capture && ev.button == MouseButton::Left {
                    up.update(cx, released);
                }
            });
        },
    )
    .absolute()
    .inset_0()
}

fn pointer_moved(app: &mut Shell, ev: &MouseMoveEvent, window: &mut Window, cx: &mut Context<Shell>) {
    let Some(press) = &mut app.ui_content.press else { return };
    if ev.pressed_button != Some(MouseButton::Left) {
        // Released where we could not see it.
        press.moved = true;
        released(app, cx);
        return;
    }
    if !press.moved {
        if (ev.position - press.at).magnitude() < f32::from(u(DRAG_THRESHOLD)) as f64 {
            return;
        }
        press.moved = true;
        let (item, start) = (press.item, press.from);
        let add = ev.modifiers.secondary(cx) || ev.modifiers.shift;
        let tab = app.tab_mut();
        match item {
            // The drag starts with the next move: see `payload` in `view`.
            Some(idx) if !tab.is_selected(idx) && !matches!(tab.loc, Location::RecycleBin) => {
                tab.select_only(idx);
                app.update_preview();
            }
            Some(_) => {}
            None => tab.marquee = Some(Marquee { start, cur: start, base: add.then(|| tab.sel.clone()) }),
        }
        cx.notify();
    }
    if app.tab().marquee.is_some() {
        move_marquee(app, ev.position, cx);
        start_auto_scroll(app, ev.position, window, cx);
    }
}

fn released(app: &mut Shell, cx: &mut Context<Shell>) {
    if app.ui_content.press.as_ref().is_some_and(|p| p.moved) {
        app.ui_content.press = None;
        if app.tab_mut().marquee.take().is_some() {
            app.update_preview();
        }
        cx.notify();
    }
}

/// The selection rectangle reaches this place of the window.
fn move_marquee(app: &mut Shell, at: Point<Pixels>, cx: &mut Context<Shell>) {
    let Some(f) = &app.ui_content.frame else { return };
    let cur = f.scroll.content_point(at);
    let geo = f.geo;
    let tab = app.tab_mut();
    let Some(mut m) = tab.marquee.take() else { return };
    if cur != m.cur {
        m.cur = cur;
        let hits = geo.hits(Rect::between(m.start, m.cur), tab.view.len());
        tab.select_positions(&hits, m.base.as_deref());
        cx.notify();
    }
    tab.marquee = Some(m);
}

/// How far to scroll when the pointer is near an edge (points per step).
fn edge_step(app: &Shell, at: Point<Pixels>) -> (f64, f64) {
    let Some(f) = &app.ui_content.frame else { return (0.0, 0.0) };
    let b = f.scroll.bounds();
    let margin = u(24.0);
    let step = |v: Pixels, a: Pixels, b: Pixels| if v > b - margin { 14.0 } else if v < a + margin { -14.0 } else { 0.0 };
    (step(at.x, b.left(), b.right()), step(at.y, b.top(), b.bottom()))
}

fn start_auto_scroll(app: &mut Shell, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Shell>) {
    if app.ui_content.auto_scroll || edge_step(app, at) == (0.0, 0.0) {
        return;
    }
    app.ui_content.auto_scroll = true;
    cx.spawn_in(window, async move |this, cx| loop {
        cx.background_executor().timer(Duration::from_millis(16)).await;
        let go_on = this.update_in(cx, |app, window, cx| {
            let at = window.mouse_position();
            let (dx, dy) = edge_step(app, at);
            let moved = app.tab().marquee.is_some() && app.ui_content.frame.as_ref().is_some_and(|f| f.scroll.by(dx, dy));
            if moved {
                move_marquee(app, at, cx);
                cx.notify();
            }
            app.ui_content.auto_scroll = moved;
            moved
        });
        if !go_on.unwrap_or(false) {
            break;
        }
    })
    .detach();
}

/// Folders receive files into themselves; files and the background, into the
/// current folder.
fn drop_files(app: &mut Shell, payload: &DragPayload, window: &mut Window, cx: &mut Context<Shell>) {
    app.ui_content.drop_on = None;
    app.ui_content.press = None;
    cx.notify();
    let over = entry_at(app, window.mouse_position()).and_then(|i| app.tab().entries.get(i as usize));
    let dest = match over {
        // Released on one of the dragged items (a small jitter): nothing,
        // like Explorer.
        Some(e) if payload.paths.iter().any(|x| util::paths_equal(x, &e.path)) => None,
        Some(e) if e.is_dir => Some(e.path.clone()),
        _ => app.tab().loc.target_dir().map(Path::to_path_buf),
    };
    if let Some(dest) = dest {
        let m = window.modifiers();
        let copy = (m.secondary(cx) || !same_volume(&payload.paths, &dest)) && !m.shift;
        app.run(Cmd::Drop { paths: payload.paths.clone(), dest, copy }, cx);
    }
}
