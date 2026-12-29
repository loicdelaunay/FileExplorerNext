//! Auto-update from the GitHub releases of the project.
//!
//! * Checks `api.github.com/repos/<REPO>/releases` (at startup, at most every
//!   few hours, and on demand from Options) for a version newer than this
//!   build (`CARGO_PKG_VERSION`), and looks for this system's file in it.
//! * Installing downloads that file next to the program, verifies its
//!   SHA-256 against the `<file>.sha256` asset, replaces the program and
//!   restarts:
//!   - Windows: `FileExplorerNext.exe` → `.old`, `.new` →
//!     `FileExplorerNext.exe` (a running exe can be renamed, not overwritten);
//!   - macOS: the zipped application is unpacked and checked next to the
//!     current one, which is then swapped with it;
//!   - Linux: the binary of the archive replaces the current one. A version
//!     installed by a package is left to the package.
//!
//!   What was replaced is removed at the next start.
//!
//! HTTPS uses rustls with the operating system's certificate store, and the
//! `HTTPS_PROXY` environment variable when set.

use crate::i18n::t;
use parking_lot::Mutex;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::Duration;

/// GitHub repository the releases come from.
pub const REPO: &str = "loicdelaunay/FileExplorerNext";
/// Runs the program without opening anything: does it start here?
pub const ARG_CHECK: &str = "--check";
/// Work folder, next to the program (the swap is then a rename).
const STAGE_DIR: &str = ".FileExplorerNext-update";
/// Minimum delay between two automatic checks.
pub const AUTO_CHECK_INTERVAL: i64 = 6 * 3600;

#[derive(Clone, Debug, PartialEq)]
pub struct Release {
    pub version: String,
    pub tag: String,
    pub name: String,
    pub notes: String,
    pub page_url: String,
    pub exe_url: Option<String>,
    pub exe_size: u64,
    pub sha_url: Option<String>,
    pub prerelease: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum State {
    Idle,
    Checking { manual: bool },
    UpToDate,
    Available { release: Release, manual: bool },
    Downloading { release: Release, done: u64, total: u64 },
    /// Installed: restart with this exe.
    Ready { exe: PathBuf, version: String },
    Error(String),
}

fn state_cell() -> &'static Mutex<State> {
    static S: OnceLock<Mutex<State>> = OnceLock::new();
    S.get_or_init(|| Mutex::new(State::Idle))
}

pub fn state() -> State {
    state_cell().lock().clone()
}

fn set_state(s: State) {
    *state_cell().lock() = s;
    crate::events::request_repaint();
}

/// Forget an "available" / "up to date" / error notice (the dialog was closed).
pub fn dismiss() {
    let mut s = state_cell().lock();
    if matches!(*s, State::Available { .. } | State::UpToDate | State::Error(_)) {
        *s = State::Idle;
    }
}

/// Version of this build. `FEN_UPDATE_FROM=0.0.1` pretends to be another
/// version (to try the update flow).
pub fn current_version() -> &'static str {
    static V: OnceLock<String> = OnceLock::new();
    V.get_or_init(|| std::env::var("FEN_UPDATE_FROM").unwrap_or_else(|_| env!("CARGO_PKG_VERSION").to_string()))
}

/// Files of a release for a system (`std::env::consts` names), the best one
/// first. The Windows and universal macOS names never change: the versions
/// already installed look for them.
fn asset_names(os: &str, arch: &str) -> Vec<String> {
    match (os, arch) {
        ("windows", _) => vec!["FileExplorerNext.exe".into()],
        ("macos", "aarch64") => vec!["FileExplorerNext-macos-apple-silicon.zip".into(), "FileExplorerNext-macos-universal.zip".into()],
        ("macos", _) => vec!["FileExplorerNext-macos-universal.zip".into()],
        _ => vec![format!("FileExplorerNext-{os}-{arch}.tar.gz")],
    }
}

/// Can this copy of the program replace itself?
pub fn can_install() -> bool {
    install_blocker().is_none()
}

