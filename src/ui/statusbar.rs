//! Status bar.

use crate::app::Shell;
use gpui_kit::prelude::*;
use gpui_kit::{div, AnyElement, Context, Window};

pub fn render(_app: &mut Shell, _window: &mut Window, _cx: &mut Context<Shell>) -> AnyElement {
    div().into_any_element()
}
