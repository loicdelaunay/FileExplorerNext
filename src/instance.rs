//! Single instance and background residency.
//!
//! The first instance listens on a loopback socket (127.0.0.1, random port)
//! and writes `port`, a random token and its pid to a file only the current
//! user can read. A later launch (exe, double-click on a folder, Win+E,
//! "Show in folder" from Chrome) connects, hands over its command line and
//! exits within milliseconds: the resident instance shows its window, warm
//! (caches, index, thumbnails already loaded), and opens what was asked.
//!
//! `--new-process` (new window, updates) bypasses this; `--background`
//! starts hidden (launch at Windows startup).

use std::io::{BufRead, BufReader, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

pub const ARG_NEW_PROCESS: &str = "--new-process";
pub const ARG_BACKGROUND: &str = "--background";
/// Started by the instance that is closing (update, restart): no forwarding,
/// becomes the resident instance in its place.
pub const ARG_RESTART: &str = "--restart";

static SERVING: AtomicBool = AtomicBool::new(false);

/// This process is the resident instance (it can hide instead of quitting).
pub fn is_server() -> bool {
    SERVING.load(Ordering::Relaxed)
}

fn info_path() -> Option<PathBuf> {
    Some(dirs::data_local_dir()?.join("FileExplorerNext").join("instance"))
}

struct Info {
    port: u16,
    token: String,
    pid: u32,
}

fn read_info() -> Option<Info> {
    let text = std::fs::read_to_string(info_path()?).ok()?;
    let mut it = text.lines();
    let port = it.next()?.trim().parse().ok()?;
    let token = it.next()?.trim().to_string();
    let pid = it.next()?.trim().parse().ok()?;
    Some(Info { port, token, pid })
}

/// 128-bit random token (std's per-process random hasher keys + time).
fn new_token() -> String {
    use std::hash::{BuildHasher, Hasher};
    let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
    (0..2)
        .map(|i| {
            let mut h = std::collections::hash_map::RandomState::new().build_hasher();
            h.write_u128(nanos ^ (i as u128) << 64);
            h.write_u32(std::process::id());
            format!("{:016x}", h.finish())
        })
        .collect()
}

/// Hands `args` (without the program name) to the running instance.
/// `activate` false only checks that one is running. Returns true when the
/// resident instance took the request.
pub fn forward(args: &[String], activate: bool) -> bool {
    let Some(info) = read_info() else { return false };
    let addr = SocketAddr::from(([127, 0, 0, 1], info.port));
    let Ok(mut s) = TcpStream::connect_timeout(&addr, Duration::from_millis(300)) else { return false };
    // Short: a stale file could point to a port reused by another program.
    let _ = s.set_read_timeout(Some(Duration::from_millis(1500)));
    let _ = s.set_write_timeout(Some(Duration::from_millis(1500)));
    if activate {
        // We are the foreground process (just launched by the user): let the
        // resident instance bring its window to the front.
        crate::platform::allow_set_foreground(info.pid);
    }
    let args: Vec<String> = args.iter().map(|a| absolute(a)).collect();
    let payload = serde_json::json!({ "token": info.token, "activate": activate, "args": args });
    if writeln!(s, "{payload}").is_err() {
        return false;
    }
    let mut reply = String::new();
    BufReader::new(&s).read_line(&mut reply).is_ok() && reply.trim() == "ok"
}

/// The resident instance has its own current folder: `.` or `docs` are given
/// in full.
fn absolute(arg: &str) -> String {
    let p = std::path::Path::new(arg);
    match std::path::absolute(p) {
        Ok(full) if p.is_relative() && p.exists() => full.to_string_lossy().into_owned(),
        _ => arg.to_string(),
    }
}

/// Becomes the resident instance: listens for later launches.
pub fn serve() {
    let Ok(listener) = TcpListener::bind(("127.0.0.1", 0)) else { return };
    let Ok(port) = listener.local_addr().map(|a| a.port()) else { return };
    let token = new_token();
    let Some(path) = info_path() else { return };
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    if std::fs::write(&path, format!("{port}\n{token}\n{}\n", std::process::id())).is_err() {
        return;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600));
    }
    SERVING.store(true, Ordering::Relaxed);
    std::thread::Builder::new()
        .name("instance".into())
        .spawn(move || {
            for stream in listener.incoming().flatten() {
                handle(stream, &token);
            }
        })
        .ok();
}

fn handle(stream: TcpStream, token: &str) {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(3)));
    let mut line = String::new();
    // A request is one short JSON line.
    if BufReader::new(std::io::Read::take(&stream, 64 * 1024)).read_line(&mut line).is_err() {
        return;
    }
    let Ok(v) = serde_json::from_str::<serde_json::Value>(&line) else { return };
    if v["token"].as_str() != Some(token) {
        return; // not from this user's launcher
    }
    let mut out = &stream;
    let _ = writeln!(out, "ok");
    if v["activate"].as_bool() != Some(true) {
        return;
    }
    let args: Vec<String> = v["args"]
        .as_array()
        .map(|a| a.iter().filter_map(|x| x.as_str().map(str::to_string)).collect())
        .unwrap_or_default();
    // A hidden window gets no frames: show it from here, then the UI thread
    // handles the request (tabs, focus).
    crate::platform::show_main_window();
    crate::events::emit(crate::events::AppEvent::Activate(args));
}

/// Removes the instance file if it is ours (clean exit).
pub fn stop() {
    if !is_server() {
        return;
    }
    if let (Some(info), Some(path)) = (read_info(), info_path()) {
        if info.pid == std::process::id() {
            let _ = std::fs::remove_file(path);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tokens_are_random() {
        let a = new_token();
        let b = new_token();
        assert_eq!(a.len(), 32);
        assert_ne!(a, b);
    }

    #[test]
    fn relative_paths_are_forwarded_in_full() {
        let here = std::env::current_dir().unwrap();
        assert_eq!(PathBuf::from(absolute("src")), here.join("src"));
        assert_eq!(PathBuf::from(absolute(".")), here);
        for same in ["/select,x", "~", "no such file"] {
            assert_eq!(absolute(same), same);
        }
        // Windows adds the drive.
        assert_eq!(PathBuf::from(absolute("/")), here.ancestors().last().unwrap());
    }
}
