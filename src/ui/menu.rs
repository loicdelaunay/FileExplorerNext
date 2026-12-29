//! Menus (context menus, drop-downs): what they contain is data, rebuilt at
//! each frame by the closure given to [`open`].
//!
//! ```ignore
//! menu::open(app, ev.position, 240.0, |app, _cx| vec![
//!     Entry::cmd(Some(icons::ICON_REFRESH), t("Refresh"), Some("F5"), true, Cmd::Refresh),
//!     Entry::Sep,
//! ]);
//! ```

use crate::app::{Cmd, Shell};
use crate::i18n::Lang;
use crate::ui::icons::{self, icon, Icon};
use crate::ui::theme::{self, u};
use crate::ui::widgets::{self, pal, TipExt as _};
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::prelude::*;
use gpui_kit::{
    anchored, canvas, deferred, div, point, px, size, Anchor, AnchoredPositionMode, AnyElement, Bounds, Context, Div, ElementId, KeyDownEvent, MouseButton, MouseDownEvent, MouseMoveEvent,
    Pixels, Point, ScrollHandle, SharedString, Stateful, Window,
};
use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

pub type Action = Rc<dyn Fn(&mut Shell, &mut Window, &mut Context<Shell>)>;

#[derive(Clone, Copy, PartialEq)]
pub enum Mark {
    None,
    Icon(Icon),
    /// On / off.
    Check(bool),
    /// One among several, with its icon.
    Radio(bool, Option<Icon>),
}

pub struct Item {
    pub mark: Mark,
    pub label: SharedString,
    /// As on Windows ("Ctrl+C"): converted for a Mac.
    pub shortcut: Option<SharedString>,
    pub enabled: bool,
    pub action: Option<Action>,
    pub sub: Vec<Entry>,
    /// Width of the sub-menu (points).
    pub sub_width: f32,
    pub tooltip: Option<SharedString>,
}

/// Icon-only button of a [`Entry::Buttons`] row.
pub struct Button {
    pub icon: Icon,
    pub tooltip: SharedString,
    pub enabled: bool,
    pub action: Action,
}

pub enum Entry {
    Sep,
    Item(Item),
    /// Row of icons at the top of a context menu.
    Buttons(Vec<Button>),
}

impl Entry {
    /// Line running a command.
    pub fn cmd(i: Option<Icon>, label: impl Into<SharedString>, shortcut: Option<&str>, enabled: bool, cmd: Cmd) -> Entry {
        Entry::act(i.map_or(Mark::None, Mark::Icon), label, shortcut, enabled, move |app, _, cx| app.run(cmd.clone(), cx))
    }

    pub fn check(on: bool, label: impl Into<SharedString>, shortcut: Option<&str>, cmd: Cmd) -> Entry {
        Entry::act(Mark::Check(on), label, shortcut, true, move |app, _, cx| app.run(cmd.clone(), cx))
    }

    pub fn radio(on: bool, i: Option<Icon>, label: impl Into<SharedString>, shortcut: Option<&str>, cmd: Cmd) -> Entry {
        Entry::act(Mark::Radio(on, i), label, shortcut, true, move |app, _, cx| app.run(cmd.clone(), cx))
    }

    pub fn act(mark: Mark, label: impl Into<SharedString>, shortcut: Option<&str>, enabled: bool, f: impl Fn(&mut Shell, &mut Window, &mut Context<Shell>) + 'static) -> Entry {
        Entry::Item(Item {
            mark,
            label: label.into(),
            shortcut: shortcut.map(|s| widgets::shortcut(s).into()),
            enabled,
            action: Some(Rc::new(f)),
            sub: Vec::new(),
            sub_width: 0.0,
            tooltip: None,
        })
    }

    /// Line opening another menu on its side.
    pub fn sub(i: Option<Icon>, label: impl Into<SharedString>, sub: Vec<Entry>) -> Entry {
        Entry::sub_sized(i, label, 230.0, sub)
    }

