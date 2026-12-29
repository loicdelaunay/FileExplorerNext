#![allow(clippy::missing_safety_doc)]

use crate::model::{DriveInfo, DriveKind, ATTR_HIDDEN, ATTR_OFFLINE, ATTR_READONLY, ATTR_SYSTEM};
use std::cell::Cell;
use std::sync::atomic::{AtomicIsize, Ordering};
use std::fs::Metadata;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::os::windows::fs::MetadataExt;
use std::path::{Path, PathBuf};

use windows::core::{HSTRING, PCWSTR};
use windows::Win32::Foundation::{GlobalFree, HANDLE, HGLOBAL, HWND, POINT};
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, DeleteDC, DeleteObject, GetDIBits, GetObjectW, BITMAP, BITMAPINFO,
    BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, HBITMAP, HGDIOBJ,
};
use windows::Win32::Storage::FileSystem::{
    GetDiskFreeSpaceExW, GetDriveTypeW, GetLogicalDrives, GetVolumeInformationW,
    FILE_ATTRIBUTE_NORMAL,
};
use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE};
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, GetClipboardData, IsClipboardFormatAvailable, OpenClipboard,
    RegisterClipboardFormatW, SetClipboardData,
};
use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};
use windows::Win32::System::Ole::CF_HDROP;
use windows::Win32::UI::Shell::{
    DragQueryFileW, IShellItemImageFactory, SHCreateItemFromParsingName, SHGetFileInfoW,
    SHObjectProperties, SHOpenWithDialog, ShellExecuteExW, DROPFILES, HDROP, OAIF_ALLOW_REGISTRATION,
    OAIF_EXEC, OPENASINFO, SEE_MASK_INVOKEIDLIST, SEE_MASK_NOASYNC, SHELLEXECUTEINFOW, SHFILEINFOW,
    SHGFI_TYPENAME, SHGFI_USEFILEATTRIBUTES, SHOP_FILEPATH, SIIGBF, SIIGBF_BIGGERSIZEOK,
    SIIGBF_ICONONLY, SIIGBF_RESIZETOFIT,
};
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

fn wide(s: &std::ffi::OsStr) -> Vec<u16> {
    s.encode_wide().chain(std::iter::once(0)).collect()
}

pub fn system_locale() -> String {
    unsafe {
        let langid = windows::Win32::Globalization::GetUserDefaultUILanguage();
        match langid & 0x3ff {
            0x0c => return "fr".into(),
            0x09 => return "en".into(),
            _ => {}
        }
        let mut buf = [0u16; 85];
        let n = windows::Win32::Globalization::GetUserDefaultLocaleName(&mut buf);
        if n > 1 {
            return String::from_utf16_lossy(&buf[..(n - 1) as usize]);
        }
    }
    "en".into()
}

pub fn attributes(_name: &str, md: &Metadata) -> u32 {
    let a = md.file_attributes();
    let mut r = 0;
    if a & 0x2 != 0 {
        r |= ATTR_HIDDEN;
    }
    if a & 0x4 != 0 {
        r |= ATTR_SYSTEM;
    }
    if a & 0x1 != 0 {
        r |= ATTR_READONLY;
    }
    // FILE_ATTRIBUTE_OFFLINE | RECALL_ON_OPEN | RECALL_ON_DATA_ACCESS
    if a & (0x1000 | 0x4_0000 | 0x40_0000) != 0 {
        r |= ATTR_OFFLINE;
    }
    if a & 0x800 != 0 {
        r |= crate::model::ATTR_COMPRESSED;
    }
    if a & 0x4000 != 0 {
        r |= crate::model::ATTR_ENCRYPTED;
    }
    r
}

pub fn native_type_name(ext: &str) -> Option<String> {
    if ext.is_empty() {
        return None;
    }
    unsafe {
        let name = HSTRING::from(format!("file.{ext}"));
        let mut info = SHFILEINFOW::default();
        let ok = SHGetFileInfoW(
            &name,
            FILE_ATTRIBUTE_NORMAL,
            Some(&mut info),
            std::mem::size_of::<SHFILEINFOW>() as u32,
            SHGFI_TYPENAME | SHGFI_USEFILEATTRIBUTES,
        );
        if ok == 0 {
            return None;
        }
        let len = info.szTypeName.iter().position(|&c| c == 0).unwrap_or(0);
        if len == 0 {
            return None;
        }
        Some(String::from_utf16_lossy(&info.szTypeName[..len]))
    }
}

fn shell_execute(path: &Path, verb: Option<&str>, params: Option<&str>) -> Result<(), String> {
    unsafe {
        let file = wide(path.as_os_str());
        let verb_w = verb.map(|v| wide(std::ffi::OsStr::new(v)));
        let params_w = params.map(|v| wide(std::ffi::OsStr::new(v)));
        let dir = path.parent().map(|p| wide(p.as_os_str()));
        let mut info = SHELLEXECUTEINFOW {
            cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
            fMask: SEE_MASK_NOASYNC | if verb == Some("properties") { SEE_MASK_INVOKEIDLIST } else { 0 },
            lpVerb: verb_w.as_ref().map_or(PCWSTR::null(), |v| PCWSTR(v.as_ptr())),
            lpFile: PCWSTR(file.as_ptr()),
            lpParameters: params_w.as_ref().map_or(PCWSTR::null(), |v| PCWSTR(v.as_ptr())),
            lpDirectory: dir.as_ref().map_or(PCWSTR::null(), |v| PCWSTR(v.as_ptr())),
            nShow: SW_SHOWNORMAL.0,
            ..Default::default()
        };
        ShellExecuteExW(&mut info).map_err(|e| e.message().to_string())
    }
}

pub fn open_path(path: &Path) -> Result<(), String> {
    shell_execute(path, None, None)
}

pub fn open_with(path: &Path) -> Result<(), String> {
    unsafe {
        let file = HSTRING::from(path.as_os_str());
        let info = OPENASINFO {
            pcszFile: PCWSTR(file.as_ptr()),
            pcszClass: PCWSTR::null(),
            oaifInFlags: OAIF_EXEC | OAIF_ALLOW_REGISTRATION,
        };
        SHOpenWithDialog(None::<HWND>, &info).map_err(|e| e.message().to_string())
    }
}

pub fn run_as_admin(path: &Path) -> Result<(), String> {
    shell_execute(path, Some("runas"), None)
}

/// Shows the native Windows property sheet. Returns true if handled.
pub fn show_properties(path: &Path) -> bool {
    unsafe {
        let p = HSTRING::from(path.as_os_str());
        SHObjectProperties(None::<HWND>, SHOP_FILEPATH, &p, PCWSTR::null()).as_bool()
    }
}

pub fn has_native_properties() -> bool {
    true
}

