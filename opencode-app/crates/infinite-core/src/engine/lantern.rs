#![forbid(unsafe_code)]

//! Lantern as an egress mode.
//!
//! `lantern-radiance` is the engine the official Lantern v11 client runs: a static binary that
//! fetches a signed server list through domain fronting and opens a local HTTP + SOCKS5 proxy. It
//! needs no account for the free tier and no upstream proxy, so the engine runs it headless and
//! uses the HTTP proxy as an ordinary upstream — same shape as Psiphon, no GUI, no system change.
//!
//! Server selection is by tag: `-list-servers` prints the current list as JSON, `-server <name>`
//! pins one. Rotation is a fresh process on a tag the mode has not used yet.

use super::net::{on_path, parse_trace_field, run_clean_async};
use super::{LANTERN_HTTP, LANTERN_SOCKS, TRACE, kill_lingering, load_saved, st, user_data_dir};
use serde_json::{Value, json};
#[cfg(target_os = "windows")]
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

const SERVERS_MARKER: &str = "RADIANCE_SERVERS_JSON ";

/// The official Lantern app's service keeps a mixed HTTP/SOCKS proxy here while its VPN is on and
/// closes it when the VPN is off (14985 next to it goes out direct).
/// shortcut: fixed port seen in Lantern 11.0.0; read it from the app's config if a release moves it.
const APP_HTTP: u16 = 14986;
const APP_SERVICE: &str = r"C:\Program Files\Lantern\LanternSvc.exe";

/// Whether the mode is using the official app's proxy instead of the engine's own core.
static USING_APP: AtomicBool = AtomicBool::new(false);

/// Where the LANTERN mode's HTTP proxy answers: the official app's when the mode is using it.
pub(super) fn http_port() -> u16 {
    if USING_APP.load(Ordering::Relaxed) {
        APP_HTTP
    } else {
        LANTERN_HTTP
    }
}

fn app_installed() -> bool {
    cfg!(target_os = "windows") && Path::new(APP_SERVICE).exists()
}

fn app_connected() -> bool {
    app_installed()
        && std::net::TcpStream::connect_timeout(
            &std::net::SocketAddr::from(([127, 0, 0, 1], APP_HTTP)),
            Duration::from_millis(150),
        )
        .is_ok()
}

/// Whether the engine binary is where the app looks for it, or the official app is installed. Used
/// by the route list.
pub fn installed() -> bool {
    core_exe().exists() || app_installed()
}

fn core_exe() -> PathBuf {
    if let Some(p) = std::env::var_os("OPENCODE_LANTERN_CORE").map(PathBuf::from)
        && p.exists()
    {
        return p;
    }
    let names: &[&str] = if cfg!(target_os = "windows") {
        &["lantern-radiance.exe"]
    } else {
        &["lantern-radiance"]
    };
    for dir in crate::host::resource_dirs() {
        for name in names {
            let p = dir.join("bin").join(name);
            if p.exists() {
                return p;
            }
        }
    }
    if cfg!(target_os = "windows") {
        let mut installed: Vec<PathBuf> = [r"C:\Program Files\Lantern\lantern-radiance.exe"]
            .into_iter()
            .map(PathBuf::from)
            .collect();
        // The app does not ship Lantern; a copy the user keeps here survives app updates.
        if let Some(local) = std::env::var_os("LOCALAPPDATA").map(PathBuf::from) {
            installed.push(local.join("Programs").join("Lantern").join("lantern-radiance.exe"));
        }
        if let Some(found) = installed.into_iter().find(|p| p.exists()) {
            return found;
        }
    }
    let found = on_path(names[0]);
    if Path::new(&found).exists() {
        return PathBuf::from(found);
    }
    PathBuf::from(names[0])
}

fn data_dir() -> PathBuf {
    user_data_dir().join("lantern")
}

