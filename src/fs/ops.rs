//! File operations (copy, move, delete, recycle, restore) running on
//! background threads with progress reporting, cancellation, Windows-style
//! conflict resolution ("Replace / Skip / Keep both") and undo.
//!
//! The built-in copy engine is inspired by TeraCopy: pause / resume, skip
//! the current file, optional CRC32 verification, failed files are skipped
//! and can be retried at the end, optional job queue (one transfer at a
//! time), and transfers are persisted in SQLite so an interrupted copy can be
//! resumed after a restart (partially copied files continue where they
//! stopped). Optionally, copies and moves can be delegated to Windows
//! (IFileOperation, the Explorer engine).

use crate::events::{emit, AppEvent, ConflictChoice, ConflictRequest};
use crate::i18n::t;
use crate::model::FileEntry;
use crate::util;
use parking_lot::{Mutex, RwLock};
use std::collections::HashSet;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::Instant;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OpKind {
    Copy,
    Move,
    Delete,
    Recycle,
    Restore,
    Purge,
    Compress,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileStatus {
    Copied,
    Verified,
    Skipped,
    Failed,
}

#[derive(Clone, Debug)]
pub struct FileRec {
    pub name: String,
    pub size: u64,
    pub status: FileStatus,
}

pub struct OpState {
    pub id: u64,
    pub kind: OpKind,
    pub title: String,
    pub total_bytes: u64,
    pub done_bytes: u64,
    pub total_items: u64,
    pub done_items: u64,
    pub current: String,
    pub started: Instant,
    pub finished: bool,
    pub cancel: Arc<AtomicBool>,
    pub scanning: bool,
    /// TeraCopy-like controls and report.
    pub paused: Arc<AtomicBool>,
    pub skip: Arc<AtomicBool>,
    pub waiting: bool,
    pub verifying: bool,
    pub external: bool,
    pub cur_size: u64,
    pub cur_done: u64,
    pub files: Vec<FileRec>,
    pub failed: Vec<(PathBuf, PathBuf, String)>,
    pub skipped: u64,
    pub verified: u64,
    pub dismissed: bool,
    pub paused_time: std::time::Duration,
    /// Persisted job id (resumable transfer).
    pub job: Option<i64>,
    /// Bytes already present when resuming (excluded from the speed).
    pub resumed_bytes: u64,
    /// Copy: sources and destination folder (for "Copy as ZIP").
    pub srcs: Vec<PathBuf>,
    pub dest: Option<PathBuf>,
    /// The destination is a removable / USB / network location.
    pub dest_external: bool,
    /// "Copy as ZIP" clicked: cancel, then compress into a ZIP instead.
    pub switch_zip: bool,
    /// Top-level items this copy created (offered for deletion on cancel).
    pub made: Vec<PathBuf>,
    /// Parallel copy: configured thread count (0/1 = sequential) and files
    /// being copied right now.
    pub parallel: usize,
    pub active: usize,
    /// "Copy in multi-thread" asked from the progress card: the rest of this
    /// copy goes parallel with this many threads.
    pub want_parallel: usize,
    /// Start of the current pause (shared by parallel workers).
    pub pause_since: Option<Instant>,
    /// Pre-scan ("Preparing..."): when it started (after the queue) and what
    /// it found so far.
    pub scan_since: Option<Instant>,
    pub scan_items: u64,
    pub scan_bytes: u64,
}

impl OpState {
    fn record(&mut self, name: String, size: u64, status: FileStatus) {
        if self.files.len() >= 2000 {
            self.files.remove(0);
        }
        self.files.push(FileRec { name, size, status });
    }

    /// Transfer speed in bytes/s (pauses excluded).
    pub fn speed(&self) -> f64 {
        let secs = (self.started.elapsed().saturating_sub(self.paused_time)).as_secs_f64().max(0.2);
        self.done_bytes.saturating_sub(self.resumed_bytes) as f64 / secs
    }
}

/// Copy engine options (from the settings).
#[derive(Clone, Copy, Debug)]
pub struct CopyOptions {
    pub verify: bool,
    pub skip_errors: bool,
    pub queue: bool,
    pub keep_dates: bool,
    pub buffer_kb: u32,
    pub windows_engine: bool,
    pub persist: bool,
    /// Files copied at the same time within one copy (1 = one at a time).
    pub parallel: usize,
    /// Built-in delete engine (direct Recycle Bin, parallel permanent delete).
    pub fast_delete: bool,
}

impl Default for CopyOptions {
    fn default() -> Self {
        CopyOptions {
            verify: false,
            skip_errors: true,
            queue: false,
            keep_dates: true,
            buffer_kb: 4096,
            windows_engine: false,
            persist: true,
            parallel: 1,
            fast_delete: true,
        }
    }
}

fn options_lock() -> &'static RwLock<CopyOptions> {
    static O: OnceLock<RwLock<CopyOptions>> = OnceLock::new();
    O.get_or_init(|| RwLock::new(CopyOptions::default()))
}

pub fn set_options(o: CopyOptions) {
    *options_lock().write() = o;
}

pub fn options() -> CopyOptions {
    *options_lock().read()
}

/// Serializes transfers when the queue option is on.
fn queue_lock() -> &'static Mutex<()> {
    static Q: OnceLock<Mutex<()>> = OnceLock::new();
    Q.get_or_init(|| Mutex::new(()))
}

pub type OpHandle = Arc<Mutex<OpState>>;

fn ops() -> &'static Mutex<Vec<OpHandle>> {
    static OPS: OnceLock<Mutex<Vec<OpHandle>>> = OnceLock::new();
    OPS.get_or_init(|| Mutex::new(Vec::new()))
}

/// Operations to show: running ones, and finished ones with failures until dismissed.
pub fn active() -> Vec<OpHandle> {
    let mut v = ops().lock();
    v.retain(|o| {
        let s = o.lock();
        !s.dismissed && (!s.finished || !s.failed.is_empty())
    });
    v.clone()
}

static NEXT_ID: AtomicU64 = AtomicU64::new(1);

pub enum Op {
    Copy { srcs: Vec<PathBuf>, dest: PathBuf },
    Move { srcs: Vec<PathBuf>, dest: PathBuf },
    Delete { paths: Vec<PathBuf>, permanent: bool },
    Restore(Vec<trash::TrashItem>),
    Purge(Vec<trash::TrashItem>),
    /// Extract a whole archive into `dest` ("Extract all").
    Extract { archive: PathBuf, dest: PathBuf },
    /// Continue a transfer interrupted by a restart (persisted job).
    Resume { job: i64, srcs: Vec<PathBuf>, dest: PathBuf, is_move: bool },
    /// Copy again the files that failed (src, dst).
    Retry(Vec<(PathBuf, PathBuf)>),
    /// Create an archive (right-click > Compress).
    Compress(crate::compress::Job),
}

fn new_state(kind: OpKind, title: String, count: usize, job: Option<i64>) -> OpHandle {
    Arc::new(Mutex::new(OpState {
        id: NEXT_ID.fetch_add(1, Ordering::Relaxed),
        kind,
        title,
        total_bytes: 0,
        done_bytes: 0,
        total_items: count as u64,
        done_items: 0,
        current: String::new(),
        started: Instant::now(),
        finished: false,
        cancel: Arc::new(AtomicBool::new(false)),
        scanning: true,
        paused: Arc::new(AtomicBool::new(false)),
        skip: Arc::new(AtomicBool::new(false)),
        waiting: false,
        verifying: false,
        external: false,
        cur_size: 0,
        cur_done: 0,
        files: Vec::new(),
        failed: Vec::new(),
        skipped: 0,
        verified: 0,
        dismissed: false,
        paused_time: std::time::Duration::ZERO,
        job,
        resumed_bytes: 0,
        srcs: Vec::new(),
        dest: None,
        dest_external: false,
        switch_zip: false,
        made: Vec::new(),
        parallel: 0,
        active: 0,
        want_parallel: 0,
        pause_since: None,
        scan_since: None,
        scan_items: 0,
        scan_bytes: 0,
    }))
}

pub fn start(op: Op) {
    let (kind, title, count) = match &op {
        Op::Copy { srcs, dest } => (OpKind::Copy, format!("{} {} → {}", t("Copying"), describe(srcs), util::file_name_of(dest)), srcs.len()),
        Op::Move { srcs, dest } => (OpKind::Move, format!("{} {} → {}", t("Moving"), describe(srcs), util::file_name_of(dest)), srcs.len()),
        Op::Delete { paths, permanent } => (
            if *permanent { OpKind::Delete } else { OpKind::Recycle },
            format!("{} {}", t("Deleting"), describe(paths)),
            paths.len(),
        ),
        Op::Restore(items) => (OpKind::Restore, format!("{} {}", t("Restoring"), items.len()), items.len()),
        Op::Purge(items) => (OpKind::Purge, t("Emptying Recycle Bin").to_string(), items.len()),
        Op::Extract { archive, .. } => (OpKind::Copy, format!("{} \"{}\"", t("Extracting"), util::file_name_of(archive)), 1),
        Op::Resume { srcs, dest, is_move, .. } => (
            if *is_move { OpKind::Move } else { OpKind::Copy },
            format!("{} {} → {}", t("Resuming"), describe(srcs), util::file_name_of(dest)),
            srcs.len(),
        ),
        Op::Retry(pairs) => (OpKind::Copy, format!("{} ({})", t("Retrying failed files"), pairs.len()), pairs.len()),
        Op::Compress(job) => (OpKind::Compress, format!("{} {} → {}", t("Compressing"), describe(&job.srcs), util::file_name_of(&job.dest)), job.srcs.len()),
    };
    let opts = options();
    // Built-in transfers are persisted so they can be resumed after a restart.
    let virtual_src = |srcs: &[PathBuf]| srcs.iter().any(|p| crate::archive::split_virtual(p).is_some());
    let job: Option<i64> = match &op {
        Op::Resume { job, .. } => Some(*job),
        Op::Copy { srcs, dest } | Op::Move { srcs, dest }
            if opts.persist && !opts.windows_engine && !virtual_src(srcs) =>
        {
            let id = (std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_micros())
                .unwrap_or(0)
                & 0x7FFF_FFFF_FFFF) as i64;
            crate::db::send(crate::db::DbCmd::PutJob {
                id,
                is_move: matches!(op, Op::Move { .. }),
                srcs: srcs.iter().map(|p| p.to_string_lossy().into_owned()).collect(),
                dest: dest.to_string_lossy().into_owned(),
            });
            Some(id)
        }
        _ => None,
    };
    let state = new_state(kind, title, count, job);
    if let Op::Copy { srcs, dest } = &op {
        let mut s = state.lock();
        s.srcs = srcs.clone();
        s.dest = Some(dest.clone());
    }
    ops().lock().push(state.clone());
    if let Some(id) = job {
        let st = state.clone();
        std::thread::Builder::new()
            .name("job-heartbeat".into())
            .spawn(move || {
                while !st.lock().finished {
                    crate::db::send(crate::db::DbCmd::TouchJob(id));
                    std::thread::sleep(std::time::Duration::from_secs(5));
                }
            })
            .ok();
    }
    std::thread::Builder::new()
        .name("file-op".into())
        .spawn(move || {
            crate::platform::init_com_for_thread();
            // A bug (or a malformed archive) must not leave the card stuck.
            let result = crate::crash::guard(|| Some(run(op, &state)))
                .unwrap_or_else(|| Err((t("Internal error: the operation was stopped. Details in Options > Advanced.").to_string(), Vec::new())));
            let cancelled = state.lock().cancel.load(Ordering::Relaxed);
            if let Some(id) = job {
                // Done (or cancelled by the user): no longer resumable.
                let _ = cancelled;
                crate::db::send(crate::db::DbCmd::DeleteJob(id));
            }
            {
                let mut s = state.lock();
                s.finished = true;
                let long = s.started.elapsed().as_secs() >= 5;
                if long && result.is_ok() && !cancelled && s.failed.is_empty() && !s.external {
                    let msg = match s.kind {
                        OpKind::Delete | OpKind::Purge => format!("{} · {}", t("Deletion complete"), deleted_label(s.done_items)),
                        OpKind::Recycle | OpKind::Restore => String::new(),
                        _ => format!(
                            "{} · {} · {}/s",
                            t("Transfer complete"),
                            util::format_size(s.done_bytes),
                            util::format_size(s.speed() as u64)
                        ),
                    };
                    if !msg.is_empty() {
                        emit(AppEvent::Toast(msg));
                    }
                }
            }
            if cancelled {
                after_cancel(&state);
            }
            let (error, refresh, select) = match result {
                Ok((refresh, select)) => (None, refresh, select),
                Err((e, refresh)) => (Some(e), refresh, Vec::new()),
            };
            emit(AppEvent::OpFinished {
                error,
                refresh,
                select,
            });
        })
        .ok();
}