pub fn open_terminal(dir: &Path) {
    use std::os::windows::process::CommandExt;
    const CREATE_NEW_CONSOLE: u32 = 0x0000_0010;
    if std::process::Command::new("wt.exe")
        .arg("-d")
        .arg(dir)
        .spawn()
        .is_err()
    {
        let _ = std::process::Command::new("cmd.exe")
            .current_dir(dir)
            .creation_flags(CREATE_NEW_CONSOLE)
            .spawn();
    }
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

// ---------------------------------------------------------------------------
// Clipboard (CF_HDROP + "Preferred DropEffect"), interoperable with Explorer.

fn open_clipboard_retry() -> bool {
    for _ in 0..10 {
        if unsafe { OpenClipboard(None::<HWND>) }.is_ok() {
            return true;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    false
}

pub fn set_clipboard_files(paths: &[PathBuf], cut: bool) -> bool {
    unsafe {
        if !open_clipboard_retry() {
            return false;
        }
        if paths.is_empty() {
            let ok = EmptyClipboard().is_ok();
            let _ = CloseClipboard();
            return ok;
        }
        let ok = (|| -> windows::core::Result<()> {
            EmptyClipboard()?;
            let h = hdrop_global(paths)?;
            // The clipboard owns the memory only once it accepted it.
            if let Err(e) = SetClipboardData(CF_HDROP.0 as u32, Some(HANDLE(h.0))) {
                let _ = GlobalFree(Some(h));
                return Err(e);
            }

            let fmt = RegisterClipboardFormatW(windows::core::w!("Preferred DropEffect"));
            let h2: HGLOBAL = GlobalAlloc(GMEM_MOVEABLE, 4)?;
            let p2 = GlobalLock(h2) as *mut u32;
            if !p2.is_null() {
                // DROPEFFECT_MOVE = 2, DROPEFFECT_COPY|LINK = 5 (what Explorer uses)
                *p2 = if cut { 2 } else { 5 };
                let _ = GlobalUnlock(h2);
                if let Err(e) = SetClipboardData(fmt, Some(HANDLE(h2.0))) {
                    let _ = GlobalFree(Some(h2));
                    return Err(e);
                }
            } else {
                let _ = GlobalFree(Some(h2));
            }
            Ok(())
        })()
        .is_ok();
        let _ = CloseClipboard();
        ok
    }
}

/// The classic Windows file list (CF_HDROP: DROPFILES + NUL-separated
/// UTF-16 paths), in movable global memory.
unsafe fn hdrop_global(paths: &[PathBuf]) -> windows::core::Result<HGLOBAL> {
    let mut list: Vec<u16> = Vec::new();
    for p in paths {
        list.extend(p.as_os_str().encode_wide());
        list.push(0);
    }
    list.push(0);
    let header = std::mem::size_of::<DROPFILES>();
    let total = header + list.len() * 2;
    unsafe {
        let h: HGLOBAL = GlobalAlloc(GMEM_MOVEABLE, total)?;
        let ptr = GlobalLock(h) as *mut u8;
        if ptr.is_null() {
            let e = windows::core::Error::from_thread();
            let _ = GlobalFree(Some(h));
            return Err(e);
        }
        let df = DROPFILES {
            pFiles: header as u32,
            pt: POINT { x: 0, y: 0 },
            fNC: false.into(),
            fWide: true.into(),
        };
        std::ptr::write_unaligned(ptr as *mut DROPFILES, df);
        std::ptr::copy_nonoverlapping(list.as_ptr() as *const u8, ptr.add(header), list.len() * 2);
        let _ = GlobalUnlock(h);
        Ok(h)
    }
}

pub fn clipboard_has_files() -> bool {
    unsafe { IsClipboardFormatAvailable(CF_HDROP.0 as u32).is_ok() }
}

pub fn get_clipboard_files() -> Option<(Vec<PathBuf>, bool)> {
    unsafe {
        if !clipboard_has_files() || !open_clipboard_retry() {
            return None;
        }
        let result = (|| {
            let h = GetClipboardData(CF_HDROP.0 as u32).ok()?;
            let hdrop = HDROP(h.0);
            let count = DragQueryFileW(hdrop, 0xFFFF_FFFF, None);
            let mut files = Vec::with_capacity(count as usize);
            for i in 0..count {
                let len = DragQueryFileW(hdrop, i, None) as usize;
                let mut buf = vec![0u16; len + 1];
                let n = DragQueryFileW(hdrop, i, Some(&mut buf)) as usize;
                files.push(PathBuf::from(std::ffi::OsString::from_wide(&buf[..n])));
            }
            let fmt = RegisterClipboardFormatW(windows::core::w!("Preferred DropEffect"));
            let mut cut = false;
            if let Ok(h2) = GetClipboardData(fmt) {
                let g = HGLOBAL(h2.0);
                let p = GlobalLock(g) as *const u32;
                if !p.is_null() {
                    cut = (*p & 2) != 0 && (*p & 1) == 0;
                    let _ = GlobalUnlock(g);
                }
            }
            Some((files, cut))
        })();
        let _ = CloseClipboard();
        result
    }
}

// ---------------------------------------------------------------------------
// Shell thumbnails / icons (same source as Explorer: the Windows thumbnail cache)

thread_local! {
    static COM_INIT: Cell<bool> = const { Cell::new(false) };
}

pub fn init_com_for_thread() {
    COM_INIT.with(|c| {
        if !c.get() {
            unsafe {
                let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE);
            }
            c.set(true);
        }
    });
}

pub struct ShellImage {
    pub w: u32,
    pub h: u32,
    /// RGBA, straight alpha.
    pub rgba: Vec<u8>,
}

pub fn supports_shell_images() -> bool {
    true
}

/// Gets the thumbnail (or icon when `icon_only`) of a file from the Windows shell.
pub fn shell_image(path: &Path, size: u32, icon_only: bool) -> Option<ShellImage> {
    init_com_for_thread();
    unsafe {
        let p = HSTRING::from(path.as_os_str());
        let factory: IShellItemImageFactory = SHCreateItemFromParsingName(&p, None).ok()?;
        let flags = if icon_only {
            // The icon at exactly this size (Windows picks the image designed
            // for it, like Explorer); no "bigger size OK" that would hand back
            // a 256 px image to be shrunk (blurry) or a small one padded.
            SIIGBF_ICONONLY
        } else {
            SIIGBF(SIIGBF_RESIZETOFIT.0 | SIIGBF_BIGGERSIZEOK.0)
        };
        let hbmp = factory
            .GetImage(
                windows::Win32::Foundation::SIZE {
                    cx: size as i32,
                    cy: size as i32,
                },
                flags,
            )
            .ok()?;
        let img = hbitmap_to_rgba(hbmp);
        let _ = DeleteObject(HGDIOBJ(hbmp.0));
        img
    }
}

unsafe fn hbitmap_to_rgba(hbmp: HBITMAP) -> Option<ShellImage> {
    unsafe {
        let mut bm = BITMAP::default();
        if GetObjectW(
            HGDIOBJ(hbmp.0),
            std::mem::size_of::<BITMAP>() as i32,
            Some(&mut bm as *mut _ as *mut core::ffi::c_void),
        ) == 0
        {
            return None;
        }
        let w = bm.bmWidth;
        let h = bm.bmHeight.abs();
        if w <= 0 || h <= 0 || w > 4096 || h > 4096 {
            return None;
        }
        let mut bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w,
                biHeight: -h,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut buf = vec![0u8; (w * h * 4) as usize];
        let hdc = CreateCompatibleDC(None);
        let lines = GetDIBits(
            hdc,
            hbmp,
            0,
            h as u32,
            Some(buf.as_mut_ptr() as *mut core::ffi::c_void),
            &mut bmi,
            DIB_RGB_COLORS,
        );
        let _ = DeleteDC(hdc);
        if lines == 0 {
            return None;
        }
        let has_alpha = buf.chunks_exact(4).any(|px| px[3] != 0);
        for px in buf.chunks_exact_mut(4) {
            px.swap(0, 2); // BGRA -> RGBA
            if !has_alpha {
                px[3] = 255;
            } else {
                let a = px[3] as u32;
                if a > 0 && a < 255 {
                    // premultiplied -> straight
                    px[0] = ((px[0] as u32 * 255 + a / 2) / a).min(255) as u8;
                    px[1] = ((px[1] as u32 * 255 + a / 2) / a).min(255) as u8;
                    px[2] = ((px[2] as u32 * 255 + a / 2) / a).min(255) as u8;
                }
            }
        }
        Some(ShellImage {
            w: w as u32,
            h: h as u32,
            rgba: buf,
        })
    }
}

// ---------------------------------------------------------------------------
// Drives

pub fn list_drives() -> Vec<DriveInfo> {
    let mut out = Vec::new();
    unsafe {
        // Avoid "There is no disk in the drive" system popups.
        let _ = windows::Win32::System::Diagnostics::Debug::SetErrorMode(
            windows::Win32::System::Diagnostics::Debug::SEM_FAILCRITICALERRORS,
        );
        let mask = GetLogicalDrives();
        for i in 0..26u32 {
            if mask & (1 << i) == 0 {
                continue;
            }
            let letter = (b'A' + i as u8) as char;
            let root = format!("{letter}:\\");
            let root_h = HSTRING::from(root.as_str());
            let kind = match GetDriveTypeW(&root_h) {
                2 => DriveKind::Removable,
                3 => DriveKind::Fixed,
                4 => DriveKind::Network,
                5 => DriveKind::CdRom,
                6 => DriveKind::Ram,
                _ => DriveKind::Unknown,
            };
            let mut label = [0u16; 261];
            let mut fsname = [0u16; 261];
            let mut label_s = String::new();
            let mut fs_s = String::new();
            if GetVolumeInformationW(
                &root_h,
                Some(&mut label),
                None,
                None,
                None,
                Some(&mut fsname),
            )
            .is_ok()
            {
                let l = label.iter().position(|&c| c == 0).unwrap_or(0);
                label_s = String::from_utf16_lossy(&label[..l]);
                let f = fsname.iter().position(|&c| c == 0).unwrap_or(0);
                fs_s = String::from_utf16_lossy(&fsname[..f]);
            }
            let mut free = 0u64;
            let mut total = 0u64;
            let _ = GetDiskFreeSpaceExW(&root_h, Some(&mut free), Some(&mut total), None);
            out.push(DriveInfo {
                path: PathBuf::from(root),
                label: label_s,
                fs: fs_s,
                total,
                free,
                kind,
            });
        }
    }
    out
}

/// Windows accent color (DWM), if available.
pub fn accent_color() -> Option<[u8; 3]> {
    use windows::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_DWORD};
    unsafe {
        let mut val: u32 = 0;
        let mut size: u32 = 4;
        let r = RegGetValueW(
            HKEY_CURRENT_USER,
            windows::core::w!("Software\\Microsoft\\Windows\\DWM"),
            windows::core::w!("AccentColor"),
            RRF_RT_REG_DWORD,
            None,
            Some(&mut val as *mut u32 as *mut core::ffi::c_void),
            Some(&mut size),
        );
        if r.is_ok() {
            Some([(val & 0xff) as u8, ((val >> 8) & 0xff) as u8, ((val >> 16) & 0xff) as u8])
        } else {
            None
        }
    }
}

/// Font files to try for the UI (first existing wins), then fallbacks.
pub fn ui_font_candidates() -> Vec<PathBuf> {
    let windir = std::env::var("WINDIR").unwrap_or_else(|_| "C:\\Windows".into());
    let fonts = PathBuf::from(windir).join("Fonts");
    vec![fonts.join("segoeui.ttf"), fonts.join("SegUIVar.ttf")]
}

pub fn fallback_font_candidates() -> Vec<(PathBuf, u32)> {
    let windir = std::env::var("WINDIR").unwrap_or_else(|_| "C:\\Windows".into());
    let fonts = PathBuf::from(windir).join("Fonts");
    // Symbols, CJK and Indic scripts (emoji are covered by egui's built-in font).
    vec![
        (fonts.join("seguisym.ttf"), 0),
        (fonts.join("msyh.ttc"), 0),
        (fonts.join("malgun.ttf"), 0),
        (fonts.join("Nirmala.ttc"), 0),
    ]
}

pub fn semibold_font_candidates() -> Vec<PathBuf> {
    let windir = std::env::var("WINDIR").unwrap_or_else(|_| "C:\\Windows".into());
    let fonts = PathBuf::from(windir).join("Fonts");
    vec![fonts.join("seguisb.ttf")]
}

// ---------------------------------------------------------------------------
// Native shell context menu ("Show more options")

static MAIN_HWND: AtomicIsize = AtomicIsize::new(0);

pub fn set_main_window(hwnd: isize) {
    MAIN_HWND.store(hwnd, Ordering::Relaxed);
    // Borderless window: ask DWM for Windows 11 rounded corners and the
    // native drop shadow (errors are ignored on older Windows versions).
    use windows::Win32::Graphics::Dwm::{
        DwmExtendFrameIntoClientArea, DwmSetWindowAttribute, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND,
    };
    use windows::Win32::UI::Controls::MARGINS;
    let h = HWND(hwnd as *mut core::ffi::c_void);
    unsafe {
        let pref = DWMWCP_ROUND;
        let _ = DwmSetWindowAttribute(
            h,
            DWMWA_WINDOW_CORNER_PREFERENCE,
            &pref as *const _ as *const core::ffi::c_void,
            std::mem::size_of_val(&pref) as u32,
        );
        let m = MARGINS {
            cxLeftWidth: 1,
            cxRightWidth: 1,
            cyTopHeight: 1,
            cyBottomHeight: 1,
        };
        let _ = DwmExtendFrameIntoClientArea(h, &m);
    }
}

pub fn has_native_context_menu() -> bool {
    MAIN_HWND.load(Ordering::Relaxed) != 0
}

struct MenuHandlers {
    v3: Option<windows::Win32::UI::Shell::IContextMenu3>,
    v2: Option<windows::Win32::UI::Shell::IContextMenu2>,
}

const MENU_SUBCLASS: usize = 0xFE4D;

/// Window procedure while the shell menu is open: hands the menu messages to
/// the shell. `data` points to the `MenuHandlers` of
/// `show_native_context_menu`, alive as long as the subclass is installed.
unsafe extern "system" fn menu_proc(
    hwnd: HWND,
    msg: u32,
    wp: windows::Win32::Foundation::WPARAM,
    lp: windows::Win32::Foundation::LPARAM,
    _id: usize,
    data: usize,
) -> windows::Win32::Foundation::LRESULT {
    use windows::Win32::Foundation::LRESULT;
    use windows::Win32::UI::Shell::DefSubclassProc;
    use windows::Win32::UI::WindowsAndMessaging::{WM_DRAWITEM, WM_INITMENUPOPUP, WM_MEASUREITEM, WM_MENUCHAR};
    unsafe {
        // Owner-drawn items: wParam 0 = sent by a menu.
        let ours = matches!(msg, WM_INITMENUPOPUP | WM_MENUCHAR) || (matches!(msg, WM_DRAWITEM | WM_MEASUREITEM) && wp.0 == 0);
        if ours {
            let h = &*(data as *const MenuHandlers);
            if let Some(m) = &h.v3 {
                let mut r = LRESULT(0);
                if m.HandleMenuMsg2(msg, wp, lp, Some(&mut r)).is_ok() {
                    return if msg == WM_MENUCHAR { r } else { LRESULT((msg != WM_INITMENUPOPUP) as isize) };
                }
            } else if let (Some(m), true) = (&h.v2, msg != WM_MENUCHAR) {
                if m.HandleMenuMsg(msg, wp, lp).is_ok() {
                    return LRESULT((msg != WM_INITMENUPOPUP) as isize);
                }
            }
        }
        DefSubclassProc(hwnd, msg, wp, lp)
    }
}

/// Shows the classic Windows shell context menu (with third-party entries such
/// as 7-Zip, "Send to", ...) for `paths` at the mouse position, and runs the
/// chosen command.
pub fn show_native_context_menu(paths: &[PathBuf]) -> Result<(), String> {
    use windows::core::{Interface, PCSTR};
    use windows::Win32::UI::Shell::Common::ITEMIDLIST;
    use windows::Win32::UI::Shell::{
        RemoveWindowSubclass, SetWindowSubclass,
        IContextMenu, IShellItemArray, SHCreateShellItemArrayFromIDLists, SHParseDisplayName,
        BHID_SFUIObject, CMF_EXPLORE, CMF_NORMAL, CMINVOKECOMMANDINFO, CMINVOKECOMMANDINFOEX,
        CMIC_MASK_PTINVOKE,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        CreatePopupMenu, DestroyMenu, GetCursorPos, TrackPopupMenuEx, TPM_RETURNCMD, TPM_RIGHTBUTTON,
    };
    const CMIC_MASK_UNICODE: u32 = 0x4000;
    let hwnd = HWND(MAIN_HWND.load(Ordering::Relaxed) as *mut core::ffi::c_void);
    unsafe {
        init_com_for_thread();
        let mut pidls: Vec<*mut ITEMIDLIST> = Vec::new();
        for p in paths {
            let mut pidl: *mut ITEMIDLIST = std::ptr::null_mut();
            let name = HSTRING::from(p.as_os_str());
            if SHParseDisplayName(&name, None, &mut pidl, 0, None).is_ok() && !pidl.is_null() {
                pidls.push(pidl);
            }
        }
        let result = (|| -> windows::core::Result<()> {
            if pidls.is_empty() {
                return Err(windows::core::Error::from_hresult(windows::Win32::Foundation::E_FAIL));
            }
            let list: Vec<*const ITEMIDLIST> = pidls.iter().map(|p| *p as *const ITEMIDLIST).collect();
            let array: IShellItemArray = SHCreateShellItemArrayFromIDLists(&list)?;
            let cm: IContextMenu = array.BindToHandler(None, &BHID_SFUIObject)?;
            let menu = CreatePopupMenu()?;
            if let Err(e) = cm.QueryContextMenu(menu, 0, 1, 0x7FFF, CMF_NORMAL | CMF_EXPLORE).ok() {
                let _ = DestroyMenu(menu);
                return Err(e);
            }
            let mut pt = POINT::default();
            let _ = GetCursorPos(&mut pt);
            // "Send to", "Open with" and the entries drawn by extensions are
            // filled by the shell while the menu is open.
            let handlers = MenuHandlers { v3: cm.cast().ok(), v2: cm.cast().ok() };
            let hooked = SetWindowSubclass(hwnd, Some(menu_proc), MENU_SUBCLASS, &handlers as *const MenuHandlers as usize).as_bool();
            let cmd = TrackPopupMenuEx(menu, (TPM_RETURNCMD | TPM_RIGHTBUTTON).0, pt.x, pt.y, hwnd, None).0;
            if hooked {
                let _ = RemoveWindowSubclass(hwnd, Some(menu_proc), MENU_SUBCLASS);
            }
            drop(handlers);
            let mut result = Ok(());
            if cmd > 0 {
                let id = (cmd - 1) as usize;
                let info = CMINVOKECOMMANDINFOEX {
                    cbSize: std::mem::size_of::<CMINVOKECOMMANDINFOEX>() as u32,
                    fMask: CMIC_MASK_UNICODE | CMIC_MASK_PTINVOKE,
                    hwnd,
                    lpVerb: PCSTR(id as *const u8),
                    lpVerbW: PCWSTR(id as *const u16),
                    nShow: SW_SHOWNORMAL.0,
                    ptInvoke: pt,
                    ..Default::default()
                };
                result = cm.InvokeCommand(&info as *const CMINVOKECOMMANDINFOEX as *const CMINVOKECOMMANDINFO);
            }
            let _ = DestroyMenu(menu);
            // Cancelled by the user ("No" to a question): not an error.
            match result {
                Err(e) if matches!(e.code().0 as u32, 0x8007_04C7 | 0x8027_0000) => Ok(()),
                r => r,
            }
        })();
        for p in pidls {
            windows::Win32::System::Com::CoTaskMemFree(Some(p as *const core::ffi::c_void));
        }
        result.map_err(|e| e.message().to_string())
    }
}

/// Lowers CPU and I/O priority of the calling thread (background indexing).
pub fn background_thread_priority() {
    use windows::Win32::System::Threading::{GetCurrentThread, SetThreadPriority, THREAD_MODE_BACKGROUND_BEGIN};
    unsafe {
        let _ = SetThreadPriority(GetCurrentThread(), THREAD_MODE_BACKGROUND_BEGIN);
    }
}

// ---------------------------------------------------------------------------
// Import from Windows Explorer

/// Items pinned in Windows Explorer's Quick access / Home: (folders, files).
/// Uses the shell namespace Explorer itself displays and the
/// `System.Home.IsPinned` property (Windows 11) to tell pinned items from
/// frequent ones. If that property is unknown (older Windows 10 builds), every
/// Quick access folder is returned.
pub fn explorer_pinned_items() -> Result<(Vec<PathBuf>, Vec<PathBuf>), String> {
    use windows::core::Interface;
    use windows::Win32::Foundation::PROPERTYKEY;
    use windows::Win32::UI::Shell::PropertiesSystem::PSGetPropertyKeyFromName;
    use windows::Win32::UI::Shell::{IEnumShellItems, IShellItem, IShellItem2, BHID_EnumItems, SIGDN_FILESYSPATH};
    init_com_for_thread();
    unsafe {
        let home: IShellItem = SHCreateItemFromParsingName(
            windows::core::w!("shell:::{679f85cb-0220-4080-b29b-5540cc05aab6}"),
            None,
        )
        .map_err(|e| e.message().to_string())?;
        let items: IEnumShellItems = home
            .BindToHandler(None, &BHID_EnumItems)
            .map_err(|e| e.message().to_string())?;
        let mut key = PROPERTYKEY::default();
        let has_pin_key = PSGetPropertyKeyFromName(windows::core::w!("System.Home.IsPinned"), &mut key).is_ok();
        let (mut folders, mut files) = (Vec::new(), Vec::new());
        loop {
            let mut batch: [Option<IShellItem>; 1] = [None];
            let mut fetched = 0u32;
            if items.Next(&mut batch, Some(&mut fetched)).is_err() || fetched == 0 {
                break;
            }
            let Some(item) = batch[0].take() else { break };
            let Ok(pw) = item.GetDisplayName(SIGDN_FILESYSPATH) else { continue };
            let path = PathBuf::from(pw.to_string().unwrap_or_default());
            windows::Win32::System::Com::CoTaskMemFree(Some(pw.0 as *const core::ffi::c_void));
            if path.as_os_str().is_empty() {
                continue;
            }
            let pinned = if has_pin_key {
                item.cast::<IShellItem2>()
                    .ok()
                    .and_then(|i2| i2.GetBool(&key).ok())
                    .map(|b| b.as_bool())
                    .unwrap_or(false)
            } else {
                path.is_dir()
            };
            if !pinned {
                continue;
            }
            if path.is_dir() {
                folders.push(path);
            } else if path.is_file() {
                files.push(path);
            }
        }
        Ok((folders, files))
    }
}

// ---------------------------------------------------------------------------
// Windows copy engine (IFileOperation: same dialogs/progress as Explorer)

pub fn has_shell_transfer() -> bool {
    true
}

pub fn shell_transfer(srcs: &[PathBuf], dest: &Path, is_move: bool) -> Result<(), String> {
    use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_ALL};
    use windows::Win32::UI::Shell::{
        FileOperation, IFileOperation, IFileOperationProgressSink, IShellItem, FILEOPERATION_FLAGS,
        FOFX_ADDUNDORECORD, FOF_ALLOWUNDO, FOF_NOCONFIRMMKDIR,
    };
    init_com_for_thread();
    unsafe {
        let op: IFileOperation = CoCreateInstance(&FileOperation, None, CLSCTX_ALL).map_err(|e| e.message().to_string())?;
        op.SetOperationFlags(FILEOPERATION_FLAGS(FOF_ALLOWUNDO.0 | FOF_NOCONFIRMMKDIR.0 | FOFX_ADDUNDORECORD.0))
            .map_err(|e| e.message().to_string())?;
        let hwnd = MAIN_HWND.load(Ordering::Relaxed);
        if hwnd != 0 {
            let _ = op.SetOwnerWindow(HWND(hwnd as *mut core::ffi::c_void));
        }
        let dst: IShellItem = SHCreateItemFromParsingName(&HSTRING::from(dest.as_os_str()), None)
            .map_err(|e| e.message().to_string())?;
        for s in srcs {
            let item: IShellItem = SHCreateItemFromParsingName(&HSTRING::from(s.as_os_str()), None)
                .map_err(|e| format!("{}: {}", s.display(), e.message()))?;
            let r = if is_move {
                op.MoveItem(&item, &dst, PCWSTR::null(), None::<&IFileOperationProgressSink>)
            } else {
                op.CopyItem(&item, &dst, PCWSTR::null(), None::<&IFileOperationProgressSink>)
            };
            r.map_err(|e| e.message().to_string())?;
        }
        op.PerformOperations().map_err(|e| e.message().to_string())?;
        if op.GetAnyOperationsAborted().map(|b| b.as_bool()).unwrap_or(false) {
            return Err(crate::i18n::t("The operation was cancelled.").to_string());
        }
        Ok(())
    }
}

