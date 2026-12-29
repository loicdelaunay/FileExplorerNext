use super::ShellImage;
use crate::model::{DriveInfo, DriveKind, ATTR_HIDDEN, ATTR_READONLY};
use std::fs::Metadata;
use std::path::{Path, PathBuf};

pub fn system_locale() -> String {
    for var in ["LC_ALL", "LC_MESSAGES", "LANG", "LANGUAGE"] {
        if let Ok(v) = std::env::var(var) {
            if !v.is_empty() && v != "C" && v != "POSIX" {
                return v;
            }
        }
    }
    "en".into()
}

pub fn attributes(name: &str, md: &Metadata) -> u32 {
    let mut r = 0;
    if name.starts_with('.') {
        r |= ATTR_HIDDEN;
    }
    if md.permissions().readonly() {
        r |= ATTR_READONLY;
    }
    r
}

pub fn native_type_name(_ext: &str) -> Option<String> {
    None
}

pub fn open_path(path: &Path) -> Result<(), String> {
    open::that_detached(path).map_err(|e| e.to_string())
}

pub fn open_with(path: &Path) -> Result<(), String> {
    open_path(path)
}

pub fn open_terminal(dir: &Path) {
    for term in ["x-terminal-emulator", "gnome-terminal", "konsole", "xfce4-terminal", "xterm"] {
        if std::process::Command::new(term).current_dir(dir).spawn().is_ok() {
            return;
        }
    }
}

pub fn set_clipboard_files(_paths: &[PathBuf], _cut: bool) -> bool {
    false
}

pub fn clipboard_has_files() -> bool {
    false
}

pub fn get_clipboard_files() -> Option<(Vec<PathBuf>, bool)> {
    None
}

pub fn supports_shell_images() -> bool {
    false
}

pub fn shell_image(_path: &Path, _size: u32, _icon_only: bool) -> Option<ShellImage> {
    None
}

pub fn list_drives() -> Vec<DriveInfo> {
    let mut out = Vec::new();
    let mut seen = std::collections::HashSet::new();
    let mounts = std::fs::read_to_string("/proc/mounts").unwrap_or_default();
    let mut candidates: Vec<(String, String)> = vec![("/".into(), String::new())];
    for line in mounts.lines() {
        let mut it = line.split_whitespace();
        let (Some(dev), Some(mnt), Some(fs)) = (it.next(), it.next(), it.next()) else {
            continue;
        };
        let mnt = mnt.replace("\\040", " ");
        if mnt == "/" {
            candidates[0].1 = fs.to_string();
            continue;
        }
        let interesting = dev.starts_with("/dev/")
            && (mnt.starts_with("/media/")
                || mnt.starts_with("/mnt/")
                || mnt.starts_with("/run/media/")
                || mnt == "/home");
        if interesting {
            candidates.push((mnt, fs.to_string()));
        }
    }
    for (mnt, fs) in candidates {
        if !seen.insert(mnt.clone()) {
            continue;
        }
        let (total, free) = statvfs(&mnt).unwrap_or((0, 0));
        let label = if mnt == "/" {
            crate::i18n::t("Local Disk").to_string()
        } else {
            Path::new(&mnt)
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default()
        };
        out.push(DriveInfo {
            path: PathBuf::from(&mnt),
            label,
            fs,
            total,
            free,
            kind: if mnt == "/" || mnt == "/home" {
                DriveKind::Fixed
            } else {
                DriveKind::Removable
            },
        });
    }
    out
}

fn statvfs(path: &str) -> Option<(u64, u64)> {
    let c = std::ffi::CString::new(path).ok()?;
    unsafe {
        let mut st: libc::statvfs = std::mem::zeroed();
        if libc::statvfs(c.as_ptr(), &mut st) == 0 {
            let frsize = st.f_frsize as u64;
            Some((st.f_blocks as u64 * frsize, st.f_bavail as u64 * frsize))
        } else {
            None
        }
    }
}

pub fn accent_color() -> Option<[u8; 3]> {
    None
}

pub fn ui_font_candidates() -> Vec<PathBuf> {
    [
        "/usr/share/fonts/truetype/roboto/unhinted/RobotoTTF/Roboto-Regular.ttf",
        "/usr/share/fonts/truetype/roboto/Roboto-Regular.ttf",
        "/usr/share/fonts/truetype/noto/NotoSans-Regular.ttf",
        "/usr/share/fonts/noto/NotoSans-Regular.ttf",
        "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
        "/usr/share/fonts/TTF/DejaVuSans.ttf",
    ]
    .iter()
    .map(PathBuf::from)
    .collect()
}

