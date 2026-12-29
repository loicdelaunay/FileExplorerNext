//! Search options and progress, above the results.

use crate::app::Shell;
use gpui_kit::{AnyElement, Context, Window};

#[derive(Default)]
pub struct SearchUi {}

pub fn render(_app: &mut Shell, _window: &mut Window, _cx: &mut Context<Shell>) -> Option<AnyElement> {
    None
}
