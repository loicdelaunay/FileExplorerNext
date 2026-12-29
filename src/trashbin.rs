//! Recycle Bin / Trash. Windows and Linux go through the `trash` crate;
//! macOS, where it cannot list or restore, has its own implementation.

pub use imp::*;
use std::path::PathBuf;
use trash::TrashItem;

/// Items of these original paths, the most recently deleted of each.
pub fn find(paths: &[PathBuf]) -> Result<Vec<TrashItem>, String> {
    let items = list()?;
    Ok(paths
        .iter()
        .filter_map(|p| items.iter().filter(|i| crate::util::paths_equal(&i.original_path(), p)).max_by_key(|i| i.time_deleted).cloned())
        .collect())
}

#[cfg(not(target_os = "macos"))]
mod imp {
    use std::path::PathBuf;
    use trash::{os_limited, TrashItem, TrashItemSize};

    pub fn delete_all(paths: &[PathBuf]) -> Result<(), String> {
        trash::delete_all(paths).map_err(|e| e.to_string())
    }

    pub fn list() -> Result<Vec<TrashItem>, String> {
        os_limited::list().map_err(|e| e.to_string())
    }

    pub fn restore_all(items: Vec<TrashItem>) -> Result<(), String> {
        os_limited::restore_all(items).map_err(|e| e.to_string())
    }

    pub fn purge_all(items: Vec<TrashItem>) -> Result<(), String> {
        os_limited::purge_all(items).map_err(|e| e.to_string())
    }

    /// (folder, size in bytes of a file).
    pub fn metadata(item: &TrashItem) -> (bool, u64) {
        match os_limited::metadata(item).map(|m| m.size) {
            Ok(TrashItemSize::Entries(_)) => (true, 0),
            Ok(TrashItemSize::Bytes(b)) => (false, b),
            Err(_) => (false, 0),
        }
    }
}

/// Items are moved by the system (`NSFileManager`), which finds the Trash of
/// each volume and a free name. macOS does not say where an item came from:
/// a journal remembers it for ours, and the Finder's own records
/// (`.DS_Store`) are read for the others.
#[cfg(target_os = "macos")]
mod imp {
    use objc2::rc::autoreleasepool;
    use objc2_foundation::{NSFileManager, NSString, NSURL};
    use parking_lot::Mutex;
    use serde::{Deserialize, Serialize};
    use std::collections::HashMap;
    use std::os::unix::fs::MetadataExt;
    use std::path::{Path, PathBuf};
    use trash::TrashItem;

    #[derive(Clone, Serialize, Deserialize)]
    struct Record {
        original: PathBuf,
        time: i64,
    }

    type Journal = HashMap<PathBuf, Record>;

    static LOCK: Mutex<()> = Mutex::new(());

    fn journal_path() -> Option<PathBuf> {
        Some(dirs::data_local_dir()?.join("FileExplorerNext").join("trash.json"))
    }

    fn read_journal() -> Journal {
        journal_path().and_then(|p| std::fs::read(p).ok()).and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
    }

    fn write_journal(j: &Journal) {
        if let (Some(p), Ok(b)) = (journal_path(), serde_json::to_vec(j)) {
            if let Some(d) = p.parent() {
                let _ = std::fs::create_dir_all(d);
            }
            let tmp = p.with_extension("tmp");
            if std::fs::write(&tmp, b).is_ok() {
                let _ = std::fs::rename(tmp, p);
            }
        }
    }

    pub fn delete_all(paths: &[PathBuf]) -> Result<(), String> {
        let _l = LOCK.lock();
        let mut journal = read_journal();
        let mut errors = Vec::new();
        for p in paths {
            let moved = autoreleasepool(|_| {
                let url = NSURL::fileURLWithPath(&NSString::from_str(&p.to_string_lossy()));
                let mut out = None;
                NSFileManager::defaultManager()
                    .trashItemAtURL_resultingItemURL_error(&url, Some(&mut out))
                    .map(|()| out.and_then(|u| u.path()).map(|s| PathBuf::from(s.to_string())))
                    .map_err(|e| e.localizedDescription().to_string())
            });
            match moved {
                Ok(Some(to)) => {
                    journal.insert(to, Record { original: p.clone(), time: crate::util::now_unix() });
                }
                Ok(None) => {}
                Err(e) => errors.push(e),
            }
        }
        write_journal(&journal);
        if errors.is_empty() {
            Ok(())
        } else {
            errors.truncate(30);
            Err(errors.join("\n"))
        }
    }