    /// The same, for a sub-menu `width` points wide.
    pub fn sub_sized(i: Option<Icon>, label: impl Into<SharedString>, width: f32, sub: Vec<Entry>) -> Entry {
        Entry::Item(Item {
            mark: i.map_or(Mark::None, Mark::Icon),
            label: label.into(),
            shortcut: None,
            enabled: !sub.is_empty(),
            action: None,
            sub,
            sub_width: width,
            tooltip: None,
        })
    }

    /// Adds an explanation shown under the pointer.
    pub fn tip(mut self, text: impl Into<SharedString>) -> Entry {
        if let Entry::Item(it) = &mut self {
            it.tooltip = Some(text.into());
        }
        self
    }
}

type Build = Rc<dyn Fn(&mut Shell, &mut Context<Shell>) -> Vec<Entry>>;

/// Space around the lines, border included.
const MARGIN: f32 = 6.0;

/// What is on screen for a menu or an open sub-menu.
#[derive(Clone, Default)]
struct Level {
    bounds: Rc<Cell<Bounds<Pixels>>>,
    scroll: ScrollHandle,
}

pub struct MenuState {
    /// Button it belongs to, or the pointer (empty size).
    target: Bounds<Pixels>,
    /// Button it belongs to.
    owner: Option<ElementId>,
    width: f32,
    max_height: f32,
    build: Build,
    /// Highlighted line of each level (keyboard and pointer); the levels
    /// after the first are the open sub-menus.
    path: Vec<Option<usize>>,
    levels: Vec<Level>,
    focused: bool,
    /// Last position of the pointer.
    pointer: Point<Pixels>,
    /// Line under the pointer while it travels to the open sub-menu: used if
    /// it stays there. (level, line, has a sub-menu)
    pending: Option<(usize, usize, bool)>,
    /// Number of the last wait for `pending`.
    waits: u64,
}

/// Width given in the code, wider for the French texts.
fn localized(width: f32) -> f32 {
    if crate::i18n::lang() == Lang::Fr {
        width + 30.0
    } else {
        width
    }
}

fn open_at(app: &mut Shell, target: Bounds<Pixels>, owner: Option<ElementId>, width: f32, build: Build) {
    app.menu = Some(MenuState {
        target,
        owner,
        width: localized(width),
        max_height: f32::MAX,
        build,
        path: vec![None],
        levels: Vec::new(),
        focused: false,
        pointer: target.origin,
        pending: None,
        waits: 0,
    });
}

/// Opens a menu at `at` (window coordinates), `width` points wide.
pub fn open(app: &mut Shell, at: Point<Pixels>, width: f32, build: impl Fn(&mut Shell, &mut Context<Shell>) -> Vec<Entry> + 'static) {
    open_at(app, Bounds { origin: at, size: size(px(0.0), px(0.0)) }, None, width, Rc::new(build));
}

/// Opens a menu under the button `owner`, which is at `target`.
pub fn open_under(app: &mut Shell, owner: impl Into<ElementId>, target: Bounds<Pixels>, width: f32, build: impl Fn(&mut Shell, &mut Context<Shell>) -> Vec<Entry> + 'static) {
    open_at(app, target, Some(owner.into()), width, Rc::new(build));
}

/// Is the menu of the button `owner` open?
pub fn is_open(app: &Shell, owner: impl Into<ElementId>) -> bool {
    app.menu.as_ref().is_some_and(|m| m.owner == Some(owner.into()))
}

/// Makes `button` open a menu under itself. `id`: any name of its own;
/// `max_height`: in points, the lines scroll beyond.
pub fn drop_down(
    button: Stateful<Div>,
    id: impl Into<ElementId>,
    width: f32,
    max_height: Option<f32>,
    cx: &mut Context<Shell>,
    build: impl Fn(&mut Shell, &mut Context<Shell>) -> Vec<Entry> + 'static,
) -> Stateful<Div> {
    let id = id.into();
    let build: Build = Rc::new(build);
    let bounds = Rc::new(Cell::new(Bounds::default()));
    button
        .relative()
        .child(canvas({ let bounds = bounds.clone(); move |b, _, _| bounds.set(b) }, |_, _, _, _| {}).absolute().inset_0())
        .on_click(cx.listener(move |app, _, _, cx| {
            open_at(app, bounds.get(), Some(id.clone()), width, build.clone());
            if let (Some(m), Some(h)) = (&mut app.menu, max_height) {
                m.max_height = h;
            }
            cx.stop_propagation();
            cx.notify();
        }))
}