/// A copy was cancelled: switch to a ZIP ("Copy as ZIP"), or offer to
/// delete what was already copied.
fn after_cancel(st: &OpHandle) {
    let (switch, made, kind, srcs, dest) = {
        let s = st.lock();
        (s.switch_zip, s.made.clone(), s.kind, s.srcs.clone(), s.dest.clone())
    };
    if kind != OpKind::Copy {
        return; // never offer to delete moved files
    }
    if switch {
        for p in &made {
            let _ = remove_path(p);
        }
        if let Some(dest) = dest {
            let format = crate::compress::Format::ZipDeflate;
            let job = crate::compress::Job {
                dest: crate::compress::default_dest(&srcs, &dest, format),
                srcs,
                format,
                level: 2, // "Fast": the device is the bottleneck
                threads: std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4),
                password: None,
                solid: false,
                encrypt_names: false,
                // Part archives on the local disk: the slow device is written once.
                work_dir: Some(std::env::temp_dir()),
            };
            start(Op::Compress(job));
        }
    } else if !made.is_empty() {
        emit(AppEvent::CopyCancelled(made));
    }
}

/// Starts "Copy as ZIP" for a running copy.
/// "Copy in multi-thread" for a running copy: the files not copied yet are
/// copied `threads` at a time (this copy only).
pub fn switch_to_parallel(op: &OpHandle, threads: usize) {
    op.lock().want_parallel = threads.max(2);
}

pub fn switch_to_zip(op: &OpHandle) {
    let mut s = op.lock();
    s.switch_zip = true;
    s.paused.store(false, Ordering::Relaxed);
    s.cancel.store(true, Ordering::Relaxed);
}

fn describe(paths: &[PathBuf]) -> String {
    if paths.len() == 1 {
        format!("\"{}\"", util::file_name_of(&paths[0]))
    } else {
        format!("{} {}", paths.len(), t("items"))
    }
}

type OpResult = Result<(Vec<PathBuf>, Vec<PathBuf>), (String, Vec<PathBuf>)>;

fn run(op: Op, st: &OpHandle) -> OpResult {
    match op {
        Op::Copy { srcs, dest } | Op::Move { srcs, dest }
            if srcs.iter().any(|p| crate::archive::split_virtual(p).is_some()) =>
        {
            // Copying out of an archive = extraction (archives are read-only).
            let (virt, real): (Vec<PathBuf>, Vec<PathBuf>) =
                srcs.into_iter().partition(|p| crate::archive::split_virtual(p).is_some());
            let mut created = extract_members(&virt, &dest, st).map_err(|e| (e, vec![dest.clone()]))?;
            if !real.is_empty() {
                let (_, more) = transfer(real, dest.clone(), false, false, st)?;
                created.extend(more);
            }
            Ok((vec![dest], created))
        }
        Op::Copy { srcs, dest } | Op::Move { srcs, dest }
            if options().windows_engine && crate::platform::has_shell_transfer() =>
        {
            // Delegate to Windows (IFileOperation): native dialogs and progress.
            let is_move = matches!(st.lock().kind, OpKind::Move);
            {
                let mut s = st.lock();
                s.external = true;
                s.scanning = false;
            }
            let mut refresh = vec![dest.clone()];
            if is_move {
                refresh.extend(parents(&srcs));
            }
            crate::platform::shell_transfer(&srcs, &dest, is_move).map_err(|e| (e, refresh.clone()))?;
            Ok((refresh, Vec::new()))
        }
        Op::Copy { srcs, dest } => {
            st.lock().dest_external = crate::platform::is_external_location(&dest);
            transfer(srcs, dest, false, false, st)
        }
        Op::Move { srcs, dest } => transfer(srcs, dest, true, false, st),
        Op::Resume { srcs, dest, is_move, .. } => transfer(srcs, dest, is_move, true, st),
        Op::Retry(pairs) => retry(pairs, st),
        Op::Compress(job) => {
            let refresh = vec![job.dest.parent().map(Path::to_path_buf).unwrap_or_default()];
            let total = crate::compress::total_size(&job.srcs);
            let cancel = {
                let mut s = st.lock();
                s.total_bytes = total;
                s.scanning = false;
                s.cancel.clone()
            };
            let on_bytes = |n: u64| st.lock().done_bytes += n;
            let on_file = |name: &str| {
                let mut s = st.lock();
                if s.current != name {
                    s.current = name.to_string();
                }
            };
            let prog = crate::compress::Progress { cancel: &cancel, on_bytes: &on_bytes, on_file: &on_file };
            match crate::compress::run(&job, &prog) {
                Ok(()) => Ok((refresh, vec![job.dest])),
                Err(_) if cancel.load(Ordering::Relaxed) => Ok((refresh, Vec::new())), // cancelled: no error box
                Err(e) => Err((e, refresh)),
            }
        }
        Op::Extract { archive, dest } => {
            let cancel = st.lock().cancel.clone();
            {
                let mut s = st.lock();
                s.total_bytes = crate::archive::total_size(&archive, &[String::new()]);
                s.scanning = false;
            }
            let refresh = vec![dest.parent().map(Path::to_path_buf).unwrap_or_else(|| dest.clone())];
            std::fs::create_dir_all(&dest).map_err(|e| (e.to_string(), refresh.clone()))?;
            crate::archive::extract(&archive, &[(String::new(), dest.clone())], &cancel, |n, name| {
                let mut s = st.lock();
                s.done_bytes += n;
                if s.current != name {
                    s.current = name.to_string();
                }
            })
            .map_err(|e| (e, refresh.clone()))?;
            Ok((refresh, vec![dest]))
        }
        Op::Delete { paths, permanent } => {
            let refresh: Vec<PathBuf> = parents(&paths);
            if permanent && options().fast_delete {
                delete_fast(&paths, st).map_err(|e| (e, refresh.clone()))?;
            } else if permanent {
                delete_permanently(&paths, st).map_err(|e| (e, refresh.clone()))?;
            } else {
                st.lock().scanning = false;
                let r = recycle(&paths);
                // Even after an error: the items that went are restorable.
                undo_push(UndoAction::Recycled(paths.clone()));
                r.map_err(|e| (e, refresh.clone()))?;
            }
            Ok((refresh, Vec::new()))
        }
        Op::Restore(items) => {
            st.lock().scanning = false;
            let refresh: Vec<PathBuf> = items.iter().map(|i| i.original_parent.clone()).collect();
            crate::trashbin::restore_all(items).map_err(|e| (e, refresh.clone()))?;
            Ok((refresh, Vec::new()))
        }
        Op::Purge(items) => {
            if options().fast_delete {
                purge_fast(items, st).map_err(|e| (e, Vec::new()))?;
            } else {
                st.lock().scanning = false;
                crate::trashbin::purge_all(items).map_err(|e| (e, Vec::new()))?;
            }
            Ok((Vec::new(), Vec::new()))
        }
    }
}

fn parents(paths: &[PathBuf]) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = paths
        .iter()
        .filter_map(|p| p.parent().map(Path::to_path_buf))
        .collect();
    v.sort();
    v.dedup();
    v
}

/// A file copied by a move, with the state of the source when it was read.
struct DoneFile {
    src: PathBuf,
    dst: PathBuf,
    len: u64,
    modified: Option<std::time::SystemTime>,
}

/// Links are copied as links (Unix). Windows keeps its own behaviour.
fn is_link(p: &Path) -> bool {
    cfg!(unix) && std::fs::symlink_metadata(p).is_ok_and(|m| m.file_type().is_symlink())
}

/// A folder with content to copy, not a link to one (Unix).
fn is_real_dir(p: &Path) -> bool {
    p.is_dir() && !is_link(p)
}

/// Metadata of what is copied: the link itself on Unix.
fn item_metadata(p: &Path) -> std::io::Result<std::fs::Metadata> {
    if cfg!(unix) {
        std::fs::symlink_metadata(p)
    } else {
        std::fs::metadata(p)
    }
}

/// Two links are the same item only if they are the same link, wherever
/// they lead.
#[cfg(unix)]
fn same_links(a: &Path, b: &Path) -> Option<bool> {
    use std::os::unix::fs::MetadataExt;
    let (x, y) = (std::fs::symlink_metadata(a).ok()?, std::fs::symlink_metadata(b).ok()?);
    (x.file_type().is_symlink() && y.file_type().is_symlink()).then(|| x.dev() == y.dev() && x.ino() == y.ino())
}

#[cfg(not(unix))]
fn same_links(_a: &Path, _b: &Path) -> Option<bool> {
    None
}

/// Do both paths lead to the same item? Follows links, junctions, `subst`
/// and mapped drives, short names and letter case.
fn same_item(a: &Path, b: &Path) -> bool {
    if let Some(same) = same_links(a, b) {
        return same;
    }
    util::paths_equal(a, b)
        || matches!((std::fs::canonicalize(a), std::fs::canonicalize(b)), (Ok(x), Ok(y)) if x == y)
}

/// Is `inner` the folder `outer` or inside it, links followed?
fn is_inside(inner: &Path, outer: &Path) -> bool {
    util::path_starts_with(inner, outer)
        || matches!((std::fs::canonicalize(inner), std::fs::canonicalize(outer)), (Ok(x), Ok(y)) if x.starts_with(&y))
}

/// Key of a destination in `Ctx::planned` (letter case ignored on Windows).
fn plan_key(p: &Path) -> PathBuf {
    if cfg!(windows) {
        PathBuf::from(p.to_string_lossy().to_lowercase())
    } else {
        p.to_path_buf()
    }
}

/// While a file is being copied it has another name next to its final one:
/// what bears the final name is always complete, and a replaced file stays
/// untouched until the new one is ready.
fn part_path(dst: &Path) -> PathBuf {
    let name = util::file_name_of(dst);
    if name.encode_utf16().count() <= 240 && name.len() <= 240 {
        dst.with_file_name(format!("{name}{PART_SUFFIX}"))
    } else {
        // Too long with the suffix: a short stable name.
        dst.with_file_name(format!("{:08x}-{}{PART_SUFFIX}", crc32fast::hash(name.as_bytes()), name.len()))
    }
}

pub const PART_SUFFIX: &str = ".fen-part";

