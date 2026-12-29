//! Contents of the menus: "New", "Sort", "View", "...", context menus (items,
//! background), and the menu bar of macOS.

use crate::app::{Cmd, Dialog, Shell};
use crate::i18n::t;
use crate::model::{FileEntry, FileKind, Location, SortColumn, ViewMode};
use crate::ui::icons::{self, Icon};
use crate::ui::menu::{Button, Entry, Mark};
use crate::util::paths_equal;
use gpui_kit::Context;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;

/// Widths of the menus (points).
pub const NEW_WIDTH: f32 = 230.0;
pub const SORT_WIDTH: f32 = 230.0;
pub const VIEW_WIDTH: f32 = 290.0;
const SHOW_WIDTH: f32 = 300.0;
pub const MORE_WIDTH: f32 = 340.0;
pub const ITEM_WIDTH: f32 = 300.0;
pub const BACKGROUND_WIDTH: f32 = 290.0;

pub fn view_icon(m: ViewMode) -> icons::Icon {
    match m {
        ViewMode::ExtraLargeIcons => icons::ICON_PHOTO,
        ViewMode::LargeIcons => icons::ICON_GRID_VIEW,
        ViewMode::MediumIcons => icons::ICON_VIEW_MODULE,
        ViewMode::SmallIcons => icons::ICON_VIEW_COMPACT,
        ViewMode::List => icons::ICON_VIEW_LIST,
        ViewMode::Details => icons::ICON_VIEW_HEADLINE,
        ViewMode::Tiles => icons::ICON_VIEW_AGENDA,
        ViewMode::Content => icons::ICON_CALENDAR_VIEW_MONTH,
    }
}

/// Line with an icon.
fn row(i: Icon, label: &str, shortcut: Option<&str>, enabled: bool, cmd: Cmd) -> Entry {
    Entry::cmd(Some(i), label.to_string(), shortcut, enabled, cmd)
}

pub fn new_menu(app: &mut Shell, _cx: &mut Context<Shell>) -> Vec<Entry> {
    let can = app.tab().loc.target_dir().is_some();
    vec![
        row(icons::ICON_CREATE_NEW_FOLDER, t("Folder"), Some("Ctrl+Shift+N"), can, Cmd::NewFolder),
        Entry::Sep,
        row(icons::ICON_NOTE_ADD, t("Text Document"), None, can, Cmd::NewTextFile),
    ]
}

pub fn sort_menu(app: &mut Shell, _cx: &mut Context<Shell>) -> Vec<Entry> {
    let tab = app.tab();
    let sort = tab.sort;
    let mut cols = vec![SortColumn::Name, SortColumn::Modified, SortColumn::Type, SortColumn::Size, SortColumn::Created];
    match tab.loc {
        Location::RecycleBin => cols = vec![SortColumn::Name, SortColumn::Location, SortColumn::Deleted, SortColumn::Size, SortColumn::Type],
        Location::Search { .. } | Location::Gallery => cols.push(SortColumn::Location),
        _ => {}
    }
    let mut v: Vec<Entry> = cols
        .into_iter()
        .map(|c| {
            let on = sort.column == c;
            Entry::act(Mark::Radio(on, None), c.label(), None, true, move |app, _, cx| {
                // `SetSort` on the current column reverses the order.
                if !on {
                    app.run(Cmd::SetSort(c), cx);
                }
            })
        })
        .collect();
    v.push(Entry::Sep);
    v.push(Entry::radio(sort.ascending, Some(icons::ICON_ARROW_UPWARD), t("Ascending"), None, Cmd::SetSortAscending(true)));
    v.push(Entry::radio(!sort.ascending, Some(icons::ICON_ARROW_DOWNWARD), t("Descending"), None, Cmd::SetSortAscending(false)));
    v
}

pub fn view_menu(app: &mut Shell, _cx: &mut Context<Shell>) -> Vec<Entry> {
    let mode = app.tab().mode;
    let mut v: Vec<Entry> = ViewMode::ALL
        .iter()
        .enumerate()
        .map(|(i, &m)| Entry::radio(mode == m, Some(view_icon(m)), m.label(), Some(&format!("Ctrl+Shift+{}", i + 1)), Cmd::SetView(m)))
        .collect();
    v.push(Entry::Sep);
    v.push(Entry::check(app.s.compact, t("Compact view"), None, Cmd::ToggleCompact));
    v.push(Entry::sub_sized(None, t("Show"), SHOW_WIDTH, show_menu(app)));
    v
}