pub fn render(app: &mut Shell, window: &mut Window, cx: &mut Context<Shell>) -> Option<AnyElement> {
    let build = app.menu.as_ref()?.build.clone();
    // Turned off for what is behind.
    widgets::allow_tips(true);
    let entries = build(app, cx);
    let menu = app.menu.as_mut()?;
    if entries.is_empty() {
        app.menu = None;
        return None;
    }
    // The keyboard goes to the menu, not to a text field.
    if !std::mem::replace(&mut menu.focused, true) {
        app.focus.focus(window, cx);
    }
    menu.levels.resize_with(menu.path.len(), Level::default);
    let room = f32::from(window.viewport_size().height) / theme::scale() - 12.0;
    let view = View { path: menu.path.clone(), levels: menu.levels.clone(), max_height: menu.max_height.min(room), room };
    let (target, under, width) = (menu.target, menu.owner.is_some(), menu.width);
    let list = level(&entries, 0, &view, width, cx);
    let place = anchored().snap_to_window_with_margin(px(6.0));
    let place = if under {
        place.attach(target, Anchor::BottomLeft).offset(point(px(0.0), u(1.0)))
    } else {
        // The pointer is over the menu, not over what is behind (tooltips).
        place.attach(target, Anchor::BottomRight).offset(point(px(-2.0), px(-2.0)))
    };
    Some(deferred(place.child(list)).with_priority(40).into_any_element())
}

/// What drawing the levels needs.
struct View {
    path: Vec<Option<usize>>,
    levels: Vec<Level>,
    max_height: f32,
    /// Height of the window.
    room: f32,
}

fn level(entries: &[Entry], depth: usize, view: &View, width: f32, cx: &mut Context<Shell>) -> AnyElement {
    let p = pal();
    let selected = view.path.get(depth).copied().flatten();
    let Level { bounds, scroll } = view.levels[depth].clone();
    let max_height = if depth == 0 { view.max_height } else { view.room };
    let mut col = div().id("lines").w_full().max_h(u(max_height)).overflow_y_scroll().track_scroll(&scroll).p(u(MARGIN));
    for (i, e) in entries.iter().enumerate() {
        col = col.child(match e {
            Entry::Sep => div().h(u(9.0)).px(u(8.0)).flex().items_center().child(widgets::hsep()).into_any_element(),
            Entry::Buttons(buttons) => {
                let mut row = div().h(u(36.0)).px(u(4.0)).flex().items_center().gap(u(2.0));
                for (k, b) in buttons.iter().enumerate() {
                    let (action, enabled) = (b.action.clone(), b.enabled);
                    row = row.child(widgets::icon_button(("menu-button", k), b.icon, &b.tooltip, enabled).on_click(cx.listener(move |app, _, window, cx| {
                        if enabled {
                            app.menu = None;
                            action(app, window, cx);
                            cx.notify();
                        }
                    })));
                }
                row.into_any_element()
            }
            Entry::Item(item) => {
                let on = selected == Some(i);
                let sub = on && !item.sub.is_empty() && view.path.len() > depth + 1;
                let fly = sub.then(|| {
                    // Next to its line, or on the other side if there is no room.
                    let line = Bounds { origin: point(px(0.0), px(0.0)), size: size(u(width), u(34.0)) };
                    let list = level(&item.sub, depth + 1, view, localized(item.sub_width), cx);
                    let place = anchored()
                        .snap_to_window_with_margin(px(6.0))
                        .position_mode(AnchoredPositionMode::Local)
                        .attach(line, Anchor::TopRight)
                        .offset(point(u(2.0), u(-MARGIN)));
                    deferred(place.child(list)).with_priority(41 + depth)
                });
                line(item, i, depth, on, cx).children(fly.map(|f| div().absolute().top_0().left_0().child(f))).into_any_element()
            }
        });
    }
    div()
        .id(("menu", depth))
        .occlude()
        .relative()
        .w(u(width + 2.0 * MARGIN) + px(2.0))
        .rounded(u(12.0))
        .bg(p.surface_container)
        .border(px(1.0))
        .border_color(p.outline_variant.opacity(0.6))
        .shadow(theme::popup_shadow())
        // Border included.
        .child(canvas(move |b, _, _| bounds.set(b), |_, _, _, _| {}).absolute().inset(px(-1.0)))
        .child(col)
        .vertical_scrollbar(&scroll)
        // Clicks between the lines do nothing.
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation())
        .on_hover(cx.listener(move |app, inside: &bool, window, cx| {
            let Some(m) = &mut app.menu else { return };
            // Typing hides the pointer: it has not left.
            if m.levels.get(depth).is_some_and(|l| l.bounds.get().contains(&window.mouse_position())) {
                return;
            }
            // The line of an open sub-menu stays highlighted.
            if !inside && m.path.len() == depth + 1 && m.path[depth].take().is_some() {
                cx.notify();
            }
        }))
        .when(depth == 0, |d| d.on_mouse_down_out(cx.listener(on_click_out)))
        .into_any_element()
}

