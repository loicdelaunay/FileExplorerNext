//! What Linux and macOS share: mostly features that only exist on Windows.

use std::path::{Path, PathBuf};

pub struct ShellImage {
    pub w: u32,
    pub h: u32,
    pub rgba: Vec<u8>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DefaultScope {
    User,
    Machine,
}

pub fn run_as_admin(path: &Path) -> Result<(), String> {
    super::open_path(path)
}

pub fn show_properties(_path: &Path) -> bool {
    false
}

pub fn has_native_properties() -> bool {
    false
}

pub fn spawn_new_window(path: Option<&Path>) {
    if let Ok(exe) = std::env::current_exe() {
        let mut cmd = std::process::Command::new(exe);
        // A real new window: not handed to the resident instance.
        cmd.arg(crate::instance::ARG_NEW_PROCESS);
        if let Some(p) = path {
            cmd.arg(p);
        }
        let _ = cmd.spawn();
    }
}

pub fn init_com_for_thread() {}

pub fn has_native_context_menu() -> bool {
    false
}

pub fn show_native_context_menu(_paths: &[PathBuf]) -> Result<(), String> {
    Err("not supported".into())
}

/// Windows Explorer pins only exist on Windows.
pub fn explorer_pinned_items() -> Result<(Vec<PathBuf>, Vec<PathBuf>), String> {
    Err(crate::i18n::t("Only available on Windows").to_string())
}

/// The Windows copy engine does not exist elsewhere.
pub fn has_shell_transfer() -> bool {
    false
}

pub fn shell_transfer(_srcs: &[PathBuf], _dest: &Path, _is_move: bool) -> Result<(), String> {
    Err(crate::i18n::t("Only available on Windows").to_string())
}

/// Replacing the system file manager is only supported on Windows.
pub fn can_be_default_file_manager() -> bool {
    false
}

pub fn default_file_manager_exe() -> Option<PathBuf> {
    None
}

pub fn set_default_file_manager(_exe: &Path) -> Result<(), String> {
    Err(crate::i18n::t("Only available on Windows").to_string())
}

pub fn restore_windows_explorer() -> Result<(), String> {
    Err(crate::i18n::t("Only available on Windows").to_string())
}

pub fn default_file_manager() -> Option<(PathBuf, DefaultScope)> {
    None
}

pub fn set_default_file_manager_in(_exe: &Path, _scope: DefaultScope) -> Result<(), String> {
    Err(crate::i18n::t("Only available on Windows").to_string())
}

pub fn restore_windows_explorer_in(_scope: DefaultScope) -> Result<(), String> {
    Err(crate::i18n::t("Only available on Windows").to_string())
}

pub fn run_elevated(_args: &str) -> Result<(), String> {
    Err(crate::i18n::t("Only available on Windows").to_string())
}

/// `--check`: ends at once. The updater runs a new version this way before
/// installing it: a missing library or a refused signature is seen in time.
pub fn elevated_entry(args: &[String]) -> Option<i32> {
    (args.get(1).map(String::as_str) == Some(crate::updater::ARG_CHECK)).then_some(0)
}

pub fn forward_to_explorer(_args: &[std::ffi::OsString]) -> bool {
    false
}

pub fn remember_main_thread() {}

pub fn allow_set_foreground(_pid: u32) {}

pub fn notify_dirs_changed(_dirs: &[PathBuf]) {}

/// Programs holding a file open (only Windows refuses to delete them).
pub fn locking_processes(_path: &Path) -> Vec<String> {
    Vec::new()
}

/// Windows font smoothing settings (enabled, ClearType, contrast): not here.
pub fn font_smoothing() -> Option<(bool, bool, u32)> {
    None
}

/// The window is shown through GPUI.
pub fn set_main_window(_hwnd: isize) {}

pub fn show_main_window() {}