pub fn has_folder_picker() -> bool {
    true
}

/// Native "select folder" dialog (IFileOpenDialog with FOS_PICKFOLDERS).
pub fn pick_folder(title: &str) -> Option<PathBuf> {
    use windows::Win32::System::Com::{CoCreateInstance, CoTaskMemFree, CLSCTX_INPROC_SERVER};
    use windows::Win32::UI::Shell::{FileOpenDialog, IFileOpenDialog, FOS_FORCEFILESYSTEM, FOS_PICKFOLDERS, SIGDN_FILESYSPATH};
    unsafe {
        init_com_for_thread();
        let dlg: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).ok()?;
        let opts = dlg.GetOptions().ok()?;
        dlg.SetOptions(opts | FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM).ok()?;
        let _ = dlg.SetTitle(&HSTRING::from(title));
        let hwnd = MAIN_HWND.load(Ordering::Relaxed);
        let owner = (hwnd != 0).then_some(HWND(hwnd as *mut core::ffi::c_void));
        dlg.Show(owner).ok()?; // cancelled → Err
        let item = dlg.GetResult().ok()?;
        let name = item.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
        let path = name.to_string().ok().map(PathBuf::from);
        CoTaskMemFree(Some(name.0 as *const core::ffi::c_void));
        path
    }
}

