//! Navigation pane: favorites, Home, Gallery, pinned folders, This PC tree
//! with drives, Recycle Bin. Folder children are listed asynchronously.
//!
//! The pane is laid out as blocks of lines of the same height, and only the
//! visible lines become elements (a folder can have thousands of
//! sub-folders).

use crate::app::{Cmd, Dialog, DragPayload, NavTree, PinDrag, Shell};
use crate::fs::probe::{self, Kind};
use crate::i18n::t;
use crate::model::{DriveInfo, Location};
use crate::ui::icons::{self, icon, Icon};
use crate::ui::menu::{self, Entry, Mark};
use crate::ui::theme::{self, u, SEMIBOLD};
use crate::ui::widgets;
use crate::util;
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::prelude::*;
use gpui_kit::{div, AnyElement, ClickEvent, Context, Div, DragMoveEvent, ExternalPaths, Hsla, MouseButton, MouseDownEvent, Pixels, Point, ScrollHandle, SharedString, Stateful, Window};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

#[derive(Default)]
pub struct NavUi {
    scroll: ScrollHandle,
    /// Where the pinned folder or favorite being dragged would go.
    over: Option<Over>,
    /// Name field of the favorite being customized (its index).
    pub fav_name: Option<(usize, crate::ui::field::Field)>,
}

const TOP: f32 = 6.0;
const BOTTOM: f32 = 12.0;
const GAP: f32 = 1.0;
const SEPARATOR: f32 = 13.0;
const WAITING: f32 = 26.0;
const MAX_DEPTH: usize = 24;

// ---------------------------------------------------------------------------
// Layout

enum What {
    Separator,
    /// "…" while the sub-folders are listed.
    Waiting { depth: usize },
    Favorite(usize),
    Home,
    Gallery,
    Pin(usize),
    ThisPc,
    Drive(DriveInfo),
    Bin,
    /// Sub-folders `from..from + n` of a folder.
    Dirs { dirs: Arc<Vec<PathBuf>>, from: usize, depth: usize },
}

/// `n` lines of the same height.
struct Block {
    y: f32,
    line: f32,
    n: usize,
    what: What,
    /// The branch it belongs to: a folder can be in several ones.
    root: usize,
}

/// The whole pane, in points.
struct Layout<'a> {
    tree: &'a NavTree,
    row: f32,
    y: f32,
    root: usize,
    blocks: Vec<Block>,
    /// Open folders, by parent.
    open: HashMap<&'a Path, Vec<&'a Path>>,
    /// Folders whose content is needed.
    missing: Vec<PathBuf>,
    /// Folder to scroll to, and where its line is.
    find: Option<&'a Path>,
    found: Option<f32>,
}

impl<'a> Layout<'a> {
    fn new(tree: &'a NavTree, row: f32, find: Option<&'a Path>) -> Layout<'a> {
        let mut open: HashMap<&Path, Vec<&Path>> = HashMap::new();
        for e in &tree.expanded {
            if let Some(parent) = e.parent() {
                open.entry(parent).or_default().push(e);
            }
        }
        Layout { tree, row, y: TOP, root: 0, blocks: Vec::new(), open, missing: Vec::new(), find, found: None }
    }

    fn push(&mut self, what: What, height: f32, n: usize) {
        self.blocks.push(Block { y: self.y, line: height, n, what, root: self.root });
        self.y += (height + GAP) * n as f32;
    }

    /// A line of the first level.
    fn top(&mut self, what: What) {
        self.root += 1;
        self.push(what, self.row, 1);
    }

    fn separator(&mut self) {
        self.push(What::Separator, SEPARATOR, 1);
    }

    /// Sub-folders of `path`, if it is open.
    fn children(&mut self, path: &Path, depth: usize) {
        if depth > MAX_DEPTH || !self.tree.expanded.contains(path) {
            return;
        }
        let Some(dirs) = self.tree.children.get(path).cloned() else {
            self.missing.push(path.to_path_buf());
            self.push(What::Waiting { depth }, WAITING, 1);
            return;
        };
        // Same parent: the names are enough (C:/a and C:\a are the same).
        let index = |p: &Path| dirs.iter().position(|d| d.file_name() == p.file_name());
        let find = self.find.filter(|f| self.found.is_none() && f.parent() == Some(path)).and_then(index);
        let mut open: Vec<usize> = self.open.get(path).into_iter().flatten().filter_map(|p| index(p)).collect();
        open.sort_unstable();
        let mut from = 0;
        for end in open.into_iter().map(|i| i + 1).chain([dirs.len()]) {
            if let Some(i) = find.filter(|i| (from..end).contains(i)) {
                self.found = Some(self.y + (i - from) as f32 * (self.row + GAP));
            }
            if end > from {
                self.push(What::Dirs { dirs: dirs.clone(), from, depth }, self.row, end - from);
                self.children(&dirs[end - 1], depth + 1);
            }
            from = end;
        }
    }
}

