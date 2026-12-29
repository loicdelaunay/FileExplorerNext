//! Built-in delete engine (Options > Copy > Deletion), faster than going
//! through the Windows shell:
//!
//! - permanent delete and emptying the Recycle Bin: a pool of threads walks
//!   the tree and deletes the files of each folder as soon as it is listed
//!   (no counting pass first, big folders split between threads), then the
//!   folders are removed deepest first, one level at a time in parallel;
//! - Recycle Bin (Windows): items are renamed straight into
//!   `X:\$Recycle.Bin\<SID>` with their `$I` record
//!   (`platform::fast_recycle`), instant even for a huge folder.
//!
//! Links (symlinks, junctions) are deleted, never followed. When a file is
//! locked, the error names the programs that hold it open (when the system
//! can tell).

use crate::fs::walk;
use crate::i18n::t;
use crate::util;
use parking_lot::Mutex;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};

/// Worker threads (deleting is bound by file system metadata updates, which
/// scale with a few threads more than cores on SSDs).
fn threads() -> usize {
    std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4).clamp(4, 16)
}

/// Error lines kept (the rest is summarized).
const MAX_ERRORS: usize = 30;

struct Errors {
    lines: Vec<String>,
    more: usize,
    /// Lines being worked out.
    pending: usize,
    /// A file could not be deleted: its folders then fail with "not empty",
    /// which is only a consequence and not reported.
    any_file: bool,
}

/// Records an error. Looking for the program that holds the file takes
/// time: done without the lock, the other threads go on.
fn push(errors: &Mutex<Errors>, p: &Path, e: &io::Error, file: bool) {
    {
        let mut er = errors.lock();
        er.any_file |= file;
        if er.lines.len() + er.pending >= MAX_ERRORS {
            er.more += 1;
            return;
        }
        er.pending += 1;
    }
    let line = error_message(p, e);
    let mut er = errors.lock();
    er.pending -= 1;
    er.lines.push(line);
}

/// "name: error", plus the programs holding the file when it is in use.
pub fn error_message(p: &Path, e: &io::Error) -> String {
    let mut m = format!("{}: {}", util::file_name_of(p), e);
    if in_use(e) {
        let who = crate::platform::locking_processes(p);
        if !who.is_empty() {
            m.push_str(&format!("\n    {} {}", t("In use by:"), who.join(", ")));
        }
    }
    m
}

/// Errors meaning "another program has this file open" (Windows).
pub fn in_use(e: &io::Error) -> bool {
    // ERROR_ACCESS_DENIED (running program / open folder), ERROR_SHARING_VIOLATION,
    // ERROR_LOCK_VIOLATION, ERROR_USER_MAPPED_FILE.
    cfg!(windows) && matches!(e.raw_os_error(), Some(5 | 32 | 33 | 1224))
}

/// Deletes `paths` with all their content. `progress(n)` gets the number of
/// items just deleted. Returns the error lines (empty = everything deleted).
pub fn remove_all(paths: &[PathBuf], cancel: &AtomicBool, progress: &(dyn Fn(u64) + Sync)) -> Vec<String> {
    let errors = Mutex::new(Errors { lines: Vec::new(), more: 0, pending: 0, any_file: false });
    let mut roots = Vec::new();
    for p in paths {
        if cancel.load(Ordering::Relaxed) {
            break;
        }
        match std::fs::symlink_metadata(p) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => push(&errors, p, &e, false),
            Ok(md) if md.is_dir() => roots.push((p.clone(), 0usize)),
            Ok(md) => match remove_non_dir(p, md.file_type().is_symlink()) {
                Ok(()) => progress(1),
                Err(e) => push(&errors, p, &e, true),
            },
        }
    }
    if roots.is_empty() {
        return finish(errors.into_inner());
    }
    let n = threads();
    // Folders seen, with their depth, removed once their content is gone.
    let dirs: Mutex<Vec<(usize, PathBuf)>> = Mutex::new(Vec::new());
    walk::walk_roots(roots, n, cancel, false, |dir, depth, entries| {
        dirs.lock().push((depth, dir.to_path_buf()));
        let mut sub = Vec::new();
        let mut files = Vec::with_capacity(entries.len());
        for e in entries {
            if walk::descend(&e) {
                sub.push((e.path, depth + 1));
            } else {
                files.push((e.path, e.attrs & crate::model::ATTR_LINK != 0));
            }
        }
        let del = |(p, link): &(PathBuf, bool)| match remove_non_dir(p, *link) {
            Ok(()) => progress(1),
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => push(&errors, p, &e, true),
        };
        // A big flat folder would keep a single thread busy: split it.
        let extra = if files.len() >= 512 { (files.len() / 256).min(n) } else { 0 };
        for_each(&files, extra, cancel, del);
        sub
    });
    if !cancel.load(Ordering::Relaxed) {
        let mut dirs = dirs.into_inner();
        dirs.sort_unstable_by_key(|d| std::cmp::Reverse(d.0));
        let mut i = 0;
        while i < dirs.len() && !cancel.load(Ordering::Relaxed) {
            let depth = dirs[i].0;
            let j = dirs[i..].iter().position(|d| d.0 != depth).map_or(dirs.len(), |k| i + k);
            let level = &dirs[i..j];
            let extra = if level.len() >= 64 { n } else { 0 };
            for_each(level, extra, cancel, |(_, d)| match retry_read_only(d, |p| std::fs::remove_dir(p)) {
                Ok(()) => progress(1),
                Err(e) if e.kind() == io::ErrorKind::NotFound => {}
                Err(e) => {
                    let consequence = errors.lock().any_file && e.kind() == io::ErrorKind::DirectoryNotEmpty;
                    if !consequence {
                        push(&errors, d, &e, false);
                    }
                }
            });
            i = j;
        }
    }
    finish(errors.into_inner())
}

