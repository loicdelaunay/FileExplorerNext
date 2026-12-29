//! Material 3 color system generated from a seed (accent) color, mapped onto
//! the theme of the component library; interface scale and fonts.

use crate::settings::TextRendering;
use gpui_kit::component::{Theme, ThemeMode};
use gpui_kit::{px, BoxShadow, FontWeight, Hsla, Pixels, Rgba, SharedString};
use std::cell::Cell;
use std::sync::atomic::{AtomicU32, Ordering};

#[derive(Clone, Copy, Debug)]
pub struct Palette {
    pub dark: bool,
    pub primary: Hsla,
    pub on_primary: Hsla,
    pub primary_container: Hsla,
    pub on_primary_container: Hsla,
    pub secondary_container: Hsla,
    pub on_secondary_container: Hsla,
    pub tertiary: Hsla,
    pub surface: Hsla,
    pub surface_lowest: Hsla,
    pub surface_low: Hsla,
    pub surface_container: Hsla,
    pub surface_high: Hsla,
    pub surface_highest: Hsla,
    pub on_surface: Hsla,
    pub on_surface_variant: Hsla,
    pub outline: Hsla,
    pub outline_variant: Hsla,
    pub error: Hsla,
    pub on_error: Hsla,
    pub error_container: Hsla,
    pub success: Hsla,
    pub warning: Hsla,
    pub scrim: Hsla,
    pub shadow: Hsla,
    /// Window chrome background (title bar, toolbars, navigation pane).
    pub bg: Hsla,
    /// Background of the main content card.
    pub card: Hsla,
    pub folder: Hsla,
    pub folder_dark: Hsla,
}

impl Palette {
    /// State layer (hover) on top of a surface.
    pub fn hover(&self) -> Hsla {
        self.on_surface.opacity(0.08)
    }
    pub fn pressed(&self) -> Hsla {
        self.on_surface.opacity(0.12)
    }
    pub fn selection(&self) -> Hsla {
        self.secondary_container
    }
    pub fn selection_hover(&self) -> Hsla {
        blend(self.secondary_container, self.on_secondary_container, 0.08)
    }
    pub fn focus_ring(&self) -> Hsla {
        self.primary
    }
}

pub fn rgb(r: u8, g: u8, b: u8) -> Hsla {
    Rgba { r: r as f32 / 255.0, g: g as f32 / 255.0, b: b as f32 / 255.0, a: 1.0 }.into()
}

pub fn hex(v: u32) -> Hsla {
    rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)
}

fn black(alpha: u8) -> Hsla {
    rgb(0, 0, 0).opacity(alpha as f32 / 255.0)
}

/// `a` with `t` (0..1) of `b`.
pub fn blend(a: Hsla, b: Hsla, t: f32) -> Hsla {
    let (a, b): (Rgba, Rgba) = (a.into(), b.into());
    let l = |x: f32, y: f32| x + (y - x) * t;
    Rgba { r: l(a.r, b.r), g: l(a.g, b.g), b: l(a.b, b.b), a: 1.0 }.into()
}

// ---------------------------------------------------------------------------
// CIELAB helpers (tone = L*, like Material's HCT tone)

