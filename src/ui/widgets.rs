//! Material 3 styled building blocks. They return elements: the caller adds
//! the click handler (`.on_click(cx.listener(...))`).
//!
//! Every size is given in points and goes through [`u`] (interface scale).

use crate::app::Shell;
use crate::ui::icons::{self, icon, Icon};
use crate::ui::theme::{self, u, SEMIBOLD};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::prelude::*;
use gpui_kit::{
    canvas, div, px, relative, Animation, AnimationExt as _, AnyElement, Bounds, Context, Div, DragMoveEvent, ElementId, Empty, Hsla, MouseButton, MouseDownEvent, Pixels, SharedString,
    Stateful,
};
use std::rc::Rc;
use std::time::Duration;

pub use crate::ui::theme::pal;

/// "Ctrl+Shift+N" as written on the keyboards of this system (⇧⌘N on a Mac).
pub fn shortcut(s: &str) -> String {
    if !cfg!(target_os = "macos") {
        return s.to_string();
    }
    mac_shortcut(s)
}

fn mac_shortcut(s: &str) -> String {
    // View modes: Cmd+1…8 (Cmd+Shift+3 takes a screenshot).
    let s = match s.strip_prefix("Ctrl+Shift+") {
        Some(d) if d.starts_with(|c: char| c.is_ascii_digit()) => format!("Ctrl+{d}"),
        _ => s.to_string(),
    };
    s.replace("Ctrl+Tab", "⌃⇥")
        .replace("Shift+Del", "⌥⌘⌫")
        .replace("Ctrl+Shift+", "⇧⌘")
        .replace("Alt+Shift+", "⌥⇧")
        .replace("Ctrl+", "⌘")
        .replace("Shift+", "⇧")
        .replace("Alt+", "⌥")
        .replace("Enter", "↩")
        .replace("Backspace", "⌫")
        .replace("Del", "⌘⌫")
}

thread_local! {
    static TIPS: std::cell::Cell<bool> = const { std::cell::Cell::new(true) };
}

/// Whether [`TipExt::tip`] works: not behind an open menu.
pub fn allow_tips(on: bool) {
    TIPS.with(|c| c.set(on));
}

/// Shows `text` under the pointer after a moment.
pub trait TipExt: StatefulInteractiveElement + Sized {
    fn tip(self, text: impl Into<SharedString>) -> Self {
        let text: SharedString = text.into();
        if text.is_empty() || !TIPS.with(|c| c.get()) {
            return self;
        }
        self.tooltip(move |window, cx| {
            // Long explanations go on several lines.
            let text = text.clone();
            Tooltip::element(move |_, _| div().max_w(u(400.0)).child(text.clone())).build(window, cx)
        })
    }
}

impl<T: StatefulInteractiveElement + Sized> TipExt for T {}

/// Text on one line, cut with "…".
pub fn elided(text: impl Into<SharedString>) -> Div {
    div().min_w_0().truncate().child(text.into())
}

/// Round icon button with a state layer.
pub fn icon_button(id: impl Into<ElementId>, i: Icon, tooltip: &str, enabled: bool) -> Stateful<Div> {
    icon_button_sized(id, i, 36.0, 20.0, tooltip, enabled, false)
}

pub fn icon_button_sized(id: impl Into<ElementId>, i: Icon, size: f32, glyph: f32, tooltip: &str, enabled: bool, active: bool) -> Stateful<Div> {
    let p = pal();
    let color = if !enabled {
        p.on_surface.opacity(0.38)
    } else if active {
        p.on_secondary_container
    } else {
        p.on_surface_variant
    };
    div()
        .id(id)
        .flex_none()
        .size(u(size))
        .rounded_full()
        .flex()
        .items_center()
        .justify_center()
        .when(active, |d| d.bg(p.secondary_container))
        .when(enabled, |d| {
            let base = if active { p.secondary_container } else { p.bg };
            let layer = move |t: f32| if active { theme::blend(base, p.on_surface, t) } else { p.on_surface.opacity(t) };
            d.hover(move |s| s.bg(layer(0.08))).active(move |s| s.bg(layer(0.12)))
        })
        .tip(tooltip.to_string())
        .child(icon(i, glyph, color))
}

#[derive(Clone, Copy, PartialEq)]
pub enum Variant {
    Text,
    Tonal,
    Filled,
    Outlined,
}