fn row_height(app: &Shell) -> f32 {
    if app.s.compact {
        28.0
    } else {
        32.0
    }
}

fn layout(app: &Shell) -> Layout<'_> {
    let current = if app.tree.reveal { app.tab().loc.path() } else { None };
    let mut l = Layout::new(&app.tree, row_height(app), current);
    if app.s.fav_bar && !app.s.favorites.is_empty() {
        for (i, f) in app.s.favorites.iter().enumerate() {
            l.top(What::Favorite(i));
            if app.tree.expanded.contains(&f.path) && is_dir(&f.path) {
                l.children(&f.path, 1);
            }
        }
        l.separator();
    }
    l.top(What::Home);
    l.top(What::Gallery);
    l.separator();
    for (i, pin) in app.pins.iter().enumerate() {
        l.top(What::Pin(i));
        l.children(pin, 1);
    }
    if !app.pins.is_empty() {
        l.separator();
    }
    l.top(What::ThisPc);
    if app.tree.this_pc_expanded {
        for d in app.visible_drives() {
            if l.found.is_none() && l.find == Some(d.path.as_path()) {
                l.found = Some(l.y);
            }
            let path = d.path.clone();
            l.top(What::Drive(d));
            l.children(&path, 2);
        }
    }
    l.separator();
    l.top(What::Bin);
    l
}

/// Whether a favorite is a folder: checked in the background (it can be on a
/// dead share).
fn is_dir(path: &Path) -> bool {
    match probe::kind(path) {
        Some(Kind::Dir) => true,
        Some(Kind::File) => false,
        Some(Kind::Missing) | None => path.extension().is_none(),
    }
}

pub fn render(app: &mut Shell, window: &mut Window, cx: &mut Context<Shell>) -> AnyElement {
    if !cx.has_active_drag() {
        app.ui_nav.over = None;
    }
    if !matches!(app.dialog, Some(Dialog::EditFavorite(_))) {
        app.ui_nav.fav_name = None;
    }
    let l = layout(app);
    let (blocks, missing, found) = (l.blocks, l.missing, l.found);
    let height = l.y + BOTTOM;
    for p in missing {
        app.request_tree(&p);
    }

    let scale = theme::scale();
    let scroll = app.ui_nav.scroll.clone();
    let view = f32::from(scroll.bounds().size.height) / scale;
    let mut top = -f32::from(scroll.offset().y) / scale;
    if let Some(y) = found {
        if view > 0.0 {
            app.tree.reveal = false;
            top = y + (row_height(app) - view) / 2.0;
        } else {
            // Not laid out yet.
            crate::events::request_repaint();
        }
    }
    top = top.min(height - view).max(0.0);
    if found.is_some() {
        scroll.set_offset(gpui_kit::point(gpui_kit::px(0.0), -u(top)));
    }
    // At most the height of the window is visible.
    let end = top + f32::from(window.viewport_size().height) / scale;

    let mut lines = div().flex_none().relative().w_full().h(u(height));
    for b in &blocks {
        let pitch = b.line + GAP;
        let first = ((top - b.y) / pitch).floor().max(0.0) as usize;
        for k in first..b.n {
            let y = b.y + k as f32 * pitch;
            if y > end {
                break;
            }
            lines = lines.child(div().absolute().left_0().right_0().top(u(y)).h(u(b.line)).child(line(app, b, k, cx)));
        }
    }
    div()
        .relative()
        .size_full()
        .bg(app.pal.bg)
        .child(div().id("nav").size_full().overflow_y_scroll().track_scroll(&scroll).child(lines))
        .vertical_scrollbar(&scroll)
        .into_any_element()
}