/// A click elsewhere closes the menu, and does what it does there.
fn on_click_out(app: &mut Shell, ev: &MouseDownEvent, _: &mut Window, cx: &mut Context<Shell>) {
    let Some(m) = &app.menu else { return };
    if m.levels.iter().take(m.path.len()).any(|l| l.bounds.get().contains(&ev.position)) {
        return;
    }
    // Its button would open it again; a dialog could take it for a click
    // outside of it.
    let own = m.owner.is_some() && m.target.contains(&ev.position);
    if own || app.dialog.is_some() || app.conflict.is_some() {
        cx.stop_propagation();
    }
    app.menu = None;
    cx.notify();
}

fn line(item: &Item, i: usize, depth: usize, on: bool, cx: &mut Context<Shell>) -> Stateful<Div> {
    let p = pal();
    let fg = if item.enabled { p.on_surface } else { p.on_surface.opacity(0.38) };
    let icon_color = if item.enabled { p.on_surface_variant } else { fg };
    let has_sub = !item.sub.is_empty();
    let (mark, dot) = match item.mark {
        Mark::Icon(i) => (Some(icon(i, 20.0, icon_color)), false),
        Mark::Check(true) => (Some(icon(icons::ICON_CHECK, 20.0, p.primary)), false),
        Mark::Radio(sel, i) => (i.map(|i| icon(i, 20.0, icon_color)), sel),
        _ => (None, false),
    };
    // The dot of the current choice: on the right, or on the left when the
    // shortcuts are there.
    let left_dot = dot && item.shortcut.is_some();
    let (enabled, action) = (item.enabled, item.action.clone());
    div()
        .id(("menu-line", i))
        .relative()
        .h(u(34.0))
        .py(u(1.0))
        .text_size(u(13.5))
        .text_color(fg)
        .when_some(item.tooltip.clone(), |d, t| d.tip(t))
        .child(
            div()
                .relative()
                .size_full()
                .rounded(u(8.0))
                .when(on && enabled, |d| d.bg(p.hover()))
                .flex()
                .items_center()
                .pl(u(12.0))
                .pr(u(12.0))
                .when(left_dot, |d| d.child(div().absolute().left(u(3.0)).top(u(13.0)).size(u(6.0)).rounded_full().bg(p.primary)))
                .child(div().flex_none().w(u(32.0)).children(mark))
                .child(widgets::elided(item.label.clone()).flex_1())
                .when_some(item.shortcut.clone(), |d, s| {
                    d.child(div().flex_none().pl(u(12.0)).text_size(u(12.0)).text_color(p.on_surface_variant.opacity(if enabled { 1.0 } else { 0.5 })).child(s))
                })
                .when(dot && !left_dot, |d| d.child(div().flex_none().mr(u(2.0)).size(u(8.0)).rounded_full().bg(p.primary)))
                .when(has_sub, |d| d.child(icon(icons::ICON_CHEVRON_RIGHT, 18.0, icon_color))),
        )
        .on_mouse_move(cx.listener(move |app, ev: &MouseMoveEvent, _, cx| hover(app, depth, i, has_sub, ev.position, cx)))
        .on_click(cx.listener(move |app, _, window, cx| {
            if let (true, Some(action)) = (enabled, &action) {
                app.menu = None;
                action(app, window, cx);
                cx.notify();
            }
        }))
}