/// Is `path` on a removable drive, a USB / SD / FireWire disk (often seen as
/// "fixed"), or a network location (mapped drive or UNC path)?
pub fn is_external_location(path: &Path) -> bool {
    use windows::Win32::Storage::FileSystem::{
        CreateFileW, BusType1394, BusTypeSd, BusTypeUsb, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
        FILE_FLAGS_AND_ATTRIBUTES,
    };
    use windows::Win32::System::Ioctl::{
        PropertyStandardQuery, StorageDeviceProperty, IOCTL_STORAGE_QUERY_PROPERTY, STORAGE_DEVICE_DESCRIPTOR,
        STORAGE_PROPERTY_QUERY,
    };
    use windows::Win32::System::IO::DeviceIoControl;
    let s = path.to_string_lossy();
    if s.starts_with(r"\\?\UNC\") || (s.starts_with(r"\\") && !s.starts_with(r"\\?\") && !s.starts_with(r"\\.\")) {
        return true; // \\server\share
    }
    let s = s.trim_start_matches(r"\\?\");
    let b = s.as_bytes();
    if b.len() < 2 || b[1] != b':' {
        return false;
    }
    let letter = b[0] as char;
    unsafe {
        let root = HSTRING::from(format!("{letter}:\\"));
        // DRIVE_REMOVABLE = 2, DRIVE_REMOTE = 4, DRIVE_CDROM = 5
        if matches!(GetDriveTypeW(&root), 2 | 4 | 5) {
            return true;
        }
        // External hard disks report "fixed": ask the storage bus type.
        let dev = HSTRING::from(format!(r"\\.\{letter}:"));
        let Ok(h) = CreateFileW(&dev, 0, FILE_SHARE_READ | FILE_SHARE_WRITE, None, OPEN_EXISTING, FILE_FLAGS_AND_ATTRIBUTES(0), None) else {
            return false;
        };
        let query = STORAGE_PROPERTY_QUERY {
            PropertyId: StorageDeviceProperty,
            QueryType: PropertyStandardQuery,
            ..Default::default()
        };
        let mut desc = STORAGE_DEVICE_DESCRIPTOR::default();
        let mut got = 0u32;
        let ok = DeviceIoControl(
            h,
            IOCTL_STORAGE_QUERY_PROPERTY,
            Some(&query as *const _ as *const core::ffi::c_void),
            std::mem::size_of::<STORAGE_PROPERTY_QUERY>() as u32,
            Some(&mut desc as *mut _ as *mut core::ffi::c_void),
            std::mem::size_of::<STORAGE_DEVICE_DESCRIPTOR>() as u32,
            Some(&mut got),
            None,
        )
        .is_ok();
        let _ = windows::Win32::Foundation::CloseHandle(h);
        ok && (desc.BusType == BusTypeUsb || desc.BusType == BusTypeSd || desc.BusType == BusType1394 || desc.RemovableMedia)
    }
}

pub fn has_native_drag() -> bool {
    true
}

/// Hands a drag that left the window over to Windows (OLE drag and drop,
/// like Explorer): browsers (Google Drive...), mail clients, other Explorer
/// windows accept the files. Blocks until the drop; returns true if the
/// target accepted it.
pub fn start_native_drag(paths: &[PathBuf]) -> bool {
    use windows::Win32::System::Ole::{IDropSource, DROPEFFECT_COPY, DROPEFFECT_LINK, DROPEFFECT_MOVE};
    use windows::Win32::UI::Shell::Common::ITEMIDLIST;
    use windows::Win32::UI::Shell::{ILCreateFromPathW, ILFree, SHDoDragDrop};
    unsafe {
        let items: Vec<(&PathBuf, *mut ITEMIDLIST)> = paths
            .iter()
            .map(|p| (p, ILCreateFromPathW(&HSTRING::from(p.as_os_str()))))
            .filter(|(_, pidl)| !pidl.is_null())
            .collect();
        if items.is_empty() {
            return false;
        }
        let hwnd = HWND(MAIN_HWND.load(Ordering::Relaxed) as *mut core::ffi::c_void);
        let data = drag_data_object(&items, hwnd);
        if let Some(d) = &data {
            ensure_hdrop(d, paths);
        }
        let owner = (!hwnd.0.is_null()).then_some(hwnd);
        // Default drop source and drag image provided by the shell.
        let res = match &data {
            Some(d) => SHDoDragDrop(owner, d, None::<&IDropSource>, DROPEFFECT_COPY | DROPEFFECT_MOVE | DROPEFFECT_LINK),
            None => Err(windows::core::Error::from_thread()),
        };
        for (_, pidl) in items {
            ILFree(Some(pidl as *const ITEMIDLIST));
        }
        matches!(res, Ok(effect) if effect.0 != 0)
    }
}

/// The data object Explorer itself drags: made by the items' folder when
/// they share one (file list, file names, shell IDs, contents...), else a
/// generic shell data object (search results from several folders).
unsafe fn drag_data_object(
    items: &[(&PathBuf, *mut windows::Win32::UI::Shell::Common::ITEMIDLIST)],
    owner: HWND,
) -> Option<windows::Win32::System::Com::IDataObject> {
    use windows::Win32::System::Com::IDataObject;
    use windows::Win32::UI::Shell::Common::ITEMIDLIST;
    use windows::Win32::UI::Shell::{ILFindLastID, IShellFolder, SHBindToParent, SHCreateDataObject};
    unsafe {
        let parent = items[0].0.parent();
        if parent.is_some() && items.iter().all(|(p, _)| p.parent() == parent) {
            if let Ok(folder) = SHBindToParent::<IShellFolder>(items[0].1, None) {
                let children: Vec<*const ITEMIDLIST> = items.iter().map(|(_, pidl)| ILFindLastID(*pidl) as *const ITEMIDLIST).collect();
                if let Ok(d) = folder.GetUIObjectOf::<IDataObject>(owner, &children, None) {
                    return Some(d);
                }
            }
        }
        let abs: Vec<*const ITEMIDLIST> = items.iter().map(|(_, pidl)| *pidl as *const ITEMIDLIST).collect();
        SHCreateDataObject(None, Some(&abs), None::<&IDataObject>).ok()
    }
}

/// Browsers (Chrome: Google Drive, Gmail...) and many apps only accept the
/// classic file list (CF_HDROP); without it they show the "forbidden"
/// cursor. Added when the data object does not offer it.
unsafe fn ensure_hdrop(data: &windows::Win32::System::Com::IDataObject, paths: &[PathBuf]) {
    use windows::Win32::System::Com::{DVASPECT_CONTENT, FORMATETC, STGMEDIUM, STGMEDIUM_0, TYMED_HGLOBAL};
    unsafe {
        let fmt = FORMATETC {
            cfFormat: CF_HDROP.0,
            ptd: std::ptr::null_mut(),
            dwAspect: DVASPECT_CONTENT.0,
            lindex: -1,
            tymed: TYMED_HGLOBAL.0 as u32,
        };
        if data.QueryGetData(&fmt).is_ok() {
            return;
        }
        let Ok(h) = hdrop_global(paths) else { return };
        let medium = STGMEDIUM {
            tymed: TYMED_HGLOBAL.0 as u32,
            u: STGMEDIUM_0 { hGlobal: h },
            pUnkForRelease: std::mem::ManuallyDrop::new(None),
        };
        // fRelease: the data object owns the memory once accepted.
        if data.SetData(&fmt, &medium, true).is_err() {
            let _ = windows::Win32::Foundation::GlobalFree(Some(h));
        }
    }
}

/// Windows font smoothing settings: (enabled, ClearType, ClearType contrast
/// 1000..2200, default 1400).
pub fn font_smoothing() -> Option<(bool, bool, u32)> {
    use windows::Win32::UI::WindowsAndMessaging::{
        SystemParametersInfoW, SPI_GETFONTSMOOTHING, SPI_GETFONTSMOOTHINGCONTRAST, SPI_GETFONTSMOOTHINGTYPE,
        SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS,
    };
    unsafe {
        let none = SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0);
        let mut enabled: i32 = 1;
        SystemParametersInfoW(SPI_GETFONTSMOOTHING, 0, Some(&mut enabled as *mut _ as *mut core::ffi::c_void), none).ok()?;
        let mut kind: u32 = 2;
        let _ = SystemParametersInfoW(SPI_GETFONTSMOOTHINGTYPE, 0, Some(&mut kind as *mut _ as *mut core::ffi::c_void), none);
        let mut contrast: u32 = 1400;
        let _ = SystemParametersInfoW(SPI_GETFONTSMOOTHINGCONTRAST, 0, Some(&mut contrast as *mut _ as *mut core::ffi::c_void), none);
        // FE_FONTSMOOTHINGCLEARTYPE = 2
        Some((enabled != 0, kind == 2, contrast))
    }
}

