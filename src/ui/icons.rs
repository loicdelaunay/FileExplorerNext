//! Material Symbols glyphs and file type icons.

pub use super::icon_data::*;

use crate::fs::known::KnownKind;
use crate::model::{DriveKind, FileEntry, FileKind};
use crate::ui::theme::{hex, rgb, u, Palette, SEMIBOLD};
use gpui_kit::prelude::*;
use gpui_kit::{div, img, px, AnyElement, Div, Hsla, ObjectFit, RenderImage};
use std::sync::Arc;

/// A Material Symbols glyph.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Icon {
    pub glyph: &'static str,
    pub filled: bool,
}

impl Icon {
    pub const fn new(glyph: &'static str) -> Icon {
        Icon { glyph, filled: true }
    }
}

/// Filled variant (the default).
pub fn filled(i: Icon) -> Icon {
    Icon { filled: true, ..i }
}

pub fn outlined(i: Icon) -> Icon {
    Icon { filled: false, ..i }
}

pub const FONTS: [&[u8]; 2] = [
    include_bytes!("../../assets/fonts/symbols-filled.ttf"),
    include_bytes!("../../assets/fonts/symbols.ttf"),
];

/// The icon in a square of `size` points.
pub fn icon(i: Icon, size: f32, color: Hsla) -> Div {
    div()
        .flex_none()
        .size(u(size))
        .flex()
        .items_center()
        .justify_center()
        .font_family(if i.filled { "FEN Symbols Filled" } else { "FEN Symbols" })
        .text_size(u(size))
        .line_height(u(size))
        .text_color(color)
        .child(i.glyph)
}

/// Icon + color for a file system entry.
pub fn for_entry(e: &FileEntry, p: &Palette) -> (Icon, Hsla) {
    if e.is_dir {
        if let Some(k) = crate::fs::known::kind_of(&e.path) {
            return (known_icon(k), p.folder);
        }
        if e.is_app() {
            return (filled(ICON_APPS), hex(if p.dark { 0x8AB4F8 } else { 0x1A73E8 }));
        }
        return (filled(ICON_FOLDER), p.folder);
    }
    for_kind(e.kind(), &e.ext, p)
}

pub fn for_kind(kind: FileKind, ext: &str, p: &Palette) -> (Icon, Hsla) {
    let d = p.dark;
    let c = |light: u32, dark: u32| {
        let v = if d { dark } else { light };
        hex(v)
    };
    match kind {
        FileKind::Folder => (filled(ICON_FOLDER), p.folder),
        FileKind::Image | FileKind::RawImage => (filled(ICON_IMAGE), c(0x0F9D58, 0x81C995)),
        FileKind::Video => (filled(ICON_MOVIE), c(0xD93025, 0xF28B82)),
        FileKind::Audio => (filled(ICON_AUDIO_FILE), c(0x9334E6, 0xD7AEFB)),
        FileKind::Pdf => (filled(ICON_PICTURE_AS_PDF), c(0xD93025, 0xF28B82)),
        FileKind::Text => (filled(ICON_DESCRIPTION), c(0x5F6368, 0xBDC1C6)),
        FileKind::Word => (filled(ICON_ARTICLE), c(0x1A73E8, 0x8AB4F8)),
        FileKind::Excel => (filled(ICON_TABLE_CHART), c(0x188038, 0x81C995)),
        FileKind::PowerPoint => (filled(ICON_SLIDESHOW), c(0xE8710A, 0xFCAD70)),
        FileKind::Archive => (filled(ICON_FOLDER_ZIP), c(0xB06000, 0xFDD663)),
        FileKind::Code => match ext {
            "js" | "mjs" | "jsx" => (filled(ICON_JAVASCRIPT), c(0xC29D00, 0xFDD663)),
            "html" | "htm" => (filled(ICON_HTML), c(0xE8710A, 0xFCAD70)),
            "css" | "scss" => (filled(ICON_CSS), c(0x1A73E8, 0x8AB4F8)),
            "json" | "xml" | "yaml" | "yml" | "toml" => (filled(ICON_DATA_OBJECT), c(0x5F6368, 0xBDC1C6)),
            "bat" | "cmd" | "ps1" | "sh" => (filled(ICON_TERMINAL), c(0x3C4043, 0xBDC1C6)),
            _ => (filled(ICON_CODE), c(0x3F51B5, 0xAECBFA)),
        },
        FileKind::Executable => match ext {
            "dll" | "sys" => (filled(ICON_SETTINGS_APPLICATIONS), c(0x5F6368, 0xBDC1C6)),
            "msi" | "msix" | "appx" => (filled(ICON_INSTALL_DESKTOP), c(0x1A73E8, 0x8AB4F8)),
            _ => (filled(ICON_APPS), c(0x1A73E8, 0x8AB4F8)),
        },
        FileKind::Shortcut => (filled(ICON_SHORTCUT), c(0x1A73E8, 0x8AB4F8)),
        FileKind::Font => (filled(ICON_FONT_DOWNLOAD), c(0x5F6368, 0xBDC1C6)),
        FileKind::DiskImage => (filled(ICON_ALBUM), c(0x5F6368, 0xBDC1C6)),
        FileKind::Other => (outlined(ICON_DRAFT), c(0x5F6368, 0xBDC1C6)),
    }
}

