//! User settings, persisted as JSON in the SQLite `settings` table.

use crate::i18n::Lang;
use crate::model::{SortSpec, ViewMode};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::PathBuf;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ThemePref {
    System,
    Light,
    Dark,
}

/// Where new windows / tabs open (Explorer: "Open File Explorer to").
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum StartPage {
    Home,
    ThisPc,
}

/// How text is drawn (Options > Appearance).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum TextRendering {
    /// The system's own settings (ClearType and its contrast on Windows).
    #[default]
    System,
    /// Sub-pixel (ClearType).
    ClearType,
    /// Grayscale.
    Smooth,
}

impl TextRendering {
    pub const ALL: [TextRendering; 3] = [TextRendering::System, TextRendering::ClearType, TextRendering::Smooth];
}

/// Graphics card used to draw the window (needs a restart).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum GpuMode {
    /// The system's choice (Windows: Settings > Display > Graphics).
    #[default]
    Auto,
    /// Integrated GPU first.
    LowPower,
    /// Dedicated GPU first.
    HighPerformance,
}

/// Which engine performs copies and moves.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum CopyEngine {
    /// FileExplorerNext's engine (pause, verify, retry, resume).
    Builtin,
    /// Windows (IFileOperation), like Explorer.
    Windows,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Accent {
    System,
    Rgb(u8, u8, u8),
}

pub const ACCENTS: &[(u8, u8, u8)] = &[
    (0x0B, 0x57, 0xD0), // blue
    (0x00, 0x67, 0x7F), // teal
    (0x38, 0x6A, 0x20), // green
    (0x67, 0x50, 0xA4), // purple
    (0xB4, 0x25, 0x6E), // pink
    (0xA3, 0x40, 0x00), // orange
    (0x8B, 0x50, 0x00), // amber
    (0x5D, 0x5F, 0x71), // slate
];

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Columns {
    pub name: f32,
    pub modified: f32,
    pub kind: f32,
    pub size: f32,
    pub created: f32,
    pub location: f32,
    pub show_created: bool,
    pub show_kind: bool,
    pub show_size: bool,
    pub show_modified: bool,
}

impl Default for Columns {
    fn default() -> Self {
        Columns {
            name: 280.0,
            modified: 146.0,
            kind: 140.0,
            size: 100.0,
            created: 150.0,
            location: 280.0,
            show_created: false,
            show_kind: true,
            show_size: true,
            show_modified: true,
        }
    }
}

