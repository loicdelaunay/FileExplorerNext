//! Renaming in place: a text field over the name of the item.

use super::geo::{Geo, Rect};
use super::header::{self, Col};
use super::items::GridStyle;
use super::place;
use crate::app::{Cmd, Shell};
use crate::model::ViewMode;
use crate::ui::field::Field;
use crate::ui::theme::u;
use crate::util;
use gpui_kit::component::input::{IndentInline, InputEvent, Textarea, TextareaState};
use gpui_kit::component::{Sizable as _, Size};
use gpui_kit::prelude::*;
use gpui_kit::{px, AnyElement, Context, Entity, Focusable as _, KeyDownEvent, SharedString, Subscription, Window};
use std::path::PathBuf;

enum Input {
    Line(Field),
    /// Under an icon, long names take several lines.
    Lines(Entity<TextareaState>),
}

pub struct Editor {
    tab: u64,
    path: PathBuf,
    input: Input,
    _sub: Option<Subscription>,
}

impl Editor {
    fn is_focused(&self, window: &Window, cx: &gpui_kit::App) -> bool {
        match &self.input {
            Input::Line(f) => f.is_focused(window, cx),
            Input::Lines(s) => s.read(cx).focus_handle(cx).is_focused(window),
        }
    }
}

/// Creates the field when a renaming starts, removes it when it is over.
pub fn prepare(app: &mut Shell, window: &mut Window, cx: &mut Context<Shell>) {
    let tab = &mut app.tabs[app.active];
    let lines = matches!(tab.mode, ViewMode::ExtraLargeIcons | ViewMode::LargeIcons | ViewMode::MediumIcons);
    let id = tab.id;
    let Some(r) = &mut tab.rename else {
        if app.ui_content.rename.take().is_some_and(|e| e.is_focused(window, cx)) {
            app.focus.focus(window, cx);
        }
        return;
    };
    let same = |e: &Editor| e.tab == id && e.path == r.path && matches!(e.input, Input::Lines(..)) == lines;
    if app.ui_content.rename.as_ref().is_some_and(same) {
        return;
    }
    // The name is selected without its extension.
    let is_dir = tab.entries.get(r.idx as usize).is_some_and(|e| e.is_dir);
    let end = if is_dir { r.text.len() } else { util::split_ext(&r.text).0.len() };
    let start = if std::mem::take(&mut r.init) { 0 } else { end };
    let (path, text) = (r.path.clone(), r.text.clone());
    let (input, _sub) = if lines {
        let state = cx.new(|cx| TextareaState::new(window, cx).auto_grow(2, 6).soft_wrap(true).submit_on_enter(true).default_value(SharedString::from(text)));
        let sub = cx.subscribe_in(&state, window, |app, state, ev: &InputEvent, window, cx| {
            let text = state.read(cx).value();
            on_input(app, ev, text, window, cx);
        });
        state.update(cx, |s, cx| {
            s.focus(window, cx);
            s.set_selected_range(start..end, cx);
        });
        (Input::Lines(state), Some(sub))
    } else {
        let field = Field::new(&text, "", window, cx, on_input);
        field.focus(window, cx);
        field.select(start..end, cx);
        (Input::Line(field), None)
    };
    app.ui_content.rename = Some(Editor { tab: id, path, input, _sub });
}

fn on_input(app: &mut Shell, ev: &InputEvent, text: SharedString, window: &mut Window, cx: &mut Context<Shell>) {
    match ev {
        InputEvent::Change => {
            if let Some(r) = &mut app.tab_mut().rename {
                r.text = text.replace(['\n', '\r', '\t'], "");
            }
        }
        InputEvent::PressEnter { .. } => app.run(Cmd::CommitRename, cx),
        // Another window in front is not the end of the renaming.
        InputEvent::Blur if window.is_window_active() => app.run(Cmd::CommitRename, cx),
        _ => {}
    }
}

/// Where the field goes in the cell of the item.
fn area(app: &Shell, mode: ViewMode, r: Rect, style: &GridStyle, cols: &[Col]) -> Rect {
    let check = if app.s.checkboxes { 24.0 } else { 0.0 };
    match mode {
        ViewMode::Details => {
            let x = r.x0 + header::start(app) - header::GUTTER;
            let w = cols.first().map_or(0.0, |c: &Col| c.width(&app.s.columns)) as f64;
            Rect { x0: x + 26.0, y0: r.y0 + 3.0, x1: x + w - 4.0, y1: r.y1 - 3.0 }
        }
        ViewMode::List => Rect { x0: r.x0 + 28.0 + check, y0: r.y0 + 2.0, x1: r.x1 - 2.0, y1: r.y1 - 2.0 },
        _ if style.vertical => {
            let top = r.y0 + 8.0 + style.icon as f64 + 4.0;
            Rect { x0: r.x0 + 2.0, y0: top, x1: r.x1 - 2.0, y1: (top + 42.0).min(r.y1 + 20.0) }
        }
        _ => Rect { x0: r.x0 + 8.0 + check + style.icon as f64 + 6.0, y0: r.y0 + 4.0, x1: r.x1 - 4.0, y1: (r.y0 + 28.0).min(r.y1 - 1.0) },
    }
}

/// The field, over the item (even out of sight: it has the keyboard).
pub fn element(app: &Shell, geo: &Geo, at: (f64, f64), style: &GridStyle, cols: &[Col], cx: &mut Context<Shell>) -> Option<AnyElement> {
    let tab = app.tab();
    let editor = app.ui_content.rename.as_ref().filter(|e| e.tab == tab.id)?;
    let pos = tab.pos(tab.rename.as_ref()?.idx)?;
    let r = area(app, tab.mode, geo.item(pos).moved(-at.0, -at.1), style, cols);
    let p = app.pal;
    let field = match &editor.input {
        Input::Line(f) => f.input().appearance(false).h_full().px(u(4.0)).py(px(0.0)).text_size(u(13.0)).text_color(p.on_surface).into_any_element(),
        Input::Lines(s) => Textarea::new(s).appearance(false).with_size(Size::XSmall).text_size(u(13.0)).text_color(p.on_surface).into_any_element(),
    };
    // Around the text, which lands exactly on the name.
    let around = place(Rect { x0: r.x0 - 1.5, y0: r.y0 - 1.5, x1: r.x1 + 1.5, y1: r.y1 + 1.5 });
    let field = around
        .when(matches!(editor.input, Input::Lines(..)), |d| d.h_auto().min_h(u(r.h() as f32 + 3.0)).py(u(2.0)))
        .occlude()
        .rounded(u(5.0))
        .border(u(1.5))
        .border_color(p.primary)
        .bg(p.surface_lowest)
        .capture_action(cx.listener(|app, _: &IndentInline, _, cx| {
            cx.stop_propagation();
            app.run(Cmd::CommitRename, cx);
        }))
        .on_key_down(cx.listener(|app, ev: &KeyDownEvent, _, cx| {
            if ev.keystroke.key == "escape" {
                app.tab_mut().rename = None;
                cx.stop_propagation();
                cx.notify();
            }
        }))
        .child(field);
    Some(field.into_any_element())
}