fn show_menu(app: &Shell) -> Vec<Entry> {
    vec![
        Entry::check(app.s.nav_pane, t("Navigation pane"), None, Cmd::ToggleNavPane),
        Entry::check(app.s.details_pane, t("Details pane"), Some("Alt+Shift+P"), Cmd::ToggleDetails),
        Entry::check(app.s.preview_pane, t("Preview pane"), Some("Alt+P"), Cmd::TogglePreview),
        Entry::check(app.s.fav_bar, t("Favorites bar"), None, Cmd::ToggleFavBar),
        Entry::Sep,
        Entry::check(app.s.checkboxes, t("Item check boxes"), None, Cmd::ToggleCheckboxes),
        Entry::check(app.s.show_extensions, t("File name extensions"), None, Cmd::ToggleExtensions),
        Entry::check(app.s.show_hidden, t("Hidden items"), None, Cmd::ToggleHidden),
    ]
}

fn is_pinned(app: &Shell, p: &Path) -> bool {
    app.pins.iter().any(|x| paths_equal(x, p))
}

/// "Pin to Quick access", or "Unpin".
fn pin_row(app: &Shell, p: PathBuf) -> Entry {
    if is_pinned(app, &p) {
        row(icons::ICON_PUSH_PIN, t("Unpin from Quick access"), None, true, Cmd::Unpin(p))
    } else {
        row(icons::ICON_PUSH_PIN, t("Pin to Quick access"), None, true, Cmd::Pin(p))
    }
}

pub fn more_menu(app: &mut Shell, _cx: &mut Context<Shell>) -> Vec<Entry> {
    let tab = app.tab();
    let has_sel = tab.sel_count > 0;
    let browsing = !matches!(tab.loc, Location::Home | Location::ThisPc);
    let mut v = vec![row(icons::ICON_UNDO, t("Undo"), Some("Ctrl+Z"), crate::fs::ops::can_undo(), Cmd::Undo), Entry::Sep];
    let pin_target = tab.single_selected().filter(|e| e.is_dir).map(|e| e.path.clone()).or_else(|| tab.loc.path().map(|p| p.to_path_buf()));
    v.extend(pin_target.map(|p| pin_row(app, p)));
    v.push(row(icons::ICON_LINK, t("Copy as path"), Some("Ctrl+Shift+C"), true, Cmd::CopyPath));
    v.push(Entry::Sep);
    v.push(row(icons::ICON_SELECT_ALL, t("Select all"), Some("Ctrl+A"), browsing, Cmd::SelectAll));
    v.push(row(icons::ICON_DESELECT, t("Select none"), None, has_sel, Cmd::SelectNone));
    v.push(row(icons::ICON_FLIP, t("Invert selection"), None, browsing, Cmd::InvertSelection));
    v.push(Entry::Sep);
    if let Some(dir) = tab.loc.target_dir() {
        v.push(row(icons::ICON_TERMINAL, t("Open in Terminal"), None, true, Cmd::OpenTerminal(dir.to_path_buf())));
    }
    v.push(Entry::act(Mark::Icon(icons::ICON_INFO), t("Properties"), Some("Alt+Enter"), true, |app, _, cx| {
        let paths = app.tab().selected_paths();
        app.run(Cmd::Properties(paths), cx);
    }));
    v.push(row(icons::ICON_TUNE, t("Options"), None, true, Cmd::Options));
    v.push(Entry::act(Mark::Icon(icons::ICON_HELP), t("Keyboard shortcuts"), None, true, |app, _, _| app.dialog = Some(Dialog::Shortcuts)));
    v.push(
        row(icons::ICON_POWER_SETTINGS_NEW, t("Quit"), None, true, Cmd::Quit)
            .tip(t("Closes File Explorer Next completely (it does not stay in the background)")),
    );
    v
}

/// Quick actions at the top of the context menu of items, like Windows 11.
fn quick_row(can_rename: bool) -> Entry {
    let button = |icon, label: &str, enabled, cmd: Cmd| Button {
        icon,
        tooltip: label.to_string().into(),
        enabled,
        action: Rc::new(move |app: &mut Shell, _: &mut gpui_kit::Window, cx: &mut Context<Shell>| app.run(cmd.clone(), cx)),
    };
    Entry::Buttons(vec![
        button(icons::ICON_CONTENT_CUT, t("Cut"), true, Cmd::Cut),
        button(icons::ICON_CONTENT_COPY, t("Copy"), true, Cmd::Copy),
        button(icons::ICON_DRIVE_FILE_RENAME_OUTLINE, t("Rename"), can_rename, Cmd::Rename),
        button(icons::ICON_LINK, t("Copy as path"), true, Cmd::CopyPath),
        button(icons::ICON_DELETE, t("Delete"), true, Cmd::Delete { permanent: false }),
    ])
}

