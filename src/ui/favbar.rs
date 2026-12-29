//! Favorites: shown at the top of the navigation pane, like pinned items.
//! Any file or folder can be added from its context menu; each favorite has
//! its own name, color and icon (see `edit_ui`).

use crate::app::Shell;
use crate::i18n::t;
use crate::settings::Favorite;
use crate::ui::icons::{self, Icon};
use crate::util;
use gpui_kit::prelude::*;
use gpui_kit::{div, AnyElement, Context, Window};
use std::path::{Path, PathBuf};

/// Icons offered in the customization dialog (stable names are persisted).
pub const ICONS: &[(&str, Icon)] = &[
    ("folder", icons::ICON_FOLDER),
    ("star", icons::ICON_STAR),
    ("favorite", icons::ICON_FAVORITE),
    ("bookmark", icons::ICON_BOOKMARK),
    ("home", icons::ICON_HOME),
    ("work", icons::ICON_WORK),
    ("code", icons::ICON_CODE),
    ("terminal", icons::ICON_TERMINAL),
    ("description", icons::ICON_DESCRIPTION),
    ("book", icons::ICON_BOOK),
    ("school", icons::ICON_SCHOOL),
    ("science", icons::ICON_SCIENCE),
    ("photo", icons::ICON_PHOTO),
    ("camera", icons::ICON_CAMERA_ALT),
    ("music", icons::ICON_MUSIC_NOTE),
    ("movie", icons::ICON_MOVIE),
    ("game", icons::ICON_VIDEOGAME_ASSET),
    ("esports", icons::ICON_SPORTS_ESPORTS),
    ("download", icons::ICON_DOWNLOAD),
    ("cloud", icons::ICON_CLOUD),
    ("archive", icons::ICON_FOLDER_ZIP),
    ("inventory", icons::ICON_INVENTORY_2),
    ("database", icons::ICON_DATABASE),
    ("build", icons::ICON_BUILD),
    ("settings", icons::ICON_SETTINGS),
    ("palette", icons::ICON_PALETTE),
    ("brush", icons::ICON_BRUSH),
    ("rocket", icons::ICON_ROCKET_LAUNCH),
    ("bolt", icons::ICON_BOLT),
    ("lightbulb", icons::ICON_LIGHTBULB),
    ("person", icons::ICON_PERSON),
    ("groups", icons::ICON_GROUPS),
    ("event", icons::ICON_EVENT),
    ("receipt", icons::ICON_RECEIPT_LONG),
    ("savings", icons::ICON_SAVINGS),
    ("cart", icons::ICON_SHOPPING_CART),
    ("flight", icons::ICON_FLIGHT),
    ("pets", icons::ICON_PETS),
    ("restaurant", icons::ICON_RESTAURANT),
    ("lock", icons::ICON_LOCK),
    ("public", icons::ICON_PUBLIC),
    ("desktop", icons::ICON_DESKTOP_WINDOWS),
];

/// Color choices for favorites.
pub const COLORS: &[[u8; 3]] = &[
    [0x1A, 0x73, 0xE8],
    [0x00, 0x89, 0x7B],
    [0x1E, 0x8E, 0x3E],
    [0x7C, 0xB3, 0x42],
    [0xF2, 0xB7, 0x05],
    [0xF2, 0x8B, 0x00],
    [0xE5, 0x39, 0x35],
    [0xD8, 0x1B, 0x60],
    [0x8E, 0x24, 0xAA],
    [0x5E, 0x35, 0xB1],
    [0x6D, 0x4C, 0x41],
    [0x54, 0x6E, 0x7A],
];

pub fn icon_by_name(name: &str) -> Icon {
    let i = ICONS.iter().find(|(n, _)| *n == name).map(|(_, i)| *i).unwrap_or(icons::ICON_FOLDER);
    icons::filled(i)
}

/// A new favorite with a sensible default name, icon and color.
pub fn make_favorite(path: &Path) -> Favorite {
    let label = crate::fs::known::display_name_for(path).unwrap_or_else(|| util::file_name_of(path));
    let is_dir = path.is_dir();
    let icon = if let Some(k) = crate::fs::known::kind_of(path) {
        match k {
            crate::fs::known::KnownKind::Desktop => "desktop",
            crate::fs::known::KnownKind::Downloads => "download",
            crate::fs::known::KnownKind::Documents => "description",
            crate::fs::known::KnownKind::Pictures => "photo",
            crate::fs::known::KnownKind::Music => "music",
            crate::fs::known::KnownKind::Videos => "movie",
            crate::fs::known::KnownKind::Home => "home",
        }
    } else if crate::archive::is_archive(path) {
        "archive"
    } else if is_dir {
        "folder"
    } else {
        "description"
    };
    let color = if is_dir { COLORS[4] } else { COLORS[0] };
    Favorite {
        path: path.to_path_buf(),
        label,
        icon: icon.to_string(),
        color,
    }
}

/// Customization dialog of a favorite (name, color, icon).
pub fn edit_body(_app: &mut Shell, _idx: usize, _window: &mut Window, _cx: &mut Context<Shell>) -> AnyElement {
    div().into_any_element()
}

pub fn add(app: &mut Shell, paths: Vec<PathBuf>) {
    let mut added = 0;
    for p in paths {
        if !app.s.favorites.iter().any(|f| util::paths_equal(&f.path, &p)) {
            let mut f = make_favorite(&p);
            // Each new favorite gets the next color of the palette.
            f.color = COLORS[(app.s.favorites.len() * 5) % COLORS.len()];
            app.s.favorites.push(f);
            added += 1;
        }
    }
    if added > 0 {
        app.s.fav_bar = true;
        app.mark_settings_dirty();
        app.toast(t("Added to favorites"));
    }
}
