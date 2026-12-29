//! "Compress" dialog: archive name, format, level, threads, password.

use crate::app::{Dialog, Shell};
use crate::compress::{Format, Job, LEVELS};
use crate::i18n::t;
use crate::ui::field::Field;
use crate::ui::theme::{u, SEMIBOLD};
use crate::ui::{dialogs, icons, widgets};
use crate::util;
use gpui_kit::component::input::InputEvent;
use gpui_kit::prelude::*;
use gpui_kit::{div, px, AnyElement, Context, Div, SharedString, Window};
use parking_lot::Mutex;
use std::path::PathBuf;
use std::sync::Arc;

pub struct CompressUi {
    pub srcs: Vec<PathBuf>,
    pub dir: PathBuf,
    pub name: String,
    pub format: Format,
    pub level: u8,
    pub threads: usize,
    pub password: String,
    pub show_password: bool,
    pub solid: bool,
    pub encrypt_names: bool,
    /// (bytes, files), computed in the background.
    pub summary: Arc<Mutex<Option<(u64, usize)>>>,
    pub error: Option<String>,
}

pub fn cores() -> usize {
    std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4)
}

fn level_name(l: u8) -> &'static str {
    match l {
        0 => t("Store"),
        1 => t("Fastest"),
        2 => t("Fast"),
        3 => t("Normal"),
        4 => t("Maximum"),
        _ => t("Ultra"),
    }
}

fn format_info(f: Format) -> (&'static str, &'static str) {
    match f {
        Format::ZipDeflate => ("ZIP · Deflate", t("Opens everywhere, including the Windows zip folder")),
        Format::ZipZstd => ("ZIP · Zstandard", t("Very fast, similar ratio (7-Zip, WinRAR, recent tools)")),
        Format::SevenZ => ("7z · LZMA2", t("Best compression (7-Zip, WinRAR, this app)")),
    }
}

impl CompressUi {
    pub fn new(app: &Shell, srcs: Vec<PathBuf>) -> CompressUi {
        let dir = srcs
            .first()
            .and_then(|p| p.parent())
            .map(|p| p.to_path_buf())
            .unwrap_or_else(|| app.tab().loc.target_dir().map(|p| p.to_path_buf()).unwrap_or_default());
        let format = app.s.compress_format;
        let dest = crate::compress::default_dest(&srcs, &dir, format);
        let summary = Arc::new(Mutex::new(None));
        {
            let (srcs, summary) = (srcs.clone(), summary.clone());
            std::thread::spawn(move || {
                *summary.lock() = Some(crate::compress::summary(&srcs));
                crate::events::request_repaint();
            });
        }
        CompressUi {
            name: util::file_name_of(&dest),
            srcs,
            dir,
            format,
            level: app.s.compress_level.min(LEVELS as u8 - 1),
            threads: if app.s.compress_threads == 0 { cores() } else { app.s.compress_threads.min(cores().max(1) * 2) },
            password: String::new(),
            show_password: false,
            solid: app.s.compress_solid,
            encrypt_names: app.s.compress_encrypt_names,
            summary,
            error: None,
        }
    }

    /// Keeps the name's extension in line with the format.
    fn set_format(&mut self, f: Format) {
        let old = self.format.ext();
        self.format = f;
        if let Some(stem) = self.name.strip_suffix(&format!(".{old}")) {
            self.name = format!("{stem}.{}", f.ext());
        }
    }

    pub fn job(&self) -> Job {
        Job {
            srcs: self.srcs.clone(),
            dest: self.dir.join(self.name.trim()),
            format: self.format,
            level: self.level,
            threads: self.threads.max(1),
            password: Some(self.password.clone()).filter(|p| !p.is_empty()),
            solid: self.solid,
            encrypt_names: self.encrypt_names,
            work_dir: None,
        }
    }
}

/// Text fields of the dialog.
pub struct Fields {
    name: Field,
    password: Field,
}

impl Fields {
    /// Creates them, ready to change the name.
    fn new(app: &Shell, window: &mut Window, cx: &mut Context<Shell>) -> Fields {
        let (name, password, shown) = app.compress_ui.as_ref().map(|c| (c.name.as_str(), c.password.as_str(), c.show_password)).unwrap_or_default();
        let edit = |set: fn(&mut CompressUi, String)| {
            move |app: &mut Shell, ev: &InputEvent, text: SharedString, _: &mut Window, _: &mut Context<Shell>| {
                if let (InputEvent::Change, Some(c)) = (ev, &mut app.compress_ui) {
                    set(c, text.to_string());
                    c.error = None;
                }
            }
        };
        let fields = Fields {
            name: Field::new(name, "", window, cx, edit(|c, text| c.name = text)),
            password: Field::new(password, t("No password"), window, cx, edit(|c, text| c.password = text)),
        };
        fields.password.state.update(cx, |s, cx| s.set_masked(!shown, window, cx));
        let stem = app.compress_ui.as_ref().and_then(|c| name.strip_suffix(&format!(".{}", c.format.ext()))).unwrap_or(name);
        fields.name.focus(window, cx);
        fields.name.select(0..stem.len(), cx);
        fields
    }