/// Line running a command on the paths of `sel` (cloned only then: there may
/// be many).
fn on_paths(i: Icon, label: &str, shortcut: Option<&str>, sel: &Arc<Vec<FileEntry>>, cmd: impl Fn(Vec<PathBuf>) -> Cmd + 'static) -> Entry {
    let sel = sel.clone();
    Entry::act(Mark::Icon(i), label.to_string(), shortcut, true, move |app, _, cx| {
        app.run(cmd(sel.iter().map(|e| e.path.clone()).collect()), cx);
    })
}

pub fn item_menu(app: &mut Shell, _cx: &mut Context<Shell>) -> Vec<Entry> {
    let tab = app.tab();
    let sel = tab.selected_shared();
    let Some(first) = sel.first().cloned() else { return Vec::new() };
    let open = |new_tab| Cmd::OpenSelected { new_tab };
    let properties = || on_paths(icons::ICON_INFO, t("Properties"), Some("Alt+Enter"), &sel, Cmd::Properties);
    if matches!(tab.loc, Location::RecycleBin) {
        return vec![
            row(icons::ICON_RESTORE_FROM_TRASH, t("Restore"), None, true, Cmd::RestoreSelected),
            Entry::Sep,
            row(icons::ICON_DELETE_FOREVER, t("Delete permanently"), Some("Del"), true, Cmd::Delete { permanent: true }),
            Entry::Sep,
            row(icons::ICON_INFO, t("Properties"), Some("Alt+Enter"), true, open(false)),
        ];
    }
    let single = sel.len() == 1;
    let all_dirs = sel.iter().all(|e| e.is_dir);
    let mut v = Vec::new();
    if let Location::Archive { archive, .. } = &tab.loc {
        // Inside an archive: read-only actions.
        v.push(row(icons::ICON_OPEN_IN_NEW, t("Open"), Some("Enter"), true, open(false)));
        if all_dirs {
            v.push(row(icons::ICON_TAB, t("Open in new tab"), None, true, open(true)));
        }
        v.push(Entry::Sep);
        v.push(row(icons::ICON_CONTENT_COPY, t("Copy"), Some("Ctrl+C"), true, Cmd::Copy));
        v.push(row(icons::ICON_LINK, t("Copy as path"), Some("Ctrl+Shift+C"), true, Cmd::CopyPath));
        v.push(Entry::Sep);
        v.push(row(icons::ICON_UNARCHIVE, t("Extract all"), None, true, Cmd::ExtractAll(archive.clone())));
        v.push(properties());
        return v;
    }
    let in_search = tab.loc.is_search() || matches!(tab.loc, Location::Gallery);
    let path = || first.path.clone();
    v.push(quick_row(single));
    v.push(Entry::Sep);
    v.push(row(icons::ICON_OPEN_IN_NEW, t("Open"), Some("Enter"), true, open(false)));
    if all_dirs {
        v.push(row(icons::ICON_TAB, t("Open in new tab"), None, true, open(true)));
        if single {
            v.push(row(icons::ICON_WEB_ASSET, t("Open in new window"), None, true, Cmd::NewWindow(Some(path()))));
        }
    } else if single {
        v.push(row(icons::ICON_APPS, t("Open with..."), None, true, Cmd::OpenWith(path())));
        if cfg!(windows) && matches!(first.kind(), FileKind::Executable) {
            v.push(row(icons::ICON_SHIELD, t("Run as administrator"), None, true, Cmd::RunAsAdmin(path())));
        }
    }
    if in_search && single {
        v.push(row(icons::ICON_FOLDER_OPEN, t("Open file location"), None, true, Cmd::OpenLocation(path())));
    }
    if single && !first.is_dir && crate::archive::is_archive(&first.path) {
        v.push(row(icons::ICON_UNARCHIVE, t("Extract all"), None, true, Cmd::ExtractAll(path())));
    }
    v.push(Entry::Sep);
    if single && first.is_dir {
        v.push(pin_row(app, path()));
        let paste_ok = app.clip.is_some() || app.clipboard_has_files;
        v.push(row(icons::ICON_CONTENT_PASTE, t("Paste"), None, paste_ok, Cmd::PasteInto(path())));
        v.push(row(icons::ICON_TERMINAL, t("Open in Terminal"), None, true, Cmd::OpenTerminal(path())));
        v.push(Entry::Sep);
    }
    // Not for items inside an archive.
    if !sel.iter().any(|e| e.is_virtual()) {
        use crate::compress::Format;
        let to = |i, label: &str, quick: Option<Format>| on_paths(i, label, None, &sel, move |paths| Cmd::Compress { paths, quick });
        let formats = vec![
            to(icons::ICON_FOLDER_ZIP, t("ZIP file"), Some(Format::ZipDeflate)),
            to(icons::ICON_FOLDER_ZIP, t("7z file"), Some(Format::SevenZ)),
            Entry::Sep,
            to(icons::ICON_TUNE, t("Advanced options..."), None),
        ];
        v.push(Entry::sub_sized(None, t("Compress to"), 250.0, formats));
    }
    v.push(on_paths(icons::ICON_STAR, t("Add to favorites"), None, &sel, Cmd::AddFavorites));
    if sel.iter().any(|e| e.is_dir && !e.is_virtual()) {
        let sel = sel.clone();
        v.push(Entry::act(Mark::Icon(icons::ICON_MANAGE_SEARCH), t("Index this folder"), None, true, move |app, _, cx| {
            let dirs = sel.iter().filter(|e| e.is_dir && !e.is_virtual()).map(|e| e.path.clone()).collect();
            app.run(Cmd::IndexFolders(dirs), cx);
        }));
    }
    v.push(properties());
    if crate::platform::has_native_context_menu() {
        v.push(Entry::Sep);
        v.push(on_paths(icons::ICON_OPEN_IN_NEW_DOWN, t("Show more options"), Some("Shift+F10"), &sel, Cmd::NativeMenu));
    }
    v
}