// ---------------------------------------------------------------------------
// Lines

struct Row {
    id: SharedString,
    depth: usize,
    icon: Icon,
    color: Hsla,
    label: SharedString,
    loc: Location,
    /// Arrow: `Some(open)`.
    expandable: Option<bool>,
    kind: RowKind,
}

enum RowKind {
    Place,
    /// Index in the pinned folders.
    Pin(usize),
    /// Index in the favorites, and the file to open when it is not a place.
    Favorite(usize, Option<PathBuf>),
}

fn line(app: &Shell, b: &Block, k: usize, cx: &mut Context<Shell>) -> AnyElement {
    let p = app.pal;
    let place = |id: &'static str, i: Icon, color: Hsla, label: &str, loc: Location| Row {
        id: id.into(),
        depth: 0,
        icon: icons::filled(i),
        color,
        label: label.to_string().into(),
        loc,
        expandable: None,
        kind: RowKind::Place,
    };
    // Unique: a folder can be shown in several branches.
    let id = |path: &Path| SharedString::from(format!("{}:{}", b.root, path.to_string_lossy()));
    let arrow = |path: &Path| {
        let empty = app.tree.children.get(path).is_some_and(|c| c.is_empty());
        (!empty).then(|| app.tree.expanded.contains(path))
    };
    let folder = |path: &Path| match crate::fs::known::kind_of(path) {
        Some(k) => (icons::known_icon(k), icons::known_color(k, &p)),
        None => (icons::filled(icons::ICON_FOLDER), p.folder),
    };
    let r = match &b.what {
        What::Separator => return div().size_full().px(u(16.0)).flex().items_center().child(widgets::hsep()).into_any_element(),
        What::Waiting { depth } => {
            let x = 16.0 + *depth as f32 * 16.0 + 28.0;
            return div().size_full().pl(u(x)).flex().items_center().text_size(u(12.0)).text_color(p.on_surface_variant).child("…").into_any_element();
        }
        What::Home => place("home", icons::ICON_HOME, p.primary, t("Home"), Location::Home),
        What::Gallery => place("gallery", icons::ICON_PHOTO_LIBRARY, p.tertiary, t("Gallery"), Location::Gallery),
        What::Bin => place("bin", icons::ICON_DELETE, p.on_surface_variant, t("Recycle Bin"), Location::RecycleBin),
        What::ThisPc => Row {
            expandable: Some(app.tree.this_pc_expanded),
            ..place("this-pc", icons::ICON_COMPUTER, p.primary, t("This PC"), Location::ThisPc)
        },
        What::Favorite(i) => {
            let Some(f) = app.s.favorites.get(*i) else { return div().into_any_element() };
            let dir = is_dir(&f.path);
            let archive = !dir && crate::archive::is_archive(&f.path);
            let file = (!dir && !archive).then(|| f.path.clone());
            Row {
                id: id(&f.path),
                depth: 0,
                icon: crate::ui::favbar::icon_by_name(&f.icon),
                color: theme::rgb(f.color[0], f.color[1], f.color[2]),
                label: f.label.clone().into(),
                loc: if archive { Location::Archive { archive: f.path.clone(), inner: String::new() } } else { Location::Folder(f.path.clone()) },
                expandable: if dir { arrow(&f.path) } else { None },
                kind: RowKind::Favorite(*i, file),
            }
        }
        What::Pin(i) => {
            let Some(path) = app.pins.get(*i) else { return div().into_any_element() };
            let (icon, color) = folder(path);
            Row {
                id: id(path),
                depth: 0,
                icon,
                color,
                label: folder_name(path).into(),
                loc: Location::Folder(path.clone()),
                expandable: arrow(path),
                kind: RowKind::Pin(*i),
            }
        }
        What::Drive(d) => Row {
            id: id(&d.path),
            depth: 1,
            icon: icons::drive_icon(d.kind),
            color: p.on_surface_variant,
            label: d.display_name().into(),
            loc: Location::Folder(d.path.clone()),
            expandable: Some(app.tree.expanded.contains(&d.path)),
            kind: RowKind::Place,
        },
        What::Dirs { dirs, from, depth } => {
            let Some(path) = dirs.get(from + k) else { return div().into_any_element() };
            let (icon, color) = folder(path);
            Row {
                id: id(path),
                depth: *depth,
                icon,
                color,
                label: util::file_name_of(path).into(),
                loc: Location::Folder(path.clone()),
                expandable: arrow(path),
                kind: RowKind::Place,
            }
        }
    };
    row(app, r, cx)
}

