//! User interface (GPUI) with a Material 3 look and the Windows 11 Explorer
//! layout.
//!
//! [`Shell`] is the root view: each module below builds its part of the
//! window from the state (`render(app, window, cx)`), and what the user does
//! runs a [`Cmd`](crate::app::Cmd).

pub mod compressdlg;
pub mod content;
pub mod dialogs;
pub mod favbar;
pub mod field;
pub mod findbar;
mod icon_data;
pub mod icons;
pub mod menu;
pub mod menus;
pub mod navpane;
pub mod options;
pub mod pages;
pub mod palette;
pub mod searchpanel;
pub mod sidepane;
pub mod statusbar;
pub mod theme;
pub mod titlebar;
pub mod toolbar;
pub mod widgets;

use crate::app::{DragPayload, Shell};
use gpui_kit::prelude::*;
use gpui_kit::{deferred, div, px, AnyElement, Context, Empty, MouseButton, SharedString, Window};
use theme::u;

#[derive(Default)]
pub struct RootUi {
    /// Geometry to remember in the settings.
    geometry: Option<([f32; 2], bool)>,
    subscriptions: Vec<gpui_kit::Subscription>,
}

/// Border being dragged between two panes.
struct PaneResize(Pane);

#[derive(Clone, Copy, PartialEq)]
enum Pane {
    Nav,
    Side,
}

/// Called once per window.
pub fn attach(app: &mut Shell, window: &mut Window, cx: &mut Context<Shell>) {
    // Text fields and scroll positions belong to a window.
    app.ui_title = Default::default();
    app.ui_toolbar = Default::default();
    app.ui_nav = Default::default();
    app.ui_content = Default::default();
    app.ui_find = Default::default();
    app.ui_search = Default::default();
    app.ui_pages = Default::default();
    app.ui_side = Default::default();
    app.ui_dialogs = Default::default();
    app.ui_options = Default::default();
    app.ui_root = Default::default();
    app.ui_root.subscriptions = vec![
        cx.observe_window_bounds(window, remember_geometry),
        cx.observe_window_appearance(window, |app, _, cx| {
            app.apply_theme(cx);
            cx.notify();
        }),
        // Something may have changed elsewhere (clipboard, drives).
        cx.observe_window_activation(window, |_, _, _| crate::events::request_repaint()),
    ];
    app.focus.focus(window, cx);
}

fn remember_geometry(app: &mut Shell, window: &mut Window, _: &mut Context<Shell>) {
    let size = window.viewport_size();
    let geo = ([f32::from(size.width), f32::from(size.height)], window.is_maximized());
    let old = app.ui_root.geometry.replace(geo);
    if old.is_some_and(|o| o != geo) {
        if !geo.1 {
            app.s.window_size = Some(geo.0);
        }
        app.s.maximized = geo.1;
        app.mark_settings_dirty();
    }
}

impl Render for Shell {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let app = self;
        app.apply_theme(cx);
        app.next_dialog();
        crate::thumbs::begin_frame();
        widgets::allow_tips(app.menu.is_none());
        // Keyboard shortcuts need something focused.
        match window.focused(cx) {
            None => app.focus.focus(window, cx),
            // Its element is new, or gone (closed editor...): in that case
            // nothing would get the keys any more.
            Some(f) if !f.is_rendered(window) => {
                let files = app.focus.clone();
                window.on_next_frame(move |window, cx| {
                    if f.is_focused(window) && !f.is_rendered(window) {
                        files.focus(window, cx);
                    }
                });
            }
            Some(_) => {}
        }
        let p = app.pal;
        let title = titlebar::render(app, window, cx);
        let address = toolbar::address_row(app, window, cx);
        let commands = toolbar::command_bar(app, window, cx);
        let status = app.s.show_status_bar.then(|| statusbar::render(app, window, cx));
        let nav = app.s.nav_pane.then(|| navpane::render(app, window, cx));
        let side_on = app.s.preview_pane || app.s.details_pane;
        let side = side_on.then(|| sidepane::render(app, window, cx));
        let search = searchpanel::render(app, window, cx);
        let view = content::render(app, window, cx);
        let find = findbar::render(app, window, cx);
        let progress = dialogs::progress(app, window, cx);
        let dialog = dialogs::render(app, window, cx);
        let palette = palette::render(app, window, cx);
        let toasts = dialogs::toasts(app, window, cx);
        let menu = menu::render(app, window, cx);

