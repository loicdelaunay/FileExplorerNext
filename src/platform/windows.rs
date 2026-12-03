#![allow(clippy::missing_safety_doc)]

use crate::model::{DriveInfo, DriveKind, ATTR_HIDDEN, ATTR_OFFLINE, ATTR_READONLY, ATTR_SYSTEM};
use std::cell::Cell;
use std::sync::atomic::{AtomicIsize, Ordering};
use std::fs::Metadata;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::os::windows::fs::MetadataExt;
use std::path::{Path, PathBuf};

use windows::core::{HSTRING, PCWSTR};
use windows::Win32::Foundation::{HANDLE, HGLOBAL, HWND, POINT};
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
            let mut list: Vec<u16> = Vec::new();
            for p in paths {
                list.extend(p.as_os_str().encode_wide());
                list.push(0);
            }
            list.push(0);
            let header = std::mem::size_of::<DROPFILES>();
            let total = header + list.len() * 2;
            let h: HGLOBAL = GlobalAlloc(GMEM_MOVEABLE, total)?;
            let ptr = GlobalLock(h) as *mut u8;
            if ptr.is_null() {
                return Err(windows::core::Error::from_thread());
            }
            let df = DROPFILES {
                pFiles: header as u32,
                pt: POINT { x: 0, y: 0 },
                fNC: false.into(),
                fWide: true.into(),
            };
            std::ptr::write_unaligned(ptr as *mut DROPFILES, df);
            std::ptr::copy_nonoverlapping(
                list.as_ptr() as *const u8,
                ptr.add(header),
                list.len() * 2,
            );
            let _ = GlobalUnlock(h);
            SetClipboardData(CF_HDROP.0 as u32, Some(HANDLE(h.0)))?;

            let fmt = RegisterClipboardFormatW(windows::core::w!("Preferred DropEffect"));
            let h2: HGLOBAL = GlobalAlloc(GMEM_MOVEABLE, 4)?;
            let p2 = GlobalLock(h2) as *mut u32;
            if !p2.is_null() {
                // DROPEFFECT_MOVE = 2, DROPEFFECT_COPY|LINK = 5 (what Explorer uses)
                *p2 = if cut { 2 } else { 5 };
                let _ = GlobalUnlock(h2);
                SetClipboardData(fmt, Some(HANDLE(h2.0)))?;
            }
            Ok(())
        })()
        .is_ok();
        let _ = CloseClipboard();
        ok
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

/// Shows the classic Windows shell context menu (with third-party entries such
/// as 7-Zip, "Send to", ...) for `paths` at the mouse position, and runs the
/// chosen command.
pub fn show_native_context_menu(paths: &[PathBuf]) -> Result<(), String> {
    use windows::core::PCSTR;
    use windows::Win32::UI::Shell::Common::ITEMIDLIST;
    use windows::Win32::UI::Shell::{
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
            cm.QueryContextMenu(menu, 0, 1, 0x7FFF, CMF_NORMAL | CMF_EXPLORE).ok()?;
            let mut pt = POINT::default();
            let _ = GetCursorPos(&mut pt);
            let cmd = TrackPopupMenuEx(menu, (TPM_RETURNCMD | TPM_RIGHTBUTTON).0, pt.x, pt.y, hwnd, None).0;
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
                cm.InvokeCommand(&info as *const CMINVOKECOMMANDINFOEX as *const CMINVOKECOMMANDINFO)?;
            }
            let _ = DestroyMenu(menu);
            Ok(())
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
    use windows::Win32::System::Com::IDataObject;
    use windows::Win32::System::Ole::{IDropSource, DROPEFFECT_COPY, DROPEFFECT_LINK, DROPEFFECT_MOVE};
    use windows::Win32::UI::Shell::Common::ITEMIDLIST;
    use windows::Win32::UI::Shell::{ILCreateFromPathW, ILFree, SHCreateDataObject, SHDoDragDrop};
    unsafe {
        let pidls: Vec<*mut ITEMIDLIST> = paths
            .iter()
            .map(|p| ILCreateFromPathW(&HSTRING::from(p.as_os_str())))
            .filter(|p| !p.is_null())
            .collect();
        if pidls.is_empty() {
            return false;
        }
        // Absolute PIDLs relative to the desktop (no common parent needed):
        // the shell data object offers CF_HDROP, shell ID lists, file names...
        let consts: Vec<*const ITEMIDLIST> = pidls.iter().map(|p| *p as *const ITEMIDLIST).collect();
        let data: windows::core::Result<IDataObject> = SHCreateDataObject(None, Some(&consts), None::<&IDataObject>);
        let hwnd = MAIN_HWND.load(Ordering::Relaxed);
        let owner = (hwnd != 0).then_some(HWND(hwnd as *mut core::ffi::c_void));
        // Default drop source and drag image provided by the shell.
        let res = match data {
            Ok(d) => SHDoDragDrop(owner, &d, None::<&IDropSource>, DROPEFFECT_COPY | DROPEFFECT_MOVE | DROPEFFECT_LINK),
            Err(e) => Err(e),
        };
        for p in pidls {
            ILFree(Some(p as *const ITEMIDLIST));
        }
        matches!(res, Ok(effect) if effect.0 != 0)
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
// Default file manager (per user, HKCU: no administrator rights needed)

const DFM_VERB: &str = "FileExplorerNext";
/// "This PC" (Win+E opens it).
const THIS_PC_CLSID: &str = r"Software\Classes\CLSID\{52205fd8-5dfb-447d-801a-d0b52f2e83e1}";

fn reg_set_sz(subkey: &str, name: Option<&str>, value: &str) -> Result<(), String> {
    use windows::Win32::System::Registry::{RegSetKeyValueW, HKEY_CURRENT_USER, REG_SZ};
    let data: Vec<u16> = value.encode_utf16().chain(std::iter::once(0)).collect();
    let sub = HSTRING::from(subkey);
    let name_h = name.map(HSTRING::from);
    let name_p = name_h.as_ref().map(|h| PCWSTR(h.as_ptr())).unwrap_or(PCWSTR::null());
    unsafe {
        let r = RegSetKeyValueW(
            HKEY_CURRENT_USER,
            &sub,
            name_p,
            REG_SZ.0,
            Some(data.as_ptr() as *const core::ffi::c_void),
            (data.len() * 2) as u32,
        );
        if r.is_ok() { Ok(()) } else { Err(format!("{subkey}: {}", windows::core::Error::from(r.to_hresult()).message())) }
    }
}

fn reg_get_sz(subkey: &str, name: Option<&str>) -> Option<String> {
    use windows::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_SZ};
    let sub = HSTRING::from(subkey);
    let name_h = name.map(HSTRING::from);
    let name_p = name_h.as_ref().map(|h| PCWSTR(h.as_ptr())).unwrap_or(PCWSTR::null());
    unsafe {
        let mut buf = vec![0u16; 2048];
        let mut size = (buf.len() * 2) as u32;
        let r = RegGetValueW(HKEY_CURRENT_USER, &sub, name_p, RRF_RT_REG_SZ, None, Some(buf.as_mut_ptr() as *mut core::ffi::c_void), Some(&mut size));
        if !r.is_ok() {
            return None;
        }
        let n = (size as usize / 2).saturating_sub(1);
        Some(String::from_utf16_lossy(&buf[..n.min(buf.len())]))
    }
}

fn notify_assoc_changed() {
    use windows::Win32::UI::Shell::{SHChangeNotify, SHCNE_ASSOCCHANGED, SHCNF_IDLIST};
    unsafe { SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, None, None) };
}