/// Gives `part` its final name, replacing the old file if any.
fn finish_part(part: &Path, dst: &Path) -> std::io::Result<()> {
    match std::fs::rename(part, dst) {
        Err(e) if cfg!(windows) && e.kind() == std::io::ErrorKind::PermissionDenied => {
            // Replacing a read-only file.
            let mut perm = std::fs::symlink_metadata(dst)?.permissions();
            if !perm.readonly() {
                return Err(e);
            }
            #[allow(clippy::permissions_set_readonly_false)]
            perm.set_readonly(false);
            std::fs::set_permissions(dst, perm)?;
            std::fs::rename(part, dst)
        }
        r => r,
    }
}

#[cfg(test)]
thread_local! {
    /// Answer to every conflict, and "pretend to be on another volume".
    static TEST_CHOICE: std::cell::Cell<Option<ConflictChoice>> = const { std::cell::Cell::new(None) };
    static TEST_NO_RENAME: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Moves by renaming (same volume), replacing an existing file.
fn move_rename(src: &Path, dst: &Path) -> std::io::Result<()> {
    #[cfg(test)]
    if TEST_NO_RENAME.with(|c| c.get()) {
        return Err(std::io::ErrorKind::CrossesDevices.into());
    }
    std::fs::rename(src, dst)
}

struct Ctx<'a> {
    st: &'a OpHandle,
    cancel: Arc<AtomicBool>,
    remembered: Option<ConflictChoice>,
    created: Vec<PathBuf>,
    /// What this transfer added, for Ctrl+Z: new items, topmost only (a
    /// folder merged into an existing one is not listed, its new files are).
    undo: Vec<PathBuf>,
    /// Moves by copy: files copied and folders visited, whose sources are
    /// deleted once the whole item is done.
    is_move: bool,
    done_files: Vec<DoneFile>,
    done_dirs: Vec<PathBuf>,
    /// Destinations already given to a file of a parallel copy.
    planned: HashSet<PathBuf>,
    resume: bool,
    opts: CopyOptions,
    paused: Arc<AtomicBool>,
    skip: Arc<AtomicBool>,
    /// Parallel copy: files are planned first (folders created, conflicts
    /// resolved), then copied by `parallel` threads.
    parallel: usize,
    jobs: Vec<(PathBuf, PathBuf, u64)>,
    /// Copies (not moves) can switch to parallel while running.
    can_parallel: bool,
    /// Created folders whose attributes are still to be copied.
    new_dirs: Vec<(PathBuf, PathBuf)>,
}

impl Ctx<'_> {
    fn new(st: &OpHandle, resume: bool) -> Ctx<'_> {
        let (cancel, paused, skip) = {
            let s = st.lock();
            (s.cancel.clone(), s.paused.clone(), s.skip.clone())
        };
        Ctx {
            st,
            cancel,
            remembered: None,
            created: Vec::new(),
            undo: Vec::new(),
            is_move: false,
            done_files: Vec::new(),
            done_dirs: Vec::new(),
            planned: HashSet::new(),
            resume,
            opts: options(),
            paused,
            skip,
            parallel: 1,
            jobs: Vec::new(),
            can_parallel: false,
            new_dirs: Vec::new(),
        }
    }

    /// Attributes of the created folders, once they are filled: access
    /// lists could forbid adding files.
    fn finish_dirs(&mut self) {
        for (src, dst) in std::mem::take(&mut self.new_dirs) {
            crate::platform::copy_extended(&src, &dst);
        }
    }

    /// Switches the rest of the copy to parallel when asked from the card.
    fn poll_parallel(&mut self) {
        if !self.can_parallel || self.is_parallel() {
            return;
        }
        let mut s = self.st.lock();
        if s.want_parallel > 1 {
            self.parallel = s.want_parallel;
            s.parallel = s.want_parallel;
        }
    }

    fn is_parallel(&self) -> bool {
        self.parallel > 1
    }

    fn cancelled(&self) -> bool {
        self.cancel.load(Ordering::Relaxed)
    }

    /// Blocks while the transfer is paused.
    fn wait_if_paused(&self) {
        if !self.paused.load(Ordering::Relaxed) {
            return;
        }
        {
            let mut s = self.st.lock();
            if s.pause_since.is_none() {
                s.pause_since = Some(Instant::now());
            }
        }
        while self.paused.load(Ordering::Relaxed) && !self.cancelled() {
            std::thread::sleep(std::time::Duration::from_millis(60));
        }
        // Counted once even when several workers were waiting.
        let mut s = self.st.lock();
        if let Some(t0) = s.pause_since.take() {
            s.paused_time += t0.elapsed();
        }
    }

    /// A file could not be copied: record it, and either continue (TeraCopy
    /// behavior) or abort the transfer.
    fn fail(&mut self, src: &Path, dst: &Path, e: &std::io::Error) -> std::io::Result<()> {
        self.record_failure(src, dst, e)
    }

    /// Records a failed file; Err if the transfer must stop (no skip on error).
    fn record_failure(&self, src: &Path, dst: &Path, e: &std::io::Error) -> std::io::Result<()> {
        let mut s = self.st.lock();
        s.failed.push((src.to_path_buf(), dst.to_path_buf(), e.to_string()));
        s.record(util::file_name_of(src), 0, FileStatus::Failed);
        drop(s);
        if self.opts.skip_errors {
            Ok(())
        } else {
            Err(std::io::Error::new(e.kind(), format!("{}: {}", util::file_name_of(src), e)))
        }
    }

    fn add_bytes(&self, n: u64) {
        self.st.lock().done_bytes += n;
    }

    fn resolve(&mut self, src: &Path, dst: &Path) -> ConflictChoice {
        if let Some(c) = self.remembered {
            return c;
        }
        #[cfg(test)]
        if let Some(c) = TEST_CHOICE.with(|c| c.get()) {
            return c;
        }
        // One question at a time, even with several transfers running.
        static ASKING: Mutex<()> = Mutex::new(());
        let _asking = loop {
            if self.cancelled() {
                return ConflictChoice::Cancel;
            }
            if let Some(g) = ASKING.try_lock_for(std::time::Duration::from_millis(200)) {
                break g;
            }
        };
        let s = FileEntry::from_path(src);
        let d = FileEntry::from_path(dst);
        let (tx, rx) = crossbeam_channel::bounded(1);
        emit(AppEvent::Conflict(ConflictRequest {
            src: src.to_path_buf(),
            dst: dst.to_path_buf(),
            src_size: s.as_ref().map_or(0, |e| e.size),
            dst_size: d.as_ref().map_or(0, |e| e.size),
            src_modified: s.as_ref().map_or(0, |e| e.modified),
            dst_modified: d.as_ref().map_or(0, |e| e.modified),
            reply: tx,
        }));
        match rx.recv() {
            Ok((choice, all)) => {
                if all {
                    self.remembered = Some(choice);
                }
                choice
            }
            Err(_) => ConflictChoice::Cancel,
        }
    }
}

/// "Keep both": a free name in `dir`, also avoiding the files planned by a
/// parallel copy and the names of the other source files (`siblings`) which
/// are still to come.
fn free_name(dir: &Path, name: &str, is_dir: bool, ctx: &Ctx, siblings: &HashSet<String>) -> PathBuf {
    util::unique_path_where(dir, name, is_dir, false, |p| {
        std::fs::symlink_metadata(p).is_err()
            && !ctx.planned.contains(&plan_key(p))
            && !siblings.contains(&util::file_name_of(p).to_lowercase())
    })
}

fn names_of(paths: &[PathBuf]) -> HashSet<String> {
    paths.iter().map(|p| util::file_name_of(p).to_lowercase()).collect()
}

/// Extracts archive members (virtual paths) into `dest`, with conflict prompts.
fn extract_members(paths: &[PathBuf], dest: &Path, st: &OpHandle) -> Result<Vec<PathBuf>, String> {
    let cancel = st.lock().cancel.clone();
    let mut groups: Vec<(PathBuf, Vec<String>)> = Vec::new();
    for p in paths {
        if let Some((archive, inner)) = crate::archive::split_virtual(p) {
            match groups.iter_mut().find(|(a, _)| *a == archive) {
                Some((_, v)) => v.push(inner),
                None => groups.push((archive, vec![inner])),
            }
        }
    }
    {
        let mut s = st.lock();
        s.total_bytes = groups.iter().map(|(a, i)| crate::archive::total_size(a, i)).sum();
        s.total_items = paths.len() as u64;
        s.scanning = false;
    }
    let mut ctx = Ctx::new(st, false);
    for (archive, inners) in groups {
        let mut items = Vec::new();
        for inner in inners {
            let name = crate::archive::safe_name(inner.rsplit('/').next().unwrap_or(&inner));
            let mut dst = dest.join(&name);
            if dst.exists() {
                let src = crate::archive::virtual_path(&archive, &inner);
                match ctx.resolve(&src, &dst) {
                    ConflictChoice::Replace => {}
                    ConflictChoice::Skip => continue,
                    ConflictChoice::KeepBoth => dst = util::unique_path(dest, &name, dst.is_dir(), false),
                    ConflictChoice::Cancel => return Ok(ctx.created),
                }
            }
            items.push((inner, dst));
        }
        if items.is_empty() {
            continue;
        }
        // Replaced files and merged folders are not undone (nothing to go
        // back to, and the rest of the folder must stay).
        ctx.undo.extend(items.iter().map(|(_, d)| d).filter(|d| !d.exists()).cloned());
        let made = crate::archive::extract(&archive, &items, &cancel, |n, name| {
            let mut s = st.lock();
            s.done_bytes += n;
            if s.current != name {
                s.current = name.to_string();
            }
        })?;
        ctx.created.extend(made);
    }
    if !ctx.undo.is_empty() {
        undo_push(UndoAction::Created(std::mem::take(&mut ctx.undo)));
    }
    Ok(ctx.created)
}

fn transfer(srcs: Vec<PathBuf>, dest: PathBuf, is_move: bool, resume: bool, st: &OpHandle) -> OpResult {
    transfer_with(srcs, dest, is_move, resume, st, options())
}

