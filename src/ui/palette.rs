//! Ctrl+K quick search, VS Code style: a floating box that searches
//! everything at once (search index, places, favorites, current folder,
//! recent files) and runs commands with a `>` prefix.

use crate::app::{Shell, Cmd, Dialog};
use crate::events::{emit, AppEvent};
use crate::i18n::t;
use crate::model::{FileEntry, Location, ViewMode};
use crate::settings::ThemePref;
use crate::ui::icons::{self, Icon};
use crate::ui::theme;
use crate::util;
use gpui_kit::{AnyElement, Context, Hsla, KeyDownEvent, Window};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Receiver id of the background whole-PC search (not a tab).
pub const PALETTE_TAB: u64 = u64::MAX;
/// Typing pause before the whole-PC walk starts.
const PC_DEBOUNCE: Duration = Duration::from_millis(350);
const PC_SHOWN: usize = 60;

#[derive(Clone)]
pub enum Action {
    Navigate(Location),
    Open(PathBuf),
    Search(String),
    Command(PCmd),
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum PCmd {
    NewTab,
    CloseTab,
    NewWindow,
    NewFolder,
    Refresh,
    Undo,
    SelectAll,
    ToggleHidden,
    ToggleExtensions,
    TogglePreview,
    ToggleDetails,
    ToggleNav,
    ToggleFavBar,
    ThemeLight,
    ThemeDark,
    ThemeSystem,
    View(ViewMode),
    Options,
    Shortcuts,
    EmptyTrash,
    RebuildIndex,
    FindInFolder,
    AddFavorite,
    CheckUpdates,
}

#[derive(Clone)]
pub struct Item {
    pub icon: Icon,
    pub color: Option<Hsla>,
    pub title: String,
    pub subtitle: String,
    pub kind: &'static str,
    pub action: Action,
}

pub struct PaletteState {
    pub query: String,
    pub sel: usize,
    pub local: Vec<Item>,
    pub index: Vec<Item>,
    pub req: u64,
    pub built_for: Option<String>,
    pub focus: bool,
    pub scroll_to_sel: bool,
    /// Background walk of every drive (after the index results).
    pub pc: Vec<(u8, usize, Item)>,
    pub pc_keys: std::collections::HashSet<String>,
    pub pc_req: u64,
    pub pc_query: Option<String>,
    pub pc_cancel: Option<Arc<AtomicBool>>,
    pub pc_progress: Option<crate::deepsearch::Progress>,
    pub edited: Instant,
}

impl Default for PaletteState {
    fn default() -> Self {
        PaletteState {
            query: String::new(),
            sel: 0,
            local: Vec::new(),
            index: Vec::new(),
            req: 0,
            built_for: None,
            focus: false,
            scroll_to_sel: false,
            pc: Vec::new(),
            pc_keys: Default::default(),
            pc_req: 0,
            pc_query: None,
            pc_cancel: None,
            pc_progress: None,
            edited: Instant::now(),
        }
    }
}

impl Drop for PaletteState {
    fn drop(&mut self) {
        self.stop_pc();
    }
}

static REQ: AtomicU64 = AtomicU64::new(1);

impl PaletteState {
    pub fn items(&self) -> impl Iterator<Item = &Item> {
        self.local.iter().chain(self.index.iter()).chain(self.pc.iter().map(|(_, _, i)| i))
    }
    pub fn len(&self) -> usize {
        self.local.len() + self.index.len() + self.pc.len()
    }
    /// Cancels the background whole-PC search and forgets its results.
    fn stop_pc(&mut self) {
        if let Some(c) = self.pc_cancel.take() {
            c.store(true, Ordering::Relaxed);
        }
        self.pc.clear();
        self.pc_keys.clear();
        self.pc_progress = None;
        self.pc_query = None;
        self.pc_req = 0;
    }
}

/// Starts the whole-PC walk once the user paused typing (the index answered
/// instantly; this finds what the index doesn't cover).
fn maybe_start_pc(app: &mut Shell, cx: &mut Context<Shell>) {
    let show_hidden = app.s.show_hidden;
    let Some(ps) = app.palette.as_mut() else { return };
    let q = ps.query.trim().to_string();
    if q.chars().count() < 2 || q.starts_with('>') || ps.pc_query.as_deref() == Some(q.as_str()) {
        return;
    }
    let wait = PC_DEBOUNCE.saturating_sub(ps.edited.elapsed());
    if !wait.is_zero() {
        app.wake_after(wait, cx);
        return;
    }
    ps.stop_pc();
    let matcher = crate::search::Matcher::parse(&q);
    if matcher.is_empty() {
        return;
    }
    let req = REQ.fetch_add(1, Ordering::Relaxed);
    let cancel = Arc::new(AtomicBool::new(false));
    ps.pc_req = req;
    ps.pc_query = Some(q);
    ps.pc_cancel = Some(cancel.clone());
    let job = crate::deepsearch::Job {
        tab: PALETTE_TAB,
        req,
        roots: crate::deepsearch::whole_pc_roots(),
        // Already answered by the index.
        skip: crate::index::complete_roots(),
        show_hidden,
        system_dirs: crate::search::system_dirs_enabled(),
        light: true,
        max_results: 5000,
    };
    std::thread::Builder::new()
        .name("pc-search".into())
        .spawn(move || {
            crate::deepsearch::run(job, &matcher, None, &cancel);
        })
        .ok();
}

/// "Searching the whole PC… 12 340 folders · /path" (text, still running).
fn pc_status_text(ps: &PaletteState) -> Option<(String, bool)> {
    ps.pc_query.as_ref()?;
    let Some(pr) = &ps.pc_progress else {
        return Some((t("Searching the whole PC…").to_string(), true));
    };
    if pr.finished {
        return Some((
            format!(
                "{} · {} {} · {:.1} s",
                if pr.stopped { t("Whole PC search stopped") } else { t("Whole PC searched") },
                util::format_count(pr.dirs_done),
                t("folders"),
                pr.elapsed.as_secs_f32()
            ),
            false,
        ));
    }
    let cur = pr.current.first().cloned().unwrap_or_default();
    Some((
        format!(
            "{} {} {} · {} {} · {}",
            t("Searching the whole PC…"),
            util::format_count(pr.dirs_done),
            t("folders"),
            util::format_count(pr.matches),
            t("found"),
            cur
        ),
        true,
    ))
}

/// Ranking class like the index quick search: exact, prefix, word, substring.
fn rank(name: &str, first: &str) -> u8 {
    let ln = name.to_lowercase();
    if ln == first {
        0
    } else if ln.starts_with(first) {
        1
    } else if ln
        .match_indices(first)
        .any(|(p, _)| p > 0 && !ln.as_bytes()[p - 1].is_ascii_alphanumeric())
    {
        2
    } else {
        3
    }
}

/// Results of the background whole-PC search.
pub fn on_pc_results(app: &mut Shell, req: u64, entries: Vec<FileEntry>) {
    let Some(ps) = app.palette.as_ref() else { return };
    if ps.pc_req != req {
        return;
    }
    let first = ps.query.trim().to_lowercase().split_whitespace().next().unwrap_or("").to_string();
    let known: std::collections::HashSet<String> = ps
        .local
        .iter()
        .chain(ps.index.iter())
        .filter_map(|i| match &i.action {
            Action::Open(p) => Some(p.to_string_lossy().to_lowercase()),
            Action::Navigate(Location::Folder(p)) => Some(p.to_string_lossy().to_lowercase()),
            _ => None,
        })
        .collect();
    let new: Vec<(u8, usize, String, Item)> = entries
        .iter()
        .filter_map(|e| {
            let key = e.path.to_string_lossy().to_lowercase();
            (!known.contains(&key)).then(|| (rank(&e.name, &first), e.name.len(), key, entry_item(app, e, t("This PC"))))
        })
        .collect();
    let Some(ps) = app.palette.as_mut() else { return };
    for (class, len, key, item) in new {
        if ps.pc_keys.insert(key) {
            ps.pc.push((class, len, item));
        }
    }
    ps.pc.sort_by_key(|(c, l, _)| (*c, *l));
    ps.pc.truncate(PC_SHOWN);
}

pub fn on_pc_progress(app: &mut Shell, req: u64, progress: crate::deepsearch::Progress) {
    if let Some(ps) = app.palette.as_mut() {
        if ps.pc_req == req {
            ps.pc_progress = Some(progress);
        }
    }
}

pub fn open(app: &mut Shell, prefix: &str) {
    let mut ps = PaletteState::default();
    ps.query = prefix.to_string();
    ps.focus = true;
    app.palette = Some(ps);
}

/// Subsequence fuzzy score (higher is better), `None` if not matching.
fn fuzzy(query: &str, text: &str) -> Option<i32> {
    if query.is_empty() {
        return Some(0);
    }
    let tl = text.to_lowercase();
    if let Some(p) = tl.find(query) {
        return Some(1000 - p as i32 * 2 - tl.len() as i32);
    }
    let mut score = 0;
    let mut qi = query.chars().peekable();
    let mut prev_match = false;
    let mut prev_char = ' ';
    for c in tl.chars() {
        match qi.peek() {
            Some(&q) if q == c => {
                score += if prev_match { 8 } else { 2 };
                if !prev_char.is_alphanumeric() {
                    score += 10;
                }
                prev_match = true;
                qi.next();
            }
            _ => prev_match = false,
        }
        prev_char = c;
    }
    if qi.peek().is_none() {
        Some(score - tl.len() as i32)
    } else {
        None
    }
}

fn commands() -> Vec<(PCmd, Icon, &'static str, &'static str)> {
    let mut v = vec![
        (PCmd::NewTab, icons::ICON_ADD, t("New tab"), "Ctrl+T"),
        (PCmd::CloseTab, icons::ICON_CLOSE, t("Close tab"), "Ctrl+W"),
        (PCmd::NewWindow, icons::ICON_WEB_ASSET, t("Open in new window"), "Ctrl+N"),
        (PCmd::NewFolder, icons::ICON_CREATE_NEW_FOLDER, t("New folder"), "Ctrl+Shift+N"),
        (PCmd::FindInFolder, icons::ICON_FILTER_LIST, t("Find in this folder"), "Ctrl+F"),
        (PCmd::AddFavorite, icons::ICON_STAR, t("Add current folder to favorites"), ""),
        (PCmd::Refresh, icons::ICON_REFRESH, t("Refresh"), "F5"),
        (PCmd::Undo, icons::ICON_UNDO, t("Undo"), "Ctrl+Z"),
        (PCmd::SelectAll, icons::ICON_SELECT_ALL, t("Select all"), "Ctrl+A"),
        (PCmd::ToggleHidden, icons::ICON_VISIBILITY, t("Hidden items"), ""),
        (PCmd::ToggleExtensions, icons::ICON_TEXT_FIELDS, t("File name extensions"), ""),
        (PCmd::TogglePreview, icons::ICON_VERTICAL_SPLIT, t("Preview pane"), "Alt+P"),
        (PCmd::ToggleDetails, icons::ICON_INFO, t("Details pane"), "Alt+Shift+P"),
        (PCmd::ToggleNav, icons::ICON_VIEW_SIDEBAR, t("Navigation pane"), ""),
        (PCmd::ToggleFavBar, icons::ICON_STAR, t("Favorites bar"), ""),
        (PCmd::ThemeLight, icons::ICON_LIGHT_MODE, t("Light theme"), ""),
        (PCmd::ThemeDark, icons::ICON_DARK_MODE, t("Dark theme"), ""),
        (PCmd::ThemeSystem, icons::ICON_BRIGHTNESS_AUTO, t("System theme"), ""),
        (PCmd::Options, icons::ICON_TUNE, t("Options"), ""),
        (PCmd::CheckUpdates, icons::ICON_UPDATE, t("Check for updates"), ""),
        (PCmd::Shortcuts, icons::ICON_KEYBOARD, t("Keyboard shortcuts"), ""),
        (PCmd::EmptyTrash, icons::ICON_DELETE_FOREVER, t("Empty Recycle Bin"), ""),
        (PCmd::RebuildIndex, icons::ICON_MANAGE_SEARCH, t("Rebuild index"), ""),
    ];
    for (i, m) in ViewMode::ALL.iter().enumerate() {
        let sc: &'static str = ["Ctrl+Shift+1", "Ctrl+Shift+2", "Ctrl+Shift+3", "Ctrl+Shift+4", "Ctrl+Shift+5", "Ctrl+Shift+6", "Ctrl+Shift+7", "Ctrl+Shift+8"][i];
        v.push((PCmd::View(*m), crate::ui::menus::view_icon(*m), m.label(), sc));
    }
    v
}

/// Places that can be jumped to: special locations, known folders, pins,
/// favorites and drives.
fn places(app: &Shell) -> Vec<Item> {
    let p = app.pal;
    let mut v = vec![
        Item { icon: icons::filled(icons::ICON_HOME), color: Some(p.primary), title: t("Home").into(), subtitle: String::new(), kind: t("Location"), action: Action::Navigate(Location::Home) },
        Item { icon: icons::filled(icons::ICON_PHOTO_LIBRARY), color: Some(p.tertiary), title: t("Gallery").into(), subtitle: String::new(), kind: t("Location"), action: Action::Navigate(Location::Gallery) },
        Item { icon: icons::filled(icons::ICON_COMPUTER), color: Some(p.primary), title: t("This PC").into(), subtitle: String::new(), kind: t("Location"), action: Action::Navigate(Location::ThisPc) },
        Item { icon: icons::filled(icons::ICON_DELETE), color: None, title: t("Recycle Bin").into(), subtitle: String::new(), kind: t("Location"), action: Action::Navigate(Location::RecycleBin) },
    ];
    for f in &app.s.favorites {
        v.push(Item {
            icon: crate::ui::favbar::icon_by_name(&f.icon),
            color: Some(theme::rgb(f.color[0], f.color[1], f.color[2])),
            title: f.label.clone(),
            subtitle: f.path.to_string_lossy().into_owned(),
            kind: t("Favorite"),
            action: Action::Open(f.path.clone()),
        });
    }
    let mut seen: Vec<PathBuf> = app.s.favorites.iter().map(|f| f.path.clone()).collect();
    for k in crate::fs::known::known_folders() {
        if !seen.contains(&k.path) {
            seen.push(k.path.clone());
            v.push(Item {
                icon: icons::known_icon(k.kind),
                color: Some(icons::known_color(k.kind, &p)),
                title: k.kind.label().to_string(),
                subtitle: k.path.to_string_lossy().into_owned(),
                kind: t("Folder"),
                action: Action::Navigate(Location::Folder(k.path.clone())),
            });
        }
    }
    for pin in &app.pins {
        if !seen.contains(pin) {
            seen.push(pin.clone());
            v.push(Item {
                icon: icons::filled(icons::ICON_FOLDER),
                color: Some(p.folder),
                title: util::file_name_of(pin),
                subtitle: pin.to_string_lossy().into_owned(),
                kind: t("Pinned"),
                action: Action::Navigate(Location::Folder(pin.clone())),
            });
        }
    }
    for d in &app.drives {
        v.push(Item {
            icon: icons::drive_icon(d.kind),
            color: Some(p.on_surface_variant),
            title: d.display_name(),
            subtitle: d.path.to_string_lossy().into_owned(),
            kind: t("Drive"),
            action: Action::Navigate(Location::Folder(d.path.clone())),
        });
    }
    v
}

fn entry_item(app: &Shell, e: &FileEntry, kind: &'static str) -> Item {
    let (icon, color) = icons::for_entry(e, &app.pal);
    let sub = e
        .extra
        .as_ref()
        .map(|x| x.location.clone())
        .filter(|s| !s.is_empty())
        .or_else(|| e.path.parent().map(|p| p.to_string_lossy().into_owned()))
        .unwrap_or_default();
    Item {
        icon,
        color: Some(color),
        title: e.name.to_string(),
        subtitle: sub,
        kind,
        action: Action::Open(e.path.clone()),
    }
}

/// Recomputes the local results and starts the asynchronous index search.
fn rebuild(app: &mut Shell) {
    let Some(ps) = app.palette.as_ref() else { return };
    let query = ps.query.clone();
    let q = query.trim().to_lowercase();
    let mut local: Vec<Item> = Vec::new();
    let mut typed_path: Option<PathBuf> = None;

    if let Some(cq) = q.strip_prefix('>') {
        let cq = cq.trim();
        let mut cmds: Vec<(i32, Item)> = commands()
            .into_iter()
            .filter_map(|(c, icon, label, sc)| {
                fuzzy(cq, label).map(|s| {
                    (s, Item {
                        icon,
                        color: None,
                        title: label.to_string(),
                        subtitle: sc.to_string(),
                        kind: t("Command"),
                        action: Action::Command(c),
                    })
                })
            })
            .collect();
        cmds.sort_by_key(|c| std::cmp::Reverse(c.0));
        local.extend(cmds.into_iter().map(|(_, i)| i));
    } else if q.is_empty() && app.s.show_recent {
        for r in app.recent.iter().take(8) {
            let path = PathBuf::from(&r.path);
            let e = FileEntry {
                name: util::file_name_of(&path).into_boxed_str(),
                ext: util::ext_of(&r.path).into_boxed_str(),
                path,
                is_dir: r.is_dir,
                size: 0,
                modified: r.ts,
                created: r.ts,
                attrs: 0,
                extra: None,
            };
            local.push(entry_item(app, &e, t("Recent")));
        }
        local.extend(places(app).into_iter().take(14));
    } else {
        // A typed path?
        let looks_like_path = q.contains('\\') || q.contains('/') || q.starts_with('~') || q.starts_with('%') || (q.len() >= 2 && q.as_bytes()[1] == b':');
        if looks_like_path {
            let path = util::expand_user_path(query.trim());
            typed_path = Some(path);
        }
        // Deep search in the current folder.
        if matches!(app.tab().loc.search_root(), Location::Folder(_)) {
            local.push(Item {
                icon: icons::ICON_MANAGE_SEARCH,
                color: Some(app.pal.primary),
                title: format!("{} \u{ab} {} \u{bb}", t("Search for"), query.trim()),
                subtitle: format!("{} {}", t("in"), app.tab().loc.search_root().title()),
                kind: t("Search"),
                action: Action::Search(query.trim().to_string()),
            });
        }
        let mut pl: Vec<(i32, Item)> = places(app)
            .into_iter()
            .filter_map(|i| fuzzy(&q, &i.title).map(|s| (s, i)))
            .collect();
        pl.sort_by_key(|c| std::cmp::Reverse(c.0));
        local.extend(pl.into_iter().take(6).map(|(_, i)| i));
        // Items of the current folder (instant, from memory).
        let tab = app.tab();
        let mut here: Vec<(usize, &FileEntry)> = tab
            .view
            .iter()
            .map(|&i| &tab.entries[i as usize])
            .filter_map(|e| e.name.to_lowercase().find(&q).map(|p| (p, e)))
            .collect();
        here.sort_by_key(|(p, e)| (*p, e.name.len()));
        let here: Vec<Item> = here.into_iter().take(8).map(|(_, e)| entry_item(app, e, t("In this folder"))).collect();
        local.extend(here);
    }

    let ps = app.palette.as_mut().unwrap();
    ps.stop_pc();
    ps.edited = Instant::now();
    ps.local = local;
    ps.index.clear();
    ps.built_for = Some(query.clone());
    ps.sel = ps.sel.min(ps.len().saturating_sub(1));
    let req = REQ.fetch_add(1, Ordering::Relaxed);
    ps.req = req;
    // Checked in the background: a partial server name can take seconds to
    // fail, at each keystroke.
    if let Some(path) = typed_path {
        std::thread::Builder::new()
            .name("quick-path".into())
            .spawn(move || {
                if path.exists() {
                    emit(AppEvent::QuickPath { req, path });
                }
            })
            .ok();
    }
    if !q.is_empty() && !q.starts_with('>') {
        std::thread::Builder::new()
            .name("quick-search".into())
            .spawn(move || {
                let entries = crate::index::quick(&query, 40);
                emit(AppEvent::Quick { req, entries });
            })
            .ok();
    }
}

/// The typed path exists: "Go to" comes first.
pub fn on_path(app: &mut Shell, req: u64, path: PathBuf) {
    let color = app.pal.primary;
    let Some(ps) = app.palette.as_mut().filter(|ps| ps.req == req) else { return };
    ps.local.insert(
        0,
        Item {
            icon: icons::ICON_ARROW_FORWARD,
            color: Some(color),
            title: format!("{} {}", t("Go to"), path.display()),
            subtitle: String::new(),
            kind: t("Location"),
            action: Action::Open(path),
        },
    );
    if ps.sel > 0 {
        ps.sel += 1; // keep the item chosen with the arrows
    }
}

/// Receives index results for the current query.
pub fn on_results(app: &mut Shell, req: u64, entries: Vec<FileEntry>) {
    let Some(ps) = app.palette.as_ref() else { return };
    if ps.req != req {
        return;
    }
    let known: std::collections::HashSet<String> = ps
        .local
        .iter()
        .filter_map(|i| match &i.action {
            Action::Open(p) => Some(p.to_string_lossy().to_lowercase()),
            Action::Navigate(Location::Folder(p)) => Some(p.to_string_lossy().to_lowercase()),
            _ => None,
        })
        .collect();
    let items: Vec<Item> = entries
        .iter()
        .filter(|e| !known.contains(&e.path.to_string_lossy().to_lowercase()))
        .filter(|e| app.s.show_hidden || !e.is_hidden())
        .map(|e| entry_item(app, e, if e.is_dir { t("Folder") } else { t("File") }))
        .collect();
    if let Some(ps) = app.palette.as_mut() {
        ps.index = items;
    }
}

fn run(app: &mut Shell, item: &Item, alt: bool) {
    match item.action.clone() {
        Action::Navigate(loc) => app.cmds.push(Cmd::Navigate(loc)),
        Action::Open(p) => {
            if alt {
                app.cmds.push(Cmd::OpenLocation(p));
            } else {
                app.cmds.push(Cmd::OpenPath(p));
            }
        }
        Action::Search(q) => app.cmds.push(Cmd::Search(q)),
        Action::Command(c) => match c {
            PCmd::NewTab => app.cmds.push(Cmd::NewTab(None)),
            PCmd::CloseTab => app.cmds.push(Cmd::CloseTab(app.active)),
            PCmd::NewWindow => app.cmds.push(Cmd::NewWindow(app.tab().loc.path().map(|p| p.to_path_buf()))),
            PCmd::NewFolder => app.cmds.push(Cmd::NewFolder),
            PCmd::Refresh => app.cmds.push(Cmd::Refresh),
            PCmd::Undo => app.cmds.push(Cmd::Undo),
            PCmd::SelectAll => app.cmds.push(Cmd::SelectAll),
            PCmd::ToggleHidden => app.cmds.push(Cmd::ToggleHidden),
            PCmd::ToggleExtensions => app.cmds.push(Cmd::ToggleExtensions),
            PCmd::TogglePreview => app.cmds.push(Cmd::TogglePreview),
            PCmd::ToggleDetails => app.cmds.push(Cmd::ToggleDetails),
            PCmd::ToggleNav => app.cmds.push(Cmd::ToggleNavPane),
            PCmd::ToggleFavBar => app.cmds.push(Cmd::ToggleFavBar),
            PCmd::ThemeLight | PCmd::ThemeDark | PCmd::ThemeSystem => {
                app.s.theme = match c {
                    PCmd::ThemeLight => ThemePref::Light,
                    PCmd::ThemeDark => ThemePref::Dark,
                    _ => ThemePref::System,
                };
                app.force_theme_refresh();
                app.mark_settings_dirty();
            }
            PCmd::View(m) => app.cmds.push(Cmd::SetView(m)),
            PCmd::Options => app.cmds.push(Cmd::Options),
            PCmd::CheckUpdates => app.cmds.push(Cmd::CheckUpdates),
            PCmd::Shortcuts => app.dialog = Some(Dialog::Shortcuts),
            PCmd::EmptyTrash => app.cmds.push(Cmd::EmptyTrash),
            PCmd::RebuildIndex => crate::index::rebuild(),
            PCmd::FindInFolder => app.cmds.push(Cmd::Find),
            PCmd::AddFavorite => {
                if let Some(p) = app.tab().loc.path().map(|p| p.to_path_buf()) {
                    app.cmds.push(Cmd::AddFavorite(p));
                }
            }
        },
    }
}

/// Keyboard while the palette is open (its text field has the focus).
/// Returns whether the key was used.
pub fn on_key(app: &mut Shell, ev: &KeyDownEvent, window: &mut Window, cx: &mut Context<Shell>) -> bool {
    let _ = cx;
    if ev.keystroke.key == "escape" {
        app.palette = None;
        app.focus.focus(window, cx);
        return true;
    }
    false
}

pub fn render(app: &mut Shell, _window: &mut Window, _cx: &mut Context<Shell>) -> Option<AnyElement> {
    app.palette.as_ref()?;
    None
}
