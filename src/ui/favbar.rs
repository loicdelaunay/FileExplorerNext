//! Favorites bar: a Material "navigation rail" on the right edge of the
//! window. Any file or folder can be added from its context menu; each
//! favorite has its own name, color and icon.

use crate::app::{App, Cmd, Dialog, DragPayload};
use crate::i18n::t;
use crate::model::Location;
use crate::settings::Favorite;
use crate::ui::icons::{self, Icon};
use crate::ui::{theme, widgets};
use crate::util;
use egui::{pos2, vec2, Color32, Id, Rect, Sense, Stroke, StrokeKind, Ui};
use std::path::{Path, PathBuf};

pub const WIDTH: f32 = 84.0;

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

fn location_for(path: &Path) -> Option<Location> {
    if path.is_dir() {
        Some(Location::Folder(path.to_path_buf()))
    } else if crate::archive::is_archive(path) {
        Some(Location::Archive {
            archive: path.to_path_buf(),
            inner: String::new(),
        })
    } else {
        None
    }
}

pub fn show(app: &mut App, ui: &mut Ui) {
    let p = app.pal;
    let rect = ui.max_rect();
    ui.painter().rect_filled(rect, 0, p.bg);
    let header = Rect::from_min_size(rect.min + vec2(0.0, 4.0), vec2(rect.width(), 26.0));
    icons::paint(ui.painter(), header.center(), icons::filled(icons::ICON_STAR), 18.0, p.on_surface_variant);
    let mut y = header.max.y + 6.0;
    let favs = app.s.favorites.clone();
    let current = app.tab().loc.clone();
    let drag = egui::DragAndDrop::has_payload_of_type::<DragPayload>(ui.ctx());
    for (i, f) in favs.iter().enumerate() {
        let r = Rect::from_min_size(pos2(rect.min.x + 4.0, y), vec2(rect.width() - 8.0, 62.0));
        y += 64.0;
        if r.min.y > rect.max.y {
            break;
        }
        let resp = ui.interact(r, Id::unique(("fav", i, &f.path)), Sense::click());
        let color = Color32::from_rgb(f.color[0], f.color[1], f.color[2]);
        let active = match (&current, location_for(&f.path)) {
            (Location::Folder(c), Some(Location::Folder(fp))) => util::paths_equal(c, &fp),
            (a, Some(b)) => *a == b,
            _ => false,
        };
        let is_drop = drag && resp.contains_pointer() && f.path.is_dir();
        let pill = Rect::from_center_size(pos2(r.center().x, r.min.y + 20.0), vec2(56.0, 32.0));
        let painter = ui.painter();
        let bg = if is_drop {
            color.gamma_multiply(0.55)
        } else if active {
            color.gamma_multiply(0.38)
        } else if resp.hovered() {
            color.gamma_multiply(0.26)
        } else {
            color.gamma_multiply(0.15)
        };
        painter.rect_filled(pill, 16, bg);
        if active {
            painter.rect_stroke(pill, 16, Stroke::new(1.5, color), StrokeKind::Inside);
        }
        icons::paint(painter, pill.center(), icon_by_name(&f.icon), 22.0, color);
        let fg = if active { p.on_surface } else { p.on_surface_variant };
        let font = if active { theme::semibold(11.5) } else { theme::body(11.5) };
        let g = widgets::elided_centered(ui, &f.label, font, fg, r.width() - 4.0, 1);
        ui.painter().galley(pos2(widgets::center_x(&g, r.center().x), pill.max.y + 4.0), g, fg);
        let resp = resp.on_hover_text(f.path.to_string_lossy());
        if resp.clicked() {
            match location_for(&f.path) {
                Some(loc) => app.cmds.push(Cmd::Navigate(loc)),
                None => app.cmds.push(Cmd::OpenPath(f.path.clone())),
            }
        }
        if resp.middle_clicked() {
            if let Some(loc) = location_for(&f.path) {
                app.cmds.push(Cmd::NewTab(Some(loc)));
            }
        }
        if let Some(payload) = resp.dnd_release_payload::<DragPayload>() {
            if f.path.is_dir() {
                let copy = ui.input(|i| i.modifiers.command) || !crate::ui::content::same_volume(&payload.paths, &f.path);
                app.cmds.push(Cmd::Drop {
                    paths: payload.paths.clone(),
                    dest: f.path.clone(),
                    copy,
                });
            }
        }
        let n = favs.len();
        let path = f.path.clone();
        resp.context_menu(|ui| {
            widgets::menu_frame(ui, 240.0);
            if widgets::menu_item(ui, Some(icons::ICON_OPEN_IN_NEW), t("Open"), None, true).clicked() {
                match location_for(&path) {
                    Some(loc) => app.cmds.push(Cmd::Navigate(loc)),
                    None => app.cmds.push(Cmd::OpenPath(path.clone())),
                }
            }
            if let Some(loc) = location_for(&path) {
                if widgets::menu_item(ui, Some(icons::ICON_TAB), t("Open in new tab"), None, true).clicked() {
                    app.cmds.push(Cmd::NewTab(Some(loc)));
                }
            }
            if !path.is_dir() && widgets::menu_item(ui, Some(icons::ICON_FOLDER_OPEN), t("Open file location"), None, true).clicked() {
                app.cmds.push(Cmd::OpenLocation(path.clone()));
            }
            widgets::menu_separator(ui);
            if widgets::menu_item(ui, Some(icons::ICON_PALETTE), t("Customize..."), None, true).clicked() {
                app.dialog = Some(Dialog::EditFavorite(i));
            }
            if widgets::menu_item(ui, Some(icons::ICON_ARROW_UPWARD), t("Move up"), None, i > 0).clicked() {
                app.s.favorites.swap(i, i - 1);
                app.mark_settings_dirty();
            }
            if widgets::menu_item(ui, Some(icons::ICON_ARROW_DOWNWARD), t("Move down"), None, i + 1 < n).clicked() {
                app.s.favorites.swap(i, i + 1);
                app.mark_settings_dirty();
            }
            widgets::menu_separator(ui);
            if widgets::menu_item(ui, Some(icons::ICON_DELETE), t("Remove from favorites"), None, true).clicked() {
                app.cmds.push(Cmd::RemoveFavorite(i));
            }
        });
    }
    // "+" adds the current folder.
    if let Some(cur) = current.path().map(Path::to_path_buf) {
        let already = favs.iter().any(|f| util::paths_equal(&f.path, &cur));
        if !already {
            let r = Rect::from_center_size(pos2(rect.center().x, y + 18.0), vec2(40.0, 40.0));
            if r.max.y < rect.max.y {
                let resp = ui.put(r, |ui: &mut Ui| {
                    widgets::icon_button_sized(ui, icons::ICON_ADD, 40.0, 20.0, t("Add current folder to favorites"), true, false)
                });
                if resp.clicked() {
                    app.cmds.push(Cmd::AddFavorite(cur));
                }
            }
        }
    }
}

