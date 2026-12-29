//! Navigation pane.

use crate::app::Shell;
use gpui_kit::prelude::*;
use gpui_kit::{div, AnyElement, Context, Window};

#[derive(Default)]
pub struct NavUi {}

pub fn render(_app: &mut Shell, _window: &mut Window, _cx: &mut Context<Shell>) -> AnyElement {
    div().into_any_element()
}