/// Why this copy cannot replace itself, to be shown to the user.
pub fn install_blocker() -> Option<&'static str> {
    static ALLOWED: OnceLock<bool> = OnceLock::new();
    let allowed = *ALLOWED.get_or_init(|| std::env::current_exe().is_ok_and(|exe| replaceable(&exe, std::env::consts::OS)));
    if allowed {
        None
    } else if cfg!(target_os = "macos") {
        Some(t("The application runs from a disk image or a protected folder. Move it to the Applications folder, open it from there, then update."))
    } else {
        Some(t("This version was installed by a package, or in a protected folder: install the new package from GitHub."))
    }
}

fn replaceable(exe: &Path, os: &str) -> bool {
    match os {
        "windows" => true, // the error of the installation says why
        // Opened from the downloads, an application runs from a read-only copy.
        "macos" => bundle_of(exe).is_some_and(|b| !b.components().any(|c| c.as_os_str() == "AppTranslocation") && b.parent().is_some_and(can_write)),
        _ => {
            let packaged = exe.starts_with("/usr") && !exe.starts_with("/usr/local");
            !packaged && exe.parent().is_some_and(can_write)
        }
    }
}

/// Can files be created in this folder?
fn can_write(dir: &Path) -> bool {
    let probe = dir.join(format!("{STAGE_DIR}-{}", std::process::id()));
    let ok = std::fs::File::create(&probe).is_ok();
    let _ = std::fs::remove_file(&probe);
    ok
}

/// `X.app` of the program `X.app/Contents/MacOS/program`.
fn bundle_of(exe: &Path) -> Option<PathBuf> {
    let macos = exe.parent()?;
    let contents = macos.parent()?;
    let app = contents.parent()?;
    (macos.file_name()? == "MacOS" && contents.file_name()? == "Contents" && app.extension()? == "app").then(|| app.to_path_buf())
}

/// "v1.2.3" / "1.2.3-beta" → (1, 2, 3).
pub fn parse_version(s: &str) -> Option<(u64, u64, u64)> {
    let s = s.trim().trim_start_matches(['v', 'V']);
    let core = s.split(['-', '+']).next()?;
    let mut it = core.split('.');
    let a = it.next()?.parse().ok()?;
    let b = it.next().unwrap_or("0").parse().ok()?;
    let c = it.next().unwrap_or("0").parse().ok()?;
    Some((a, b, c))
}

fn agent() -> ureq::Agent {
    let tls = ureq::tls::TlsConfig::builder()
        .root_certs(ureq::tls::RootCerts::PlatformVerifier)
        .build();
    ureq::Agent::config_builder()
        .tls_config(tls)
        .timeout_global(Some(Duration::from_secs(600)))
        .timeout_connect(Some(Duration::from_secs(15)))
        .user_agent(format!("FileExplorerNext/{} (updater)", current_version()))
        .build()
        .into()
}

/// Picks the newest release above `current` from the GitHub API answer, with
/// the links to its file: the first one it has among `names`.
pub fn pick_release(json: &str, current: &str, include_pre: bool, names: &[String]) -> Result<Option<Release>, String> {
    let v: serde_json::Value = serde_json::from_str(json).map_err(|e| e.to_string())?;
    let list = v.as_array().ok_or_else(|| "unexpected answer from GitHub".to_string())?;
    let cur = parse_version(current).unwrap_or((0, 0, 0));
    let mut best: Option<((u64, u64, u64), Release)> = None;
    for r in list {
        if r["draft"].as_bool().unwrap_or(false) {
            continue;
        }
        let pre = r["prerelease"].as_bool().unwrap_or(false);
        if pre && !include_pre {
            continue;
        }
        let tag = r["tag_name"].as_str().unwrap_or_default();
        let Some(ver) = parse_version(tag) else { continue };
        if ver <= cur || best.as_ref().is_some_and(|(b, _)| *b >= ver) {
            continue;
        }
        let assets = r["assets"].as_array().cloned().unwrap_or_default();
        let find = |name: &str| {
            assets
                .iter()
                .find(|a| a["name"].as_str() == Some(name))
                .map(|a| (a["browser_download_url"].as_str().unwrap_or_default().to_string(), a["size"].as_u64().unwrap_or(0)))
        };
        let (exe, sha) = names.iter().find_map(|n| Some((find(n)?, find(&format!("{n}.sha256"))))).unzip();
        let sha = sha.flatten();
        best = Some((
            ver,
            Release {
                version: format!("{}.{}.{}", ver.0, ver.1, ver.2),
                tag: tag.to_string(),
                name: r["name"].as_str().filter(|n| !n.is_empty()).unwrap_or(tag).to_string(),
                notes: r["body"].as_str().unwrap_or_default().to_string(),
                page_url: r["html_url"].as_str().unwrap_or_default().to_string(),
                exe_size: exe.as_ref().map(|e| e.1).unwrap_or(0),
                exe_url: exe.map(|e| e.0),
                sha_url: sha.map(|s| s.0),
                prerelease: pre,
            },
        ));
    }
    Ok(best.map(|(_, r)| r))
}

