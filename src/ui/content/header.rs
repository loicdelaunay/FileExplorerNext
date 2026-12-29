//! Columns of the Details view.

use crate::app::{Cmd, Shell};
use crate::i18n::t;
use crate::model::{FileEntry, Location, SortColumn};
use crate::settings::Columns;
use crate::ui::icons::{self, icon};
use crate::ui::menu::{self, Entry, Mark};
use crate::ui::theme::{self, u, SEMIBOLD};
use crate::ui::widgets;
use crate::util;
use gpui_kit::prelude::*;
use gpui_kit::{div, px, AnyElement, ClickEvent, Context, DragMoveEvent, Empty, FontWeight, MouseButton, MouseDownEvent};
use std::cell::Cell;

pub const HEIGHT: f64 = 34.0;
/// Free space before the rows: a right-click there is for the folder itself
/// (Paste, New...), like on the right of them and below.
pub const GUTTER: f64 = 16.0;
/// From the edge of a row to its first column.
pub const LEFT: f32 = 12.0;
pub const CHECK_BOX: f32 = 30.0;

#[derive(Clone, Copy, PartialEq)]
pub enum Col {
    Name,
    Modified,
    Type,
    Size,
    Created,
    Location,
    Deleted,
}

impl Col {
    fn label(self, loc: &Location) -> &'static str {
        match self {
            Col::Name => t("Name"),
            Col::Modified => t("Date modified"),
            Col::Type => t("Type"),
            Col::Size => t("Size"),
            Col::Created => t("Date created"),
            Col::Location if matches!(loc, Location::RecycleBin) => t("Original location"),
            Col::Location => t("Folder path"),
            Col::Deleted => t("Date deleted"),
        }
    }

    fn sort(self) -> SortColumn {
        match self {
            Col::Name => SortColumn::Name,
            Col::Modified => SortColumn::Modified,
            Col::Type => SortColumn::Type,
            Col::Size => SortColumn::Size,
            Col::Created => SortColumn::Created,
            Col::Location => SortColumn::Location,
            Col::Deleted => SortColumn::Deleted,
        }
    }

    pub fn width(self, c: &Columns) -> f32 {
        match self {
            Col::Name => c.name,
            Col::Modified | Col::Deleted => c.modified,
            Col::Type => c.kind,
            Col::Size => c.size,
            Col::Created => c.created,
            Col::Location => c.location,
        }
    }

    fn set_width(self, c: &mut Columns, w: f32) {
        let w = w.clamp(50.0, 1200.0);
        match self {
            Col::Name => c.name = w,
            Col::Modified | Col::Deleted => c.modified = w,
            Col::Type => c.kind = w,
            Col::Size => c.size = w,
            Col::Created => c.created = w,
            Col::Location => c.location = w,
        }
    }

    /// Text of an entry (the name is drawn apart).
    pub fn text(self, e: &FileEntry) -> String {
        match self {
            Col::Name => String::new(),
            Col::Modified => util::format_date(e.modified),
            Col::Created => util::format_date(e.created),
            Col::Type => e.type_name(),
            Col::Size if e.is_dir => String::new(),
            Col::Size => util::format_size_kb(e.size),
            Col::Location => e.extra.as_ref().map(|x| x.location.clone()).unwrap_or_default(),
            Col::Deleted => util::format_date(e.extra.as_ref().map(|x| x.deleted).unwrap_or(0)),
        }
    }
}

pub fn columns(app: &Shell) -> Vec<Col> {
    let c = &app.s.columns;
    let shown = |col, on: bool| on.then_some(col);
    match app.tab().loc {
        Location::RecycleBin => vec![Col::Name, Col::Location, Col::Deleted, Col::Size, Col::Type],
        Location::Search { .. } | Location::Gallery => {
            [Some(Col::Name), Some(Col::Modified), Some(Col::Type), Some(Col::Size), shown(Col::Created, c.show_created), Some(Col::Location)].into_iter().flatten().collect()
        }
        _ => [
            Some(Col::Name),
            shown(Col::Modified, c.show_modified),
            shown(Col::Type, c.show_kind),
            shown(Col::Size, c.show_size),
            shown(Col::Created, c.show_created),
        ]
        .into_iter()
        .flatten()
        .collect(),
    }
}

/// Where the first column starts.
pub fn start(app: &Shell) -> f64 {
    GUTTER + (LEFT + if app.s.checkboxes { CHECK_BOX } else { 0.0 }) as f64
}

/// Border of a column being moved, and where it was grabbed.
struct ColumnResize(Col, Cell<f32>);