// ---------------------------------------------------------------------------
// Default file manager
//
// Per user (HKCU, no administrator rights) or for every user (HKLM, run
// elevated through UAC). Folders, drives, "This PC" (Win+E) and the generic
// Folder "open" verb (used by "Show in folder" in Chrome and other apps) go
// to this app. Every value we change is backed up first (under
// <root>\Software\FileExplorerNext\DefaultBackup) and restored exactly.

use windows::Win32::System::Registry::HKEY;

const DFM_VERB: &str = "FileExplorerNext";
/// "This PC" (Win+E opens it).
const THIS_PC_CLSID: &str = r"Software\Classes\CLSID\{52205fd8-5dfb-447d-801a-d0b52f2e83e1}";
const BACKUP_KEY: &str = r"Software\FileExplorerNext\DefaultBackup";
/// Backup marker: the value did not exist before.
const ABSENT: &str = "\u{1}absent";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DefaultScope {
    /// Current user only (HKCU).
    User,
    /// Every user of the PC (HKLM, needs administrator rights).
    Machine,
}

fn root_of(scope: DefaultScope) -> HKEY {
    use windows::Win32::System::Registry::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};
    match scope {
        DefaultScope::User => HKEY_CURRENT_USER,
        DefaultScope::Machine => HKEY_LOCAL_MACHINE,
    }
}

fn win_err(code: windows::Win32::Foundation::WIN32_ERROR) -> String {
    windows::core::Error::from(code.to_hresult()).message().to_string()
}

fn reg_set_sz(root: HKEY, subkey: &str, name: Option<&str>, value: &str) -> Result<(), String> {
    use windows::Win32::System::Registry::{RegSetKeyValueW, REG_SZ};
    let data: Vec<u16> = value.encode_utf16().chain(std::iter::once(0)).collect();
    let sub = HSTRING::from(subkey);
    let name_h = name.map(HSTRING::from);
    let name_p = name_h.as_ref().map(|h| PCWSTR(h.as_ptr())).unwrap_or(PCWSTR::null());
    unsafe {
        let r = RegSetKeyValueW(root, &sub, name_p, REG_SZ.0, Some(data.as_ptr() as *const core::ffi::c_void), (data.len() * 2) as u32);
        if r.is_ok() { Ok(()) } else { Err(format!("{subkey}: {}", win_err(r))) }
    }
}

fn reg_get_sz(root: HKEY, subkey: &str, name: Option<&str>) -> Option<String> {
    use windows::Win32::System::Registry::{RegGetValueW, RRF_RT_REG_SZ};
    let sub = HSTRING::from(subkey);
    let name_h = name.map(HSTRING::from);
    let name_p = name_h.as_ref().map(|h| PCWSTR(h.as_ptr())).unwrap_or(PCWSTR::null());
    unsafe {
        let mut buf = vec![0u16; 2048];
        let mut size = (buf.len() * 2) as u32;
        let r = RegGetValueW(root, &sub, name_p, RRF_RT_REG_SZ, None, Some(buf.as_mut_ptr() as *mut core::ffi::c_void), Some(&mut size));
        if !r.is_ok() {
            return None;
        }
        let n = (size as usize / 2).saturating_sub(1);
        Some(String::from_utf16_lossy(&buf[..n.min(buf.len())]))
    }
}

fn reg_delete_value(root: HKEY, subkey: &str, name: Option<&str>) -> Result<(), String> {
    use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_PATH_NOT_FOUND};
    use windows::Win32::System::Registry::RegDeleteKeyValueW;
    let name_h = name.map(HSTRING::from);
    let name_p = name_h.as_ref().map(|h| PCWSTR(h.as_ptr())).unwrap_or(PCWSTR::null());
    unsafe {
        let r = RegDeleteKeyValueW(root, &HSTRING::from(subkey), name_p);
        if r.is_ok() || r == ERROR_FILE_NOT_FOUND || r == ERROR_PATH_NOT_FOUND { Ok(()) } else { Err(format!("{subkey}: {}", win_err(r))) }
    }
}

fn reg_delete_tree(root: HKEY, subkey: &str) -> Result<(), String> {
    use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_PATH_NOT_FOUND};
    use windows::Win32::System::Registry::RegDeleteTreeW;
    unsafe {
        let r = RegDeleteTreeW(root, &HSTRING::from(subkey));
        if r.is_ok() || r == ERROR_FILE_NOT_FOUND || r == ERROR_PATH_NOT_FOUND { Ok(()) } else { Err(format!("{subkey}: {}", win_err(r))) }
    }
}

/// Reads a string value with its type (REG_SZ or REG_EXPAND_SZ, unexpanded).
fn reg_get_typed(root: HKEY, subkey: &str, name: Option<&str>) -> Option<(u32, String)> {
    use windows::Win32::System::Registry::{RegGetValueW, REG_VALUE_TYPE, RRF_NOEXPAND, RRF_RT_REG_EXPAND_SZ, RRF_RT_REG_SZ};
    let sub = HSTRING::from(subkey);
    let name_h = name.map(HSTRING::from);
    let name_p = name_h.as_ref().map(|h| PCWSTR(h.as_ptr())).unwrap_or(PCWSTR::null());
    unsafe {
        let mut buf = vec![0u16; 2048];
        let mut size = (buf.len() * 2) as u32;
        let mut ty = REG_VALUE_TYPE(0);
        let r = RegGetValueW(
            root,
            &sub,
            name_p,
            RRF_RT_REG_SZ | RRF_RT_REG_EXPAND_SZ | RRF_NOEXPAND,
            Some(&mut ty),
            Some(buf.as_mut_ptr() as *mut core::ffi::c_void),
            Some(&mut size),
        );
        if !r.is_ok() {
            return None;
        }
        let n = (size as usize / 2).saturating_sub(1);
        Some((ty.0, String::from_utf16_lossy(&buf[..n.min(buf.len())])))
    }
}

fn reg_set_typed(root: HKEY, subkey: &str, name: Option<&str>, ty: u32, value: &str) -> Result<(), String> {
    use windows::Win32::System::Registry::RegSetKeyValueW;
    let data: Vec<u16> = value.encode_utf16().chain(std::iter::once(0)).collect();
    let name_h = name.map(HSTRING::from);
    let name_p = name_h.as_ref().map(|h| PCWSTR(h.as_ptr())).unwrap_or(PCWSTR::null());
    unsafe {
        let r = RegSetKeyValueW(root, &HSTRING::from(subkey), name_p, ty, Some(data.as_ptr() as *const core::ffi::c_void), (data.len() * 2) as u32);
        if r.is_ok() { Ok(()) } else { Err(format!("{subkey}: {}", win_err(r))) }
    }
}