fn transfer_with(srcs: Vec<PathBuf>, dest: PathBuf, is_move: bool, resume: bool, st: &OpHandle, opts: CopyOptions) -> OpResult {
    let mut refresh = vec![dest.clone()];
    if is_move {
        refresh.extend(parents(&srcs));
    }
    let cancel = st.lock().cancel.clone();
    // Queue: one transfer at a time (avoids disk thrashing, like TeraCopy).
    let _queue = if opts.queue {
        st.lock().waiting = true;
        let g = loop {
            if cancel.load(Ordering::Relaxed) {
                break None; // cancelled while waiting: nothing to wait for
            }
            if let Some(g) = queue_lock().try_lock_for(std::time::Duration::from_millis(200)) {
                break Some(g);
            }
        };
        st.lock().waiting = false;
        g
    } else {
        None
    };

    // Pre-scan for progress (bytes and item count). It can take long with
    // many files (the card then offers "Copy as ZIP").
    st.lock().scan_since = Some(Instant::now());
    let (bytes, items) = measure_copy(&srcs, &cancel, |b, n| {
        let mut s = st.lock();
        s.scan_bytes = b;
        s.scan_items = n;
    });
    {
        let mut s = st.lock();
        s.total_bytes = bytes;
        s.total_items = items;
        s.scanning = false;
    }

    let mut ctx = Ctx::new(st, resume);
    ctx.opts = opts;
    // Parallel copy (option): not for moves, whose sources are deleted one
    // item at a time once fully copied.
    ctx.can_parallel = !is_move;
    ctx.is_move = is_move;
    let siblings = names_of(&srcs);
    if !is_move && ctx.opts.parallel > 1 {
        ctx.parallel = ctx.opts.parallel;
        st.lock().parallel = ctx.parallel;
    }
    let mut moved_pairs = Vec::new();
    let mut errors = Vec::new();
    // Top-level items that did not exist before this copy.
    let mut made: Vec<PathBuf> = Vec::new();

    for src in &srcs {
        if ctx.cancelled() {
            break;
        }
        let Some(os_name) = src.file_name() else { continue };
        let name = os_name.to_string_lossy();
        let mut dst = dest.join(os_name);
        if let Err(e) = std::fs::symlink_metadata(src) {
            // Resumed move: already moved before the interruption.
            if !(resume && is_move && std::fs::symlink_metadata(&dst).is_ok()) {
                if let Err(e) = ctx.fail(src, &dst, &e) {
                    errors.push(e.to_string());
                }
            }
            continue;
        }
        let src_is_dir = is_real_dir(src);
        if src_is_dir && is_inside(&dest, src) {
            errors.push(format!(
                "{}: the destination folder is a subfolder of the source folder.",
                util::file_name_of(src)
            ));
            continue;
        }
        let same_folder = src.parent().is_some_and(|p| util::paths_equal(p, &dest));
        let mut existed = std::fs::symlink_metadata(&dst).is_ok();
        if same_folder || (existed && same_item(src, &dst)) {
            if is_move || resume {
                continue;
            }
            dst = util::unique_path(&dest, &name, src_is_dir, true);
            existed = false;
        } else if existed && !src_is_dir && !(resume && already_copied(src, &dst)) {
            match ctx.resolve(src, &dst) {
                ConflictChoice::Replace => {}
                ConflictChoice::Skip => {
                    st.lock().skipped += 1;
                    continue;
                }
                ConflictChoice::KeepBoth => {
                    dst = free_name(&dest, &name, false, &ctx, &siblings);
                    existed = false;
                }
                ConflictChoice::Cancel => {
                    cancel.store(true, Ordering::Relaxed);
                    break;
                }
            }
        }
        st.lock().current = util::file_name_of(src);

        if is_move {
            // Fast path: same volume rename (replaces an existing file at once).
            if !(existed && src_is_dir) {
                match move_rename(src, &dst) {
                    Ok(()) => {
                        let size = FileEntry::from_path(&dst).map_or(0, |e| e.size);
                        ctx.add_bytes(size);
                        st.lock().done_items += 1;
                        moved_pairs.push((src.clone(), dst.clone()));
                        ctx.created.push(dst);
                        continue;
                    }
                    // Open in a program: copying would leave it in both places.
                    Err(e) if crate::fs::fastdel::in_use(&e) && !crate::platform::locking_processes(src).is_empty() => {
                        errors.push(crate::fs::fastdel::error_message(src, &e));
                        continue;
                    }
                    Err(_) => {}
                }
            }
            // Other volume (or merge): copy, then delete exactly what was copied.
            ctx.done_files.clear();
            ctx.done_dirs.clear();
            let res = copy_item(src, &dst, &mut ctx, false);
            if let Err(e) = res {
                errors.push(format!("{}: {}", util::file_name_of(src), e));
            }
            if ctx.cancelled() {
                break; // nothing deleted: the source is still whole
            }
            let (files, dirs) = (std::mem::take(&mut ctx.done_files), std::mem::take(&mut ctx.done_dirs));
            errors.extend(delete_moved(&files, &dirs));
            if std::fs::symlink_metadata(src).is_err() && !existed {
                moved_pairs.push((src.clone(), dst.clone()));
            } else {
                // Merged or partly moved: undone file by file.
                moved_pairs.extend(files.into_iter().filter(|f| std::fs::symlink_metadata(&f.src).is_err()).map(|f| (f.src, f.dst)));
            }
            ctx.created.push(dst);
        } else {
            if !existed {
                made.push(dst.clone());
            }
            match copy_item(src, &dst, &mut ctx, false) {
                Ok(()) => ctx.created.push(dst),
                Err(e) => errors.push(format!("{}: {}", util::file_name_of(src), e)),
            }
        }
    }

    if ctx.is_parallel() && !ctx.jobs.is_empty() && !ctx.cancelled() {
        if let Err(e) = run_parallel(&mut ctx) {
            errors.push(e.to_string());
        }
    }
    ctx.finish_dirs();
    if ctx.cancelled() && !is_move {
        made.retain(|p| p.exists());
        st.lock().made = made;
    }
    if is_move && !moved_pairs.is_empty() {
        undo_push(UndoAction::Moved(moved_pairs));
    } else if !is_move && !ctx.undo.is_empty() {
        undo_push(UndoAction::Created(std::mem::take(&mut ctx.undo)));
    }
    let created = std::mem::take(&mut ctx.created);
    if errors.is_empty() {
        Ok((refresh, created))
    } else {
        Err((errors.join("\n"), refresh))
    }
}

/// Persisted (interrupted) transfers that can be resumed.
/// The app is closing: running transfers become resumable right away at the
/// next start (their heartbeat is cleared).
pub fn release_jobs_on_exit() {
    for o in ops().lock().iter() {
        let s = o.lock();
        if let (false, Some(id)) = (s.finished, s.job) {
            crate::db::send(crate::db::DbCmd::ReleaseJob(id));
        }
    }
}

pub fn resumable_jobs() -> Vec<crate::db::Job> {
    crate::db::get_jobs()
}

/// Resume: is `dst` this very file, already copied?
fn already_copied(src: &Path, dst: &Path) -> bool {
    if is_link(src) {
        return matches!((std::fs::read_link(src), std::fs::read_link(dst)), (Ok(a), Ok(b)) if a == b);
    }
    match (std::fs::metadata(src), std::fs::metadata(dst)) {
        (Ok(a), Ok(b)) => a.is_file() && b.is_file() && a.len() == b.len() && same_time(&a, &b),
        _ => false,
    }
}

/// After a move by copy: deletes the sources that were copied, and only
/// them (not the skipped or failed ones, nor what was added or modified
/// meanwhile), then the folders left empty. Returns the errors.
fn delete_moved(files: &[DoneFile], dirs: &[PathBuf]) -> Vec<String> {
    let mut errors = Vec::new();
    for f in files {
        let unchanged = item_metadata(&f.src).is_ok_and(|m| m.len() == f.len && m.modified().ok() == f.modified);
        if !unchanged {
            continue;
        }
        if let Err(e) = remove_path(&f.src) {
            if errors.len() < 30 {
                errors.push(crate::fs::fastdel::error_message(&f.src, &e));
            }
        }
    }
    // Children were visited after their parents.
    for d in dirs.iter().rev() {
        if let Err(e) = std::fs::remove_dir(d) {
            if e.kind() == std::io::ErrorKind::PermissionDenied && std::fs::read_dir(d).is_ok_and(|mut r| r.next().is_none()) {
                // Read-only empty folder (Windows).
                let _ = remove_path(d);
            }
        }
    }
    errors
}

/// Copies `src` to `dst`. `fresh`: the parent folder was created by this
/// transfer (so `dst` is new and already covered by its undo).
fn copy_item(src: &Path, dst: &Path, ctx: &mut Ctx, fresh: bool) -> std::io::Result<()> {
    ctx.wait_if_paused();
    ctx.poll_parallel();
    if ctx.cancelled() {
        return Ok(());
    }
    let md = match std::fs::symlink_metadata(src) {
        Ok(m) => m,
        Err(e) => return ctx.fail(src, dst, &e),
    };
    let is_new = fresh || std::fs::symlink_metadata(dst).is_err();
    if is_new && !fresh {
        ctx.undo.push(dst.to_path_buf());
    }
    if md.is_dir() {
        let created = std::fs::symlink_metadata(dst).is_err();
        if let Err(e) = std::fs::create_dir_all(dst) {
            return ctx.fail(src, dst, &e);
        }
        ctx.st.lock().done_items += 1;
        let mut children: Vec<PathBuf> = Vec::new();
        match std::fs::read_dir(src) {
            Ok(rd) => {
                for d in rd {
                    match d {
                        Ok(d) => children.push(d.path()),
                        // Listing interrupted (network...): say so, never
                        // treat the folder as complete.
                        Err(e) => {
                            ctx.fail(src, dst, &e)?;
                            break;
                        }
                    }
                }
            }
            Err(e) => return ctx.fail(src, dst, &e),
        }
        children.sort();
        if ctx.is_move {
            ctx.done_dirs.push(src.to_path_buf());
        }
        let mut siblings: Option<HashSet<String>> = None;
        for child in &children {
            if ctx.cancelled() {
                break;
            }
            let Some(os_name) = child.file_name() else { continue };
            let name = os_name.to_string_lossy();
            let mut target = dst.join(os_name);
            let planned = ctx.is_parallel() && ctx.planned.contains(&plan_key(&target));
            let mut child_new = is_new;
            if planned {
                // Two names that differ only by letter case: keep both.
                let sib = siblings.get_or_insert_with(|| names_of(&children));
                target = free_name(dst, &name, false, ctx, sib);
            } else if item_metadata(&target).is_ok() && !is_real_dir(child) && !(ctx.resume && already_copied(child, &target)) {
                child_new = false;
                if same_item(child, &target) {
                    continue;
                }
                match ctx.resolve(child, &target) {
                    ConflictChoice::Replace => {}
                    ConflictChoice::Skip => {
                        ctx.st.lock().skipped += 1;
                        continue;
                    }
                    ConflictChoice::KeepBoth => {
                        let sib = siblings.get_or_insert_with(|| names_of(&children));
                        target = free_name(dst, &name, false, ctx, sib);
                    }
                    ConflictChoice::Cancel => {
                        ctx.cancel.store(true, Ordering::Relaxed);
                        break;
                    }
                }
            }
            copy_item(child, &target, ctx, child_new)?;
        }
        if created {
            #[cfg(unix)]
            keep_private(&md, dst);
            ctx.new_dirs.push((src.to_path_buf(), dst.to_path_buf()));
            if !ctx.is_parallel() {
                ctx.finish_dirs();
            }
        }
        Ok(())
    } else if ctx.is_parallel() {
        // Copied later by the worker threads.
        ctx.planned.insert(plan_key(dst));
        ctx.jobs.push((src.to_path_buf(), dst.to_path_buf(), md.len()));
        Ok(())
    } else {
        ctx.st.lock().current = util::file_name_of(src);
        // As it was before reading it: modified meanwhile = not deleted.
        let before = item_metadata(src).ok();
        match copy_file(src, dst, md.len(), ctx) {
            Ok(status) => {
                let mut s = ctx.st.lock();
                s.done_items += 1;
                match status {
                    FileStatus::Skipped => s.skipped += 1,
                    FileStatus::Verified => s.verified += 1,
                    _ => {}
                }
                s.record(util::file_name_of(src), md.len(), status);
                drop(s);
                if let (true, false, Some(m)) = (ctx.is_move, status == FileStatus::Skipped, before) {
                    ctx.done_files.push(DoneFile {
                        src: src.to_path_buf(),
                        dst: dst.to_path_buf(),
                        len: m.len(),
                        modified: m.modified().ok(),
                    });
                }
                Ok(())
            }
            Err(e) => {
                ctx.st.lock().done_items += 1;
                ctx.fail(src, dst, &e)
            }
        }
    }
}

