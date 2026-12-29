//! Right pane: preview (picture, document pages, text and its editor) or
//! details (properties).

use crate::app::{Dialog, Shell};
use crate::i18n::t;
use crate::model::{FileEntry, Location};
use crate::preview::DocRes;
use crate::ui::icons::{self, icon, Icon};
use crate::ui::theme::{self, u, SEMIBOLD};
use crate::ui::widgets::{self, TipExt as _};
use crate::util;
use gpui_kit::component::input::{self as field, InputEvent, TabSize, Textarea, TextareaState};
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::Sizable as _;
use gpui_kit::prelude::*;
use gpui_kit::{
    canvas, div, img, point, px, relative, size, AnyElement, App, Bounds, ClickEvent, ClipboardItem, Context, CursorStyle, Div, DragMoveEvent, Empty, Entity, Focusable as _,
    KeyDownEvent, MouseButton, MouseDownEvent, Pixels, PinchEvent, Point, RenderImage, ScrollDelta, ScrollHandle, ScrollEvent, SharedString, Size, Subscription, Window,
};
use std::cell::Cell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Maximum document zoom, relative to "fit".
const MAX_ZOOM: f32 = 8.0;
/// Room under a picture (its name) and under a document (zoom, pages, name).
const CAPTION: f32 = 50.0;
const DOC_BARS: f32 = 118.0;
/// Picture of the details pane.
const PICTURE: f32 = 150.0;

#[derive(Default)]
pub struct SideUi {
    /// Where the pane's content was drawn last.
    area: Rc<Cell<Option<Bounds<Pixels>>>>,
    /// Zoomed page: scroll position, and where a drag started.
    page_scroll: ScrollHandle,
    pan: Option<(Point<Pixels>, Point<Pixels>)>,
    details_scroll: ScrollHandle,
    /// Text shown for the preview request with this id.
    text: Option<(u64, Entity<TextareaState>)>,
    editor: Option<EditorField>,
    focus_editor: bool,
    /// The editor had the focus when a dialog opened.
    refocus: bool,
}

struct EditorField {
    path: PathBuf,
    state: Entity<TextareaState>,
    /// Address and size of `Doc::text` when the field was last in step.
    synced: (usize, usize),
    _sub: Subscription,
}

fn mark(text: &str) -> (usize, usize) {
    (text.as_ptr() as usize, text.len())
}

/// The page is being moved with the mouse.
struct Pan;

pub fn render(app: &mut Shell, window: &mut Window, cx: &mut Context<Shell>) -> AnyElement {
    let p = app.pal;
    let area = app.ui_side.area.clone();
    set_resolution(app, area.get().map(|b| b.size), window);
    // Whatever changed the selection.
    app.update_preview();
    if !app.s.preview_pane || app.editor.is_none() {
        app.ui_side.editor = None;
    }
    let body = if app.s.preview_pane { preview(app, window, cx) } else { details(app, window, cx) };
    let me = cx.entity();
    div()
        .size_full()
        .p(u(16.0))
        .rounded(u(16.0))
        .bg(p.card)
        .child(
            div()
                .relative()
                .size_full()
                .overflow_hidden()
                .child(
                    canvas(
                        move |b, _, cx| {
                            if area.replace(Some(b)).map(|old| old.size) != Some(b.size) {
                                // Pictures are fitted to this size.
                                cx.defer(move |cx| me.update(cx, |_, cx| cx.notify()));
                            }
                        },
                        |_, _, _, _| {},
                    )
                    .absolute()
                    .inset_0(),
                )
                .child(body),
        )
        .into_any_element()
}

/// Resolution for the next preview: an A4 page, or a photo, fitted in the pane.
fn set_resolution(app: &mut Shell, area: Option<Size<Pixels>>, window: &Window) {
    let (factor, max_pixels) = app.s.pdf_render_params();
    let ppp = window.scale_factor();
    let (fit_long, view) = match area {
        _ if !app.s.preview_pane => {
            let side = f32::from(u(PICTURE));
            (side, size(side, side))
        }
        Some(area) => {
            let (w, h) = (f32::from(area.width), f32::from(area.height));
            ((h - f32::from(u(DOC_BARS))).min(w * 1.414).max(100.0), size(w, h - f32::from(u(CAPTION))))
        }
        None => return,
    };
    let side = |v: f32| (v * ppp).max(64.0) as u32;
    app.preview_res = DocRes { max_px: (fit_long * ppp * factor) as u32, max_pixels, view: (side(view.width), side(view.height)) };
}

fn message(i: Icon, text: &str) -> AnyElement {
    let p = widgets::pal();
    div()
        .size_full()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .pb(u(24.0))
        .px(u(10.0))
        .gap(u(14.0))
        .child(icon(icons::outlined(i), 44.0, p.on_surface_variant.opacity(0.6)))
        .child(div().w_full().text_center().text_size(u(13.0)).text_color(p.on_surface_variant).line_clamp(4).child(text.to_string()))
        .into_any_element()
}

