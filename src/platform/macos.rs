//! macOS integration: Quick Look thumbnails and Finder icons, file
//! clipboard, volumes, start at login.

use super::ShellImage;
use crate::i18n::t;
use crate::model::{DriveInfo, DriveKind, ATTR_HIDDEN, ATTR_OFFLINE, ATTR_READONLY};
use objc2::rc::{autoreleasepool, Retained};
use objc2::AnyThread;
use objc2_app_kit::NSWorkspace;
use objc2_core_foundation::{CGPoint, CGRect, CGSize};
use objc2_core_graphics::{CGBitmapContextCreate, CGColorSpace, CGContext, CGImage, CGImageAlphaInfo, CGImageByteOrderInfo};
use objc2_foundation::{NSError, NSLocale, NSString, NSUserDefaults, NSURL};
use objc2_quick_look_thumbnailing::{
    QLThumbnailGenerationRequest, QLThumbnailGenerationRequestRepresentationTypes as Types, QLThumbnailGenerator, QLThumbnailRepresentation,
};
use parking_lot::Mutex;
use std::fs::Metadata;
use std::os::macos::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::process::Command;

fn file_url(path: &Path) -> Retained<NSURL> {
    NSURL::fileURLWithPath(&NSString::from_str(&path.to_string_lossy()))
}

pub fn system_locale() -> String {
    autoreleasepool(|_| NSLocale::preferredLanguages().firstObject().map(|l| l.to_string())).unwrap_or_else(|| "en".into())
}

pub fn attributes(name: &str, md: &Metadata) -> u32 {
    const UF_HIDDEN: u32 = 0x8000;
    const SF_DATALESS: u32 = 0x4000_0000;
    let flags = md.st_flags();
    let mut r = 0;
    if name.starts_with('.') || flags & UF_HIDDEN != 0 {
        r |= ATTR_HIDDEN;
    }
    if md.permissions().readonly() {
        r |= ATTR_READONLY;
    }
    if flags & SF_DATALESS != 0 {
        r |= ATTR_OFFLINE; // in iCloud (or another cloud), not on this Mac
    }
    r
}

pub fn native_type_name(_ext: &str) -> Option<String> {
    None
}

/// Folders the Finder shows as one item (applications, some documents):
/// opened with their application instead of being browsed.
pub fn is_package(path: &Path) -> bool {
    path.extension().is_some() && autoreleasepool(|_| NSWorkspace::sharedWorkspace().isFilePackageAtPath(&NSString::from_str(&path.to_string_lossy())))
}

// ---------------------------------------------------------------------------
// Opening

fn run(cmd: &mut Command) -> Result<String, String> {
    let out = cmd.output().map_err(|e| e.to_string())?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).trim_end_matches('\n').to_string())
    } else {
        Err(String::from_utf8_lossy(&out.stderr).trim().to_string())
    }
}

pub fn open_path(path: &Path) -> Result<(), String> {
    run(Command::new("/usr/bin/open").arg("--").arg(path)).map(|_| ())
}

/// Asks for an application (the system's chooser), then opens the file.
pub fn open_with(path: &Path) -> Result<(), String> {
    let path = path.to_path_buf();
    std::thread::spawn(move || {
        let script = format!("POSIX path of (choose application with prompt \"{}\" as alias)", apple_quote(&crate::util::file_name_of(&path)));
        // An error here is the user cancelling.
        let Ok(app) = run(Command::new("/usr/bin/osascript").args(["-e", "activate", "-e", &script])) else { return };
        if let Err(e) = run(Command::new("/usr/bin/open").arg("-a").arg(app).arg("--").arg(&path)) {
            crate::events::emit(crate::events::AppEvent::Toast(e));
        }
    });
    Ok(())
}

fn apple_quote(s: &str) -> String {
    s.replace('\\', "\\\\").replace('"', "\\\"")
}

pub fn open_terminal(dir: &Path) {
    let _ = Command::new("/usr/bin/open").args(["-a", "Terminal"]).arg(dir).spawn();
}

pub fn has_folder_picker() -> bool {
    true
}