/// The pointer moves over a line.
fn hover(app: &mut Shell, depth: usize, i: usize, has_sub: bool, at: Point<Pixels>, cx: &mut Context<Shell>) {
    let Some(m) = &mut app.menu else { return };
    let from = std::mem::replace(&mut m.pointer, at);
    let same = m.path.get(depth).copied().flatten() == Some(i);
    if same && m.path.len() == depth + 1 + has_sub as usize {
        m.pending = None;
        return;
    }
    // On the way to the open sub-menu, other lines are crossed.
    if !same && m.path.len() > depth + 1 {
        let toward = m.levels.get(depth + 1).is_some_and(|l| is_toward(from, at, l.bounds.get()));
        if toward {
            m.pending = Some((depth, i, has_sub));
            m.waits += 1;
            let wait = m.waits;
            let timer = cx.background_executor().timer(Duration::from_millis(300));
            cx.spawn(async move |this, cx| {
                timer.await;
                let _ = this.update(cx, |app, cx| {
                    let Some(m) = app.menu.as_mut().filter(|m| m.waits == wait) else { return };
                    if let Some((depth, i, has_sub)) = m.pending.take() {
                        m.select(depth, i, has_sub);
                        cx.notify();
                    }
                });
            })
            .detach();
            return;
        }
    }
    m.pending = None;
    m.select(depth, i, has_sub);
    cx.notify();
}

/// Does going `from` → `to` lead to `menu`? (Inside the triangle made by the
/// pointer and the nearest side.)
fn is_toward(from: Point<Pixels>, to: Point<Pixels>, menu: Bounds<Pixels>) -> bool {
    let near = if menu.left() >= from.x { menu.left() } else { menu.right() };
    let (total, done) = (f32::from(near - from.x), f32::from(to.x - from.x));
    if total == 0.0 || done == 0.0 || done.signum() != total.signum() {
        return false;
    }
    let f = done / total;
    let (top, bottom) = (menu.top() - px(20.0), menu.bottom() + px(20.0));
    f <= 1.0 && to.y >= from.y + (top - from.y) * f && to.y <= from.y + (bottom - from.y) * f
}

impl MenuState {
    /// Highlights a line, with its sub-menu open next to it.
    fn select(&mut self, depth: usize, i: usize, has_sub: bool) {
        self.path.truncate(depth);
        self.path.push(Some(i));
        if has_sub {
            self.path.push(None);
        }
        self.levels.truncate(depth + 1);
    }
}

/// Lines of the level `depth`.
fn lines<'a>(entries: &'a [Entry], path: &[Option<usize>], depth: usize) -> Option<&'a [Entry]> {
    let mut list = entries;
    for sel in path.get(..depth)? {
        match sel.and_then(|i| list.get(i)) {
            Some(Entry::Item(it)) => list = &it.sub,
            _ => return None,
        }
    }
    Some(list)
}

/// Next usable line from `cur`, in a loop.
fn step(list: &[Entry], cur: Option<usize>, back: bool) -> Option<usize> {
    let n = list.len();
    let usable = |i: &usize| matches!(&list[*i], Entry::Item(it) if it.enabled);
    if back {
        let from = cur.unwrap_or(n);
        (1..=n).map(|k| (from + n - k) % n).find(usable)
    } else {
        let from = cur.map_or(0, |c| c + 1);
        (0..n).map(|k| (from + k) % n).find(usable)
    }
}

