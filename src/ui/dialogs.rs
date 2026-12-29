//! Dialogs, progress cards of file operations, toasts.

use crate::app::{Dialog, Shell};
use crate::ui::icons::{icon, Icon};
use crate::ui::theme::{self, u, SEMIBOLD};
use crate::ui::widgets::pal;
use gpui_kit::prelude::*;
use gpui_kit::{div, AnyElement, Context, KeyDownEvent, SharedString, Window};

#[derive(Default)]
pub struct DialogsUi {}

pub fn render(app: &mut Shell, window: &mut Window, cx: &mut Context<Shell>) -> Option<AnyElement> {
    let body = match app.dialog.as_ref()? {
        Dialog::Options => crate::ui::options::body(app, window, cx),
        Dialog::EditFavorite(i) => crate::ui::favbar::edit_body(app, *i, window, cx),
        Dialog::Compress => crate::ui::compressdlg::body(app, window, cx),
        _ => return None,
    };
    Some(modal(body))
}

/// The dialog box in the middle of the dimmed window; `body` sets its width.
pub fn modal(body: impl IntoElement) -> AnyElement {
    let p = pal();
    div()
        .id("modal")
        .absolute()
        .inset_0()
        .occlude()
        .flex()
        .items_center()
        .justify_center()
        .bg(p.scrim)
        .child(div().max_h_full().max_w_full().flex().flex_col().p(u(24.0)).rounded(u(28.0)).bg(p.surface_container).shadow(theme::dialog_shadow()).child(body))
        .into_any_element()
}

/// Heading of a dialog.
pub fn title(i: Option<Icon>, text: impl Into<SharedString>) -> AnyElement {
    let p = pal();
    div()
        .flex_none()
        .flex()
        .items_center()
        .gap(u(8.0))
        .pb(u(12.0))
        .children(i.map(|i| icon(i, 24.0, p.primary)))
        .child(div().text_size(u(20.0)).font_weight(SEMIBOLD).text_color(p.on_surface).child(text.into()))
        .into_any_element()
}

pub fn progress(_app: &mut Shell, _window: &mut Window, _cx: &mut Context<Shell>) -> Option<AnyElement> {
    None
}

pub fn toasts(_app: &mut Shell, _window: &mut Window, _cx: &mut Context<Shell>) -> Option<AnyElement> {
    None
}

/// Keyboard while a dialog is open. Returns whether the key was used.
pub fn on_key(_app: &mut Shell, _ev: &KeyDownEvent, _window: &mut Window, _cx: &mut Context<Shell>) -> bool {
    false
}
