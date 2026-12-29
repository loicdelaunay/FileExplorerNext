//! Crash log: every panic (UI thread or background worker) is appended to
//! `crash.log` in the application data folder, with the version, the thread,
//! the message, the source location and a backtrace. A panic on the UI
//! thread ends the application: the next start says so (toast) and Options >
//! Advanced shows the log. Workers catch their own panics (`guard`) so one
//! bad file never stops thumbnails, previews or listings for the session.

use std::io::Write;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};

/// Largest log kept (older entries are dropped).
const MAX_LOG: u64 = 512 * 1024;

/// Marker line of a panic that ended the application.
const FATAL: &str = "[fatal]";

static MAIN_THREAD: std::sync::OnceLock<std::thread::ThreadId> = std::sync::OnceLock::new();
static INSTALLED: AtomicBool = AtomicBool::new(false);

pub fn log_path() -> Option<PathBuf> {
    Some(dirs::data_local_dir()?.join("FileExplorerNext").join("crash.log"))
}

/// Installs the panic hook (call first thing in `main`, on the UI thread).
pub fn install() {
    if INSTALLED.swap(true, Ordering::SeqCst) {
        return;
    }
    let _ = MAIN_THREAD.set(std::thread::current().id());
    let default = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let thread = std::thread::current();
        let fatal = MAIN_THREAD.get() == Some(&thread.id());
        let msg = info
            .payload()
            .downcast_ref::<&str>()
            .map(|s| s.to_string())
            .or_else(|| info.payload().downcast_ref::<String>().cloned())
            .unwrap_or_else(|| "(no message)".into());
        let loc = info.location().map(|l| format!("{}:{}", l.file(), l.line())).unwrap_or_default();
        let entry = format!(
            "=== {} {} v{} thread '{}'{}\n{msg}\nat {loc}\n{}\n",
            crate::util::now_unix(),
            if fatal { FATAL } else { "[caught]" },
            env!("CARGO_PKG_VERSION"),
            thread.name().unwrap_or("?"),
            if fatal { " (application closed)" } else { "" },
            std::backtrace::Backtrace::force_capture()
        );
        append(&entry);
        default(info);
    }));
}

/// Notes a serious error that is not a panic.
pub fn log(msg: &str) {
    append(&format!("=== {} {FATAL} v{} (application closed)\n{msg}\n", crate::util::now_unix(), env!("CARGO_PKG_VERSION")));
}

fn append(entry: &str) {
    let Some(path) = log_path() else { return };
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    // Keep the end of a log that grew too big.
    if std::fs::metadata(&path).is_ok_and(|m| m.len() > MAX_LOG) {
        if let Ok(old) = std::fs::read(&path) {
            let keep = &old[old.len() - (MAX_LOG as usize / 2)..];
            let start = keep.windows(4).position(|w| w == b"=== ").unwrap_or(0);
            let _ = std::fs::write(&path, &keep[start..]);
        }
    }
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&path) {
        let _ = f.write_all(entry.as_bytes());
    }
}

/// Runs a worker's job, turning a panic into `None` (logged by the hook)
/// instead of killing the worker thread.
pub fn guard<R>(f: impl FnOnce() -> Option<R>) -> Option<R> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)).ok().flatten()
}

/// Entries of the log: (unix time, fatal).
pub fn entries() -> Vec<(i64, bool)> {
    let Some(path) = log_path() else { return Vec::new() };
    let Ok(text) = std::fs::read_to_string(path) else { return Vec::new() };
    parse(&text)
}

fn parse(text: &str) -> Vec<(i64, bool)> {
    text.lines()
        .filter_map(|l| l.strip_prefix("=== "))
        .filter_map(|rest| {
            let mut it = rest.split_whitespace();
            let ts = it.next()?.parse().ok()?;
            Some((ts, it.next() == Some(FATAL)))
        })
        .collect()
}

/// The application closed on an error after `since` (unix time).
pub fn fatal_since(since: i64) -> bool {
    entries().iter().any(|&(ts, fatal)| fatal && ts > since)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_entries_and_guard_survives_panics() {
        let log = "=== 100 [caught] v1 thread 'thumb-0'\nboom\nat a.rs:1\n\n=== 200 [fatal] v1 thread 'main' (application closed)\nx\n";
        assert_eq!(parse(log), vec![(100, false), (200, true)]);
        assert_eq!(guard(|| -> Option<u8> { panic!("worker bug") }), None);
        assert_eq!(guard(|| Some(3)), Some(3));
    }
}
