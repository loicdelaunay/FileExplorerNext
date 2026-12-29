//! Application state, navigation, commands and keyboard shortcuts.

use crate::db;
use crate::events::{AppEvent, ConflictChoice, ConflictRequest};
use crate::fs::listing::{self, ListRequest};
use crate::fs::ops::{self, Op};
use crate::i18n::t;
use crate::model::{
    DriveInfo, EntryExtra, FileEntry, Location, SortColumn, SortSpec, ViewMode,
};
use crate::search::{self, Matcher};
use crate::settings::{Settings, ThemePref};
use crate::tab::{Rename, Tab};
use crate::ui::theme::{self, Palette};
use crate::util;
use gpui_kit::{AnyWindowHandle, Context, FocusHandle, KeyDownEvent, RenderImage, Window};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

pub struct Clip {
    pub paths: Vec<PathBuf>,
    pub cut: bool,
    /// Items drawn dimmed (the cut paths; empty for a copy).
    pub cut_set: Arc<HashSet<PathBuf>>,
}

/// A displayed folder that changed on disk.
#[derive(Clone, Copy)]
struct Dirty {
    first: Instant,
    last: Instant,
}

impl Dirty {
    /// Refresh now (after our own operations).
    fn now() -> Dirty {
        let past = Instant::now().checked_sub(Duration::from_secs(3600)).unwrap_or_else(Instant::now);
        Dirty { first: past, last: past }
    }

    /// Quiet for a moment, or changing without a pause for `max_wait`.
    fn ready(&self, max_wait: Duration) -> bool {
        self.last.elapsed() > Duration::from_millis(250) || self.first.elapsed() > max_wait
    }
}

#[derive(Default)]
pub struct PreviewState {
    pub path: Option<PathBuf>,
    pub req: u64,
    pub tex: Option<Arc<RenderImage>>,
    pub text: Option<String>,
    pub dims: Option<(u32, u32)>,
    pub loading: bool,
    pub unsupported: bool,
    /// Multi-page documents (PDF): (page shown, page count), 0-based.
    pub page: Option<(usize, usize)>,
    /// Document zoom relative to "fit" (<= 1 = fit).
    pub zoom: f32,
    /// Resolution of the last render request (documents).
    pub res: Option<crate::preview::DocRes>,
    /// A sharper render for the new zoom is on its way (keep showing the
    /// current page meanwhile).
    pub rerender: bool,
    /// When the needed resolution last changed (renders are debounced).
    pub res_changed: Option<Instant>,
}

#[derive(Default)]
pub struct NavTree {
    pub expanded: HashSet<PathBuf>,
    pub children: HashMap<PathBuf, Arc<Vec<PathBuf>>>,
    pub requested: HashSet<PathBuf>,
    pub this_pc_expanded: bool,
    /// Scroll the navigation pane to the current folder's row once.
    pub reveal: bool,
}

pub struct PropsState {
    pub id: u64,
    pub paths: Vec<PathBuf>,
    pub entry: Option<FileEntry>,
    pub size: u64,
    pub files: u64,
    pub dirs: u64,
    pub done: bool,
    pub cancel: Arc<AtomicBool>,
    pub dims: Option<(u32, u32)>,
}

pub enum Dialog {
    ConfirmDelete { paths: Vec<PathBuf>, permanent: bool },
    ConfirmPurge { all: bool },
    Error { title: String, message: String },
    Properties(PropsState),
    Options,
    Shortcuts,
    EditFavorite(usize),
    /// Create an archive (state in `Shell::compress_ui`).
    Compress,
    /// A copy was cancelled: delete the items already copied?
    CancelledCopy(Vec<PathBuf>),
    /// Text edited in the preview pane has unsaved changes (another file was
    /// selected, or the app is quitting).
    UnsavedEdit { doc: Box<crate::textedit::Doc>, quit: bool },
    /// The edited file changed on disk since it was opened: overwrite it?
    EditConflict,
    /// Confirm "Copy as ZIP" for a running copy (operation id).
    ConfirmCopyZip(u64),
    /// Confirm "Copy in multi-thread" for a running copy (operation id).
    ConfirmParallelCopy(u64),
    /// Transfers interrupted by a previous exit (built-in copy engine).
    ResumeJobs(Vec<db::Job>),
    /// New version from the GitHub releases (state lives in `updater`).
    Update,
}

pub struct ConflictUi {
    pub req: ConflictRequest,
    pub apply_all: bool,
}

#[derive(Clone)]
pub struct DragPayload {
    pub paths: Vec<PathBuf>,
}

/// Drag of a pinned folder to reorder Quick access.
#[derive(Clone)]
pub struct PinDrag {
    pub index: usize,
    pub name: String,
}

/// Actions requested by the UI (see `Shell::run`).
#[derive(Clone)]
pub enum Cmd {
    Navigate(Location),
    NavigateNoHistory(Location),
    Back,
    Forward,
    Up,
    Refresh,
    NewTab(Option<Location>),
    CloseTab(usize),
    CloseOtherTabs(usize),
    DuplicateTab(usize),
    SelectTab(usize),
    MoveTab(usize, usize),
    NewWindow(Option<PathBuf>),
    OpenSelected { new_tab: bool },
    OpenPath(PathBuf),
    OpenInNewTab(PathBuf),
    OpenWith(PathBuf),
    RunAsAdmin(PathBuf),
    OpenTerminal(PathBuf),
    OpenLocation(PathBuf),
    Cut,
    Copy,
    Paste,
    PasteInto(PathBuf),
    CopyPath,
    Delete { permanent: bool },
    DoDelete { paths: Vec<PathBuf>, permanent: bool },
    Rename,
    CommitRename,
    NewFolder,
    NewTextFile,
    SelectAll,
    SelectNone,
    InvertSelection,
    Properties(Vec<PathBuf>),
    NativeMenu(Vec<PathBuf>),
    Pin(PathBuf),
    /// Reorder Quick access: the pin at `from` goes before index `to`.
    MovePin { from: usize, to: usize },
    Unpin(PathBuf),
    SetView(ViewMode),
    SetSort(SortColumn),
    SetSortAscending(bool),
    ToggleNavPane,
    TogglePreview,
    ToggleDetails,
    ToggleHidden,
    ToggleExtensions,
    ToggleCheckboxes,
    ToggleCompact,
    Search(String),
    Undo,
    Options,
    RestoreSelected,
    RestoreAll,
    PurgeSelected,
    EmptyTrash,
    DoPurge { all: bool },
    Drop { paths: Vec<PathBuf>, dest: PathBuf, copy: bool },
    ExpandTree(PathBuf),
    RemoveRecent(String),
    ExtractAll(PathBuf),
    /// Compress items: `quick` uses the saved settings without the dialog.
    Compress { paths: Vec<PathBuf>, quick: Option<crate::compress::Format> },
    ImportExplorerPins,
    Find,
    ToggleFavBar,
    AddFavorite(PathBuf),
    AddFavorites(Vec<PathBuf>),
    RemoveFavorite(usize),
    ClearRecent,
    /// Search every sub-folder of the current location (and file contents).
    DeepSearch { query: String, content: bool, pc: bool },
    StopSearch,
    /// Exit for real (not just hide in the background).
    Quit,
    /// Restart the application (an option that applies at startup changed).
    Restart,
    /// Start with Windows (in the background) or not.
    LaunchAtStartup(bool),
    /// Make this app the default file manager (`set`) or restore Explorer;
    /// `machine`: for every user (administrator, UAC prompt).
    DefaultFileManager { set: bool, machine: bool },
    /// Add folders to the indexed locations.
    IndexFolders(Vec<PathBuf>),
    /// Check GitHub for a new version and show the update dialog.
    CheckUpdates,
    /// Show the update dialog for the release found.
    ShowUpdate,
    Toast(String),
}

/// The application: state, and root view of the window. It outlives the
/// window, which is closed when the app stays in the background.
pub struct Shell {
    pub s: Settings,
    pub pal: Palette,
    pub tabs: Vec<Tab>,
    pub active: usize,
    next_tab_id: u64,
    pub drives: Vec<DriveInfo>,
    pub pins: Vec<PathBuf>,
    pub recent: Vec<db::RecentItem>,
    pub clip: Option<Clip>,
    pub tree: NavTree,
    pub cmds: Vec<Cmd>,
    pub dialog: Option<Dialog>,
    /// Shown once `dialog` is closed.
    waiting_dialogs: std::collections::VecDeque<Dialog>,
    pub conflict: Option<ConflictUi>,
    pub toasts: Vec<(String, Instant)>,
    pub preview: PreviewState,
    /// Resolution for document previews (from the pane size), for new requests.
    pub preview_res: crate::preview::DocRes,
    /// Text file being edited in the preview pane.
    pub editor: Option<crate::textedit::Doc>,
    dirty_dirs: HashMap<PathBuf, Dirty>,
    settings_dirty: Option<Instant>,
    pub kb_focus_visible: bool,
    pub focus_search: bool,
    pub clipboard_has_files: bool,
    last_clip_poll: Instant,
    theme_key: Option<(bool, [u8; 3])>,
    pub thumb_count: i64,
    pub started: Instant,
    pub first_frame_done: bool,
    pub palette: Option<crate::ui::palette::PaletteState>,
    /// Settings as they were when the Options dialog opened ("Revert").
    pub options_snapshot: Option<Settings>,
    pub options_tab: crate::settings::OptCat,
    restarting: bool,
    pub compress_ui: Option<crate::ui::compressdlg::CompressUi>,
    /// No window: the app keeps running in the background.
    pub hidden: bool,
    pub window: Option<AnyWindowHandle>,
    /// Focus of the file view (keyboard shortcuts); text fields have theirs.
    pub focus: FocusHandle,
    /// Open menu (context menu, drop-down).
    pub menu: Option<crate::ui::menu::MenuState>,
    next_wake: Option<Instant>,
    system_dark: bool,
    // State of each part of the interface (scroll, text fields, sizes).
    pub ui_root: crate::ui::RootUi,
    pub ui_title: crate::ui::titlebar::TitleUi,
    pub ui_toolbar: crate::ui::toolbar::ToolbarUi,
    pub ui_nav: crate::ui::navpane::NavUi,
    pub ui_content: crate::ui::content::ContentUi,
    pub ui_find: crate::ui::findbar::FindUi,
    pub ui_search: crate::ui::searchpanel::SearchUi,
    pub ui_pages: crate::ui::pages::PagesUi,
    pub ui_side: crate::ui::sidepane::SideUi,
    pub ui_dialogs: crate::ui::dialogs::DialogsUi,
    pub ui_options: crate::ui::options::OptionsUi,
    /// Really exit on close (Quit, update restart).
    pub quitting: bool,
}

static NEXT_REQ: AtomicU64 = AtomicU64::new(1);
fn next_req() -> u64 {
    NEXT_REQ.fetch_add(1, Ordering::Relaxed)
}

static NEXT_PROPS: AtomicU64 = AtomicU64::new(1);