/// Pill-shaped button with an optional leading icon and trailing chevron.
/// Disabled: no hover effect (and the caller must not act on clicks).
pub fn pill_button(id: impl Into<ElementId>, i: Option<Icon>, label: impl Into<SharedString>, chevron: bool, enabled: bool, variant: Variant) -> Stateful<Div> {
    let p = pal();
    let clear = gpui_kit::transparent_black();
    let (bg, fg) = match variant {
        Variant::Text => (clear, p.on_surface),
        Variant::Tonal => (p.secondary_container, p.on_secondary_container),
        Variant::Filled => (p.primary, p.on_primary),
        Variant::Outlined => (clear, p.primary),
    };
    let solid = matches!(variant, Variant::Tonal | Variant::Filled);
    let fg = if enabled { fg } else { p.on_surface.opacity(0.38) };
    let bg = if enabled || !solid { bg } else { p.on_surface.opacity(0.12) };
    let layer = move |t: f32| if solid { theme::blend(bg, fg, t) } else { fg.opacity(t) };
    let label: SharedString = label.into();
    div()
        .id(id)
        .flex_none()
        .h(u(36.0))
        .px(u(16.0))
        .rounded_full()
        .flex()
        .items_center()
        .gap(u(6.0))
        .bg(bg)
        .text_color(fg)
        .text_size(u(13.0))
        .font_weight(SEMIBOLD)
        .whitespace_nowrap()
        .when(variant == Variant::Outlined, |d| d.border_1().border_color(p.outline))
        .when(enabled, |d| d.hover(move |s| s.bg(layer(0.08))).active(move |s| s.bg(layer(0.12))))
        .when_some(i, |d, i| d.child(icon(i, 20.0, fg)))
        .when(!label.is_empty(), |d| d.child(label))
        .when(chevron, |d| d.pr(u(10.0)).child(icon(icons::ICON_KEYBOARD_ARROW_DOWN, 18.0, fg)))
}

pub fn text_button(id: impl Into<ElementId>, i: Option<Icon>, label: &str, chevron: bool, enabled: bool) -> Stateful<Div> {
    pill_button(id, i, label.to_string(), chevron, enabled, Variant::Text)
}

pub fn filled_button(id: impl Into<ElementId>, label: &str) -> Stateful<Div> {
    pill_button(id, None, label.to_string(), false, true, Variant::Filled)
}

pub fn outlined_button(id: impl Into<ElementId>, label: &str) -> Stateful<Div> {
    pill_button(id, None, label.to_string(), false, true, Variant::Outlined)
}

/// Vertical separator of a tool bar.
pub fn vsep(height: f32) -> Div {
    div().flex_none().w(u(9.0)).h(u(height)).flex().items_center().justify_center().child(div().w(px(1.0)).h(relative(0.56)).bg(pal().outline_variant))
}

/// Horizontal separator.
pub fn hsep() -> Div {
    div().flex_none().h(px(1.0)).w_full().bg(pal().outline_variant)
}

/// Material 3 switch.
pub fn switch(id: impl Into<ElementId>, on: bool) -> Stateful<Div> {
    let p = pal();
    let d = if on { 20.0 } else { 14.0 };
    div()
        .id(id)
        .flex_none()
        .w(u(46.0))
        .h(u(26.0))
        .rounded_full()
        .bg(if on { p.primary } else { p.surface_highest })
        .when(!on, |s| s.border(u(2.0)).border_color(p.outline))
        .flex()
        .items_center()
        .when(on, |s| s.justify_end().pr(u(3.0)))
        .when(!on, |s| s.pl(u(4.0)))
        .cursor_pointer()
        .child(div().size(u(d)).rounded_full().bg(if on { p.on_primary } else { p.outline }))
}

/// Round radio mark.
pub fn radio_mark(on: bool, enabled: bool) -> Div {
    let p = pal();
    let c = if !enabled { p.on_surface.opacity(0.38) } else if on { p.primary } else { p.on_surface_variant };
    div()
        .flex_none()
        .size(u(20.0))
        .rounded_full()
        .border(u(2.0))
        .border_color(c)
        .flex()
        .items_center()
        .justify_center()
        .when(on, |d| d.child(div().size(u(10.0)).rounded_full().bg(c)))
}

/// Check box (item check boxes, "for all").
pub fn checkbox_mark(on: bool) -> Div {
    let p = pal();
    div()
        .flex_none()
        .size(u(16.0))
        .rounded(u(3.0))
        .flex()
        .items_center()
        .justify_center()
        .when(on, |d| d.bg(p.primary).child(icon(icons::ICON_CHECK, 14.0, p.on_primary)))
        .when(!on, |d| d.border(u(1.5)).border_color(p.on_surface_variant))
}