fn srgb_to_linear(c: f32) -> f32 {
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

fn linear_to_srgb(c: f32) -> f32 {
    if c <= 0.003_130_8 {
        c * 12.92
    } else {
        1.055 * c.powf(1.0 / 2.4) - 0.055
    }
}

const XN: f32 = 0.950_47;
const YN: f32 = 1.0;
const ZN: f32 = 1.088_83;

fn f_lab(t: f32) -> f32 {
    let d = 6.0 / 29.0;
    if t > d * d * d {
        t.cbrt()
    } else {
        t / (3.0 * d * d) + 4.0 / 29.0
    }
}

fn f_lab_inv(t: f32) -> f32 {
    let d = 6.0 / 29.0;
    if t > d {
        t * t * t
    } else {
        3.0 * d * d * (t - 4.0 / 29.0)
    }
}

fn rgb_to_lch(c: [u8; 3]) -> (f32, f32, f32) {
    let r = srgb_to_linear(c[0] as f32 / 255.0);
    let g = srgb_to_linear(c[1] as f32 / 255.0);
    let b = srgb_to_linear(c[2] as f32 / 255.0);
    let x = 0.412_456_4 * r + 0.357_576_1 * g + 0.180_437_5 * b;
    let y = 0.212_672_9 * r + 0.715_152_2 * g + 0.072_175 * b;
    let z = 0.019_333_9 * r + 0.119_192 * g + 0.950_304_1 * b;
    let (fx, fy, fz) = (f_lab(x / XN), f_lab(y / YN), f_lab(z / ZN));
    let l = 116.0 * fy - 16.0;
    let a = 500.0 * (fx - fy);
    let bb = 200.0 * (fy - fz);
    (l, (a * a + bb * bb).sqrt(), bb.atan2(a))
}

fn lch_to_rgb(l: f32, c: f32, h: f32) -> Option<[f32; 3]> {
    let a = c * h.cos();
    let b = c * h.sin();
    let fy = (l + 16.0) / 116.0;
    let fx = fy + a / 500.0;
    let fz = fy - b / 200.0;
    let x = XN * f_lab_inv(fx);
    let y = YN * f_lab_inv(fy);
    let z = ZN * f_lab_inv(fz);
    let r = 3.240_454_2 * x - 1.537_138_5 * y - 0.498_531_4 * z;
    let g = -0.969_266 * x + 1.876_010_8 * y + 0.041_556 * z;
    let bl = 0.055_643_4 * x - 0.204_025_9 * y + 1.057_225_2 * z;
    let eps = 0.0005;
    if [r, g, bl].iter().all(|v| (-eps..=1.0 + eps).contains(v)) {
        Some([linear_to_srgb(r.clamp(0.0, 1.0)), linear_to_srgb(g.clamp(0.0, 1.0)), linear_to_srgb(bl.clamp(0.0, 1.0))])
    } else {
        None
    }
}

/// Color with the given hue/chroma at tone `t` (0..100), chroma reduced to fit sRGB.
fn tone(hue: f32, chroma: f32, t: f32) -> Hsla {
    let t = t.clamp(0.0, 100.0);
    if let Some(c) = lch_to_rgb(t, chroma, hue) {
        return to_c32(c);
    }
    let (mut lo, mut hi) = (0.0f32, chroma);
    let mut best = lch_to_rgb(t, 0.0, hue).unwrap_or([t / 100.0; 3]);
    for _ in 0..18 {
        let mid = (lo + hi) / 2.0;
        match lch_to_rgb(t, mid, hue) {
            Some(c) => {
                best = c;
                lo = mid;
            }
            None => hi = mid,
        }
    }
    to_c32(best)
}

fn to_c32(c: [f32; 3]) -> Hsla {
    rgb(
        (c[0] * 255.0).round() as u8,
        (c[1] * 255.0).round() as u8,
        (c[2] * 255.0).round() as u8,
    )
}

pub fn palette(seed: [u8; 3], dark: bool) -> Palette {
    let (_, sc, h) = rgb_to_lch(seed);
    let pc = sc.max(48.0);
    let p = |t: f32| tone(h, pc, t);
    let s = |t: f32| tone(h, 16.0, t);
    let tt = |t: f32| tone(h + 1.0, 28.0, t);
    let n = |t: f32| tone(h, 3.0, t);
    let nv = |t: f32| tone(h, 7.0, t);
    if !dark {
        Palette {
            dark,
            primary: p(40.0),
            on_primary: p(100.0),
            primary_container: p(90.0),
            on_primary_container: p(10.0),
            secondary_container: s(88.0),
            on_secondary_container: s(10.0),
            tertiary: tt(40.0),
            surface: n(98.0),
            surface_lowest: n(100.0),
            surface_low: n(96.0),
            surface_container: n(94.0),
            surface_high: n(92.0),
            surface_highest: n(90.0),
            on_surface: n(10.0),
            on_surface_variant: nv(30.0),
            outline: nv(50.0),
            outline_variant: nv(80.0),
            error: rgb(0xB3, 0x26, 0x1E),
            on_error: rgb(0xFF, 0xFF, 0xFF),
            error_container: rgb(0xF9, 0xDE, 0xDC),
            success: rgb(0x1E, 0x8E, 0x3E),
            warning: rgb(0xC2, 0x6B, 0x00),
            scrim: black(90),
            shadow: black(40),
            bg: n(94.0),
            card: n(99.0),
            folder: rgb(0xF2, 0xB7, 0x05),
            folder_dark: rgb(0xD9, 0x9A, 0x00),
        }
    } else {
        Palette {
            dark,
            primary: p(80.0),
            on_primary: p(20.0),
            primary_container: p(30.0),
            on_primary_container: p(90.0),
            secondary_container: s(30.0),
            on_secondary_container: s(90.0),
            tertiary: tt(80.0),
            surface: n(6.0),
            surface_lowest: n(4.0),
            surface_low: n(10.0),
            surface_container: n(12.0),
            surface_high: n(17.0),
            surface_highest: n(22.0),
            on_surface: n(90.0),
            on_surface_variant: nv(80.0),
            outline: nv(60.0),
            outline_variant: nv(30.0),
            error: rgb(0xF2, 0xB8, 0xB5),
            on_error: rgb(0x60, 0x14, 0x10),
            error_container: rgb(0x8C, 0x1D, 0x18),
            success: rgb(0x81, 0xC9, 0x95),
            warning: rgb(0xFF, 0xB9, 0x5C),
            scrim: black(140),
            shadow: black(90),
            bg: n(10.0),
            card: n(14.0),
            folder: rgb(0xFF, 0xC8, 0x3D),
            folder_dark: rgb(0xE0, 0xA4, 0x1A),
        }
    }
}

// ---------------------------------------------------------------------------
// Sizes and fonts

static SCALE: AtomicU32 = AtomicU32::new(0x3F80_0000); // 1.0

/// Interface scale (Options > Appearance).
pub fn scale() -> f32 {
    f32::from_bits(SCALE.load(Ordering::Relaxed))
}

/// Every size of the interface goes through this: `v` points at the chosen
/// interface scale.
pub fn u(v: f32) -> Pixels {
    px(v * scale())
}

/// Weight of titles, buttons and selected names.
pub const SEMIBOLD: FontWeight = FontWeight::SEMIBOLD;

/// Shadow of menus and floating bars.
pub fn popup_shadow() -> Vec<BoxShadow> {
    shadow(4.0, 16.0)
}

/// Shadow of dialogs.
pub fn dialog_shadow() -> Vec<BoxShadow> {
    shadow(8.0, 28.0)
}

fn shadow(y: f32, blur: f32) -> Vec<BoxShadow> {
    vec![BoxShadow {
        color: pal().shadow,
        offset: gpui_kit::point(px(0.0), u(y)),
        blur_radius: u(blur),
        spread_radius: px(0.0),
        inset: false,
    }]
}

thread_local! {
    static PALETTE: Cell<Option<Palette>> = const { Cell::new(None) };
}

/// Current colors (UI thread).
pub fn pal() -> Palette {
    PALETTE.with(|c| c.get()).unwrap_or_else(|| palette([0x0B, 0x57, 0xD0], false))
}

/// Interface font, by order of preference.
fn font_family() -> &'static str {
    if cfg!(windows) {
        "Segoe UI"
    } else {
        // San Francisco on macOS, the desktop's font on Linux.
        ".SystemUIFont"
    }
}