pub fn background_menu(app: &mut Shell, cx: &mut Context<Shell>) -> Vec<Entry> {
    let refresh = row(icons::ICON_REFRESH, t("Refresh"), Some("F5"), true, Cmd::Refresh);
    if matches!(app.tab().loc, Location::RecycleBin) {
        let full = !app.tab().entries.is_empty();
        return vec![refresh, Entry::Sep, row(icons::ICON_DELETE_FOREVER, t("Empty Recycle Bin"), None, full, Cmd::EmptyTrash)];
    }
    let dir = app.tab().loc.target_dir().map(|p| p.to_path_buf());
    let paste_ok = dir.is_some() && (app.clip.is_some() || app.clipboard_has_files);
    let mut v = vec![
        Entry::sub_sized(None, t("View"), VIEW_WIDTH, view_menu(app, cx)),
        Entry::sub_sized(None, t("Sort"), SORT_WIDTH, sort_menu(app, cx)),
        refresh,
        Entry::Sep,
        row(icons::ICON_CONTENT_PASTE, t("Paste"), Some("Ctrl+V"), paste_ok, Cmd::Paste),
        row(icons::ICON_UNDO, t("Undo"), Some("Ctrl+Z"), crate::fs::ops::can_undo(), Cmd::Undo),
    ];
    if let Some(dir) = dir {
        v.push(Entry::Sep);
        v.push(Entry::sub_sized(None, t("New"), NEW_WIDTH, new_menu(app, cx)));
        v.push(Entry::Sep);
        v.push(row(icons::ICON_TERMINAL, t("Open in Terminal"), None, true, Cmd::OpenTerminal(dir.clone())));
        if !is_pinned(app, &dir) {
            v.push(row(icons::ICON_PUSH_PIN, t("Pin to Quick access"), None, true, Cmd::Pin(dir.clone())));
        }
        v.push(row(icons::ICON_STAR, t("Add current folder to favorites"), None, true, Cmd::AddFavorite(dir.clone())));
        v.push(row(icons::ICON_FILTER_LIST, t("Find in this folder"), Some("Ctrl+F"), true, Cmd::Find));
        v.push(row(icons::ICON_INFO, t("Properties"), None, true, Cmd::Properties(vec![dir])));
    }
    v
}

#[cfg(target_os = "macos")]
pub use menu_bar::{run_menu_bar, set_menu_bar, MenuBar};

/// Menu bar of macOS (application, file, edit, view, window).
#[cfg(target_os = "macos")]
mod menu_bar {
    use crate::app::{Cmd, Shell};
    use crate::events::{emit, AppEvent};
    use crate::i18n::t;
    use crate::model::ViewMode;
    use gpui_kit::component::input;
    use gpui_kit::{Action, App, Context, KeyBinding, Menu, MenuItem, OsAction, PromptLevel, SystemMenuType, Window};
    use std::path::Path;