fn spawn_core(exe: &Path, server: &str) -> Result<std::process::Child, String> {
    std::fs::create_dir_all(data_dir()).map_err(|e| format!("Lantern data directory: {e}"))?;
    let socks = format!("127.0.0.1:{LANTERN_SOCKS}");
    let http = format!("127.0.0.1:{LANTERN_HTTP}");
    let mut cmd = Command::new(exe);
    cmd.args([
        "-data-path",
        &data_dir().to_string_lossy(),
        "-socks-addr",
        socks.as_str(),
        "-http-addr",
        http.as_str(),
        "-log-level",
        "warn",
    ]);
    if !server.is_empty() {
        cmd.args(["-server", server]);
    }
    cmd.stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    #[cfg(target_os = "windows")]
    cmd.creation_flags(0x0800_0000);
    cmd.spawn()
        .map_err(|e| format!("Lantern could not start: {e}"))
}

fn child_running(child: &mut std::process::Child) -> bool {
    child.try_wait().ok().flatten().is_none()
}

fn listening() -> bool {
    std::net::TcpStream::connect_timeout(
        &std::net::SocketAddr::from(([127, 0, 0, 1], http_port())),
        Duration::from_millis(150),
    )
    .is_ok()
}

async fn exit_ip() -> Option<String> {
    let proxy = format!("http://127.0.0.1:{}", http_port());
    super::net::exit_ip(Some(&proxy), "10", 15_000).await
}

/// The servers the network is handing out right now, as `(tag, country_code)`.
///
/// `-list-servers` prints one marker line to stdout and exits; the walk gives it a hard deadline
/// because a blocked network can leave it waiting on the config fetch.
fn list_servers(exe: &Path, refresh: bool) -> Vec<(String, String)> {
    let mut cmd = Command::new(exe);
    cmd.args(["-data-path", &data_dir().to_string_lossy(), "-list-servers"]);
    if refresh {
        cmd.arg("-refresh");
    }
    cmd.stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    #[cfg(target_os = "windows")]
    cmd.creation_flags(0x0800_0000);
    let Ok(mut child) = cmd.spawn() else {
        return Vec::new();
    };
    let deadline = Instant::now() + Duration::from_secs(45);
    while Instant::now() < deadline {
        if child.try_wait().ok().flatten().is_some() {
            break;
        }
        std::thread::sleep(Duration::from_millis(150));
    }
    if child.try_wait().ok().flatten().is_none() {
        let _ = child.kill();
        let _ = child.wait();
        return Vec::new();
    }
    let Ok(out) = child.wait_with_output() else {
        return Vec::new();
    };
    let text = String::from_utf8_lossy(&out.stdout);
    let Some(line) = text.lines().find(|l| l.starts_with(SERVERS_MARKER)) else {
        return Vec::new();
    };
    let Ok(Value::Array(items)) = serde_json::from_str::<Value>(&line[SERVERS_MARKER.len()..])
    else {
        return Vec::new();
    };
    items
        .iter()
        .filter_map(|item| {
            let tag = item["name"].as_str()?.to_string();
            let country = item["country_code"]
                .as_str()
                .unwrap_or_default()
                .to_string();
            Some((tag, country))
        })
        .collect()
}

/// Pins a server in `filter` (a two-letter country) that is not `previous`. Empty means "let the
/// engine pick its best server".
fn pick_server(exe: &Path, filter: &str, previous: &str) -> String {
    let filter = filter.trim().to_ascii_uppercase();
    if filter.is_empty() {
        return String::new();
    }
    let servers = list_servers(exe, false);
    let pool: Vec<&(String, String)> = servers
        .iter()
        .filter(|(tag, country)| tag != previous && country.eq_ignore_ascii_case(&filter))
        .collect();
    if pool.is_empty() {
        return String::new();
    }
    let idx = (super::pinned::random() * (pool.len() as f64)).floor() as usize;
    pool[idx.min(pool.len() - 1)].0.clone()
}

