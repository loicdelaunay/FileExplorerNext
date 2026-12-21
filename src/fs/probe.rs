//! File system questions asked by the UI every frame ("is it a folder?",
//! "which sub-folders?"), answered from a cache filled in the background: a
//! disconnected share or a sleeping disk can take tens of seconds to answer
//! and must never freeze the window.
//!
//! Every lookup runs on its own short-lived thread, so a dead server does
//! not delay the others; the number of threads is bounded.

use parking_lot::Mutex;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

/// Answers older than this are refreshed (the old one is shown meanwhile).
const TTL: Duration = Duration::from_secs(5);
/// Lookups running at the same time.
const MAX_RUNNING: usize = 24;
/// Answers kept.
const MAX_CACHED: usize = 512;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Dir,
    File,
    Missing,
}

#[derive(Clone, PartialEq, Eq, Hash)]
enum Key {
    Kind(PathBuf),
    /// Sub-folders; `true`: hidden ones too.
    Subdirs(PathBuf, bool),
}

#[derive(Clone)]
enum Answer {
    Kind(Kind),
    Subdirs(Arc<Vec<PathBuf>>),
}

struct Slot {
    answer: Option<Answer>,
    at: Instant,
    running: bool,
}

#[derive(Default)]
struct State {
    slots: HashMap<Key, Slot>,
    running: usize,
}

fn state() -> &'static Mutex<State> {
    static S: OnceLock<Mutex<State>> = OnceLock::new();
    S.get_or_init(Default::default)
}

fn compute(key: &Key) -> Answer {
    match key {
        Key::Kind(p) => Answer::Kind(match std::fs::metadata(p) {
            Ok(m) if m.is_dir() => Kind::Dir,
            Ok(_) => Kind::File,
            Err(_) => Kind::Missing,
        }),
        Key::Subdirs(p, hidden) => Answer::Subdirs(Arc::new(crate::fs::listing::list_subdirs(p, *hidden))),
    }
}

fn lookup(key: Key) -> Option<Answer> {
    let mut st = state().lock();
    let now = Instant::now();
    if let Some(s) = st.slots.get(&key) {
        if s.running || (s.answer.is_some() && now.duration_since(s.at) < TTL) {
            return s.answer.clone();
        }
    }
    let known = st.slots.get(&key).and_then(|s| s.answer.clone());
    if st.running >= MAX_RUNNING {
        return known; // asked again at a next frame
    }
    if st.slots.len() >= MAX_CACHED {
        st.slots.retain(|_, s| s.running || now.duration_since(s.at) < TTL);
    }
    st.slots.insert(key.clone(), Slot { answer: known.clone(), at: now, running: true });
    st.running += 1;
    drop(st);
    let k = key.clone();
    let spawned = std::thread::Builder::new().name("probe".into()).spawn(move || {
        let answer = crate::crash::guard(|| Some(compute(&k)));
        let mut st = state().lock();
        st.running -= 1;
        if let Some(s) = st.slots.get_mut(&k) {
            s.running = false;
            s.at = Instant::now();
            s.answer = answer.or_else(|| s.answer.take());
        }
        drop(st);
        crate::events::request_repaint();
    });
    if spawned.is_err() {
        let mut st = state().lock();
        st.running -= 1;
        st.slots.remove(&key);
    }
    known
}

/// What `path` is; `None` while the first answer is on its way.
pub fn kind(path: &Path) -> Option<Kind> {
    match lookup(Key::Kind(path.to_path_buf()))? {
        Answer::Kind(k) => Some(k),
        Answer::Subdirs(_) => None,
    }
}

/// Sub-folders of `path`, sorted; `None` while the first answer is on its way.
pub fn subdirs(path: &Path, hidden: bool) -> Option<Arc<Vec<PathBuf>>> {
    match lookup(Key::Subdirs(path.to_path_buf(), hidden))? {
        Answer::Subdirs(d) => Some(d),
        Answer::Kind(_) => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wait<T>(f: impl Fn() -> Option<T>) -> T {
        for _ in 0..500 {
            if let Some(v) = f() {
                return v;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        panic!("no answer");
    }

    #[test]
    fn answers_in_the_background() {
        let d = std::env::temp_dir().join(format!("fen-probe-{}", std::process::id()));
        std::fs::create_dir_all(d.join("b")).unwrap();
        std::fs::create_dir_all(d.join("a")).unwrap();
        std::fs::write(d.join("f.txt"), b"x").unwrap();
        assert_eq!(wait(|| kind(&d)), Kind::Dir);
        assert_eq!(wait(|| kind(&d.join("f.txt"))), Kind::File);
        assert_eq!(wait(|| kind(&d.join("nope"))), Kind::Missing);
        assert_eq!(*wait(|| subdirs(&d, false)), vec![d.join("a"), d.join("b")]);
        let _ = std::fs::remove_dir_all(&d);
    }
}