fn this_asset() -> Vec<String> {
    asset_names(std::env::consts::OS, std::env::consts::ARCH)
}

/// Checks GitHub in the background. `manual` shows "up to date" / errors;
/// automatic checks stay silent unless an update is found.
pub fn check(manual: bool, include_pre: bool, delay: Duration) {
    {
        let mut s = state_cell().lock();
        if matches!(*s, State::Checking { .. } | State::Downloading { .. } | State::Ready { .. }) {
            return;
        }
        *s = State::Checking { manual };
    }
    crate::events::request_repaint();
    std::thread::Builder::new()
        .name("update-check".into())
        .spawn(move || {
            std::thread::sleep(delay);
            let url = format!("https://api.github.com/repos/{REPO}/releases?per_page=30");
            let res = agent()
                .get(&url)
                .header("Accept", "application/vnd.github+json")
                .call()
                .map_err(|e| e.to_string())
                .and_then(|mut r| r.body_mut().read_to_string().map_err(|e| e.to_string()))
                .and_then(|body| pick_release(&body, current_version(), include_pre, &this_asset()));
            set_state(match res {
                Ok(Some(release)) => State::Available { release, manual },
                Ok(None) if manual => State::UpToDate,
                Ok(None) => State::Idle,
                Err(e) if manual => State::Error(format!("{}: {e}", t("Could not check for updates"))),
                Err(_) => State::Idle,
            });
        })
        .ok();
}

/// Downloads, verifies and installs `release`, then reports `Ready`.
pub fn install(release: Release) {
    if !can_install() {
        return;
    }
    {
        let mut s = state_cell().lock();
        if matches!(*s, State::Downloading { .. } | State::Ready { .. }) {
            return;
        }
        *s = State::Downloading { release: release.clone(), done: 0, total: release.exe_size };
    }
    crate::events::request_repaint();
    std::thread::Builder::new()
        .name("update-install".into())
        .spawn(move || {
            let r = download_and_install(&release);
            set_state(match r {
                Ok(exe) => State::Ready { exe, version: release.version.clone() },
                Err(e) => State::Error(format!("{}: {e}", t("The update failed"))),
            });
        })
        .ok();
}

