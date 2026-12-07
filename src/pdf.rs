//! PDF rendering for the preview pane and thumbnails (pure Rust, `hayro`):
//! no Windows PDF handler or DLL needed, same result on every machine.
//!
//! Rendering runs on worker threads and is isolated: a malformed PDF that
//! makes the renderer panic only fails its own preview.

use std::path::Path;

/// Files larger than this are not rendered (they would be read in full).
const MAX_FILE: u64 = 512 * 1024 * 1024;

pub struct RenderedPage {
    pub image: image::RgbaImage,
    /// 0-based page index actually rendered.
    pub page: usize,
    pub pages: usize,
    /// Page size in points (1/72 inch).
    pub size_pt: (f32, f32),
}

/// Renders `page` (0-based, clamped) so that its longest side is `max_px`.
pub fn render_page(path: &Path, page: usize, max_px: u32) -> Option<RenderedPage> {
    render_page_capped(path, page, max_px, u64::MAX)
}

/// Same, with at most `max_pixels` pixels (zoomed previews of large pages).
pub fn render_page_capped(path: &Path, page: usize, max_px: u32, max_pixels: u64) -> Option<RenderedPage> {
    let len = std::fs::metadata(path).ok()?.len();
    if len == 0 || len > MAX_FILE {
        return None;
    }
    let data = std::fs::read(path).ok()?;
    // Isolate the renderer: a panic on a malformed file must not take the
    // app down (release builds unwind).
    std::panic::catch_unwind(move || render_bytes(data, page, max_px, max_pixels)).ok().flatten()
}

fn render_bytes(data: Vec<u8>, page: usize, max_px: u32, max_pixels: u64) -> Option<RenderedPage> {
    use hayro::hayro_interpret::InterpreterSettings;
    use hayro::hayro_syntax::Pdf;
    use hayro::vello_cpu::color::palette::css::WHITE;
    use hayro::{render, PixmapSettings, RenderCache, RenderSettings};

    let pdf = Pdf::new(data).ok()?;
    let pages = pdf.pages();
    let count = pages.len();
    if count == 0 {
        return None;
    }
    let index = page.min(count - 1);
    let p = pages.get(index)?;
    let (w, h) = p.render_dimensions();
    if !(w > 0.0 && h > 0.0) {
        return None;
    }
    let mut scale = (max_px as f32 / w.max(h)).min(16.0);
    let area = (w * scale) as f64 * (h * scale) as f64;
    if area > max_pixels as f64 {
        scale *= (max_pixels as f64 / area).sqrt() as f32;
    }
    let settings = PixmapSettings { x_scale: scale, y_scale: scale, bg_color: WHITE };
    let cache = RenderCache::new();
    let pixmap = render(p, &cache, &InterpreterSettings::default(), &RenderSettings::default(), &settings);
    let (pw, ph) = (pixmap.width() as u32, pixmap.height() as u32);
    if pw == 0 || ph == 0 {
        return None;
    }
    // Opaque white background: premultiplied == straight alpha.
    let image = image::RgbaImage::from_raw(pw, ph, pixmap.data_as_u8_slice().to_vec())?;
    Some(RenderedPage { image, page: index, pages: count, size_pt: (w, h) })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A minimal two-page PDF (hand-written, offsets computed below).
    fn sample_pdf() -> Vec<u8> {
        let objects = [
            "<< /Type /Catalog /Pages 2 0 R >>",
            "<< /Type /Pages /Kids [3 0 R 5 0 R] /Count 2 >>",
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 200 100] /Contents 4 0 R /Resources << /Font << /F1 7 0 R >> >> >>",
            "<< /Length 44 >>\nstream\n0 0 1 rg 20 20 160 60 re f BT ET 0 0 0 RG\nendstream",
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 100 200] /Contents 6 0 R >>",
            "<< /Length 23 >>\nstream\n1 0 0 rg 0 0 50 50 re f\nendstream",
            "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>",
        ];
        let mut out = b"%PDF-1.4\n".to_vec();
        let mut offsets = Vec::new();
        for (i, o) in objects.iter().enumerate() {
            offsets.push(out.len());
            out.extend_from_slice(format!("{} 0 obj\n{o}\nendobj\n", i + 1).as_bytes());
        }
        let xref = out.len();
        out.extend_from_slice(format!("xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1).as_bytes());
        for off in offsets {
            out.extend_from_slice(format!("{off:010} 00000 n \n").as_bytes());
        }
        out.extend_from_slice(format!("trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n", objects.len() + 1).as_bytes());
        out
    }

    #[test]
    fn renders_pages_and_clamps() {
        let d = std::env::temp_dir().join(format!("fen-pdf-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let f = d.join("a.pdf");
        std::fs::write(&f, sample_pdf()).unwrap();
        let p0 = render_page(&f, 0, 400).expect("page 1");
        assert_eq!(p0.pages, 2);
        assert_eq!((p0.image.width(), p0.image.height()), (400, 200));
        // Blue rectangle in the middle, white margin.
        assert_eq!(p0.image.get_pixel(200, 100).0, [0, 0, 255, 255]);
        assert_eq!(p0.image.get_pixel(2, 2).0, [255, 255, 255, 255]);
        let p1 = render_page(&f, 9, 400).expect("last page");
        assert_eq!(p1.page, 1);
        assert_eq!((p1.image.width(), p1.image.height()), (200, 400));
        // Not a PDF / garbage: no panic, no image.
        std::fs::write(&f, b"%PDF-1.4\ngarbage \x00\x01 obj << /Kids [").unwrap();
        assert!(render_page(&f, 0, 200).is_none());
        let _ = std::fs::remove_dir_all(&d);
    }
}