/// Copies the planned files with `ctx.parallel` threads (largest first, so
/// the threads finish together). Same per-file behavior as sequential copy:
/// resume, pause, skip, verification, errors (skipped or fatal).
fn run_parallel(ctx: &mut Ctx) -> std::io::Result<()> {
    use std::sync::atomic::AtomicUsize;
    let mut jobs = std::mem::take(&mut ctx.jobs);
    jobs.sort_by_key(|j| std::cmp::Reverse(j.2));
    let threads = ctx.parallel.min(jobs.len()).max(1);
    let next = AtomicUsize::new(0);
    let fatal: Mutex<Option<std::io::Error>> = Mutex::new(None);
    let ctx_ref: &Ctx = ctx;
    std::thread::scope(|s| {
        for _ in 0..threads {
            s.spawn(|| loop {
                if ctx_ref.cancelled() || fatal.lock().is_some() {
                    break;
                }
                let i = next.fetch_add(1, Ordering::Relaxed);
                let Some((src, dst, len)) = jobs.get(i) else { break };
                {
                    let mut st = ctx_ref.st.lock();
                    st.current = util::file_name_of(src);
                    st.active += 1;
                }
                let res = copy_file(src, dst, *len, ctx_ref);
                ctx_ref.st.lock().active -= 1;
                match res {
                    Ok(status) => {
                        let mut st = ctx_ref.st.lock();
                        st.done_items += 1;
                        match status {
                            FileStatus::Skipped => st.skipped += 1,
                            FileStatus::Verified => st.verified += 1,
                            _ => {}
                        }
                        st.record(util::file_name_of(src), *len, status);
                    }
                    Err(e) => {
                        ctx_ref.st.lock().done_items += 1;
                        if let Err(stop) = ctx_ref.record_failure(src, dst, &e) {
                            fatal.lock().get_or_insert(stop);
                        }
                    }
                }
            });
        }
    });
    match fatal.into_inner() {
        Some(e) => Err(e),
        None => Ok(()),
    }
}

fn crc32_of(path: &Path, ctx: &Ctx) -> std::io::Result<u32> {
    let mut f = std::fs::File::open(path)?;
    let mut h = crc32fast::Hasher::new();
    let mut buf = vec![0u8; 1024 * 1024];
    loop {
        if ctx.cancelled() {
            break;
        }
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    Ok(h.finalize())
}

fn same_time(a: &std::fs::Metadata, b: &std::fs::Metadata) -> bool {
    match (a.modified(), b.modified()) {
        (Ok(x), Ok(y)) => {
            let d = if x > y { x.duration_since(y) } else { y.duration_since(x) };
            d.map(|d| d.as_secs() <= 2).unwrap_or(false)
        }
        _ => false,
    }
}

/// Copies one file. Returns how it ended (copied, verified or skipped). The
/// file only gets its final name once complete: on an error, a cancel or a
/// skip, what was at `dst` is left as it was and nothing else remains.
fn copy_file(src: &Path, dst: &Path, len: u64, ctx: &Ctx) -> std::io::Result<FileStatus> {
    if ctx.resume && already_copied(src, dst) {
        ctx.add_bytes(len);
        ctx.st.lock().resumed_bytes += len;
        return Ok(FileStatus::Copied);
    }
    if !ctx.is_parallel() {
        ctx.skip.store(false, Ordering::Relaxed);
    }
    if ctx.cancelled() {
        return Ok(FileStatus::Skipped);
    }
    #[cfg(unix)]
    if is_link(src) {
        match copy_link(src, dst) {
            // The destination cannot hold links (USB stick): what the link
            // leads to is copied instead, if it is a file.
            Err(_) if src.is_file() => {}
            r => return r.map(|()| FileStatus::Copied),
        }
    }
    // Reading a pipe or a device could wait forever.
    #[cfg(unix)]
    if std::fs::metadata(src).is_ok_and(|m| !m.is_file() && !m.is_dir()) {
        return Err(std::io::Error::other(t("not a regular file")));
    }
    // Small new file: written directly (one operation less, it matters with
    // thousands of them); a resumed copy compares it with the source.
    const SMALL: u64 = 1024 * 1024;
    let direct = len < SMALL && std::fs::symlink_metadata(dst).is_err();
    let out = if direct { dst.to_path_buf() } else { part_path(dst) };
    let res = write_copy(src, &out, len, ctx, len < SMALL);
    match res {
        Ok(FileStatus::Skipped) => {
            let _ = remove_path(&out);
            Ok(FileStatus::Skipped)
        }
        Ok(status) => {
            if !direct {
                if let Err(e) = finish_part(&out, dst) {
                    let _ = remove_path(&out);
                    return Err(e);
                }
            }
            Ok(status)
        }
        Err(e) => {
            let _ = remove_path(&out);
            Err(e)
        }
    }
}

/// Copies the link itself. Like for files, what bears the final name is
/// only replaced at the end.
#[cfg(unix)]
fn copy_link(src: &Path, dst: &Path) -> std::io::Result<()> {
    let to = std::fs::read_link(src)?;
    let part = part_path(dst);
    if is_link(&part) {
        std::fs::remove_file(&part)?; // left by an interrupted copy
    }
    std::os::unix::fs::symlink(to, &part)?;
    finish_part(&part, dst).inspect_err(|_| {
        let _ = std::fs::remove_file(&part);
    })
}

/// A copied folder is not more open to the other users than its source; the
/// user can always write in it.
#[cfg(unix)]
fn keep_private(src: &std::fs::Metadata, dst: &Path) {
    use std::os::unix::fs::PermissionsExt;
    if let Ok(md) = std::fs::metadata(dst) {
        let now = md.permissions().mode();
        let wanted = now & (src.permissions().mode() | 0o700 | !0o777);
        if wanted != now {
            let _ = std::fs::set_permissions(dst, std::fs::Permissions::from_mode(wanted));
        }
    }
}

/// Bytes and items to copy. A link is one item without content (Unix).
fn measure_copy(srcs: &[PathBuf], cancel: &AtomicBool, mut progress: impl FnMut(u64, u64) + Send) -> (u64, u64) {
    let (links, items): (Vec<PathBuf>, Vec<PathBuf>) = srcs.iter().cloned().partition(|p| is_link(p));
    let links = links.len() as u64;
    let (bytes, files, dirs) = crate::fs::walk::measure(&items, cancel, |b, f, d| progress(b, links + f + d));
    (bytes, links + files + dirs)
}

/// Big file on the same volume: instant when the file system can share the
/// blocks. Replaces an unusable partial copy at `out`.
fn clone_big(src: &Path, out: &Path) -> bool {
    if cfg!(windows) || !src.is_file() {
        return false;
    }
    let _ = std::fs::remove_file(out);
    crate::platform::clone_file(src, out)
}

/// Date of a file copied by the system: the one of the source, or now.
fn set_date(src: &std::fs::Metadata, out: &Path, ctx: &Ctx) {
    let date = if ctx.opts.keep_dates {
        src.modified()
    } else if cfg!(target_os = "macos") {
        Ok(std::time::SystemTime::now()) // the system kept the date
    } else {
        return;
    };
    // Opened for reading: enough on Unix, and possible for a read-only file.
    if let (Ok(m), Ok(f)) = (date, std::fs::File::open(out)) {
        let _ = f.set_modified(m);
    }
}

/// Writes the content of `src` into `out` (and checks it if asked).
fn write_copy(src: &Path, out: &Path, len: u64, ctx: &Ctx, small: bool) -> std::io::Result<FileStatus> {
    use std::io::Seek;
    let src_md = std::fs::metadata(src)?;
    // Resume: continue a partial file, unless the source changed since. The
    // last megabytes are copied again: after a power cut they may not have
    // reached the disk.
    let mut offset = 0u64;
    if ctx.resume && !small {
        if let Ok(pm) = std::fs::metadata(out) {
            let older = matches!((src_md.modified(), pm.modified()), (Ok(s), Ok(p)) if s <= p);
            if older && pm.len() <= len {
                offset = pm.len().saturating_sub(4 * 1024 * 1024);
            }
        }
    }
    let per_file = !ctx.is_parallel();
    {
        let mut s = ctx.st.lock();
        if per_file {
            s.cur_size = len;
            s.cur_done = offset;
        }
        s.done_bytes += offset;
        s.resumed_bytes += offset;
    }
    let mut copied = offset;
    if !small && offset == 0 && clone_big(src, out) {
        ctx.add_bytes(len);
        if per_file {
            ctx.st.lock().cur_done = len;
        }
        set_date(&src_md, out, ctx);
        let _ = std::fs::set_permissions(out, src_md.permissions());
    } else if small {
        std::fs::copy(src, out)?;
        ctx.add_bytes(len);
        // Windows keeps the date by itself.
        if cfg!(not(windows)) {
            set_date(&src_md, out, ctx);
        }
    } else {
        let mut input = std::fs::File::open(src)?;
        let mut output = if offset > 0 {
            input.seek(std::io::SeekFrom::Start(offset))?;
            let mut f = std::fs::OpenOptions::new().write(true).open(out)?;
            f.set_len(offset)?;
            f.seek(std::io::SeekFrom::Start(offset))?;
            f
        } else {
            std::fs::File::create(out)?
        };
        let mut buf = vec![0u8; (ctx.opts.buffer_kb.clamp(64, 65536) as usize) * 1024];
        loop {
            ctx.wait_if_paused();
            if ctx.cancelled() {
                return Ok(FileStatus::Skipped);
            }
            if ctx.skip.swap(false, Ordering::Relaxed) {
                let rest = len.saturating_sub(copied);
                ctx.add_bytes(rest);
                ctx.st.lock().resumed_bytes += rest; // not transferred: excluded from the speed
                return Ok(FileStatus::Skipped);
            }
            let n = input.read(&mut buf)?;
            if n == 0 {
                break;
            }
            output.write_all(&buf[..n])?;
            copied += n as u64;
            let mut s = ctx.st.lock();
            s.done_bytes += n as u64;
            if per_file {
                s.cur_done += n as u64;
            }
        }
        output.flush()?;
        crate::platform::copy_extended(src, out);
        if ctx.opts.keep_dates {
            if let Ok(m) = src_md.modified() {
                let _ = output.set_modified(m);
            }
        }
        // Last: a read-only file can no longer be changed.
        let _ = output.set_permissions(src_md.permissions());
    }
    if ctx.opts.verify {
        ctx.st.lock().verifying = true;
        let a = crc32_of(src, ctx);
        let b = crc32_of(out, ctx);
        ctx.st.lock().verifying = false;
        if ctx.cancelled() {
            return Ok(FileStatus::Skipped);
        }
        return match (a?, b?) {
            (a, b) if a == b => Ok(FileStatus::Verified),
            _ => Err(std::io::Error::other(crate::i18n::t("verification failed (CRC32 mismatch)"))),
        };
    }
    Ok(FileStatus::Copied)
}

/// Forgets an interrupted transfer: its partial files are removed.
pub fn discard_job(job: &crate::db::Job) {
    crate::db::send(crate::db::DbCmd::DeleteJob(job.id));
    let dest = job.dest.clone();
    let items: Vec<PathBuf> = job.srcs.iter().filter_map(|s| s.file_name().map(|n| dest.join(n))).collect();
    std::thread::spawn(move || {
        let cancel = AtomicBool::new(false);
        for item in items {
            let _ = std::fs::remove_file(part_path(&item));
            if std::fs::symlink_metadata(&item).is_ok_and(|m| m.is_dir()) {
                crate::fs::walk::walk(item, (), 2, &cancel, |_, _, entries| {
                    let mut sub = Vec::new();
                    for e in entries {
                        if crate::fs::walk::descend(&e) {
                            sub.push((e.path, ()));
                        } else if e.name.ends_with(PART_SUFFIX) {
                            let _ = std::fs::remove_file(&e.path);
                        }
                    }
                    sub
                });
            }
        }
    });
}

/// Copies failed files again (TeraCopy "Retry").
fn retry(pairs: Vec<(PathBuf, PathBuf)>, st: &OpHandle) -> OpResult {
    let refresh: Vec<PathBuf> = parents(&pairs.iter().map(|(_, d)| d.clone()).collect::<Vec<_>>());
    let cancel = st.lock().cancel.clone();
    let (bytes, items) = measure_copy(&pairs.iter().map(|(s, _)| s.clone()).collect::<Vec<_>>(), &cancel, |_, _| {});
    {
        let mut s = st.lock();
        s.total_bytes = bytes;
        s.total_items = items;
        s.scanning = false;
    }
    let mut ctx = Ctx::new(st, false);
    let mut created = Vec::new();
    for (src, dst) in pairs {
        if ctx.cancelled() {
            break;
        }
        if let Some(parent) = dst.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        if copy_item(&src, &dst, &mut ctx, true).is_ok() {
            created.push(dst);
        }
    }
    Ok((refresh, created))
}

fn remove_path(p: &Path) -> std::io::Result<()> {
    let md = std::fs::symlink_metadata(p)?;
    let r = if md.is_dir() {
        std::fs::remove_dir_all(p)
    } else {
        std::fs::remove_file(p)
    };
    match r {
        Err(e) if e.kind() == std::io::ErrorKind::PermissionDenied => {
            // Read-only files on Windows: clear the flag and retry.
            let _ = crate::fs::fastdel::make_writable(p, &md);
            if md.is_dir() {
                std::fs::remove_dir_all(p)
            } else {
                std::fs::remove_file(p)
            }
        }
        other => other,
    }
}

fn delete_permanently(paths: &[PathBuf], st: &OpHandle) -> Result<(), String> {
    let cancel = st.lock().cancel.clone();
    st.lock().scanning = false;
    let mut errors = Vec::new();
    for p in paths {
        if cancel.load(Ordering::Relaxed) {
            break;
        }
        st.lock().current = util::file_name_of(p);
        if let Err(e) = remove_path(p) {
            errors.push(crate::fs::fastdel::error_message(p, &e));
        }
        st.lock().done_items += 1;
    }
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors.join("\n"))
    }
}