/// Sets a value after saving its previous content and type (once) for the
/// restore. Backup format: "<type>\u{2}<value>" or ABSENT.
fn set_with_backup(root: HKEY, subkey: &str, name: Option<&str>, value: &str) -> Result<(), String> {
    let id = format!("{subkey}|{}", name.unwrap_or(""));
    if reg_get_sz(root, BACKUP_KEY, Some(&id)).is_none() {
        let prev = match reg_get_typed(root, subkey, name) {
            Some((ty, v)) => format!("{ty}\u{2}{v}"),
            None => ABSENT.to_string(),
        };
        reg_set_sz(root, BACKUP_KEY, Some(&id), &prev)?;
    }
    reg_set_sz(root, subkey, name, value)
}

fn notify_assoc_changed() {
    use windows::Win32::UI::Shell::{SHChangeNotify, SHCNE_ASSOCCHANGED, SHCNF_IDLIST};
    unsafe { SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, None, None) };
}

pub fn can_be_default_file_manager() -> bool {
    true
}

fn registered_exe(root: HKEY) -> Option<PathBuf> {
    if reg_get_sz(root, r"Software\Classes\Directory\shell", None).as_deref() != Some(DFM_VERB) {
        return None;
    }
    let cmd = reg_get_sz(root, &format!(r"Software\Classes\Directory\shell\{DFM_VERB}\command"), None)?;
    let exe = cmd.trim().strip_prefix('"')?.split('"').next()?.to_string();
    Some(PathBuf::from(exe))
}

/// Where this app is registered as the default file manager (user first).
pub fn default_file_manager() -> Option<(PathBuf, DefaultScope)> {
    registered_exe(root_of(DefaultScope::User))
        .map(|e| (e, DefaultScope::User))
        .or_else(|| registered_exe(root_of(DefaultScope::Machine)).map(|e| (e, DefaultScope::Machine)))
}

pub fn default_file_manager_exe() -> Option<PathBuf> {
    default_file_manager().map(|(e, _)| e)
}

/// Registers `exe` as the file manager in `scope` (Machine needs elevation:
/// see [`set_default_file_manager_elevated`]).
pub fn set_default_file_manager_in(exe: &Path, scope: DefaultScope) -> Result<(), String> {
    let was_ours = registered_exe(root_of(scope)).is_some();
    let res = register_file_manager(exe, scope);
    if res.is_err() && !was_ours {
        // Half registered is worse than not at all: put everything back.
        let _ = restore_windows_explorer_in(scope);
    }
    res
}

fn register_file_manager(exe: &Path, scope: DefaultScope) -> Result<(), String> {
    let root = root_of(scope);
    let exe = exe.to_string_lossy();
    let open = format!("\"{exe}\" \"%1\"");
    for class in ["Directory", "Drive"] {
        let base = format!(r"Software\Classes\{class}\shell");
        reg_set_sz(root, &format!(r"{base}\{DFM_VERB}"), None, "Open in File Explorer Next")?;
        reg_set_sz(root, &format!(r"{base}\{DFM_VERB}"), Some("Icon"), &format!("\"{exe}\",0"))?;
        reg_set_sz(root, &format!(r"{base}\{DFM_VERB}\command"), None, &open)?;
        // Default verb of the class: double-click / "open" uses ours.
        set_with_backup(root, &base, None, DFM_VERB)?;
    }
    // Generic folders: "Show in folder" (Chrome, Edge, Teams...). Virtual
    // folders (Control Panel...) are handed back to Explorer by the app.
    let folder = r"Software\Classes\Folder\shell\open\command";
    set_with_backup(root, folder, None, &open)?;
    set_with_backup(root, folder, Some("DelegateExecute"), "")?;
    // Win+E and "This PC": open the app (no argument = start page).
    let cmd = format!(r"{THIS_PC_CLSID}\shell\opennewwindow\command");
    set_with_backup(root, &cmd, None, &format!("\"{exe}\""))?;
    set_with_backup(root, &cmd, Some("DelegateExecute"), "")?;
    notify_assoc_changed();
    Ok(())
}

/// Puts back every value changed in `scope` and removes our verbs.
pub fn restore_windows_explorer_in(scope: DefaultScope) -> Result<(), String> {
    use windows::Win32::System::Registry::{RegCloseKey, RegEnumValueW, RegOpenKeyExW, KEY_READ, HKEY as Hk};
    let root = root_of(scope);
    let mut errors = Vec::new();
    // Restore the backed-up values.
    let mut entries: Vec<(String, String)> = Vec::new();
    unsafe {
        let mut key = Hk::default();
        if RegOpenKeyExW(root, &HSTRING::from(BACKUP_KEY), None, KEY_READ, &mut key).is_ok() {
            let mut i = 0u32;
            loop {
                let mut name = vec![0u16; 1024];
                let mut name_len = name.len() as u32;
                let r = RegEnumValueW(key, i, Some(windows::core::PWSTR(name.as_mut_ptr())), &mut name_len, None, None, None, None);
                if !r.is_ok() {
                    break;
                }
                let n = String::from_utf16_lossy(&name[..name_len as usize]);
                if let Some(v) = reg_get_sz(root, BACKUP_KEY, Some(&n)) {
                    entries.push((n, v));
                }
                i += 1;
            }
            let _ = RegCloseKey(key);
        }
    }
    for (id, prev) in entries {
        let (subkey, name) = id.rsplit_once('|').unwrap_or((&id, ""));
        let name = (!name.is_empty()).then_some(name);
        let r = if prev == ABSENT {
            reg_delete_value(root, subkey, name)
        } else if let Some((ty, v)) = prev.split_once('\u{2}').and_then(|(t, v)| t.parse::<u32>().ok().map(|t| (t, v))) {
            reg_set_typed(root, subkey, name, ty, v)
        } else {
            reg_set_sz(root, subkey, name, &prev)
        };
        if let Err(e) = r {
            errors.push(e);
        }
    }
    let restored = errors.is_empty();
    // Remove our own keys.
    for class in ["Directory", "Drive"] {
        // Older versions set the default verb without a backup.
        let base = format!(r"Software\Classes\{class}\shell");
        if reg_get_sz(root, &base, None).as_deref() == Some(DFM_VERB) {
            let _ = reg_delete_value(root, &base, None);
        }
        if let Err(e) = reg_delete_tree(root, &format!(r"{base}\{DFM_VERB}")) {
            errors.push(e);
        }
    }
    if scope == DefaultScope::User {
        // Pure overrides in HKCU: whole keys can go (never under HKLM).
        let _ = reg_delete_tree(root, &format!(r"{THIS_PC_CLSID}\shell\opennewwindow"));
        let _ = reg_delete_tree(root, r"Software\Classes\Folder\shell\open\command");
    }
    if restored {
        // Otherwise kept: the original values can be restored later.
        let _ = reg_delete_tree(root, BACKUP_KEY);
    }
    notify_assoc_changed();
    if errors.is_empty() { Ok(()) } else { Err(errors.join("\n")) }
}

/// Per-user registration (no elevation).
pub fn set_default_file_manager(exe: &Path) -> Result<(), String> {
    set_default_file_manager_in(exe, DefaultScope::User)
}

/// Restores Explorer wherever this app is registered (machine-wide needs elevation).
pub fn restore_windows_explorer() -> Result<(), String> {
    restore_windows_explorer_in(DefaultScope::User)
}

/// Runs this exe elevated (UAC prompt) with `args` and waits for it.
pub fn run_elevated(args: &str) -> Result<(), String> {
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Threading::{GetExitCodeProcess, WaitForSingleObject, INFINITE};
    use windows::Win32::UI::Shell::{ShellExecuteExW, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW};
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let file = HSTRING::from(exe.as_os_str());
    let params = HSTRING::from(args);
    let verb = HSTRING::from("runas");
    let hwnd = MAIN_HWND.load(Ordering::Relaxed);
    let mut info = SHELLEXECUTEINFOW {
        cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOCLOSEPROCESS,
        hwnd: HWND(hwnd as *mut core::ffi::c_void),
        lpVerb: PCWSTR(verb.as_ptr()),
        lpFile: PCWSTR(file.as_ptr()),
        lpParameters: PCWSTR(params.as_ptr()),
        nShow: 0,
        ..Default::default()
    };
    unsafe {
        ShellExecuteExW(&mut info).map_err(|e| e.message().to_string())?; // refused UAC -> error
        if info.hProcess.is_invalid() {
            return Ok(());
        }
        WaitForSingleObject(info.hProcess, INFINITE);
        let mut code = 0u32;
        let _ = GetExitCodeProcess(info.hProcess, &mut code);
        let _ = CloseHandle(info.hProcess);
        if code == 0 { Ok(()) } else { Err(format!("exit code {code}")) }
    }
}

/// Command-line entry points used by the elevated instance.
pub fn elevated_entry(args: &[String]) -> Option<i32> {
    let scope = match args.get(1).map(String::as_str) {
        Some("--fen-default-machine") => (true, DefaultScope::Machine),
        Some("--fen-restore-machine") => (false, DefaultScope::Machine),
        _ => return None,
    };
    let r = match scope {
        (true, sc) => std::env::current_exe().map_err(|e| e.to_string()).and_then(|exe| set_default_file_manager_in(&exe, sc)),
        (false, sc) => restore_windows_explorer_in(sc),
    };
    Some(if r.is_ok() { 0 } else { 1 })
}

/// Hands virtual folders (Control Panel, "::{CLSID}", "shell:...") back to
/// Explorer, since the generic Folder verb may send them here.
pub fn forward_to_explorer(args: &[std::ffi::OsString]) -> bool {
    let Some(first) = args.get(1) else { return false };
    let s = first.to_string_lossy();
    if !(s.starts_with("::") || s.to_ascii_lowercase().starts_with("shell:")) {
        return false;
    }
    let windir = std::env::var("WINDIR").unwrap_or_else(|_| r"C:\Windows".into());
    std::process::Command::new(format!(r"{windir}\explorer.exe")).args(&args[1..]).spawn().is_ok()
}

// ---------------------------------------------------------------------------
// Background residency: show / hide the main window from any thread, launch
// at Windows startup.