/// Localized name of a known folder, else its name.
pub fn folder_name(path: &Path) -> String {
    crate::fs::known::display_name_for(path).unwrap_or_else(|| util::file_name_of(path))
}

const ROW: &str = "nav-row";

fn row(app: &Shell, r: Row, cx: &mut Context<Shell>) -> AnyElement {
    let p = app.pal;
    let is_file = matches!(r.kind, RowKind::Favorite(_, Some(_)));
    let current = !is_file && app.tab().loc.search_root() == &r.loc;
    let fg = if current { p.on_secondary_container } else { p.on_surface };
    // Shown at the right end under the pointer.
    let badge = match r.kind {
        RowKind::Place => None,
        RowKind::Pin(_) => Some((icons::outlined(icons::ICON_PUSH_PIN), 15.0)),
        RowKind::Favorite(..) => Some((icons::filled(icons::ICON_STAR), 14.0)),
    };
    let mut chevron = div().id("arrow").group("nav-arrow").flex_none().size(u(20.0)).flex().items_center().justify_center();
    if let Some(open) = r.expandable {
        let glyph = if open { icons::ICON_KEYBOARD_ARROW_DOWN } else { icons::ICON_CHEVRON_RIGHT };
        let loc = r.loc.clone();
        chevron = chevron
            .child(icon(glyph, 18.0, p.on_surface_variant).group_hover("nav-arrow", |s| s.text_color(p.on_surface)))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(move |app, _, _, cx| {
                cx.stop_propagation();
                match &loc {
                    Location::Folder(path) => app.run(Cmd::ExpandTree(path.clone()), cx),
                    _ => {
                        app.tree.this_pc_expanded = !app.tree.this_pc_expanded;
                        cx.notify();
                    }
                }
            }));
    }
    let pill = div()
        .size_full()
        .rounded(u(16.0))
        .flex()
        .items_center()
        .pl(u(10.0 + r.depth as f32 * 16.0))
        .pr(u(if badge.is_some() { 6.5 } else { 8.0 }))
        .when(current, |d| d.bg(p.secondary_container))
        .when(!current, |d| d.group_hover(ROW, |s| s.bg(p.hover())))
        .when(!is_file && matches!(r.loc, Location::Folder(_)), |d| {
            d.group_drag_over::<DragPayload>(ROW, |s| s.bg(p.primary_container)).group_drag_over::<ExternalPaths>(ROW, |s| s.bg(p.primary_container))
        })
        .child(chevron)
        .child(div().flex_none().pl(u(2.5)).child(icon(r.icon, 19.0, r.color)))
        .child(
            widgets::elided(r.label.clone())
                .flex_1()
                .pl(u(6.5))
                .text_size(u(13.0))
                .text_color(fg)
                .when(current, |d| d.font_weight(SEMIBOLD)),
        )
        .children(badge.map(|(i, size)| div().flex_none().pl(u(4.0)).invisible().group_hover(ROW, |s| s.visible()).child(icon(i, size, p.on_surface_variant))));

    let open_folder = match &r.loc {
        Location::Folder(path) if r.expandable.is_some() => Some(path.clone()),
        _ => None,
    };
    let el = div().id(r.id).group(ROW).relative().size_full().px(u(8.0)).child(pill);
    let el = match &r.kind {
        RowKind::Favorite(_, Some(file)) => {
            let file = file.clone();
            // Once for a double click.
            el.on_click(cx.listener(move |app, ev: &ClickEvent, _, cx| {
                if ev.click_count() < 2 {
                    app.run(Cmd::OpenPath(file.clone()), cx)
                }
            }))
        }
        _ => {
            let (loc, middle) = (r.loc.clone(), r.loc.clone());
            el.on_click(cx.listener(move |app, ev: &ClickEvent, _, cx| {
                if loc == Location::ThisPc {
                    // A second click closes it.
                    let here = app.tab().loc == Location::ThisPc;
                    app.tree.this_pc_expanded = !here || !app.tree.this_pc_expanded;
                    if here {
                        cx.notify();
                        return;
                    }
                }
                app.run(Cmd::Navigate(loc.clone()), cx);
                if let (2, Some(path)) = (ev.click_count(), &open_folder) {
                    app.run(Cmd::ExpandTree(path.clone()), cx);
                }
            }))
            .on_aux_click(cx.listener(move |app, ev: &ClickEvent, _, cx| {
                if ev.is_middle_click() {
                    app.run(Cmd::NewTab(Some(middle.clone())), cx);
                }
            }))
        }
    };
    let el = match (&r.loc, is_file) {
        (Location::Folder(dest), false) => accept_files(el, dest.clone(), cx),
        _ => el,
    };
    match r.kind {
        RowKind::Place | RowKind::Pin(_) => {
            let pinned = matches!(r.kind, RowKind::Pin(_));
            let loc = r.loc;
            let el = on_menu(el, 240.0, cx, move |app| place_menu(app, &loc, pinned));
            match r.kind {
                RowKind::Pin(i) => reorder(el, app, PinDrag { index: i, name: r.label.to_string() }, false, cx).into_any_element(),
                _ => el.into_any_element(),
            }
        }
        RowKind::Favorite(i, file) => {
            let loc = r.loc;
            let el = on_menu(el, 240.0, cx, move |app| favorite_menu(app, i, file.as_deref(), &loc));
            reorder(el, app, FavoriteDrag { index: i, name: r.label.to_string() }, false, cx).into_any_element()
        }
    }
}

