//! Search options and progress, above the results.

use crate::app::Shell;
use gpui_kit::prelude::*;
use gpui_kit::{div, AnyElement, Context, Window};

#[derive(Default)]
pub struct SearchUi {}

pub fn render(_app: &mut Shell, _window: &mut Window, _cx: &mut Context<Shell>) -> Option<AnyElement> {
    None
}

/// "Search file contents too" and "Whole PC" switches, plus the "Search
/// deeper" button (also used by the empty states).
pub fn deep_controls(_app: &mut Shell, _window: &mut Window, _cx: &mut Context<Shell>, _query: &str, _show_deeper: bool) -> AnyElement {
    div().into_any_element()
}
