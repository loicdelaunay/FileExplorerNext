//! File operations (copy, move, delete, recycle, restore) running on
//! background threads with progress reporting, cancellation, Windows-style
//! conflict resolution ("Replace / Skip / Keep both") and undo.

use crate::events::{emit, AppEvent, ConflictChoice, ConflictRequest};
use crate::i18n::t;
use crate::model::FileEntry;
use crate::util;
use parking_lot::Mutex;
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
}

pub type OpHandle = Arc<Mutex<OpState>>;

fn ops() -> &'static Mutex<Vec<OpHandle>> {
    static OPS: OnceLock<Mutex<Vec<OpHandle>>> = OnceLock::new();
    OPS.get_or_init(|| Mutex::new(Vec::new()))
}

/// Operations currently running (for the progress card).
pub fn active() -> Vec<OpHandle> {
    let mut v = ops().lock();
    v.retain(|o| !o.lock().finished);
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
    };
    let state = Arc::new(Mutex::new(OpState {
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
    }));
    ops().lock().push(state.clone());
    std::thread::Builder::new()
        .name("file-op".into())
        .spawn(move || {
            crate::platform::init_com_for_thread();
            let result = run(op, &state);
            state.lock().finished = true;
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
                let (_, more) = transfer(real, dest.clone(), false, st)?;
                created.extend(more);
            }
            Ok((vec![dest], created))
        }
        Op::Copy { srcs, dest } => transfer(srcs, dest, false, st),
        Op::Move { srcs, dest } => transfer(srcs, dest, true, st),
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
            if permanent {
                delete_permanently(&paths, st).map_err(|e| (e, refresh.clone()))?;
            } else {
                st.lock().scanning = false;
                trash::delete_all(&paths).map_err(|e| (e.to_string(), refresh.clone()))?;
                undo_push(UndoAction::Recycled(paths.clone()));
            }
            Ok((refresh, Vec::new()))
        }
        Op::Restore(items) => {
            st.lock().scanning = false;
            let refresh: Vec<PathBuf> = items.iter().map(|i| i.original_parent.clone()).collect();
            trash::os_limited::restore_all(items).map_err(|e| (e.to_string(), refresh.clone()))?;
            Ok((refresh, Vec::new()))
        }
        Op::Purge(items) => {
            st.lock().scanning = false;
            trash::os_limited::purge_all(items).map_err(|e| (e.to_string(), Vec::new()))?;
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

struct Ctx<'a> {
    st: &'a OpHandle,
    cancel: Arc<AtomicBool>,
    remembered: Option<ConflictChoice>,
    created: Vec<PathBuf>,
}