/// Opens a context menu on a right click.
pub fn on_menu(el: Stateful<Div>, width: f32, cx: &mut Context<Shell>, build: impl Fn(&Shell) -> Vec<Entry> + Clone + 'static) -> Stateful<Div> {
    el.on_mouse_down(
        MouseButton::Right,
        cx.listener(move |app, ev: &MouseDownEvent, _, cx| {
            let build = build.clone();
            menu::open(app, ev.position, width, move |app, _| build(app));
            cx.stop_propagation();
            cx.notify();
        }),
    )
}

/// Line of a menu running a command.
pub fn item(i: Icon, label: &str, cmd: Cmd) -> Entry {
    Entry::cmd(Some(i), label.to_string(), None, true, cmd)
}

fn place_menu(app: &Shell, loc: &Location, pinned: bool) -> Vec<Entry> {
    let mut m = vec![
        item(icons::ICON_OPEN_IN_NEW, t("Open"), Cmd::Navigate(loc.clone())),
        item(icons::ICON_TAB, t("Open in new tab"), Cmd::NewTab(Some(loc.clone()))),
    ];
    if let Location::Folder(path) = loc {
        let path = || path.clone();
        m.push(item(icons::ICON_WEB_ASSET, t("Open in new window"), Cmd::NewWindow(Some(path()))));
        m.push(Entry::Sep);
        if pinned || app.pins.iter().any(|x| util::paths_equal(x, &path())) {
            m.push(item(icons::ICON_PUSH_PIN, t("Unpin from Quick access"), Cmd::Unpin(path())));
        } else {
            m.push(item(icons::ICON_PUSH_PIN, t("Pin to Quick access"), Cmd::Pin(path())));
        }
        let paste_ok = app.clip.is_some() || app.clipboard_has_files;
        m.push(Entry::cmd(Some(icons::ICON_CONTENT_PASTE), t("Paste"), None, paste_ok, Cmd::PasteInto(path())));
        m.push(item(icons::ICON_TERMINAL, t("Open in Terminal"), Cmd::OpenTerminal(path())));
        m.push(item(icons::ICON_STAR, t("Add to favorites"), Cmd::AddFavorite(path())));
        m.push(item(icons::ICON_MANAGE_SEARCH, t("Index this folder"), Cmd::IndexFolders(vec![path()])));
        m.push(Entry::Sep);
        m.push(item(icons::ICON_INFO, t("Properties"), Cmd::Properties(vec![path()])));
    } else if *loc == Location::RecycleBin {
        m.push(Entry::Sep);
        m.push(item(icons::ICON_DELETE_FOREVER, t("Empty Recycle Bin"), Cmd::EmptyTrash));
    }
    m
}