fn preview(app: &mut Shell, window: &mut Window, cx: &mut Context<Shell>) -> AnyElement {
    let sel = app.tab().single_selected().filter(|e| !e.is_dir).cloned();
    let Some(e) = sel else {
        return message(icons::ICON_PREVIEW, t("Select a file to preview."));
    };
    if !app.s.preview_handlers {
        return message(icons::ICON_PREVIEW, t("Preview handlers are turned off in Options."));
    }
    if app.editor.as_ref().is_some_and(|d| d.path == e.path) {
        app.ui_side.text = None;
        return editor(app, window, cx);
    }
    if app.preview.text.is_none() {
        app.ui_side.text = None;
    }
    if let Some(tex) = app.preview.tex.clone() {
        return picture(app, &e, tex, window, cx);
    }
    if app.preview.text.is_some() {
        return text_preview(app, &e, window, cx);
    }
    if app.preview.loading {
        return div().size_full().flex().items_center().justify_center().child(widgets::spinner("preview-loading", 28.0)).into_any_element();
    }
    let p = app.pal;
    div()
        .size_full()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .px(u(10.0))
        .gap(u(16.0))
        .child(icons::entry_icon(&e, 96.0, &p, 1.0))
        .child(
            div()
                .w_full()
                .text_center()
                .text_size(u(13.0))
                .text_color(p.on_surface_variant)
                .child(div().line_clamp(3).child(e.name.to_string()))
                .child(div().pt(u(17.0)).child(t("No preview available."))),
        )
        .into_any_element()
}

// ---------------------------------------------------------------------------
// Pictures and documents

/// Picture size in pixels, as numbers.
fn pixels(tex: &RenderImage) -> (f32, f32) {
    let s = tex.size(0);
    ((s.width.0 as f32).max(1.0), (s.height.0 as f32).max(1.0))
}

/// Geometry of the page on screen.
#[derive(Clone, Copy)]
struct Page {
    /// Where it can be seen.
    view: Bounds<Pixels>,
    /// Size at zoom 1.
    fit: Size<Pixels>,
    zoom: f32,
}

impl Page {
    fn draw(&self) -> Size<Pixels> {
        self.fit.map(|v| v * self.zoom)
    }

    /// Position on screen for a scroll `offset`: centered when smaller than
    /// the view.
    fn origin(&self, offset: Point<Pixels>) -> Point<Pixels> {
        let draw = self.draw();
        let free = |view: Pixels, draw: Pixels| ((view - draw) / 2.0).max(px(0.0));
        self.view.origin + offset + point(free(self.view.size.width, draw.width), free(self.view.size.height, draw.height))
    }

    /// Scroll offset for the zoom `new`, keeping the point of the page under
    /// `anchor` in place.
    fn offset_for(&self, new: f32, anchor: Point<Pixels>, offset: Point<Pixels>) -> Point<Pixels> {
        let (draw, at) = (self.draw(), anchor - self.origin(offset));
        let axis = |at: Pixels, draw: Pixels, fit: Pixels, view: Pixels, anchor: Pixels| {
            let part = (at / draw.max(px(1.0))).clamp(0.0, 1.0);
            let new_draw = fit * new;
            (anchor - new_draw * part).clamp((view - new_draw).min(px(0.0)), px(0.0))
        };
        let a = anchor - self.view.origin;
        point(axis(at.x, draw.width, self.fit.width, self.view.size.width, a.x), axis(at.y, draw.height, self.fit.height, self.view.size.height, a.y))
    }
}

/// Changes the document zoom, keeping the point under `anchor` (or the
/// center of the pane) in place.
fn set_zoom(app: &mut Shell, page: Page, zoom: f32, anchor: Option<Point<Pixels>>, cx: &mut Context<Shell>) {
    let new = zoom.clamp(1.0, MAX_ZOOM);
    let page = Page { zoom: app.preview.zoom.max(1.0), ..page };
    if (new - page.zoom).abs() < 1e-3 {
        return;
    }
    let scroll = &app.ui_side.page_scroll;
    scroll.set_offset(page.offset_for(new, anchor.unwrap_or(page.view.center()), scroll.offset()));
    app.preview.zoom = new;
    cx.notify();
}