/// Recycle Bin, through the built-in engine when enabled (direct move into
/// the Recycle Bin, see `platform::fast_recycle`), the shell otherwise and
/// for the items the engine leaves to it.
fn recycle(paths: &[PathBuf]) -> Result<(), String> {
    if paths.is_empty() {
        return Ok(());
    }
    let (rest, mut errors) = if options().fast_delete {
        crate::platform::fast_recycle(paths)
    } else {
        (paths.to_vec(), Vec::new())
    };
    if !rest.is_empty() {
        if let Err(e) = crate::trashbin::delete_all(&rest) {
            errors.push(e);
        }
    }
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors.join("\n"))
    }
}

/// Card text while deleting: "12 345 items deleted".
fn deleted_label(n: u64) -> String {
    format!("{} {}", util::format_count(n), t("items deleted"))
}

/// Built-in permanent delete: parallel, no counting pass first.
fn delete_fast(paths: &[PathBuf], st: &OpHandle) -> Result<(), String> {
    let cancel = {
        let mut s = st.lock();
        s.scanning = false;
        // Unknown total: the bar is indeterminate, the card shows the count.
        s.total_items = 0;
        s.cancel.clone()
    };
    let prog = crate::fs::fastdel::Progress::new(|n| {
        let mut s = st.lock();
        s.done_items = n;
        s.current = deleted_label(n);
    });
    let errors = crate::fs::fastdel::remove_all(paths, &cancel, &|n| prog.add(n));
    st.lock().done_items = prog.done();
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors.join("\n"))
    }
}

/// Built-in "Empty Recycle Bin" / "Delete" in the Recycle Bin: the items'
/// files are deleted directly (in parallel), then their records.
fn purge_fast(items: Vec<trash::TrashItem>, st: &OpHandle) -> Result<(), String> {
    let mut direct = Vec::new();
    let mut rest = Vec::new();
    for it in items {
        match crate::platform::trash_item_files(&it) {
            Some(files) => direct.push(files),
            None => rest.push(it),
        }
    }
    let data: Vec<PathBuf> = direct.iter().map(|(d, _)| d.clone()).collect();
    let mut errors = if data.is_empty() { Vec::new() } else { delete_fast(&data, st).err().into_iter().collect() };
    let mut dirs = Vec::new();
    for (d, record) in &direct {
        // Records go only with their data (a failed item stays restorable).
        if std::fs::symlink_metadata(d).is_err() {
            let _ = std::fs::remove_file(record);
        }
        if let Some(parent) = record.parent() {
            if !dirs.iter().any(|x: &PathBuf| x == parent) {
                dirs.push(parent.to_path_buf());
            }
        }
    }
    crate::platform::notify_dirs_changed(&dirs);
    if !rest.is_empty() && !st.lock().cancel.load(Ordering::Relaxed) {
        if let Err(e) = crate::trashbin::purge_all(rest) {
            errors.push(e);
        }
    }
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors.join("\n"))
    }
}

// ---------------------------------------------------------------------------
// Quick synchronous operations

pub fn rename(from: &Path, new_name: &str) -> Result<PathBuf, String> {
    if !util::is_valid_file_name(new_name) {
        return Err(format!(
            "{} \\ / : * ? \" < > |",
            t("A file name can't contain any of the following characters:")
        ));
    }
    let to = from
        .parent()
        .map(|p| p.join(new_name.trim_end()))
        .ok_or_else(|| "invalid path".to_string())?;
    if to == from {
        return Ok(to);
    }
    let case_only = util::paths_equal(&to, from);
    if to.exists() && !case_only {
        return Err(format!(
            "{} \"{}\"",
            t("The destination already has a file named"),
            new_name
        ));
    }
    std::fs::rename(from, &to).map_err(|e| e.to_string())?;
    undo_push(UndoAction::Renamed(from.to_path_buf(), to.clone()));
    Ok(to)
}

pub fn new_folder(dir: &Path) -> Result<PathBuf, String> {
    let p = util::unique_path(dir, t("New folder"), true, false);
    std::fs::create_dir(&p).map_err(|e| e.to_string())?;
    undo_push(UndoAction::Created(vec![p.clone()]));
    Ok(p)
}

pub fn new_text_file(dir: &Path) -> Result<PathBuf, String> {
    let p = util::unique_path(dir, &format!("{}.txt", t("New Text Document")), false, false);
    std::fs::File::create(&p).map_err(|e| e.to_string())?;
    undo_push(UndoAction::Created(vec![p.clone()]));
    Ok(p)
}

// ---------------------------------------------------------------------------
// Undo (Ctrl+Z)

pub enum UndoAction {
    Renamed(PathBuf, PathBuf),
    Moved(Vec<(PathBuf, PathBuf)>),
    Created(Vec<PathBuf>),
    Recycled(Vec<PathBuf>),
}

fn undo_stack() -> &'static Mutex<Vec<UndoAction>> {
    static U: OnceLock<Mutex<Vec<UndoAction>>> = OnceLock::new();
    U.get_or_init(|| Mutex::new(Vec::new()))
}

fn undo_push(a: UndoAction) {
    let mut s = undo_stack().lock();
    s.push(a);
    if s.len() > 50 {
        s.remove(0);
    }
}

pub fn can_undo() -> bool {
    !undo_stack().lock().is_empty()
}

/// Ctrl+Z, in the background (one at a time, in order).
pub fn undo_async() {
    static ONE: Mutex<()> = Mutex::new(());
    std::thread::spawn(|| {
        let _one = ONE.lock();
        crate::platform::init_com_for_thread();
        let (error, refresh) = match crate::crash::guard(|| Some(undo())) {
            Some(Ok(dirs)) => (None, dirs),
            Some(Err(e)) => (Some(e), Vec::new()),
            None => (Some("internal error".into()), Vec::new()),
        };
        emit(AppEvent::OpFinished { error, refresh, select: Vec::new() });
    });
}

/// Undoes the last operation. Returns the folders to refresh.
pub fn undo() -> Result<Vec<PathBuf>, String> {
    let Some(action) = undo_stack().lock().pop() else {
        return Ok(Vec::new());
    };
    undo_action(action)
}

fn undo_blocked(p: &Path) -> String {
    format!("{} \"{}\"", t("Cannot undo, the folder now has another item named"), util::file_name_of(p))
}

