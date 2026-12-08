//! Graphics card used to draw the window (Options > Advanced > Graphics
//! card): automatic (the system's choice), power saving, high performance or
//! a given GPU. Applied when the window is created, so a change needs a
//! restart. The adapters wgpu offers are recorded for the Options page.

use crate::settings::GpuMode;
use parking_lot::Mutex;

/// A GPU as listed in Options (several backends can expose the same card).
#[derive(Clone, Debug, PartialEq)]
pub struct GpuInfo {
    pub name: String,
    /// "dedicated", "integrated", "software"…
    pub kind: Kind,
    /// "Vulkan", "DirectX 12"…
    pub backends: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Dedicated,
    Integrated,
    Software,
    Virtual,
    Other,
}

struct State {
    /// Choice the window was created with.
    startup: Option<(GpuMode, String)>,
    /// Adapters offered by wgpu at startup.
    seen: Vec<GpuInfo>,
    /// Adapter in use: name, backend.
    used: Option<(String, String)>,
}

static STATE: Mutex<State> = Mutex::new(State { startup: None, seen: Vec::new(), used: None });

pub fn adapters() -> Vec<GpuInfo> {
    STATE.lock().seen.clone()
}

pub fn in_use() -> Option<(String, String)> {
    STATE.lock().used.clone()
}

/// The choice differs from the one the window was created with.
pub fn needs_restart(mode: GpuMode, name: &str) -> bool {
    match &STATE.lock().startup {
        Some((m, n)) => *m != mode || (mode == GpuMode::Named && n != name),
        None => false,
    }
}

/// Picks among `adapters` (index), given whether each can draw in the window.
/// Auto: the first one, in the order of the system (on Windows it follows
/// Settings > Display > Graphics for this app). Power saving / high
/// performance: integrated / dedicated first. Named: that GPU, else auto.
pub fn choose(kinds: &[Kind], names: &[String], usable: &[bool], mode: GpuMode, name: &str) -> Option<usize> {
    let ok: Vec<usize> = (0..kinds.len()).filter(|&i| usable[i]).collect();
    let first = *ok.first()?;
    let rank = |k: Kind, integrated_first: bool| match k {
        Kind::Dedicated if integrated_first => 2,
        Kind::Integrated if integrated_first => 1,
        Kind::Dedicated => 1,
        Kind::Integrated => 2,
        Kind::Other => 3,
        Kind::Virtual => 4,
        Kind::Software => 5,
    };
    let pick = match mode {
        GpuMode::Auto => None,
        GpuMode::LowPower => ok.iter().copied().min_by_key(|&i| rank(kinds[i], true)),
        GpuMode::HighPerformance => ok.iter().copied().min_by_key(|&i| rank(kinds[i], false)),
        GpuMode::Named => ok.iter().copied().find(|&i| names[i] == name),
    };
    Some(pick.unwrap_or(first))
}

#[cfg(feature = "wgpu")]
mod imp {
    use super::*;
    use eframe::egui_wgpu::{self, wgpu};
    use std::sync::Arc;

    fn kind(t: wgpu::DeviceType) -> Kind {
        match t {
            wgpu::DeviceType::DiscreteGpu => Kind::Dedicated,
            wgpu::DeviceType::IntegratedGpu => Kind::Integrated,
            wgpu::DeviceType::Cpu => Kind::Software,
            wgpu::DeviceType::VirtualGpu => Kind::Virtual,
            wgpu::DeviceType::Other => Kind::Other,
        }
    }

    fn backend(b: wgpu::Backend) -> String {
        match b {
            wgpu::Backend::Vulkan => "Vulkan".into(),
            wgpu::Backend::Dx12 => "DirectX 12".into(),
            wgpu::Backend::Metal => "Metal".into(),
            wgpu::Backend::Gl => "OpenGL".into(),
            other => format!("{other:?}"),
        }
    }