pub fn semibold_font_candidates() -> Vec<PathBuf> {
    [
        "/usr/share/fonts/truetype/roboto/unhinted/RobotoTTF/Roboto-Medium.ttf",
        "/usr/share/fonts/truetype/noto/NotoSans-SemiBold.ttf",
        "/usr/share/fonts/truetype/noto/NotoSans-Medium.ttf",
        "/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf",
    ]
    .iter()
    .map(PathBuf::from)
    .collect()
}

pub fn fallback_font_candidates() -> Vec<(PathBuf, u32)> {
    vec![
        (PathBuf::from("/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc"), 0),
        (PathBuf::from("/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf"), 0),
    ]
}

/// Lowers the scheduling priority of the calling thread (Linux: per-thread nice).
pub fn background_thread_priority() {
    unsafe {
        let _ = libc::nice(10);
    }
}

/// No native folder picker here (the path is typed instead).
pub fn has_folder_picker() -> bool {
    false
}

pub fn pick_folder(_title: &str) -> Option<PathBuf> {
    None
}

/// Is `path` on a removable or network file system (USB stick, NFS, SMB...)?
pub fn is_external_location(path: &Path) -> bool {
    let mounts = std::fs::read_to_string("/proc/mounts").unwrap_or_default();
    let mut best: Option<(usize, String, String)> = None;
    for line in mounts.lines() {
        let mut it = line.split_whitespace();
        let (Some(_dev), Some(mnt), Some(fs)) = (it.next(), it.next(), it.next()) else { continue };
        let mnt = mnt.replace("\\040", " ");
        if path.starts_with(&mnt) && best.as_ref().is_none_or(|b| mnt.len() > b.0) {
            best = Some((mnt.len(), mnt, fs.to_string()));
        }
    }
    let Some((_, mnt, fs)) = best else { return false };
    let network = matches!(fs.as_str(), "nfs" | "nfs4" | "cifs" | "smb3" | "smbfs" | "fuse.sshfs" | "9p" | "davfs" | "fuse.rclone" | "afs");
    let removable = mnt.starts_with("/media/") || mnt.starts_with("/run/media/") || mnt.starts_with("/mnt/");
    network || removable
}

/// Dragging files to other applications is only implemented on Windows.
pub fn has_native_drag() -> bool {
    false
}

pub fn start_native_drag(_paths: &[PathBuf]) -> bool {
    false
}

fn autostart_file() -> Option<PathBuf> {
    Some(dirs::config_dir()?.join("autostart").join("file-explorer-next.desktop"))
}

/// Exe registered in the XDG autostart folder, if any.
pub fn launch_at_startup_exe() -> Option<PathBuf> {
    let text = std::fs::read_to_string(autostart_file()?).ok()?;
    let exec = text.lines().find_map(|l| l.strip_prefix("Exec="))?;
    let exe = exec.trim().strip_prefix('"')?.split('"').next()?.to_string();
    Some(PathBuf::from(exe))
}

/// Starts `exe --background` at login (XDG autostart), or removes it.
pub fn set_launch_at_startup(exe: Option<&Path>) -> Result<(), String> {
    let file = autostart_file().ok_or("no config directory")?;
    match exe {
        Some(exe) => {
            if let Some(d) = file.parent() {
                std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
            }
            let body = format!(
                "[Desktop Entry]\nType=Application\nName=File Explorer Next\nExec=\"{}\" --background\nX-GNOME-Autostart-enabled=true\n",
                exe.display()
            );
            std::fs::write(&file, body).map_err(|e| e.to_string())
        }
        None => match std::fs::remove_file(&file) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.to_string()),
            _ => Ok(()),
        },
    }
}

/// Built-in Recycle Bin: the freedesktop trash used by the `trash` crate is
/// already a rename, so everything goes through it.
pub fn fast_recycle(paths: &[PathBuf]) -> (Vec<PathBuf>, Vec<String>) {
    (paths.to_vec(), Vec::new())
}

/// Files of a trash item (data in `files/`, record in `info/…trashinfo`).
pub fn trash_item_files(item: &trash::TrashItem) -> Option<(PathBuf, PathBuf)> {
    let info = PathBuf::from(&item.id);
    let stem = info.file_name()?.to_str()?.strip_suffix(".trashinfo")?;
    let data = info.parent()?.parent()?.join("files").join(stem);
    std::fs::symlink_metadata(&data).ok()?;
    Some((data, info))
}


/// Folders opened as one item only exist on macOS.
pub fn is_package(_path: &Path) -> bool {
    false
}
