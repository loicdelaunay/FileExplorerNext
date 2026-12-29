//! Favorites: shown at the top of the navigation pane, like pinned items.
//! Any file or folder can be added from its context menu; each favorite has
//! its own name, color and icon (see `edit_body`).

use crate::app::Shell;
use crate::i18n::t;
use crate::settings::Favorite;
use crate::ui::field::Field;
use crate::ui::icons::{self, icon, Icon};
use crate::ui::theme::{self, u};
use crate::ui::{dialogs, widgets};
use crate::util;
use gpui_kit::component::input::InputEvent;
use gpui_kit::prelude::*;
use gpui_kit::{div, AnyElement, Context, KeyDownEvent, Window};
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
pub fn edit_body(app: &mut Shell, idx: usize, window: &mut Window, cx: &mut Context<Shell>) -> AnyElement {
    let p = app.pal;
    let Some(fav) = app.s.favorites.get(idx).cloned() else {
        app.dialog = None;
        return div().into_any_element();
    };
    let color = theme::rgb(fav.color[0], fav.color[1], fav.color[2]);
    if app.ui_nav.fav_name.as_ref().is_none_or(|(i, _)| *i != idx) {
        let field = Field::new(&fav.label, "", window, cx, move |app, ev, text, window, cx| match ev {
            InputEvent::Change => edit(app, idx, cx, |f| f.label = text.to_string()),
            InputEvent::PressEnter { .. } => close(app, window, cx),
            _ => {}
        });
        field.focus(window, cx);
        app.ui_nav.fav_name = Some((idx, field));
    }
    let name = app.ui_nav.fav_name.as_ref().map(|(_, f)| f.input().appearance(false).px_0().text_size(u(13.5)).text_color(p.on_surface));

    let colors = COLORS.iter().enumerate().map(|(i, c)| {
        let c = *c;
        let on = fav.color == c;
        div()
            .id(("color", i))
            .size(u(28.0))
            .rounded_full()
            .flex()
            .items_center()
            .justify_center()
            .when(on, |d| d.border(u(2.5)).border_color(p.on_surface))
            .child(
                div()
                    .flex_none()
                    .size(u(if on { 24.0 } else { 26.0 }))
                    .rounded_full()
                    .bg(theme::rgb(c[0], c[1], c[2]))
                    .flex()
                    .items_center()
                    .justify_center()
                    .when(on, |d| d.child(icon(icons::ICON_CHECK, 16.0, gpui_kit::white()))),
            )
            .on_click(cx.listener(move |app, _, _, cx| edit(app, idx, cx, |f| f.color = c)))
    });
    let icons = ICONS.iter().map(|(name, i)| {
        let on = fav.icon == *name;
        div()
            .id(*name)
            .size(u(40.0))
            .rounded(u(12.0))
            .flex()
            .items_center()
            .justify_center()
            .when(on, |d| d.bg(color.opacity(0.25)).border(u(1.5)).border_color(color))
            .when(!on, |d| d.hover(|s| s.bg(p.hover())))
            .child(icon(icons::filled(*i), 22.0, if on { color } else { p.on_surface_variant }))
            .on_click(cx.listener(move |app, _, _, cx| edit(app, idx, cx, |f| f.icon = name.to_string())))
    });
    div()
        .id("edit-favorite")
        .w(u(460.0))
        .min_h_0()
        .overflow_y_scroll()
        .on_key_down(cx.listener(|app, ev: &KeyDownEvent, window, cx| {
            if ev.keystroke.key == "escape" {
                close(app, window, cx);
                cx.stop_propagation();
            }
        }))
        .child(dialogs::title(Some(icons::ICON_STAR), t("Customize favorite")))
        .child(
            div()
                .pt(u(6.0))
                .flex()
                .items_center()
                .gap(u(16.0))
                .child(div().flex_none().size(u(56.0)).rounded(u(16.0)).bg(color.opacity(0.18)).flex().items_center().justify_center().child(icon(icon_by_name(&fav.icon), 30.0, color)))
                .child(
                    div().child(div().text_color(p.on_surface_variant).child(t("Name"))).child(
                        div().mt(u(4.0)).w(u(300.0)).h(u(30.0)).px(u(12.0)).flex().items_center().rounded(u(10.0)).bg(p.surface_highest).children(name),
                    ),
                ),
        )
        .child(div().pt(u(6.0)).max_w(u(380.0)).text_size(u(11.5)).text_color(p.on_surface_variant).text_ellipsis().line_clamp(3).child(fav.path.to_string_lossy().into_owned()))
        .child(widgets::section_title(t("Color")).pt(u(16.0)))
        .child(div().pt(u(6.0)).flex().flex_wrap().gap(u(8.0)).children(colors))
        .child(widgets::section_title(t("Icon")).pt(u(16.0)))
        .child(div().pt(u(6.0)).flex().flex_wrap().gap(u(6.0)).children(icons))
        .child(div().pt(u(18.0)).flex().justify_end().child(widgets::filled_button("close", t("Close")).on_click(cx.listener(|app, _, window, cx| close(app, window, cx)))))
        .into_any_element()
}

fn edit(app: &mut Shell, idx: usize, cx: &mut Context<Shell>, f: impl FnOnce(&mut Favorite)) {
    if let Some(fav) = app.s.favorites.get_mut(idx) {
        f(fav);
        app.mark_settings_dirty();
        cx.notify();
    }
}

fn close(app: &mut Shell, window: &mut Window, cx: &mut Context<Shell>) {
    app.dialog = None;
    app.ui_nav.fav_name = None;
    app.focus.focus(window, cx);
    cx.notify();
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