fn sha256_hex(path: &Path) -> std::io::Result<String> {
    use sha2::Digest;
    let mut f = std::fs::File::open(path)?;
    let mut h = sha2::Sha256::new();
    let mut buf = vec![0u8; 1 << 20];
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    Ok(h.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

/// Returns the program to restart.
fn download_and_install(release: &Release) -> Result<PathBuf, String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    if let Some(why) = install_blocker() {
        return Err(why.to_string());
    }
    if cfg!(windows) {
        let new = exe.with_extension("exe.new");
        let old = exe.with_extension("exe.old");
        // Download next to the exe (same volume, so the swap is a rename).
        download(release, &new)?;
        swap(&exe, &new, &old)?;
        return Ok(exe);
    }
    let bundle = bundle_of(&exe).filter(|_| cfg!(target_os = "macos"));
    let current = bundle.as_deref().unwrap_or(&exe);
    let stage = current.parent().ok_or("no parent folder")?.join(STAGE_DIR);
    let res = in_stage(&stage, |stage| {
        let archive = stage.join("download");
        download(release, &archive)?;
        if bundle.is_some() {
            replace_bundle(&archive, stage, current, &exe)
        } else {
            replace_binary(&archive, stage, current)
        }
    });
    res.map(|()| exe)
}

/// Runs `f` in a new work folder, removed at the end.
fn in_stage(stage: &Path, f: impl FnOnce(&Path) -> Result<(), String>) -> Result<(), String> {
    remove_any(stage);
    std::fs::create_dir_all(stage).map_err(|e| format!("{e} ({})", stage.display()))?;
    let res = f(stage);
    remove_any(stage);
    res
}

/// macOS: replaces the application by the one of the zip.
fn replace_bundle(archive: &Path, stage: &Path, current: &Path, exe: &Path) -> Result<(), String> {
    let dir = stage.join("new");
    run_tool("/usr/bin/ditto", &["-x".as_ref(), "-k".as_ref(), archive.as_os_str(), dir.as_os_str()])?;
    let inside = exe.strip_prefix(current).map_err(|e| e.to_string())?;
    let new = find_bundle(&dir, inside)?;
    run_tool("/usr/bin/codesign", &["--verify".as_ref(), "--deep".as_ref(), "--strict".as_ref(), new.as_os_str()])?;
    starts(&new.join(inside))?;
    swap(current, &new, &old_bundle(current)).map_err(|e| {
        format!("{e}\n{}", t("macOS may have refused it: allow File Explorer Next in System Settings > Privacy & Security > App Management, or replace the application yourself."))
    })
}

/// The application of an unpacked archive, holding the program `inside`.
fn find_bundle(dir: &Path, inside: &Path) -> Result<PathBuf, String> {
    let entries = std::fs::read_dir(dir).map_err(|e| e.to_string())?;
    entries
        .flatten()
        .map(|e| e.path())
        .find(|p| p.extension().is_some_and(|x| x == "app") && p.join(inside).is_file())
        .ok_or_else(|| t("the downloaded file does not contain the application").to_string())
}

/// The replaced application, hidden, until the next start.
fn old_bundle(current: &Path) -> PathBuf {
    current.with_file_name(format!(".{}.old", crate::util::file_name_of(current)))
}

/// Linux: replaces the program by the one of the archive, at once (the
/// running one keeps its file).
fn replace_binary(archive: &Path, stage: &Path, current: &Path) -> Result<(), String> {
    let new = stage.join("program");
    unpack_binary(archive, &new)?;
    starts(&new)?;
    std::fs::rename(&new, current).map_err(|e| e.to_string())
}

/// Writes the program found in a `.tar.gz` to `to`.
fn unpack_binary(archive: &Path, to: &Path) -> Result<(), String> {
    let file = std::fs::File::open(archive).map_err(|e| e.to_string())?;
    let mut tar = tar::Archive::new(flate2::read::GzDecoder::new(std::io::BufReader::new(file)));
    for entry in tar.entries().map_err(|e| e.to_string())? {
        let mut entry = entry.map_err(|e| e.to_string())?;
        let found = entry.header().entry_type().is_file() && entry.path().is_ok_and(|p| p.file_name().is_some_and(|n| n == "FileExplorerNext"));
        if !found {
            continue;
        }
        let mut out = std::fs::File::create(to).map_err(|e| e.to_string())?;
        std::io::copy(&mut entry, &mut out).map_err(|e| e.to_string())?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            out.set_permissions(std::fs::Permissions::from_mode(0o755)).map_err(|e| e.to_string())?;
        }
        return out.sync_all().map_err(|e| e.to_string());
    }
    Err(t("the downloaded file does not contain the application").to_string())
}

fn run_tool(tool: &str, args: &[&std::ffi::OsStr]) -> Result<(), String> {
    let out = std::process::Command::new(tool).args(args).output().map_err(|e| format!("{tool}: {e}"))?;
    if out.status.success() {
        Ok(())
    } else {
        Err(format!("{tool}: {}", String::from_utf8_lossy(&out.stderr).trim()))
    }
}

/// Does this program start on this system (libraries, signature)?
fn starts(exe: &Path) -> Result<(), String> {
    use std::process::{Command, Stdio};
    let failed = |why: String| format!("{} {why}", t("the new version does not start on this system:"));
    let mut child = Command::new(exe)
        .arg(ARG_CHECK)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| failed(e.to_string()))?;
    let deadline = std::time::Instant::now() + Duration::from_secs(60);
    loop {
        match child.try_wait().map_err(|e| failed(e.to_string()))? {
            Some(status) if status.success() => return Ok(()),
            Some(status) => {
                let mut err = String::new();
                if let Some(mut e) = child.stderr.take() {
                    let _ = e.read_to_string(&mut err);
                }
                let err = err.trim();
                return Err(failed(if err.is_empty() { status.to_string() } else { err.to_string() }));
            }
            None if std::time::Instant::now() > deadline => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(failed("60 s".into()));
            }
            None => std::thread::sleep(Duration::from_millis(50)),
        }
    }
}

