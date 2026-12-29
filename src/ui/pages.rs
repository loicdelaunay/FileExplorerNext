//! Home and This PC.

use crate::app::Shell;
use gpui_kit::prelude::*;
use gpui_kit::{div, AnyElement, Context, Window};

#[derive(Default)]
pub struct PagesUi {}

pub fn home(_app: &mut Shell, _window: &mut Window, _cx: &mut Context<Shell>) -> AnyElement {
    div().into_any_element()
}

pub fn this_pc(_app: &mut Shell, _window: &mut Window, _cx: &mut Context<Shell>) -> AnyElement {
    div().into_any_element()
}
