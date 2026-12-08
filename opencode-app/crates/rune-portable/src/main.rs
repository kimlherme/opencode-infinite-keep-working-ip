//! One-file Rune: the whole bundle (app, CLI sidecar, Tor, wireproxy) travels inside this exe.
//! The first start unpacks it into a per-version folder in the user's data directory; every
//! start after that only launches the app from there. Nothing is registered and no admin rights
//! are needed, so the exe can live anywhere, like the zip did.
#![windows_subsystem = "windows"]

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// `.zip` on Windows, `.tar.gz` on Linux: both unpack with the system `tar`.
static PAYLOAD: &[u8] = include_bytes!(env!("RUNE_PORTABLE_PAYLOAD"));
const VERSION: &str = env!("RUNE_PORTABLE_VERSION");
const APP: &str = if cfg!(windows) { "opencode-desktop.exe" } else { "opencode-desktop" };
/// The engine sidecar; the app does not start without it beside itself.
const CLI: &str = if cfg!(windows) { "opencode-cli.exe" } else { "opencode-cli" };
/// Written last, so a folder an interrupted first start left half-unpacked is never launched.
const DONE: &str = ".rune-portable-complete";

fn main() {
    if let Err(message) = run() {
        report(&message);
        std::process::exit(1);
    }
}

fn run() -> Result<(), String> {
    let base = data_dir()?.join("rune-opencode-portable");
    let dir = base.join(VERSION);
    if !dir.join(DONE).is_file() {
        unpack(&base, &dir)?;
    }
    Command::new(dir.join(APP))
        .args(std::env::args_os().skip(1))
        .current_dir(std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).map(PathBuf::from).unwrap_or(dir.clone()))
        .spawn()
        .map_err(|e| format!("Could not start {}: {e}", dir.join(APP).display()))?;
    Ok(())
}

// shortcut: older versions' folders are left in place, add a sweep if disk use becomes a complaint.
fn unpack(base: &Path, dir: &Path) -> Result<(), String> {
    std::fs::create_dir_all(base).map_err(|e| format!("Could not create {}: {e}", base.display()))?;
    // One start unpacks at a time: a second click (or a start while Windows Defender still scans the
    // first copy) used to delete the folder the first one had just finished, then fail on its rename
    // with "the directory is not empty" (os error 145).
    let _lock = Lock::take(&base.join(format!("{VERSION}.lock")));
    if dir.join(DONE).is_file() {
        return Ok(());
    }
    let tmp = base.join(format!("{VERSION}.unpacking-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).map_err(|e| format!("Could not create {}: {e}", tmp.display()))?;
    let result = extract(&tmp).and_then(|()| {
        if let Some(missing) = [APP, CLI].into_iter().find(|f| !tmp.join(f).is_file()) {
            return Err(format!("The embedded bundle has no {missing}."));
        }
        std::fs::write(tmp.join(DONE), VERSION).map_err(|e| format!("Could not finish unpacking: {e}"))?;
        replace(dir, &tmp)
    });
    let _ = std::fs::remove_dir_all(&tmp);
    result
}

// A folder without the marker is an interrupted unpack: replace it. Windows can hold its files for
// a moment (a scan, a sidecar still exiting), so deleting it is retried, and a folder that still
// won't go is renamed aside instead, which leaves the name free for the new copy.
fn replace(dir: &Path, tmp: &Path) -> Result<(), String> {
    let mut last = String::new();
    for attempt in 0..10 {
        if dir.join(DONE).is_file() {
            return Ok(());
        }
        if dir.exists() && std::fs::remove_dir_all(dir).is_err() {
            let aside = PathBuf::from(format!("{}.stale-{}-{attempt}", dir.display(), std::process::id()));
            let _ = std::fs::rename(dir, &aside);
        }
        match std::fs::rename(tmp, dir) {
            Ok(()) => return Ok(()),
            Err(e) => last = e.to_string(),
        }
        std::thread::sleep(std::time::Duration::from_millis(500));
    }
    Err(format!("Could not move the app into {}: {last}. Close OpenCode Rune and try again.", dir.display()))
}

/// A lock file held while unpacking. A lock older than five minutes was left by a start that died.
struct Lock(Option<PathBuf>);

impl Lock {
    fn take(path: &Path) -> Lock {
        for _ in 0..600 {
            if std::fs::OpenOptions::new().write(true).create_new(true).open(path).is_ok() {
                return Lock(Some(path.to_path_buf()));
            }
            let stale = std::fs::metadata(path).and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok()).is_some_and(|age| age.as_secs() > 300);
            if stale {
                let _ = std::fs::remove_file(path);
                continue;
            }
            std::thread::sleep(std::time::Duration::from_millis(200));
        }
        // Two minutes waiting on another start: unpack anyway rather than never open.
        Lock(None)
    }
}

impl Drop for Lock {
    fn drop(&mut self) {
        if let Some(path) = &self.0 {
            let _ = std::fs::remove_file(path);
        }
    }
}

fn extract(into: &Path) -> Result<(), String> {
    // From a file, not a pipe: bsdtar reading a zip from standard input streams it and silently
    // skips large entries (the 250 MB CLI). The archive is named relative to the working folder,
    // so no non-ASCII user path goes through the ANSI code page in argv. Both bsdtar and GNU tar
    // detect zip / gzip by themselves when reading a file.
    const ARCHIVE: &str = ".rune-portable-payload";
    std::fs::write(into.join(ARCHIVE), PAYLOAD).map_err(|e| format!("Could not write the app: {e}"))?;
    let tar = if cfg!(windows) {
        PathBuf::from(std::env::var_os("SystemRoot").unwrap_or("C:\\Windows".into())).join("System32").join("tar.exe")
    } else {
        PathBuf::from("tar")
    };
    let mut command = Command::new(&tar);
    command.args(["-x", "-f", ARCHIVE]).current_dir(into).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    let out = command.output().map_err(|e| format!("Could not run {}: {e}", tar.display()))?;
    let _ = std::fs::remove_file(into.join(ARCHIVE));
    if !out.status.success() {
        return Err(format!("Unpacking failed: {}", String::from_utf8_lossy(&out.stderr).trim()));
    }
    Ok(())
}

fn data_dir() -> Result<PathBuf, String> {
    let var = |name| std::env::var_os(name).filter(|v| !v.is_empty()).map(PathBuf::from);
    if cfg!(windows) {
        return var("LOCALAPPDATA").ok_or_else(|| "LOCALAPPDATA is not set.".into());
    }
    var("XDG_DATA_HOME")
        .or_else(|| var("HOME").map(|h| h.join(".local").join("share")))
        .ok_or_else(|| "HOME is not set.".into())
}

/// A windowless exe has no console to print to, so a failure is shown in a message box.
#[cfg(windows)]
fn report(message: &str) {
    #[link(name = "user32")]
    unsafe extern "system" {
        fn MessageBoxW(hwnd: *mut core::ffi::c_void, text: *const u16, caption: *const u16, kind: u32) -> i32;
    }
    let wide = |s: &str| s.encode_utf16().chain(Some(0)).collect::<Vec<u16>>();
    // SAFETY: both strings are NUL-terminated UTF-16 buffers that outlive the call.
    unsafe { MessageBoxW(core::ptr::null_mut(), wide(message).as_ptr(), wide("OpenCode Rune").as_ptr(), 0x10) };
}

#[cfg(not(windows))]
fn report(message: &str) {
    eprintln!("opencode-rune: {message}");
}
