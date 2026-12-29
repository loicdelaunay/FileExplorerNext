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
use crate::ui::icons::{self, icon, Icon};
use crate::ui::theme::{self, u};
use crate::ui::widgets::{self, pal, TipExt as _};
use gpui_kit::prelude::*;
use gpui_kit::{anchored, deferred, div, px, AnyElement, Context, KeyDownEvent, MouseButton, Pixels, Point, SharedString, Window};
use std::rc::Rc;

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
        })
    }

    /// Line opening another menu on its side.
    pub fn sub(i: Option<Icon>, label: impl Into<SharedString>, sub: Vec<Entry>) -> Entry {
        Entry::Item(Item { mark: i.map_or(Mark::None, Mark::Icon), label: label.into(), shortcut: None, enabled: !sub.is_empty(), action: None, sub })
    }
}

type Build = Rc<dyn Fn(&mut Shell, &mut Context<Shell>) -> Vec<Entry>>;

pub struct MenuState {
    at: Point<Pixels>,
    width: f32,
    build: Build,
    /// Highlighted line of each level (keyboard and pointer); the levels
    /// after the first are the open sub-menus.
    path: Vec<Option<usize>>,
}

/// Opens a menu at `at` (window coordinates), `width` points wide.
pub fn open(app: &mut Shell, at: Point<Pixels>, width: f32, build: impl Fn(&mut Shell, &mut Context<Shell>) -> Vec<Entry> + 'static) {
    let width = if crate::i18n::lang() == crate::i18n::Lang::Fr { width + 30.0 } else { width };
    app.menu = Some(MenuState { at, width, build: Rc::new(build), path: vec![None] });
}

pub fn render(app: &mut Shell, _window: &mut Window, cx: &mut Context<Shell>) -> Option<AnyElement> {
    let (at, width, build, path) = app.menu.as_ref().map(|m| (m.at, m.width, m.build.clone(), m.path.clone()))?;
    let entries = build(app, cx);
    if entries.is_empty() {
        app.menu = None;
        return None;
    }
    let list = level(&entries, 0, &path, width, cx);
    let close = |app: &mut Shell, cx: &mut Context<Shell>| {
        app.menu = None;
        cx.stop_propagation();
        cx.notify();
    };
    Some(
        deferred(
            div()
                .absolute()
                .inset_0()
                .occlude()
                .on_mouse_down(MouseButton::Left, cx.listener(move |app, _, _, cx| close(app, cx)))
                .on_mouse_down(MouseButton::Right, cx.listener(move |app, _, _, cx| close(app, cx)))
                .on_mouse_down(MouseButton::Middle, cx.listener(move |app, _, _, cx| close(app, cx)))
                .child(anchored().position(at).snap_to_window_with_margin(px(6.0)).child(list)),
        )
        .with_priority(40)
        .into_any_element(),
    )
}

fn level(entries: &[Entry], depth: usize, path: &[Option<usize>], width: f32, cx: &mut Context<Shell>) -> AnyElement {
    let p = pal();
    let selected = path.get(depth).copied().flatten();
    let mut col = div()
        .id(("menu", depth))
        .occlude()
        .w(u(width))
        .max_h(u(640.0))
        .overflow_y_scroll()
        .p(u(6.0))
        .rounded(u(12.0))
        .bg(p.surface_container)
        .border_1()
        .border_color(p.outline_variant.opacity(0.6))
        .shadow(theme::popup_shadow())
        // Clicks between the lines do not close the menu.
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation());
    let mut flyout = None;
    for (i, e) in entries.iter().enumerate() {
        match e {
            Entry::Sep => col = col.child(div().h(u(9.0)).px(u(8.0)).flex().items_center().child(widgets::hsep())),
            Entry::Buttons(buttons) => {
                let mut row = div().h(u(40.0)).px(u(4.0)).flex().items_center().gap(u(2.0));
                for (k, b) in buttons.iter().enumerate() {
                    let (action, enabled) = (b.action.clone(), b.enabled);
                    row = row.child(widgets::icon_button_sized(("menu-button", k), b.icon, 34.0, 19.0, "", enabled, false).tip(b.tooltip.clone()).on_click(cx.listener(
                        move |app, _, window, cx| {
                            if enabled {
                                app.menu = None;
                                action(app, window, cx);
                                cx.notify();
                            }
                        },
                    )));
                }
                col = col.child(row);
            }
            Entry::Item(item) => {
                let on = selected == Some(i);
                let (row, open) = line(item, i, depth, on, on && path.len() > depth + 1, cx);
                col = col.child(row);
                if open {
                    flyout = Some(i);
                }
            }
        }
    }
    let mut out = div().flex().items_start().child(col);
    if let Some(i) = flyout {
        if let Entry::Item(item) = &entries[i] {
            // Next to its line.
            let top: f32 = 6.0 + entries[..i].iter().map(|e| match e { Entry::Sep => 9.0, Entry::Buttons(_) => 40.0, Entry::Item(_) => 34.0 }).sum::<f32>();
            let sub = level(&item.sub, depth + 1, path, width.max(230.0), cx);
            out = out.child(div().relative().w_0().h_0().top(u(top - 6.0)).child(deferred(anchored().snap_to_window_with_margin(px(6.0)).child(sub)).with_priority(41 + depth)));
        }
    }
    out.into_any_element()
}

