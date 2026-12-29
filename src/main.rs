//! FileExplorerNext — a fast, modern (Material Design 3) re-implementation of
//! the Windows File Explorer in Rust.
//!
//! Single executable; a SQLite database (`FileExplorerNext.db`) next to it
//! stores settings, the thumbnail cache, folder listing cache and the search
//! index.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
#![allow(dead_code)]

mod app;
mod archive;
mod crash;
mod db;
mod events;
mod fs;
mod i18n;
mod imaging;
mod index;
mod model;
mod platform;
mod preview;
mod search;
mod settings;
mod tab;
mod textedit;
mod compress;
mod deepsearch;
mod pdf;
mod folderthumbs;
mod gpu;
mod instance;
mod thumbs;
mod trashbin;
mod updater;
mod ui;
mod util;

use gpui_kit::{px, size, App, AppContext as _, Bounds, Entity, TitlebarOptions, WindowBounds, WindowDecorations, WindowOptions};
use std::path::PathBuf;

/// The window/taskbar icon, drawn procedurally (no asset files needed).
fn app_icon() -> image::RgbaImage {
    let n = 64usize;
    let mut rgba = vec![0u8; n * n * 4];
    let inside_round = |x: f32, y: f32, x0: f32, y0: f32, x1: f32, y1: f32, r: f32| -> bool {
        let cx = x.clamp(x0 + r, x1 - r);
        let cy = y.clamp(y0 + r, y1 - r);
        (x - cx).powi(2) + (y - cy).powi(2) <= r * r
    };
    for y in 0..n {
        for x in 0..n {
            let (fx, fy) = (x as f32 + 0.5, y as f32 + 0.5);
            let i = (y * n + x) * 4;
            let mut c: Option<[u8; 4]> = None;
            if inside_round(fx, fy, 2.0, 2.0, 62.0, 62.0, 14.0) {
                c = Some([0x0B, 0x57, 0xD0, 255]);
            }
            // folder back + tab
            if inside_round(fx, fy, 12.0, 16.0, 32.0, 28.0, 3.0) || inside_round(fx, fy, 12.0, 20.0, 52.0, 48.0, 4.0) {
                c = Some([0xD9, 0x9A, 0x00, 255]);
            }
            // folder front
            if inside_round(fx, fy, 12.0, 25.0, 52.0, 48.0, 4.0) {
                c = Some([0xFF, 0xC8, 0x3D, 255]);
            }
            if let Some(c) = c {
                rgba[i..i + 4].copy_from_slice(&c);
            }
        }
    }
    image::RgbaImage::from_raw(n as u32, n as u32, rgba).unwrap_or_default()
}

/// Start location from the command line, accepting Explorer's syntax too:
/// `folder`, `file` (opens its folder and selects it), `/select,file`,
/// `/e,folder`, `/root,folder`, `/n`.
pub(crate) fn start_arg(args: &[std::ffi::OsString]) -> Option<PathBuf> {
    for a in args.iter().skip(1) {
        let s = a.to_string_lossy();
        let s = s.trim().trim_matches('"');
        let lower = s.to_ascii_lowercase();
        if lower == "/select" || lower == "/select," {
            continue; // the next argument is the file to select
        }
        if let Some(rest) = ["/select,", "/e,", "/root,", "/n,"].iter().find_map(|p| lower.starts_with(p).then(|| &s[p.len()..])) {
            let rest = rest.trim().trim_matches('"');
            if !rest.is_empty() {
                return Some(PathBuf::from(rest));
            }
            continue;
        }
        // Bare switches ("/n", "/e"): not paths (no separator after the slash).
        let is_switch = s.starts_with('/') && s.len() <= 8 && !s[1..].contains(['/', '\\']);
        if s.is_empty() || is_switch {
            continue;
        }
        return Some(PathBuf::from(s));
    }
    None
}