fn picture(app: &mut Shell, e: &FileEntry, tex: Arc<RenderImage>, window: &mut Window, cx: &mut Context<Shell>) -> AnyElement {
    let p = app.pal;
    // Not measured yet: drawn at once afterwards.
    let Some(area) = app.ui_side.area.get() else { return Empty.into_any_element() };
    let paging = app.preview.page;
    let doc = paging.is_some();
    let bottom = if doc { DOC_BARS } else { CAPTION };
    let view = Bounds::new(area.origin, size(area.size.width, (area.size.height - u(bottom)).max(px(1.0))));
    let (tw, th) = pixels(&tex);
    let mut fit = (f32::from(view.size.width) / tw).min(f32::from(view.size.height) / th);
    if !doc {
        // Small pictures are not enlarged more than twice.
        let real = app.preview.dims.map_or(1.0, |(w, h)| w.max(h) as f32 / tw.max(th)).max(1.0);
        fit = fit.min(2.0 * real * theme::scale());
    }
    let page = Page { view, fit: size(px(tw * fit), px(th * fit)), zoom: if doc { app.preview.zoom.max(1.0) } else { 1.0 } };
    let (zoom, draw) = (page.zoom, page.draw());
    sharpen(app, paging.map(|x| x.0), (tw, th), draw, window, cx);

    let zoomed = zoom > 1.0;
    let radius = u(if doc { 2.0 } else { 8.0 });
    let picture = div()
        .relative()
        .flex_none()
        .w(draw.width)
        .h(draw.height)
        .child(img(tex).w(draw.width).h(draw.height).rounded(radius))
        .when(doc, |d| d.child(div().absolute().inset(px(-1.0)).rounded(radius).border(px(1.0)).border_color(p.outline_variant)))
        .when(app.preview.loading && !app.preview.rerender, |d| d.child(div().absolute().inset_0().bg(p.card.opacity(0.35))));
    let content = div()
        .id("preview-page")
        .flex_none()
        .w(draw.width.max(view.size.width))
        .h(draw.height.max(view.size.height))
        .flex()
        .items_center()
        .justify_center()
        .child(picture)
        .when(doc, |d| {
            d.on_scroll(cx.listener(move |app, ev: &ScrollEvent, _, cx| {
                if ev.modifiers.secondary(cx) || ev.modifiers.control {
                    // 20 % for each notch of the wheel (3 lines).
                    let steps = match ev.delta {
                        ScrollDelta::Lines(l) => l.y / 3.0,
                        ScrollDelta::Pixels(l) => f32::from(l.y) / 40.0,
                    };
                    let zoom = app.preview.zoom.max(1.0) * (steps * 0.2).exp();
                    set_zoom(app, page, zoom, Some(ev.position), cx);
                    cx.stop_propagation();
                }
            }))
            .on_pinch(cx.listener(move |app, ev: &PinchEvent, _, cx| {
                let zoom = app.preview.zoom.max(1.0) * (1.0 + ev.delta);
                set_zoom(app, page, zoom, Some(ev.position), cx);
            }))
            // Double-click: fit <-> 200 % at the pointer.
            .on_click(cx.listener(move |app, ev: &ClickEvent, _, cx| {
                if ev.click_count() == 2 {
                    let to = if app.preview.zoom > 1.0 { 1.0 } else { 2.0 };
                    set_zoom(app, page, to, Some(ev.position()), cx);
                }
            }))
        })
        .when(zoomed, |d| {
            // Dragging moves the page.
            d.cursor_grab()
                .on_mouse_down(MouseButton::Left, cx.listener(|app, ev: &MouseDownEvent, _, _| app.ui_side.pan = Some((ev.position, app.ui_side.page_scroll.offset()))))
                .on_drag(Pan, |_, _, _, cx| cx.new(|_| Empty))
                .on_drag_move(cx.listener(move |app, ev: &DragMoveEvent<Pan>, window, cx| {
                    if let Some((from, offset)) = app.ui_side.pan {
                        cx.set_active_drag_cursor_style(CursorStyle::ClosedHand, window);
                        let to = offset + (ev.event.position - from);
                        let least = |view: Pixels, draw: Pixels| (view - draw).min(px(0.0));
                        let (view, draw) = (page.view.size, page.draw());
                        app.ui_side
                            .page_scroll
                            .set_offset(point(to.x.clamp(least(view.width, draw.width), px(0.0)), to.y.clamp(least(view.height, draw.height), px(0.0))));
                        cx.notify();
                    }
                }))
        });
    let scroll = &app.ui_side.page_scroll;
    let mut view_box = div()
        .absolute()
        .top_0()
        .left_0()
        .w_full()
        .h(view.size.height)
        .child(div().id("preview-zoom").size_full().when(zoomed, |d| d.overflow_scroll().track_scroll(scroll)).child(content));
    if zoomed {
        view_box = view_box.vertical_scrollbar(scroll).horizontal_scrollbar(scroll);
    }
    if app.preview.rerender {
        // Sharper page on its way, the page stays visible.
        view_box = view_box.child(div().absolute().top(u(9.0)).right(u(9.0)).child(widgets::spinner("preview-sharper", 18.0)));
    }

    let dims = app.preview.dims.filter(|_| !doc);
    let caption = div()
        .absolute()
        .left_0()
        .right_0()
        .bottom_0()
        .h(u(40.0))
        .text_center()
        .text_size(u(12.0))
        .text_color(p.on_surface_variant)
        .map(|d| match dims {
            Some((w, h)) => d.child(widgets::elided(e.name.to_string())).child(format!("{w} × {h}")),
            None => d.child(div().line_clamp(2).child(e.name.to_string())),
        });
    div()
        .relative()
        .size_full()
        .child(view_box)
        .when_some(paging, |d, (cur, total)| d.child(zoom_bar(page, cx)).child(page_bar(cur, total, cx)))
        .child(caption)
        .into_any_element()
}