    /// Lines of the menu bar, apart from the ones text fields know.
    #[derive(Clone, Copy, Debug, PartialEq, Action)]
    #[action(namespace = file_explorer, no_json)]
    pub enum MenuBar {
        About,
        Settings,
        Hide,
        HideOthers,
        ShowAll,
        Quit,
        NewTab,
        NewWindow,
        NewFolder,
        Find,
        Properties,
        CloseTab,
        Undo,
        Cut,
        Copy,
        Paste,
        SelectAll,
        /// Index in `ViewMode::ALL`.
        View(usize),
        NavPane,
        PreviewPane,
        DetailsPane,
        HiddenItems,
        Refresh,
        FullScreen,
        Minimize,
        Zoom,
    }

    pub fn set_menu_bar(cx: &mut App) {
        cx.on_action(dispatch);
        // In a text field, these act on the text; elsewhere on the files.
        cx.on_action(|_: &input::Undo, _| emit(AppEvent::MenuBar(MenuBar::Undo)));
        cx.on_action(|_: &input::Cut, _| emit(AppEvent::MenuBar(MenuBar::Cut)));
        cx.on_action(|_: &input::Copy, _| emit(AppEvent::MenuBar(MenuBar::Copy)));
        cx.on_action(|_: &input::Paste, _| emit(AppEvent::MenuBar(MenuBar::Paste)));
        cx.on_action(|_: &input::SelectAll, _| emit(AppEvent::MenuBar(MenuBar::SelectAll)));
        let mut keys = vec![
            KeyBinding::new("cmd-,", MenuBar::Settings, None),
            KeyBinding::new("cmd-h", MenuBar::Hide, None),
            KeyBinding::new("alt-cmd-h", MenuBar::HideOthers, None),
            KeyBinding::new("cmd-q", MenuBar::Quit, None),
            KeyBinding::new("cmd-t", MenuBar::NewTab, None),
            KeyBinding::new("cmd-n", MenuBar::NewWindow, None),
            KeyBinding::new("shift-cmd-n", MenuBar::NewFolder, None),
            KeyBinding::new("cmd-f", MenuBar::Find, None),
            KeyBinding::new("cmd-i", MenuBar::Properties, None),
            KeyBinding::new("cmd-w", MenuBar::CloseTab, None),
            KeyBinding::new("cmd-r", MenuBar::Refresh, None),
            KeyBinding::new("ctrl-cmd-f", MenuBar::FullScreen, None),
            KeyBinding::new("cmd-m", MenuBar::Minimize, None),
        ];
        let digits = ["cmd-1", "cmd-2", "cmd-3", "cmd-4", "cmd-5", "cmd-6", "cmd-7", "cmd-8"];
        keys.extend(digits.into_iter().enumerate().map(|(i, k)| KeyBinding::new(k, MenuBar::View(i), None)));
        cx.bind_keys(keys);

        let line = |label: &'static str, action: MenuBar| MenuItem::action(t(label), action);
        let sep = MenuItem::separator;
        let mut view: Vec<MenuItem> = ViewMode::ALL.iter().enumerate().map(|(i, m)| MenuItem::action(m.label(), MenuBar::View(i))).collect();
        view.extend([
            sep(),
            line("Navigation pane", MenuBar::NavPane),
            line("Preview pane", MenuBar::PreviewPane),
            line("Details pane", MenuBar::DetailsPane),
            line("Hidden items", MenuBar::HiddenItems),
            sep(),
            line("Refresh", MenuBar::Refresh),
            line("Full screen", MenuBar::FullScreen),
        ]);
        cx.set_menus([
            Menu::new("File Explorer Next").items([
                line("About File Explorer Next", MenuBar::About),
                sep(),
                line("Settings…", MenuBar::Settings),
                sep(),
                MenuItem::os_submenu(t("Services"), SystemMenuType::Services),
                sep(),
                line("Hide File Explorer Next", MenuBar::Hide),
                line("Hide others", MenuBar::HideOthers),
                line("Show all", MenuBar::ShowAll),
                sep(),
                line("Quit File Explorer Next", MenuBar::Quit),
            ]),
            Menu::new(t("File")).items([
                line("New tab", MenuBar::NewTab),
                line("New window", MenuBar::NewWindow),
                line("New folder", MenuBar::NewFolder),
                sep(),
                line("Find in this folder", MenuBar::Find),
                line("Properties", MenuBar::Properties),
                sep(),
                line("Close tab", MenuBar::CloseTab),
            ]),
            Menu::new(t("Edit")).items([
                MenuItem::os_action(t("Undo"), input::Undo, OsAction::Undo),
                MenuItem::os_action(t("Redo"), input::Redo, OsAction::Redo),
                sep(),
                MenuItem::os_action(t("Cut"), input::Cut, OsAction::Cut),
                MenuItem::os_action(t("Copy"), input::Copy, OsAction::Copy),
                MenuItem::os_action(t("Paste"), input::Paste, OsAction::Paste),
                MenuItem::os_action(t("Select all"), input::SelectAll, OsAction::SelectAll),
            ]),
            Menu::new(t("View")).items(view),
            Menu::new(t("Window")).items([line("Minimize", MenuBar::Minimize), line("Zoom", MenuBar::Zoom)]),
        ]);
    }