        if !app.first_frame_done {
            app.first_frame_done = true;
            if std::env::var_os("FEN_STARTUP_TIMING").is_some() {
                eprintln!("first frame after {:?}", app.started.elapsed());
            }
        }

        let card = div()
            .relative()
            .size_full()
            .rounded(u(16.0))
            .bg(p.card)
            .overflow_hidden()
            .flex()
            .flex_col()
            .py(u(6.0))
            .px(u(2.0))
            .children(search)
            .child(div().flex_1().min_h_0().w_full().child(view))
            .children(find);

        div()
            .id("root")
            .key_context("Shell")
            .track_focus(&app.focus)
            .on_key_down(cx.listener(|app, ev, window, cx| app.on_key(ev, window, cx)))
            // Buttons on the side of the mouse.
            .on_mouse_down(MouseButton::Navigate(gpui_kit::NavigationDirection::Back), cx.listener(|app, _, _, cx| app.run(crate::app::Cmd::Back, cx)))
            .on_mouse_down(MouseButton::Navigate(gpui_kit::NavigationDirection::Forward), cx.listener(|app, _, _, cx| app.run(crate::app::Cmd::Forward, cx)))
            .on_drag_move(cx.listener(|app, ev: &gpui_kit::DragMoveEvent<PaneResize>, _, cx| {
                let x = f32::from(ev.event.position.x) / theme::scale();
                let w = f32::from(ev.bounds.size.width) / theme::scale();
                match ev.drag(cx).0 {
                    Pane::Nav => app.s.nav_width = x.clamp(150.0, 520.0),
                    Pane::Side => app.s.pane_width = (w - x).clamp(200.0, 900.0),
                }
                app.mark_settings_dirty();
                cx.notify();
            }))
            // Files dragged out of the window (Windows; GPUI does it on the
            // other systems).
            .on_drag_move(cx.listener(|_, ev: &gpui_kit::DragMoveEvent<DragPayload>, window, cx| {
                if crate::platform::has_native_drag() && !ev.bounds.contains(&ev.event.position) {
                    let paths = ev.drag(cx).paths.clone();
                    cx.stop_active_drag(window);
                    // Outside of this update: it runs until the drop.
                    cx.spawn(async move |_, _| {
                        crate::platform::start_native_drag(&paths);
                        crate::events::request_repaint();
                    })
                    .detach();
                }
            }))
            .relative()
            .size_full()
            .overflow_hidden()
            .flex()
            .flex_col()
            .bg(p.bg)
            .text_color(p.on_surface)
            .text_size(u(13.5))
            .line_height(gpui_kit::relative(1.3))
            .child(title)
            .child(address)
            .child(commands)
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .flex()
                    .when_some(nav, |d, nav| {
                        d.child(div().relative().flex_none().w(u(app.s.nav_width)).h_full().pt(u(6.0)).child(nav).child(resizer(Pane::Nav)))
                    })
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .h_full()
                            .pt(u(8.0))
                            .pl(u(if app.s.nav_pane { 4.0 } else { 10.0 }))
                            .pr(u(if side_on { 6.0 } else { 10.0 }))
                            .child(card),
                    )
                    .when_some(side, |d, side| {
                        d.child(div().relative().flex_none().w(u(app.s.pane_width)).h_full().pt(u(8.0)).pr(u(8.0)).child(resizer(Pane::Side)).child(side))
                    }),
            )
            .when(app.s.show_status_bar, |d| d.children(status))
            .when(!app.s.show_status_bar, |d| d.child(div().flex_none().h(u(8.0))))
            .children(progress.map(|e| deferred(e).with_priority(10)))
            .children(dialog.map(|e| deferred(e).with_priority(20)))
            .children(palette.map(|e| deferred(e).with_priority(30)))
            .children(menu)
            .children(toasts.map(|e| deferred(e).with_priority(50)))
            .children(titlebar::resize_handles(window))
    }
}