/// A line of controls under the page; `bottom`: distance of its center.
fn control_bar(bottom: f32) -> Div {
    div().absolute().left_0().right_0().bottom(u(bottom - 15.0)).h(u(30.0)).flex().items_center().justify_center().gap(u(2.0)).text_size(u(12.5)).text_color(widgets::pal().on_surface)
}

fn zoom_bar(page: Page, cx: &mut Context<Shell>) -> AnyElement {
    let zoom = page.zoom;
    let button = |id: &'static str, i, tip: &str, enabled: bool, to: f32, cx: &mut Context<Shell>| {
        widgets::icon_button_sized(id, i, 28.0, 20.0, tip, enabled, false)
            .when(enabled, |d| d.on_click(cx.listener(move |app, _, _, cx| set_zoom(app, page, to, None, cx))))
    };
    let label = if zoom <= 1.0 { t("Fit").to_string() } else { format!("{:.0} %", zoom * 100.0) };
    control_bar(96.0)
        .child(button("zoom-out", icons::ICON_ZOOM_OUT, t("Zoom out"), zoom > 1.0, zoom / 1.25, cx))
        .child(widgets::elided(label).flex_none().w(u(70.0)).text_center())
        .child(button("zoom-in", icons::ICON_ZOOM_IN, &t("Zoom in (Ctrl + mouse wheel)").replace("Ctrl", zoom_key()), zoom < MAX_ZOOM, zoom * 1.25, cx))
        .child(button("zoom-fit", icons::ICON_FIT_SCREEN, t("Fit to pane"), zoom > 1.0, 1.0, cx))
        .into_any_element()
}

fn zoom_key() -> &'static str {
    if cfg!(target_os = "macos") {
        "⌘"
    } else {
        "Ctrl"
    }
}

fn page_bar(cur: usize, total: usize, cx: &mut Context<Shell>) -> AnyElement {
    let button = |id: &'static str, i, tip: &str, enabled: bool, to: usize, cx: &mut Context<Shell>| {
        widgets::icon_button_sized(id, i, 28.0, 20.0, tip, enabled, false).when(enabled, |d| {
            d.on_click(cx.listener(move |app, _, _, cx| {
                // Top of the new page.
                let scroll = &app.ui_side.page_scroll;
                scroll.set_offset(point(scroll.offset().x, px(0.0)));
                app.preview_page(to);
                cx.notify();
            }))
        })
    };
    control_bar(62.0)
        .child(button("page-previous", icons::ICON_CHEVRON_LEFT, t("Previous page"), cur > 0, cur.saturating_sub(1), cx))
        .child(widgets::elided(format!("{} {} / {}", t("Page"), cur + 1, total)).flex_1().max_w(u(140.0)).text_center())
        .child(button("page-next", icons::ICON_CHEVRON_RIGHT, t("Next page"), cur + 1 < total, cur + 1, cx))
        .into_any_element()
}

/// Loads the picture again when the zoom (or the pane size) needs another
/// resolution: sharp text at every zoom, within the quality option's limits.
/// `page`: of a document; `tex`: size of the picture shown.
fn sharpen(app: &mut Shell, page: Option<usize>, tex: (f32, f32), draw: Size<Pixels>, window: &Window, cx: &mut Context<Shell>) {
    let (factor, max_pixels) = app.s.pdf_render_params();
    let need = f32::from(draw.width.max(draw.height)) * window.scale_factor();
    let (ratio, res) = match page {
        Some(_) => {
            let want = (need * factor).clamp(256.0, 8192.0) as u32;
            let have = app.preview.res.map_or(0, |r| r.max_px);
            (want as f32 / have.max(1) as f32, DocRes { max_px: want, max_pixels, ..app.preview_res })
        }
        None => {
            let have = tex.0.max(tex.1);
            // Never more than the original.
            let real = app.preview.dims.map_or(have, |(w, h)| w.max(h) as f32).min(crate::preview::PREVIEW_MAX as f32);
            let same = app.preview.res.is_some_and(|r| r.view == app.preview_res.view);
            (if same { 1.0 } else { need.min(real.max(have)) / have }, app.preview_res)
        }
    };
    if (0.8..=1.25).contains(&ratio) || app.preview.loading {
        app.preview.res_changed = None;
        return;
    }
    let since = *app.preview.res_changed.get_or_insert_with(Instant::now);
    if since.elapsed() >= Duration::from_millis(200) {
        app.preview.res_changed = None;
        app.preview_render(page.unwrap_or(0), res, true);
    } else {
        app.wake_after(Duration::from_millis(210), cx);
    }
}