pub fn pick_folder(title: &str) -> Option<PathBuf> {
    let script = format!("POSIX path of (choose folder with prompt \"{}\")", apple_quote(title));
    let p = run(Command::new("/usr/bin/osascript").args(["-e", "activate", "-e", &script])).ok()?;
    let p = if p.len() > 1 { p.trim_end_matches('/') } else { &p };
    Some(PathBuf::from(p))
}

// ---------------------------------------------------------------------------
// Clipboard (files copied in the Finder and here)

/// Files last "cut" here: macOS has no such notion on the clipboard.
static LAST_CUT: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());

pub fn set_clipboard_files(paths: &[PathBuf], cut: bool) -> bool {
    *LAST_CUT.lock() = if cut { paths.to_vec() } else { Vec::new() };
    let Ok(mut c) = arboard::Clipboard::new() else { return false };
    if paths.is_empty() {
        return c.clear().is_ok();
    }
    c.set().file_list(paths).is_ok()
}

pub fn clipboard_has_files() -> bool {
    get_clipboard_files().is_some()
}

pub fn get_clipboard_files() -> Option<(Vec<PathBuf>, bool)> {
    let files = arboard::Clipboard::new().ok()?.get().file_list().ok().filter(|f| !f.is_empty())?;
    let cut = *LAST_CUT.lock() == files;
    Some((files, cut))
}

// ---------------------------------------------------------------------------
// Thumbnails and icons (Quick Look: any thread)

pub fn supports_shell_images() -> bool {
    true
}

pub fn shell_image(path: &Path, size: u32, icon_only: bool) -> Option<ShellImage> {
    let (tx, rx) = crossbeam_channel::bounded(1);
    autoreleasepool(|_| {
        let px = CGSize { width: size as f64, height: size as f64 };
        let types = if icon_only { Types::Icon } else { Types::Thumbnail };
        let done = block2::RcBlock::new(move |rep: *mut QLThumbnailRepresentation, _err: *mut NSError| {
            // SAFETY: null, or valid during the call.
            let img = unsafe { rep.as_ref().map(|r| r.CGImage()) }.and_then(|i| to_rgba(&i));
            let _ = tx.try_send(img);
        });
        // SAFETY: documented to be callable from any thread.
        unsafe {
            let req = QLThumbnailGenerationRequest::initWithFileAtURL_size_scale_representationTypes(
                QLThumbnailGenerationRequest::alloc(),
                &file_url(path),
                px,
                1.0,
                types,
            );
            QLThumbnailGenerator::sharedGenerator().generateBestRepresentationForRequest_completionHandler(&req, &done);
        }
    });
    rx.recv_timeout(std::time::Duration::from_secs(20)).ok().flatten()
}

fn to_rgba(img: &CGImage) -> Option<ShellImage> {
    let (w, h) = (CGImage::width(Some(img)), CGImage::height(Some(img)));
    if w == 0 || h == 0 || w > 8192 || h > 8192 {
        return None;
    }
    let mut rgba = vec![0u8; w * h * 4];
    let space = CGColorSpace::new_device_rgb()?;
    let info = CGImageAlphaInfo::PremultipliedLast.0 | CGImageByteOrderInfo::Order32Big.0;
    // SAFETY: the buffer holds h rows of w * 4 bytes and outlives the context.
    let ctx = unsafe { CGBitmapContextCreate(rgba.as_mut_ptr().cast(), w, h, 8, w * 4, Some(&space), info) }?;
    let rect = CGRect { origin: CGPoint { x: 0.0, y: 0.0 }, size: CGSize { width: w as f64, height: h as f64 } };
    CGContext::draw_image(Some(&ctx), rect, Some(img));
    drop(ctx);
    for p in rgba.as_chunks_mut::<4>().0 {
        let a = p[3] as u32;
        if a != 0 && a != 255 {
            for c in &mut p[..3] {
                *c = ((*c as u32 * 255 + a / 2) / a).min(255) as u8;
            }
        }
    }
    Some(ShellImage { w: w as u32, h: h as u32, rgba })
}

// ---------------------------------------------------------------------------
// Volumes

struct Mount {
    path: PathBuf,
    fs: String,
    flags: u32,
    total: u64,
    free: u64,
}

const MNT_REMOVABLE: u32 = 0x200;
const MNT_LOCAL: u32 = 0x1000;
const MNT_DONTBROWSE: u32 = 0x10_0000;