fn main() {
    crash::install();
    let args: Vec<std::ffi::OsString> = std::env::args_os().collect();
    // Elevated helper (default file manager for every user): do it and exit.
    let str_args: Vec<String> = args.iter().map(|a| a.to_string_lossy().into_owned()).collect();
    if let Some(code) = platform::elevated_entry(&str_args) {
        std::process::exit(code);
    }
    // Virtual folders (Control Panel...) sent by the Folder verb: Explorer's job.
    if platform::forward_to_explorer(&args) {
        return;
    }
    // Single instance: hand the launch to the resident instance (instant).
    let new_process = args.iter().any(|a| a == instance::ARG_NEW_PROCESS);
    let background = args.iter().any(|a| a == instance::ARG_BACKGROUND);
    let restart = args.iter().any(|a| a == instance::ARG_RESTART);
    let args: Vec<std::ffi::OsString> = args
        .into_iter()
        .filter(|a| a != instance::ARG_NEW_PROCESS && a != instance::ARG_BACKGROUND && a != instance::ARG_RESTART)
        .collect();
    if !new_process && !restart {
        let rest: Vec<String> = args.iter().skip(1).map(|a| a.to_string_lossy().into_owned()).collect();
        // `--background` (startup) only checks that one is running.
        if instance::forward(&rest, !background) {
            return;
        }
    }
    platform::remember_main_thread();
    let start: Option<PathBuf> = start_arg(&args);
    if let Err(e) = db::init() {
        eprintln!("database unavailable: {e}");
    }
    let s = settings::Settings::load();
    gpu::apply(s.gpu_mode);
    if !new_process {
        instance::serve();
    }
    let app = gpui_kit::application().with_assets(gpui_kit::assets::Assets).with_quit_mode(gpui_kit::QuitMode::Explicit);
    // Folders opened from the Finder, click on the Dock icon.
    app.on_open_urls(|urls| {
        let paths = urls.iter().filter_map(|u| util::path_from_file_url(u));
        events::emit(events::AppEvent::Activate(paths.map(|p| p.to_string_lossy().into_owned()).collect()));
    });
    app.on_reopen(|_| events::emit(events::AppEvent::Activate(Vec::new())));
    app.run(move |cx| {
        gpui_kit::init(cx);
        let fonts = ui::icons::FONTS.map(std::borrow::Cow::Borrowed).to_vec();
        if let Err(e) = cx.text_system().add_fonts(fonts) {
            eprintln!("icons unavailable: {e}");
        }
        let mut wake = events::listen();
        let shell = cx.new(|cx| app::Shell::new(s, start, cx));
        #[cfg(target_os = "macos")]
        ui::menus::set_menu_bar(cx);
        // Workers wake the interface through this task.
        let weak = shell.downgrade();
        cx.spawn(async move |cx| {
            use futures_util::StreamExt as _;
            while wake.next().await.is_some() {
                events::woken();
                if weak.update(cx, |app, cx| app.tick(cx)).is_err() {
                    break;
                }
            }
        })
        .detach();
        let quitting = shell.clone();
        cx.on_app_quit(move |cx| {
            quitting.update(cx, |app, _| app.shutdown());
            async {}
        })
        .detach();
        // The state lives as long as the process, with or without a window.
        cx.set_global(KeepAlive(shell.clone()));
        if !background {
            shell.update(cx, |app, _| app.hidden = false);
            open_main_window(shell, cx);
        }
        events::request_repaint();
    });
}

struct KeepAlive(#[allow(unused)] Entity<app::Shell>);
impl gpui_kit::Global for KeepAlive {}

/// Opens the window on the application's state, as it was left.
pub(crate) fn open_main_window(shell: Entity<app::Shell>, cx: &mut App) {
    if shell.read(cx).window.is_some() {
        return;
    }
    let (dims, maximized) = shell.read_with(cx, |a, _| (a.s.window_size.unwrap_or([1280.0, 780.0]), a.s.maximized));
    let bounds = Bounds::centered(None, size(px(dims[0]), px(dims[1])), cx);
    let options = WindowOptions {
        window_bounds: Some(if maximized { WindowBounds::Maximized(bounds) } else { WindowBounds::Windowed(bounds) }),
        titlebar: Some(TitlebarOptions {
            title: Some("File Explorer".into()),
            appears_transparent: true,
            traffic_light_position: Some(gpui_kit::point(px(14.0), px(13.0))),
        }),
        app_owns_titlebar_drag: true,
        window_decorations: Some(WindowDecorations::Client),
        window_min_size: Some(size(px(680.0), px(420.0))),
        app_id: Some("FileExplorerNext".into()),
        icon: Some(std::sync::Arc::new(app_icon())),
        ..Default::default()
    };
    let view = shell.clone();
    let task = gpui_kit::open_window(options, cx, move |window, cx| {
        window.on_window_should_close(cx, {
            let shell = view.clone();
            move |_, cx| shell.update(cx, |app, cx| app.closing(cx))
        });
        #[cfg(windows)]
        {
            use raw_window_handle::HasWindowHandle as _;
            if let Ok(h) = raw_window_handle::HasWindowHandle::window_handle(window) {
                if let raw_window_handle::RawWindowHandle::Win32(w) = h.as_raw() {
                    platform::set_main_window(w.hwnd.get());
                }
            }
        }
        view.update(cx, |app, cx| {
            app.window = Some(window.window_handle());
            ui::attach(app, window, cx);
        });
        view.clone()
    });
    cx.spawn(async move |cx| {
        if let Err(e) = task.await {
            // Nothing can be shown: do not stay invisible.
            crash::log(&format!("window: {e:#}"));
            eprintln!("cannot open the window: {e:#}");
            cx.update(|cx| cx.quit());
        }
    })
    .detach();
}

#[cfg(test)]
mod tests {
    use super::start_arg;
    use std::path::PathBuf;

    fn args(v: &[&str]) -> Vec<std::ffi::OsString> {
        std::iter::once("app").chain(v.iter().copied()).map(Into::into).collect()
    }

    #[test]
    fn explorer_style_arguments() {
        assert_eq!(start_arg(&args(&[])), None);
        assert_eq!(start_arg(&args(&[r"C:\Users"])), Some(PathBuf::from(r"C:\Users")));
        assert_eq!(start_arg(&args(&[r#""C:\Users\a b""#])), Some(PathBuf::from(r"C:\Users\a b")));
        assert_eq!(start_arg(&args(&[r"/select,C:\d\f.zip"])), Some(PathBuf::from(r"C:\d\f.zip")));
        assert_eq!(start_arg(&args(&["/select", r"C:\d\f.zip"])), Some(PathBuf::from(r"C:\d\f.zip")));
        assert_eq!(start_arg(&args(&["/n", r"/e,C:\x"])), Some(PathBuf::from(r"C:\x")));
        assert_eq!(start_arg(&args(&["/tmp/dir"])), Some(PathBuf::from("/tmp/dir")));
        assert_eq!(start_arg(&args(&["/select,/tmp/a.txt"])), Some(PathBuf::from("/tmp/a.txt")));
    }
}
