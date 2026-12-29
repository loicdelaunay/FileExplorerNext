//! "Compress" dialog: archive name, format, level, threads, password.

use crate::app::Shell;
use crate::compress::{Format, Job, LEVELS};
use crate::i18n::t;
use crate::util;
use gpui_kit::prelude::*;
use gpui_kit::{div, AnyElement, Context, Window};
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

/// Content of the dialog (state in `Shell::compress_ui`).
pub fn body(_app: &mut Shell, _window: &mut Window, _cx: &mut Context<Shell>) -> AnyElement {
    div().into_any_element()
}
