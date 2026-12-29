//! Custom title bar with Explorer-style tabs and window controls.

use crate::app::{Cmd, DragPayload, Shell};
use crate::i18n::t;
use crate::model::Location;
use crate::ui::icons::{self, icon, Icon};
use crate::ui::menu::{self, Entry};
use crate::ui::theme::{self, blend, rgb, u};
use crate::ui::widgets::{self, TipExt as _};
use gpui_kit::prelude::*;
use gpui_kit::{canvas, div, px, AnyElement, Bounds, Context, Empty, Hsla, MouseButton, MouseDownEvent, PathBuilder, Pixels, ResizeEdge, ScrollHandle, Window, WindowControlArea};

pub const HEIGHT: f32 = 42.0;
/// Room for the three buttons of macOS.
const TRAFFIC_LIGHTS: f32 = 76.0;
/// Button of the other systems.
const CONTROL_WIDTH: f32 = 46.0;
/// Room for the "+" after the tabs.
const PLUS_WIDTH: f32 = 48.0;

#[derive(Default)]
pub struct TitleUi {
    /// Button pressed on the empty part: the window moves with the pointer.
    moving: bool,
    scroll: ScrollHandle,
    /// Tab last scrolled to: (id, number of tabs).
    shown: (u64, usize),
}

/// A tab being moved.
struct TabDrag(u64);

pub fn location_icon(loc: &Location) -> (Icon, Option<Hsla>) {
    let p = widgets::pal();
    match loc {
        Location::Home => (icons::ICON_HOME, Some(p.primary)),
        Location::Gallery => (icons::ICON_PHOTO_LIBRARY, Some(p.tertiary)),
        Location::ThisPc => (icons::ICON_COMPUTER, Some(p.primary)),
        Location::RecycleBin => (icons::ICON_DELETE, Some(p.on_surface_variant)),
        Location::Search { .. } => (icons::ICON_SEARCH, Some(p.on_surface_variant)),
        Location::Archive { .. } => (icons::ICON_FOLDER_ZIP, Some(p.folder_dark)),
        Location::Folder(path) => {
            if let Some(k) = crate::fs::known::kind_of(path) {
                (icons::known_icon(k), Some(icons::known_color(k, &p)))
            } else if path.parent().is_none() {
                (icons::ICON_HARD_DRIVE, Some(p.on_surface_variant))
            } else {
                (icons::ICON_FOLDER, Some(p.folder))
            }
        }
    }
}

pub fn strip_color(p: &theme::Palette) -> Hsla {
    if p.dark {
        p.surface_lowest
    } else {
        p.surface_highest
    }
}