/// Downloads with the progress shown in the dialog.
fn download(release: &Release, dest: &Path) -> Result<(), String> {
    download_verified(release, dest, |done, total| {
        if let State::Downloading { done: d, total: tt, .. } = &mut *state_cell().lock() {
            *d = done;
            *tt = total;
        }
        crate::events::request_repaint();
    })
}

/// Downloads the release's file to `dest` and checks its SHA-256 against the
/// release's checksum file (the file is deleted if it doesn't match).
fn download_verified(release: &Release, dest: &Path, mut progress: impl FnMut(u64, u64)) -> Result<(), String> {
    let exe_url = release.exe_url.as_deref().ok_or_else(|| t("This release has no file for this system").to_string())?;
    let sha_url = release.sha_url.as_deref().ok_or_else(|| t("This release has no SHA-256 checksum").to_string())?;
    let agent = agent();
    // Expected checksum ("<hex>  FileExplorerNext.exe").
    let sha_text = agent
        .get(sha_url)
        .call()
        .map_err(|e| e.to_string())?
        .body_mut()
        .read_to_string()
        .map_err(|e| e.to_string())?;
    let expected = sha_text
        .split_whitespace()
        .next()
        .filter(|h| h.len() == 64 && h.chars().all(|c| c.is_ascii_hexdigit()))
        .ok_or_else(|| t("Invalid checksum file").to_string())?
        .to_ascii_lowercase();

    let mut resp = agent.get(exe_url).call().map_err(|e| e.to_string())?;
    let total = resp
        .headers()
        .get("content-length")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.parse().ok())
        .unwrap_or(release.exe_size);
    let mut out = std::fs::File::create(dest).map_err(|e| format!("{} ({})", e, dest.display()))?;
    let mut reader = resp.body_mut().with_config().limit(1 << 30).reader();
    let mut buf = vec![0u8; 256 * 1024];
    let mut done = 0u64;
    loop {
        let n = reader.read(&mut buf).map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        out.write_all(&buf[..n]).map_err(|e| e.to_string())?;
        done += n as u64;
        progress(done, total);
    }
    out.sync_all().map_err(|e| e.to_string())?;
    drop(out);
    let actual = sha256_hex(dest).map_err(|e| e.to_string())?;
    if actual != expected {
        let _ = std::fs::remove_file(dest);
        return Err(t("the downloaded file is corrupted (SHA-256 mismatch)").to_string());
    }
    Ok(())
}

fn remove_any(p: &Path) {
    let _ = match std::fs::symlink_metadata(p) {
        Ok(m) if m.is_dir() => std::fs::remove_dir_all(p),
        Ok(_) => std::fs::remove_file(p),
        Err(_) => return,
    };
}

/// Replaces `exe` (a file, or an application folder) by `new`, keeping the
/// previous one as `old` (a running exe can be renamed on Windows, not
/// overwritten). Rolls back on failure.
fn swap(exe: &Path, new: &Path, old: &Path) -> Result<(), String> {
    remove_any(old);
    std::fs::rename(exe, old).map_err(|e| e.to_string())?;
    if let Err(e) = std::fs::rename(new, exe) {
        let _ = std::fs::rename(old, exe);
        return Err(e.to_string());
    }
    Ok(())
}