/// Starts the engine and waits for a tunnel. `filter` is a two-letter country; empty asks the
/// network for its best server.
pub(super) async fn start_lantern(filter: &str) -> Value {
    let filter = filter.trim().to_ascii_uppercase();
    // The person's own connected app comes first. It picks its own server, so `filter` does not apply.
    if app_connected() {
        USING_APP.store(true, Ordering::Relaxed);
        if let Some(ip) = exit_ip().await {
            stop_lantern().await;
            return json!({ "ok": true, "ip": ip, "message": "Using the Lantern app" });
        }
    }
    USING_APP.store(false, Ordering::Relaxed);
    if listening()
        && let Some(ip) = exit_ip().await
    {
        return json!({ "ok": true, "ip": ip, "message": "Lantern already active" });
    }
    stop_lantern().await;

    let exe = core_exe();
    if !exe.exists() && app_installed() {
        return json!({ "ok": false, "message": "The Lantern app is not connected: turn it on in Lantern." });
    }
    if !exe.exists() {
        return json!({
            "ok": false,
            "message": "Lantern is not installed: the app does not ship it. Put your own lantern-radiance.exe in %LOCALAPPDATA%\\Programs\\Lantern, on PATH, or set OPENCODE_LANTERN_CORE."
        });
    }
    let server = {
        let (exe, filter) = (exe.clone(), filter.clone());
        tokio::task::spawn_blocking(move || pick_server(&exe, &filter, ""))
            .await
            .unwrap_or_default()
    };
    let child = match spawn_core(&exe, &server) {
        Ok(child) => child,
        Err(message) => return json!({ "ok": false, "message": message }),
    };
    if let Ok(mut g) = st().lock() {
        g.lantern_child = Some(child);
    }

    let deadline = Instant::now() + Duration::from_secs(60);
    let mut last_probe = Instant::now() - Duration::from_secs(2);
    loop {
        if Instant::now() >= deadline {
            stop_lantern().await;
            return json!({ "ok": false, "message": "Lantern did not connect in 60 s." });
        }
        let exited = st()
            .lock()
            .ok()
            .and_then(|mut g| g.lantern_child.as_mut().map(|c| !child_running(c)))
            .unwrap_or(false);
        if exited {
            stop_lantern().await;
            return json!({ "ok": false, "message": "Lantern exited before connecting." });
        }
        if listening() && last_probe.elapsed() >= Duration::from_secs(2) {
            last_probe = Instant::now();
            if let Some(ip) = exit_ip().await {
                let suffix = if filter.is_empty() {
                    String::new()
                } else {
                    format!(" ({filter})")
                };
                if let Ok(mut g) = st().lock() {
                    if server.is_empty() {
                        g.last_vpn.remove("LANTERN");
                    } else {
                        g.last_vpn.insert("LANTERN".into(), server.clone());
                    }
                }
                return json!({ "ok": true, "ip": ip, "message": format!("Lantern connected{suffix}") });
            }
        }
        tokio::time::sleep(Duration::from_millis(400)).await;
    }
}

pub(super) async fn stop_lantern() {
    let child = st().lock().ok().and_then(|mut g| g.lantern_child.take());
    tokio::task::spawn_blocking(move || {
        if let Some(mut c) = child
            && child_running(&mut c)
        {
            let _ = c.kill();
            let _ = c.wait();
        }
        kill_lingering(LANTERN_HTTP, &["lantern-radiance"]);
    })
    .await
    .ok();
    // The app port is only borrowed while the app answers. Left set after it is closed, `http_port`
    // kept handing `upstream_url()` a port nothing listens on, so every request failed until the
    // mode was started again.
    if !app_connected() {
        USING_APP.store(false, Ordering::Relaxed);
    }
}