/// An entry of the favorites bar.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Favorite {
    pub path: PathBuf,
    pub label: String,
    pub icon: String,
    pub color: [u8; 3],
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Settings {
    pub theme: ThemePref,
    pub accent: Accent,
    pub lang: Option<Lang>,
    pub ui_scale: f32,
    pub show_hidden: bool,
    pub show_extensions: bool,
    pub checkboxes: bool,
    pub compact: bool,
    pub nav_pane: bool,
    pub preview_pane: bool,
    pub details_pane: bool,
    pub single_click: bool,
    pub confirm_delete: bool,
    pub thumbnails: bool,
    pub system_icons: bool,
    pub default_view: ViewMode,
    pub folder_views: HashMap<String, (ViewMode, SortSpec)>,
    pub index_roots: Vec<PathBuf>,
    pub nav_width: f32,
    pub pane_width: f32,
    pub columns: Columns,
    pub window_size: Option<[f32; 2]>,
    pub window_pos: Option<[f32; 2]>,
    pub maximized: bool,
    pub tabs: Vec<String>,
    pub active_tab: usize,
    pub restore_tabs: bool,
    pub favorites: Vec<Favorite>,
    pub fav_bar: bool,
    /// Closing the window keeps the app running in the background (instant
    /// reopening, warm caches).
    pub keep_running: bool,
    // --- Windows Explorer folder options ---
    pub start_page: StartPage,
    pub open_folders_new_window: bool,
    pub show_recent: bool,
    pub file_icon_on_thumbs: bool,
    pub full_path_in_title: bool,
    pub hide_empty_drives: bool,
    pub show_protected_os: bool,
    pub show_drive_letters: bool,
    pub show_tooltips: bool,
    pub preview_handlers: bool,
    pub show_status_bar: bool,
    /// Typing in the view selects the item (true) or types in the find bar.
    pub typing_selects: bool,
    pub expand_to_open_folder: bool,
    pub color_compressed: bool,
    pub search_use_index: bool,
    pub search_system_dirs: bool,
    /// Maximum memory of the index in MB (0 = unlimited).
    pub index_max_mb: u64,
    /// Deep search: also search inside file contents.
    pub search_content: bool,
    /// Deep search: every drive of the PC instead of the current folder.
    pub search_whole_pc: bool,
    /// Folder icons show previews of the pictures they contain.
    pub folder_previews: bool,
    /// Sort folders before files (Explorer); false mixes them by the sort key.
    pub folders_first: bool,
    /// PDF preview quality: 0 fast, 1 normal, 2 high, 3 maximum.
    pub pdf_quality: u8,
    /// Text rendering ("antialiasing"); System = Windows settings (ClearType).
    pub text_rendering: TextRendering,
    // --- Compression (right-click > Compress) ---
    pub compress_format: crate::compress::Format,
    /// 0 = store ... 5 = ultra.
    pub compress_level: u8,
    /// 0 = every core.
    pub compress_threads: usize,
    pub compress_solid: bool,
    pub compress_encrypt_names: bool,
    // --- Graphics card ---
    pub gpu_mode: GpuMode,
    /// Last start that looked at the error log (unix time).
    pub crash_seen: i64,
    // --- Updates (GitHub releases) ---
    pub update_check: bool,
    pub update_prereleases: bool,
    /// Version the user chose to skip.
    pub update_skipped: String,
    pub update_last_check: i64,
    // --- Copy engine (TeraCopy-like) ---
    pub copy_engine: CopyEngine,
    pub copy_verify: bool,
    pub copy_skip_errors: bool,
    pub copy_queue: bool,
    pub copy_keep_dates: bool,
    pub copy_buffer_kb: u32,
    pub copy_resume: bool,
    /// Copy several files of one transfer at the same time.
    pub copy_parallel: bool,
    pub copy_parallel_threads: usize,
    /// Built-in delete engine (direct Recycle Bin, parallel permanent delete).
    pub delete_fast: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            theme: ThemePref::System,
            accent: if cfg!(any(windows, target_os = "macos")) {
                Accent::System
            } else {
                Accent::Rgb(ACCENTS[0].0, ACCENTS[0].1, ACCENTS[0].2)
            },
            lang: None,
            ui_scale: 1.0,
            show_hidden: false,
            show_extensions: true,
            checkboxes: false,
            compact: false,
            nav_pane: true,
            preview_pane: false,
            details_pane: false,
            single_click: false,
            confirm_delete: false,
            thumbnails: true,
            system_icons: false,
            default_view: ViewMode::Details,
            folder_views: HashMap::new(),
            index_roots: dirs::home_dir().into_iter().collect(),
            nav_width: 248.0,
            pane_width: 320.0,
            columns: Columns::default(),
            window_size: None,
            window_pos: None,
            maximized: false,
            tabs: Vec::new(),
            active_tab: 0,
            restore_tabs: true,
            favorites: Vec::new(),
            fav_bar: true,
            keep_running: true,
            start_page: StartPage::Home,
            open_folders_new_window: false,
            show_recent: true,
            file_icon_on_thumbs: false,
            full_path_in_title: false,
            hide_empty_drives: false,
            show_protected_os: false,
            show_drive_letters: true,
            show_tooltips: true,
            preview_handlers: true,
            show_status_bar: true,
            typing_selects: true,
            expand_to_open_folder: false,
            color_compressed: false,
            search_use_index: true,
            search_system_dirs: false,
            index_max_mb: 0,
            text_rendering: TextRendering::System,
            compress_format: crate::compress::Format::ZipDeflate,
            compress_level: 3,
            compress_threads: 0,
            compress_solid: true,
            compress_encrypt_names: true,
            update_check: true,
            update_prereleases: true,
            gpu_mode: GpuMode::Auto,
            crash_seen: 0,
            update_skipped: String::new(),
            update_last_check: 0,
            search_content: false,
            search_whole_pc: false,
            folder_previews: true,
            folders_first: true,
            pdf_quality: 1,
            copy_engine: CopyEngine::Builtin,
            copy_verify: false,
            copy_skip_errors: true,
            copy_queue: false,
            copy_keep_dates: true,
            copy_buffer_kb: 4096,
            copy_resume: true,
            copy_parallel: false,
            copy_parallel_threads: 4,
            delete_fast: true,
        }
    }
}

