//! Text field: the component library's input, wired to [`Shell`].
//!
//! Keep it in the `…Ui` state of the module, create it when it appears and
//! drop it when it goes away:
//!
//! ```ignore
//! let field = app.ui_find.field.get_or_insert_with(|| Field::new("", t("Filter"), window, cx, |app, ev, text, window, cx| ...));
//! field.input().appearance(false)
//! ```

use crate::app::Shell;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::prelude::*;
use gpui_kit::{Context, Entity, Focusable as _, SharedString, Subscription, Window};

pub struct Field {
    pub state: Entity<InputState>,
    _sub: Subscription,
}

impl Field {
    /// `on_event` gets the text after each change, on Enter, and when the
    /// field gains or loses the focus. (Escape and the arrows reach the
    /// field's parent `on_key_down`, then `Shell::on_key`.)
    pub fn new(
        value: &str,
        placeholder: &str,
        window: &mut Window,
        cx: &mut Context<Shell>,
        on_event: impl Fn(&mut Shell, &InputEvent, SharedString, &mut Window, &mut Context<Shell>) + 'static,
    ) -> Field {
        let state = cx.new(|cx| {
            InputState::new(window, cx).default_value(SharedString::from(value.to_string())).placeholder(SharedString::from(placeholder.to_string()))
        });
        let _sub = cx.subscribe_in(&state, window, move |app, state, ev: &InputEvent, window, cx| {
            let text = state.read(cx).value();
            on_event(app, ev, text, window, cx);
            cx.notify();
        });
        Field { state, _sub }
    }

    /// The element. Usually `.appearance(false)` inside a styled container.
    pub fn input(&self) -> Input {
        Input::new(&self.state)
    }

    pub fn text(&self, cx: &gpui_kit::App) -> String {
        self.state.read(cx).value().to_string()
    }

    /// Replaces the text (no `Change` event).
    pub fn set(&self, value: &str, window: &mut Window, cx: &mut Context<Shell>) {
        let value = SharedString::from(value.to_string());
        self.state.update(cx, |s, cx| s.set_value(value, window, cx));
    }

    pub fn focus(&self, window: &mut Window, cx: &mut Context<Shell>) {
        self.state.update(cx, |s, cx| s.focus(window, cx));
    }

    pub fn is_focused(&self, window: &Window, cx: &gpui_kit::App) -> bool {
        self.state.read(cx).focus_handle(cx).is_focused(window)
    }

    pub fn select_all(&self, window: &mut Window, cx: &mut Context<Shell>) {
        self.state.update(cx, |s, cx| s.select_all(window, cx));
    }

    /// Selects `range` (bytes): the name without its extension.
    pub fn select(&self, range: std::ops::Range<usize>, cx: &mut Context<Shell>) {
        self.state.update(cx, |s, cx| s.set_selected_range(range, cx));
    }
}