fn favorite_menu(app: &Shell, i: usize, file: Option<&Path>, loc: &Location) -> Vec<Entry> {
    let n = app.s.favorites.len();
    let Some(path) = app.s.favorites.get(i).map(|f| f.path.clone()) else { return Vec::new() };
    let mut m = Vec::new();
    match file {
        Some(f) => {
            m.push(item(icons::ICON_OPEN_IN_NEW, t("Open"), Cmd::OpenPath(f.to_path_buf())));
            m.push(item(icons::ICON_FOLDER_OPEN, t("Open file location"), Cmd::OpenLocation(path.clone())));
        }
        None => {
            m.push(item(icons::ICON_OPEN_IN_NEW, t("Open"), Cmd::Navigate(loc.clone())));
            m.push(item(icons::ICON_TAB, t("Open in new tab"), Cmd::NewTab(Some(loc.clone()))));
        }
    }
    m.push(Entry::Sep);
    m.push(Entry::act(Mark::Icon(icons::ICON_PALETTE), t("Customize..."), None, true, move |app, _, cx| {
        app.dialog = Some(Dialog::EditFavorite(i));
        cx.notify();
    }));
    let mut step = |ic, label: &str, enabled, to| m.push(Entry::act(Mark::Icon(ic), label.to_string(), None, enabled, move |app, _, cx| FavoriteDrag::apply(app, i, to, cx)));
    step(icons::ICON_ARROW_UPWARD, t("Move up"), i > 0, i.saturating_sub(1));
    step(icons::ICON_ARROW_DOWNWARD, t("Move down"), i + 1 < n, i + 2);
    m.push(Entry::Sep);
    m.push(item(icons::ICON_DELETE, t("Remove from favorites"), Cmd::RemoveFavorite(i)));
    m.push(item(icons::ICON_INFO, t("Properties"), Cmd::Properties(vec![path])));
    m
}

// ---------------------------------------------------------------------------
// Files dropped on a folder

/// Files dropped on `el` (from this window or another application) are moved
/// to `dest`, or copied to another volume. Ctrl: copy, Shift: move.
pub fn accept_files(el: Stateful<Div>, dest: PathBuf, cx: &mut Context<Shell>) -> Stateful<Div> {
    let other = dest.clone();
    el.on_drop(cx.listener(move |app, files: &DragPayload, window, cx| drop_files(app, files.paths.clone(), &dest, window, cx)))
        .on_drop(cx.listener(move |app, files: &ExternalPaths, window, cx| drop_files(app, files.paths().to_vec(), &other, window, cx)))
}