impl Shell {
    pub fn new(s: Settings, start: Option<PathBuf>, cx: &mut Context<Shell>) -> Shell {
        crate::model::set_display_flags(s.show_drive_letters, s.show_protected_os, s.folders_first);
        crate::fs::ops::set_options(s.copy_options());
        crate::search::set_options(s.search_use_index, s.search_system_dirs);
        crate::i18n::set_lang(s.lang.unwrap_or_else(crate::i18n::detect_system_lang));
        crate::thumbs::init();
        crate::fs::drives::refresh_async();
        crate::index::set_max_bytes((s.index_max_mb as usize).saturating_mul(1 << 20));
        crate::index::configure(s.index_roots.clone());

        let pins = match db::get_pins() {
            Some(p) if db::has_pins_table_rows() => p.into_iter().map(PathBuf::from).collect(),
            _ => crate::fs::known::known_folders().iter().map(|k| k.path.clone()).collect(),
        };

        let mut app = Shell {
            pal: theme::palette([0x0B, 0x57, 0xD0], false),
            s,
            tabs: Vec::new(),
            active: 0,
            next_tab_id: 1,
            drives: crate::fs::drives::cached(),
            pins,
            recent: Vec::new(),
            clip: None,
            tree: NavTree::default(),
            cmds: Vec::new(),
            dialog: None,
            waiting_dialogs: Default::default(),
            conflict: None,
            toasts: Vec::new(),
            preview: PreviewState::default(),
            preview_res: crate::preview::DocRes::default(),
            editor: None,
            dirty_dirs: HashMap::new(),
            settings_dirty: None,
            kb_focus_visible: false,
            focus_search: false,
            clipboard_has_files: false,
            last_clip_poll: Instant::now() - Duration::from_secs(10),
            theme_key: None,
            thumb_count: 0,
            started: Instant::now(),
            first_frame_done: false,
            palette: None,
            options_snapshot: None,
            options_tab: crate::settings::OptCat::General,
            restarting: false,
            compress_ui: None,
            hidden: true,
            window: None,
            focus: cx.focus_handle(),
            menu: None,
            next_wake: None,
            system_dark: false,
            ui_root: Default::default(),
            ui_title: Default::default(),
            ui_toolbar: Default::default(),
            ui_nav: Default::default(),
            ui_content: Default::default(),
            ui_find: Default::default(),
            ui_search: Default::default(),
            ui_pages: Default::default(),
            ui_side: Default::default(),
            ui_dialogs: Default::default(),
            ui_options: Default::default(),
            quitting: false,
        };
        app.apply_theme(cx);

        // Initial tabs: command line path, else restored session, else Home.
        let mut locs: Vec<Location> = Vec::new();
        let mut select_start: Option<PathBuf> = None;
        if let Some(p) = start {
            let p = util::expand_user_path(&p.to_string_lossy());
            if p.is_dir() {
                locs.push(Location::Folder(p));
            } else if let (true, Some(parent)) = (p.is_file(), p.parent()) {
                // A file ("Show in folder", /select): open its folder, select it.
                locs.push(Location::Folder(parent.to_path_buf()));
                select_start = Some(p.clone());
            }
        }
        if locs.is_empty() && app.s.restore_tabs {
            // Deleted folders are not reopened; one that does not answer at
            // once (network) is: its tab shows the error if it is gone.
            use crate::fs::probe::{kind, Kind};
            let saved: Vec<Location> = app.s.tabs.iter().map(|k| Location::from_key(k)).collect();
            let deadline = Instant::now() + Duration::from_millis(200);
            while saved.iter().filter_map(|l| l.path()).filter(|p| kind(p).is_none()).count() > 0 && Instant::now() < deadline {
                std::thread::sleep(Duration::from_millis(1));
            }
            for l in saved {
                match &l {
                    Location::Folder(p) if kind(p).is_some_and(|k| k != Kind::Dir) => continue,
                    _ => locs.push(l),
                }
            }
        }
        if locs.is_empty() {
            locs.push(app.start_location());
        }
        let active = if app.s.restore_tabs { app.s.active_tab.min(locs.len() - 1) } else { 0 };
        for l in locs {
            app.open_tab(l, false);
        }
        app.active = active;
        if let (Some(sel), Some(t)) = (select_start, app.tabs.first_mut()) {
            t.select_after_load = vec![sel];
        }
        app.recent = db::get_recent(40);
        app.thumb_count = db::thumb_count();
        crate::updater::cleanup();
        // Launch at startup: follow the exe if it moved.
        if let (Some(reg), Ok(exe)) = (crate::platform::launch_at_startup_exe(), std::env::current_exe()) {
            if !util::paths_equal(&reg, &exe) {
                let _ = crate::platform::set_launch_at_startup(Some(&exe));
            }
        }
        // Default file manager: follow the exe if it moved.
        // (Per user only: the machine-wide registration needs elevation.)
        if let (Some((reg, crate::platform::DefaultScope::User)), Ok(exe)) =
            (crate::platform::default_file_manager(), std::env::current_exe())
        {
            if !util::paths_equal(&reg, &exe) {
                let _ = crate::platform::set_default_file_manager_in(&exe, crate::platform::DefaultScope::User);
            }
        }
        if app.s.update_check && util::now_unix() - app.s.update_last_check >= crate::updater::AUTO_CHECK_INTERVAL {
            // Quietly, once the first folder is displayed.
            app.s.update_last_check = util::now_unix();
            app.mark_settings_dirty();
            crate::updater::check(false, app.s.update_prereleases, Duration::from_secs(8));
        }
        if crate::crash::fatal_since(app.s.crash_seen) {
            app.toast(t("The application closed on an error last time: see Options > Advanced > Error log."));
            app.s.crash_seen = util::now_unix();
            app.mark_settings_dirty();
        }
        if app.s.copy_resume && app.s.copy_engine == crate::settings::CopyEngine::Builtin {
            let jobs = crate::fs::ops::resumable_jobs();
            if !jobs.is_empty() {
                app.dialog = Some(Dialog::ResumeJobs(jobs));
            }
        }
        app
    }

    pub fn tab(&self) -> &Tab {
        &self.tabs[self.active]
    }

    pub fn tab_mut(&mut self) -> &mut Tab {
        &mut self.tabs[self.active]
    }

    /// Drives to list, honoring "Hide empty drives" (no media inserted).
    pub fn visible_drives(&self) -> Vec<crate::model::DriveInfo> {
        self.drives
            .iter()
            .filter(|d| !self.s.hide_empty_drives || d.total > 0 || d.kind == crate::model::DriveKind::Fixed)
            .cloned()
            .collect()
    }

    // -----------------------------------------------------------------------
    // Window

    /// Runs `f` with the window, if there is one, once the current update is
    /// over.
    pub fn with_window(&self, cx: &mut Context<Self>, f: impl FnOnce(&mut Shell, &mut Window, &mut Context<Shell>) + 'static) {
        let Some(handle) = self.window else { return };
        let me = cx.entity();
        cx.defer(move |cx| {
            let _ = handle.update(cx, |_, window, cx| me.update(cx, |app, cx| f(app, window, cx)));
        });
    }

    /// The window is asked to close (button, Alt+F4, last tab). Returns
    /// whether it does: an unsaved text is asked about first. The process
    /// stays in the background (instant reopening) or ends.
    pub fn closing(&mut self, cx: &mut Context<Self>) -> bool {
        self.save_settings();
        let background = self.s.keep_running && !self.quitting && crate::instance::is_server();
        if !background && self.editor.as_ref().is_some_and(|d| d.dirty()) {
            // Text edited in the preview pane: ask before quitting.
            if let Some(doc) = self.editor.take() {
                self.dialog = Some(Dialog::UnsavedEdit { doc: Box::new(doc), quit: true });
            }
            self.quitting = false;
            cx.notify();
            return false;
        }
        self.window = None;
        self.hidden = true;
        self.palette = None;
        self.menu = None;
        crate::platform::set_main_window(0);
        if !background {
            self.shutdown();
            cx.defer(|cx| cx.quit());
        }
        db::flush();
        true
    }

    /// Last things to do before the process ends.
    pub fn shutdown(&mut self) {
        crate::instance::stop();
        self.save_settings();
        ops::release_jobs_on_exit();
        db::flush();
    }

    pub fn close_window(&mut self, cx: &mut Context<Self>) {
        if self.window.is_none() {
            self.closing(cx);
            return;
        }
        self.with_window(cx, |app, window, cx| {
            if app.closing(cx) {
                window.remove_window();
            }
        });
    }