    /// Trash folders of the user, with the root of their volume.
    fn bins() -> Vec<(PathBuf, PathBuf)> {
        let mut v = Vec::new();
        if let Some(h) = dirs::home_dir() {
            let uid = std::fs::metadata(&h).map(|m| m.uid()).unwrap_or(501);
            v.push((h.join(".Trash"), PathBuf::from("/")));
            for d in crate::platform::list_drives() {
                if d.path != Path::new("/") {
                    v.push((d.path.join(".Trashes").join(uid.to_string()), d.path));
                }
            }
        }
        v
    }

    pub fn list() -> Result<Vec<TrashItem>, String> {
        let _l = LOCK.lock();
        let mut journal = read_journal();
        let mut items = Vec::new();
        for (bin, root) in bins() {
            let rd = match std::fs::read_dir(&bin) {
                Ok(rd) => rd,
                Err(e) if e.kind() == std::io::ErrorKind::PermissionDenied && root == Path::new("/") => {
                    return Err(crate::platform::privacy_hint());
                }
                Err(_) => continue,
            };
            let finder = std::fs::read(bin.join(".DS_Store")).map(|b| put_back(&b)).unwrap_or_default();
            for e in rd.flatten() {
                let name = e.file_name();
                if name == ".DS_Store" {
                    continue;
                }
                let path = e.path();
                let (original, time) = match (journal.get(&path), finder.get(&*name.to_string_lossy())) {
                    (Some(r), _) => (r.original.clone(), r.time),
                    (None, Some(p)) => (root.join(p), e.metadata().map(|m| m.ctime()).unwrap_or(0)),
                    // Unknown origin: restored to the desktop.
                    (None, None) => (dirs::desktop_dir().unwrap_or_default().join(&name), e.metadata().map(|m| m.ctime()).unwrap_or(0)),
                };
                items.push(TrashItem {
                    id: path.into_os_string(),
                    name: original.file_name().unwrap_or(&name).to_os_string(),
                    original_parent: original.parent().map(Path::to_path_buf).unwrap_or_default(),
                    time_deleted: time,
                });
            }
        }
        let before = journal.len();
        journal.retain(|p, _| std::fs::symlink_metadata(p).is_ok());
        if journal.len() != before {
            write_journal(&journal);
        }
        Ok(items)
    }

    pub fn restore_all(items: Vec<TrashItem>) -> Result<(), String> {
        let mut errors = Vec::new();
        for it in items {
            let to = it.original_path();
            if std::fs::symlink_metadata(&to).is_ok() {
                errors.push(format!("{} \"{}\"", crate::i18n::t("The destination already has a file named"), it.name.to_string_lossy()));
                continue;
            }
            let res = std::fs::create_dir_all(&it.original_parent).and_then(|()| std::fs::rename(&it.id, &to));
            if let Err(e) = res {
                errors.push(format!("{}: {e}", it.name.to_string_lossy()));
            }
        }
        if errors.is_empty() {
            Ok(())
        } else {
            Err(errors.join("\n"))
        }
    }

    pub fn purge_all(items: Vec<TrashItem>) -> Result<(), String> {
        let paths: Vec<PathBuf> = items.into_iter().map(|i| i.id.into()).collect();
        let errors = crate::fs::fastdel::remove_all(&paths, &std::sync::atomic::AtomicBool::new(false), &|_| {});
        if errors.is_empty() {
            Ok(())
        } else {
            Err(errors.join("\n"))
        }
    }

    pub fn metadata(item: &TrashItem) -> (bool, u64) {
        match std::fs::symlink_metadata(&item.id) {
            Ok(m) if m.is_dir() => (true, 0),
            Ok(m) => (false, m.len()),
            Err(_) => (false, 0),
        }
    }

    fn put_back(ds: &[u8]) -> HashMap<String, PathBuf> {
        super::put_back(ds)
    }
}

