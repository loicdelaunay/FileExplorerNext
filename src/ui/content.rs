//! File views (details, list, tiles, icons).

use crate::app::Shell;
use gpui_kit::prelude::*;
use gpui_kit::{div, AnyElement, Context, Window};
use std::path::{Path, PathBuf};

#[derive(Default)]
pub struct ContentUi {}

pub fn same_volume(paths: &[PathBuf], dest: &Path) -> bool {
    let Some(first) = paths.first() else { return true };
    #[cfg(windows)]
    {
        let root = |p: &Path| p.components().next().map(|c| c.as_os_str().to_string_lossy().to_lowercase());
        root(first) == root(dest)
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let dev = |p: &Path| std::fs::metadata(p).map(|m| m.dev()).ok();
        let parent = first.parent().unwrap_or(first);
        dev(parent) == dev(dest)
    }
    #[cfg(not(any(windows, unix)))]
    {
        let _ = (first, dest);
        true
    }
}

pub fn render(_app: &mut Shell, _window: &mut Window, _cx: &mut Context<Shell>) -> AnyElement {
    div().size_full().into_any_element()
}