    /// Runs a call of the system that lasts (dialog, menu, administrator
    /// prompt) on this thread, but outside of any update: the system handles
    /// the window's messages meanwhile. `then` gets the result.
    fn system_call<R: 'static>(&self, cx: &mut Context<Self>, call: impl FnOnce() -> R + 'static, then: impl FnOnce(&mut Shell, R, &mut Context<Shell>) + 'static) {
        cx.spawn(async move |this, cx| {
            let res = call();
            let _ = this.update(cx, |app, cx| {
                then(app, res, cx);
                crate::events::request_repaint();
                cx.notify();
            });
        })
        .detach();
    }

    /// Wakes the interface in `d`, if nothing does before.
    pub fn wake_after(&mut self, d: Duration, cx: &mut Context<Self>) {
        let at = Instant::now() + d;
        if self.next_wake.is_some_and(|w| w <= at && w > Instant::now()) {
            return;
        }
        self.next_wake = Some(at);
        let timer = cx.background_executor().timer(d);
        cx.spawn(async move |this, cx| {
            timer.await;
            let _ = this.update(cx, |app, _| {
                if app.next_wake == Some(at) {
                    app.next_wake = None;
                    crate::events::request_repaint();
                }
            });
        })
        .detach();
    }

    /// Handles what happened since the last time, then draws again.
    pub fn tick(&mut self, cx: &mut Context<Self>) {
        self.process_events(cx);
        self.flush(cx);
        for img in crate::thumbs::take_dropped() {
            cx.drop_image(img, None);
        }
        cx.notify();
    }

    /// Executes a command and draws the result: what clicks do.
    pub fn run(&mut self, cmd: Cmd, cx: &mut Context<Self>) {
        self.cmds.push(cmd);
        self.flush(cx);
        // Sorting, preview...: see `tick`.
        crate::events::request_repaint();
        cx.notify();
    }

    /// Executes the commands queued in `cmds`.
    pub fn flush(&mut self, cx: &mut Context<Self>) {
        while !self.cmds.is_empty() {
            for c in std::mem::take(&mut self.cmds) {
                self.exec(c, cx);
            }
        }
    }

    /// Another launch handed over its command line: show the window (warm)
    /// and open what was asked, like a new Explorer window.
    pub fn activate(&mut self, cx: &mut Context<Self>, args: Vec<String>) {
        let was_hidden = std::mem::replace(&mut self.hidden, false);
        if self.window.is_some() {
            cx.activate(true);
            self.with_window(cx, |_, window, _| window.activate_window());
        } else {
            let me = cx.entity();
            cx.defer(move |cx| crate::open_main_window(me, cx));
        }
        let os: Vec<std::ffi::OsString> = std::iter::once("app".to_string()).chain(args).map(Into::into).collect();
        let mut target: Option<(Location, Option<PathBuf>)> = None;
        if let Some(p) = crate::start_arg(&os) {
            let p = util::expand_user_path(&p.to_string_lossy());
            if p.is_dir() {
                target = Some((Location::Folder(p), None));
            } else if let (true, Some(parent)) = (p.is_file(), p.parent()) {
                target = Some((Location::Folder(parent.to_path_buf()), Some(p.clone())));
            }
        }
        // Reopened after being "closed": a fresh window unless tabs are restored.
        let fresh = was_hidden && !self.s.restore_tabs;
        match target {
            Some((loc, select)) => {
                if fresh {
                    self.tabs.clear();
                }
                let ti = self.open_tab(loc, true);
                if let Some(sel) = select {
                    self.tabs[ti].select_after_load = vec![sel];
                }
            }
            None if fresh => {
                self.tabs.clear();
                let loc = self.start_location();
                self.open_tab(loc, true);
            }
            // Win+E / exe while the window is open: a new tab.
            None if !was_hidden => {
                let loc = self.start_location();
                self.open_tab(loc, true);
            }
            None => {}
        }
        cx.notify();
    }

    /// "Open File Explorer to": Home or This PC.
    pub fn start_location(&self) -> Location {
        match self.s.start_page {
            crate::settings::StartPage::Home => Location::Home,
            crate::settings::StartPage::ThisPc => Location::ThisPc,
        }
    }

    pub fn mark_settings_dirty(&mut self) {
        self.settings_dirty = Some(Instant::now());
        // They are written a moment later (see `process_events`).
        crate::events::request_repaint();
    }

    /// Applies the side effects of a settings change made in the Options
    /// dialog (`old` is the previous value).
    pub fn settings_changed(&mut self, old: &Settings) {
        let s = self.s.clone();
        crate::model::set_display_flags(s.show_drive_letters, s.show_protected_os, s.folders_first);
        crate::fs::ops::set_options(s.copy_options());
        crate::search::set_options(s.search_use_index, s.search_system_dirs);
        if s.theme != old.theme || s.accent != old.accent || s.ui_scale != old.ui_scale {
            self.force_theme_refresh();
        }
        if s.text_rendering != old.text_rendering {
            self.force_theme_refresh();
        }
        if s.lang != old.lang {
            crate::i18n::set_lang(s.lang.unwrap_or_else(crate::i18n::detect_system_lang));
        }
        if s.index_max_mb != old.index_max_mb {
            crate::index::set_max_bytes((s.index_max_mb as usize).saturating_mul(1 << 20));
            if s.index_roots == old.index_roots {
                crate::index::rebuild();
            }
        }
        if s.index_roots != old.index_roots {
            crate::index::configure(s.index_roots.clone());
            crate::index::rebuild();
        }
        if s.show_hidden != old.show_hidden || s.show_protected_os != old.show_protected_os {
            self.tree.children.clear();
            self.tree.requested.clear();
        }
        if s.preview_handlers != old.preview_handlers {
            self.preview_reset();
            self.update_preview();
        }
        for t in &mut self.tabs {
            t.view_dirty = true;
        }
        self.mark_settings_dirty();
    }

    // -----------------------------------------------------------------------
    // Theme

    pub fn is_dark(&self) -> bool {
        match self.s.theme {
            ThemePref::Dark => true,
            ThemePref::Light => false,
            ThemePref::System => self.system_dark,
        }
    }

    /// Recomputes the colors when the options or the system changed.
    pub fn apply_theme(&mut self, cx: &mut Context<Self>) {
        use gpui_kit::WindowAppearance as A;
        self.system_dark = matches!(cx.window_appearance(), A::Dark | A::VibrantDark);
        let dark = self.is_dark();
        let seed = theme::seed_color(self.s.accent);
        if self.theme_key == Some((dark, seed)) {
            return;
        }
        self.theme_key = Some((dark, seed));
        self.pal = theme::palette(seed, dark);
        theme::apply(&self.pal, self.s.ui_scale, self.s.text_rendering, cx);
    }

    pub fn force_theme_refresh(&mut self) {
        self.theme_key = None;
    }

    // -----------------------------------------------------------------------
    // Tabs & navigation

    pub fn open_tab(&mut self, loc: Location, activate: bool) -> usize {
        let id = self.next_tab_id;
        self.next_tab_id += 1;
        self.tabs.push(Tab::new(id, loc.clone()));
        let ti = self.tabs.len() - 1;
        self.load(ti, loc);
        if activate {
            self.active = ti;
        }
        ti
    }

    pub fn close_tab(&mut self, ti: usize, cx: &mut Context<Self>) {
        if self.tabs.len() <= 1 {
            self.close_window(cx);
            return;
        }
        self.tabs[ti].cancel.store(true, Ordering::Relaxed);
        self.tabs.remove(ti);
        if self.active >= self.tabs.len() {
            self.active = self.tabs.len() - 1;
        } else if self.active > ti {
            self.active -= 1;
        }
        self.update_watches();
        self.preview_reset();
    }

    pub fn navigate(&mut self, ti: usize, loc: Location, history: bool) {
        let t = &mut self.tabs[ti];
        if t.loc == loc {
            self.refresh(ti, false);
            return;
        }
        if history {
            let old = t.loc.clone();
            t.back.push(old);
            if t.back.len() > 100 {
                t.back.remove(0);
            }
            t.forward.clear();
        }
        self.load(ti, loc);
    }

    fn view_for(&self, loc: &Location) -> (ViewMode, SortSpec) {
        match loc {
            Location::Gallery => (
                ViewMode::LargeIcons,
                SortSpec {
                    column: SortColumn::Modified,
                    ascending: false,
                },
            ),
            Location::RecycleBin => (
                ViewMode::Details,
                SortSpec {
                    column: SortColumn::Deleted,
                    ascending: false,
                },
            ),
            Location::Search { root, .. } => {
                let (mode, _) = self.view_for(root);
                (
                    if mode == ViewMode::Details || mode == ViewMode::List { ViewMode::Details } else { mode },
                    SortSpec::default(),
                )
            }
            Location::Folder(p) => {
                if let Some(v) = self.s.folder_views.get(&Settings::folder_key(p)) {
                    return *v;
                }
                match crate::fs::known::kind_of(p) {
                    Some(crate::fs::known::KnownKind::Pictures)
                    | Some(crate::fs::known::KnownKind::Videos) => {
                        (ViewMode::LargeIcons, SortSpec::default())
                    }
                    Some(crate::fs::known::KnownKind::Downloads) => (
                        ViewMode::Details,
                        SortSpec {
                            column: SortColumn::Modified,
                            ascending: false,
                        },
                    ),
                    _ => (self.s.default_view, SortSpec::default()),
                }
            }
            _ => (ViewMode::Details, SortSpec::default()),
        }
    }

    fn remember_view(&mut self, ti: usize) {
        let t = &self.tabs[ti];
        if let Location::Folder(p) = &t.loc {
            let key = Settings::folder_key(p);
            let cur = (t.mode, t.sort);
            let (default_mode, default_sort) = {
                let saved = self.s.folder_views.remove(&key);
                let d = self.view_for(&t.loc);
                if let Some(s) = saved {
                    self.s.folder_views.insert(key.clone(), s);
                }
                d
            };
            let differs = self.s.folder_views.contains_key(&key) || cur != (default_mode, default_sort);
            if differs && self.s.folder_views.get(&key) != Some(&cur) {
                if self.s.folder_views.len() > 2000 {
                    self.s.folder_views.clear();
                }
                self.s.folder_views.insert(key, cur);
                self.mark_settings_dirty();
            }
        }
    }

    /// (Re)loads the content of a tab for `loc`.
    fn load(&mut self, ti: usize, loc: Location) {
        // Folder option "Expand to open folder" (navigation pane).
        if let (true, Location::Folder(p)) = (self.s.expand_to_open_folder && ti == self.active, &loc) {
            let ancestors: Vec<PathBuf> = p.ancestors().skip(1).map(Path::to_path_buf).collect();
            for a in ancestors {
                self.request_tree(&a);
                self.tree.expanded.insert(a);
            }
            self.tree.this_pc_expanded = true;
            self.tree.reveal = true;
        }
        if self.tabs[ti].req != 0 {
            self.remember_view(ti);
        }
        let (mode, sort) = self.view_for(&loc);
        let show_hidden = self.s.show_hidden;
        let t = &mut self.tabs[ti];
        t.cancel.store(true, Ordering::Relaxed);
        t.cancel = Arc::new(AtomicBool::new(false));
        t.req = next_req();
        t.loc = loc.clone();
        t.clear_contents();
        t.mode = mode;
        t.sort = sort;
        t.address_edit = None;
        t.load_started = Instant::now();
        t.search_text = match &loc {
            Location::Search { query, .. } => query.clone(),
            _ => String::new(),
        };
        t.search_changed = None;
        let (tab, req, cancel) = (t.id, t.req, t.cancel.clone());
        match &loc {
            Location::Folder(p) => {
                t.loading = true;
                listing::request(ListRequest {
                    tab,
                    req,
                    path: p.clone(),
                    use_cache: true,
                    cancel,
                });
            }
            Location::Search { root, query, mode } => {
                t.loading = true;
                let scope = search_scope(root);
                search::start(tab, req, scope, query, Matcher::parse(query), show_hidden, *mode, cancel);
            }
            Location::Gallery => {
                t.loading = true;
                search::start(
                    tab,
                    req,
                    crate::fs::known::pictures_dir(),
                    "",
                    Matcher::images(),
                    show_hidden,
                    search::Deep::default(),
                    cancel,
                );
            }
            Location::RecycleBin => {
                t.loading = true;
                list_trash(tab, req);
            }
            Location::Home => {
                self.recent = db::get_recent(40);
            }
            Location::ThisPc => {
                crate::fs::drives::refresh_async();
            }
            Location::Archive { archive, inner } => {
                t.loading = true;
                let (archive, inner) = (archive.clone(), inner.clone());
                std::thread::Builder::new()
                    .name("archive-list".into())
                    .spawn(move || match crate::archive::list(&archive, &inner) {
                        Ok(entries) => {
                            crate::events::emit(AppEvent::ListBatch { tab, req, entries });
                            crate::events::emit(AppEvent::ListDone { tab, req, error: None });
                        }
                        Err(e) => crate::events::emit(AppEvent::ListDone { tab, req, error: Some(e) }),
                    })
                    .ok();
            }
        }
        if ti == self.active {
            crate::thumbs::new_generation();
            crate::folderthumbs::new_generation();
            self.preview_reset();
        }
        self.update_watches();
    }

    /// Re-reads the current location. `silent` keeps the current content
    /// on screen until the new listing is complete (used for auto refresh).
    pub fn refresh(&mut self, ti: usize, silent: bool) {
        let t = &mut self.tabs[ti];
        match t.loc.clone() {
            Location::Folder(p) => {
                t.cancel.store(true, Ordering::Relaxed);
                t.cancel = Arc::new(AtomicBool::new(false));
                t.req = next_req();
                t.loading = true;
                t.load_started = Instant::now();
                t.snapshot = !t.entries.is_empty();
                t.pending.clear();
                t.error = None;
                if !silent {
                    listing::invalidate(&p);
                }
                listing::request(ListRequest {
                    tab: t.id,
                    req: t.req,
                    path: p,
                    use_cache: false,
                    cancel: t.cancel.clone(),
                });
            }
            Location::Home => {
                self.recent = db::get_recent(40);
            }
            Location::ThisPc => crate::fs::drives::refresh_async(),
            loc => {
                let selected = t.selected_paths();
                self.load(ti, loc);
                self.tabs[ti].select_after_load = selected;
            }
        }
    }

    pub fn go_back(&mut self, ti: usize) {
        let t = &mut self.tabs[ti];
        if let Some(loc) = t.back.pop() {
            let cur = t.loc.clone();
            t.forward.push(cur.clone());
            self.load(ti, loc);
            if let Location::Folder(p) = cur {
                self.tabs[ti].select_after_load = vec![p];
            }
        }
    }

    pub fn go_forward(&mut self, ti: usize) {
        let t = &mut self.tabs[ti];
        if let Some(loc) = t.forward.pop() {
            let cur = t.loc.clone();
            t.back.push(cur);
            self.load(ti, loc);
        }
    }

    pub fn go_up(&mut self, ti: usize) {
        let cur = self.tabs[ti].loc.clone();
        if let Some(parent) = cur.parent() {
            self.navigate(ti, parent, true);
            if let Location::Folder(p) = cur {
                self.tabs[ti].select_after_load = vec![p];
            }
        }
    }

    pub fn update_watches(&mut self) {
        let dirs: HashSet<PathBuf> = self
            .tabs
            .iter()
            .filter_map(|t| t.loc.path().map(Path::to_path_buf))
            .collect();
        crate::fs::watcher::set_watched(dirs);
    }

    // -----------------------------------------------------------------------
    // Opening items

    fn open_entries(&mut self, ti: usize, idxs: Vec<u32>, new_tab: bool) {
        let entries: Vec<FileEntry> = idxs
            .iter()
            .filter_map(|&i| self.tabs[ti].entries.get(i as usize).cloned())
            .collect();
        let in_trash = matches!(self.tabs[ti].loc, Location::RecycleBin);
        let mut navigated = false;
        for e in entries {
            if in_trash {
                self.dialog = Some(self.make_props(vec![e.path.clone()], Some(e)));
                return;
            }
            // Archive members and archive files are browsed like folders.
            let target = if e.is_virtual() {
                match &self.tabs[ti].loc {
                    Location::Archive { archive, inner } => {
                        let child = if inner.is_empty() { e.name.to_string() } else { format!("{inner}/{}", e.name) };
                        Some((archive.clone(), child))
                    }
                    _ => crate::archive::split_virtual(&e.path),
                }
            } else {
                None
            };
            let folder_loc = if let Some((archive, inner)) = &target {
                e.is_dir.then(|| Location::Archive { archive: archive.clone(), inner: inner.clone() })
            } else if e.is_dir && crate::platform::is_package(&e.path) {
                None
            } else if e.is_dir {
                Some(Location::Folder(e.path.clone()))
            } else if crate::archive::is_archive(&e.path) {
                Some(Location::Archive { archive: e.path.clone(), inner: String::new() })
            } else {
                None
            };
            if let Some(loc) = folder_loc {
                // Folder option "Open each folder in its own window".
                if let (true, false, Location::Folder(p)) = (self.s.open_folders_new_window, new_tab, &loc) {
                    crate::platform::spawn_new_window(Some(p));
                    continue;
                }
                if new_tab || navigated {
                    self.open_tab(loc, false);
                } else {
                    navigated = true;
                    self.navigate(ti, loc, true);
                }
            } else if let Some((archive, inner)) = target {
                // Extract to a temporary folder, then open with the default app.
                self.toast(format!("{} {}…", t("Extracting"), e.name));
                std::thread::spawn(move || match crate::archive::extract_temp(&archive, &inner) {
                    Ok(p) => {
                        crate::platform::init_com_for_thread();
                        if let Err(err) = crate::platform::open_path(&p) {
                            crate::events::emit(AppEvent::Toast(err));
                        }
                    }
                    Err(err) => crate::events::emit(AppEvent::Toast(err)),
                });
            } else {
                self.open_file(&e.path);
            }
        }
    }

    /// Opens a file with its application, in the background: the launch can
    /// take long (network, slow program).
    pub fn open_file(&mut self, path: &Path) {
        let path = path.to_path_buf();
        std::thread::spawn(move || {
            crate::platform::init_com_for_thread();
            let error = crate::platform::open_path(&path).err();
            crate::events::emit(AppEvent::FileOpened { path, error });
        });
    }

    /// Opens a path once it is known what it is (checked in the background:
    /// a disconnected share takes seconds to answer).
    pub fn check_and_open(&mut self, ti: usize, path: PathBuf, typed: Option<String>) {
        let (tab, from) = (self.tabs[ti].id, self.tabs[ti].loc.clone());
        std::thread::spawn(move || {
            let is_dir = std::fs::metadata(&path).ok().map(|m| m.is_dir());
            crate::events::emit(AppEvent::PathChecked { tab, from, typed, path, is_dir });
        });
    }

    fn path_checked(&mut self, tab: u64, from: Location, typed: Option<String>, path: PathBuf, is_dir: Option<bool>) {
        let Some(ti) = self.tabs.iter().position(|t| t.id == tab && t.loc == from) else { return };
        match (is_dir, typed) {
            (Some(true), _) => self.navigate(ti, Location::Folder(path), true),
            (Some(false), _) if crate::archive::is_archive(&path) => {
                self.navigate(ti, Location::Archive { archive: path, inner: String::new() }, true)
            }
            (None, Some(typed)) => self.error(
                t("Location is not available"),
                format!("{} \"{}\".", t("Could not find"), typed),
            ),
            _ => self.open_file(&path),
        }
    }

    /// Shows a dialog that comes from something happening in the background:
    /// after the one already open, which may hold unsaved work.
    pub fn show_dialog(&mut self, d: Dialog) {
        self.waiting_dialogs.push_back(d);
        self.next_dialog();
    }

    pub fn next_dialog(&mut self) {
        if self.dialog.is_none() {
            self.dialog = self.waiting_dialogs.pop_front();
        }
    }

    pub fn error(&mut self, title: &str, message: String) {
        self.show_dialog(Dialog::Error { title: title.to_string(), message });
    }

    pub fn toast(&mut self, msg: impl Into<String>) {
        self.toasts.push((msg.into(), Instant::now()));
    }

    // -----------------------------------------------------------------------
    // Preview pane

    pub fn preview_reset(&mut self) {
        crate::thumbs::drop_later(self.preview.tex.take());
        self.preview = PreviewState::default();
    }

    /// Requests a preview for the current single selection if the pane is visible.
    pub fn update_preview(&mut self) {
        if !(self.s.preview_pane || self.s.details_pane) {
            return;
        }
        let sel = self.tab().single_selected().cloned().filter(|e| !e.is_virtual());
        let path = sel.as_ref().filter(|e| !e.is_dir).map(|e| e.path.clone());
        if path == self.preview.path {
            return;
        }
        self.leave_editor(path.as_deref());
        self.preview_reset();
        if let Some(e) = sel.filter(|e| !e.is_dir && (self.s.preview_handlers || self.s.details_pane)) {
            self.preview.path = Some(e.path.clone());
            self.preview.loading = true;
            self.preview.res = Some(self.preview_res);
            self.preview.req =
                crate::preview::request(e.path.clone(), e.ext.to_string(), e.size, e.is_offline(), 0, self.preview_res);
        }
    }

    /// Another file is previewed: the editor closes, asking first when its
    /// text has unsaved changes.
    fn leave_editor(&mut self, next: Option<&std::path::Path>) {
        let Some(doc) = self.editor.take_if(|d| Some(d.path.as_path()) != next) else { return };
        if doc.dirty() {
            self.show_dialog(Dialog::UnsavedEdit { doc: Box::new(doc), quit: false });
        }
    }

    /// Shows another page of the previewed document (PDF).
    pub fn preview_page(&mut self, page: usize) {
        self.preview_render(page, self.preview.res.unwrap_or(self.preview_res), false);
    }

    /// Renders the previewed document again (another page, or a resolution
    /// for the new zoom when `sharper`).
    pub fn preview_render(&mut self, page: usize, res: crate::preview::DocRes, sharper: bool) {
        let Some(e) = self.tab().single_selected().cloned() else { return };
        if self.preview.path.as_ref() != Some(&e.path) {
            return;
        }
        self.preview.loading = true;
        self.preview.rerender = sharper;
        self.preview.res = Some(res);
        self.preview.req = crate::preview::request(e.path.clone(), e.ext.to_string(), e.size, e.is_offline(), page, res);
    }

    // -----------------------------------------------------------------------
    // Events from workers

    /// Reacts to the updater: shows a found update, restarts once installed.
    fn poll_updater(&mut self, cx: &mut Context<Self>) {
        use crate::updater::State;
        match crate::updater::state() {
            State::Available { release, manual: false }
                if self.dialog.is_none() && release.version != self.s.update_skipped =>
            {
                self.dialog = Some(Dialog::Update);
            }
            State::Ready { exe, .. } if !self.restarting => {
                self.restarting = true;
                self.quitting = true;
                self.save_settings();
                crate::fs::ops::release_jobs_on_exit();
                db::flush();
                match crate::updater::restart(&exe) {
                    Ok(()) => self.close_window(cx),
                    Err(e) => self.dialog = Some(Dialog::Error { title: t("Update").to_string(), message: e }),
                }
            }
            _ => {}
        }
    }

    fn process_events(&mut self, cx: &mut Context<Self>) {
        self.poll_updater(cx);
        let events = crate::events::drain(2000);
        let mut changed: HashSet<PathBuf> = HashSet::new();
        for ev in events {
            match ev {
                AppEvent::ListSnapshot { tab, req, entries } => {
                    if let Some(t) = self.tabs.iter_mut().find(|t| t.id == tab && t.req == req) {
                        if t.entries.is_empty() {
                            if std::env::var_os("FEN_STARTUP_TIMING").is_some() {
                                eprintln!("cached snapshot ({} entries) shown after {:?}", entries.len(), t.load_started.elapsed());
                            }
                            t.append((*entries).clone());
                            t.snapshot = true;
                            apply_select_after_load(t);
                        }
                    }
                }
                AppEvent::ListBatch { tab, req, entries } => {
                    if let Some(t) = self.tabs.iter_mut().find(|t| t.id == tab && t.req == req) {
                        if t.snapshot {
                            t.pending.extend(entries);
                        } else {
                            t.append(entries);
                        }
                    }
                }
                AppEvent::ListDone { tab, req, error } => {
                    if let Some(t) = self.tabs.iter_mut().find(|t| t.id == tab && t.req == req) {
                        if std::env::var_os("FEN_STARTUP_TIMING").is_some() {
                            eprintln!(
                                "listed {:?}: {} entries in {:?}",
                                t.loc.path(),
                                t.entries.len() + t.pending.len(),
                                t.load_started.elapsed()
                            );
                        }
                        t.loading = false;
                        if t.snapshot {
                            if error.is_none() {
                                let pending = std::mem::take(&mut t.pending);
                                t.replace_entries(pending);
                            }
                            t.snapshot = false;
                        }
                        if let Some(e) = error {
                            if t.entries.is_empty() {
                                t.error = Some(e);
                            }
                        }
                        t.view_dirty = true;
                        apply_select_after_load(t);
                    }
                }
                AppEvent::TrashListed {
                    tab,
                    req,
                    entries,
                    items,
                    error,
                } => {
                    if let Some(t) = self.tabs.iter_mut().find(|t| t.id == tab && t.req == req) {
                        let selected = t.selected_paths();
                        t.clear_contents();
                        t.loading = false;
                        t.append(entries);
                        t.trash = items;
                        t.error = error;
                        t.select_paths(&selected);
                    }
                }
                AppEvent::SearchBatch { tab, req, entries } if tab == crate::ui::palette::PALETTE_TAB => {
                    crate::ui::palette::on_pc_results(self, req, entries);
                }
                AppEvent::SearchProgress { tab, req, progress } if tab == crate::ui::palette::PALETTE_TAB => {
                    crate::ui::palette::on_pc_progress(self, req, progress);
                }
                AppEvent::SearchBatch { tab, req, entries } => {
                    if let Some(t) = self.tabs.iter_mut().find(|t| t.id == tab && t.req == req) {
                        t.append(entries);
                    }
                }
                AppEvent::SearchProgress { tab, req, progress } => {
                    if let Some(t) = self.tabs.iter_mut().find(|t| t.id == tab && t.req == req) {
                        t.search_progress = Some(progress);
                    }
                }
                AppEvent::SearchDone { tab, req, from_index } => {
                    if let Some(t) = self.tabs.iter_mut().find(|t| t.id == tab && t.req == req) {
                        t.loading = false;
                        t.from_index = from_index;
                        t.view_dirty = true;
                        apply_select_after_load(t);
                    }
                }
                AppEvent::Activate(args) => self.activate(cx, args),
                AppEvent::Quit => self.cmds.push(Cmd::Quit),
                #[cfg(target_os = "macos")]
                AppEvent::MenuBar(line) => crate::ui::menus::run_menu_bar(self, line, cx),
                AppEvent::CopyCancelled(made) => {
                    if self.dialog.is_none() {
                        self.show_dialog(Dialog::CancelledCopy(made));
                    }
                }
                AppEvent::DirChanged(dir) => {
                    if self.tree.children.contains_key(&dir) {
                        self.tree.children.remove(&dir);
                        self.tree.requested.remove(&dir);
                    }
                    if self
                        .tabs
                        .iter()
                        .any(|t| t.loc.path().is_some_and(|p| util::paths_equal(p, &dir)))
                    {
                        let now = Instant::now();
                        self.dirty_dirs.entry(dir.clone()).or_insert(Dirty { first: now, last: now }).last = now;
                    }
                    changed.insert(dir);
                }
                AppEvent::PathChecked { tab, from, typed, path, is_dir } => self.path_checked(tab, from, typed, path, is_dir),
                AppEvent::QuickPath { req, path } => crate::ui::palette::on_path(self, req, path),
                AppEvent::FileOpened { path, error } => match error {
                    None => db::send(db::DbCmd::AddRecent {
                        path: path.to_string_lossy().into_owned(),
                        is_dir: false,
                        ts: util::now_unix(),
                    }),
                    Some(e) => self.error(t("Error"), format!("{}\n{}", path.display(), e)),
                },
                AppEvent::TreeChildren { path, dirs } => {
                    self.tree.children.insert(path, dirs);
                }
                AppEvent::Drives(d) => self.drives = d,
                AppEvent::OpFinished {
                    error,
                    refresh,
                    select,
                } => {
                    if let Some(e) = error {
                        self.error(t("Error"), e);
                    }
                    for (ti, tab) in self.tabs.iter_mut().enumerate() {
                        if let Some(p) = tab.loc.path() {
                            if refresh.iter().any(|r| util::paths_equal(r, p)) {
                                let here: Vec<PathBuf> = select
                                    .iter()
                                    .filter(|s| s.parent().is_some_and(|sp| util::paths_equal(sp, p)))
                                    .cloned()
                                    .collect();
                                if !here.is_empty() && ti == self.active {
                                    tab.select_after_load = here;
                                }
                                self.dirty_dirs.insert(p.to_path_buf(), Dirty::now());
                            }
                        }
                        if matches!(tab.loc, Location::RecycleBin) {
                            self.dirty_dirs.insert(PathBuf::from("::recycle"), Dirty { first: Instant::now(), last: Instant::now() });
                        }
                    }
                    crate::fs::drives::refresh_async();
                }
                AppEvent::Conflict(req) => {
                    self.conflict = Some(ConflictUi {
                        req,
                        apply_all: false,
                    });
                }
                AppEvent::FolderStats {
                    id,
                    size,
                    files,
                    dirs,
                    done,
                } => {
                    if let Some(Dialog::Properties(p)) = &mut self.dialog {
                        if p.id == id {
                            p.size = size;
                            p.files = files;
                            p.dirs = dirs;
                            p.done = done;
                        }
                    }
                }
                AppEvent::Preview(r) => {
                    if Some(&r.path) == self.preview.path.as_ref() && r.req == self.preview.req {
                        self.preview.loading = false;
                        self.preview.rerender = false;
                        match r.data {
                            crate::preview::PreviewData::Image { w, h, rgba, orig, page } => {
                                self.preview.page = page;
                                crate::thumbs::drop_later(self.preview.tex.take());
                                self.preview.tex = image::RgbaImage::from_raw(w, h, rgba).map(crate::thumbs::to_render_image);
                                self.preview.dims = orig.or(Some((w, h)));
                            }
                            crate::preview::PreviewData::Text(s) => self.preview.text = Some(s),
                            crate::preview::PreviewData::Unsupported { dims } => {
                                self.preview.unsupported = true;
                                self.preview.dims = dims;
                            }
                        }
                    }
                }
                AppEvent::Toast(s) => self.toast(s),
                AppEvent::ExplorerPins(res) => self.import_explorer_pins(res),
                AppEvent::Quick { req, entries } => crate::ui::palette::on_results(self, req, entries),
            }
        }

        crate::thumbs::invalidate(&changed);

        // Auto-refresh of changed folders: once quiet, or from time to time
        // while a program keeps writing there (the bigger the folder, the
        // less often).
        let dirs: Vec<PathBuf> = self.dirty_dirs.keys().cloned().collect();
        for dir in dirs {
            let hits: Vec<usize> = (0..self.tabs.len())
                .filter(|&ti| match &self.tabs[ti].loc {
                    Location::Folder(p) => util::paths_equal(p, &dir),
                    Location::RecycleBin => dir == Path::new("::recycle"),
                    _ => false,
                })
                .collect();
            let entries = hits.iter().map(|&ti| self.tabs[ti].entries.len()).max().unwrap_or(0);
            let max_wait = Duration::from_millis(1000 + (entries as u64 / 10).min(9000));
            // Being listed: this change may have been missed, wait and redo.
            let busy = hits.iter().any(|&ti| self.tabs[ti].loading);
            if busy || !self.dirty_dirs.get(&dir).is_some_and(|d| d.ready(max_wait)) {
                continue;
            }
            self.dirty_dirs.remove(&dir);
            for ti in hits {
                self.refresh(ti, true);
            }
        }
        if !self.dirty_dirs.is_empty() {
            self.wake_after(Duration::from_millis(120), cx);
        }

        // Re-sort while streaming (throttled), immediately when idle.
        let show_hidden = self.s.show_hidden;
        let mut changed_active = false;
        let mut later = None;
        for (ti, t) in self.tabs.iter_mut().enumerate() {
            if t.view_dirty {
                let throttle = if t.loading && t.view.len() > 2000 {
                    Duration::from_millis(300)
                } else {
                    Duration::ZERO
                };
                if t.last_rebuild.elapsed() >= throttle || !t.loading {
                    t.rebuild_view(show_hidden);
                    if ti == self.active {
                        changed_active = true;
                    }
                } else {
                    later = Some(throttle);
                }
            }
        }
        if let Some(d) = later {
            self.wake_after(d, cx);
        }
        if changed_active {
            self.update_preview();
        }

        // Debounced search-as-you-type.
        let t = &self.tabs[self.active];
        if let Some(at) = t.search_changed {
            if at.elapsed() > Duration::from_millis(220) {
                let q = t.search_text.clone();
                self.tabs[self.active].search_changed = None;
                self.exec(Cmd::Search(q), cx);
            } else {
                self.wake_after(Duration::from_millis(60), cx);
            }
        }

        // Toasts expiry.
        self.toasts.retain(|(_, at)| at.elapsed() < Duration::from_secs(4));
        if !self.toasts.is_empty() {
            self.wake_after(Duration::from_millis(250), cx);
        }

        // Settings autosave.
        if let Some(at) = self.settings_dirty {
            if at.elapsed() > Duration::from_secs(1) {
                self.save_settings();
            } else {
                self.wake_after(Duration::from_millis(500), cx);
            }
        }

        // Clipboard polling (enables "Paste" when Explorer copied files).
        if self.last_clip_poll.elapsed() > Duration::from_millis(700) {
            self.last_clip_poll = Instant::now();
            self.clipboard_has_files = crate::platform::clipboard_has_files();
        }

        // Keep running ops visible.
        if ops::active().iter().any(|o| !o.lock().finished) {
            self.wake_after(Duration::from_millis(100), cx);
        }
        if crate::index::status().crawling.is_some() {
            self.wake_after(Duration::from_millis(500), cx);
        }
    }

    pub fn save_settings(&mut self) {
        self.settings_dirty = None;
        self.s.tabs = self
            .tabs
            .iter()
            .map(|t| t.loc.search_root().to_key())
            .collect();
        self.s.active_tab = self.active;
        self.s.save();
    }

    // -----------------------------------------------------------------------
    // Commands

    pub fn exec(&mut self, cmd: Cmd, cx: &mut Context<Self>) {
        let ti = self.active;
        match cmd {
            Cmd::Navigate(loc) => self.navigate(ti, loc, true),
            Cmd::NavigateNoHistory(loc) => self.load(ti, loc),
            Cmd::Back => self.go_back(ti),
            Cmd::Forward => self.go_forward(ti),
            Cmd::Up => self.go_up(ti),
            Cmd::Refresh => {
                if matches!(self.tab().loc, Location::Folder(_)) {
                    crate::thumbs::new_generation();
                    crate::folderthumbs::clear();
                }
                self.refresh(ti, false)
            }
            Cmd::NewTab(loc) => {
                let loc = loc.unwrap_or_else(|| self.start_location());
                self.open_tab(loc, true);
                self.preview_reset();
            }
            Cmd::CloseTab(i) => self.close_tab(i, cx),
            Cmd::CloseOtherTabs(i) => {
                let keep = self.tabs.remove(i);
                for t in &self.tabs {
                    t.cancel.store(true, Ordering::Relaxed);
                }
                self.tabs = vec![keep];
                self.active = 0;
                self.update_watches();
            }
            Cmd::DuplicateTab(i) => {
                let loc = self.tabs[i].loc.clone();
                self.open_tab(loc, true);
            }
            Cmd::SelectTab(i) => {
                if i < self.tabs.len() && i != self.active {
                    self.active = i;
                    crate::thumbs::new_generation();
                    self.preview_reset();
                    self.update_preview();
                }
            }
            Cmd::MoveTab(from, to) => {
                if from < self.tabs.len() && to < self.tabs.len() && from != to {
                    let active_id = self.tabs[self.active].id;
                    let tab = self.tabs.remove(from);
                    self.tabs.insert(to, tab);
                    self.active = self.tabs.iter().position(|t| t.id == active_id).unwrap_or(0);
                    self.mark_settings_dirty();
                }
            }
            Cmd::NewWindow(p) => crate::platform::spawn_new_window(p.as_deref()),
            Cmd::OpenSelected { new_tab } => {
                let idxs = self.tab().selected_indices();
                self.open_entries(ti, idxs, new_tab);
            }
            Cmd::OpenPath(p) => {
                if let Some((archive, inner)) = crate::archive::split_virtual(&p) {
                    let parent = inner.rsplit_once('/').map(|(a, _)| a.to_string()).unwrap_or_default();
                    self.navigate(ti, Location::Archive { archive, inner: parent }, true);
                    self.tabs[ti].select_after_load = vec![p];
                } else {
                    self.check_and_open(ti, p, None);
                }
            }
            Cmd::OpenInNewTab(p) => {
                self.open_tab(Location::Folder(p), false);
            }
            Cmd::OpenWith(p) => {
                self.system_call(cx, move || crate::platform::open_with(&p), |app, res, _| {
                    if let Err(e) = res {
                        app.error(t("Error"), e);
                    }
                });
            }
            Cmd::RunAsAdmin(p) => {
                self.system_call(cx, move || crate::platform::run_as_admin(&p), |app, res, _| {
                    if let Err(e) = res {
                        app.error(t("Error"), e);
                    }
                });
            }
            Cmd::OpenTerminal(p) => crate::platform::open_terminal(&p),
            Cmd::OpenLocation(p) => {
                if let Some(parent) = p.parent() {
                    self.navigate(ti, Location::Folder(parent.to_path_buf()), true);
                    self.tabs[ti].select_after_load = vec![p];
                }
            }
            Cmd::Cut | Cmd::Copy => {
                // Archive members are read-only: "cut" behaves like "copy".
                let in_archive = matches!(self.tab().loc, Location::Archive { .. });
                let cut = matches!(cmd, Cmd::Cut) && !in_archive;
                let paths = self.tab().selected_paths();
                if paths.is_empty() || matches!(self.tab().loc, Location::RecycleBin) {
                    return;
                }
                if !in_archive {
                    crate::platform::set_clipboard_files(&paths, cut);
                }
                let cut_set = Arc::new(if cut { paths.iter().cloned().collect() } else { HashSet::new() });
                self.clip = Some(Clip { paths, cut, cut_set });
            }
            Cmd::Paste => {
                if let Some(dir) = self.tab().loc.target_dir().map(Path::to_path_buf) {
                    self.paste_into(dir);
                }
            }
            Cmd::PasteInto(dir) => self.paste_into(dir),
            Cmd::CopyPath => {
                let paths = self.tab().selected_paths();
                let paths = if paths.is_empty() {
                    self.tab().loc.path().map(|p| vec![p.to_path_buf()]).unwrap_or_default()
                } else {
                    paths
                };
                if !paths.is_empty() {
                    let text = paths
                        .iter()
                        .map(|p| format!("\"{}\"", p.display()))
                        .collect::<Vec<_>>()
                        .join("\r\n");
                    cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(text));
                    self.toast(t("Path copied to clipboard"));
                }
            }
            Cmd::Delete { permanent } => {
                if matches!(self.tab().loc, Location::Archive { .. }) {
                    return;
                }
                if matches!(self.tab().loc, Location::RecycleBin) {
                    if self.tab().sel_count > 0 {
                        self.dialog = Some(Dialog::ConfirmPurge { all: false });
                    }
                    return;
                }
                let paths = self.tab().selected_paths();
                if paths.is_empty() {
                    return;
                }
                if permanent || self.s.confirm_delete {
                    self.dialog = Some(Dialog::ConfirmDelete { paths, permanent });
                } else {
                    self.exec(Cmd::DoDelete { paths, permanent }, cx);
                }
            }
            Cmd::DoDelete { paths, permanent } => {
                // Optimistic UI: hide deleted items right away.
                let set: HashSet<&PathBuf> = paths.iter().collect();
                let t = self.tab_mut();
                let remaining: Vec<FileEntry> = t
                    .entries
                    .iter()
                    .filter(|e| !set.contains(&e.path))
                    .cloned()
                    .collect();
                t.replace_entries(remaining);
                t.clear_selection();
                ops::start(Op::Delete { paths, permanent });
            }
            Cmd::Rename => {
                let t = self.tab_mut();
                if matches!(t.loc, Location::RecycleBin | Location::Archive { .. }) {
                    return;
                }
                let idx = t
                    .focus
                    .filter(|f| t.is_selected(*f))
                    .or_else(|| t.selected_indices().first().copied());
                if let Some(idx) = idx {
                    let e = &t.entries[idx as usize];
                    t.rename = Some(Rename {
                        idx,
                        path: e.path.clone(),
                        text: e.name.to_string(),
                        init: true,
                    });
                    t.focus = Some(idx);
                    t.scroll_to_focus = true;
                }
            }
            Cmd::CommitRename => self.commit_rename(),
            Cmd::NewFolder | Cmd::NewTextFile => {
                let Some(dir) = self.tab().loc.target_dir().map(Path::to_path_buf) else {
                    return;
                };
                let r = if matches!(cmd, Cmd::NewFolder) {
                    ops::new_folder(&dir)
                } else {
                    ops::new_text_file(&dir)
                };
                match r {
                    Ok(p) => {
                        if let Some(e) = FileEntry::from_path(&p) {
                            let t = self.tab_mut();
                            t.append(vec![e]);
                            let sh = t.show_hidden;
                            t.rebuild_view(sh);
                            let idx = (t.entries.len() - 1) as u32;
                            t.select_only(idx);
                            t.scroll_to_focus = true;
                            t.rename = Some(Rename {
                                idx,
                                path: p.clone(),
                                text: util::file_name_of(&p),
                                init: true,
                            });
                        }
                    }
                    Err(e) => self.error(t("Error"), e),
                }
            }
            Cmd::SelectAll => self.tab_mut().select_all(),
            Cmd::SelectNone => self.tab_mut().clear_selection(),
            Cmd::InvertSelection => self.tab_mut().invert_selection(),
            Cmd::Properties(paths) => {
                let paths = if paths.is_empty() {
                    self.tab().loc.path().map(|p| vec![p.to_path_buf()]).unwrap_or_default()
                } else {
                    paths
                };
                if paths.is_empty() {
                    return;
                }
                if paths.len() == 1
                    && crate::platform::has_native_properties()
                    && !matches!(self.tab().loc, Location::RecycleBin | Location::Archive { .. })
                {
                    let path = paths[0].clone();
                    self.system_call(cx, move || crate::platform::show_properties(&path), move |app, shown, _| {
                        if !shown {
                            app.show_props(paths);
                        }
                    });
                    return;
                }
                self.show_props(paths);
            }
            Cmd::NativeMenu(paths) => {
                if !paths.is_empty() {
                    self.system_call(cx, move || crate::platform::show_native_context_menu(&paths), |app, res, _| {
                        if let Err(e) = res {
                            app.error(t("Error"), e);
                        }
                        let dir = app.tab().loc.path().map(Path::to_path_buf);
                        app.dirty_dirs.extend(dir.map(|p| (p, Dirty { first: Instant::now(), last: Instant::now() })));
                    });
                }
            }
            Cmd::Pin(p) => {
                if !self.pins.iter().any(|x| util::paths_equal(x, &p)) {
                    self.pins.push(p);
                    self.save_pins();
                }
            }
            Cmd::MovePin { from, to } => {
                if from < self.pins.len() {
                    let p = self.pins.remove(from);
                    let to = if to > from { to - 1 } else { to }.min(self.pins.len());
                    self.pins.insert(to, p);
                    self.save_pins();
                }
            }
            Cmd::Unpin(p) => {
                self.pins.retain(|x| !util::paths_equal(x, &p));
                self.save_pins();
            }
            Cmd::SetView(mode) => {
                self.tab_mut().mode = mode;
                self.tab_mut().scroll_to_focus = true;
                if matches!(self.tab().loc, Location::Folder(_)) {
                    self.remember_view(ti);
                }
            }
            Cmd::SetSort(col) => {
                let t = self.tab_mut();
                if t.sort.column == col {
                    t.sort.ascending = !t.sort.ascending;
                } else {
                    t.sort.column = col;
                    t.sort.ascending = !matches!(col, SortColumn::Modified | SortColumn::Created | SortColumn::Deleted | SortColumn::Size);
                }
                t.view_dirty = true;
                t.scroll_to_focus = true;
                self.remember_view(ti);
            }
            Cmd::SetSortAscending(asc) => {
                let t = self.tab_mut();
                t.sort.ascending = asc;
                t.view_dirty = true;
                self.remember_view(ti);
            }
            Cmd::ToggleNavPane => {
                self.s.nav_pane = !self.s.nav_pane;
                self.mark_settings_dirty();
            }
            Cmd::TogglePreview => {
                self.s.preview_pane = !self.s.preview_pane;
                if self.s.preview_pane {
                    self.s.details_pane = false;
                }
                self.preview_reset();
                self.update_preview();
                self.mark_settings_dirty();
            }
            Cmd::ToggleDetails => {
                self.s.details_pane = !self.s.details_pane;
                if self.s.details_pane {
                    self.s.preview_pane = false;
                }
                self.preview_reset();
                self.update_preview();
                self.mark_settings_dirty();
            }
            Cmd::ToggleHidden => {
                self.s.show_hidden = !self.s.show_hidden;
                for t in &mut self.tabs {
                    t.view_dirty = true;
                }
                self.tree.children.clear();
                self.tree.requested.clear();
                self.mark_settings_dirty();
            }
            Cmd::ToggleExtensions => {
                self.s.show_extensions = !self.s.show_extensions;
                self.mark_settings_dirty();
            }
            Cmd::ToggleCheckboxes => {
                self.s.checkboxes = !self.s.checkboxes;
                self.mark_settings_dirty();
            }
            Cmd::ToggleCompact => {
                self.s.compact = !self.s.compact;
                self.mark_settings_dirty();
            }
            Cmd::DeepSearch { query, content, pc } => {
                // "Search deeper": every sub-folder (or every drive), optionally file contents.
                let cur = self.tab().loc.clone();
                // The root is kept for a whole-PC search, so it can be turned off again.
                let root = cur.search_root().clone();
                let query = query.trim().to_string();
                if query.is_empty() || (!pc && matches!(root, Location::RecycleBin | Location::Home | Location::ThisPc)) {
                    return;
                }
                if self.s.search_content != content || self.s.search_whole_pc != pc {
                    self.s.search_content = content;
                    self.s.search_whole_pc = pc;
                    self.mark_settings_dirty();
                }
                self.tab_mut().find = None;
                let new = Location::Search {
                    root: Box::new(root),
                    query,
                    mode: search::Deep { deep: true, content, pc },
                };
                if cur.is_search() {
                    self.load(ti, new);
                } else {
                    self.navigate(ti, new, true);
                }
            }
            Cmd::IndexFolders(dirs) => {
                let old = self.s.clone();
                let mut errors = Vec::new();
                for d in dirs {
                    if let Some(e) = crate::ui::options::add_index_root(self, d) {
                        errors.push(e);
                    }
                }
                if self.s != old {
                    self.settings_changed(&old);
                    self.toast(t("Folder added to the index"));
                } else if let Some(e) = errors.into_iter().next() {
                    self.toast(&e);
                }
            }
            Cmd::DefaultFileManager { set, machine } => {
                use crate::platform::DefaultScope;
                let registered = crate::platform::default_file_manager().map(|(_, sc)| sc);
                let machine = if set { machine } else { registered == Some(DefaultScope::Machine) };
                if machine {
                    // Elevated helper instance (UAC prompt), off the UI thread.
                    let args = if set { "--fen-default-machine" } else { "--fen-restore-machine" };
                    std::thread::spawn(move || {
                        let msg = match crate::platform::run_elevated(args) {
                            Ok(()) if set => t("Folders now open in File Explorer Next (all users)").to_string(),
                            Ok(()) => t("Windows Explorer restored (all users)").to_string(),
                            Err(e) => format!("{} : {e}", t("Administrator rights were not granted")),
                        };
                        crate::events::emit(AppEvent::Toast(msg));
                    });
                    if !set {
                        let _ = crate::platform::restore_windows_explorer_in(DefaultScope::User);
                    }
                    return;
                }
                let res = if set {
                    std::env::current_exe()
                        .map_err(|e| e.to_string())
                        .and_then(|exe| crate::platform::set_default_file_manager_in(&exe, DefaultScope::User))
                } else {
                    crate::platform::restore_windows_explorer_in(DefaultScope::User)
                };
                match res {
                    Ok(()) if set => self.toast(t("Folders now open in File Explorer Next")),
                    Ok(()) => self.toast(t("Windows Explorer restored")),
                    Err(e) => self.error(t("Default file manager"), e),
                }
            }
            Cmd::Quit => {
                self.quitting = true;
                self.close_window(cx);
            }
            Cmd::Restart => {
                if !self.restarting {
                    self.restarting = true;
                    self.quitting = true;
                    self.save_settings();
                    crate::fs::ops::release_jobs_on_exit();
                    db::flush();
                    let res = std::env::current_exe().map_err(|e| e.to_string()).and_then(|exe| crate::updater::restart(&exe));
                    match res {
                        Ok(()) => self.close_window(cx),
                        Err(e) => {
                            self.restarting = false;
                            self.quitting = false;
                            self.error(t("Restart"), e);
                        }
                    }
                }
            }
            Cmd::LaunchAtStartup(on) => {
                let res = if on {
                    std::env::current_exe()
                        .map_err(|e| e.to_string())
                        .and_then(|exe| crate::platform::set_launch_at_startup(Some(&exe)))
                } else {
                    crate::platform::set_launch_at_startup(None)
                };
                if let Err(e) = res {
                    self.error(t("Launch at startup"), e);
                }
            }
            Cmd::StopSearch => {
                let t = self.tab_mut();
                t.cancel.store(true, Ordering::Relaxed);
            }
            Cmd::CheckUpdates => {
                self.s.update_last_check = util::now_unix();
                self.mark_settings_dirty();
                crate::updater::check(true, self.s.update_prereleases, Duration::ZERO);
                self.dialog = Some(Dialog::Update);
            }
            Cmd::ShowUpdate => self.dialog = Some(Dialog::Update),
            Cmd::Search(q) => {
                let q = q.trim().to_string();
                let cur = self.tab().loc.clone();
                if q.is_empty() {
                    if let Location::Search { root, .. } = cur {
                        self.load(ti, *root);
                    }
                    return;
                }
                let root = cur.search_root().clone();
                if matches!(root, Location::RecycleBin) {
                    return;
                }
                let new = Location::Search {
                    root: Box::new(root),
                    query: q,
                    mode: search::Deep::default(),
                };
                if new == cur {
                    return;
                }
                if cur.is_search() {
                    self.load(ti, new);
                } else {
                    self.navigate(ti, new, true);
                }
            }
            // In the background: can list the Recycle Bin or move many files.
            Cmd::Undo => ops::undo_async(),
            Cmd::Options => {
                self.options_snapshot = Some(self.s.clone());
                self.dialog = Some(Dialog::Options);
            }
            Cmd::RestoreSelected | Cmd::RestoreAll | Cmd::PurgeSelected => {
                let t = self.tab();
                let items: Vec<trash::TrashItem> = if matches!(cmd, Cmd::RestoreAll) {
                    t.trash.clone()
                } else {
                    t.selected_indices()
                        .into_iter()
                        .filter_map(|i| t.trash.get(i as usize).cloned())
                        .collect()
                };
                if items.is_empty() {
                    return;
                }
                if matches!(cmd, Cmd::PurgeSelected) {
                    ops::start(Op::Purge(items));
                } else {
                    ops::start(Op::Restore(items));
                }
            }
            Cmd::EmptyTrash => self.dialog = Some(Dialog::ConfirmPurge { all: true }),
            Cmd::DoPurge { all } => {
                if all {
                    std::thread::spawn(|| {
                        if let Ok(items) = crate::trashbin::list() {
                            if !items.is_empty() {
                                ops::start(Op::Purge(items));
                            }
                        }
                    });
                } else {
                    self.exec(Cmd::PurgeSelected, cx);
                }
            }
            Cmd::Drop { paths, dest, copy } => {
                // Dragging out of an archive always copies (extracts).
                let copy = copy || paths.iter().any(|p| crate::archive::split_virtual(p).is_some());
                let paths: Vec<PathBuf> = paths
                    .into_iter()
                    .filter(|p| !util::paths_equal(p, &dest) && !p.parent().is_some_and(|pp| util::paths_equal(pp, &dest) && !copy))
                    .collect();
                if paths.is_empty() {
                    return;
                }
                if copy {
                    ops::start(Op::Copy { srcs: paths, dest });
                } else {
                    ops::start(Op::Move { srcs: paths, dest });
                }
            }
            Cmd::ExpandTree(p) => {
                if self.tree.expanded.contains(&p) {
                    self.tree.expanded.remove(&p);
                } else {
                    self.tree.expanded.insert(p.clone());
                    self.request_tree(&p);
                }
            }
            Cmd::RemoveRecent(p) => {
                db::send(db::DbCmd::RemoveRecent(p.clone()));
                self.recent.retain(|r| r.path != p);
            }
            Cmd::ClearRecent => {
                db::send(db::DbCmd::ClearRecent);
                self.recent.clear();
            }
            Cmd::Toast(s) => self.toast(s),
            Cmd::Find => {
                if !matches!(self.tab().loc, Location::Home | Location::ThisPc) {
                    let t = self.tab_mut();
                    if t.find.is_none() {
                        t.find = Some(String::new());
                    }
                    t.find_focus = true;
                }
            }
            Cmd::ToggleFavBar => {
                self.s.fav_bar = !self.s.fav_bar;
                self.mark_settings_dirty();
            }
            Cmd::AddFavorite(p) => crate::ui::favbar::add(self, vec![p]),
            Cmd::AddFavorites(ps) => crate::ui::favbar::add(self, ps),
            Cmd::RemoveFavorite(i) => {
                if i < self.s.favorites.len() {
                    self.s.favorites.remove(i);
                    self.mark_settings_dirty();
                }
            }
            Cmd::ImportExplorerPins => {
                self.toast(t("Importing pinned items…"));
                std::thread::Builder::new()
                    .name("import-pins".into())
                    .spawn(|| crate::events::emit(AppEvent::ExplorerPins(crate::platform::explorer_pinned_items())))
                    .ok();
            }
            Cmd::Compress { paths, quick } => {
                let paths: Vec<PathBuf> = paths.into_iter().filter(|p| crate::archive::split_virtual(p).is_none()).collect();
                if paths.is_empty() {
                    return;
                }
                match quick {
                    Some(format) => {
                        let mut ui = crate::ui::compressdlg::CompressUi::new(self, paths);
                        ui.format = format;
                        let mut job = ui.job();
                        job.dest = crate::compress::default_dest(&job.srcs, &ui.dir, format);
                        ops::start(Op::Compress(job));
                    }
                    None => {
                        self.compress_ui = Some(crate::ui::compressdlg::CompressUi::new(self, paths));
                        self.dialog = Some(Dialog::Compress);
                    }
                }
            }
            Cmd::ExtractAll(archive) => {
                let dest = crate::archive::default_extract_dir(&archive);
                ops::start(Op::Extract { archive, dest });
            }
        }
    }

    /// Adds Explorer's pinned folders to Quick access and pinned files to the
    /// favorites bar (duplicates are skipped).
    fn import_explorer_pins(&mut self, res: Result<(Vec<PathBuf>, Vec<PathBuf>), String>) {
        let (folders, files) = match res {
            Ok(v) => v,
            Err(e) => {
                self.error(t("Import pinned items from Windows Explorer"), e);
                return;
            }
        };
        let mut n_folders = 0;
        for f in folders {
            if !self.pins.iter().any(|x| util::paths_equal(x, &f)) {
                self.pins.push(f);
                n_folders += 1;
            }
        }
        if n_folders > 0 {
            self.save_pins();
        }
        let before = self.s.favorites.len();
        let new_files: Vec<PathBuf> = files
            .into_iter()
            .filter(|f| !self.s.favorites.iter().any(|x| util::paths_equal(&x.path, f)))
            .collect();
        if !new_files.is_empty() {
            crate::ui::favbar::add(self, new_files);
        }
        let n_files = self.s.favorites.len() - before;
        self.toasts.clear();
        if n_folders + n_files == 0 {
            self.toast(t("No new pinned items to import"));
        } else {
            self.toast(format!(
                "{} : {} {}, {} {}",
                t("Imported"),
                n_folders,
                t("folders into Quick access"),
                n_files,
                t("files into favorites")
            ));
        }
    }

    pub fn request_tree(&mut self, p: &Path) {
        if !self.tree.children.contains_key(p) && self.tree.requested.insert(p.to_path_buf()) {
            listing::request_tree_children(p.to_path_buf());
        }
    }

    fn save_pins(&mut self) {
        db::send(db::DbCmd::SetPins(
            self.pins.iter().map(|p| p.to_string_lossy().into_owned()).collect(),
        ));
    }

    fn paste_into(&mut self, dir: PathBuf) {
        // System clipboard first (files copied in Windows Explorer), then ours.
        let internal_virtual = self
            .clip
            .as_ref()
            .is_some_and(|c| c.paths.iter().any(|p| crate::archive::split_virtual(p).is_some()));
        let system = if internal_virtual { None } else { crate::platform::get_clipboard_files() };
        let (paths, cut) = match system {
            Some((p, cut)) if !p.is_empty() => (p, cut),
            _ => match &self.clip {
                Some(c) => (c.paths.clone(), c.cut),
                None => return,
            },
        };
        if cut {
            ops::start(Op::Move { srcs: paths, dest: dir });
            self.clip = None;
            crate::platform::set_clipboard_files(&[], false);
        } else {
            ops::start(Op::Copy { srcs: paths, dest: dir });
        }
    }

    pub fn commit_rename(&mut self) {
        let Some(r) = self.tab_mut().rename.take() else { return };
        let old_name = util::file_name_of(&r.path);
        if r.text.trim().is_empty() || r.text == old_name {
            return;
        }
        match ops::rename(&r.path, &r.text) {
            Ok(newp) => {
                if let Some(e) = FileEntry::from_path(&newp) {
                    let t = self.tab_mut();
                    if let Some(slot) = t.entries.get_mut(r.idx as usize) {
                        *slot = e;
                    }
                    t.entries_changed();
                    t.view_dirty = true;
                    t.select_only(r.idx);
                    t.scroll_to_focus = true;
                }
            }
            Err(e) => self.error(t("Rename"), e),
        }
    }

    fn show_props(&mut self, paths: Vec<PathBuf>) {
        let entry = match paths.as_slice() {
            [p] => FileEntry::from_path(p).or_else(|| self.tab().entries.iter().find(|e| e.path == *p).cloned()),
            _ => None,
        };
        self.dialog = Some(self.make_props(paths, entry));
    }

    fn make_props(&self, paths: Vec<PathBuf>, entry: Option<FileEntry>) -> Dialog {
        let id = NEXT_PROPS.fetch_add(1, Ordering::Relaxed);
        let cancel = Arc::new(AtomicBool::new(false));
        let dims = entry
            .as_ref()
            .filter(|e| crate::model::FileKind::from_ext(&e.ext) == crate::model::FileKind::Image)
            .and_then(|e| crate::imaging::dimensions(&e.path));
        let in_trash = entry.as_ref().is_some_and(|e| {
            e.is_virtual() || e.extra.as_ref().is_some_and(|x| x.trash_id.is_some())
        });
        if !in_trash {
            let ps = paths.clone();
            let c = cancel.clone();
            std::thread::spawn(move || {
                let (size, files, dirs) = crate::fs::walk::measure(&ps, &c, |size, files, dirs| {
                    crate::events::emit(AppEvent::FolderStats {
                        id,
                        size,
                        files,
                        dirs,
                        done: false,
                    });
                });
                crate::events::emit(AppEvent::FolderStats {
                    id,
                    size,
                    files,
                    dirs,
                    done: true,
                });
            });
        }
        Dialog::Properties(PropsState {
            id,
            paths,
            size: entry.as_ref().map_or(0, |e| e.size),
            entry,
            files: 0,
            dirs: 0,
            done: in_trash,
            cancel,
            dims,
        })
    }

    pub fn reply_conflict(&mut self, choice: ConflictChoice) {
        if let Some(c) = self.conflict.take() {
            let _ = c.req.reply.send((choice, c.apply_all));
        }
    }

    // -----------------------------------------------------------------------
    // Keyboard

    /// A key pressed anywhere in the window and not used by a text field.
    pub fn on_key(&mut self, ev: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let ks = &ev.keystroke;
        let m = ks.modifiers;
        let mac = cfg!(target_os = "macos");
        let ctrl = if mac { m.platform } else { m.control };
        // Control on a Mac, the Windows key elsewhere: only for the system.
        let other = if mac { m.control } else { m.platform };
        let (alt, shift) = (m.alt, m.shift);
        let key = ks.key.as_str();
        // Exact modifiers: Ctrl+Shift+N is not Ctrl+N.
        let hit = |c: bool, a: bool, s: bool, k: &str| c == ctrl && a == alt && s == shift && !other && k == key;
        let text_focus = !self.focus.is_focused(window) && window.focused(cx).is_some();

        if crate::ui::menu::on_key(self, ev, window, cx) || crate::ui::dialogs::on_key(self, ev, window, cx) {
            cx.stop_propagation();
            cx.notify();
            return;
        }
        if self.dialog.is_some() || self.conflict.is_some() {
            return;
        }
        let mut cmds: Vec<Cmd> = Vec::new();
        let mut used = true;
        // Ctrl+K (also Ctrl+P / Ctrl+E): quick search palette, VS Code style.
        if hit(true, false, false, "k") || hit(true, false, false, "p") || hit(true, false, false, "e") {
            if self.palette.is_some() {
                self.palette = None;
                self.focus.focus(window, cx);
            } else {
                crate::ui::palette::open(self, "");
            }
        } else if hit(true, false, true, "p") {
            crate::ui::palette::open(self, ">");
        } else if self.palette.is_some() {
            used = crate::ui::palette::on_key(self, ev, window, cx);
        } else {
            used = crate::ui::sidepane::on_key(self, ev, window, cx);
        }
        if used || self.palette.is_some() {
            if used {
                cx.stop_propagation();
                self.flush(cx);
                cx.notify();
            }
            return;
        }

        // Shortcuts that work everywhere (even with a text field focused).
        used = true;
        let n_tabs = self.tabs.len();
        // Digits: by position too, Shift changes the character.
        let digit = match key {
            "1" | "!" => 1,
            "2" | "@" => 2,
            "3" | "#" => 3,
            "4" | "$" => 4,
            "5" | "%" => 5,
            "6" | "^" => 6,
            "7" | "&" => 7,
            "8" | "*" => 8,
            _ => 0usize,
        };
        if hit(true, false, false, "t") {
            cmds.push(Cmd::NewTab(None));
        } else if hit(true, false, false, "w") || hit(true, false, false, "f4") {
            cmds.push(Cmd::CloseTab(self.active));
        } else if hit(true, false, false, "n") {
            cmds.push(Cmd::NewWindow(self.tab().loc.path().map(Path::to_path_buf)));
        } else if hit(true, false, true, "n") {
            cmds.push(Cmd::NewFolder);
        } else if key == "tab" && m.control && !alt && !m.platform {
            let next = if shift { self.active + n_tabs - 1 } else { self.active + 1 };
            cmds.push(Cmd::SelectTab(next % n_tabs));
        } else if hit(false, true, false, "left") || (mac && hit(true, false, false, "[")) {
            cmds.push(Cmd::Back);
        } else if hit(false, true, false, "right") || (mac && hit(true, false, false, "]")) {
            cmds.push(Cmd::Forward);
        } else if hit(false, true, false, "up") || (mac && !text_focus && hit(true, false, false, "up")) {
            cmds.push(Cmd::Up);
        } else if hit(false, false, false, "f5") || hit(true, false, false, "r") {
            cmds.push(Cmd::Refresh);
        } else if hit(true, false, false, "l") || hit(false, true, false, "d") || hit(false, false, false, "f4") {
            let t = self.tab_mut();
            t.address_edit = Some(
                t.loc
                    .path()
                    .map(|p| p.to_string_lossy().into_owned())
                    .unwrap_or_else(|| t.loc.title()),
            );
            t.address_focus_pending = true;
        } else if hit(true, false, false, "f") || hit(false, false, false, "f3") {
            cmds.push(Cmd::Find);
        } else if hit(false, true, false, "p") {
            cmds.push(Cmd::TogglePreview);
        } else if hit(false, true, true, "p") {
            cmds.push(Cmd::ToggleDetails);
        } else if digit > 0 && ctrl && !alt && !other && (shift || window.modifiers().shift) != mac {
            // Ctrl+Shift+1…8; Cmd+1…8 on a Mac (Cmd+Shift+3 is a screenshot).
            // (Linux reports "!" without Shift.)
            cmds.push(Cmd::SetView(ViewMode::ALL[digit - 1]));
        } else if hit(false, true, false, "enter") || (mac && hit(true, false, false, "i")) {
            cmds.push(Cmd::Properties(self.tab().selected_paths()));
        } else if hit(true, false, true, "c") {
            cmds.push(Cmd::CopyPath);
        } else if mac && hit(true, false, false, ",") {
            cmds.push(Cmd::Options);
        } else {
            used = false;
        }
        if !used && !text_focus {
            used = self.on_view_key(ev, &hit, &mut cmds);
        }
        if used {
            cx.stop_propagation();
            self.cmds.append(&mut cmds);
            self.flush(cx);
            // What the view shows may have changed (type-ahead, filter).
            crate::events::request_repaint();
            cx.notify();
        }
    }

    /// Keys acting on the file view. Returns whether the key was used.
    fn on_view_key(&mut self, ev: &KeyDownEvent, hit: &dyn Fn(bool, bool, bool, &str) -> bool, cmds: &mut Vec<Cmd>) -> bool {
        let mac = cfg!(target_os = "macos");
        let browsing = !matches!(self.tab().loc, Location::Home | Location::ThisPc);
        if hit(false, false, false, "backspace") {
            cmds.push(Cmd::Back);
            return true;
        }
        if !browsing {
            return false;
        }
        let cmd = if hit(true, false, false, "a") {
            Cmd::SelectAll
        } else if hit(true, false, false, "c") {
            Cmd::Copy
        } else if hit(true, false, false, "x") {
            Cmd::Cut
        } else if hit(true, false, false, "v") {
            Cmd::Paste
        } else if hit(true, false, false, "z") {
            Cmd::Undo
        } else if hit(false, false, true, "delete") || (mac && hit(true, true, false, "backspace")) {
            Cmd::Delete { permanent: true }
        } else if hit(false, false, false, "delete") || hit(true, false, false, "d") || (mac && hit(true, false, false, "backspace")) {
            Cmd::Delete { permanent: false }
        } else if hit(false, false, true, "f10") && crate::platform::has_native_context_menu() {
            Cmd::NativeMenu(self.tab().selected_paths())
        } else if hit(false, false, false, "f2") {
            Cmd::Rename
        } else if hit(false, false, false, "enter") || (mac && hit(true, false, false, "down")) {
            Cmd::OpenSelected { new_tab: false }
        } else if hit(true, false, false, "enter") {
            Cmd::OpenSelected { new_tab: true }
        } else if hit(false, false, false, "escape") {
            Cmd::SelectNone
        } else {
            return self.on_move_key(ev);
        };
        cmds.push(cmd);
        true
    }

    /// Arrows, page keys, Space, and typing a name.
    fn on_move_key(&mut self, ev: &KeyDownEvent) -> bool {
        let m = ev.keystroke.modifiers;
        let ctrl = if cfg!(target_os = "macos") { m.platform } else { m.control };
        let key = ev.keystroke.key.as_str();
        let typing_selects = self.s.typing_selects;
        let t = &mut self.tabs[self.active];
        let n = t.view.len();
        if n > 0 && !m.alt {
            let lay = t.layout;
            let cols = lay.cols.max(1);
            let page = lay.rows_per_page.max(1);
            let cur = t.focus_pos();
            let (step_lr, step_ud) = if lay.column_major { (page, 1) } else { (1, cols) };
            let grid = lay.column_major || cols > 1;
            let step = if lay.column_major { page } else { page * cols };
            let target = match key {
                "down" => Some(cur.map_or(0, |c| (c + step_ud).min(n - 1))),
                "up" => Some(cur.map_or(0, |c| c.saturating_sub(step_ud))),
                "right" if grid => Some(cur.map_or(0, |c| (c + step_lr).min(n - 1))),
                "left" if grid => Some(cur.map_or(0, |c| c.saturating_sub(step_lr))),
                "home" => Some(0),
                "end" => Some(n - 1),
                "pagedown" => Some(cur.map_or(0, |c| (c + step).min(n - 1))),
                "pageup" => Some(cur.map_or(0, |c| c.saturating_sub(step))),
                _ => None,
            };
            if let Some(to) = target {
                self.kb_focus_visible = true;
                t.move_focus_to(to, m.shift, ctrl);
                t.rename = None;
                self.update_preview();
                return true;
            }
            if ctrl && key == "space" {
                if let Some(f) = t.focus {
                    t.toggle(f);
                }
                self.update_preview();
                return true;
            }
        }
        // AltGr types characters (Ctrl+Alt on Windows).
        let altgr = ev.prefer_character_input;
        if ((ctrl || m.alt || m.control) && !altgr) || m.platform {
            return false;
        }
        let text: String = ev.keystroke.key_char.iter().flat_map(|s| s.chars()).filter(|c| !c.is_control()).collect();
        if text.is_empty() {
            return false;
        }
        if !typing_selects {
            // "Automatically type into the Search Box": typing filters the folder.
            if text.trim().is_empty() && t.find.is_none() {
                return false;
            }
            t.find.get_or_insert_default().push_str(&text);
            t.find_focus = true;
            t.find_caret_end = true;
            t.view_dirty = true;
            t.clear_selection();
            t.reset_scroll = true;
            return true;
        }
        if n == 0 || (text == " " && t.typeahead.is_empty()) {
            return false;
        }
        for ch in text.chars() {
            t.type_ahead(ch);
        }
        self.kb_focus_visible = true;
        self.update_preview();
        true
    }
}