    /// Does what concerns the application or its window, and gives the rest
    /// to the [`Shell`].
    fn dispatch(action: &MenuBar, cx: &mut App) {
        let on_window = |cx: &mut App, f: fn(&mut Window, &mut App)| {
            // The window may be the one dispatching the action.
            cx.defer(move |cx| {
                if let Some(w) = cx.active_window() {
                    let _ = w.update(cx, |_, window, cx| f(window, cx));
                }
            });
        };
        match action {
            MenuBar::About => on_window(cx, |window, cx| {
                let version = format!("Version {}", env!("CARGO_PKG_VERSION"));
                drop(window.prompt(PromptLevel::Info, "File Explorer Next", Some(&version), &["OK"], cx));
            }),
            MenuBar::Hide => cx.hide(),
            MenuBar::HideOthers => cx.hide_other_apps(),
            MenuBar::ShowAll => cx.unhide_other_apps(),
            MenuBar::Quit => emit(AppEvent::Quit),
            MenuBar::FullScreen => on_window(cx, |window, _| window.toggle_fullscreen()),
            MenuBar::Minimize => on_window(cx, |window, _| window.minimize_window()),
            MenuBar::Zoom => on_window(cx, |window, _| window.zoom_window()),
            other => emit(AppEvent::MenuBar(*other)),
        }
    }

    /// Runs a line of the menu bar on the current tab.
    pub fn run_menu_bar(app: &mut Shell, line: MenuBar, cx: &mut Context<Shell>) {
        // The menu bar is there without the window too.
        if app.window.is_none() {
            if matches!(line, MenuBar::NewTab | MenuBar::NewWindow | MenuBar::Settings) {
                app.activate(cx, Vec::new());
            }
            if line != MenuBar::Settings {
                return;
            }
        }
        if app.dialog.is_some() || app.conflict.is_some() {
            return;
        }
        app.menu = None;
        let edit = match line {
            MenuBar::Undo => Some(Cmd::Undo),
            MenuBar::Cut => Some(Cmd::Cut),
            MenuBar::Copy => Some(Cmd::Copy),
            MenuBar::Paste => Some(Cmd::Paste),
            MenuBar::SelectAll => Some(Cmd::SelectAll),
            _ => None,
        };
        if let Some(cmd) = edit {
            // Not on the files while a text is being edited.
            app.with_window(cx, move |app, window, cx| {
                if app.focus.is_focused(window) {
                    app.run(cmd, cx);
                }
            });
            return;
        }
        app.palette = None;
        let cmd = match line {
            MenuBar::Settings => Cmd::Options,
            MenuBar::NewTab => Cmd::NewTab(None),
            MenuBar::NewWindow => Cmd::NewWindow(app.tab().loc.path().map(Path::to_path_buf)),
            MenuBar::NewFolder => Cmd::NewFolder,
            MenuBar::Find => Cmd::Find,
            MenuBar::Properties => Cmd::Properties(app.tab().selected_paths()),
            MenuBar::CloseTab => Cmd::CloseTab(app.active),
            MenuBar::View(i) => Cmd::SetView(ViewMode::ALL[i.min(ViewMode::ALL.len() - 1)]),
            MenuBar::NavPane => Cmd::ToggleNavPane,
            MenuBar::PreviewPane => Cmd::TogglePreview,
            MenuBar::DetailsPane => Cmd::ToggleDetails,
            MenuBar::HiddenItems => Cmd::ToggleHidden,
            MenuBar::Refresh => Cmd::Refresh,
            _ => return,
        };
        app.run(cmd, cx);
    }
}
