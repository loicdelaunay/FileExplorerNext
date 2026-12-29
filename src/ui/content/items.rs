//! What an item looks like in each view.

use super::geo::{Geo, Rect};
use super::header::{self, Col};
use super::place;
use crate::app::Shell;
use crate::i18n::t;
use crate::model::{FileEntry, FileKind, ViewMode};
use crate::ui::icons;
use crate::ui::theme::{self, blend, rgb, u, Palette, SEMIBOLD};
use crate::ui::widgets;
use crate::util;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::prelude::*;
use gpui_kit::{div, img, px, AnyElement, Context, Div, Hsla, ObjectFit, RenderImage, SharedString, WeakEntity, Window};
use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::Arc;

/// Icon views: `vertical` ones have the name under the icon.
#[derive(Clone, Copy)]
pub struct GridStyle {
    pub cell: (f64, f64),
    pub icon: f32,
    pub vertical: bool,
}

pub fn grid_style(mode: ViewMode, compact: bool, width: f64) -> GridStyle {
    let k = if compact { 0.9 } else { 1.0 };
    let style = |w: f64, h: f64, icon: f32, vertical| GridStyle { cell: (w, h), icon, vertical };
    match mode {
        ViewMode::ExtraLargeIcons => style(228.0 * k, 252.0 * k, 192.0 * k as f32, true),
        ViewMode::LargeIcons => style(136.0 * k, 152.0 * k, 96.0 * k as f32, true),
        ViewMode::MediumIcons => style(108.0 * k, 100.0 * k, 48.0, true),
        ViewMode::SmallIcons => style(250.0, if compact { 26.0 } else { 30.0 }, 18.0, false),
        ViewMode::Tiles => style(300.0, 70.0 * k, 48.0, false),
        ViewMode::Content => style((width - 36.0).max(300.0), 62.0 * k, 40.0, false),
        _ => style(124.0, 150.0, 96.0, true),
    }
}

/// Text on one line in a box `w` points wide.
fn line(text: impl Into<SharedString>, w: f32, size: f32, color: Hsla) -> Div {
    widgets::elided(text).flex_none().w(u(w.max(0.0))).text_size(u(size)).text_color(color)
}

pub struct Painter<'a> {
    mode: ViewMode,
    geo: Geo,
    /// Top left corner of what is visible.
    at: (f64, f64),
    style: &'a GridStyle,
    cols: &'a [Col],
    cut: Arc<HashSet<PathBuf>>,
    p: Palette,
    check_boxes: bool,
    show_ext: bool,
    /// Physical pixels per point (system icons at exact sizes).
    ppp: f32,
    folder_previews: bool,
    shell: WeakEntity<Shell>,
}

/// State of an item.
struct Look {
    selected: bool,
    hovered: bool,
    focused: bool,
    drop: bool,
    renaming: bool,
    /// Dimmed: hidden or cut.
    alpha: f32,
    /// Color of the name.
    color: Hsla,
}

impl Look {
    fn background(&self, r: Rect, p: &Palette, radius: f32) -> Div {
        let d = place(r).rounded(u(radius));
        if self.drop {
            return d.bg(p.primary_container).border(u(1.5)).border_color(p.primary);
        }
        let d = match (self.selected, self.hovered) {
            (true, true) => d.bg(p.selection_hover()),
            (true, false) => d.bg(p.selection()),
            (false, true) => d.bg(p.hover()),
            _ => d,
        };
        d.when(self.focused, |d| d.border(u(1.5)).border_color(p.focus_ring()))
    }
}