impl Ctx<'_> {
    fn cancelled(&self) -> bool {
        self.cancel.load(Ordering::Relaxed)
    }

    fn add_bytes(&self, n: u64) {
        self.st.lock().done_bytes += n;
    }

    fn resolve(&mut self, src: &Path, dst: &Path) -> ConflictChoice {
        if let Some(c) = self.remembered {
            return c;
        }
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
    let mut ctx = Ctx {
        st,
        cancel: cancel.clone(),
        remembered: None,
        created: Vec::new(),
    };
    for (archive, inners) in groups {
        let mut items = Vec::new();
        for inner in inners {
            let name = inner.rsplit('/').next().unwrap_or(&inner).to_string();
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
        let made = crate::archive::extract(&archive, &items, &cancel, |n, name| {
            let mut s = st.lock();
            s.done_bytes += n;
            if s.current != name {
                s.current = name.to_string();
            }
        })?;
        ctx.created.extend(made);
    }
    if !ctx.created.is_empty() {
        undo_push(UndoAction::Created(ctx.created.clone()));
    }
    Ok(ctx.created)
}

fn transfer(srcs: Vec<PathBuf>, dest: PathBuf, is_move: bool, st: &OpHandle) -> OpResult {
    let mut refresh = vec![dest.clone()];
    if is_move {
        refresh.extend(parents(&srcs));
    }
    let cancel = st.lock().cancel.clone();

    // Pre-scan for progress (bytes and item count).
    let (bytes, files, dirs) = crate::fs::walk::measure(&srcs, &cancel, |_, _, _| {});
    {
        let mut s = st.lock();
        s.total_bytes = bytes;
        s.total_items = files + dirs;
        s.scanning = false;
    }

    let mut ctx = Ctx {
        st,
        cancel: cancel.clone(),
        remembered: None,
        created: Vec::new(),
    };
    let mut moved_pairs = Vec::new();
    let mut errors = Vec::new();

    for src in &srcs {
        if ctx.cancelled() {
            break;
        }
        let Some(name) = src.file_name() else { continue };
        let src_is_dir = src.is_dir();
        let same_folder = src.parent().is_some_and(|p| util::paths_equal(p, &dest));
        let mut dst = dest.join(name);
        if src_is_dir && util::path_starts_with(&dest, src) {
            errors.push(format!(
                "{}: the destination folder is a subfolder of the source folder.",
                util::file_name_of(src)
            ));
            continue;
        }
        if same_folder {
            if is_move {
                continue;
            }
            dst = util::unique_path(&dest, &name.to_string_lossy(), src_is_dir, true);
        } else if dst.exists() && !src_is_dir {
            match ctx.resolve(src, &dst) {
                ConflictChoice::Replace => {}
                ConflictChoice::Skip => continue,
                ConflictChoice::KeepBoth => {
                    dst = util::unique_path(&dest, &name.to_string_lossy(), false, false)
                }
                ConflictChoice::Cancel => {
                    cancel.store(true, Ordering::Relaxed);
                    break;
                }
            }
        }
        st.lock().current = util::file_name_of(src);

        if is_move {
            // Fast path: same volume rename.
            let can_rename = !(dst.exists() && src_is_dir);
            if can_rename {
                if dst.exists() && !src_is_dir {
                    let _ = std::fs::remove_file(&dst);
                }
                if std::fs::rename(src, &dst).is_ok() {
                    let size = FileEntry::from_path(&dst).map_or(0, |e| e.size);
                    ctx.add_bytes(size);
                    st.lock().done_items += 1;
                    moved_pairs.push((src.clone(), dst.clone()));
                    ctx.created.push(dst);
                    continue;
                }
            }
            // Cross-volume (or merge): copy then delete source.
            match copy_item(src, &dst, &mut ctx) {
                Ok(()) if !ctx.cancelled() => {
                    if let Err(e) = remove_path(src) {
                        errors.push(format!("{}: {}", util::file_name_of(src), e));
                    } else {
                        moved_pairs.push((src.clone(), dst.clone()));
                    }
                    ctx.created.push(dst);
                }
                Ok(()) => {}
                Err(e) => errors.push(format!("{}: {}", util::file_name_of(src), e)),
            }
        } else {
            match copy_item(src, &dst, &mut ctx) {
                Ok(()) => ctx.created.push(dst),
                Err(e) => errors.push(format!("{}: {}", util::file_name_of(src), e)),
            }
        }
    }

    if is_move && !moved_pairs.is_empty() {
        undo_push(UndoAction::Moved(moved_pairs));
    } else if !is_move && !ctx.created.is_empty() {
        undo_push(UndoAction::Created(ctx.created.clone()));
    }
    let created = std::mem::take(&mut ctx.created);
    if errors.is_empty() {
        Ok((refresh, created))
    } else {
        Err((errors.join("\n"), refresh))
    }
}

fn copy_item(src: &Path, dst: &Path, ctx: &mut Ctx) -> std::io::Result<()> {
    if ctx.cancelled() {
        return Ok(());
    }
    let md = std::fs::symlink_metadata(src)?;
    if md.is_dir() {
        std::fs::create_dir_all(dst)?;
        ctx.st.lock().done_items += 1;
        let mut children: Vec<PathBuf> = std::fs::read_dir(src)?
            .flatten()
            .map(|d| d.path())
            .collect();
        children.sort();
        for child in children {
            if ctx.cancelled() {
                break;
            }
            let Some(name) = child.file_name() else { continue };
            let mut target = dst.join(name);
            if target.exists() && !child.is_dir() {
                match ctx.resolve(&child, &target) {
                    ConflictChoice::Replace => {}
                    ConflictChoice::Skip => continue,
                    ConflictChoice::KeepBoth => {
                        target = util::unique_path(dst, &name.to_string_lossy(), false, false)
                    }
                    ConflictChoice::Cancel => {
                        ctx.cancel.store(true, Ordering::Relaxed);
                        break;
                    }
                }
            }
            copy_item(&child, &target, ctx)?;
        }
        Ok(())
    } else {
        ctx.st.lock().current = util::file_name_of(src);
        copy_file(src, dst, md.len(), ctx)?;
        ctx.st.lock().done_items += 1;
        Ok(())
    }
}

fn copy_file(src: &Path, dst: &Path, len: u64, ctx: &Ctx) -> std::io::Result<()> {
    const CHUNKED_THRESHOLD: u64 = 16 * 1024 * 1024;
    if len < CHUNKED_THRESHOLD {
        std::fs::copy(src, dst)?;
        ctx.add_bytes(len);
        return Ok(());
    }
    let mut input = std::fs::File::open(src)?;
    let mut output = std::fs::File::create(dst)?;
    let mut buf = vec![0u8; 4 * 1024 * 1024];
    loop {
        if ctx.cancelled() {
            drop(output);
            let _ = std::fs::remove_file(dst);
            return Ok(());
        }
        let n = input.read(&mut buf)?;
        if n == 0 {
            break;
        }
        output.write_all(&buf[..n])?;
        ctx.add_bytes(n as u64);
    }
    output.flush()?;
    if let Ok(md) = std::fs::metadata(src) {
        let _ = output.set_permissions(md.permissions());
        if let Ok(m) = md.modified() {
            let _ = output.set_modified(m);
        }
    }
    Ok(())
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
            let mut perm = md.permissions();
            #[allow(clippy::permissions_set_readonly_false)]
            perm.set_readonly(false);
            let _ = std::fs::set_permissions(p, perm);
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
            errors.push(format!("{}: {}", util::file_name_of(p), e));
        }
        st.lock().done_items += 1;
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

/// Undoes the last operation. Returns the folders to refresh.
pub fn undo() -> Result<Vec<PathBuf>, String> {
    let Some(action) = undo_stack().lock().pop() else {
        return Ok(Vec::new());
    };
    match action {
        UndoAction::Renamed(from, to) => {
            std::fs::rename(&to, &from).map_err(|e| e.to_string())?;
            Ok(parents(&[from]))
        }
        UndoAction::Moved(pairs) => {
            let mut refresh = Vec::new();
            for (from, to) in pairs.iter().rev() {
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
            Ok(refresh)
        }
        UndoAction::Created(paths) => {
            let refresh = parents(&paths);
            trash::delete_all(&paths).map_err(|e| e.to_string())?;
            Ok(refresh)
        }
        UndoAction::Recycled(paths) => {
            let refresh = parents(&paths);
            let items = trash::os_limited::list().map_err(|e| e.to_string())?;
            let mut wanted: Vec<trash::TrashItem> = Vec::new();
            for p in &paths {
                // Most recently deleted item with that original path.
                if let Some(it) = items
                    .iter()
                    .filter(|i| util::paths_equal(&i.original_path(), p))
                    .max_by_key(|i| i.time_deleted)
                {
                    wanted.push(it.clone());
                }
            }
            if !wanted.is_empty() {
                trash::os_limited::restore_all(wanted).map_err(|e| e.to_string())?;
            }
            Ok(refresh)
        }
    }
}