fn mounts() -> Vec<Mount> {
    let text = |c: &[libc::c_char]| {
        let b: Vec<u8> = c.iter().take_while(|&&c| c != 0).map(|&c| c as u8).collect();
        String::from_utf8_lossy(&b).into_owned()
    };
    // SAFETY: getfsstat fills at most the size given; statfs is plain data.
    unsafe {
        let n = libc::getfsstat(std::ptr::null_mut(), 0, libc::MNT_NOWAIT);
        if n <= 0 {
            return Vec::new();
        }
        let mut v: Vec<libc::statfs> = vec![std::mem::zeroed(); n as usize + 8];
        let n = libc::getfsstat(v.as_mut_ptr(), (v.len() * size_of::<libc::statfs>()) as i32, libc::MNT_NOWAIT);
        v.truncate(n.max(0) as usize);
        v.iter()
            .map(|m| Mount {
                path: PathBuf::from(text(&m.f_mntonname)),
                fs: text(&m.f_fstypename),
                flags: m.f_flags,
                total: m.f_blocks * m.f_bsize as u64,
                free: m.f_bavail * m.f_bsize as u64,
            })
            .collect()
    }
}

pub fn list_drives() -> Vec<DriveInfo> {
    // The startup disk is a link to "/" in /Volumes, under its name.
    let root_name = std::fs::read_dir("/Volumes")
        .ok()
        .and_then(|rd| rd.flatten().find(|e| std::fs::read_link(e.path()).is_ok_and(|t| t == Path::new("/"))))
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .unwrap_or_else(|| "Macintosh HD".into());
    let mut out: Vec<DriveInfo> = mounts()
        .into_iter()
        .filter(|m| m.path == Path::new("/") || (m.path.starts_with("/Volumes") && m.flags & MNT_DONTBROWSE == 0))
        .map(|m| DriveInfo {
            label: if m.path == Path::new("/") { root_name.clone() } else { crate::util::file_name_of(&m.path) },
            kind: if m.path == Path::new("/") {
                DriveKind::Fixed
            } else if m.flags & MNT_LOCAL == 0 {
                DriveKind::Network
            } else if matches!(m.fs.as_str(), "cd9660" | "udf" | "cddafs") {
                DriveKind::CdRom
            } else if m.flags & MNT_REMOVABLE != 0 || !matches!(m.fs.as_str(), "apfs" | "hfs") {
                DriveKind::Removable
            } else {
                DriveKind::Fixed
            },
            path: m.path,
            fs: m.fs.to_uppercase(),
            total: m.total,
            free: m.free,
        })
        .collect();
    out.sort_by_key(|d| (d.path != Path::new("/"), d.label.to_lowercase()));
    out
}

/// External disk or network volume (everything mounted in /Volumes).
pub fn is_external_location(path: &Path) -> bool {
    let best = mounts().into_iter().filter(|m| path.starts_with(&m.path)).max_by_key(|m| m.path.as_os_str().len());
    best.is_some_and(|m| m.flags & MNT_LOCAL == 0 || m.path.starts_with("/Volumes"))
}

/// Copies a file at once by sharing its blocks (APFS), with its dates and
/// attributes. False: not possible here (other volume, other file system).
pub fn clone_file(src: &Path, dst: &Path) -> bool {
    let (Some(s), Some(d)) = (c_path(src), c_path(dst)) else { return false };
    // SAFETY: valid C strings, no state.
    unsafe { libc::clonefile(s.as_ptr(), d.as_ptr(), 0) == 0 }
}

fn c_path(p: &Path) -> Option<std::ffi::CString> {
    use std::os::unix::ffi::OsStrExt;
    std::ffi::CString::new(p.as_os_str().as_bytes()).ok()
}

/// Copies what the content does not hold: extended attributes (Finder tags,
/// custom icons, resource forks). Not the access rules (ACL): the one of
/// Documents, Desktop... forbids deleting, and the copy would inherit it.
pub fn copy_extended(src: &Path, dst: &Path) {
    if let (Some(s), Some(d)) = (c_path(src), c_path(dst)) {
        // SAFETY: valid C strings, no state.
        unsafe { libc::copyfile(s.as_ptr(), d.as_ptr(), std::ptr::null_mut(), libc::COPYFILE_XATTR) };
    }
}

// ---------------------------------------------------------------------------
// Appearance