// ---------------------------------------------------------------------------
// Text

const TABS: TabSize = TabSize { tab_size: 4, hard_tabs: true };

/// Multi-line text field filling the rest of the pane.
fn text_area(state: &Entity<TextareaState>, font: f32) -> Textarea {
    Textarea::new(state)
        .xsmall()
        .appearance(false)
        .h(relative(1.0))
        .size_full()
        .p_0()
        .font_family(SharedString::from(theme::mono_family()))
        .text_size(u(font))
        .line_height(relative(1.2))
        .text_color(widgets::pal().on_surface)
}

fn text_preview(app: &mut Shell, e: &FileEntry, window: &mut Window, cx: &mut Context<Shell>) -> AnyElement {
    let p = app.pal;
    let req = app.preview.req;
    if app.ui_side.text.as_ref().is_none_or(|(of, _)| *of != req) {
        let text = SharedString::from(app.preview.text.clone().unwrap_or_default());
        let state = cx.new(|cx| TextareaState::new(window, cx).soft_wrap(false).tab_size(TABS).default_value(text));
        app.ui_side.text = Some((req, state));
    }
    let Some((_, state)) = app.ui_side.text.as_ref() else { return Empty.into_any_element() };
    let editable = e.size <= crate::textedit::EDIT_MAX;
    let path = e.path.clone();
    let edit = widgets::pill_button("preview-edit", Some(icons::ICON_EDIT), t("Edit"), false, editable, widgets::Variant::Tonal)
        .tip(t("Edit this file here (Ctrl+S to save)").replace("Ctrl+S", &widgets::shortcut("Ctrl+S")))
        .when(editable, |d| d.on_click(cx.listener(move |app, _, _, cx| open_editor(app, &path, cx))));
    div()
        .size_full()
        .flex()
        .flex_col()
        .child(
            div()
                .flex_none()
                .h(u(36.0))
                .flex()
                .items_center()
                .gap(u(8.0))
                .child(widgets::elided(e.name.to_string()).flex_1().text_size(u(13.5)).font_weight(SEMIBOLD).text_color(p.on_surface))
                .child(edit),
        )
        .child(
            div()
                .id("preview-text")
                .flex_1()
                .min_h_0()
                .pt(u(10.0))
                // (The field has a margin of its own.)
                .mx(px(-4.0))
                // Text is selected for Ctrl+C; otherwise the keyboard stays
                // with the files.
                .on_mouse_up(MouseButton::Left, cx.listener(|app, _, window, cx| leave_text_unless_selected(app, window, cx)))
                .on_mouse_up_out(MouseButton::Left, cx.listener(|app, _, window, cx| leave_text_unless_selected(app, window, cx)))
                .on_key_down(cx.listener(|app, ev: &KeyDownEvent, window, cx| {
                    if ev.keystroke.key == "escape" {
                        app.focus.focus(window, cx);
                        cx.stop_propagation();
                    }
                }))
                .map(|d| to_files::<field::MoveUp>(d, "up", cx))
                .map(|d| to_files::<field::MoveDown>(d, "down", cx))
                .map(|d| to_files::<field::MoveLeft>(d, "left", cx))
                .map(|d| to_files::<field::MoveRight>(d, "right", cx))
                .map(|d| to_files::<field::MoveHome>(d, "home", cx))
                .map(|d| to_files::<field::MoveEnd>(d, "end", cx))
                .child(text_area(state, 12.0).readonly(true)),
        )
        .into_any_element()
}

fn leave_text_unless_selected(app: &mut Shell, window: &mut Window, cx: &mut Context<Shell>) {
    let Some((_, state)) = app.ui_side.text.as_ref() else { return };
    let state = state.read(cx);
    if state.focus_handle(cx).is_focused(window) && state.selected_range().is_empty() {
        app.focus.focus(window, cx);
        cx.notify();
    }
}

/// A key that moves in the list of files, even when some text is selected.
fn to_files<A: gpui_kit::Action>(d: gpui_kit::Stateful<Div>, key: &'static str, cx: &mut Context<Shell>) -> gpui_kit::Stateful<Div> {
    d.capture_action(cx.listener(move |app, _: &A, window, cx| {
        cx.stop_propagation();
        app.focus.focus(window, cx);
        if let Ok(keystroke) = gpui_kit::Keystroke::parse(key) {
            app.on_key(&KeyDownEvent { keystroke, is_held: false, prefer_character_input: false }, window, cx);
        }
    }))
}