    /// In the order of the Tab key.
    pub fn all(&self) -> [&Field; 2] {
        [&self.name, &self.password]
    }
}

fn field_box(field: &Field) -> Div {
    let p = widgets::pal();
    div()
        .flex_1()
        .min_w_0()
        .h(u(30.0))
        .px(u(10.0))
        .flex()
        .items_center()
        .rounded(u(10.0))
        .bg(p.surface_highest)
        .child(field.input().appearance(false).px_0().text_size(u(13.5)).text_color(p.on_surface))
}

/// Label with a switch on the right.
fn switch_row(id: &'static str, label: &'static str, on: bool, cx: &mut Context<Shell>, set: fn(&mut CompressUi)) -> AnyElement {
    div()
        .id(id)
        .min_h(u(36.0))
        .flex()
        .items_center()
        .gap(u(8.0))
        .child(div().flex_1().min_w_0().child(label))
        .child(widgets::switch("switch", on))
        .on_click(cx.listener(move |app, _, _, cx| {
            if let Some(c) = &mut app.compress_ui {
                set(c);
                cx.notify();
            }
        }))
        .into_any_element()
}

/// Content of the dialog (state in `Shell::compress_ui`), without its buttons.
pub fn body(app: &mut Shell, window: &mut Window, cx: &mut Context<Shell>) -> AnyElement {
    if app.ui_dialogs.compress.is_none() {
        app.ui_dialogs.compress = Some(Fields::new(app, window, cx));
    }
    let p = app.pal;
    let (Some(c), Some(fields)) = (&app.compress_ui, &app.ui_dialogs.compress) else {
        return div().into_any_element();
    };
    let small = |text: String| div().text_size(u(11.5)).text_color(p.on_surface_variant).child(text);
    let what = match c.summary.lock().as_ref() {
        Some((bytes, files)) => format!("{} · {} {}", util::format_size(*bytes), util::format_count(*files as u64), t("files")),
        None => t("Calculating size...").to_string(),
    };
    let names = if c.srcs.len() == 1 { util::file_name_of(&c.srcs[0]) } else { format!("{} {}", c.srcs.len(), t("items")) };
    let col = || div().flex().flex_col();

    let head = col()
        .child(dialogs::title(Some(icons::ICON_FOLDER_ZIP), t("Compress")))
        // Closer to the title than in the other dialogs.
        .child(div().mt(u(-12.0)).pb(u(16.0)).line_clamp(2).text_ellipsis().text_color(p.on_surface_variant).child(format!("{names} · {what}")));

    // Name and location.
    let name = col()
        .gap(u(6.0))
        .pb(u(14.0))
        .child(widgets::section_title(t("Archive name")))
        .child(field_box(&fields.name).flex_none())
        .child(widgets::elided(format!("{} {}", t("in"), c.dir.display())).text_size(u(11.5)).text_color(p.on_surface_variant));

    let mut formats = col().pb(u(4.0)).child(widgets::section_title(t("Format")).pb(u(6.0)));
    for (i, f) in Format::ALL.into_iter().enumerate() {
        let (title, sub) = format_info(f);
        let sel = c.format == f;
        let mark = if sel { p.primary } else { p.on_surface_variant };
        formats = formats.child(
            div()
                .id(("format", i))
                .h(u(44.0))
                .mb(u(8.0))
                .px(u(9.0))
                .flex()
                .items_center()
                .gap(u(9.0))
                .rounded(u(10.0))
                .border(px(1.0))
                .border_color(if sel { p.primary } else { gpui_kit::transparent_black() })
                .when(sel, |d| d.bg(p.secondary_container))
                .when(!sel, |d| d.hover(move |s| s.bg(p.hover())))
                .child(
                    div()
                        .flex_none()
                        .size(u(18.0))
                        .rounded_full()
                        .border(u(2.0))
                        .border_color(mark)
                        .flex()
                        .items_center()
                        .justify_center()
                        .when(sel, |d| d.child(div().size(u(9.0)).rounded_full().bg(mark))),
                )
                .child(
                    col()
                        .flex_1()
                        .min_w_0()
                        .child(widgets::elided(title).text_size(u(13.5)).font_weight(SEMIBOLD))
                        .child(widgets::elided(sub).text_size(u(11.5)).text_color(p.on_surface_variant)),
                )
                .on_click(cx.listener(move |app, _, window, cx| {
                    let Some(c) = &mut app.compress_ui else { return };
                    c.set_format(f);
                    c.error = None;
                    if let Some(fields) = &app.ui_dialogs.compress {
                        fields.name.set(&c.name, window, cx);
                    }
                    cx.notify();
                })),
        );
    }

    // Segmented control: equal cells on one row.
    let mut levels = div().relative().h(u(36.0)).flex().rounded_full().border(px(1.0)).border_color(p.outline);
    for l in 0..LEVELS as u8 {
        let sel = c.level == l;
        levels = levels.child(
            div()
                .id(("level", l as usize))
                .relative()
                .flex_1()
                .min_w_0()
                .h_full()
                .p(u(2.0))
                .when(l > 0, |d| d.child(div().absolute().left_0().top(u(8.0)).bottom(u(8.0)).w(px(1.0)).bg(p.outline_variant)))
                .child(
                    div()
                        .size_full()
                        .px(u(3.0))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded_full()
                        .text_size(u(12.5))
                        .when(sel, |d| d.bg(p.secondary_container).text_color(p.on_secondary_container).font_weight(SEMIBOLD))
                        .when(!sel, |d| d.hover(move |s| s.bg(p.hover())))
                        .child(widgets::elided(level_name(l))),
                )
                .on_click(cx.listener(move |app, _, _, cx| {
                    if let Some(c) = &mut app.compress_ui {
                        c.level = l;
                        cx.notify();
                    }
                })),
        );
    }

    let max = cores().max(1);
    let slider = widgets::slider("threads", (c.threads.min(max) - 1) as f32 / (max - 1).max(1) as f32, 240.0, cx, move |app, f, _| {
        if let Some(c) = &mut app.compress_ui {
            c.threads = 1 + (f * (max - 1) as f32).round() as usize;
        }
    });
    let thread_note = match c.format {
        Format::SevenZ => t("LZMA2 splits the data into independent blocks, one per thread: much faster, slightly larger."),
        _ => t("Files are compressed in parallel, one per thread (a single large file uses one thread)."),
    };
    let seven = c.format == Format::SevenZ;
    let threads = col()
        .gap(u(6.0))
        .py(u(12.0))
        .child(
            div()
                .flex()
                .items_center()
                .gap(u(8.0))
                .child(t("Threads"))
                .child(slider)
                .child(dialogs::value_box(c.threads.to_string()))
                .child(widgets::elided(if c.threads > 1 { t("multi-threaded") } else { t("single thread") }).text_size(u(12.0)).text_color(p.on_surface_variant)),
        )
        .child(small(thread_note.to_string()))
        .when(seven, |d| d.child(switch_row("solid", t("Solid archive (better ratio, slower to extract a single file)"), c.solid, cx, |c| c.solid = !c.solid)));

    let eye = if c.show_password { icons::ICON_VISIBILITY_OFF } else { icons::ICON_VISIBILITY };
    let show = widgets::icon_button_sized("show-password", eye, 32.0, 18.0, t("Show password"), true, c.show_password).on_click(cx.listener(|app, _, window, cx| {
        if let (Some(c), Some(f)) = (&mut app.compress_ui, &app.ui_dialogs.compress) {
            c.show_password = !c.show_password;
            let masked = !c.show_password;
            f.password.state.update(cx, |s, cx| s.set_masked(masked, window, cx));
            cx.notify();
        }
    }));
    let locked = !c.password.is_empty();
    let password = col()
        .gap(u(6.0))
        .child(widgets::section_title(t("Password (optional, AES-256)")))
        .child(div().flex().items_center().gap(u(8.0)).child(field_box(&fields.password)).child(show))
        .when(locked && seven, |d| d.child(switch_row("encrypt-names", t("Also encrypt file names"), c.encrypt_names, cx, |c| c.encrypt_names = !c.encrypt_names)))
        .when(locked && !seven, |d| d.child(small(t("ZIP AES encryption: file names stay visible. Use 7z to hide them.").to_string())))
        .when_some(c.error.clone(), |d, e| d.child(div().pt(u(4.0)).text_color(p.error).child(e)));

    col()
        .child(head)
        .child(name)
        .child(formats)
        .child(widgets::section_title(t("Compression level")).pb(u(6.0)))
        .child(levels)
        .child(threads)
        .child(password)
        .into_any_element()
}

/// Checks the name, then compresses.
pub fn start(app: &mut Shell, _: &mut Window, cx: &mut Context<Shell>) {
    let Some(c) = app.compress_ui.as_mut() else { return };
    let job = c.job();
    let name = c.name.trim();
    if name.is_empty() || name.contains(['/', '\\']) {
        c.error = Some(t("Invalid name").to_string());
    } else if job.dest.exists() {
        c.error = Some(t("A file with this name already exists.").to_string());
    } else {
        // Remember the settings for next time (and for the quick commands).
        app.s.compress_format = job.format;
        app.s.compress_level = job.level;
        app.s.compress_threads = if job.threads >= cores() { 0 } else { job.threads };
        app.s.compress_solid = job.solid;
        app.s.compress_encrypt_names = job.encrypt_names;
        app.mark_settings_dirty();
        crate::fs::ops::start(crate::fs::ops::Op::Compress(job));
        crate::events::request_repaint();
        app.compress_ui = None;
        if matches!(app.dialog, Some(Dialog::Compress)) {
            app.dialog = None;
        }
    }
    cx.notify();
}