fn undo_action(action: UndoAction) -> Result<Vec<PathBuf>, String> {
    match action {
        UndoAction::Renamed(from, to) => {
            if std::fs::symlink_metadata(&from).is_ok() && !same_item(&from, &to) {
                return Err(undo_blocked(&from));
            }
            std::fs::rename(&to, &from).map_err(|e| e.to_string())?;
            Ok(parents(&[from]))
        }
        UndoAction::Moved(pairs) => {
            let mut refresh = Vec::new();
            let mut blocked = Vec::new();
            for (from, to) in pairs.iter().rev() {
                // Never over something created there since.
                if std::fs::symlink_metadata(from).is_ok() {
                    blocked.push(undo_blocked(from));
                    continue;
                }
                if let Some(parent) = from.parent() {
                    let _ = std::fs::create_dir_all(parent);
                }
                if std::fs::rename(to, from).is_err() {
                    // Cross volume: move back through the regular machinery.
                    if let Some(parent) = from.parent() {
                        start(Op::Move {
                            srcs: vec![to.clone()],
                            dest: parent.to_path_buf(),
                        });
                    }
                }
                refresh.extend(parents(&[from.clone(), to.clone()]));
            }
            if !blocked.is_empty() {
                blocked.truncate(20);
                return Err(blocked.join("\n"));
            }
            refresh.sort();
            refresh.dedup();
            Ok(refresh)
        }
        UndoAction::Created(paths) => {
            let refresh = parents(&paths);
            // Those skipped or deleted meanwhile are already gone.
            let paths: Vec<PathBuf> = paths.into_iter().filter(|p| std::fs::symlink_metadata(p).is_ok()).collect();
            recycle(&paths)?;
            Ok(refresh)
        }
        UndoAction::Recycled(paths) => {
            let refresh = parents(&paths);
            let wanted = crate::trashbin::find(&paths)?;
            if !wanted.is_empty() {
                crate::trashbin::restore_all(wanted)?;
            }
            Ok(refresh)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn data(len: usize) -> Vec<u8> {
        (0..len).map(|i| (i * 31 % 251) as u8).collect()
    }

    fn tmpdir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("fen-ops-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn resume_continues_partial_file() {
        let d = tmpdir("resume");
        let (src, dst) = (d.join("a.bin"), d.join("b.bin"));
        let content = data(3 * 1024 * 1024 + 123);
        std::fs::write(&src, &content).unwrap();
        // An interrupted copy left the first megabyte.
        std::fs::write(part_path(&dst), &content[..1024 * 1024]).unwrap();
        let st = new_state(OpKind::Copy, String::new(), 1, None);
        let mut ctx = Ctx::new(&st, true);
        ctx.opts.verify = true;
        let status = copy_file(&src, &dst, content.len() as u64, &ctx).unwrap();
        assert_eq!(status, FileStatus::Verified);
        assert_eq!(std::fs::read(&dst).unwrap(), content);
        assert_eq!(st.lock().done_bytes, content.len() as u64);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn verify_detects_mismatch() {
        let d = tmpdir("verify");
        let (src, dst) = (d.join("a.bin"), d.join("b.bin"));
        let content = data(2 * 1024 * 1024);
        std::fs::write(&src, &content).unwrap();
        // Destination already complete in size but with different bytes and the
        // same mtime as the source: resume treats it as done, so copy without resume.
        let st = new_state(OpKind::Copy, String::new(), 1, None);
        let mut ctx = Ctx::new(&st, false);
        ctx.opts.verify = true;
        assert_eq!(copy_file(&src, &dst, content.len() as u64, &ctx).unwrap(), FileStatus::Verified);
        let mut bad = content.clone();
        bad[10] ^= 0xFF;
        std::fs::write(&dst, &bad).unwrap();
        let a = crc32_of(&src, &ctx).unwrap();
        let b = crc32_of(&dst, &ctx).unwrap();
        assert_ne!(a, b);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn transfer_continues_after_failed_file() {
        let d = tmpdir("skip");
        let src_dir = d.join("src");
        std::fs::create_dir_all(&src_dir).unwrap();
        std::fs::write(src_dir.join("ok1.txt"), b"one").unwrap();
        std::fs::write(src_dir.join("ok2.txt"), b"two").unwrap();
        let dest = d.join("dest");
        std::fs::create_dir_all(&dest).unwrap();
        // A source that disappears between scan and copy fails; the others are copied.
        let missing = src_dir.join("gone.txt");
        let st = new_state(OpKind::Copy, String::new(), 3, None);
        let srcs = vec![src_dir.join("ok1.txt"), missing.clone(), src_dir.join("ok2.txt")];
        let _ = transfer(srcs, dest.clone(), false, false, &st);
        assert!(dest.join("ok1.txt").exists());
        assert!(dest.join("ok2.txt").exists());
        let s = st.lock();
        assert_eq!(s.failed.len(), 1, "{:?}", s.failed);
        assert_eq!(s.failed[0].0, missing);
        drop(s);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn parallel_copy_copies_everything() {
        let d = tmpdir("parallel");
        let src = d.join("tree");
        for sub in ["", "a", "a/b", "c"] {
            std::fs::create_dir_all(src.join(sub)).unwrap();
        }
        let mut expected = Vec::new();
        for (i, sub) in ["", "a", "a/b", "c"].iter().cycle().take(60).enumerate() {
            let rel = PathBuf::from(sub).join(format!("f{i}.bin"));
            let content = data(i * 7919 % 300_000 + 1);
            std::fs::write(src.join(&rel), &content).unwrap();
            expected.push((rel, content));
        }
        std::fs::create_dir_all(src.join("empty")).unwrap();
        let dest = d.join("dest");
        std::fs::create_dir_all(&dest).unwrap();
        let st = new_state(OpKind::Copy, String::new(), 1, None);
        let opts = CopyOptions { parallel: 6, verify: true, ..CopyOptions::default() };
        let _ = transfer_with(vec![src.clone()], dest.clone(), false, false, &st, opts);
        for (rel, content) in &expected {
            assert_eq!(&std::fs::read(dest.join("tree").join(rel)).unwrap(), content, "{rel:?}");
        }
        assert!(dest.join("tree/empty").is_dir());
        let s = st.lock();
        assert!(s.failed.is_empty(), "{:?}", s.failed);
        assert_eq!(s.verified, 60);
        assert_eq!(s.parallel, 6);
        assert_eq!(s.active, 0);
        assert_eq!(s.done_bytes, expected.iter().map(|(_, c)| c.len() as u64).sum::<u64>());
        drop(s);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn switch_to_parallel_while_copying() {
        let d = tmpdir("switchpar");
        let src = d.join("many");
        std::fs::create_dir_all(src.join("sub")).unwrap();
        for i in 0..40 {
            let dir = if i % 2 == 0 { src.clone() } else { src.join("sub") };
            std::fs::write(dir.join(format!("f{i:02}.bin")), data(1000 + i)).unwrap();
        }
        let dest = d.join("dest");
        std::fs::create_dir_all(&dest).unwrap();
        let st = new_state(OpKind::Copy, String::new(), 1, None);
        // Asked from the card before the walk reaches the files.
        switch_to_parallel(&st, 3);
        let _ = transfer_with(vec![src.clone()], dest.clone(), false, false, &st, CopyOptions::default());
        for i in 0..40 {
            let sub = if i % 2 == 0 { "many" } else { "many/sub" };
            assert_eq!(std::fs::read(dest.join(sub).join(format!("f{i:02}.bin"))).unwrap(), data(1000 + i));
        }
        let s = st.lock();
        assert_eq!(s.parallel, 3);
        assert!(s.failed.is_empty());
        drop(s);
        // Moves stay sequential.
        let st = new_state(OpKind::Move, String::new(), 1, None);
        switch_to_parallel(&st, 3);
        let moved = d.join("moved");
        std::fs::create_dir_all(&moved).unwrap();
        let _ = transfer_with(vec![dest.join("many")], moved.clone(), true, false, &st, CopyOptions::default());
        assert_eq!(st.lock().parallel, 0);
        assert!(moved.join("many/sub/f39.bin").exists());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn copy_as_zip_after_cancel() {
        let d = tmpdir("tozip");
        let src = d.join("photos");
        std::fs::create_dir_all(&src).unwrap();
        for i in 0..30 {
            std::fs::write(src.join(format!("p{i}.txt")), format!("data {i}").repeat(500)).unwrap();
        }
        let dest = d.join("usb");
        std::fs::create_dir_all(dest.join("photos")).unwrap();
        std::fs::write(dest.join("photos/p0.txt"), b"partial").unwrap();
        // State of a copy cancelled by "Copy as ZIP" after it created dest/photos.
        let st = new_state(OpKind::Copy, String::new(), 1, None);
        {
            let mut s = st.lock();
            s.srcs = vec![src.clone()];
            s.dest = Some(dest.clone());
            s.switch_zip = true;
            s.made = vec![dest.join("photos")];
        }
        after_cancel(&st);
        assert!(!dest.join("photos").exists(), "partial copy removed");
        let zip = dest.join("photos.zip");
        for _ in 0..200 {
            if zip.exists() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        let mut a = zip::ZipArchive::new(std::fs::File::open(&zip).unwrap()).unwrap();
        assert_eq!(a.len(), 31, "30 files + folder");
        let mut s = String::new();
        std::io::Read::read_to_string(&mut a.by_name("photos/p7.txt").unwrap(), &mut s).unwrap();
        assert_eq!(s, "data 7".repeat(500));
        let leftovers = std::fs::read_dir(&dest).unwrap().count();
        assert_eq!(leftovers, 1, "only the zip at the destination (parts were local)");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn copy_as_zip_during_scan() {
        let d = tmpdir("scanzip");
        let src = d.join("docs");
        std::fs::create_dir_all(src.join("sub")).unwrap();
        for i in 0..20 {
            std::fs::write(src.join(format!("sub/f{i}.txt")), format!("doc {i}")).unwrap();
        }
        let dest = d.join("out");
        std::fs::create_dir_all(&dest).unwrap();
        let st = new_state(OpKind::Copy, String::new(), 1, None);
        {
            let mut s = st.lock();
            s.srcs = vec![src.clone()];
            s.dest = Some(dest.clone());
        }
        // "Copy as ZIP" clicked while the copy is still scanning.
        switch_to_zip(&st);
        let opts = CopyOptions { queue: false, ..options() };
        transfer_with(vec![src.clone()], dest.clone(), false, false, &st, opts).unwrap();
        assert!(st.lock().scan_since.is_some());
        assert!(!dest.join("docs").exists(), "nothing copied");
        assert!(st.lock().made.is_empty());
        after_cancel(&st);
        let zip = dest.join("docs.zip");
        for _ in 0..200 {
            if zip.exists() && zip::ZipArchive::new(std::fs::File::open(&zip).unwrap()).is_ok() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        let a = zip::ZipArchive::new(std::fs::File::open(&zip).unwrap()).unwrap();
        assert_eq!(a.len(), 22, "20 files + 2 folders");
        let _ = std::fs::remove_dir_all(&d);
    }

    // --- Data safety -------------------------------------------------------

    fn write(p: &Path, b: &[u8]) {
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, b).unwrap();
    }

    fn state(kind: OpKind) -> OpHandle {
        new_state(kind, String::new(), 1, None)
    }

    /// A transfer whose conflicts are all answered with `choice`, going
    /// through the copy path even on the same volume.
    fn go(srcs: &[PathBuf], dest: &Path, is_move: bool, resume: bool, choice: Option<ConflictChoice>, parallel: usize) -> OpHandle {
        let st = state(if is_move { OpKind::Move } else { OpKind::Copy });
        TEST_CHOICE.with(|c| c.set(choice));
        TEST_NO_RENAME.with(|c| c.set(true));
        let _ = transfer_with(srcs.to_vec(), dest.to_path_buf(), is_move, resume, &st, CopyOptions { parallel, ..CopyOptions::default() });
        TEST_CHOICE.with(|c| c.set(None));
        TEST_NO_RENAME.with(|c| c.set(false));
        st
    }

    #[test]
    fn resumed_move_keeps_files_already_moved() {
        let d = tmpdir("safe-resume-move");
        let (src, dest) = (d.join("s"), d.join("t"));
        // a.txt was moved before the interruption, b.txt was not.
        write(&dest.join("a.txt"), b"moved");
        write(&src.join("b.txt"), b"later");
        go(&[src.join("a.txt"), src.join("b.txt")], &dest, true, true, None, 1);
        assert_eq!(std::fs::read(dest.join("a.txt")).unwrap(), b"moved");
        assert_eq!(std::fs::read(dest.join("b.txt")).unwrap(), b"later");
        assert!(!src.join("b.txt").exists());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn move_never_deletes_skipped_files() {
        let d = tmpdir("safe-skip-move");
        let (src, dest) = (d.join("s/dir"), d.join("t"));
        write(&src.join("same.txt"), b"mine");
        write(&src.join("sub/new.txt"), b"new");
        write(&dest.join("dir/same.txt"), b"theirs");
        go(std::slice::from_ref(&src), &dest, true, false, Some(ConflictChoice::Skip), 1);
        assert_eq!(std::fs::read(src.join("same.txt")).unwrap(), b"mine", "skipped file kept");
        assert_eq!(std::fs::read(dest.join("dir/same.txt")).unwrap(), b"theirs");
        assert_eq!(std::fs::read(dest.join("dir/sub/new.txt")).unwrap(), b"new");
        assert!(!src.join("sub").exists(), "the rest was moved");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn resume_never_touches_another_file() {
        let d = tmpdir("safe-resume-copy");
        let (src, dest) = (d.join("s"), d.join("t"));
        write(&src.join("r.bin"), &data(3_000_000));
        // A shorter, different file the user had chosen to keep.
        write(&dest.join("r.bin"), b"another document");
        go(&[src.join("r.bin")], &dest, false, true, Some(ConflictChoice::Skip), 1);
        assert_eq!(std::fs::read(dest.join("r.bin")).unwrap(), b"another document");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn failed_replace_keeps_the_old_file() {
        let d = tmpdir("safe-replace");
        let (src, dst) = (d.join("s/x.bin"), d.join("t/x.bin"));
        write(&dst, b"previous backup");
        std::fs::create_dir_all(d.join("s")).unwrap();
        for len in [10u64, 5_000_000] {
            // The source cannot be read (a folder stands for a locked file).
            let _ = std::fs::create_dir(&src);
            let st = state(OpKind::Copy);
            let ctx = Ctx::new(&st, false);
            assert!(copy_file(&src, &dst, len, &ctx).is_err());
            assert_eq!(std::fs::read(&dst).unwrap(), b"previous backup");
        }
        assert_eq!(std::fs::read_dir(d.join("t")).unwrap().count(), 1, "no partial file left");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn cancel_leaves_no_truncated_file() {
        let d = tmpdir("safe-cancel");
        let (src, dst) = (d.join("s/x.bin"), d.join("t/x.bin"));
        write(&src, &data(20_000_000));
        write(&dst, b"old");
        let st = state(OpKind::Copy);
        let ctx = Ctx::new(&st, false);
        st.lock().cancel.store(true, Ordering::Relaxed);
        assert_eq!(copy_file(&src, &dst, 20_000_000, &ctx).unwrap(), FileStatus::Skipped);
        assert_eq!(std::fs::read(&dst).unwrap(), b"old");
        assert_eq!(std::fs::read_dir(d.join("t")).unwrap().count(), 1);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn keep_both_never_collides() {
        for parallel in [1, 4] {
            let d = tmpdir(&format!("safe-both-{parallel}"));
            let (src, dest) = (d.join("s/dir"), d.join("t"));
            write(&src.join("a.txt"), b"one");
            write(&src.join("a (2).txt"), b"two");
            write(&dest.join("dir/a.txt"), b"old");
            go(std::slice::from_ref(&src), &dest, false, false, Some(ConflictChoice::KeepBoth), parallel);
            let mut all: Vec<Vec<u8>> = std::fs::read_dir(dest.join("dir")).unwrap().map(|e| std::fs::read(e.unwrap().path()).unwrap()).collect();
            all.sort();
            assert_eq!(all, vec![b"old".to_vec(), b"one".to_vec(), b"two".to_vec()], "parallel {parallel}");
            let _ = std::fs::remove_dir_all(&d);
        }
    }

    #[test]
    fn same_file_through_a_link_is_never_replaced() {
        let d = tmpdir("safe-link");
        write(&d.join("real/x.txt"), b"content");
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(d.join("real"), d.join("alias")).unwrap();
            for is_move in [false, true] {
                go(&[d.join("real/x.txt")], &d.join("alias"), is_move, false, Some(ConflictChoice::Replace), 1);
                assert_eq!(std::fs::read(d.join("real/x.txt")).unwrap(), b"content");
            }
            // A folder into itself through the link: refused, no endless copy.
            go(&[d.join("real")], &d.join("alias"), false, false, None, 1);
            assert!(!d.join("real/real").exists());
        }
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn undo_restores_only_what_was_done() {
        let d = tmpdir("safe-undo");
        // Undo of a merge: only the new items go.
        let (src, dest) = (d.join("s/Photos"), d.join("t"));
        write(&src.join("new.jpg"), b"n");
        write(&src.join("sub/n2.jpg"), b"n2");
        write(&dest.join("Photos/old.jpg"), b"o");
        let st = state(OpKind::Copy);
        let mut ctx = Ctx::new(&st, false);
        copy_item(&src, &dest.join("Photos"), &mut ctx, false).unwrap();
        ctx.undo.sort();
        assert_eq!(ctx.undo, vec![dest.join("Photos/new.jpg"), dest.join("Photos/sub")]);
        // Undo of a rename never overwrites a file created meanwhile.
        write(&d.join("b.txt"), b"renamed");
        write(&d.join("a.txt"), b"created since");
        assert!(undo_action(UndoAction::Renamed(d.join("a.txt"), d.join("b.txt"))).is_err());
        assert!(undo_action(UndoAction::Moved(vec![(d.join("a.txt"), d.join("b.txt"))])).is_err());
        assert_eq!(std::fs::read(d.join("a.txt")).unwrap(), b"created since");
        assert_eq!(std::fs::read(d.join("b.txt")).unwrap(), b"renamed");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[cfg(unix)]
    mod links {
        use super::*;
        use std::os::unix::fs::{symlink, PermissionsExt};

        fn target(p: &Path) -> String {
            std::fs::read_link(p).unwrap_or_else(|e| panic!("{}: {e}", p.display())).to_string_lossy().into_owned()
        }

        /// Laid out like the frameworks of a macOS application.
        fn bundle(at: &Path) {
            write(&at.join("Versions/A/lib"), &data(2_000_000));
            write(&at.join("Versions/A/Resources/info"), b"i");
            symlink("A", at.join("Versions/Current")).unwrap();
            symlink("Versions/Current/lib", at.join("lib")).unwrap();
            symlink("Versions/Current/Resources", at.join("Resources")).unwrap();
            symlink("nowhere", at.join("broken")).unwrap();
        }

        fn check(at: &Path) {
            assert_eq!(target(&at.join("Versions/Current")), "A");
            assert_eq!(target(&at.join("lib")), "Versions/Current/lib");
            assert_eq!(target(&at.join("Resources")), "Versions/Current/Resources");
            assert_eq!(target(&at.join("broken")), "nowhere");
            assert_eq!(std::fs::read(at.join("lib")).unwrap(), data(2_000_000));
            assert_eq!(std::fs::read(at.join("Resources/info")).unwrap(), b"i");
        }

        #[test]
        fn links_are_copied_as_links() {
            for (is_move, parallel) in [(false, 1), (false, 4), (true, 1)] {
                let d = tmpdir(&format!("links-{is_move}-{parallel}"));
                let (src, dest) = (d.join("s/X.framework"), d.join("t"));
                bundle(&src);
                std::fs::create_dir_all(&dest).unwrap();
                let st = go(std::slice::from_ref(&src), &dest, is_move, false, None, parallel);
                check(&dest.join("X.framework"));
                assert_eq!(src.exists(), !is_move);
                let s = st.lock();
                assert!(s.failed.is_empty(), "{:?}", s.failed);
                // Links count for one item without content.
                assert_eq!((s.done_bytes, s.total_bytes), (2_000_001, 2_000_001));
                assert_eq!(s.done_items, s.total_items + 1, "the walk does not count the folder itself");
                drop(s);
                let _ = std::fs::remove_dir_all(&d);
            }
        }

        #[test]
        fn a_link_to_a_folder_is_not_its_content() {
            let d = tmpdir("links-dir");
            write(&d.join("real/x.txt"), b"content");
            std::fs::create_dir_all(d.join("t")).unwrap();
            symlink(d.join("real"), d.join("alias")).unwrap();
            // Moved by copy: only the link goes.
            go(&[d.join("alias")], &d.join("t"), true, false, None, 1);
            assert_eq!(target(&d.join("t/alias")), d.join("real").to_string_lossy());
            assert!(!is_link(&d.join("alias")));
            assert_eq!(std::fs::read(d.join("real/x.txt")).unwrap(), b"content");
            // Copied into the folder it leads to: allowed, nothing is walked.
            go(&[d.join("t/alias")], &d.join("real"), false, false, None, 1);
            assert!(is_link(&d.join("real/alias")));
            let _ = std::fs::remove_dir_all(&d);
        }

        #[test]
        fn conflicts_look_at_the_link_itself() {
            let d = tmpdir("links-conflict");
            write(&d.join("doc"), b"document");
            write(&d.join("s/a"), b"new");
            write(&d.join("s/dir/b"), b"new");
            std::fs::create_dir_all(d.join("t/dir")).unwrap();
            symlink("missing", d.join("t/a")).unwrap();
            symlink("missing", d.join("t/dir/b")).unwrap();
            let srcs = [d.join("s/a"), d.join("s/dir")];
            // A broken link is an existing item: asked about.
            go(&srcs, &d.join("t"), false, false, Some(ConflictChoice::Skip), 1);
            assert_eq!(target(&d.join("t/a")), "missing");
            assert_eq!(target(&d.join("t/dir/b")), "missing");
            // Replacing a link leaves what it leads to.
            std::fs::remove_file(d.join("t/a")).unwrap();
            symlink(d.join("doc"), d.join("t/a")).unwrap();
            go(&srcs, &d.join("t"), false, false, Some(ConflictChoice::Replace), 1);
            assert!(!is_link(&d.join("t/a")));
            assert_eq!(std::fs::read(d.join("t/a")).unwrap(), b"new");
            assert_eq!(std::fs::read(d.join("doc")).unwrap(), b"document");
            let _ = std::fs::remove_dir_all(&d);
        }

        #[test]
        fn a_link_never_replaces_its_own_target() {
            let d = tmpdir("links-self");
            write(&d.join("real/f"), b"content");
            std::fs::create_dir_all(d.join("s")).unwrap();
            symlink(d.join("real/f"), d.join("s/f")).unwrap();
            for is_move in [false, true] {
                go(&[d.join("s/f")], &d.join("real"), is_move, false, Some(ConflictChoice::Replace), 1);
                assert!(!is_link(&d.join("real/f")));
                assert_eq!(std::fs::read(d.join("real/f")).unwrap(), b"content");
            }
            // Two different links to the same file are two items.
            std::fs::create_dir_all(d.join("t")).unwrap();
            symlink(d.join("real/f"), d.join("t/f")).unwrap();
            go(&[d.join("s/f")], &d.join("t"), true, false, Some(ConflictChoice::Replace), 1);
            assert!(!is_link(&d.join("s/f")) && is_link(&d.join("t/f")));
            assert_eq!(std::fs::read(d.join("real/f")).unwrap(), b"content");
            let _ = std::fs::remove_dir_all(&d);
        }

        #[test]
        fn pipes_are_reported_and_do_not_block() {
            use std::os::unix::ffi::OsStrExt;
            let d = tmpdir("links-fifo");
            write(&d.join("s/dir/a"), b"a");
            let fifo = std::ffi::CString::new(d.join("s/dir/pipe").as_os_str().as_bytes()).unwrap();
            // SAFETY: valid C string.
            assert_eq!(unsafe { libc::mkfifo(fifo.as_ptr(), 0o600) }, 0);
            std::fs::create_dir_all(d.join("t")).unwrap();
            let st = go(&[d.join("s/dir")], &d.join("t"), true, false, None, 1);
            assert_eq!(st.lock().failed.len(), 1);
            assert!(d.join("t/dir/a").exists() && !d.join("t/dir/pipe").exists());
            assert!(d.join("s/dir/pipe").exists(), "not copied: kept");
            let _ = std::fs::remove_dir_all(&d);
        }

        #[test]
        fn private_folders_stay_private() {
            let d = tmpdir("links-private");
            write(&d.join("s/keys/k"), b"k");
            let mode = |p: PathBuf| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
            std::fs::set_permissions(d.join("s/keys"), std::fs::Permissions::from_mode(0o500)).unwrap();
            std::fs::create_dir_all(d.join("t")).unwrap();
            go(&[d.join("s/keys")], &d.join("t"), false, false, None, 1);
            assert_eq!(mode(d.join("t/keys")), 0o700);
            // A refused deletion does not open the file to everyone.
            let md = std::fs::symlink_metadata(d.join("s/keys")).unwrap();
            crate::fs::fastdel::make_writable(&d.join("s/keys"), &md).unwrap();
            assert_eq!(mode(d.join("s/keys")), 0o700);
            let _ = std::fs::remove_dir_all(&d);
        }
    }
}