fn open_editor(app: &mut Shell, path: &Path, cx: &mut Context<Shell>) {
    match crate::textedit::load(path) {
        Ok(doc) => {
            app.editor = Some(doc);
            app.ui_side.focus_editor = true;
        }
        Err(msg) => {
            app.toast(msg);
            crate::events::request_repaint();
        }
    }
    cx.notify();
}

fn close_editor(app: &mut Shell, window: &mut Window, cx: &mut Context<Shell>) {
    if let Some(doc) = app.editor.take() {
        if doc.dirty() {
            app.dialog = Some(Dialog::UnsavedEdit { doc: Box::new(doc), quit: false });
        }
    }
    app.focus.focus(window, cx);
    cx.notify();
}

/// Keys of the editor. Returns whether the key was used.
pub fn on_key(app: &mut Shell, ev: &KeyDownEvent, window: &mut Window, cx: &mut Context<Shell>) -> bool {
    let (Some(doc), Some(f)) = (app.editor.as_ref(), app.ui_side.editor.as_ref()) else { return false };
    let m = ev.keystroke.modifiers;
    let dirty = doc.dirty();
    match ev.keystroke.key.as_str() {
        "s" if m.secondary(cx) && m.number_of_modifiers() == 1 => {
            if dirty {
                save_editor(app, false);
                crate::events::request_repaint();
            }
            true
        }
        "escape" if !m.modified() && !dirty && f.state.read(cx).focus_handle(cx).is_focused(window) => {
            close_editor(app, window, cx);
            true
        }
        _ => false,
    }
}

/// Saves the edited text; asks before overwriting a file changed on disk.
pub fn save_editor(app: &mut Shell, force: bool) {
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
        Err(crate::textedit::SaveError::Changed) => app.dialog = Some(Dialog::EditConflict),
        Err(crate::textedit::SaveError::Io(m)) => {
            app.dialog = Some(Dialog::Error { title: t("Save").to_string(), message: m });
        }
    }
}

/// Creates the text field, or follows a text changed elsewhere.
fn sync_editor(app: &mut Shell, window: &mut Window, cx: &mut Context<Shell>) {
    let Some(doc) = app.editor.as_ref() else { return };
    let now = mark(&doc.text);
    match app.ui_side.editor.as_mut().filter(|f| f.path == doc.path) {
        Some(f) => {
            if f.synced != now {
                f.synced = now;
                if *f.state.read(cx).text() != doc.text.as_str() {
                    let text = SharedString::from(doc.text.clone());
                    f.state.update(cx, |s, cx| s.set_value(text, window, cx));
                }
            }
        }
        None => {
            let text = SharedString::from(doc.text.clone());
            let state = cx.new(|cx| TextareaState::new(window, cx).indent_with_tab(false).tab_size(TABS).default_value(text));
            let _sub = cx.subscribe_in(&state, window, |app, state, ev: &InputEvent, _, cx| {
                if matches!(ev, InputEvent::Change) {
                    if let (Some(doc), Some(f)) = (app.editor.as_mut(), app.ui_side.editor.as_mut()) {
                        doc.text = state.read(cx).text().to_string();
                        f.synced = mark(&doc.text);
                    }
                    cx.notify();
                }
            });
            app.ui_side.editor = Some(EditorField { path: doc.path.clone(), state, synced: now, _sub });
        }
    }
}

/// Pasted text gets the line endings of the editor.
fn paste(state: &Entity<TextareaState>, item: &ClipboardItem, window: &mut Window, cx: &mut App) -> bool {
    let Some(text) = item.text().filter(|t| t.contains('\r')) else { return false };
    let text = text.replace("\r\n", "\n").replace('\r', "\n");
    state.update(cx, |s, cx| s.replace(text, window, cx));
    true
}