pub fn can_be_default_file_manager() -> bool {
    true
}

/// Exe registered to open folders, if this app is the default file manager.
pub fn default_file_manager_exe() -> Option<PathBuf> {
    let verb = reg_get_sz(r"Software\Classes\Directory\shell", None)?;
    if verb != DFM_VERB {
        return None;
    }
    let cmd = reg_get_sz(&format!(r"Software\Classes\Directory\shell\{DFM_VERB}\command"), None)?;
    let exe = cmd.trim().strip_prefix('"')?.split('"').next()?.to_string();
    Some(PathBuf::from(exe))
}

/// Folders, drives and Win+E ("This PC") open with `exe` instead of Explorer.
pub fn set_default_file_manager(exe: &Path) -> Result<(), String> {
    let exe = exe.to_string_lossy();
    let open = format!("\"{exe}\" \"%1\"");
    for class in ["Directory", "Drive"] {
        let base = format!(r"Software\Classes\{class}\shell");
        reg_set_sz(&format!(r"{base}\{DFM_VERB}"), None, "Open in File Explorer Next")?;
        reg_set_sz(&format!(r"{base}\{DFM_VERB}"), Some("Icon"), &format!("\"{exe}\",0"))?;
        reg_set_sz(&format!(r"{base}\{DFM_VERB}\command"), None, &open)?;
        // Default verb of the class: double-click / "open" uses ours.
        reg_set_sz(&base, None, DFM_VERB)?;
    }
    // Win+E and "This PC": open the app (no argument = start page).
    let cmd = format!(r"{THIS_PC_CLSID}\shell\opennewwindow\command");
    reg_set_sz(&cmd, None, &format!("\"{exe}\""))?;
    reg_set_sz(&cmd, Some("DelegateExecute"), "")?;
    notify_assoc_changed();
    Ok(())
}

/// Gives folders, drives and Win+E back to Windows Explorer.
pub fn restore_windows_explorer() -> Result<(), String> {
    use windows::Win32::Foundation::ERROR_FILE_NOT_FOUND;
    use windows::Win32::System::Registry::{RegDeleteKeyValueW, RegDeleteTreeW, HKEY_CURRENT_USER};
    let mut errors = Vec::new();
    unsafe {
        for class in ["Directory", "Drive"] {
            let base = format!(r"Software\Classes\{class}\shell");
            // Only remove the default verb if it is ours.
            if reg_get_sz(&base, None).as_deref() == Some(DFM_VERB) {
                let r = RegDeleteKeyValueW(HKEY_CURRENT_USER, &HSTRING::from(base.as_str()), PCWSTR::null());
                if !r.is_ok() && r != ERROR_FILE_NOT_FOUND {
                    errors.push(format!("{base}: {}", windows::core::Error::from(r.to_hresult()).message()));
                }
            }
            let r = RegDeleteTreeW(HKEY_CURRENT_USER, &HSTRING::from(format!(r"{base}\{DFM_VERB}")));
            if !r.is_ok() && r != ERROR_FILE_NOT_FOUND {
                errors.push(format!("{base}\\{DFM_VERB}: {}", windows::core::Error::from(r.to_hresult()).message()));
            }
        }
        // The HKCU override of "This PC" (only exists because we created it).
        let r = RegDeleteTreeW(HKEY_CURRENT_USER, &HSTRING::from(format!(r"{THIS_PC_CLSID}\shell\opennewwindow")));
        if !r.is_ok() && r != ERROR_FILE_NOT_FOUND {
            errors.push(format!("This PC: {}", windows::core::Error::from(r.to_hresult()).message()));
        }
    }
    notify_assoc_changed();
    if errors.is_empty() { Ok(()) } else { Err(errors.join("\n")) }
}
