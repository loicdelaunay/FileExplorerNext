//! Operating system integration. Windows gets the native shell behaviour
//! (ShellExecute, native "Open with" / "Properties" dialogs, CF_HDROP clipboard,
//! shell thumbnails and icons), macOS its own (Quick Look, NSWorkspace, Trash,
//! drags through GPUI); Linux gets reasonable fallbacks.

#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub use self::windows::*;

#[cfg(not(windows))]
mod posix;
#[cfg(not(windows))]
pub use self::posix::*;

#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
pub use self::macos::*;

#[cfg(not(any(windows, target_os = "macos")))]
mod unix;
#[cfg(not(any(windows, target_os = "macos")))]
pub use self::unix::*;

/// Only macOS shows the same files at several places, keeps attributes
/// outside of the content and protects folders by privacy settings.
#[cfg(not(target_os = "macos"))]
mod elsewhere {
    use std::path::Path;

    pub fn is_duplicate_dir(_path: &Path) -> bool {
        false
    }

    pub fn copy_extended(_src: &Path, _dst: &Path) {}

    pub fn explain_denied(e: &std::io::Error) -> String {
        e.to_string()
    }
}
#[cfg(not(target_os = "macos"))]
pub use self::elsewhere::*;

use std::collections::HashMap;
use std::sync::OnceLock;
use parking_lot::Mutex;

/// Type description for an extension ("Text Document", "JPEG image"...), cached.
pub fn type_name(ext: &str) -> String {
    static CACHE: OnceLock<Mutex<HashMap<String, String>>> = OnceLock::new();
    let cache = CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    if let Some(s) = cache.lock().get(ext) {
        return s.clone();
    }
    let name = native_type_name(ext).unwrap_or_else(|| fallback_type_name(ext));
    cache.lock().insert(ext.to_string(), name.clone());
    name
}

fn fallback_type_name(ext: &str) -> String {
    use crate::i18n::{lang, Lang};
    let fr = lang() == Lang::Fr;
    let known: Option<(&str, &str)> = match ext {
        "txt" => Some(("Text Document", "Document texte")),
        "jpg" | "jpeg" | "jfif" => Some(("JPEG image", "Image JPEG")),
        "png" => Some(("PNG image", "Image PNG")),
        "gif" => Some(("GIF image", "Image GIF")),
        "bmp" => Some(("BMP image", "Image BMP")),
        "webp" => Some(("WebP image", "Image WebP")),
        "svg" => Some(("SVG document", "Document SVG")),
        "pdf" => Some(("PDF document", "Document PDF")),
        "zip" => Some(("Compressed (zipped) Folder", "Dossier compressé")),
        "exe" => Some(("Application", "Application")),
        "mp3" => Some(("MP3 audio", "Audio MP3")),
        "mp4" => Some(("MP4 video", "Vidéo MP4")),
        "docx" | "doc" => Some(("Microsoft Word Document", "Document Microsoft Word")),
        "xlsx" | "xls" => Some(("Microsoft Excel Worksheet", "Feuille de calcul Microsoft Excel")),
        "pptx" | "ppt" => Some(("Microsoft PowerPoint Presentation", "Présentation Microsoft PowerPoint")),
        "lnk" => Some(("Shortcut", "Raccourci")),
        "md" => Some(("Markdown document", "Document Markdown")),
        "rs" => Some(("Rust source file", "Fichier source Rust")),
        "json" => Some(("JSON file", "Fichier JSON")),
        "html" | "htm" => Some(("HTML document", "Document HTML")),
        _ => None,
    };
    match known {
        Some((en, f)) => if fr { f } else { en }.to_string(),
        None if ext.is_empty() => crate::i18n::t("File").to_string(),
        None => {
            if fr {
                format!("Fichier {}", ext.to_uppercase())
            } else {
                format!("{} File", ext.to_uppercase())
            }
        }
    }
}