fn finish(e: Errors) -> Vec<String> {
    let mut lines = e.lines;
    if e.more > 0 {
        lines.push(format!("… (+{})", e.more));
    }
    lines
}

/// Runs `f` on every item, with `threads` scoped threads (0 = this thread).
fn for_each<T: Sync>(items: &[T], threads: usize, cancel: &AtomicBool, f: impl Fn(&T) + Sync) {
    if threads <= 1 {
        for it in items {
            if cancel.load(Ordering::Relaxed) {
                return;
            }
            f(it);
        }
        return;
    }
    let next = AtomicUsize::new(0);
    std::thread::scope(|s| {
        for _ in 0..threads {
            s.spawn(|| loop {
                let i = next.fetch_add(1, Ordering::Relaxed);
                if i >= items.len() || cancel.load(Ordering::Relaxed) {
                    return;
                }
                f(&items[i]);
            });
        }
    });
}

/// Deletes a file or a link (a directory link is removed, not its target).
fn remove_non_dir(p: &Path, link: bool) -> io::Result<()> {
    #[cfg(windows)]
    if link {
        use std::os::windows::fs::FileTypeExt;
        if std::fs::symlink_metadata(p)?.file_type().is_symlink_dir() {
            return std::fs::remove_dir(p);
        }
    }
    let _ = link;
    retry_read_only(p, |p| std::fs::remove_file(p))
}

/// Clears the read-only flag; on Unix, for the owner only.
pub fn make_writable(p: &Path, md: &std::fs::Metadata) -> io::Result<()> {
    if cfg!(unix) && md.file_type().is_symlink() {
        return Err(io::ErrorKind::PermissionDenied.into()); // would change what it leads to
    }
    let mut perm = md.permissions();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        perm.set_mode(perm.mode() | if md.is_dir() { 0o700 } else { 0o200 });
    }
    #[cfg(not(unix))]
    #[allow(clippy::permissions_set_readonly_false)]
    perm.set_readonly(false);
    std::fs::set_permissions(p, perm)
}

/// Read-only files (Windows) refuse deletion: clear the flag and retry.
fn retry_read_only(p: &Path, f: impl Fn(&Path) -> io::Result<()>) -> io::Result<()> {
    match f(p) {
        Err(e) if e.kind() == io::ErrorKind::PermissionDenied => {
            if let Ok(md) = std::fs::symlink_metadata(p) {
                if md.permissions().readonly() && make_writable(p, &md).is_ok() {
                    return f(p);
                }
            }
            Err(e)
        }
        r => r,
    }
}

/// Counter + throttled callback for operation cards.
pub struct Progress<'a> {
    done: AtomicU64,
    last: Mutex<std::time::Instant>,
    report: Box<dyn Fn(u64) + Sync + 'a>,
}

impl<'a> Progress<'a> {
    pub fn new(report: impl Fn(u64) + Sync + 'a) -> Self {
        Progress {
            done: AtomicU64::new(0),
            last: Mutex::new(std::time::Instant::now()),
            report: Box::new(report),
        }
    }

    pub fn add(&self, n: u64) {
        let d = self.done.fetch_add(n, Ordering::Relaxed) + n;
        let mut l = self.last.lock();
        if l.elapsed().as_millis() >= 100 {
            *l = std::time::Instant::now();
            drop(l);
            (self.report)(d);
        }
    }

    pub fn done(&self) -> u64 {
        self.done.load(Ordering::Relaxed)
    }
}

// ---------------------------------------------------------------------------
// Windows Recycle Bin records