/// Linear progress indicator filling its parent's width; `None`: unknown.
pub fn progress_bar(id: impl Into<ElementId>, fraction: Option<f32>, height: f32, color: Hsla, track: Hsla) -> AnyElement {
    let base = div().relative().w_full().h(u(height)).rounded_full().overflow_hidden().bg(track);
    match fraction {
        Some(f) => base.child(div().h_full().rounded_full().w(relative(f.clamp(0.0, 1.0))).bg(color)).into_any_element(),
        None => base
            .child(div().absolute().h_full().w(relative(0.3)).rounded_full().bg(color).with_animation(
                id,
                Animation::new(Duration::from_millis(1250)).repeat(),
                |d, t| d.left(relative(t * 1.3 - 0.3)),
            ))
            .into_any_element(),
    }
}

/// Turning arc for something in progress.
pub fn spinner(id: impl Into<ElementId>, size: f32) -> AnyElement {
    icon(icons::ICON_PROGRESS_ACTIVITY, size, pal().primary)
        .with_animation(id, Animation::new(Duration::from_millis(900)).repeat(), |d, t| {
            d.opacity(0.45 + 0.55 * (t * std::f32::consts::TAU).sin().abs())
        })
        .into_any_element()
}

/// Value being dragged on the slider with this id.
struct SliderDrag(ElementId);

/// Horizontal slider, `width` points wide. `fraction` and the value given to
/// `on_change` go from 0 to 1.
pub fn slider(id: impl Into<ElementId>, fraction: f32, width: f32, cx: &mut Context<Shell>, on_change: impl Fn(&mut Shell, f32, &mut Context<Shell>) + 'static) -> AnyElement {
    let p = pal();
    let id: ElementId = id.into();
    let on_change = Rc::new(on_change);
    let knob = 16.0;
    // Where it is on screen, for clicks.
    let bounds = Rc::new(std::cell::Cell::new(Bounds::<Pixels>::default()));
    let value_at = move |x: Pixels, b: Bounds<Pixels>| ((x - b.left() - u(knob / 2.0)) / (b.size.width - u(knob)).max(px(1.0))).clamp(0.0, 1.0);
    let f = fraction.clamp(0.0, 1.0);
    div()
        .id(id.clone())
        .relative()
        .flex_none()
        .w(u(width))
        .h(u(28.0))
        .cursor_pointer()
        .child(canvas({ let bounds = bounds.clone(); move |b, _, _| bounds.set(b) }, |_, _, _, _| {}).absolute().inset_0())
        .child(div().absolute().left_0().right_0().top(u(12.0)).h(u(4.0)).rounded_full().bg(p.primary.opacity(0.24)))
        .child(div().absolute().left_0().top(u(12.0)).w(u((width - knob) * f + knob / 2.0)).h(u(4.0)).rounded_full().bg(p.primary))
        .child(div().absolute().left(u((width - knob) * f)).top(u(6.0)).size(u(knob)).rounded_full().bg(p.primary))
        .on_mouse_down(MouseButton::Left, {
            let on_change = on_change.clone();
            cx.listener(move |app, ev: &MouseDownEvent, _, cx| {
                on_change(app, value_at(ev.position.x, bounds.get()), cx);
                cx.notify();
            })
        })
        .on_drag(SliderDrag(id.clone()), |_, _, _, cx| cx.new(|_| Empty))
        .on_drag_move(cx.listener(move |app, ev: &DragMoveEvent<SliderDrag>, _, cx| {
            if ev.drag(cx).0 == id {
                on_change(app, value_at(ev.event.position.x, ev.bounds), cx);
                cx.notify();
            }
        }))
        .into_any_element()
}

pub fn section_title(text: impl Into<SharedString>) -> Div {
    div().text_size(u(15.0)).font_weight(SEMIBOLD).text_color(pal().on_surface).child(text.into())
}

#[cfg(test)]
mod tests {
    use super::mac_shortcut;

    #[test]
    fn shortcuts_on_a_mac() {
        assert_eq!(mac_shortcut("Ctrl+C"), "⌘C");
        assert_eq!(mac_shortcut("Ctrl+Shift+N"), "⇧⌘N");
        assert_eq!(mac_shortcut("Ctrl+Shift+3"), "⌘3");
        assert_eq!(mac_shortcut("Alt+Shift+P"), "⌥⇧P");
        assert_eq!(mac_shortcut("Del"), "⌘⌫");
        assert_eq!(mac_shortcut("Alt+Enter"), "⌥↩");
    }
}