/// One line; also returns whether its sub-menu is open.
fn line(item: &Item, i: usize, depth: usize, on: bool, open: bool, cx: &mut Context<Shell>) -> (AnyElement, bool) {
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
    let (enabled, action) = (item.enabled, item.action.clone());
    let row = div()
        .id(("menu-line", i))
        .h(u(34.0))
        .py(px(1.0))
        .text_size(u(13.5))
        .text_color(fg)
        .child(
            div()
                .size_full()
                .rounded(u(8.0))
                .when(on && enabled, |d| d.bg(p.hover()))
                .flex()
                .items_center()
                .pl(u(12.0))
                .pr(u(12.0))
                .child(div().flex_none().w(u(32.0)).children(mark))
                .child(widgets::elided(item.label.clone()).flex_1())
                .when_some(item.shortcut.clone(), |d, s| {
                    d.child(div().flex_none().pl(u(12.0)).text_size(u(12.0)).text_color(p.on_surface_variant.opacity(if enabled { 1.0 } else { 0.5 })).child(s))
                })
                .when(dot, |d| d.child(div().flex_none().size(u(8.0)).rounded_full().bg(p.primary)))
                .when(has_sub, |d| d.child(icon(icons::ICON_CHEVRON_RIGHT, 18.0, icon_color))),
        )
        .on_mouse_move(cx.listener(move |app, _, _, cx| {
            if let Some(m) = &mut app.menu {
                if m.path.get(depth).copied().flatten() != Some(i) || m.path.len() > depth + 1 + has_sub as usize || (has_sub && m.path.len() == depth + 1) {
                    m.path.truncate(depth);
                    m.path.push(Some(i));
                    if has_sub {
                        m.path.push(None);
                    }
                    cx.notify();
                }
            }
        }))
        .on_click(cx.listener(move |app, _, window, cx| {
            if let (true, Some(action)) = (enabled, &action) {
                app.menu = None;
                action(app, window, cx);
                cx.notify();
            }
        }))
        .into_any_element();
    (row, open && has_sub)
}

/// Keyboard in the open menu. Returns whether there is one.
pub fn on_key(app: &mut Shell, ev: &KeyDownEvent, window: &mut Window, cx: &mut Context<Shell>) -> bool {
    let Some(build) = app.menu.as_ref().map(|m| m.build.clone()) else { return false };
    let entries = build(app, cx);
    let Some(menu) = &mut app.menu else { return true };
    // Lines of the deepest open level.
    let mut list: &[Entry] = &entries;
    for sel in &menu.path[..menu.path.len() - 1] {
        match sel.and_then(|i| list.get(i)) {
            Some(Entry::Item(it)) => list = &it.sub,
            _ => return true,
        }
    }
    let depth = menu.path.len() - 1;
    let cur = menu.path[depth];
    let usable = |i: &usize| matches!(&list[*i], Entry::Item(it) if it.enabled);
    let n = list.len();
    match ev.keystroke.key.as_str() {
        "escape" => app.menu = None,
        "down" => menu.path[depth] = (0..n).map(|k| (cur.map_or(0, |c| c + 1) + k) % n.max(1)).find(usable),
        "up" => menu.path[depth] = (0..n).map(|k| (cur.unwrap_or(n) + 2 * n - 1 - k) % n.max(1)).find(usable),
        "left" if depth > 0 => {
            menu.path.pop();
        }
        key @ ("right" | "enter" | "space") => {
            if let Some(Entry::Item(it)) = cur.and_then(|i| list.get(i)) {
                if !it.sub.is_empty() {
                    menu.path.push(None);
                } else if let (true, true, Some(action)) = (key != "right", it.enabled, it.action.clone()) {
                    app.menu = None;
                    action(app, window, cx);
                }
            }
        }
        _ => {}
    }
    true
}