pub fn render(app: &mut Shell, window: &mut Window, cx: &mut Context<Shell>) -> AnyElement {
    let p = app.pal;
    let maximized = window.is_maximized();
    let mac = cfg!(target_os = "macos");
    let left = if mac && !window.is_fullscreen() { TRAFFIC_LIGHTS } else { 8.0 };
    let right = if mac { 0.0 } else { 3.0 * CONTROL_WIDTH };
    let room = f32::from(window.viewport_size().width) / theme::scale() - left - right - PLUS_WIDTH;
    let width = ((room - 44.0) / app.tabs.len() as f32).clamp(64.0, 240.0);
    // Maximized, the screen's top-left corner belongs to the first tab.
    let corner = if maximized && !mac { left } else { 0.0 };
    // Too many of them: they scroll, to the active one first.
    let shown = (app.tab().id, app.tabs.len());
    if std::mem::replace(&mut app.ui_title.shown, shown) != shown {
        app.ui_title.scroll.scroll_to_item(app.active);
    }
    let mut tabs = div().id("tabs").h_full().min_w_0().flex().when(width <= 64.0, |d| d.overflow_x_scroll().track_scroll(&app.ui_title.scroll));
    for i in 0..app.tabs.len() {
        tabs = tabs.child(tab(app, i, maximized, width, if i == 0 { corner } else { 0.0 }, cx));
    }
    div()
        .id("titlebar")
        .flex_none()
        .w_full()
        .h(u(HEIGHT))
        .flex()
        .bg(strip_color(&p))
        // Drag to move, double click to maximize. Windows does it by itself.
        .when(!mac, |d| d.window_control_area(WindowControlArea::Drag))
        .on_mouse_down(MouseButton::Left, cx.listener(|app, _, _, _| app.ui_title.moving = true))
        .on_mouse_up(MouseButton::Left, cx.listener(|app, _, _, _| app.ui_title.moving = false))
        .on_mouse_move(cx.listener(|app, ev: &gpui_kit::MouseMoveEvent, window, _| {
            if std::mem::take(&mut app.ui_title.moving) && ev.pressed_button == Some(MouseButton::Left) {
                window.start_window_move();
            }
        }))
        .on_click(cx.listener(|_, ev: &gpui_kit::ClickEvent, window, _| {
            if ev.click_count() == 2 {
                if cfg!(target_os = "macos") {
                    window.titlebar_double_click();
                } else {
                    window.zoom_window();
                }
            }
        }))
        .child(div().flex_1().min_w_0().h_full().flex().pl(u(left - corner)).child(tabs).child(
            div().flex_none().w(u(PLUS_WIDTH)).h_full().pt(u(6.0)).pl(u(2.0)).flex().items_center().child(
                widgets::icon_button_sized("new-tab", icons::ICON_ADD, 32.0, 20.0, &format!("{} ({})", t("New tab"), widgets::shortcut("Ctrl+T")), true, false)
                    .occlude()
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(cx.listener(|app, _, _, cx| {
                        cx.stop_propagation();
                        app.run(Cmd::NewTab(None), cx)
                    })),
            ),
        ))
        .when(!mac, |d| d.child(window_controls(maximized, cx)))
        .into_any_element()
}

