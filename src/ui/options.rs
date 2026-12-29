//! Options dialog.

use crate::app::Shell;
use crate::i18n::t;
use crate::util;
use gpui_kit::prelude::*;
use gpui_kit::{div, AnyElement, Context, Window};

#[derive(Default)]
pub struct OptionsUi {}

/// Adds a folder to the indexed locations; returns an error message if refused.
pub fn add_index_root(app: &mut Shell, path: std::path::PathBuf) -> Option<String> {
    if !path.is_dir() {
        return Some(format!("{} : {}", t("This folder doesn't exist"), path.display()));
    }
    if let Some(r) = app.s.index_roots.iter().find(|r| util::path_starts_with(&path, r)) {
        return Some(format!("{} ({})", t("Already indexed"), r.display()));
    }
    // A parent folder replaces the folders it contains.
    app.s.index_roots.retain(|r| !util::path_starts_with(r, &path));
    app.s.index_roots.push(path);
    None
}

/// Content of the Options dialog.
pub fn body(_app: &mut Shell, _window: &mut Window, _cx: &mut Context<Shell>) -> AnyElement {
    div().into_any_element()
}