/// Removes what a previous update left behind (the replaced program).
pub fn cleanup() {
    #[cfg(unix)]
    if let Ok(exe) = std::env::current_exe() {
        let bundle = bundle_of(&exe).filter(|_| cfg!(target_os = "macos"));
        let current = bundle.as_deref().unwrap_or(&exe);
        let updated = std::env::args().any(|a| a == crate::instance::ARG_RESTART);
        let mut left = vec![current.with_file_name(STAGE_DIR)];
        left.extend(bundle.as_deref().map(old_bundle));
        // Not the files of an update being installed by another window.
        left.retain(|p| {
            let age = std::fs::symlink_metadata(p).and_then(|m| m.modified()).ok().and_then(|m| m.elapsed().ok());
            age.is_some_and(|a| updated || a > Duration::from_secs(24 * 3600))
        });
        if !left.is_empty() {
            std::thread::spawn(move || {
                // The replaced program may still be exiting.
                std::thread::sleep(Duration::from_secs(5));
                left.iter().for_each(|p| remove_any(p));
            });
        }
    }
    #[cfg(windows)]
    if let Ok(exe) = std::env::current_exe() {
        for ext in ["exe.old", "exe.new"] {
            let p = exe.with_extension(ext);
            if p.exists() {
                // The old process may still be exiting: retry for a moment.
                std::thread::spawn(move || {
                    for _ in 0..20 {
                        if std::fs::remove_file(&p).is_ok() || !p.exists() {
                            break;
                        }
                        std::thread::sleep(Duration::from_millis(500));
                    }
                });
            }
        }
    }
}

