//! macOS integration: Quick Look thumbnails and Finder icons, file
//! clipboard, volumes, drag and drop to other applications, Dock behaviour.

use super::ShellImage;
use crate::i18n::t;
use crate::model::{DriveInfo, DriveKind, ATTR_HIDDEN, ATTR_OFFLINE, ATTR_READONLY};
use objc2::rc::{autoreleasepool, Retained};
use objc2::runtime::{AnyObject, NSObject, NSObjectProtocol, ProtocolObject};
use objc2::{define_class, msg_send, sel, AnyThread, MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{
    NSApplication, NSDragOperation, NSDraggingContext, NSDraggingItem, NSDraggingSession, NSDraggingSource, NSEvent,
    NSEventModifierFlags, NSEventType, NSWorkspace,
};
use objc2_core_foundation::{CGPoint, CGRect, CGSize};
use objc2_core_graphics::{CGBitmapContextCreate, CGColorSpace, CGContext, CGImage, CGImageAlphaInfo, CGImageByteOrderInfo};
use objc2_foundation::{NSArray, NSError, NSLocale, NSPoint, NSString, NSUserDefaults, NSURL};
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
    for p in rgba.chunks_exact_mut(4) {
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

/// Copies what the content does not hold: extended attributes (Finder tags,
/// custom icons, resource forks) and access rights.
pub fn copy_extended(src: &Path, dst: &Path) {
    use std::os::unix::ffi::OsStrExt;
    let c = |p: &Path| std::ffi::CString::new(p.as_os_str().as_bytes());
    if let (Ok(s), Ok(d)) = (c(src), c(dst)) {
        // SAFETY: valid C strings, no state.
        unsafe { libc::copyfile(s.as_ptr(), d.as_ptr(), std::ptr::null_mut(), libc::COPYFILE_XATTR | libc::COPYFILE_ACL) };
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

pub fn ui_font_candidates() -> Vec<PathBuf> {
    ["/System/Library/Fonts/SFNS.ttf", "/System/Library/Fonts/Supplemental/Arial.ttf"].iter().map(PathBuf::from).collect()
}

/// The same variable font, drawn bolder (see `ui::fonts`).
pub fn semibold_font_candidates() -> Vec<PathBuf> {
    ["/System/Library/Fonts/SFNS.ttf", "/System/Library/Fonts/Supplemental/Arial Bold.ttf"].iter().map(PathBuf::from).collect()
}

pub fn fallback_font_candidates() -> Vec<(PathBuf, u32)> {
    vec![
        (PathBuf::from("/System/Library/Fonts/Hiragino Sans GB.ttc"), 0),
        (PathBuf::from("/System/Library/Fonts/Supplemental/Arial Unicode.ttf"), 0),
        (PathBuf::from("/System/Library/Fonts/Apple Symbols.ttf"), 0),
    ]
}

/// Lets the system favour the other threads (and the efficiency cores).
pub fn background_thread_priority() {
    // SAFETY: only affects the calling thread.
    unsafe { libc::pthread_set_qos_class_self_np(libc::qos_class_t::QOS_CLASS_UTILITY, 0) };
}

// ---------------------------------------------------------------------------
// Application: Dock, Finder, menu bar

define_class!(
    // SAFETY: NSObject has no subclassing requirements; no Drop.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "FENAppHandler"]
    struct AppHandler;

    impl AppHandler {
        /// Folders opened from the Finder ("Open with", dropped on the Dock
        /// icon, `open -a`).
        #[unsafe(method(openDocuments:reply:))]
        fn open_documents(&self, event: &AnyObject, _reply: &AnyObject) {
            let mut args = Vec::new();
            // SAFETY: NSAppleEventDescriptor methods; '----' is the direct
            // object, a list of files (indexes start at 1).
            unsafe {
                let list: Option<Retained<AnyObject>> = msg_send![event, paramDescriptorForKeyword: four(b"----")];
                if let Some(list) = list {
                    let n: isize = msg_send![&*list, numberOfItems];
                    for i in 1..=n {
                        let d: Option<Retained<AnyObject>> = msg_send![&*list, descriptorAtIndex: i];
                        let url: Option<Retained<NSURL>> = d.and_then(|d| msg_send![&*d, fileURLValue]);
                        if let Some(p) = url.and_then(|u| u.path()) {
                            args.push(p.to_string());
                        }
                    }
                }
            }
            for a in args {
                crate::events::emit(crate::events::AppEvent::Activate(vec![a]));
            }
        }

        /// "Quit" of the menu bar: through the app, which asks about an
        /// unsaved text first. Hidden, there is nothing to ask.
        #[unsafe(method(quitApp:))]
        fn quit_app(&self, sender: Option<&AnyObject>) {
            let app = NSApplication::sharedApplication(self.mtm());
            if app.isHidden() {
                app.terminate(sender);
            } else {
                crate::events::emit(crate::events::AppEvent::Quit);
            }
        }
    }

    unsafe impl NSObjectProtocol for AppHandler {}
);

fn four(s: &[u8; 4]) -> u32 {
    u32::from_be_bytes(*s)
}

/// Once the application runs: requests of the Finder, "Quit" menu.
pub fn setup_app() {
    let Some(mtm) = MainThreadMarker::new() else { return };
    // SAFETY: selectors defined above with matching signatures; the handler
    // is leaked, hence valid for ever (neither object retains it).
    unsafe {
        let handler: Retained<AppHandler> = msg_send![AppHandler::alloc(mtm), init];
        let handler: &'static AppHandler = &*Retained::into_raw(handler);
        let mgr: Retained<AnyObject> = msg_send![objc2::class!(NSAppleEventManager), sharedAppleEventManager];
        let _: () = msg_send![&*mgr, setEventHandler: handler, andSelector: sel!(openDocuments:reply:), forEventClass: four(b"aevt"), andEventID: four(b"odoc")];
        if let Some(menu) = NSApplication::sharedApplication(mtm).mainMenu() {
            for item in menu.itemArray() {
                let Some(sub) = item.submenu() else { continue };
                for it in sub.itemArray() {
                    if it.action() == Some(sel!(terminate:)) {
                        it.setTarget(Some(handler));
                        it.setAction(Some(sel!(quitApp:)));
                    }
                }
            }
        }
    }
}

/// Closing the window hides the application, as Cmd+H does: a click on its
/// Dock icon shows it again at once.
pub fn hide_main_window() -> bool {
    match MainThreadMarker::new() {
        Some(mtm) => {
            NSApplication::sharedApplication(mtm).hide(None);
            true
        }
        None => false,
    }
}

pub fn is_app_hidden() -> bool {
    MainThreadMarker::new().is_some_and(|mtm| NSApplication::sharedApplication(mtm).isHidden())
}

pub fn show_main_window() {
    dispatch2::DispatchQueue::main().exec_async(|| {
        if let Some(mtm) = MainThreadMarker::new() {
            let app = NSApplication::sharedApplication(mtm);
            app.unhide(None);
            #[allow(deprecated)]
            app.activateIgnoringOtherApps(true);
        }
    });
}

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

// ---------------------------------------------------------------------------
// Drag to other applications

define_class!(
    // SAFETY: NSObject has no subclassing requirements; no Drop.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "FENDragSource"]
    struct DragSource;

    unsafe impl NSObjectProtocol for DragSource {}

    unsafe impl NSDraggingSource for DragSource {
        #[unsafe(method(draggingSession:sourceOperationMaskForDraggingContext:))]
        fn mask(&self, _session: &NSDraggingSession, _context: NSDraggingContext) -> NSDragOperation {
            NSDragOperation::Copy | NSDragOperation::Move | NSDragOperation::Link | NSDragOperation::Generic
        }
    }
);

pub fn has_native_drag() -> bool {
    true
}

pub fn start_native_drag(paths: &[PathBuf]) -> bool {
    let Some(mtm) = MainThreadMarker::new() else { return false };
    autoreleasepool(|_| {
        let app = NSApplication::sharedApplication(mtm);
        let Some(window) = app.keyWindow().or_else(|| app.mainWindow()) else { return false };
        let Some(view) = window.contentView() else { return false };
        let at: NSPoint = window.mouseLocationOutsideOfEventStream();
        let Some(event) = NSEvent::mouseEventWithType_location_modifierFlags_timestamp_windowNumber_context_eventNumber_clickCount_pressure(
            NSEventType::LeftMouseDragged,
            at,
            NSEventModifierFlags::empty(),
            objc2_foundation::NSProcessInfo::processInfo().systemUptime(),
            window.windowNumber(),
            None,
            0,
            1,
            1.0,
        ) else {
            return false;
        };
        let p = view.convertPoint_fromView(at, None);
        let ws = NSWorkspace::sharedWorkspace();
        let items: Vec<Retained<NSDraggingItem>> = paths
            .iter()
            .enumerate()
            .map(|(i, path)| {
                let url = file_url(path);
                let item = NSDraggingItem::initWithPasteboardWriter(NSDraggingItem::alloc(), ProtocolObject::from_ref(&*url));
                // The first ones are drawn, slightly spread.
                let off = i.min(4) as f64 * 4.0;
                let frame = CGRect { origin: CGPoint { x: p.x - 16.0 + off, y: p.y - 16.0 + off }, size: CGSize { width: 32.0, height: 32.0 } };
                let icon = (i < 5).then(|| ws.iconForFile(&NSString::from_str(&path.to_string_lossy())));
                // SAFETY: an NSImage is a valid content.
                unsafe { item.setDraggingFrame_contents(frame, icon.as_deref().map(|i| i as &AnyObject)) };
                item
            })
            .collect();
        // SAFETY: plain init. Leaked: must outlive the session.
        let source: Retained<DragSource> = unsafe { msg_send![DragSource::alloc(mtm), init] };
        view.beginDraggingSessionWithItems_event_source(&NSArray::from_retained_slice(&items), &event, ProtocolObject::from_ref(&*source));
        std::mem::forget(source);
        true
    })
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

/// Explains a refusal of the privacy settings.
pub fn privacy_hint() -> String {
    t("macOS protects this folder. Allow File Explorer Next in System Settings > Privacy & Security > Full Disk Access, then restart it.").to_string()
}
