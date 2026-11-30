//! Embeds the Windows resources into the executable: application icon,
//! version information and a manifest (Common Controls v6 so native shell
//! dialogs such as Properties / Open with get the modern look, per-monitor
//! DPI awareness, long path support and UTF-8 code page).

use std::io::Write;
use std::path::Path;

const MANIFEST: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">
  <assemblyIdentity version="1.0.0.0" processorArchitecture="*" name="FileExplorerNext" type="win32"/>
  <dependency>
    <dependentAssembly>
      <assemblyIdentity type="win32" name="Microsoft.Windows.Common-Controls" version="6.0.0.0"
        processorArchitecture="*" publicKeyToken="6595b64144ccf1df" language="*"/>
    </dependentAssembly>
  </dependency>
  <application xmlns="urn:schemas-microsoft-com:asm.v3">
    <windowsSettings>
      <dpiAwareness xmlns="http://schemas.microsoft.com/SMI/2016/WindowsSettings">PerMonitorV2</dpiAwareness>
      <longPathAware xmlns="http://schemas.microsoft.com/SMI/2016/WindowsSettings">true</longPathAware>
      <activeCodePage xmlns="http://schemas.microsoft.com/SMI/2019/WindowsSettings">UTF-8</activeCodePage>
    </windowsSettings>
  </application>
  <compatibility xmlns="urn:schemas-microsoft-com:compatibility.v1">
    <application>
      <supportedOS Id="{8e0f7a12-bfb3-4fe8-b9a5-48fd50a15a9a}"/>
    </application>
  </compatibility>
</assembly>
"#;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let out = std::path::PathBuf::from(std::env::var("OUT_DIR").unwrap());
    let ico = out.join("app.ico");
    if let Err(e) = write_ico(&ico) {
        println!("cargo:warning=could not write icon: {e}");
        return;
    }
    let mut res = winresource::WindowsResource::new();
    res.set_icon(ico.to_str().unwrap());
    res.set_manifest(MANIFEST);
    res.set("FileDescription", "File Explorer Next");
    res.set("ProductName", "File Explorer Next");
    res.set("OriginalFilename", "FileExplorerNext.exe");
    res.set("LegalCopyright", "MIT License");
    if let Err(e) = res.compile() {
        println!("cargo:warning=Windows resources not embedded: {e}");
    }
}

/// Same artwork as the runtime window icon (see `app_icon` in main.rs),
/// rendered at several sizes with 4x4 supersampling.
fn draw(n: usize) -> Vec<u8> {
    let s = n as f32 / 64.0;
    let inside = |x: f32, y: f32, x0: f32, y0: f32, x1: f32, y1: f32, r: f32| -> bool {
        let (x0, y0, x1, y1, r) = (x0 * s, y0 * s, x1 * s, y1 * s, r * s);
        let cx = x.clamp(x0 + r, x1 - r);
        let cy = y.clamp(y0 + r, y1 - r);
        (x - cx).powi(2) + (y - cy).powi(2) <= r * r
    };
    let mut rgba = vec![0u8; n * n * 4];
    for y in 0..n {
        for x in 0..n {
            let mut acc = [0f32; 4];
            for sy in 0..4 {
                for sx in 0..4 {
                    let fx = x as f32 + (sx as f32 + 0.5) / 4.0;
                    let fy = y as f32 + (sy as f32 + 0.5) / 4.0;
                    let mut c: Option<[f32; 3]> = None;
                    if inside(fx, fy, 2.0, 2.0, 62.0, 62.0, 14.0) {
                        c = Some([11.0, 87.0, 208.0]);
                    }
                    if inside(fx, fy, 12.0, 16.0, 32.0, 28.0, 3.0) || inside(fx, fy, 12.0, 20.0, 52.0, 48.0, 4.0) {
                        c = Some([217.0, 154.0, 0.0]);
                    }
                    if inside(fx, fy, 12.0, 25.0, 52.0, 48.0, 4.0) {
                        c = Some([255.0, 200.0, 61.0]);
                    }
                    if let Some(c) = c {
                        acc[0] += c[0];
                        acc[1] += c[1];
                        acc[2] += c[2];
                        acc[3] += 255.0;
                    }
                }
            }
            let i = (y * n + x) * 4;
            let a = acc[3] / 16.0;
            if a > 0.0 {
                let k = 255.0 / acc[3];
                rgba[i] = (acc[0] * k) as u8;
                rgba[i + 1] = (acc[1] * k) as u8;
                rgba[i + 2] = (acc[2] * k) as u8;
                rgba[i + 3] = a as u8;
            }
        }
    }
    rgba
}

fn write_ico(path: &Path) -> std::io::Result<()> {
    let sizes = [16usize, 24, 32, 48, 64, 128, 256];
    let mut images = Vec::new();
    for &n in &sizes {
        let rgba = draw(n);
        let mut dib = Vec::new();
        // BITMAPINFOHEADER
        dib.extend_from_slice(&40u32.to_le_bytes());
        dib.extend_from_slice(&(n as i32).to_le_bytes());
        dib.extend_from_slice(&((n * 2) as i32).to_le_bytes());
        dib.extend_from_slice(&1u16.to_le_bytes());
        dib.extend_from_slice(&32u16.to_le_bytes());
        dib.extend_from_slice(&0u32.to_le_bytes());
        dib.extend_from_slice(&((n * n * 4) as u32).to_le_bytes());
        dib.extend_from_slice(&[0u8; 16]);
        // XOR bitmap, bottom-up BGRA
        for y in (0..n).rev() {
            for x in 0..n {
                let i = (y * n + x) * 4;
                dib.extend_from_slice(&[rgba[i + 2], rgba[i + 1], rgba[i], rgba[i + 3]]);
            }
        }
        // AND mask (all zero, alpha is used)
        let row = n.div_ceil(32) * 4;
        dib.extend(std::iter::repeat_n(0u8, row * n));
        images.push((n, dib));
    }
    let mut f = std::fs::File::create(path)?;
    f.write_all(&0u16.to_le_bytes())?;
    f.write_all(&1u16.to_le_bytes())?;
    f.write_all(&(images.len() as u16).to_le_bytes())?;
    let mut offset = 6 + 16 * images.len();
    for (n, dib) in &images {
        let b = if *n >= 256 { 0u8 } else { *n as u8 };
        f.write_all(&[b, b, 0, 0])?;
        f.write_all(&1u16.to_le_bytes())?;
        f.write_all(&32u16.to_le_bytes())?;
        f.write_all(&(dib.len() as u32).to_le_bytes())?;
        f.write_all(&(offset as u32).to_le_bytes())?;
        offset += dib.len();
    }
    for (_, dib) in &images {
        f.write_all(dib)?;
    }
    Ok(())
}