/// Starts the updated exe (the caller then closes this window).
pub fn restart(exe: &Path) -> Result<(), String> {
    if let Some(bundle) = bundle_of(exe).filter(|_| cfg!(target_os = "macos")) {
        // Through the system, as when it is opened from the Finder.
        return run_tool("/usr/bin/open", &["-n".as_ref(), bundle.as_os_str(), "--args".as_ref(), crate::instance::ARG_RESTART.as_ref()]);
    }
    // The old process (still there for a moment) must not get the launch;
    // the new one becomes the resident instance.
    std::process::Command::new(exe)
        .arg(crate::instance::ARG_RESTART)
        .spawn()
        .map(|_| ())
        .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    const JSON: &str = r#"[
      {"tag_name":"v0.3.0","name":"Draft","draft":true,"prerelease":false,"body":"","html_url":"","assets":[]},
      {"tag_name":"v0.2.1","name":"","draft":false,"prerelease":true,"body":"pre","html_url":"https://x/0.2.1",
       "assets":[{"name":"FileExplorerNext.exe","size":10,"browser_download_url":"https://x/exe"},
                 {"name":"FileExplorerNext-macos-universal.zip","size":20,"browser_download_url":"https://x/mac"},
                 {"name":"FileExplorerNext-macos-universal.zip.sha256","size":1,"browser_download_url":"https://x/macsha"},
                 {"name":"FileExplorerNext-macos-universal.dmg","size":21,"browser_download_url":"https://x/dmg"},
                 {"name":"FileExplorerNext-linux-x86_64.tar.gz","size":30,"browser_download_url":"https://x/linux"},
                 {"name":"FileExplorerNext-linux-x86_64.tar.gz.sha256","size":1,"browser_download_url":"https://x/linuxsha"},
                 {"name":"FileExplorerNext.exe.sha256","size":1,"browser_download_url":"https://x/sha"}]},
      {"tag_name":"v0.2.0","name":"File Explorer Next 0.2.0","draft":false,"prerelease":false,"body":"notes","html_url":"https://x/0.2.0",
       "assets":[{"name":"FileExplorerNext.exe","size":12,"browser_download_url":"https://x/exe2"}]},
      {"tag_name":"v0.1.0","name":"","draft":false,"prerelease":false,"body":"","html_url":"","assets":[]}
    ]"#;

    /// Real request to GitHub (network): `cargo test live_github -- --ignored`.
    #[test]
    #[ignore]
    fn live_github() {
        let url = format!("https://api.github.com/repos/{REPO}/releases?per_page=30");
        let body = agent()
            .get(&url)
            .header("Accept", "application/vnd.github+json")
            .call()
            .expect("request")
            .body_mut()
            .read_to_string()
            .expect("body");
        let r = pick_release(&body, "0.0.0", true, &this_asset()).expect("parse");
        eprintln!("newest release: {r:?}");
    }

    /// Downloads the real release exe and checks its SHA-256 (network):
    /// `cargo test live_download -- --ignored`.
    #[test]
    #[ignore]
    fn live_download() {
        let body = agent()
            .get(&format!("https://api.github.com/repos/{REPO}/releases?per_page=30"))
            .call()
            .unwrap()
            .body_mut()
            .read_to_string()
            .unwrap();
        let r = pick_release(&body, "0.0.0", true, &asset_names("windows", "")).unwrap().expect("a release");
        let d = std::env::temp_dir().join(format!("fen-upd-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let dest = d.join("FileExplorerNext.exe.new");
        let mut last = 0;
        download_verified(&r, &dest, |done, _| last = done).expect("verified download");
        assert_eq!(std::fs::metadata(&dest).unwrap().len(), last);
        // A wrong checksum is detected and the file removed.
        let mut bad = r.clone();
        bad.sha_url = bad.exe_url.clone(); // "checksum" = the exe itself: invalid
        assert!(download_verified(&bad, &dest, |_, _| {}).is_err());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn swap_and_rollback() {
        let d = std::env::temp_dir().join(format!("fen-swap-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let (exe, new, old) = (d.join("a.exe"), d.join("a.exe.new"), d.join("a.exe.old"));
        std::fs::write(&exe, b"v1").unwrap();
        std::fs::write(&new, b"v2").unwrap();
        swap(&exe, &new, &old).unwrap();
        assert_eq!(std::fs::read(&exe).unwrap(), b"v2");
        assert_eq!(std::fs::read(&old).unwrap(), b"v1");
        // Missing new file: the original is put back.
        std::fs::write(&exe, b"v2").unwrap();
        assert!(swap(&exe, &d.join("missing"), &old).is_err());
        assert_eq!(std::fs::read(&exe).unwrap(), b"v2");
        let _ = std::fs::remove_dir_all(&d);
    }

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("fen-upd-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn asset_of_each_system() {
        let pick = |os: &str, arch: &str| pick_release(JSON, "0.1.0", true, &asset_names(os, arch)).unwrap().unwrap();
        for (os, url, sha, size) in [("windows", "exe", "sha", 10), ("macos", "mac", "macsha", 20), ("linux", "linux", "linuxsha", 30)] {
            let r = pick(os, "x86_64");
            assert_eq!(r.exe_url.unwrap(), format!("https://x/{url}"));
            assert_eq!(r.sha_url.unwrap(), format!("https://x/{sha}"));
            assert_eq!(r.exe_size, size);
        }
        // One application for both Mac processors; nothing for others.
        assert_eq!(pick("macos", "aarch64").exe_url.as_deref(), Some("https://x/mac"));
        // Its own one where there is one.
        let with_own = JSON.replace("FileExplorerNext-macos-universal.dmg", "FileExplorerNext-macos-apple-silicon.zip");
        let of = |arch: &str| pick_release(&with_own, "0.1.0", true, &asset_names("macos", arch)).unwrap().unwrap().exe_url.unwrap();
        assert_eq!((of("aarch64").as_str(), of("x86_64").as_str()), ("https://x/dmg", "https://x/mac"));
        assert_eq!(pick("linux", "aarch64").exe_url, None);
    }

    #[test]
    fn places_that_cannot_be_updated() {
        let d = tmp("places");
        let exe = d.join("File Explorer Next.app/Contents/MacOS/FileExplorerNext");
        assert_eq!(bundle_of(&exe), Some(d.join("File Explorer Next.app")));
        assert_eq!(bundle_of(Path::new("/usr/local/bin/FileExplorerNext")), None);
        assert!(replaceable(&exe, "macos"));
        assert!(!replaceable(Path::new("/Volumes/no such image/X.app/Contents/MacOS/X"), "macos"));
        let moved = d.join("AppTranslocation/1/d");
        std::fs::create_dir_all(&moved).unwrap();
        assert!(!replaceable(&moved.join("X.app/Contents/MacOS/X"), "macos"));
        assert!(!replaceable(&d.join("target/debug/FileExplorerNext"), "macos"), "not an application");
        assert!(replaceable(&d.join("FileExplorerNext"), "linux"));
        assert!(!replaceable(Path::new("/usr/bin/file-explorer-next"), "linux"));
        assert_eq!(std::fs::read_dir(&d).unwrap().count(), 1, "the probe is removed");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn swap_of_an_application_folder() {
        let d = tmp("bundle");
        let app = |at: &Path, version: &str| {
            std::fs::create_dir_all(at.join("Contents/MacOS")).unwrap();
            std::fs::write(at.join("Contents/MacOS/FileExplorerNext"), version).unwrap();
        };
        let inside = Path::new("Contents/MacOS/FileExplorerNext");
        let version = |at: &Path| std::fs::read_to_string(at.join(inside)).unwrap();
        let current = d.join("File Explorer Next.app");
        app(&current, "v1");
        std::fs::write(current.join("Contents/only-in-v1"), "").unwrap();
        in_stage(&d.join(STAGE_DIR), |stage| {
            let dir = stage.join("new");
            std::fs::create_dir_all(dir.join("__MACOSX")).unwrap();
            assert!(find_bundle(&dir, inside).is_err());
            app(&dir.join("File Explorer Next.app"), "v2");
            let new = find_bundle(&dir, inside)?;
            swap(&current, &new, &old_bundle(&current))
        })
        .unwrap();
        assert_eq!(version(&current), "v2");
        assert!(!current.join("Contents/only-in-v1").exists());
        assert_eq!(version(&old_bundle(&current)), "v1");
        assert!(!d.join(STAGE_DIR).exists());
        // Failure: the current one is put back, whole; an older `.old` does
        // not prevent anything.
        assert!(swap(&current, &d.join("missing.app"), &old_bundle(&current)).is_err());
        assert_eq!(version(&current), "v2");
        assert!(!old_bundle(&current).exists());
        let _ = std::fs::remove_dir_all(&d);
    }

    /// The whole Linux installation, with a script as the program.
    #[cfg(target_os = "linux")]
    #[test]
    fn binary_from_an_archive() {
        use std::os::unix::fs::PermissionsExt;
        let d = tmp("tar");
        let archive = |script: &str| {
            let file = std::fs::File::create(d.join("a.tar.gz")).unwrap();
            let mut tar = tar::Builder::new(flate2::write::GzEncoder::new(file, flate2::Compression::fast()));
            for (name, body) in [("FileExplorerNext-linux/README.txt", "note"), ("FileExplorerNext-linux/FileExplorerNext", script)] {
                let mut h = tar::Header::new_gnu();
                h.set_size(body.len() as u64);
                h.set_mode(0o644);
                tar.append_data(&mut h, name, body.as_bytes()).unwrap();
            }
            tar.into_inner().unwrap().finish().unwrap();
        };
        let current = d.join("FileExplorerNext");
        std::fs::write(&current, "v1").unwrap();
        let install = || in_stage(&d.join(STAGE_DIR), |stage| replace_binary(&d.join("a.tar.gz"), stage, &current));
        // Does not start here: nothing changes.
        archive("#!/bin/sh\necho 'libfoo.so not found' >&2; exit 127\n");
        assert!(install().unwrap_err().contains("libfoo.so"));
        assert_eq!(std::fs::read(&current).unwrap(), b"v1");
        let good = "#!/bin/sh\n[ \"$1\" = --check ]\n";
        archive(good);
        install().unwrap();
        assert_eq!(std::fs::read_to_string(&current).unwrap(), good);
        assert_eq!(std::fs::metadata(&current).unwrap().permissions().mode() & 0o777, 0o755);
        assert!(!d.join(STAGE_DIR).exists());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn versions() {
        assert_eq!(parse_version("v1.2.3"), Some((1, 2, 3)));
        assert_eq!(parse_version("0.2"), Some((0, 2, 0)));
        assert_eq!(parse_version("v2.0.0-beta.1"), Some((2, 0, 0)));
        assert_eq!(parse_version("nightly"), None);
    }

    #[test]
    fn picks_newest() {
        let exe = &asset_names("windows", "x86_64")[..];
        let r = pick_release(JSON, "0.1.0", true, exe).unwrap().unwrap();
        assert_eq!(r.version, "0.2.1");
        assert!(r.prerelease);
        assert_eq!(r.exe_url.as_deref(), Some("https://x/exe"));
        assert_eq!(r.sha_url.as_deref(), Some("https://x/sha"));
        let r = pick_release(JSON, "0.1.0", false, exe).unwrap().unwrap();
        assert_eq!(r.version, "0.2.0");
        assert_eq!(r.name, "File Explorer Next 0.2.0");
        assert!(r.sha_url.is_none());
        assert!(pick_release(JSON, "0.2.1", true, exe).unwrap().is_none());
        assert!(pick_release("{}", "0.1.0", true, exe).is_err());
    }
}