/// `corner`: room before the tab where it can be clicked too.
fn tab(app: &Shell, i: usize, maximized: bool, width: f32, corner: f32, cx: &mut Context<Shell>) -> AnyElement {
    let p = app.pal;
    let active = i == app.active;
    let tab = &app.tabs[i];
    let id = tab.id;
    let (ic, color) = location_icon(&tab.loc);
    let title = match tab.loc.path() {
        // Folder option "Display the full path in the title bar".
        Some(path) if app.s.full_path_in_title => path.to_string_lossy().into_owned(),
        _ => tab.title(),
    };
    let separator = !active && i + 1 != app.active && i + 1 < app.tabs.len();
    let group = gpui_kit::SharedString::from(format!("tab-{id}"));
    // The cell is clickable up to the top edge of the window (Fitts's law:
    // with the window maximized, throwing the mouse to the top of the screen
    // lands on the tab). A thin strip stays for resizing when not maximized.
    div()
        .id(("tab", id))
        .group(group.clone())
        .occlude()
        .relative()
        .h_full()
        .flex_none()
        .w(u(width + 2.0 + corner))
        .pl(u(corner))
        .pr(u(2.0))
        .when(!maximized, |d| d.mt(u(5.0)).pt(u(1.0)))
        .when(maximized, |d| d.pt(u(6.0)))
        .tip(title.clone())
        .child(
            div()
                .relative()
                .size_full()
                .flex()
                .items_center()
                .pl(u(12.0))
                .pr(u(6.0))
                .when(active, |d| d.bg(p.bg).rounded_t(u(10.0)).child(inverted_corners(p.bg)))
                .when(!active, |d| {
                    let hover = blend(strip_color(&p), p.on_surface, 0.07);
                    d.child(div().absolute().left(u(2.0)).right(u(2.0)).top(u(3.0)).bottom(u(3.0)).rounded(u(8.0)).group_hover(group.clone(), move |s| s.bg(hover)))
                })
                .when(separator, |d| d.child(div().absolute().right(px(-1.0)).top(u(10.0)).bottom(u(10.0)).w(px(1.0)).bg(p.outline_variant)))
                .child(icon(ic, 17.0, color.unwrap_or(p.on_surface_variant)))
                .child(widgets::elided(title).flex_1().pl(u(6.0)).text_size(u(12.5)).text_color(p.on_surface))
                .child(
                    widgets::icon_button_sized("close", icons::ICON_CLOSE, 24.0, 16.0, "", true, false)
                        .when(!active && width <= 120.0, |d| d.invisible().group_hover(group, |s| s.visible()))
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .on_click(cx.listener(move |app, _, _, cx| {
                            cx.stop_propagation();
                            close(app, id, cx)
                        })),
                ),
        )
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |app, _, _, cx| {
                cx.stop_propagation();
                if let Some(i) = app.tabs.iter().position(|t| t.id == id) {
                    app.run(Cmd::SelectTab(i), cx);
                }
            }),
        )
        .on_mouse_down(MouseButton::Middle, cx.listener(move |app, _, _, cx| close(app, id, cx)))
        .on_mouse_down(MouseButton::Right, cx.listener(move |app, ev: &MouseDownEvent, _, cx| {
            menu::open(app, ev.position, 220.0, move |app, _| tab_menu(app, id));
            cx.stop_propagation();
            cx.notify();
        }))
        // Drag to reorder tabs.
        .on_drag(TabDrag(id), |_, _, _, cx| cx.new(|_| Empty))
        .on_drag_move(cx.listener(move |app, ev: &gpui_kit::DragMoveEvent<TabDrag>, _, cx| {
            let from = ev.drag(cx).0;
            if from != id && ev.bounds.contains(&ev.event.position) {
                let at = |id| app.tabs.iter().position(|t| t.id == id);
                if let (Some(a), Some(b)) = (at(from), at(id)) {
                    app.run(Cmd::MoveTab(a, b), cx);
                }
            }
        }))
        // Dragging files over a tab switches to it.
        .on_drag_move(cx.listener(move |app, ev: &gpui_kit::DragMoveEvent<DragPayload>, _, cx| {
            if app.tabs[app.active].id != id && ev.bounds.contains(&ev.event.position) {
                if let Some(i) = app.tabs.iter().position(|t| t.id == id) {
                    app.run(Cmd::SelectTab(i), cx);
                }
            }
        }))
        .into_any_element()
}

fn close(app: &mut Shell, id: u64, cx: &mut Context<Shell>) {
    if let Some(i) = app.tabs.iter().position(|t| t.id == id) {
        app.run(Cmd::CloseTab(i), cx);
    }
}

fn tab_menu(app: &mut Shell, id: u64) -> Vec<Entry> {
    let Some(i) = app.tabs.iter().position(|t| t.id == id) else { return Vec::new() };
    vec![
        Entry::cmd(Some(icons::ICON_ADD), t("New tab"), Some("Ctrl+T"), true, Cmd::NewTab(None)),
        Entry::cmd(Some(icons::ICON_TAB), t("Duplicate tab"), None, true, Cmd::DuplicateTab(i)),
        Entry::Sep,
        Entry::cmd(Some(icons::ICON_CLOSE), t("Close tab"), Some("Ctrl+W"), true, Cmd::CloseTab(i)),
        Entry::cmd(None, t("Close other tabs"), None, app.tabs.len() > 1, Cmd::CloseOtherTabs(i)),
    ]
}

/// Quarter circles at the foot of the active tab, which flows into the
/// tool bar.
fn inverted_corners(color: Hsla) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |b: Bounds<Pixels>, _, window, _| {
            let s = u(8.0);
            for dir in [-1.0f32, 1.0] {
                let x = if dir < 0.0 { b.left() } else { b.right() };
                let y = b.bottom();
                let mut path = PathBuilder::fill();
                path.move_to(gpui_kit::point(x, y - s));
                path.curve_to(gpui_kit::point(x + s * dir, y), gpui_kit::point(x, y));
                path.line_to(gpui_kit::point(x, y));
                path.close();
                if let Ok(path) = path.build() {
                    window.paint_path(path, color);
                }
            }
        },
    )
    .absolute()
    .inset_0()
}