const KEY: &str = "settings.v1";

impl Settings {
    pub fn load() -> Settings {
        crate::db::get_setting(KEY).and_then(|s| Settings::parse(&s)).unwrap_or_default()
    }

    /// A value this version does not know (written by another one) is
    /// replaced by its default; the other settings are kept.
    fn parse(json: &str) -> Option<Settings> {
        use serde_json::{from_str, from_value, Map, Value};
        if let Ok(s) = from_str(json) {
            return Some(s);
        }
        let mut saved: Map<String, Value> = from_str(json).ok()?;
        saved.retain(|k, v| from_value::<Settings>(Value::Object(Map::from_iter([(k.clone(), v.clone())]))).is_ok());
        from_value(Value::Object(saved)).ok()
    }

    pub fn save(&self) {
        if let Ok(s) = serde_json::to_string(self) {
            crate::db::set_setting(KEY, s);
        }
    }

    pub fn folder_key(path: &std::path::Path) -> String {
        path.to_string_lossy().to_lowercase()
    }
}

/// Categories of the Options dialog (tabs).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OptCat {
    General,
    View,
    Navigation,
    Search,
    Copy,
    Appearance,
    Advanced,
}

impl OptCat {
    pub const ALL: [OptCat; 7] = [
        OptCat::General,
        OptCat::View,
        OptCat::Navigation,
        OptCat::Search,
        OptCat::Copy,
        OptCat::Appearance,
        OptCat::Advanced,
    ];
}

impl Settings {
    /// Resets the options of one category to their default values
    /// ("Restore defaults" of that tab). Window state, tabs, favorites,
    /// column widths and per-folder views are never touched.
    pub fn reset_category(&mut self, cat: OptCat) {
        let d = Settings::default();
        match cat {
            OptCat::General => {
                self.start_page = d.start_page;
                self.single_click = d.single_click;
                self.open_folders_new_window = d.open_folders_new_window;
                self.show_recent = d.show_recent;
                self.restore_tabs = d.restore_tabs;
                self.keep_running = d.keep_running;
                self.confirm_delete = d.confirm_delete;
            }
            OptCat::View => {
                self.show_hidden = d.show_hidden;
                self.show_protected_os = d.show_protected_os;
                self.show_extensions = d.show_extensions;
                self.checkboxes = d.checkboxes;
                self.compact = d.compact;
                self.thumbnails = d.thumbnails;
                self.file_icon_on_thumbs = d.file_icon_on_thumbs;
                self.system_icons = d.system_icons;
                self.full_path_in_title = d.full_path_in_title;
                self.show_drive_letters = d.show_drive_letters;
                self.hide_empty_drives = d.hide_empty_drives;
                self.show_tooltips = d.show_tooltips;
                self.preview_handlers = d.preview_handlers;
                self.show_status_bar = d.show_status_bar;
                self.color_compressed = d.color_compressed;
                self.typing_selects = d.typing_selects;
                self.default_view = d.default_view;
                self.folder_previews = d.folder_previews;
                self.folders_first = d.folders_first;
                self.pdf_quality = d.pdf_quality;
            }
            OptCat::Navigation => {
                self.nav_pane = d.nav_pane;
                self.fav_bar = d.fav_bar;
                self.expand_to_open_folder = d.expand_to_open_folder;
            }
            OptCat::Search => {
                self.search_use_index = d.search_use_index;
                self.search_system_dirs = d.search_system_dirs;
                self.index_roots = d.index_roots;
                self.index_max_mb = d.index_max_mb;
                self.search_content = d.search_content;
                self.search_whole_pc = d.search_whole_pc;
            }
            OptCat::Copy => {
                self.copy_engine = d.copy_engine;
                self.copy_verify = d.copy_verify;
                self.copy_skip_errors = d.copy_skip_errors;
                self.copy_queue = d.copy_queue;
                self.copy_keep_dates = d.copy_keep_dates;
                self.copy_buffer_kb = d.copy_buffer_kb;
                self.copy_resume = d.copy_resume;
                self.copy_parallel = d.copy_parallel;
                self.copy_parallel_threads = d.copy_parallel_threads;
                self.compress_threads = d.compress_threads;
                self.delete_fast = d.delete_fast;
            }
            OptCat::Appearance => {
                self.theme = d.theme;
                self.accent = d.accent;
                self.lang = d.lang;
                self.ui_scale = d.ui_scale;
                self.text_rendering = d.text_rendering;
            }
            OptCat::Advanced => {
                self.update_check = d.update_check;
                self.update_prereleases = d.update_prereleases;
                self.update_skipped = d.update_skipped;
                self.gpu_mode = d.gpu_mode;
            }
        }
    }

