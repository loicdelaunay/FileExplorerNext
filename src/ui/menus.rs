//! Contents of the menus.

use crate::app::Shell;
use crate::model::ViewMode;
use crate::ui::icons;
use crate::ui::menu::Entry;
use gpui_kit::Context;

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

pub fn new_menu(_app: &mut Shell, _cx: &mut Context<Shell>) -> Vec<Entry> {
    Vec::new()
}

pub fn sort_menu(_app: &mut Shell, _cx: &mut Context<Shell>) -> Vec<Entry> {
    Vec::new()
}

pub fn view_menu(_app: &mut Shell, _cx: &mut Context<Shell>) -> Vec<Entry> {
    Vec::new()
}

pub fn more_menu(_app: &mut Shell, _cx: &mut Context<Shell>) -> Vec<Entry> {
    Vec::new()
}

pub fn item_menu(_app: &mut Shell, _cx: &mut Context<Shell>) -> Vec<Entry> {
    Vec::new()
}

pub fn background_menu(_app: &mut Shell, _cx: &mut Context<Shell>) -> Vec<Entry> {
    Vec::new()
}

/// Menu bar of macOS (application, edit, view, window).
#[cfg(target_os = "macos")]
pub fn set_menu_bar(_cx: &mut gpui_kit::App) {}