static MAIN_TID: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

/// Called from main(): the UI thread owns the window.
pub fn remember_main_thread() {
    use windows::Win32::System::Threading::GetCurrentThreadId;
    MAIN_TID.store(unsafe { GetCurrentThreadId() }, Ordering::Relaxed);
}

/// The main window, even before the first frame (started hidden).
fn main_window() -> Option<HWND> {
    use windows::core::BOOL;
    use windows::Win32::Foundation::LPARAM;
    use windows::Win32::UI::WindowsAndMessaging::{EnumThreadWindows, GetWindowTextW};
    let h = MAIN_HWND.load(Ordering::Relaxed);
    if h != 0 {
        return Some(HWND(h as *mut core::ffi::c_void));
    }
    unsafe extern "system" fn find(hwnd: HWND, out: LPARAM) -> BOOL {
        let mut buf = [0u16; 64];
        let n = unsafe { GetWindowTextW(hwnd, &mut buf) } as usize;
        if String::from_utf16_lossy(&buf[..n]) == "File Explorer" {
            unsafe { *(out.0 as *mut isize) = hwnd.0 as isize };
            return BOOL(0); // stop
        }
        BOOL(1)
    }
    let tid = MAIN_TID.load(Ordering::Relaxed);
    if tid == 0 {
        return None;
    }
    let mut found: isize = 0;
    unsafe {
        let _ = EnumThreadWindows(tid, Some(find), LPARAM(&mut found as *mut isize as isize));
    }
    (found != 0).then_some(HWND(found as *mut core::ffi::c_void))
}

/// Hides the window (the process keeps running). Returns false if not done.
pub fn hide_main_window() -> bool {
    use windows::Win32::UI::WindowsAndMessaging::{ShowWindow, SW_HIDE};
    match main_window() {
        Some(h) => {
            unsafe {
                let _ = ShowWindow(h, SW_HIDE);
            }
            true
        }
        None => false,
    }
}

/// Shows the (possibly hidden or minimized) window and brings it to the front.
pub fn show_main_window() {
    use windows::Win32::UI::WindowsAndMessaging::{IsIconic, SetForegroundWindow, ShowWindow, SW_RESTORE, SW_SHOW};
    if let Some(h) = main_window() {
        unsafe {
            let _ = ShowWindow(h, if IsIconic(h).as_bool() { SW_RESTORE } else { SW_SHOW });
            let _ = SetForegroundWindow(h);
        }
    }
}

/// Lets process `pid` take the foreground (we are the process the user just started).
pub fn allow_set_foreground(pid: u32) {
    use windows::Win32::UI::WindowsAndMessaging::AllowSetForegroundWindow;
    unsafe {
        let _ = AllowSetForegroundWindow(pid);
    }
}

const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const RUN_VALUE: &str = "FileExplorerNext";

/// Exe registered to start with Windows (current user), if any.
pub fn launch_at_startup_exe() -> Option<PathBuf> {
    use windows::Win32::System::Registry::HKEY_CURRENT_USER;
    let cmd = reg_get_sz(HKEY_CURRENT_USER, RUN_KEY, Some(RUN_VALUE))?;
    let exe = cmd.trim().strip_prefix('"')?.split('"').next()?.to_string();
    Some(PathBuf::from(exe))
}

/// Starts `exe --background` when the user signs in (or removes it).
pub fn set_launch_at_startup(exe: Option<&Path>) -> Result<(), String> {
    use windows::Win32::System::Registry::HKEY_CURRENT_USER;
    match exe {
        Some(exe) => reg_set_sz(HKEY_CURRENT_USER, RUN_KEY, Some(RUN_VALUE), &format!("\"{}\" --background", exe.display())),
        None => reg_delete_value(HKEY_CURRENT_USER, RUN_KEY, Some(RUN_VALUE)),
    }
}

// ---------------------------------------------------------------------------
// Built-in delete engine: direct Recycle Bin, programs locking a file

/// SID of the current user ("S-1-5-21-…"), names its Recycle Bin folders.
fn user_sid() -> Option<String> {
    use std::sync::OnceLock;
    use windows::core::PWSTR;
    use windows::Win32::Foundation::{CloseHandle, LocalFree, HLOCAL};
    use windows::Win32::Security::Authorization::ConvertSidToStringSidW;
    use windows::Win32::Security::{GetTokenInformation, TokenUser, TOKEN_QUERY, TOKEN_USER};
    use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
    static SID: OnceLock<Option<String>> = OnceLock::new();
    SID.get_or_init(|| unsafe {
        let mut token = HANDLE::default();
        OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token).ok()?;
        let mut len = 0u32;
        let _ = GetTokenInformation(token, TokenUser, None, 0, &mut len);
        // u64 buffer: TOKEN_USER holds pointers and must be aligned.
        let mut buf = vec![0u64; (len as usize).div_ceil(8).max(8)];
        let got = GetTokenInformation(token, TokenUser, Some(buf.as_mut_ptr() as *mut core::ffi::c_void), (buf.len() * 8) as u32, &mut len);
        let _ = CloseHandle(token);
        got.ok()?;
        let user = &*(buf.as_ptr() as *const TOKEN_USER);
        let mut s = PWSTR::null();
        ConvertSidToStringSidW(user.User.Sid, &mut s).ok()?;
        let out = s.to_string().ok();
        let _ = LocalFree(Some(HLOCAL(s.0 as *mut core::ffi::c_void)));
        out
    })
    .clone()
}

fn reg_get_dword(root: HKEY, subkey: &str, name: &str) -> Option<u32> {
    use windows::Win32::System::Registry::{RegGetValueW, RRF_RT_REG_DWORD};
    let sub = HSTRING::from(subkey);
    let name = HSTRING::from(name);
    unsafe {
        let mut val: u32 = 0;
        let mut size: u32 = 4;
        RegGetValueW(root, &sub, &name, RRF_RT_REG_DWORD, None, Some(&mut val as *mut u32 as *mut core::ffi::c_void), Some(&mut size))
            .is_ok()
            .then_some(val)
    }
}

/// "Don't move files to the Recycle Bin" for the volume mounted at `root`
/// (or for everything, by policy).
fn recycle_bin_disabled(root: &str) -> bool {
    use windows::Win32::Storage::FileSystem::GetVolumeNameForVolumeMountPointW;
    use windows::Win32::System::Registry::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};
    let policy = r"Software\Microsoft\Windows\CurrentVersion\Policies\Explorer";
    if reg_get_dword(HKEY_CURRENT_USER, policy, "NoRecycleFiles") == Some(1)
        || reg_get_dword(HKEY_LOCAL_MACHINE, policy, "NoRecycleFiles") == Some(1)
    {
        return true;
    }
    let mut vol = [0u16; 64];
    if unsafe { GetVolumeNameForVolumeMountPointW(&HSTRING::from(root), &mut vol) }.is_ok() {
        let v = String::from_utf16_lossy(&vol[..vol.iter().position(|&c| c == 0).unwrap_or(vol.len())]);
        if let (Some(a), Some(b)) = (v.find('{'), v.find('}')) {
            let key = format!(r"Software\Microsoft\Windows\CurrentVersion\Explorer\BitBucket\Volume\{}", &v[a..=b]);
            if reg_get_dword(HKEY_CURRENT_USER, &key, "NukeOnDelete") == Some(1) {
                return true;
            }
        }
    }
    false
}

/// Recycle Bin folder of the user on the volume holding `p`, when items can
/// be moved there directly: local fixed drive, Recycle Bin on, folder made.
fn recycle_bin_for(p: &Path, sid: &str, cache: &mut std::collections::HashMap<String, Option<PathBuf>>) -> Option<PathBuf> {
    use windows::Win32::Storage::FileSystem::GetVolumePathNameW;
    let mut buf = [0u16; 1024];
    unsafe { GetVolumePathNameW(&HSTRING::from(p.as_os_str()), &mut buf) }.ok()?;
    let root = String::from_utf16_lossy(&buf[..buf.iter().position(|&c| c == 0).unwrap_or(buf.len())]);
    cache
        .entry(root.to_lowercase())
        .or_insert_with(|| {
            // DRIVE_FIXED: removable and network drives have no Recycle Bin.
            if unsafe { GetDriveTypeW(&HSTRING::from(root.as_str())) } != 3 || recycle_bin_disabled(&root) {
                return None;
            }
            // Made (with its permissions) by Windows the first time something
            // is recycled on the drive: otherwise let the shell do it.
            let bin = PathBuf::from(&root).join("$Recycle.Bin").join(sid);
            bin.is_dir().then_some(bin)
        })
        .clone()
}

fn shell_notify(event: windows::Win32::UI::Shell::SHCNE_ID, path: &Path) {
    use windows::Win32::UI::Shell::{SHChangeNotify, SHCNF_PATHW};
    let w = wide(path.as_os_str());
    unsafe { SHChangeNotify(event, SHCNF_PATHW, Some(w.as_ptr() as *const core::ffi::c_void), None) };
}