fn window_controls(maximized: bool, cx: &mut Context<Shell>) -> AnyElement {
    let p = widgets::pal();
    let items: [(Icon, &str, WindowControlArea); 3] = [
        (icons::ICON_REMOVE, t("Minimize"), WindowControlArea::Min),
        (if maximized { icons::ICON_FILTER_NONE } else { icons::ICON_CROP_SQUARE }, t("Maximize"), WindowControlArea::Max),
        (icons::ICON_CLOSE, t("Close"), WindowControlArea::Close),
    ];
    let mut row = div().flex_none().h_full().flex();
    for (k, (ic, tip, area)) in items.into_iter().enumerate() {
        let close = area == WindowControlArea::Close;
        let hover = if close { rgb(0xC4, 0x2B, 0x1C) } else { p.on_surface.opacity(0.08) };
        let size = if area == WindowControlArea::Max { 15.0 } else { 18.0 };
        let group = gpui_kit::SharedString::from(tip);
        row = row.child(
            div()
                .id(("winctl", k))
                .occlude()
                .window_control_area(area)
                .group(group.clone())
                .w(u(CONTROL_WIDTH))
                .h_full()
                .flex()
                .items_center()
                .justify_center()
                .hover(move |s| s.bg(hover))
                .tip(tip)
                .child(icon(icons::outlined(ic), size, p.on_surface).when(close, |d| d.group_hover(group.clone(), |s| s.invisible())))
                // White on the red background.
                .when(close, |d| d.child(icon(icons::outlined(ic), size, gpui_kit::white()).absolute().invisible().group_hover(group, |s| s.visible())))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                // On Windows the system does it (snap layouts included).
                .when(!cfg!(windows), |d| {
                    d.on_click(cx.listener(move |app, _, window, cx| {
                        cx.stop_propagation();
                        match k {
                            0 => window.minimize_window(),
                            1 => window.zoom_window(),
                            _ => app.close_window(cx),
                        }
                    }))
                }),
        );
    }
    row.into_any_element()
}

/// Invisible resize borders of the undecorated window (Linux; the other
/// systems have theirs).
pub fn resize_handles(window: &Window) -> Option<AnyElement> {
    if !cfg!(target_os = "linux") || window.is_maximized() || window.is_fullscreen() {
        return None;
    }
    let (m, corner) = (px(5.0), px(14.0));
    let handle = |k: usize, edge: ResizeEdge| {
        let d = div().id(("resize", k)).absolute().occlude().on_mouse_down(MouseButton::Left, move |_, window, cx| {
            cx.stop_propagation();
            window.start_window_resize(edge);
        });
        match edge {
            ResizeEdge::Top => d.top_0().left(corner).right(corner).h(m).cursor_ns_resize(),
            ResizeEdge::Bottom => d.bottom_0().left(corner).right(corner).h(m).cursor_ns_resize(),
            ResizeEdge::Left => d.left_0().top(corner).bottom(corner).w(m).cursor_ew_resize(),
            ResizeEdge::Right => d.right_0().top(corner).bottom(corner).w(m).cursor_ew_resize(),
            ResizeEdge::TopLeft => d.top_0().left_0().size(px(7.0)).cursor_nwse_resize(),
            ResizeEdge::TopRight => d.top_0().right_0().size(px(7.0)).cursor_nesw_resize(),
            ResizeEdge::BottomLeft => d.bottom_0().left_0().size(px(7.0)).cursor_nesw_resize(),
            ResizeEdge::BottomRight => d.bottom_0().right_0().size(px(7.0)).cursor_nwse_resize(),
        }
    };
    use ResizeEdge::*;
    let all = [Top, Bottom, Left, Right, TopLeft, TopRight, BottomLeft, BottomRight];
    Some(div().absolute().inset_0().children(all.into_iter().enumerate().map(|(k, e)| handle(k, e))).into_any_element())
}
