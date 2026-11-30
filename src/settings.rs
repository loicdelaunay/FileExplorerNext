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

#[derive(Clone, Debug, Serialize, Deserialize)]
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

#[derive(Clone, Debug, Serialize, Deserialize)]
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
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            theme: ThemePref::System,
            accent: if cfg!(windows) {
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
        }
    }
}

const KEY: &str = "settings.v1";

impl Settings {
    pub fn load() -> Settings {
        crate::db::get_setting(KEY)
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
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
