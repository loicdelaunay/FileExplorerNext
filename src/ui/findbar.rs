//! Ctrl+F: find in the current folder. A small floating bar at the top-right
//! of the view that filters the displayed items as you type (wildcards,
//! `ext:` and `kind:` work too). Enter / Shift+Enter step through matches.

use crate::app::Shell;
use crate::i18n::t;
use crate::tab::Tab;
use crate::ui::field::Field;
use crate::ui::icons::{self, icon};
use crate::ui::theme::{self, u};
use crate::ui::widgets;
use gpui_kit::component::input::InputEvent;
use gpui_kit::prelude::*;
use gpui_kit::{div, px, AnyElement, Context, KeyDownEvent, Window};

#[derive(Default)]
pub struct FindUi {
    /// Field of the tab with this id.
    field: Option<(u64, Field)>,
}

pub fn render(app: &mut Shell, window: &mut Window, cx: &mut Context<Shell>) -> Option<AnyElement> {
    let p = app.pal;
    let tab = &mut app.tabs[app.active];
    let id = tab.id;
    let Some(text) = tab.find.clone() else {
        app.ui_find.field = None;
        return None;
    };
    if app.ui_find.field.as_ref().is_none_or(|(of, _)| *of != id) {
        let field = Field::new(&text, t("Find in this folder"), window, cx, on_field);
        app.ui_find.field = Some((id, field));
    }
    let (_, field) = app.ui_find.field.as_ref()?;
    if std::mem::take(&mut tab.find_focus) {
        // Typing in the view may have added characters.
        if field.text(cx) != text {
            field.set(&text, window, cx);
        }
        field.focus(window, cx);
        let from = if std::mem::take(&mut tab.find_caret_end) { text.len() } else { 0 };
        field.select(from..text.len(), cx);
    }
    // Match counter.
    let position = match tab.focus_pos() {
        Some(f) if !tab.view.is_empty() => format!("{} / {}", f + 1, tab.view.len()),
        _ => {
            let total = tab.entries.iter().filter(|e| tab.show_hidden || !e.is_hidden()).count();
            format!("{} / {}", tab.view.len(), total)
        }
    };
    let button = |id, i, size, tip: &str| widgets::icon_button_sized(id, i, 28.0, size, tip, true, false);
    let bar = div()
        .id("find-bar")
        .occlude()
        .absolute()
        .top(u(8.0))
        .right(u(14.0))
        .w(u(430.0))
        .max_w(gpui_kit::relative(0.96))
        .px(u(8.0))
        .py(u(6.0))
        .flex()
        .items_center()
        .gap(u(2.0))
        .rounded(u(14.0))
        .bg(p.surface_high)
        .border(px(1.0))
        .border_color(p.outline_variant.opacity(0.6))
        .shadow(theme::popup_shadow())
        .on_key_down(cx.listener(|app, ev: &KeyDownEvent, window, cx| {
            if ev.keystroke.key == "escape" {
                close(app, window, cx);
                cx.stop_propagation();
            }
        }))
        .child(div().flex_none().w(u(26.0)).flex().justify_center().child(icon(icons::ICON_FILTER_LIST, 18.0, p.primary)))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .h(u(30.0))
                .px(u(8.0))
                .flex()
                .items_center()
                .rounded(u(8.0))
                .bg(p.surface_lowest)
                .child(field.input().appearance(false).text_size(u(13.5)).px_0().text_color(p.on_surface)),
        )
        .child(div().flex_none().w(u(62.0)).text_center().text_size(u(11.5)).text_color(p.on_surface_variant).child(position))
        .child(button("find-previous", icons::ICON_KEYBOARD_ARROW_UP, 18.0, t("Previous match (Shift+Enter)")).on_click(cx.listener(|app, _, _, cx| step(app.tab_mut(), true, cx))))
        .child(button("find-next", icons::ICON_KEYBOARD_ARROW_DOWN, 18.0, t("Next match (Enter)")).on_click(cx.listener(|app, _, _, cx| step(app.tab_mut(), false, cx))))
        .child(button("find-close", icons::ICON_CLOSE, 16.0, t("Close (Esc)")).on_click(cx.listener(|app, _, window, cx| close(app, window, cx))));
    Some(bar.into_any_element())
}

fn on_field(app: &mut Shell, ev: &InputEvent, text: gpui_kit::SharedString, _: &mut Window, cx: &mut Context<Shell>) {
    let tab = app.tab_mut();
    match ev {
        InputEvent::Change if tab.find.as_deref().is_some_and(|f| f != text.as_ref()) => {
            tab.find = Some(text.to_string());
            tab.view_dirty = true;
            tab.clear_selection();
            tab.reset_scroll = true;
            crate::events::request_repaint();
        }
        InputEvent::PressEnter { shift, .. } => step(tab, *shift, cx),
        _ => {}
    }
}

fn step(tab: &mut Tab, back: bool, cx: &mut Context<Shell>) {
    let n = tab.view.len();
    if n == 0 {
        return;
    }
    let to = match (tab.focus_pos(), back) {
        (None, false) => 0,
        (None, true) => n - 1,
        (Some(c), false) => (c + 1) % n,
        (Some(c), true) => (c + n - 1) % n,
    };
    tab.move_focus_to(to, false, false);
    cx.notify();
}

fn close(app: &mut Shell, window: &mut Window, cx: &mut Context<Shell>) {
    let tab = app.tab_mut();
    tab.find = None;
    tab.view_dirty = true;
    tab.scroll_to_focus = true;
    app.focus.focus(window, cx);
    crate::events::request_repaint();
    cx.notify();
}