pub fn known_icon(k: KnownKind) -> Icon {
    filled(match k {
        KnownKind::Desktop => ICON_DESKTOP_WINDOWS,
        KnownKind::Downloads => ICON_DOWNLOAD,
        KnownKind::Documents => ICON_DESCRIPTION,
        KnownKind::Pictures => ICON_PHOTO_LIBRARY,
        KnownKind::Music => ICON_LIBRARY_MUSIC,
        KnownKind::Videos => ICON_VIDEO_LIBRARY,
        KnownKind::Home => ICON_HOME,
    })
}

pub fn known_color(k: KnownKind, p: &Palette) -> Hsla {
    let d = p.dark;
    let pick = |l: u32, dk: u32| {
        let v = if d { dk } else { l };
        hex(v)
    };
    match k {
        KnownKind::Desktop => pick(0x1A73E8, 0x8AB4F8),
        KnownKind::Downloads => pick(0x188038, 0x81C995),
        KnownKind::Documents => pick(0x5F6368, 0xBDC1C6),
        KnownKind::Pictures => pick(0x1A73E8, 0x8AB4F8),
        KnownKind::Music => pick(0xE8710A, 0xFCAD70),
        KnownKind::Videos => pick(0x9334E6, 0xD7AEFB),
        KnownKind::Home => p.primary,
    }
}

pub fn drive_icon(kind: DriveKind) -> Icon {
    filled(match kind {
        DriveKind::Fixed => ICON_HARD_DRIVE,
        DriveKind::Removable => ICON_USB,
        DriveKind::Network => ICON_DNS,
        DriveKind::CdRom => ICON_ALBUM,
        DriveKind::Ram => ICON_DEVELOPER_BOARD,
        DriveKind::Unknown => ICON_STORAGE,
    })
}

/// Icon of an entry in a square of `size` points; big folders get a two-tone
/// Material look. `alpha`: dimmed (hidden, cut).
pub fn entry_icon(e: &FileEntry, size: f32, p: &Palette, alpha: f32) -> AnyElement {
    let (i, color) = for_entry(e, p);
    if e.is_dir && size >= 40.0 && crate::fs::known::kind_of(&e.path).is_none() && !e.is_app() {
        return big_folder(size, p, alpha, &[]);
    }
    let mut d = icon(i, size, color.opacity(alpha)).relative();
    if size >= 40.0 && !e.is_dir && matches!(e.kind(), FileKind::Other) && !e.ext.is_empty() {
        // Extension badge on generic documents.
        let label: String = e.ext.chars().take(4).collect::<String>().to_uppercase();
        d = d.child(
            div()
                .absolute()
                .inset_0()
                .pt(u(size * 0.24))
                .flex()
                .items_center()
                .justify_center()
                .font_family(gpui_kit::SharedString::from(".SystemUIFont"))
                .font_weight(SEMIBOLD)
                .text_size(u((size * 0.16).max(9.0)))
                .text_color(p.on_surface_variant.opacity(alpha))
                .child(label),
        );
    }
    d.into_any_element()
}

/// A flat two-tone folder, with up to two pictures peeking out of it
/// (Windows 11 style) when `previews` are given.
pub fn big_folder(size: f32, p: &Palette, alpha: f32, previews: &[Arc<RenderImage>]) -> AnyElement {
    let s = size;
    let (w, h) = (s, s * 0.78);
    let top = s / 2.0 - h / 2.0 + s * 0.02;
    let radius = u(s * 0.07);
    let (area_w, area_h) = (w * 0.84, h * 0.8);
    let n = previews.len().min(2);
    let mut d = div()
        .flex_none()
        .relative()
        .size(u(s))
        .child(div().absolute().left_0().top(u(top - s * 0.06)).w(u(w * 0.42)).h(u(s * 0.2)).rounded(radius).bg(p.folder_dark.opacity(alpha)))
        .child(div().absolute().left_0().top(u(top)).w(u(w)).h(u(h)).rounded(radius).bg(p.folder_dark.opacity(alpha)));
    // Photos: the second one behind, shifted right and up.
    for (i, tex) in previews.iter().take(2).enumerate().rev() {
        let sz = tex.size(0);
        let (tw, th) = (i32::from(sz.width).max(1) as f32, i32::from(sz.height).max(1) as f32);
        let k = (area_w / tw).min(area_h / th);
        let (dw, dh) = (tw * k, th * k);
        let (dx, dy) = if n == 2 && i == 1 { (w * 0.07, -h * 0.07) } else if n == 2 { (-w * 0.04, 0.0) } else { (0.0, 0.0) };
        let border = (s * 0.018).max(1.5);
        d = d.child(
            div()
                .absolute()
                .left(u((w - dw) / 2.0 + dx - border))
                .top(u(top + h * 0.07 + dy - border))
                .p(u(border))
                .rounded(u(s * 0.03))
                .bg(rgb(255, 255, 255).opacity(alpha))
                .child(img(tex.clone()).w(u(dw)).h(u(dh)).object_fit(ObjectFit::Fill).rounded(u(s * 0.03)).opacity(alpha)),
        );
    }
    // Front flap, lower when there are photos.
    let cut = if n > 0 { 0.6 } else { 0.16 };
    d.child(
        div()
            .absolute()
            .left_0()
            .top(u(top + h * cut))
            .w(u(w))
            .h(u(h * (1.0 - cut)))
            .rounded(radius)
            .bg(p.folder.opacity(alpha))
            .child(div().absolute().left(radius).right(radius).top(px(1.0)).h(u((s * 0.012).max(1.0))).bg(rgb(255, 255, 255).opacity(0.16 * alpha))),
    )
    .into_any_element()
}
