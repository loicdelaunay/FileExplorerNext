//! Event bus from background workers to the UI thread.
//!
//! Workers call [`emit`]; the UI drains [`drain`] each time it is woken.
//! Emitting also wakes the UI, so results appear immediately.

use crate::model::{DriveInfo, FileEntry};
use crossbeam_channel::{unbounded, Receiver, Sender};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};

pub enum AppEvent {
    /// Cached listing (memory or SQLite) shown instantly while the real scan runs.
    ListSnapshot {
        tab: u64,
        req: u64,
        entries: Arc<Vec<FileEntry>>,
    },
    ListBatch {
        tab: u64,
        req: u64,
        entries: Vec<FileEntry>,
    },
    ListDone {
        tab: u64,
        req: u64,
        error: Option<String>,
    },
    TrashListed {
        tab: u64,
        req: u64,
        entries: Vec<FileEntry>,
        items: Vec<trash::TrashItem>,
        error: Option<String>,
    },
    SearchBatch {
        tab: u64,
        req: u64,
        entries: Vec<FileEntry>,
    },
    /// Deep search progress (folders explored, bytes read, current work).
    SearchProgress {
        tab: u64,
        req: u64,
        progress: crate::deepsearch::Progress,
    },
    SearchDone {
        tab: u64,
        req: u64,
        from_index: bool,
    },
    DirChanged(PathBuf),
    /// A path to open (typed, palette, favorite...) was checked: `is_dir` is
    /// `None` when it does not exist.
    PathChecked {
        tab: u64,
        /// Location shown when it was asked (ignored if the user moved on).
        from: crate::model::Location,
        /// Text typed in the address bar, if any.
        typed: Option<String>,
        path: PathBuf,
        is_dir: Option<bool>,
    },
    /// The path typed in the Ctrl+K palette exists.
    QuickPath {
        req: u64,
        path: PathBuf,
    },
    /// A file was handed to its application (or not).
    FileOpened {
        path: PathBuf,
        error: Option<String>,
    },
    /// "Quit" of the system's menu (macOS).
    Quit,
    /// Another line of the menu bar.
    #[cfg(target_os = "macos")]
    MenuBar(crate::ui::menus::MenuBar),
    /// Another launch handed over its command line (single instance).
    Activate(Vec<String>),
    /// A copy was cancelled; these top-level items were already copied.
    CopyCancelled(Vec<PathBuf>),
    TreeChildren {
        path: PathBuf,
        dirs: Arc<Vec<PathBuf>>,
    },
    Drives(Vec<DriveInfo>),
    OpFinished {
        error: Option<String>,
        refresh: Vec<PathBuf>,
        select: Vec<PathBuf>,
    },
    Conflict(ConflictRequest),
    FolderStats {
        id: u64,
        size: u64,
        files: u64,
        dirs: u64,
        done: bool,
    },
    Preview(crate::preview::PreviewResult),
    Toast(String),
    /// Result of importing Windows Explorer's pinned items: (folders, files).
    ExplorerPins(Result<(Vec<PathBuf>, Vec<PathBuf>), String>),
    /// Index results for the Ctrl+K palette.
    Quick {
        req: u64,
        entries: Vec<FileEntry>,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConflictChoice {
    Replace,
    Skip,
    KeepBoth,
    Cancel,
}

pub struct ConflictRequest {
    pub src: PathBuf,
    pub dst: PathBuf,
    pub src_size: u64,
    pub dst_size: u64,
    pub src_modified: i64,
    pub dst_modified: i64,
    pub reply: Sender<(ConflictChoice, bool)>,
}

struct Bus {
    tx: Sender<AppEvent>,
    rx: Receiver<AppEvent>,
}

fn bus() -> &'static Bus {
    static BUS: OnceLock<Bus> = OnceLock::new();
    BUS.get_or_init(|| {
        let (tx, rx) = unbounded();
        Bus {
            tx,
            rx,
        }
    })
}

type WakeTx = futures_channel::mpsc::UnboundedSender<()>;
static WAKE: OnceLock<WakeTx> = OnceLock::new();
/// A wake-up is already on its way.
static PENDING: AtomicBool = AtomicBool::new(false);

/// The UI listens to the returned channel (once) and calls [`woken`] before
/// it handles the events.
pub fn listen() -> futures_channel::mpsc::UnboundedReceiver<()> {
    let (tx, rx) = futures_channel::mpsc::unbounded();
    let _ = WAKE.set(tx);
    rx
}

pub fn woken() {
    PENDING.store(false, Ordering::SeqCst);
}

pub fn emit(ev: AppEvent) {
    let _ = bus().tx.send(ev);
    request_repaint();
}

/// Wakes the UI: it handles the events, then draws again. Any thread.
pub fn request_repaint() {
    if let Some(tx) = WAKE.get() {
        if !PENDING.swap(true, Ordering::SeqCst) {
            let _ = tx.unbounded_send(());
        }
    }
}

/// Non-blocking drain of pending events (bounded to keep frames short).
pub fn drain(max: usize) -> Vec<AppEvent> {
    let b = bus();
    let mut v = Vec::new();
    while v.len() < max {
        match b.rx.try_recv() {
            Ok(e) => v.push(e),
            Err(_) => break,
        }
    }
    if !b.rx.is_empty() {
        request_repaint();
    }
    v
}
