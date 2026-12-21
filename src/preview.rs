//! Preview pane loader: decodes the selected file (image at screen
//! resolution, or the beginning of a text file) on a background thread.
//! Only the latest request matters; older ones are abandoned.

use crate::events::{emit, AppEvent};
use crate::model::FileKind;
use std::io::Read;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

pub enum PreviewData {
    Image {
        w: u32,
        h: u32,
        rgba: Vec<u8>,
        orig: Option<(u32, u32)>,
        /// PDF: (page shown, page count), 0-based page.
        page: Option<(usize, usize)>,
    },
    Text(String),
    Unsupported {
        dims: Option<(u32, u32)>,
    },
}

pub struct PreviewResult {
    pub path: PathBuf,
    pub req: u64,
    pub data: PreviewData,
}

static LATEST: AtomicU64 = AtomicU64::new(0);

pub const PREVIEW_MAX: u32 = 1600;
const TEXT_MAX: usize = 128 * 1024;

/// How a PDF page is rendered for the preview: longest side and maximum
/// pixel count (from the zoom, the pane size and the quality option).
#[derive(Clone, Copy, Debug)]
pub struct DocRes {
    pub max_px: u32,
    pub max_pixels: u64,
}

impl Default for DocRes {
    fn default() -> Self {
        DocRes { max_px: PREVIEW_MAX, max_pixels: 12_000_000 }
    }
}

/// `page`: page to show for multi-page documents (PDF), 0-based.
pub fn request(path: PathBuf, ext: String, size: u64, offline: bool, page: usize, res: DocRes) -> u64 {
    let req = LATEST.fetch_add(1, Ordering::Relaxed) + 1;
    std::thread::Builder::new()
        .name("preview".into())
        // Large stack: document renderers recurse (nested PDF forms...).
        .stack_size(32 * 1024 * 1024)
        .spawn(move || {
            crate::platform::init_com_for_thread();
            // Tiny debounce: arrow-key navigation through a folder should not
            // decode every image on the way.
            std::thread::sleep(std::time::Duration::from_millis(30));
            if LATEST.load(Ordering::Relaxed) != req {
                return;
            }
            let data = if offline {
                // Never hydrate cloud placeholders just to preview them.
                match crate::platform::shell_image(&path, 1024, false) {
                    Some(si) => PreviewData::Image { w: si.w, h: si.h, rgba: si.rgba, orig: None, page: None },
                    None => PreviewData::Unsupported { dims: None },
                }
            } else {
                // A decoder that panics on a corrupt file only fails its preview.
                crate::crash::guard(|| Some(load(&path, &ext, size, page, res))).unwrap_or(PreviewData::Unsupported { dims: None })
            };
            if LATEST.load(Ordering::Relaxed) != req {
                return;
            }
            emit(AppEvent::Preview(PreviewResult { path, req, data }));
        })
        .ok();
    req
}

pub fn latest() -> u64 {
    LATEST.load(Ordering::Relaxed)
}

fn load(path: &PathBuf, ext: &str, size: u64, page: usize, res: DocRes) -> PreviewData {
    let kind = FileKind::from_ext(ext);
    if kind == FileKind::Pdf {
        // Built-in renderer: every page, no PDF handler needed.
        if let Some(r) = crate::pdf::render_page_capped(path, page, res.max_px.clamp(256, 8192), res.max_pixels) {
            let (w, h) = (r.image.width(), r.image.height());
            return PreviewData::Image { w, h, rgba: r.image.into_raw(), orig: None, page: Some((r.page, r.pages)) };
        }
    }
    if FileKind::is_builtin_image(ext) {
        let orig = crate::imaging::dimensions(path);
        if let Some(img) = crate::imaging::decode_scaled(path, ext, PREVIEW_MAX) {
            return PreviewData::Image {
                w: img.width(),
                h: img.height(),
                orig,
                rgba: img.into_raw(),
                page: None,
            };
        }
    }
    if matches!(kind, FileKind::Image | FileKind::RawImage | FileKind::Video | FileKind::Pdf) {
        if let Some(si) = crate::platform::shell_image(path, 1024, false) {
            return PreviewData::Image {
                w: si.w,
                h: si.h,
                rgba: si.rgba,
                orig: None,
                page: None,
            };
        }
    }
    if is_texty(kind, ext) && size < 64 * 1024 * 1024 {
        if let Ok(mut f) = std::fs::File::open(path) {
            let mut buf = vec![0u8; TEXT_MAX];
            let n = f.read(&mut buf).unwrap_or(0);
            buf.truncate(n);
            if let Some(mut s) = decode_text(&mut buf, n == TEXT_MAX) {
                if n == TEXT_MAX {
                    s.push_str("\n…");
                }
                return PreviewData::Text(s);
            }
        }
    }
    PreviewData::Unsupported { dims: None }
}

/// Decodes the beginning of a text file like the editor does (UTF-8, BOM,
/// UTF-16, ANSI); `truncated`: a character may be cut at the end.
fn decode_text(buf: &mut Vec<u8>, truncated: bool) -> Option<String> {
    if truncated {
        if buf.starts_with(&[0xFF, 0xFE]) || buf.starts_with(&[0xFE, 0xFF]) {
            buf.truncate(buf.len() & !1);
            // A cut surrogate pair: drop the last unit.
            let last = if buf[0] == 0xFF { [buf[buf.len() - 2], buf[buf.len() - 1]] } else { [buf[buf.len() - 1], buf[buf.len() - 2]] };
            if (0xD8..=0xDB).contains(&last[1]) {
                buf.truncate(buf.len() - 2);
            }
        } else if let Err(e) = std::str::from_utf8(buf) {
            if e.error_len().is_none() {
                buf.truncate(e.valid_up_to());
            }
        }
    }
    crate::textedit::decode(buf).map(|(s, _)| s)
}

fn is_texty(kind: FileKind, ext: &str) -> bool {
    matches!(kind, FileKind::Text | FileKind::Code)
        || matches!(
            ext,
            "svg" | "gitignore" | "env" | "properties" | "gradle" | "cmake" | "makefile" | "tex" | "srt" | "vtt" | "reg" | "inf" | "lock"
        )
        || ext.is_empty()
}

#[cfg(test)]
mod tests {
    use super::decode_text;

    #[test]
    fn truncated_text_keeps_its_encoding() {
        // UTF-8 cut in the middle of "é": not mistaken for ANSI.
        let mut b = "café".as_bytes()[..4].to_vec();
        assert_eq!(decode_text(&mut b, true).as_deref(), Some("caf"));
        // ANSI.
        let mut b = b"caf\xE9".to_vec();
        assert_eq!(decode_text(&mut b, false).as_deref(), Some("café"));
        // UTF-16 LE cut after an odd byte.
        let mut b = vec![0xFF, 0xFE, b'o', 0, b'k', 0, b'!'];
        assert_eq!(decode_text(&mut b, true).as_deref(), Some("ok"));
        // Binary.
        let mut b = vec![1, 0, 2, 3];
        assert_eq!(decode_text(&mut b, false), None);
    }
}