impl<'a> Painter<'a> {
    pub fn new(app: &Shell, window: &Window, geo: &Geo, at: (f64, f64), style: &'a GridStyle, cols: &'a [Col], cx: &mut Context<Shell>) -> Painter<'a> {
        Painter {
            mode: app.tab().mode,
            geo: *geo,
            at,
            style,
            cols,
            cut: app.clip.as_ref().map(|c| c.cut_set.clone()).unwrap_or_default(),
            p: app.pal,
            check_boxes: app.s.checkboxes,
            show_ext: app.s.show_extensions,
            ppp: window.scale_factor() * theme::scale(),
            folder_previews: app.s.folder_previews && app.s.thumbnails,
            shell: cx.weak_entity(),
        }
    }

    /// The item at `pos` in the view, and whether it may cover its
    /// neighbours.
    pub fn item(&self, app: &Shell, pos: usize) -> (AnyElement, bool) {
        let tab = app.tab();
        let Some((idx, e)) = tab.view.get(pos).and_then(|&i| Some((i, tab.entries.get(i as usize)?))) else {
            return (div().into_any_element(), false);
        };
        let ui = &app.ui_content;
        let selected = tab.is_selected(idx);
        let look = Look {
            selected,
            hovered: ui.hover == Some(idx),
            focused: app.kb_focus_visible && tab.focus == Some(idx),
            drop: ui.drop_on == Some(idx),
            renaming: tab.rename.as_ref().is_some_and(|r| r.idx == idx),
            alpha: if self.cut.contains(&e.path) {
                0.45
            } else if e.is_hidden() {
                0.6
            } else {
                1.0
            },
            color: name_color(app, e, selected),
        };
        let r = self.geo.item(pos).moved(-self.at.0, -self.at.1);
        match self.mode {
            ViewMode::Details => (self.row(app, e, r, &look), false),
            ViewMode::List => (self.list_item(app, e, r, &look), false),
            _ if self.style.vertical => (self.with_tooltip(app, idx, self.icon_item(app, e, r, &look)), look.selected || look.hovered),
            _ => (self.with_tooltip(app, idx, self.wide_item(app, e, r, &look)), false),
        }
    }

    /// Name, type, size and date, like Explorer.
    fn with_tooltip(&self, app: &Shell, idx: u32, d: Div) -> AnyElement {
        if !app.s.show_tooltips {
            return d.into_any_element();
        }
        let (shell, tab) = (self.shell.clone(), app.tab().id);
        let d = d.id(("item", idx as usize));
        if app.menu.is_some() {
            return d.into_any_element();
        }
        d.tooltip(move |window, cx| {
                let text = shell
                    .read_with(cx, |app, _| {
                        let e = app.tabs.iter().find(|t| t.id == tab).and_then(|t| t.entries.get(idx as usize));
                        e.map(tooltip).unwrap_or_default()
                    })
                    .unwrap_or_default();
                Tooltip::new(text).build(window, cx)
            })
            .into_any_element()
    }

    // -----------------------------------------------------------------------
    // Icons

    /// Thumbnail or system icon for an icon of `size` points. System icons
    /// come at the exact size they were designed for (16 px in Details and
    /// List, like Explorer), so they stay crisp.
    fn thumb(&self, app: &Shell, e: &FileEntry, size: f32, big: bool) -> Option<Arc<RenderImage>> {
        if !app.s.thumbnails {
            return None;
        }
        let own_icon = matches!(e.kind(), FileKind::Executable | FileKind::Shortcut);
        if !big && !app.s.system_icons && !own_icon {
            return None;
        }
        let px = (size * self.ppp).round().max(1.0) as u32;
        crate::thumbs::get_sized(e, app.s.system_icons, px, big)
    }

    /// The picture fitted in a square of `size` points, at the bottom. One
    /// close to that size (a system icon) keeps its own: no resampling.
    fn picture(&self, tex: Arc<RenderImage>, size: f32, alpha: f32, frame: bool, badge: Option<&FileEntry>) -> Div {
        let px_size = tex.size(0);
        let (tw, th) = (i32::from(px_size.width).max(1) as f32, i32::from(px_size.height).max(1) as f32);
        let ratio = tw.max(th) / self.ppp / size;
        // Squares (icons) only: thumbnails always fit the area.
        let scale = if tw == th && (0.7..=1.08).contains(&ratio) { 1.0 / self.ppp } else { size / tw.max(th) };
        let (w, h) = (tw * scale, th * scale);
        let top = if h < size * 0.98 { (size - h) / 2.0 } else { size - h };
        let left = (size - w) / 2.0;
        let radius = if frame { 6.0 } else { 0.0 };
        let mut d = div().relative().flex_none().size(u(size)).child(
            img(tex).absolute().left(u(left)).top(u(top)).w(u(w)).h(u(h)).object_fit(ObjectFit::Fill).rounded(u(radius)).opacity(alpha),
        );
        if frame {
            d = d.child(
                div()
                    .absolute()
                    .left(u(left) - px(1.0))
                    .top(u(top) - px(1.0))
                    .w(u(w) + px(2.0))
                    .h(u(h) + px(2.0))
                    .rounded(u(radius) + px(1.0))
                    .border_1()
                    .border_color(self.p.outline_variant.opacity(0.7 * alpha)),
            );
        }
        if let Some(e) = badge {
            // "Display file icon on thumbnails".
            let s = (w.min(h) * 0.32).clamp(14.0, 28.0);
            d = d.child(
                div()
                    .absolute()
                    .left(u(left + w - s - 4.0))
                    .top(u(top + h - s - 4.0))
                    .p(u(2.0))
                    .rounded(u(4.0))
                    .bg(self.p.card.opacity(0.92 * alpha))
                    .child(icons::entry_icon(e, s, &self.p, alpha)),
            );
        }
        d
    }

    /// Icon of the entry; large folders show pictures they contain, like on
    /// Windows.
    fn icon(&self, e: &FileEntry, size: f32, alpha: f32) -> AnyElement {
        if self.folder_previews && e.is_dir && size >= 44.0 && !e.is_virtual() && crate::fs::known::kind_of(&e.path).is_none() {
            if let Some(files) = crate::folderthumbs::get(&e.path) {
                let pictures: Vec<_> = files.iter().filter_map(|f| crate::thumbs::get(f, false)).collect();
                if !pictures.is_empty() {
                    return icons::big_folder(size, &self.p, alpha, &pictures);
                }
            }
        }
        icons::entry_icon(e, size, &self.p, alpha)
    }

    /// Icon of the Details, List and Small icons views.
    fn small_icon(&self, app: &Shell, e: &FileEntry, size: f32, alpha: f32) -> Div {
        let d = div().flex_none().size(u(18.0));
        match self.thumb(app, e, size, false) {
            Some(tex) => d.child(self.picture(tex, 18.0, alpha, false, None)),
            None => d.child(icons::entry_icon(e, 18.0, &self.p, alpha)),
        }
    }

    fn name(&self, e: &FileEntry) -> SharedString {
        SharedString::from(e.display_name(self.show_ext).to_string())
    }

    // -----------------------------------------------------------------------
    // Views

    fn row(&self, app: &Shell, e: &FileEntry, r: Rect, look: &Look) -> AnyElement {
        let p = &self.p;
        let alpha = look.alpha;
        let mut d = place(r).flex().items_center().pl(u(header::LEFT)).child(look.background(
            Rect { x0: 4.0, y0: 1.0, x1: r.w() - 4.0, y1: r.h() - 1.0 },
            p,
            6.0,
        ));
        if self.check_boxes {
            let show = look.selected || look.hovered || app.tab().sel_count > 0;
            d = d.child(div().relative().flex_none().w(u(header::CHECK_BOX)).pl(u(4.0)).when(show, |d| d.child(widgets::checkbox_mark(look.selected))));
        }
        for col in self.cols {
            let w = col.width(&app.s.columns);
            let cell = div().relative().flex_none().w(u(w)).h_full().flex().items_center();
            d = d.child(if *col == Col::Name {
                cell.pl(u(3.0))
                    .gap(u(9.0))
                    .child(self.small_icon(app, e, 16.0, alpha))
                    .when(!look.renaming, |d| d.child(line(self.name(e), w - 40.0, 13.0, look.color.opacity(alpha))))
            } else {
                let text = line(col.text(e), w - 20.0, 12.5, p.on_surface_variant.opacity(alpha));
                if *col == Col::Size {
                    cell.justify_end().pr(u(14.0)).child(text.text_right())
                } else {
                    cell.pl(u(10.0)).child(text)
                }
            });
        }
        d.into_any_element()
    }

    fn list_item(&self, app: &Shell, e: &FileEntry, r: Rect, look: &Look) -> AnyElement {
        let mut d = place(r).flex().items_center().pl(u(6.0)).child(look.background(Rect::new(0.0, 0.0, r.w(), r.h()), &self.p, 6.0));
        let mut x = 6.0;
        if self.check_boxes {
            d = d.child(self.check_box(look));
            x += 24.0;
        }
        d.child(div().relative().flex_none().pl(u(1.0)).pr(u(7.0)).child(self.small_icon(app, e, 16.0, look.alpha)))
            .when(!look.renaming, |d| d.child(line(self.name(e), r.w() as f32 - x - 34.0, 13.0, look.color.opacity(look.alpha)).relative()))
            .into_any_element()
    }

    /// Check box before an icon, 24 points wide.
    fn check_box(&self, look: &Look) -> Div {
        let show = look.selected || look.hovered;
        div().relative().flex_none().w(u(24.0)).pl(u(1.0)).when(show, |d| d.child(widgets::checkbox_mark(look.selected)))
    }

    fn icon_item(&self, app: &Shell, e: &FileEntry, r: Rect, look: &Look) -> Div {
        let p = &self.p;
        let size = self.style.icon;
        let big = size >= 40.0;
        let open = look.selected || look.hovered;
        let framed = matches!(e.kind(), FileKind::Image | FileKind::RawImage | FileKind::Video | FileKind::Pdf);
        let badge = app.s.file_icon_on_thumbs && big && !e.is_dir;
        let icon = match self.thumb(app, e, size, big) {
            Some(tex) => self.picture(tex, size, look.alpha, framed, badge.then_some(e)).into_any_element(),
            None => self.icon(e, size * 0.92, look.alpha),
        };
        // A longer name covers what is below, on the color of the item.
        let back = match (look.selected, look.hovered) {
            (true, true) => p.selection_hover(),
            (true, false) => p.selection(),
            _ => blend(p.card, p.on_surface, 0.08),
        };
        place(r)
            .child(look.background(Rect::new(0.0, 0.0, r.w(), r.h()), p, 10.0))
            .child(div().absolute().left(u((r.w() as f32 - size) / 2.0)).top(u(8.0)).size(u(size)).flex().items_center().justify_center().child(icon))
            .when(!look.renaming, |d| {
                d.child(
                    div().absolute().left(u(1.0)).right(u(1.0)).top(u(size + 12.0)).flex().justify_center().child(
                        div()
                            .min_w_0()
                            .px(u(4.0))
                            .py(u(2.0))
                            .rounded(u(6.0))
                            .when(open && !look.drop, |d| d.bg(back))
                            .text_center()
                            .text_size(u(12.5))
                            .text_color(look.color.opacity(look.alpha))
                            .line_clamp(if open { 3 } else { 2 })
                            .text_ellipsis()
                            .child(self.name(e)),
                    ),
                )
            })
            .when(self.check_boxes && open, |d| d.child(div().absolute().left(u(6.0)).top(u(6.0)).child(widgets::checkbox_mark(look.selected))))
    }

    /// Small icons, Tiles and Content.
    fn wide_item(&self, app: &Shell, e: &FileEntry, r: Rect, look: &Look) -> Div {
        let p = &self.p;
        let size = self.style.icon;
        let big = size >= 40.0;
        let alpha = look.alpha;
        let icon = match self.thumb(app, e, size, big) {
            Some(tex) => self.picture(tex, size, alpha, big, None).into_any_element(),
            None => self.icon(e, size, alpha),
        };
        let check = if self.check_boxes { 24.0 } else { 0.0 };
        let w = r.w() as f32 - 8.0 - check - size - 10.0 - 8.0;
        let (h, dim) = (r.h() as f32, p.on_surface_variant.opacity(alpha));
        // A line of text whose top is `y` from the middle of the item.
        let at = |y: f32, d: Div| d.absolute().left_0().top(u(h / 2.0 + y));
        let texts = div().relative().flex_none().w(u(w)).h_full();
        let name = |size: f32, w: f32| line(self.name(e), w, size, look.color.opacity(alpha));
        let texts = match self.mode {
            ViewMode::SmallIcons => texts.flex().items_center().when(!look.renaming, |d| d.child(name(13.0, w))),
            ViewMode::Tiles => {
                let size = if e.is_dir { String::new() } else { util::format_size(e.size) };
                let top = if size.is_empty() { -18.0 } else { -26.0 };
                texts
                    .when(!look.renaming, |d| d.child(at(top, name(13.0, w))))
                    .child(at(top + 18.0, line(e.type_name(), w, 12.0, dim)))
                    .when(!size.is_empty(), |d| d.child(at(top + 34.0, line(size, w, 12.0, dim))))
            }
            _ => {
                // Name and type (or folder) on the left, date and size on
                // the right.
                let left = w - (w * 0.4).min(260.0) - 12.0;
                let sub = e.extra.as_ref().map(|x| x.location.clone()).filter(|s| !s.is_empty()).unwrap_or_else(|| e.type_name());
                let right = |y: f32, label: &str, value: String| {
                    let text = format!("{label}: {value}");
                    div().absolute().right(u(4.0)).top(u(h / 2.0 + y - 8.0)).whitespace_nowrap().text_size(u(12.0)).text_color(dim).child(text)
                };
                texts
                    .when(!look.renaming, |d| d.child(at(-18.0, name(13.5, left).font_weight(SEMIBOLD))))
                    .child(at(2.0, line(sub, left, 12.0, dim)))
                    .child(right(-9.0, t("Date modified"), util::format_date(e.modified)))
                    .when(!e.is_dir, |d| d.child(right(10.0, t("Size"), util::format_size(e.size))))
            }
        };
        place(r)
            .flex()
            .items_center()
            .pl(u(8.0))
            .child(look.background(Rect::new(0.0, 0.0, r.w(), r.h()), p, 8.0))
            .when(self.check_boxes, |d| d.child(self.check_box(look)))
            .child(div().relative().flex_none().size(u(size)).mr(u(10.0)).child(icon))
            .child(texts)
            .when(self.mode == ViewMode::Content, |d| {
                d.child(div().absolute().left(u(8.0)).right(u(8.0)).bottom(u(-3.0)).h(px(1.0)).bg(p.outline_variant.opacity(0.5)))
            })
    }
}

/// Compressed files in blue and encrypted ones in green when "Show encrypted
/// or compressed NTFS files in color" is on.
fn name_color(app: &Shell, e: &FileEntry, selected: bool) -> Hsla {
    if app.s.color_compressed {
        if e.attrs & crate::model::ATTR_ENCRYPTED != 0 {
            return rgb(0x1E, 0x9E, 0x3E);
        }
        if e.attrs & crate::model::ATTR_COMPRESSED != 0 {
            return rgb(0x1A, 0x73, 0xE8);
        }
    }
    if selected {
        app.pal.on_secondary_container
    } else {
        app.pal.on_surface
    }
}

fn tooltip(e: &FileEntry) -> String {
    let mut s = format!("{}\n{}: {}", e.name, t("Type"), e.type_name());
    if !e.is_dir {
        s.push_str(&format!("\n{}: {}", t("Size"), util::format_size(e.size)));
    }
    s.push_str(&format!("\n{}: {}", t("Date modified"), util::format_date(e.modified)));
    if let Some(x) = e.extra.as_ref().filter(|x| !x.location.is_empty()) {
        s.push_str(&format!("\n{}: {}", t("Location"), x.location));
    }
    s
}
