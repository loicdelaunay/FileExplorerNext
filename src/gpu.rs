//! Graphics card used to draw the window (Options > Advanced > Graphics
//! card). Windows keeps this choice per program (Settings > Display >
//! Graphics): it is read and written there, and applies at the next start.
//! macOS chooses by itself; on Linux `GPUI_DEVICE_ID` forces a card.

use crate::settings::GpuMode;
use std::sync::OnceLock;

/// Choice in force when the window was created.
static STARTUP: OnceLock<GpuMode> = OnceLock::new();

/// Can the card be chosen here?
pub fn available() -> bool {
    cfg!(windows)
}

/// Before the window is created: tells the system.
pub fn apply(mode: GpuMode) {
    let _ = STARTUP.set(mode);
    #[cfg(windows)]
    crate::platform::set_gpu_preference(mode);
}

/// The choice differs from the one the window was created with.
pub fn needs_restart(mode: GpuMode) -> bool {
    STARTUP.get().is_some_and(|m| *m != mode)
}