/// `$I` record of a Recycle Bin item (format 2, Windows 10 and later):
/// version, size in bytes, deletion time (FILETIME), length of the original
/// path in characters (with the terminating NUL), UTF-16 path.
pub fn recycle_info(original: &[u16], size: u64, deleted: u64) -> Vec<u8> {
    let mut v = Vec::with_capacity(28 + (original.len() + 1) * 2);
    v.extend_from_slice(&2u64.to_le_bytes());
    v.extend_from_slice(&size.to_le_bytes());
    v.extend_from_slice(&deleted.to_le_bytes());
    v.extend_from_slice(&((original.len() + 1) as u32).to_le_bytes());
    for c in original.iter().chain(std::iter::once(&0u16)) {
        v.extend_from_slice(&c.to_le_bytes());
    }
    v
}

/// Current time as a Windows FILETIME (100 ns since 1601).
pub fn filetime_now() -> u64 {
    let unix = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos() / 100)
        .unwrap_or(0) as u64;
    unix + 116_444_736_000_000_000
}

/// Six random characters (A-Z, 0-9) naming a `$R` / `$I` pair.
pub fn random_tag() -> String {
    static SEQ: AtomicU64 = AtomicU64::new(0x9E37_79B9_7F4A_7C15);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0);
    let mut x = nanos ^ SEQ.fetch_add(0x9E37_79B9_7F4A_7C15, Ordering::Relaxed) ^ (std::process::id() as u64) << 32;
    const CHARS: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789";
    (0..6)
        .map(|_| {
            // xorshift64*
            x ^= x >> 12;
            x ^= x << 25;
            x ^= x >> 27;
            let r = x.wrapping_mul(0x2545_F491_4F6C_DD1D);
            CHARS[(r >> 33) as usize % CHARS.len()] as char
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("fen-fastdel-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn removes_trees_files_and_links() {
        let d = tmp("tree");
        let big = d.join("big");
        for i in 0..20 {
            let sub = big.join(format!("dir{i}")).join("deeper");
            std::fs::create_dir_all(&sub).unwrap();
            for j in 0..30 {
                std::fs::write(sub.join(format!("f{j}.txt")), b"x").unwrap();
            }
        }
        // A flat folder big enough to be split between threads.
        let flat = big.join("flat");
        std::fs::create_dir_all(&flat).unwrap();
        for j in 0..1500 {
            std::fs::write(flat.join(format!("n{j}")), b"y").unwrap();
        }
        let ro = big.join("readonly.txt");
        std::fs::write(&ro, b"ro").unwrap();
        let mut perm = std::fs::metadata(&ro).unwrap().permissions();
        perm.set_readonly(true);
        std::fs::set_permissions(&ro, perm).unwrap();
        let single = d.join("single.bin");
        std::fs::write(&single, b"z").unwrap();
        // A link to a folder outside: removed, its target kept.
        let outside = d.join("outside");
        std::fs::create_dir_all(&outside).unwrap();
        std::fs::write(outside.join("keep.txt"), b"k").unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(&outside, big.join("link")).unwrap();

        let count = AtomicU64::new(0);
        let cancel = AtomicBool::new(false);
        let errs = remove_all(&[big.clone(), single.clone(), d.join("missing")], &cancel, &|n| {
            count.fetch_add(n, Ordering::Relaxed);
        });
        assert!(errs.is_empty(), "{errs:?}");
        assert!(!big.exists() && !single.exists());
        assert!(outside.join("keep.txt").exists(), "link not followed");
        // 600 + 1500 files + read-only + single + 41 folders + root (+ link)
        let expected = 600 + 1500 + 1 + 1 + 41 + 1 + if cfg!(unix) { 1 } else { 0 };
        assert_eq!(count.load(Ordering::Relaxed), expected);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn recycle_record_layout() {
        let path: Vec<u16> = "C:\\a\\b.txt".encode_utf16().collect();
        let r = recycle_info(&path, 1234, 0x01DA_0000_0000_0000);
        assert_eq!(&r[0..8], &2u64.to_le_bytes());
        assert_eq!(u64::from_le_bytes(r[8..16].try_into().unwrap()), 1234);
        assert_eq!(u64::from_le_bytes(r[16..24].try_into().unwrap()), 0x01DA_0000_0000_0000);
        assert_eq!(u32::from_le_bytes(r[24..28].try_into().unwrap()), 11);
        assert_eq!(r.len(), 28 + 11 * 2);
        assert_eq!(&r[r.len() - 2..], &[0, 0]);
        let back: Vec<u16> = r[28..r.len() - 2].chunks(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
        assert_eq!(String::from_utf16(&back).unwrap(), "C:\\a\\b.txt");
        // FILETIME of now is after 2020-01-01 (132223104000000000).
        assert!(filetime_now() > 132_223_104_000_000_000);
        let a = random_tag();
        assert_eq!(a.len(), 6);
        assert!(a.bytes().all(|c| c.is_ascii_uppercase() || c.is_ascii_digit()));
        assert_ne!(a, random_tag());
    }
}