fn resizer(pane: Pane) -> AnyElement {
    div()
        .id(("resizer", pane as usize))
        .absolute()
        .top_0()
        .bottom_0()
        .w(px(8.0))
        .when(pane == Pane::Nav, |d| d.right(px(-4.0)))
        .when(pane == Pane::Side, |d| d.left(px(-4.0)))
        .cursor_ew_resize()
        .occlude()
        .on_drag(PaneResize(pane), |_, _, _, cx| cx.new(|_| Empty))
        .into_any_element()
}

/// What follows the pointer while files are dragged.
pub struct DragGhost {
    label: SharedString,
    count: usize,
    offset: gpui_kit::Point<gpui_kit::Pixels>,
}

impl DragGhost {
    /// `offset`: where the element was grabbed (given by `on_drag`).
    pub fn new(payload: &DragPayload, offset: gpui_kit::Point<gpui_kit::Pixels>) -> DragGhost {
        let label = match payload.paths.as_slice() {
            [one] => crate::util::file_name_of(one),
            many => format!("{} {}", many.len(), crate::i18n::t("items")),
        };
        DragGhost { label: label.into(), count: payload.paths.len(), offset }
    }
}

impl Render for DragGhost {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = widgets::pal();
        let many = self.count > 1;
        // Ctrl copies (Option on a Mac).
        let copy = if cfg!(target_os = "macos") { window.modifiers().alt } else { window.modifiers().secondary(cx) };
        let verb = if copy { crate::i18n::t("Copy") } else { "\u{2192}" };
        // GPUI keeps the element where it was grabbed: bring it next to the
        // pointer.
        div().pl(self.offset.x + px(14.0)).pt(self.offset.y + px(14.0)).child(
            div()
                .relative()
                .flex()
                .items_center()
                .gap(u(6.0))
                .pl(u(10.0))
                .pr(u(12.0))
                .h(u(34.0))
                .rounded(u(12.0))
                .bg(p.primary_container)
                .shadow(theme::popup_shadow())
                .text_size(u(12.5))
                .text_color(p.on_primary_container)
                .whitespace_nowrap()
                .child(icons::icon(if many { icons::ICON_FILE_COPY } else { icons::ICON_DRAFT }, 16.0, p.on_primary_container))
                .child(format!("{verb}  {}", self.label))
                .when(many, |d| {
                    d.child(
                        div()
                            .absolute()
                            .top(u(-8.0))
                            .right(u(-8.0))
                            .min_w(u(20.0))
                            .h(u(20.0))
                            .px(u(5.0))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded_full()
                            .bg(p.primary)
                            .text_size(u(11.0))
                            .font_weight(theme::SEMIBOLD)
                            .text_color(p.on_primary)
                            .child(self.count.to_string()),
                    )
                }),
        )
    }
}

/// `.on_drag(...)` for files, which can also be dropped on other
/// applications.
pub trait FileDragExt: StatefulInteractiveElement + Sized {
    fn drag_files(self, payload: DragPayload) -> Self {
        self.on_drag(payload, |payload, offset, _, cx| {
            let ghost = DragGhost::new(payload, offset);
            cx.new(|_| ghost)
        })
        .external_drag_payload(|payload: &DragPayload, _, _| {
            if crate::platform::has_native_drag() {
                return None; // see `native_drag_out`
            }
            let files = payload.paths.iter().map(|p| (p.clone(), p.is_dir()));
            Some(gpui_kit::ExternalDragPayload::Files(gpui_kit::FileDragPaths::new(files)))
        })
    }
}

impl<T: StatefulInteractiveElement + Sized> FileDragExt for T {}