/// "Put Back" records of the Finder in the Trash's `.DS_Store`: name in the
/// Trash -> original path relative to the volume. Each record is
/// `length, name (UTF-16BE), code, 'ustr', length, text (UTF-16BE)`, with the
/// codes `ptbL` (folder) and `ptbN` (name).
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn put_back(ds: &[u8]) -> std::collections::HashMap<String, PathBuf> {
    let be32 = |i: usize| ds.get(i..i + 4).map(|b| u32::from_be_bytes([b[0], b[1], b[2], b[3]]) as usize);
    let utf16 = |i: usize, n: usize| -> Option<String> {
        let b = ds.get(i..i.checked_add(n.checked_mul(2)?)?)?;
        String::from_utf16(&b.as_chunks::<2>().0.iter().map(|c| u16::from_be_bytes([c[0], c[1]])).collect::<Vec<_>>()).ok()
    };
    let mut folders = std::collections::HashMap::new();
    let mut names = std::collections::HashMap::new();
    for i in memchr::memmem::find_iter(ds, b"ptb") {
        let is_folder = match ds.get(i + 3..i + 8) {
            Some(b"Lustr") => true,
            Some(b"Nustr") => false,
            _ => continue,
        };
        // The name ends right before the code: find the length that fits.
        let name = (1..=255usize).find_map(|n| {
            let start = i.checked_sub(2 * n)?;
            (be32(start.checked_sub(4)?)? == n).then(|| utf16(start, n)).flatten()
        });
        let value = be32(i + 8).filter(|n| *n <= 4096).and_then(|n| utf16(i + 12, n));
        if let (Some(name), Some(value)) = (name, value) {
            if is_folder { &mut folders } else { &mut names }.insert(name, value);
        }
    }
    folders
        .into_iter()
        .map(|(k, dir)| {
            let name = names.get(&k).unwrap_or(&k);
            let p = PathBuf::from(dir.trim_start_matches('/')).join(name);
            (k, p)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finder_put_back_records() {
        let mut b = b"\0\0\0\x01Bud1....".to_vec();
        let mut rec = |name: &str, code: &[u8], value: &str| {
            for (s, tag) in [(name, code), (value, b"")] {
                let u: Vec<u16> = s.encode_utf16().collect();
                b.extend((u.len() as u32).to_be_bytes());
                b.extend(u.iter().flat_map(|c| c.to_be_bytes()));
                b.extend(tag);
            }
        };
        rec("photo 2.jpg", b"ptbLustr", "Users/me/Été/");
        rec("photo 2.jpg", b"ptbNustr", "photo.jpg");
        rec("doc", b"ptbLustr", "Users/me/Documents/");
        let r = put_back(&b);
        assert_eq!(r["photo 2.jpg"], PathBuf::from("Users/me/Été/photo.jpg"));
        assert_eq!(r["doc"], PathBuf::from("Users/me/Documents/doc"));
        assert_eq!(r.len(), 2);
        assert!(put_back(b"ptbLustr").is_empty());
    }

    /// Real Trash (macOS runner).
    #[cfg(target_os = "macos")]
    #[test]
    fn trash_round_trip() {
        let d = dirs::home_dir().unwrap().join(format!("fen-trash-{}", std::process::id()));
        std::fs::create_dir_all(d.join("folder/sub")).unwrap();
        std::fs::write(d.join("a é.txt"), b"hello").unwrap();
        let paths = [d.join("a é.txt"), d.join("folder")];
        delete_all(&paths).unwrap();
        assert!(!paths[0].exists() && !paths[1].exists());
        let found = find(&paths).unwrap();
        assert_eq!(found.len(), 2);
        assert_eq!(metadata(&found[0]), (false, 5));
        assert_eq!(metadata(&found[1]), (true, 0));
        restore_all(found).unwrap();
        assert_eq!(std::fs::read(&paths[0]).unwrap(), b"hello");
        assert!(paths[1].join("sub").is_dir());
        delete_all(&paths).unwrap();
        let found = find(&paths).unwrap();
        purge_all(found.clone()).unwrap();
        assert!(found.iter().all(|i| !std::path::Path::new(&i.id).exists()));
        assert!(find(&paths).unwrap().is_empty());
        let _ = std::fs::remove_dir_all(&d);
    }
}