pub fn mono_family() -> &'static str {
    if cfg!(windows) {
        "Cascadia Mono"
    } else if cfg!(target_os = "macos") {
        "Menlo"
    } else {
        "DejaVu Sans Mono"
    }
}

/// Applies the colors, the scale and the text rendering everywhere,
/// component library included (text fields, scroll bars).
pub fn apply(p: &Palette, ui_scale: f32, text: TextRendering, cx: &mut gpui_kit::App) {
    use gpui_kit::TextRenderingMode as M;
    PALETTE.with(|c| c.set(Some(*p)));
    SCALE.store(ui_scale.clamp(0.5, 3.0).to_bits(), Ordering::Relaxed);
    cx.set_text_rendering_mode(match text {
        TextRendering::System => M::PlatformDefault,
        TextRendering::ClearType => M::Subpixel,
        TextRendering::Smooth => M::Grayscale,
    });
    Theme::change(if p.dark { ThemeMode::Dark } else { ThemeMode::Light }, None, cx);
    // `update` keeps the library's copies of the colors in step.
    Theme::update(cx, |th| library_theme(th, p));
}

fn library_theme(th: &mut Theme, p: &Palette) {
    if cfg!(windows) {
        th.font_family = SharedString::from(font_family());
    }
    th.mono_font_family = SharedString::from(mono_family());
    th.font_size = u(13.5);
    th.mono_font_size = u(12.5);
    th.radius = u(10.0);
    th.radius_lg = u(12.0);
    // Something longer than its pane can be seen, and the bar grabbed.
    th.scrollbar_mode = gpui_kit::component::scroll::ScrollbarMode::Always;
    let c = &mut th.colors;
    c.background = p.surface_highest;
    c.foreground = p.on_surface;
    c.border = p.outline_variant;
    c.input = p.outline_variant;
    c.ring = p.primary;
    c.caret = p.primary;
    c.selection = p.primary.opacity(0.35);
    c.muted = p.surface_high;
    c.muted_foreground = p.on_surface_variant;
    c.primary = p.primary;
    c.primary_hover = blend(p.primary, p.on_primary, 0.08);
    c.primary_active = blend(p.primary, p.on_primary, 0.12);
    c.primary_foreground = p.on_primary;
    c.secondary = p.secondary_container;
    c.secondary_hover = blend(p.secondary_container, p.on_secondary_container, 0.08);
    c.secondary_active = blend(p.secondary_container, p.on_secondary_container, 0.12);
    c.secondary_foreground = p.on_secondary_container;
    c.accent = p.hover();
    c.accent_foreground = p.on_surface;
    c.popover = p.surface_container;
    c.popover_foreground = p.on_surface;
    c.link = p.primary;
    c.danger = p.error;
    c.danger_foreground = p.on_error;
    c.success = p.success;
    c.warning = p.warning;
    c.slider_bar = p.primary;
    c.slider_thumb = p.primary;
    c.progress_bar = p.primary;
    c.scrollbar = gpui_kit::transparent_black();
    c.scrollbar_thumb = p.on_surface.opacity(0.35);
    c.scrollbar_thumb_hover = p.on_surface.opacity(0.6);
    c.title_bar = p.bg;
    c.window_border = p.outline_variant;
}

/// Seed color from settings (or the Windows accent color).
pub fn seed_color(accent: crate::settings::Accent) -> [u8; 3] {
    match accent {
        crate::settings::Accent::Rgb(r, g, b) => [r, g, b],
        crate::settings::Accent::System => crate::platform::accent_color().unwrap_or([0x0B, 0x57, 0xD0]),
    }
}