fn drop_files(app: &mut Shell, paths: Vec<PathBuf>, dest: &Path, window: &Window, cx: &mut Context<Shell>) {
    let m = window.modifiers();
    let copy = !m.shift && (m.secondary(cx) || !crate::ui::content::same_volume(&paths, dest));
    app.run(Cmd::Drop { paths, dest: dest.to_path_buf(), copy }, cx);
}

// ---------------------------------------------------------------------------
// Pinned folders and favorites reordered by dragging

/// The line showing where the dragged item will go: before or after the item
/// `index` of a list.
#[derive(Clone, Copy, PartialEq)]
struct Over {
    list: (&'static str, bool),
    index: usize,
    after: bool,
}

/// Item of a list reordered by dragging.
pub trait Reorder: Clone + 'static {
    const LIST: &'static str;
    fn index(&self) -> usize;
    fn name(&self) -> &str;
    fn icon() -> Icon;
    /// The item at `from` goes before index `to`.
    fn apply(app: &mut Shell, from: usize, to: usize, cx: &mut Context<Shell>);
}

impl Reorder for PinDrag {
    const LIST: &'static str = "pins";
    fn index(&self) -> usize {
        self.index
    }
    fn name(&self) -> &str {
        &self.name
    }
    fn icon() -> Icon {
        icons::ICON_PUSH_PIN
    }
    fn apply(app: &mut Shell, from: usize, to: usize, cx: &mut Context<Shell>) {
        app.run(Cmd::MovePin { from, to }, cx);
    }
}

#[derive(Clone)]
struct FavoriteDrag {
    index: usize,
    name: String,
}

impl Reorder for FavoriteDrag {
    const LIST: &'static str = "favorites";
    fn index(&self) -> usize {
        self.index
    }
    fn name(&self) -> &str {
        &self.name
    }
    fn icon() -> Icon {
        icons::ICON_STAR
    }
    fn apply(app: &mut Shell, from: usize, to: usize, cx: &mut Context<Shell>) {
        move_before(&mut app.s.favorites, from, to);
        app.mark_settings_dirty();
        cx.notify();
    }
}

/// Moves the item at `from` before the one at `to` (`len`: at the end).
fn move_before<T>(v: &mut Vec<T>, from: usize, to: usize) {
    if from < v.len() {
        let x = v.remove(from);
        let to = if to > from { to - 1 } else { to }.min(v.len());
        v.insert(to, x);
    }
}

/// Whether putting the item `from` before or after the item `i` changes
/// something.
fn moves(from: usize, i: usize, after: bool) -> bool {
    let to = i + after as usize;
    to != from && to != from + 1
}

/// Makes `el` movable in its list, with a line showing where it will go.
/// `cards`: laid out in a grid (before / after = left / right half).
pub fn reorder<R: Reorder>(el: Stateful<Div>, app: &Shell, drag: R, cards: bool, cx: &mut Context<Shell>) -> Stateful<Div> {
    let p = app.pal;
    let index = drag.index();
    let list = (R::LIST, cards);
    let mark = app.ui_nav.over.filter(|o| o.list == list && o.index == index).map(|o| {
        let d = div().absolute().bg(p.primary);
        match (cards, o.after) {
            (true, true) => d.top_0().bottom_0().w(u(3.0)).right(u(-6.5)),
            (true, false) => d.top_0().bottom_0().w(u(3.0)).left(u(-6.5)),
            (false, true) => d.left(u(10.0)).right(u(10.0)).h(u(3.0)).bottom(u(-1.5)),
            (false, false) => d.left(u(10.0)).right(u(10.0)).h(u(3.0)).top(u(-1.5)),
        }
    });
    el.on_drag(drag, |drag, offset, _, cx| {
        let ghost = Ghost { name: drag.name().to_string().into(), icon: R::icon(), offset };
        cx.new(|_| ghost)
    })
    .on_drag_move(cx.listener(move |app, ev: &DragMoveEvent<R>, _, cx| {
        let (at, c) = (ev.event.position, ev.bounds.center());
        let after = if cards { at.x > c.x } else { at.y > c.y };
        let over = (ev.bounds.contains(&at) && moves(ev.drag(cx).index(), index, after)).then_some(Over { list, index, after });
        let old = app.ui_nav.over;
        if over != old && (over.is_some() || old.is_some_and(|o| o.list == list && o.index == index)) {
            app.ui_nav.over = over;
            cx.notify();
        }
    }))
    .on_drop(cx.listener(move |app, drag: &R, _, cx| {
        let over = app.ui_nav.over.take();
        if let Some(o) = over.filter(|o| o.list == list && o.index == index) {
            R::apply(app, drag.index(), index + o.after as usize, cx);
        }
        cx.notify();
    }))
    .children(mark)
}