    /// Renderer configuration for `mode` (and `name` for a given GPU).
    pub fn wgpu_options(mode: GpuMode, name: String) -> egui_wgpu::WgpuConfiguration {
        STATE.lock().startup = Some((mode, name.clone()));
        let mut cfg = egui_wgpu::WgpuConfiguration::default();
        if let egui_wgpu::WgpuSetup::CreateNew(setup) = &mut cfg.wgpu_setup {
            setup.native_adapter_selector = Some(Arc::new(move |adapters: &[wgpu::Adapter], surface: Option<&wgpu::Surface<'_>>| {
                let infos: Vec<wgpu::AdapterInfo> = adapters.iter().map(|a| a.get_info()).collect();
                let kinds: Vec<Kind> = infos.iter().map(|i| kind(i.device_type)).collect();
                let names: Vec<String> = infos.iter().map(|i| i.name.clone()).collect();
                let usable: Vec<bool> = adapters.iter().map(|a| surface.is_none_or(|s| a.is_surface_supported(s))).collect();
                // List for Options: one entry per card, with its backends.
                let mut seen: Vec<GpuInfo> = Vec::new();
                for (i, info) in infos.iter().enumerate() {
                    let b = backend(info.backend);
                    match seen.iter_mut().find(|g| g.name == info.name) {
                        Some(g) => {
                            if !g.backends.contains(&b) {
                                g.backends.push(b);
                            }
                        }
                        None => seen.push(GpuInfo { name: info.name.clone(), kind: kinds[i], backends: vec![b] }),
                    }
                }
                let pick = choose(&kinds, &names, &usable, mode, &name);
                let mut st = STATE.lock();
                st.seen = seen;
                let i = pick.ok_or_else(|| "no graphics adapter can draw in this window".to_string())?;
                st.used = Some((infos[i].name.clone(), backend(infos[i].backend)));
                Ok(adapters[i].clone())
            }));
        }
        cfg
    }
}

#[cfg(feature = "wgpu")]
pub use imp::wgpu_options;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn choose_follows_mode() {
        // System order: integrated first (laptop), then dedicated, software.
        let kinds = [Kind::Integrated, Kind::Dedicated, Kind::Software];
        let names = ["Intel".to_string(), "NVIDIA".to_string(), "WARP".to_string()];
        let all = [true, true, true];
        assert_eq!(choose(&kinds, &names, &all, GpuMode::Auto, ""), Some(0));
        assert_eq!(choose(&kinds, &names, &all, GpuMode::HighPerformance, ""), Some(1));
        assert_eq!(choose(&kinds, &names, &all, GpuMode::LowPower, ""), Some(0));
        assert_eq!(choose(&kinds, &names, &all, GpuMode::Named, "WARP"), Some(2));
        // Unknown or unusable GPU: automatic choice, never a failure.
        assert_eq!(choose(&kinds, &names, &all, GpuMode::Named, "AMD"), Some(0));
        let no_nvidia = [true, false, true];
        assert_eq!(choose(&kinds, &names, &no_nvidia, GpuMode::Named, "NVIDIA"), Some(0));
        assert_eq!(choose(&kinds, &names, &no_nvidia, GpuMode::HighPerformance, ""), Some(0));
        let none = [false, false, false];
        assert_eq!(choose(&kinds, &names, &none, GpuMode::Auto, ""), None);
        // Dedicated listed first on a desktop: auto keeps the system order.
        let kinds = [Kind::Dedicated, Kind::Integrated];
        let names = ["NVIDIA".to_string(), "Intel".to_string()];
        assert_eq!(choose(&kinds, &names, &[true, true], GpuMode::Auto, ""), Some(0));
        assert_eq!(choose(&kinds, &names, &[true, true], GpuMode::LowPower, ""), Some(1));
    }

    #[test]
    fn restart_needed_only_on_change() {
        STATE.lock().startup = Some((GpuMode::Auto, String::new()));
        assert!(!needs_restart(GpuMode::Auto, ""));
        assert!(!needs_restart(GpuMode::Auto, "ignored"));
        assert!(needs_restart(GpuMode::HighPerformance, ""));
        STATE.lock().startup = Some((GpuMode::Named, "A".into()));
        assert!(!needs_restart(GpuMode::Named, "A"));
        assert!(needs_restart(GpuMode::Named, "B"));
    }
}