/// Keyboard in the open menu. Returns whether there is one.
pub fn on_key(app: &mut Shell, ev: &KeyDownEvent, window: &mut Window, cx: &mut Context<Shell>) -> bool {
    let Some(build) = app.menu.as_ref().map(|m| m.build.clone()) else { return false };
    let entries = build(app, cx);
    let Some(menu) = &mut app.menu else { return true };
    menu.pending = None;
    let key = ev.keystroke.key.as_str();
    // A sub-menu opened by the pointer has no highlighted line: its parent
    // is still the current one.
    let mut depth = menu.path.len() - 1;
    if depth > 0 && menu.path[depth].is_none() {
        depth -= 1;
    }
    let Some(list) = lines(&entries, &menu.path, depth) else { return true };
    let cur = menu.path[depth];
    let go = |menu: &mut MenuState, to: Option<usize>| {
        let Some(to) = to else { return };
        menu.path.truncate(depth);
        menu.path.push(Some(to));
        if let Some(l) = menu.levels.get(depth) {
            l.scroll.scroll_to_item(to);
        }
    };
    match key {
        "escape" if depth > 0 => menu.path.truncate(depth),
        "escape" => app.menu = None,
        "down" => go(menu, step(list, cur, false)),
        "up" => go(menu, step(list, cur, true)),
        "home" => go(menu, step(list, None, false)),
        "end" => go(menu, step(list, None, true)),
        "left" if depth > 0 => menu.path.truncate(depth),
        "right" | "enter" | "space" => {
            let Some(Entry::Item(it)) = cur.and_then(|i| list.get(i)) else { return true };
            if !it.sub.is_empty() {
                menu.path.truncate(depth + 1);
                menu.path.push(step(&it.sub, None, false));
            } else if let (true, true, Some(action)) = (key != "right", it.enabled, it.action.clone()) {
                app.menu = None;
                action(app, window, cx);
            }
        }
        _ => {}
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(label: &str, enabled: bool) -> Entry {
        Entry::act(Mark::None, label.to_string(), None, enabled, |_, _, _| {})
    }

    #[test]
    fn keyboard_skips_what_cannot_be_used() {
        let list = [item("a", false), item("b", true), Entry::Sep, item("c", true), item("d", false)];
        assert_eq!(step(&list, None, false), Some(1));
        assert_eq!(step(&list, Some(1), false), Some(3));
        assert_eq!(step(&list, Some(3), false), Some(1));
        assert_eq!(step(&list, None, true), Some(3));
        assert_eq!(step(&list, Some(1), true), Some(3));
        assert_eq!(step(&[Entry::Sep], None, false), None);
        assert_eq!(step(&[], None, true), None);
    }

    #[test]
    fn levels_follow_the_path() {
        let list = [item("a", true), Entry::sub(None, "more", vec![item("b", true), item("c", true)])];
        assert_eq!(lines(&list, &[Some(1), None], 1).map(|l| l.len()), Some(2));
        assert_eq!(lines(&list, &[Some(1), None], 0).map(|l| l.len()), Some(2));
        assert!(lines(&list, &[None, None], 1).is_none());
    }

    #[test]
    fn diagonal_to_a_sub_menu() {
        let at = |x: f32, y: f32| point(px(x), px(y));
        let menu = Bounds { origin: at(200.0, 100.0), size: size(px(100.0), px(200.0)) };
        assert!(is_toward(at(100.0, 110.0), at(110.0, 118.0), menu));
        assert!(!is_toward(at(100.0, 110.0), at(100.0, 120.0), menu));
        assert!(!is_toward(at(100.0, 110.0), at(90.0, 112.0), menu));
        assert!(!is_toward(at(100.0, 110.0), at(102.0, 140.0), menu));
        // On its other side.
        assert!(is_toward(at(400.0, 110.0), at(390.0, 118.0), menu));
    }
}