/// Rotation is a fresh process on a server the mode has not used yet: same network, new exit.
pub(super) async fn rotate_lantern() -> Value {
    let previous = st()
        .lock()
        .ok()
        .and_then(|g| g.last_vpn.get("LANTERN").cloned())
        .unwrap_or_default();
    // The official app keeps its own exit: a reconnect hands back the same address. Saying so lets
    // Auto move on to the next route instead of spending every attempt here.
    if app_connected() {
        return json!({ "ok": false, "message": "The Lantern app picks its own exit: change the location in the app to get a new IP." });
    }
    // A running engine answers the already-active shortcut with its old address, so rotation has to
    // put it down before asking for another server.
    stop_lantern().await;
    let exe = core_exe();
    let filter = load_saved().country;
    let server = if exe.exists() {
        let want = filter.trim().to_ascii_uppercase();
        let listed = {
            let exe = exe.clone();
            tokio::task::spawn_blocking(move || list_servers(&exe, false))
                .await
                .unwrap_or_default()
        };
        // A chosen country holds across rotations, as it does for the first connect.
        let pool: Vec<(String, String)> = listed
            .into_iter()
            .filter(|(tag, country)| {
                *tag != previous && (want.is_empty() || country.eq_ignore_ascii_case(&want))
            })
            .collect();
        let idx = (super::pinned::random() * (pool.len() as f64)).floor() as usize;
        pool.get(idx.min(pool.len().saturating_sub(1)))
            .map(|(tag, _)| tag.clone())
            .unwrap_or_default()
    } else {
        String::new()
    };
    let res = if server.is_empty() {
        start_lantern(&filter).await
    } else {
        start_lantern_tagged(&filter, &server).await
    };
    if res["ok"].as_bool() == Some(true) {
        return res;
    }
    // A server the network refuses must not leave the mode dead: one retry on its own pick.
    if !server.is_empty() {
        let fallback = start_lantern(&filter).await;
        if fallback["ok"].as_bool() == Some(true) {
            return fallback;
        }
    }
    res
}

/// Same as `start_lantern` but pins an exact tag, used by rotation.
async fn start_lantern_tagged(filter: &str, server: &str) -> Value {
    let filter = filter.trim().to_ascii_uppercase();
    USING_APP.store(false, Ordering::Relaxed);
    let exe = core_exe();
    if !exe.exists() {
        return json!({
            "ok": false,
            "message": "Lantern is not installed: the app does not ship it. Put your own lantern-radiance.exe in %LOCALAPPDATA%\\Programs\\Lantern, on PATH, or set OPENCODE_LANTERN_CORE."
        });
    }
    let child = match spawn_core(&exe, server) {
        Ok(child) => child,
        Err(message) => return json!({ "ok": false, "message": message }),
    };
    if let Ok(mut g) = st().lock() {
        g.lantern_child = Some(child);
    }
    let deadline = Instant::now() + Duration::from_secs(60);
    let mut last_probe = Instant::now() - Duration::from_secs(2);
    loop {
        if Instant::now() >= deadline {
            stop_lantern().await;
            return json!({ "ok": false, "message": "Lantern did not connect in 60 s." });
        }
        let exited = st()
            .lock()
            .ok()
            .and_then(|mut g| g.lantern_child.as_mut().map(|c| !child_running(c)))
            .unwrap_or(false);
        if exited {
            stop_lantern().await;
            return json!({ "ok": false, "message": "Lantern exited before connecting." });
        }
        if listening() && last_probe.elapsed() >= Duration::from_secs(2) {
            last_probe = Instant::now();
            if let Some(ip) = exit_ip().await {
                if let Ok(mut g) = st().lock() {
                    g.last_vpn.insert("LANTERN".into(), server.to_string());
                }
                let suffix = if filter.is_empty() {
                    String::new()
                } else {
                    format!(" ({filter})")
                };
                return json!({ "ok": true, "ip": ip, "message": format!("Lantern connected{suffix}") });
            }
        }
        tokio::time::sleep(Duration::from_millis(400)).await;
    }
}