fn apply_select_after_load(t: &mut Tab) {
    if !t.select_after_load.is_empty() {
        let want = t.select_after_load.clone();
        t.select_paths(&want);
        // Keep trying while the listing streams in; give up once it is complete.
        if !t.loading {
            t.select_after_load.clear();
        }
    }
}

fn search_scope(root: &Location) -> PathBuf {
    match root {
        Location::Folder(p) => p.clone(),
        Location::Gallery => crate::fs::known::pictures_dir(),
        _ => crate::fs::known::home(),
    }
}

fn list_trash(tab: u64, req: u64) {
    std::thread::Builder::new()
        .name("trash-list".into())
        .spawn(move || {
            crate::platform::init_com_for_thread();
            match crate::trashbin::list() {
                Ok(mut items) => {
                    items.sort_by_key(|i| std::cmp::Reverse(i.time_deleted));
                    let entries = items
                        .iter()
                        .map(|it| {
                            let name = it.name.to_string_lossy().into_owned();
                            let (is_dir, size) = crate::trashbin::metadata(it);
                            FileEntry {
                                ext: if is_dir { String::new() } else { util::ext_of(&name) }.into_boxed_str(),
                                path: it.original_path(),
                                name: name.into_boxed_str(),
                                is_dir,
                                size,
                                modified: it.time_deleted,
                                created: it.time_deleted,
                                attrs: 0,
                                extra: Some(Box::new(EntryExtra {
                                    location: it.original_parent.to_string_lossy().into_owned(),
                                    deleted: it.time_deleted,
                                    trash_id: Some(it.id.clone()),
                                    trash_parent: Some(it.original_parent.clone()),
                                })),
                            }
                        })
                        .collect();
                    crate::events::emit(AppEvent::TrashListed {
                        tab,
                        req,
                        entries,
                        items,
                        error: None,
                    });
                }
                Err(e) => crate::events::emit(AppEvent::TrashListed {
                    tab,
                    req,
                    entries: Vec::new(),
                    items: Vec::new(),
                    error: Some(e),
                }),
            }
        })
        .ok();
}