    /// PDF preview rendering: oversampling of the displayed size and
    /// maximum pixel count of a rendered page.
    pub fn pdf_render_params(&self) -> (f32, u64) {
        match self.pdf_quality {
            0 => (0.75, 4_000_000),
            2 => (1.5, 24_000_000),
            3 => (2.0, 40_000_000),
            _ => (1.0, 12_000_000),
        }
    }

    pub fn copy_options(&self) -> crate::fs::ops::CopyOptions {
        crate::fs::ops::CopyOptions {
            verify: self.copy_verify,
            skip_errors: self.copy_skip_errors,
            queue: self.copy_queue,
            keep_dates: self.copy_keep_dates,
            buffer_kb: self.copy_buffer_kb,
            windows_engine: self.copy_engine == CopyEngine::Windows,
            persist: self.copy_resume,
            parallel: if self.copy_parallel { self.copy_parallel_threads.clamp(2, 64) } else { 1 },
            fast_delete: self.delete_fast,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_of_older_versions() {
        let load = |extra: &str| Settings::parse(&format!(r#"{{"theme":"Dark","tabs":["/a","/b"],{extra},"copy_buffer_kb":1024,"ui_scale":1.25}}"#)).unwrap();
        for extra in [
            r#""text_rendering":"Sharp""#,
            r#""text_rendering":"Unhinted","gpu_mode":"Named","gpu_name":"NVIDIA""#,
            r#""gpu_mode":{"Adapter":{"name":"NVIDIA"}}"#,
            r#""default_view":"Unknown","columns":3"#,
        ] {
            let s = load(extra);
            let expected = Settings { theme: ThemePref::Dark, tabs: vec!["/a".into(), "/b".into()], copy_buffer_kb: 1024, ui_scale: 1.25, ..Settings::default() };
            assert_eq!(s, expected, "{extra}");
        }
        // Known values stay.
        assert_eq!(load(r#""text_rendering":"Smooth","gpu_mode":"LowPower","gpu_name":"""#).gpu_mode, GpuMode::LowPower);
        assert_eq!(load(r#""text_rendering":"ClearType","gpu_mode":"Named""#).text_rendering, TextRendering::ClearType);
        assert_eq!(Settings::parse("not JSON"), None);
    }

    #[test]
    fn settings_survive_a_save() {
        let s = Settings { text_rendering: TextRendering::Smooth, gpu_mode: GpuMode::HighPerformance, lang: Some(Lang::Fr), ..Settings::default() };
        assert_eq!(Settings::parse(&serde_json::to_string(&s).unwrap()), Some(s));
    }
}