/// Built-in Recycle Bin: moves each item straight into
/// `X:\$Recycle.Bin\<SID>` as `$R……` with its `$I……` record, as the shell
/// does, but without walking the whole content first (the shell measures
/// everything before recycling a folder): a rename, instant even for a huge
/// folder. The size of folders is written afterwards in the background.
/// Returns the items to send through the shell (network / removable drive,
/// Recycle Bin off, …) and the errors of items that are in use.
pub fn fast_recycle(paths: &[PathBuf]) -> (Vec<PathBuf>, Vec<String>) {
    use windows::Win32::UI::Shell::{SHCNE_DELETE, SHCNE_RMDIR, SHCNE_UPDATEDIR};
    let Some(sid) = user_sid() else { return (paths.to_vec(), Vec::new()) };
    let mut cache = std::collections::HashMap::new();
    let mut rest = Vec::new();
    let mut errors = Vec::new();
    let mut to_size = Vec::new();
    let mut bins: Vec<PathBuf> = Vec::new();
    for p in paths {
        let s = p.to_string_lossy();
        let Ok(md) = std::fs::symlink_metadata(p) else {
            rest.push(p.clone());
            continue;
        };
        // \\server\share and verbatim paths: let the shell decide.
        let bin = if s.starts_with(r"\\") { None } else { recycle_bin_for(p, &sid, &mut cache) };
        let Some(bin) = bin.filter(|b| !crate::util::path_starts_with(b, p) && !crate::util::path_starts_with(p, b)) else {
            rest.push(p.clone());
            continue;
        };
        let is_dir = md.is_dir();
        let ext = if md.is_file() {
            p.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default()
        } else {
            String::new()
        };
        let original: Vec<u16> = p.as_os_str().encode_wide().collect();
        let when = crate::fs::fastdel::filetime_now();
        let size = if md.is_file() { md.len() } else { 0 };
        let mut outcome = None;
        for _ in 0..32 {
            let tag = crate::fs::fastdel::random_tag();
            let r = bin.join(format!("$R{tag}{ext}"));
            let i = bin.join(format!("$I{tag}{ext}"));
            if std::fs::symlink_metadata(&r).is_ok() || std::fs::symlink_metadata(&i).is_ok() {
                continue;
            }
            // Record first: a crash in between leaves an empty entry, never
            // a hidden file without a record.
            if std::fs::write(&i, crate::fs::fastdel::recycle_info(&original, size, when)).is_err() {
                break;
            }
            outcome = Some(match std::fs::rename(p, &r) {
                Ok(()) => Ok((r, i)),
                Err(e) => {
                    let _ = std::fs::remove_file(&i);
                    Err(e)
                }
            });
            break;
        }
        match outcome {
            Some(Ok((r, i))) => {
                shell_notify(if is_dir { SHCNE_RMDIR } else { SHCNE_DELETE }, p);
                if !bins.contains(&bin) {
                    bins.push(bin.clone());
                }
                if is_dir {
                    to_size.push((r, i, original, when));
                }
            }
            Some(Err(e)) if crate::fs::fastdel::in_use(&e) => {
                // Open in a program (the shell would fail too): say which one.
                // Nobody found (permissions?): let the shell try.
                let who = locking_processes(p);
                if who.is_empty() {
                    rest.push(p.clone());
                } else {
                    errors.push(format!("{}: {}\n    {} {}", crate::util::file_name_of(p), e, crate::i18n::t("In use by:"), who.join(", ")));
                }
            }
            _ => rest.push(p.clone()),
        }
    }
    for b in &bins {
        shell_notify(SHCNE_UPDATEDIR, b);
    }
    if !to_size.is_empty() {
        std::thread::Builder::new()
            .name("recycle-size".into())
            .spawn(move || {
                crate::platform::background_thread_priority();
                let cancel = std::sync::atomic::AtomicBool::new(false);
                for (r, i, original, when) in to_size {
                    let (bytes, _, _) = crate::fs::walk::measure(std::slice::from_ref(&r), &cancel, |_, _, _| {});
                    // Not recreated if the item was restored or purged meanwhile.
                    if r.exists() {
                        if let Ok(mut f) = std::fs::OpenOptions::new().write(true).truncate(true).open(&i) {
                            let _ = std::io::Write::write_all(&mut f, &crate::fs::fastdel::recycle_info(&original, bytes, when));
                        }
                    }
                }
            })
            .ok();
    }
    (rest, errors)
}

/// Files of a Recycle Bin item (data `$R…`, record `$I…`) when it can be
/// purged directly.
pub fn trash_item_files(item: &trash::TrashItem) -> Option<(PathBuf, PathBuf)> {
    let r = PathBuf::from(&item.id);
    let name = r.file_name()?.to_str()?;
    if !name.get(..2)?.eq_ignore_ascii_case("$R") {
        return None;
    }
    let bin = r.parent()?;
    if !bin.file_name()?.to_str()?.starts_with("S-1-") || !bin.parent()?.file_name()?.to_str()?.eq_ignore_ascii_case("$Recycle.Bin") {
        return None;
    }
    std::fs::symlink_metadata(&r).ok()?;
    Some((r.clone(), bin.join(format!("$I{}", &name[2..]))))
}

/// Tells Explorer (desktop Recycle Bin icon, open windows) that these
/// folders changed.
pub fn notify_dirs_changed(dirs: &[PathBuf]) {
    for d in dirs {
        shell_notify(windows::Win32::UI::Shell::SHCNE_UPDATEDIR, d);
    }
}

/// Programs that have `path` open (Restart Manager), e.g.
/// "Microsoft Word (WINWORD.EXE, PID 4312)". For a folder, the files inside
/// are checked (up to a few thousand).
pub fn locking_processes(path: &Path) -> Vec<String> {
    use windows::core::PWSTR;
    use windows::Win32::Foundation::{CloseHandle, ERROR_MORE_DATA};
    use windows::Win32::System::RestartManager::{
        RmEndSession, RmGetList, RmRegisterResources, RmService, RmStartSession, CCH_RM_SESSION_KEY, RM_PROCESS_INFO,
    };
    use windows::Win32::System::Threading::{OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION};
    let mut files = Vec::new();
    if path.is_dir() {
        let mut stack = vec![path.to_path_buf()];
        while let Some(d) = stack.pop() {
            let Ok(rd) = std::fs::read_dir(&d) else { continue };
            for e in rd.flatten() {
                match e.file_type() {
                    Ok(t) if t.is_dir() => stack.push(e.path()),
                    Ok(_) => files.push(e.path()),
                    Err(_) => {}
                }
                if files.len() >= 4000 {
                    break;
                }
            }
            if files.len() >= 4000 {
                break;
            }
        }
    } else {
        files.push(path.to_path_buf());
    }
    if files.is_empty() {
        return Vec::new();
    }
    unsafe {
        let mut session = 0u32;
        let mut key = [0u16; CCH_RM_SESSION_KEY as usize + 1];
        if RmStartSession(&mut session, None, PWSTR(key.as_mut_ptr())).is_err() {
            return Vec::new();
        }
        let wides: Vec<Vec<u16>> = files.iter().map(|f| wide(f.as_os_str())).collect();
        let ptrs: Vec<PCWSTR> = wides.iter().map(|w| PCWSTR(w.as_ptr())).collect();
        let mut out = Vec::new();
        if RmRegisterResources(session, Some(&ptrs), None, None).is_ok() {
            let mut needed = 0u32;
            let mut count = 0u32;
            let mut reasons = 0u32;
            let mut infos: Vec<RM_PROCESS_INFO> = Vec::new();
            let mut r = RmGetList(session, &mut needed, &mut count, None, &mut reasons);
            if r == ERROR_MORE_DATA {
                infos.resize(needed as usize, RM_PROCESS_INFO::default());
                count = needed;
                r = RmGetList(session, &mut needed, &mut count, Some(infos.as_mut_ptr()), &mut reasons);
            }
            if r.is_ok() {
                for info in infos.iter().take(count as usize) {
                    let pid = info.Process.dwProcessId;
                    let text = |w: &[u16]| String::from_utf16_lossy(&w[..w.iter().position(|&c| c == 0).unwrap_or(w.len())]);
                    let app = text(&info.strAppName);
                    let service = text(&info.strServiceShortName);
                    let mut exe = String::new();
                    if let Ok(h) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) {
                        let mut buf = [0u16; 1024];
                        let mut len = buf.len() as u32;
                        if QueryFullProcessImageNameW(h, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut len).is_ok() {
                            exe = crate::util::file_name_of(Path::new(&String::from_utf16_lossy(&buf[..len as usize])));
                        }
                        let _ = CloseHandle(h);
                    }
                    let name = if app.is_empty() { exe.clone() } else { app };
                    let mut details = Vec::new();
                    if info.ApplicationType == RmService && !service.is_empty() {
                        details.push(format!("{} {service}", crate::i18n::t("service")));
                    }
                    if !exe.is_empty() && !name.eq_ignore_ascii_case(&exe) {
                        details.push(exe);
                    }
                    if pid == std::process::id() {
                        details.push(crate::i18n::t("this application").to_string());
                    }
                    details.push(format!("PID {pid}"));
                    let line = format!("{name} ({})", details.join(", "));
                    if !out.contains(&line) {
                        out.push(line);
                    }
                }
            }
        }
        let _ = RmEndSession(session);
        out
    }
}

/// Per-program graphics preference of Windows (Settings > Display >
/// Graphics): 1 = power saving, 2 = high performance.
pub fn set_gpu_preference(mode: crate::settings::GpuMode) {
    use crate::settings::GpuMode;
    use windows::Win32::System::Registry::HKEY_CURRENT_USER;
    const KEY: &str = r"Software\Microsoft\DirectX\UserGpuPreferences";
    let Ok(exe) = std::env::current_exe() else { return };
    let exe = exe.to_string_lossy();
    let current = reg_get_sz(HKEY_CURRENT_USER, KEY, Some(&exe));
    match mode {
        // The user's own choice in the Windows settings is left alone.
        GpuMode::Auto => {
            if current.as_deref().is_some_and(|c| c.ends_with("FenSet=1;")) {
                let _ = reg_delete_value(HKEY_CURRENT_USER, KEY, Some(&exe));
            }
        }
        GpuMode::LowPower | GpuMode::HighPerformance => {
            let n = if mode == GpuMode::LowPower { 1 } else { 2 };
            let want = format!("GpuPreference={n};FenSet=1;");
            if current.as_deref() != Some(&want) {
                let _ = reg_set_sz(HKEY_CURRENT_USER, KEY, Some(&exe), &want);
            }
        }
    }
}

/// Folders opened as one item only exist on macOS.
pub fn is_package(_path: &Path) -> bool {
    false
}