/// Customization dialog content (name, color, icon).
pub fn edit_ui(app: &mut App, ui: &mut Ui, idx: usize) -> bool {
    let p = app.pal;
    let Some(f) = app.s.favorites.get(idx).cloned() else { return false };
    let mut changed = false;
    let mut fav: Favorite = f;
    let color = Color32::from_rgb(fav.color[0], fav.color[1], fav.color[2]);
    ui.horizontal(|ui| {
        let (r, _) = ui.allocate_exact_size(vec2(56.0, 56.0), Sense::hover());
        ui.painter().rect_filled(r, 16, color.gamma_multiply(0.18));
        icons::paint(ui.painter(), r.center(), icon_by_name(&fav.icon), 30.0, color);
        ui.add_space(8.0);
        ui.vertical(|ui| {
            ui.label(egui::RichText::new(t("Name")).color(p.on_surface_variant));
            let resp = ui.add(egui::TextEdit::singleline(&mut fav.label).desired_width(300.0));
            changed |= resp.changed();
        });
    });
    let g = widgets::wrapped(ui, &fav.path.to_string_lossy(), theme::body(11.5), p.on_surface_variant, 380.0, 2);
    let (r, _) = ui.allocate_exact_size(g.size(), Sense::hover());
    ui.painter().galley(r.min, g, p.on_surface_variant);
    ui.add_space(10.0);
    widgets::section_title(ui, t("Color"));
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
        for c in COLORS {
            let (r, resp) = ui.allocate_exact_size(vec2(28.0, 28.0), Sense::click());
            ui.painter().circle_filled(r.center(), 13.0, Color32::from_rgb(c[0], c[1], c[2]));
            if fav.color == *c {
                ui.painter().circle_stroke(r.center(), 13.5, Stroke::new(2.5, p.on_surface));
                icons::paint(ui.painter(), r.center(), icons::ICON_CHECK, 16.0, Color32::WHITE);
            }
            if resp.clicked() {
                fav.color = *c;
                changed = true;
            }
        }
    });
    ui.add_space(10.0);
    widgets::section_title(ui, t("Icon"));
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
        for (name, icon) in ICONS {
            let (r, resp) = ui.allocate_exact_size(vec2(40.0, 40.0), Sense::click());
            let sel = fav.icon == *name;
            if sel {
                ui.painter().rect_filled(r, 12, color.gamma_multiply(0.25));
                ui.painter().rect_stroke(r, 12, Stroke::new(1.5, color), StrokeKind::Inside);
            } else if resp.hovered() {
                ui.painter().rect_filled(r, 12, p.hover());
            }
            icons::paint(ui.painter(), r.center(), icons::filled(*icon), 22.0, if sel { color } else { p.on_surface_variant });
            if resp.clicked() {
                fav.icon = name.to_string();
                changed = true;
            }
        }
    });
    if changed {
        if let Some(slot) = app.s.favorites.get_mut(idx) {
            *slot = fav;
        }
        app.mark_settings_dirty();
    }
    true
}

pub fn add(app: &mut App, paths: Vec<PathBuf>) {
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