pub fn accent_color() -> Option<[u8; 3]> {
    autoreleasepool(|_| {
        let d = NSUserDefaults::standardUserDefaults();
        let key = NSString::from_str("AppleAccentColor");
        // Not set: "Multicolor", drawn blue by the system.
        d.objectForKey(&key)?;
        Some(match d.integerForKey(&key) {
            -1 => [0x6E, 0x6E, 0x73],
            0 => [0xC9, 0x2A, 0x2F],
            1 => [0xB8, 0x5C, 0x00],
            2 => [0x8A, 0x6A, 0x00],
            3 => [0x2F, 0x7D, 0x32],
            5 => [0x8E, 0x3A, 0x9D],
            6 => [0xC2, 0x31, 0x7C],
            _ => [0x0B, 0x57, 0xD0],
        })
    })
}

/// Lets the system favour the other threads (and the efficiency cores).
pub fn background_thread_priority() {
    // SAFETY: only affects the calling thread.
    unsafe { libc::pthread_set_qos_class_self_np(libc::qos_class_t::QOS_CLASS_UTILITY, 0) };
}

// ---------------------------------------------------------------------------
// Start at login

fn launch_agent() -> Option<PathBuf> {
    Some(dirs::home_dir()?.join("Library/LaunchAgents/io.github.loicdelaunay.FileExplorerNext.plist"))
}

/// Exe started when the user logs in, if any.
pub fn launch_at_startup_exe() -> Option<PathBuf> {
    let text = std::fs::read_to_string(launch_agent()?).ok()?;
    let args = text.split("<array>").nth(1)?;
    let exe = args.split("<string>").nth(1)?.split("</string>").next()?;
    Some(PathBuf::from(exe.replace("&lt;", "<").replace("&gt;", ">").replace("&amp;", "&")))
}

pub fn set_launch_at_startup(exe: Option<&Path>) -> Result<(), String> {
    let file = launch_agent().ok_or("no home folder")?;
    let Some(exe) = exe else {
        return match std::fs::remove_file(&file) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.to_string()),
            _ => Ok(()),
        };
    };
    if let Some(d) = file.parent() {
        std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
    }
    let exe = exe.to_string_lossy().replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
    let body = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>Label</key><string>io.github.loicdelaunay.FileExplorerNext</string>
    <key>ProgramArguments</key>
    <array><string>{exe}</string><string>--background</string></array>
    <key>RunAtLoad</key><true/>
    <key>ProcessType</key><string>Interactive</string>
</dict>
</plist>
"#
    );
    std::fs::write(&file, body).map_err(|e| e.to_string())
}

/// Drags to other applications go through GPUI.
pub fn has_native_drag() -> bool {
    false
}

pub fn start_native_drag(_paths: &[PathBuf]) -> bool {
    false
}

// ---------------------------------------------------------------------------
// Trash (see `trashbin`)

pub fn fast_recycle(paths: &[PathBuf]) -> (Vec<PathBuf>, Vec<String>) {
    // Already a rename: everything goes through `trashbin`.
    (paths.to_vec(), Vec::new())
}

/// Item in the Trash (no separate record: the journal is pruned by itself).
pub fn trash_item_files(item: &trash::TrashItem) -> Option<(PathBuf, PathBuf)> {
    let p = PathBuf::from(&item.id);
    std::fs::symlink_metadata(&p).ok()?;
    Some((p.clone(), p))
}

/// Another way to the same files, or to other volumes: not entered when
/// walking from "/" (the disks of /Volumes are walked on their own).
pub fn is_duplicate_dir(path: &Path) -> bool {
    matches!(path.to_str(), Some("/System/Volumes" | "/Volumes" | "/.vol" | "/.nofollow" | "/.resolve"))
}

/// Why a folder cannot be read. EPERM is the answer of the privacy settings,
/// usual access rights say EACCES.
pub fn explain_denied(e: &std::io::Error) -> String {
    if e.raw_os_error() == Some(libc::EPERM) {
        privacy_hint()
    } else {
        e.to_string()
    }
}

/// Explains a refusal of the privacy settings.
pub fn privacy_hint() -> String {
    t("macOS protects this folder. Allow File Explorer Next in System Settings > Privacy & Security > Full Disk Access, then restart it.").to_string()
}