/// Text editor in the preview pane (Ctrl+S saves, Esc leaves when saved).
fn editor(app: &mut Shell, window: &mut Window, cx: &mut Context<Shell>) -> AnyElement {
    let p = app.pal;
    sync_editor(app, window, cx);
    let (Some(doc), Some(f)) = (app.editor.as_ref(), app.ui_side.editor.as_ref()) else { return Empty.into_any_element() };
    let state = f.state.clone();
    // A dialog takes the keyboard, then gives it back.
    let focused = state.read(cx).focus_handle(cx).is_focused(window);
    let asking = app.dialog.is_some() || app.conflict.is_some();
    if asking && focused {
        app.ui_side.refocus = true;
        app.focus.focus(window, cx);
    }
    let back = !asking && std::mem::take(&mut app.ui_side.refocus) && app.focus.is_focused(window);
    if (std::mem::take(&mut app.ui_side.focus_editor) || back) && !focused {
        state.update(cx, |s, cx| s.focus(window, cx));
    }

    let dirty = doc.dirty();
    let name = if dirty { format!("• {}", doc.name()) } else { doc.name() };
    let info = format!("{} · {}", doc.encoding.label(), if doc.crlf { "CRLF (Windows)" } else { "LF" });
    let save = widgets::pill_button("editor-save", Some(icons::ICON_SAVE), t("Save"), false, dirty, if dirty { widgets::Variant::Filled } else { widgets::Variant::Tonal })
        .tip(widgets::shortcut("Ctrl+S"))
        .when(dirty, |d| {
            d.on_click(cx.listener(|app, _, _, cx| {
                save_editor(app, false);
                app.ui_side.focus_editor = true;
                crate::events::request_repaint();
                cx.notify();
            }))
        });
    let close = widgets::icon_button_sized("editor-close", icons::ICON_CLOSE, 30.0, 18.0, t("Close the editor"), true, false)
        .on_click(cx.listener(|app, _, window, cx| close_editor(app, window, cx)));
    let on_paste = state.clone();
    div()
        .size_full()
        .flex()
        .flex_col()
        .child(
            div()
                .flex_none()
                .h(u(36.0))
                .flex()
                .items_center()
                .gap(u(4.0))
                .child(widgets::elided(name).flex_1().text_size(u(13.5)).font_weight(SEMIBOLD).text_color(if dirty { p.primary } else { p.on_surface }))
                .child(save)
                .child(close),
        )
        .child(div().flex_none().pt(u(4.0)).pb(u(10.0)).text_size(u(11.0)).text_color(p.on_surface_variant).child(info))
        .child(
            div()
                .id("preview-editor")
                .flex_1()
                .min_h_0()
                .w_full()
                .p(u(7.0))
                .rounded(u(10.0))
                .border(px(1.0))
                .border_color(if focused { p.primary } else { p.outline_variant })
                .bg(p.surface_highest)
                .child(text_area(&state, 12.5).on_paste(move |item, window, cx| paste(&on_paste, item, window, cx))),
        )
        .into_any_element()
}

// ---------------------------------------------------------------------------
// Details

fn prop(label: &str, value: &str) -> Option<AnyElement> {
    let p = widgets::pal();
    (!value.is_empty()).then(|| {
        div()
            .flex_none()
            .pt(u(3.0))
            .child(div().text_size(u(11.5)).text_color(p.on_surface_variant).child(label.to_string()))
            .child(div().pt(u(3.0)).text_size(u(13.0)).text_color(p.on_surface).line_clamp(6).child(value.to_string()))
            .into_any_element()
    })
}

/// Size of a picture fitted in the square at the top.
fn fitted(tex: &RenderImage) -> Size<Pixels> {
    let (w, h) = pixels(tex);
    let scale = PICTURE / w.max(h);
    size(u(w * scale), u(h * scale))
}

fn details(app: &mut Shell, window: &mut Window, cx: &mut Context<Shell>) -> AnyElement {
    if let Some(tex) = app.preview.tex.clone() {
        sharpen(app, app.preview.page.map(|x| x.0), pixels(&tex), fitted(&tex), window, cx);
    }
    let count = app.tab().sel_count;
    let entry = app.tab().single_selected().cloned();
    let rows = match (&entry, count) {
        (Some(e), _) => details_of_one(app, e),
        (None, n) if n > 1 => details_of_many(app, n),
        _ => details_of_folder(app),
    };
    let scroll = &app.ui_side.details_scroll;
    div()
        .relative()
        .size_full()
        .child(div().id("details-pane").size_full().overflow_y_scroll().track_scroll(scroll).flex().flex_col().gap(u(6.0)).children(rows))
        .vertical_scrollbar(scroll)
        .into_any_element()
}

fn heading(text: String) -> AnyElement {
    div().flex_none().w_full().text_size(u(15.0)).font_weight(SEMIBOLD).text_color(widgets::pal().on_surface).child(text).into_any_element()
}

fn picture_box(height: f32, content: AnyElement) -> AnyElement {
    div().flex_none().w_full().h(u(height)).flex().items_center().justify_center().child(content).into_any_element()
}