/// The header stays at the top while the rows scroll below it.
pub fn render(app: &Shell, cols: &[Col], scroll_x: f64, width: f64, cx: &mut Context<Shell>) -> AnyElement {
    let p = app.pal;
    let mut row = div()
        .id("details-header")
        .absolute()
        .top_0()
        .left(u(-scroll_x as f32))
        .w(u(width as f32))
        .h(u(HEIGHT as f32))
        .block_mouse_except_scroll()
        .bg(p.card)
        .border_b_1()
        .border_color(p.outline_variant.opacity(0.7))
        .on_mouse_down(MouseButton::Right, cx.listener(|app, ev: &MouseDownEvent, _, cx| {
            menu::open(app, ev.position, 220.0, columns_menu);
            cx.stop_propagation();
            cx.notify();
        }))
        .on_drag_move(cx.listener(|app, ev: &DragMoveEvent<ColumnResize>, _, cx| {
            let ColumnResize(col, grab) = ev.drag(cx);
            let (col, x) = (*col, f32::from(ev.event.position.x - ev.bounds.left()) / theme::scale() - grab.get());
            let before: f32 = columns(app).iter().take_while(|c| **c != col).map(|c| c.width(&app.s.columns)).sum();
            let left = start(app) as f32 + before;
            col.set_width(&mut app.s.columns, x - left);
            app.mark_settings_dirty();
            cx.notify();
        }));
    let sort = app.tab().sort;
    let mut x = start(app) as f32;
    let mut borders = Vec::new();
    for (k, &col) in cols.iter().enumerate() {
        let w = col.width(&app.s.columns);
        let active = sort.column == col.sort();
        let arrow = active.then(|| {
            let i = if sort.ascending { icons::ICON_ARROW_UPWARD } else { icons::ICON_ARROW_DOWNWARD };
            icon(i, 14.0, p.primary).mx(u(5.0))
        });
        let label = widgets::elided(col.label(&app.tab().loc)).max_w(u(w - 36.0)).when(active, |d| d.font_weight(SEMIBOLD)).when(!active, |d| d.font_weight(FontWeight::NORMAL));
        let right = col == Col::Size;
        let (before, after) = if right { (arrow, None) } else { (None, arrow) };
        row = row.child(
            div()
                .id(("column", k))
                .absolute()
                .left(u(x + 2.0))
                .top(u(4.0))
                .w(u(w - 4.0))
                .h(u(HEIGHT as f32 - 8.0))
                .rounded(u(6.0))
                .hover(|s| s.bg(p.hover()))
                .flex()
                .items_center()
                .text_size(u(12.5))
                .text_color(p.on_surface_variant)
                .when(right, |d| d.justify_end().pr(u(12.0)))
                .when(!right, |d| d.pl(u(8.0)))
                .children(before)
                .child(label)
                .children(after)
                .on_click(cx.listener(move |app, _, _, cx| app.run(Cmd::SetSort(col.sort()), cx))),
        );
        x += w;
        borders.push(
            div()
                .id(("column-border", k))
                .group("column-border")
                .absolute()
                .left(u(x - 4.0))
                .top_0()
                .w(u(8.0))
                .h_full()
                .occlude()
                .cursor_col_resize()
                .flex()
                .justify_center()
                .py(u(9.0))
                .child(div().w(px(1.0)).h_full().bg(p.outline_variant.opacity(0.8)).group_hover("column-border", |s| s.bg(p.primary)))
                .on_click(cx.listener(move |app, ev: &ClickEvent, _, cx| {
                    if ev.click_count() == 2 {
                        fit(app, col);
                        cx.notify();
                    }
                }))
                .on_drag(ColumnResize(col, Cell::new(0.0)), |border, at, _, cx| {
                    border.1.set(f32::from(at.x) / theme::scale() - 4.0);
                    cx.new(|_| Empty)
                }),
        );
    }
    row.children(borders).into_any_element()
}

/// Fits a column to its texts (from their length).
fn fit(app: &mut Shell, col: Col) {
    let tab = app.tab();
    let longest = tab
        .view
        .iter()
        .take(2000)
        .filter_map(|&i| tab.entries.get(i as usize))
        .map(|e| if col == Col::Name { e.name.chars().count() } else { col.text(e).chars().count() })
        .max()
        .unwrap_or(10);
    col.set_width(&mut app.s.columns, longest as f32 * 7.4 + 60.0);
    app.mark_settings_dirty();
}

fn columns_menu(app: &mut Shell, _: &mut Context<Shell>) -> Vec<Entry> {
    let c = &app.s.columns;
    let line = |on: bool, label: &'static str, set: fn(&mut Columns)| {
        Entry::act(Mark::Check(on), t(label), None, true, move |app, _, cx| {
            set(&mut app.s.columns);
            app.mark_settings_dirty();
            cx.notify();
        })
    };
    vec![
        line(c.show_modified, "Date modified", |c| c.show_modified = !c.show_modified),
        line(c.show_kind, "Type", |c| c.show_kind = !c.show_kind),
        line(c.show_size, "Size", |c| c.show_size = !c.show_size),
        line(c.show_created, "Date created", |c| c.show_created = !c.show_created),
    ]
}