/// What follows the pointer while an item is moved.
struct Ghost {
    name: SharedString,
    icon: Icon,
    offset: Point<Pixels>,
}

impl Render for Ghost {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let p = widgets::pal();
        div().pl(self.offset.x + u(14.0)).pt(self.offset.y + u(14.0)).child(
            div()
                .h(u(32.0))
                .pl(u(10.0))
                .pr(u(12.0))
                .flex()
                .items_center()
                .gap(u(6.0))
                .rounded(u(12.0))
                .bg(p.primary_container)
                .shadow(theme::popup_shadow())
                .text_size(u(12.5))
                .text_color(p.on_primary_container)
                .child(icon(icons::filled(self.icon), 16.0, p.on_primary_container))
                .child(self.name.clone()),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tree(open: &[&str], children: &[(&str, &[&str])]) -> NavTree {
        NavTree {
            expanded: open.iter().map(PathBuf::from).collect(),
            children: children.iter().map(|(p, c)| (PathBuf::from(p), Arc::new(c.iter().map(|n| Path::new(p).join(n)).collect()))).collect(),
            ..Default::default()
        }
    }

    fn shown(l: &Layout) -> Vec<String> {
        let mut out = Vec::new();
        for b in &l.blocks {
            match &b.what {
                What::Dirs { dirs, from, depth } => out.extend(dirs[*from..from + b.n].iter().map(|d| format!("{depth} {}", d.display()).replace('\\', "/"))),
                What::Waiting { depth } => out.push(format!("{depth} …")),
                _ => {}
            }
        }
        out
    }

    #[test]
    fn open_folders_are_nested() {
        let t = tree(&["/a", "/a/y", "/a/z", "/other/k"], &[("/a", &["x", "y", "z"]), ("/a/y", &["1", "2"])]);
        let mut l = Layout::new(&t, 32.0, Some(Path::new("/a/z")));
        l.children(Path::new("/a"), 1);
        assert_eq!(shown(&l), ["1 /a/x", "1 /a/y", "2 /a/y/1", "2 /a/y/2", "1 /a/z", "2 …"]);
        assert_eq!(l.missing, [PathBuf::from("/a/z")]);
        // Four lines above it.
        assert_eq!(l.found, Some(TOP + 4.0 * 33.0));
        assert_eq!(l.y, TOP + 5.0 * 33.0 + 27.0);
    }

    #[test]
    fn closed_folders_show_nothing() {
        let t = tree(&["/a/y"], &[("/a", &["x", "y"])]);
        let mut l = Layout::new(&t, 32.0, None);
        l.children(Path::new("/a"), 1);
        assert!(l.blocks.is_empty() && l.missing.is_empty());
    }

    #[test]
    fn reordering() {
        assert!(!moves(1, 1, false) && !moves(1, 1, true) && !moves(1, 0, true) && !moves(1, 2, false));
        assert!(moves(1, 0, false) && moves(1, 2, true));
        let mut v = vec!['a', 'b', 'c'];
        move_before(&mut v, 0, 3);
        assert_eq!(v, ['b', 'c', 'a']);
        move_before(&mut v, 2, 0);
        assert_eq!(v, ['a', 'b', 'c']);
        move_before(&mut v, 0, 2);
        assert_eq!(v, ['b', 'a', 'c']);
    }
}