fn details_of_one(app: &Shell, e: &FileEntry) -> Vec<AnyElement> {
    let p = app.pal;
    let tex = app.preview.tex.clone().or_else(|| crate::thumbs::get(e, app.s.system_icons).filter(|_| app.s.thumbnails));
    let pic = match tex {
        Some(tex) => {
            let s = fitted(&tex);
            img(tex).w(s.width).h(s.height).rounded(u(8.0)).into_any_element()
        }
        None => icons::entry_icon(e, 90.0, &p, 1.0),
    };
    let mut rows = vec![
        picture_box(170.0, pic),
        div().flex_none().h(u(2.0)).into_any_element(),
        heading(e.name.to_string()),
        div().flex_none().text_size(u(12.5)).text_color(p.on_surface_variant).child(e.type_name()).into_any_element(),
        div().flex_none().pt(u(10.0)).child(widgets::hsep()).into_any_element(),
        div().flex_none().text_size(u(13.5)).font_weight(SEMIBOLD).text_color(p.on_surface).child(t("Details")).into_any_element(),
    ];
    if !e.is_dir {
        rows.extend(prop(t("Size"), &util::format_size_exact(e.size)));
    }
    // (Of a document: only the size of its picture.)
    if let Some((w, h)) = app.preview.dims.filter(|_| app.preview.page.is_none()) {
        rows.extend(prop(t("Dimensions"), &format!("{w} × {h}")));
    }
    let deleted = e.extra.as_ref().is_some_and(|x| x.deleted > 0);
    if let Some(x) = &e.extra {
        if deleted {
            rows.extend(prop(t("Original location"), &x.location));
            rows.extend(prop(t("Date deleted"), &util::format_date_long(x.deleted)));
        } else {
            rows.extend(prop(t("Location"), &x.location));
        }
    } else if let Some(parent) = e.path.parent() {
        rows.extend(prop(t("Location"), &parent.to_string_lossy()));
    }
    if !deleted {
        rows.extend(prop(t("Modified"), &util::format_date_long(e.modified)));
        rows.extend(prop(t("Created"), &util::format_date_long(e.created)));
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
    rows.extend(prop(t("Attributes"), &attrs.join(", ")));
    rows
}

fn details_of_many(app: &Shell, n: usize) -> Vec<AnyElement> {
    let p = app.pal;
    let tab = app.tab();
    let sum = tab.sel_summary();
    // Stacked icons, the first one in front.
    let first: Vec<&FileEntry> = sum.first.iter().flatten().filter_map(|&i| tab.entries.get(i as usize)).collect();
    let stack = div().relative().flex_none().size(u(80.0)).children(first.iter().enumerate().rev().map(|(k, e)| {
        let off = k as f32 * 14.0 - 14.0;
        div().absolute().left(u(off)).top(u(-off)).child(icons::entry_icon(e, 80.0, &p, 1.0 - k as f32 * 0.2))
    }));
    let mut rows = vec![picture_box(140.0, stack.into_any_element()), heading(format!("{} {}", n, t("items selected"))), div().flex_none().h(u(2.0)).into_any_element()];
    rows.extend(prop(t("Size"), &util::format_size_exact(sum.size)));
    rows
}

fn details_of_folder(app: &Shell) -> Vec<AnyElement> {
    let p = app.pal;
    let loc = &app.tab().loc;
    let (i, color) = crate::ui::titlebar::location_icon(loc);
    let n = app.tab().view.len();
    let mut rows = vec![
        picture_box(140.0, icon(i, 80.0, color.unwrap_or(p.on_surface_variant)).into_any_element()),
        heading(loc.title()),
        div()
            .flex_none()
            .text_color(p.on_surface_variant)
            .child(format!("{} {}", util::format_count(n as u64), if n == 1 { t("item") } else { t("items") }))
            .into_any_element(),
    ];
    if let Location::Folder(path) = loc {
        rows.extend(prop(t("Location"), &path.to_string_lossy()));
    }
    rows.push(
        div()
            .flex_none()
            .pt(u(12.0))
            .text_size(u(12.0))
            .text_color(p.on_surface_variant)
            .child(t("Select a single file to get more information and share your cloud content."))
            .into_any_element(),
    );
    rows
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zoom_keeps_the_point_under_the_pointer() {
        let view = Bounds::new(point(px(100.0), px(50.0)), size(px(300.0), px(600.0)));
        let page = Page { view, fit: size(px(300.0), px(400.0)), zoom: 1.0 };
        // Fitted: centered in the view.
        assert_eq!(page.origin(Point::default()), point(px(100.0), px(150.0)));
        let anchor = point(px(250.0), px(350.0));
        let offset = page.offset_for(4.0, anchor, Point::default());
        let zoomed = Page { zoom: 4.0, ..page };
        // The middle of the page stays under the pointer.
        let middle = zoomed.origin(offset) + point(px(600.0), px(800.0));
        assert!((middle.x - anchor.x).abs() < px(0.01) && (middle.y - anchor.y).abs() < px(0.01), "{middle:?}");
        // Back to "fit": no offset left.
        assert_eq!(zoomed.offset_for(1.0, anchor, offset), Point::default());
    }
}
