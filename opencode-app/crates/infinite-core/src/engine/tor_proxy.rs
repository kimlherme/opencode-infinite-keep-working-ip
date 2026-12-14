#![forbid(unsafe_code)]

use super::net::{drop_tunnels, on_path, parse_trace_field, run_clean_async, spawn_socks_bridge};
use super::warp::kill_lingering;
use super::{
    LISTS, SOCKS_HTTP, TOR_CONTROL, TOR_HTTP, TOR_SOCKS, TRACE, fetch_list, format_socks,
    is_burned, load_saved, now_ms, parse_socks, pinned, proxy_key, save_saved, st, state_dir,
    user_data_dir,
};
use futures::stream::{FuturesUnordered, StreamExt};
use serde_json::Value;
use std::collections::HashSet;
use std::io::{Read, Write};
use std::net::TcpStream;
#[cfg(target_os = "windows")]
use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

/// Geonode's public fresh list (JSON, unlike the text feeds in `LISTS`): recently checked HTTP
/// proxies first. No key needed at this limit.
const GEONODE_URL: &str = "https://proxylist.geonode.com/api/proxy-list?limit=200&page=1&sort_by=lastChecked&sort_type=desc&protocols=http%2Csocks5";

/// Where a pool candidate must answer, in order: the gateway first, then two independent trace
/// services. A proxy that can only reach one of them is still a working exit for the app.
const PROBE_TARGETS: [&str; 3] = [
    "https://opencode.ai",
    TRACE,
    "https://1.1.1.1/cdn-cgi/trace",
];

const POOL_TARGET: usize = 30;
const POOL_TTL_MS: f64 = 10.0 * 60_000.0;
const REFILL_MAX: usize = 60;
const REFILL_DEADLINE_MS: u64 = 25_000;

static TOR_START_LOCK: OnceLock<tokio::sync::Mutex<()>> = OnceLock::new();
fn tor_start_lock() -> &'static tokio::sync::Mutex<()> {
    TOR_START_LOCK.get_or_init(|| tokio::sync::Mutex::new(()))
}

static POOL_FILL_LOCK: OnceLock<tokio::sync::Mutex<()>> = OnceLock::new();
fn pool_fill_lock() -> &'static tokio::sync::Mutex<()> {
    POOL_FILL_LOCK.get_or_init(|| tokio::sync::Mutex::new(()))
}

fn shuffle_vec<T>(items: &mut [T]) {
    let n = items.len();
    for i in (1..n).rev() {
        let j = (pinned::random() * ((i + 1) as f64)).floor() as usize;
        items.swap(i, j.min(i));
    }
}

fn cookie_path() -> std::path::PathBuf {
    user_data_dir().join("tor").join("control_auth_cookie")
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Tor's GeoIP folder (`<bundle>/data`, beside `Tor/`), when it ships.
fn geo_dir(exe: &str) -> Option<std::path::PathBuf> {
    Path::new(exe)
        .parent()
        .and_then(|p| p.parent())
        .map(|p| p.join("data"))
        .filter(|d| d.join("geoip").exists())
}

fn tor_exe() -> String {
    let bundled: &[&str] = if cfg!(target_os = "windows") {
        &[r"tor\Tor\tor.exe", r"tor\tor.exe"]
    } else {
        &["tor/tor", "tor/Tor/tor", "tor/tor.exe"]
    };
    for root in crate::host::resource_dirs() {
        for b in bundled {
            let p = root.join(b);
            if p.exists() {
                return p.to_string_lossy().into_owned();
            }
        }
    }
    if cfg!(target_os = "windows") {
        return state_dir()
            .join("tor")
            .join("Tor")
            .join("tor.exe")
            .to_string_lossy()
            .into_owned();
    }
    for c in [
        "/usr/bin/tor",
        "/usr/local/bin/tor",
        "/opt/homebrew/bin/tor",
        "/usr/local/opt/tor/bin/tor",
        "/Applications/Tor Browser.app/Contents/MacOS/Tor/tor",
    ] {
        if Path::new(c).exists() {
            return c.into();
        }
    }
    on_path("tor")
}

async fn tor_ip() -> Option<String> {
    // Same SOCKS name as the bridge, so this reads the exit the chats use.
    let socks = format!("socks5h://{}:x@127.0.0.1:{TOR_SOCKS}", super::tor_user());
    super::net::exit_ip(Some(&socks), "6", 8_000).await
}

pub(super) async fn start_tor() -> Value {
    let _guard = tor_start_lock().lock().await;
    spawn_socks_bridge(TOR_HTTP, true);
    let need_spawn = st()
        .lock()
        .ok()
        .is_some_and(|mut g| match g.tor_child.as_mut() {
            Some(c) => match c.try_wait() {
                Ok(Some(_)) | Err(_) => {
                    g.tor_child = None;
                    true
                }
                Ok(None) => false,
            },
            None => true,
        });
    if !need_spawn {
        // Warm Tor: the daemon survived the switch away and its SOCKS port answers. Coming back
        // costs a connect() instead of another bootstrap, so there is no reason to probe the
        // network again to say "active".
        let warm = tokio::net::TcpStream::connect(("127.0.0.1", TOR_SOCKS))
            .await
            .is_ok();
        if warm {
            let ip = st()
                .lock()
                .ok()
                .and_then(|g| g.known.get("TOR").cloned())
                .unwrap_or_default();
            return serde_json::json!({ "ok": true, "ip": ip, "message": "Tor active", "cached": true });
        }
    }
    if need_spawn {
        // A `tor.exe` from an earlier run (or from a harness) can still hold the SOCKS port. Our own
        // Tor would exit on bind and "Tor active" would then come from a process this app does not
        // own, so clear the port first.
        let _ = tokio::task::spawn_blocking(|| {
            kill_lingering(TOR_SOCKS, &["tor.exe"]);
            kill_lingering(TOR_CONTROL, &["tor.exe"]);
        })
        .await;
        let exe = tor_exe();
        if !Path::new(&exe).exists() {
            let msg: String = if cfg!(target_os = "windows") {
                "Tor is missing from this install (tor.exe). Reinstall the app, or check that antivirus did not remove it.".into()
            } else {
                "Tor is not installed. Install the 'tor' package (Debian/Ubuntu: sudo apt install tor) and try again.".into()
            };
            return serde_json::json!({ "ok": false, "message": msg });
        }
        let dir = user_data_dir().join("tor");
        let _ = std::fs::create_dir_all(&dir);
        let rc = dir.join("torrc");
        let data = dir.join("data").to_string_lossy().replace('\\', "/");
        // Removed first so it never grows across runs.
        let _ = std::fs::remove_file(dir.join("tor.log"));
        let log = dir.join("tor.log").to_string_lossy().replace('\\', "/");
        // Cookie auth: without it any local program could reconfigure this Tor through the control port.
        let _ = std::fs::remove_file(cookie_path());
        let cookie = cookie_path().to_string_lossy().replace('\\', "/");
        let mut lines = vec![
            format!("Log notice file {log}"),
            format!("SocksPort 127.0.0.1:{TOR_SOCKS}"),
            format!("ControlPort 127.0.0.1:{TOR_CONTROL}"),
            "CookieAuthentication 1".into(),
            format!("CookieAuthFile {cookie}"),
            format!("DataDirectory {data}"),
        ];
        if let Some(geo_dir) = geo_dir(&exe) {
            let g = geo_dir.to_string_lossy().replace('\\', "/");
            lines.push(format!("GeoIPFile {g}/geoip"));
            lines.push(format!("GeoIPv6File {g}/geoip6"));
            let c = load_saved().country;
            if !c.is_empty() {
                lines.push(format!("ExitNodes {{{}}}", c.to_ascii_lowercase()));
                lines.push("StrictNodes 1".into());
            }
        }
        lines.push(String::new());
        let _ = std::fs::write(&rc, lines.join("\n"));
        let mut cmd = Command::new(&exe);
        cmd.args(["-f", &rc.to_string_lossy()])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        #[cfg(target_os = "windows")]
        cmd.creation_flags(0x0800_0000);
        let child = match cmd.spawn() {
            Ok(c) => c,
            Err(e) => {
                return serde_json::json!({ "ok": false, "message": format!("Tor could not start ({e}).") });
            }
        };
        if let Ok(mut g) = st().lock() {
            g.tor_child = Some(child);
        }
    }
    let deadline = Instant::now() + Duration::from_secs(90);
    while Instant::now() < deadline {
        if let Some(ip) = tor_ip().await {
            return serde_json::json!({ "ok": true, "ip": ip, "message": "Tor active" });
        }
        // A Tor that exits (bad torrc, port held by another program) will never answer: say so now
        // instead of after the full bootstrap wait.
        let exited = st()
            .lock()
            .ok()
            .and_then(|mut g| g.tor_child.as_mut().map(|c| c.try_wait().ok().flatten().is_some()))
            .unwrap_or(false);
        if exited {
            return serde_json::json!({ "ok": false, "message": "Tor stopped while starting. Another program may be using its port; try again or pick another mode." });
        }
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
    // A Tor that never bootstrapped is not worth keeping: left alive it keeps its SOCKS port open,
    // the next click takes the warm path, the bare connect succeeds, and the app reports "Tor
    // active" over a daemon with no circuit while every request behind it fails.
    stop_tor().await;
    serde_json::json!({ "ok": false, "message": "Tor did not finish connecting in 90 s." })
}

/// Stops the Tor this app started, and any Tor a `tor.exe` from an earlier run left holding the
/// SOCKS port. Used when the user disconnects (mode NONE): switching between tunnels keeps Tor warm
/// on purpose, so coming back does not pay for another bootstrap.
pub(super) async fn stop_tor() {
    let child = st().lock().ok().and_then(|mut g| g.tor_child.take());
    tokio::task::spawn_blocking(move || {
        if let Some(mut c) = child
            && c.try_wait().ok().flatten().is_none()
        {
            let _ = c.kill();
            let _ = c.wait();
        }
        kill_lingering(TOR_SOCKS, &["tor.exe"]);
        kill_lingering(TOR_CONTROL, &["tor.exe"]);
    })
    .await
    .ok();
}

pub(super) async fn rotate_tor() -> Value {
    let up = start_tor().await;
    if up["ok"].as_bool() != Some(true) {
        return up;
    }
    let c = load_saved().country;
    // Without GeoIP data Tor cannot place any exit in a country: ExitNodes={cc} with StrictNodes
    // would leave it no exit at all, so the country only applies where the data ships.
    let exits = if c.is_empty() || geo_dir(&tor_exe()).is_none() {
        "SETCONF ExitNodes StrictNodes".into()
    } else {
        format!(
            "SETCONF ExitNodes={{{}}} StrictNodes=1",
            c.to_ascii_lowercase()
        )
    };
    // Exits already left behind are mostly the big, busy ones that answer "limit": Tor skips them.
    let excluded = super::tor_excluded_exits();
    let exclude = if excluded.is_empty() {
        "SETCONF ExcludeExitNodes".to_string()
    } else {
        format!("SETCONF ExcludeExitNodes={excluded}")
    };
    let reply = tokio::task::spawn_blocking(move || {
        let mut reply = String::new();
        // A Tor started by an older version has no cookie and takes a bare AUTHENTICATE.
        let auth = std::fs::read(cookie_path())
            .map(|b| format!("AUTHENTICATE {}", hex(&b)))
            .unwrap_or_else(|_| "AUTHENTICATE".into());
        if let Ok(mut sock) = TcpStream::connect(("127.0.0.1", TOR_CONTROL)) {
            let _ = sock.set_read_timeout(Some(Duration::from_secs(8)));
            let _ = sock.write_all(
                format!("{auth}\r\n{exits}\r\n{exclude}\r\nQUIT\r\n").as_bytes(),
            );
            let _ = sock.read_to_string(&mut reply);
        }
        reply
    })
    .await
    .unwrap_or_default();
    if reply.lines().filter(|l| l.starts_with("250 OK")).count() < 3 {
        return serde_json::json!({ "ok": false, "message": "Tor refused the new circuit request." });
    }
    // A new SOCKS name is a new circuit straight away (no NEWNYM, which Tor holds to one per 10 s).
    super::next_tor_circuit();
    drop_tunnels(TOR_HTTP);
    let prev = st().lock().ok().and_then(|g| g.known.get("TOR").cloned());
    let mut latest = None;
    for _ in 0..40 {
        if let Some(ip) = tor_ip().await {
            let changed = prev.as_deref() != Some(ip.as_str());
            latest = Some(ip);
            if changed {
                break;
            }
        }
        tokio::time::sleep(Duration::from_millis(400)).await;
    }
    match latest {
        Some(ip) => serde_json::json!({ "ok": true, "ip": ip, "message": "Tor new circuit" }),
        None => {
            serde_json::json!({ "ok": false, "message": "Tor did not answer after the new circuit." })
        }
    }
}

pub(super) async fn proxy_works(p: &str) -> bool {
    let seconds: u64 = if load_saved().custom.is_some() { 8 } else { 2 };
    let sec = seconds.to_string();
    let nul = if cfg!(windows) { "NUL" } else { "/dev/null" };
    for target in PROBE_TARGETS {
        let (ok, out) = run_clean_async(
            "curl",
            &[
                "-s",
                "-m",
                &sec,
                "-o",
                nul,
                "-w",
                "%{http_code}",
                "-x",
                p,
                target,
            ],
            seconds * 1000 + 1000,
        )
        .await;
        let code = out.trim();
        if ok && code.len() == 3 && (code.starts_with('2') || code.starts_with('3')) {
            return true;
        }
    }
    false
}

async fn exit_ip(p: &str) -> Option<String> {
    super::net::exit_ip(Some(p), "10", 12_000).await
}

fn has_ip_port(text: &str) -> bool {
    text.split_whitespace().any(|tok| {
        let bare = tok.strip_prefix("http://").unwrap_or(tok);
        bare.split_once(':').is_some_and(|(a, b)| {
            a.split('.').count() == 4
                && a.split('.').all(|seg| {
                    !seg.is_empty() && seg.len() <= 3 && seg.bytes().all(|c| c.is_ascii_digit())
                })
                && (2..=5).contains(&b.len())
                && b.bytes().all(|c| c.is_ascii_digit())
        })
    })
}

async fn any_list() -> String {
    for u in LISTS {
        if let Ok(r) = fetch_list(u.into()).await
            && r["ok"].as_bool() == Some(true)
            && let Some(text) = r["text"].as_str()
            && has_ip_port(text)
        {
            return text.to_string();
        }
    }
    String::new()
}

fn custom_list() -> Vec<String> {
    load_saved()
        .custom
        .as_deref()
        .unwrap_or("")
        .split('\n')
        // A list saved before https:// was refused may still hold one; the gate cannot speak TLS to it.
        .filter(|x| !x.is_empty() && !x.to_ascii_lowercase().starts_with("https://"))
        .map(ToOwned::to_owned)
        .collect()
}

async fn free_proxies() -> Vec<String> {
    any_list()
        .await
        .split_whitespace()
        .map(|l| l.strip_prefix("http://").unwrap_or(l))
        .filter(|l| {
            l.split_once(':').is_some_and(|(a, b)| {
                !a.is_empty()
                    && !b.is_empty()
                    && a.bytes().all(|c| c.is_ascii_digit() || c == b'.')
                    && b.bytes().all(|c| c.is_ascii_digit())
            })
        })
        .map(|l| format!("http://{l}"))
        .collect()
}

/// Geonode rows (`{ip, port, protocols}`) as `http://ip:port` strings. Entries that only speak
/// SOCKS are skipped here — the SOCKS pool has its own list — and malformed rows are dropped, so
/// a shape change upstream degrades to "no Geonode proxies", never to garbage candidates.
fn parse_geonode(text: &str) -> Vec<String> {
    let Ok(v) = serde_json::from_str::<Value>(text) else {
        return Vec::new();
    };
    let rows = v
        .get("data")
        .and_then(Value::as_array)
        .or_else(|| v.as_array());
    let Some(rows) = rows else {
        return Vec::new();
    };
    rows.iter()
        .filter_map(|row| {
            let ip = row["ip"].as_str()?.trim();
            let port = match &row["port"] {
                Value::Number(n) => n.to_string(),
                Value::String(s) => s.trim().to_string(),
                _ => return None,
            };
            if ip.is_empty()
                || port.is_empty()
                || !port.bytes().all(|b| b.is_ascii_digit())
                || !(1..=5).contains(&port.len())
            {
                return None;
            }
            if let Some(protocols) = row["protocols"].as_array() {
                let speaks_http = protocols.iter().any(|p| {
                    p.as_str().is_some_and(|s| {
                        let s = s.to_ascii_lowercase();
                        s == "http" || s == "https"
                    })
                });
                if !speaks_http {
                    return None;
                }
            }
            Some(format!("http://{ip}:{port}"))
        })
        .collect()
}

async fn geonode_proxies() -> Vec<String> {
    match fetch_list(GEONODE_URL.into()).await {
        Ok(r) if r["ok"].as_bool() == Some(true) => {
            parse_geonode(r["text"].as_str().unwrap_or(""))
        }
        _ => Vec::new(),
    }
}

async fn sources() -> Vec<String> {
    let own = custom_list();
    if !own.is_empty() {
        return own;
    }
    // The text feeds are first-hit-wins; Geonode (JSON, recently checked) always joins them, so a
    // dead text feed no longer leaves the pool with nothing to try.
    let mut all = free_proxies().await;
    let mut seen: HashSet<String> = all.iter().map(|p| proxy_key(p)).collect();
    for p in geonode_proxies().await {
        if seen.insert(proxy_key(&p)) {
            all.push(p);
        }
    }
    all
}

fn pool_live() -> Vec<String> {
    let now = now_ms();
    st().lock()
        .ok()
        .map(|g| {
            g.pool
                .iter()
                .filter(|(_, at)| now - *at < POOL_TTL_MS)
                .map(|(p, _)| p.clone())
                .collect()
        })
        .unwrap_or_default()
}

fn unburn_list(list: &[String]) {
    let mut s = load_saved();
    s.burned
        .retain(|ip| !list.iter().any(|entry| proxy_key(entry) == *ip));
    if s.burned.is_empty() {
        s.burned_at = 0.0;
    }
    save_saved(&s);
}

pub(super) async fn refill_pool() {
    let Ok(_guard) = pool_fill_lock().try_lock() else {
        let _ = pool_fill_lock().lock().await;
        return;
    };
    let deadline = Instant::now() + Duration::from_millis(REFILL_DEADLINE_MS);
    let pool_keys: HashSet<String> = st()
        .lock()
        .ok()
        .map(|g| g.pool.keys().cloned().collect())
        .unwrap_or_default();
    let mut list: Vec<String> = sources()
        .await
        .into_iter()
        .filter(|p| !pool_keys.contains(p) && !is_burned(&proxy_key(p)))
        .collect();
    shuffle_vec(&mut list);
    list.truncate(REFILL_MAX);
    for chunk in list.chunks(40) {
        if pool_live().len() >= POOL_TARGET || Instant::now() >= deadline {
            break;
        }
        let mut futs = FuturesUnordered::new();
        for p in chunk {
            let proxy = p.clone();
            futs.push(async move {
                let ok = proxy_works(&proxy).await;
                (proxy, ok)
            });
        }
        while let Some((proxy, ok)) = futs.next().await {
            if !ok {
                continue;
            }
            let ip = proxy_key(&proxy);
            if let Ok(mut g) = st().lock()
                && !g.pool.keys().any(|e| proxy_key(e) == ip)
            {
                g.pool.insert(proxy, now_ms());
            }
        }
    }
}

pub(super) fn refill_pool_if_proxy() {
    if load_saved().mode == "PROXY" {
        tokio::spawn(refill_pool());
    }
}

async fn first_working(list: Vec<String>) -> Option<String> {
    if list.is_empty() {
        return None;
    }
    let mut futs = FuturesUnordered::new();
    for p in list {
        futs.push(async move {
            let ok = proxy_works(&p).await;
            (p, ok)
        });
    }
    while let Some((p, ok)) = futs.next().await {
        if ok {
            return Some(p);
        }
    }
    None
}

pub(super) async fn pick_proxy() -> Value {
    let own = custom_list();
    if !own.is_empty() && own.iter().all(|p| is_burned(&proxy_key(p))) {
        unburn_list(&own);
    }
    let mut tried = HashSet::new();
    // A round that only finds an already-used exit is cheap, so allow more of them than real failures.
    for _ in 0..8 {
        let s = load_saved();
        let mode_known = st().lock().ok().and_then(|g| g.known.get(&s.mode).cloned());
        let hot = || {
            let mut live = pool_live();
            shuffle_vec(&mut live);
            live.into_iter().find(|proxy| {
                !tried.contains(proxy)
                    && (s.proxy.as_deref() != Some(proxy.as_str()) || own.len() == 1)
                    && mode_known.as_deref() != Some(proxy_key(proxy).as_str())
                    && !is_burned(&proxy_key(proxy))
            })
        };
        let mut hit = hot();
        if hit.is_none() {
            let fill = tokio::spawn(refill_pool());
            while hit.is_none() && !fill.is_finished() {
                tokio::time::sleep(Duration::from_millis(250)).await;
                hit = hot();
            }
            let _ = fill.await;
            if hit.is_none() {
                hit = hot();
            }
        }
        for _ in 0..2 {
            if hit.is_some() {
                break;
            }
            let mut candidates: Vec<String> = sources()
                .await
                .into_iter()
                .filter(|proxy| {
                    !tried.contains(proxy)
                        && (s.proxy.as_deref() != Some(proxy.as_str()) || own.len() == 1)
                        && mode_known.as_deref() != Some(proxy_key(proxy).as_str())
                        && !is_burned(&proxy_key(proxy))
                })
                .collect();
            shuffle_vec(&mut candidates);
            candidates.truncate(60);
            hit = first_working(candidates).await;
        }
        let Some(p) = hit else {
            break;
        };
        let Some(ip) = exit_ip(&p).await else {
            tried.insert(p.clone());
            if let Ok(mut g) = st().lock() {
                g.pool.remove(&p);
            }
            continue;
        };
        // Used IPs holds exit addresses, while the pool and the lists are filtered by the proxy's
        // own address. A proxy that exits from a used IP passed every filter and came back each
        // round; burning its own address too keeps the next refill from probing it again.
        if is_burned(&ip) || mode_known.as_deref() == Some(ip.as_str()) {
            tried.insert(p.clone());
            if let Ok(mut g) = st().lock() {
                g.pool.remove(&p);
            }
            if own.is_empty() {
                super::burn_ip(Some(&proxy_key(&p)));
            }
            continue;
        }
        let mut cur = load_saved();
        cur.proxy = Some(p.clone());
        save_saved(&cur);
        refill_pool_if_proxy();
        let msg = if own.is_empty() {
            format!("Proxy {p}")
        } else {
            format!("Your proxy ({} in the list)", own.len())
        };
        return serde_json::json!({ "ok": true, "ip": ip, "message": msg });
    }
    let msg = if own.is_empty() {
        "No working free proxy found; try again.".into()
    } else {
        format!(
            "None of your {} proxies answers with an exit IP (check host, port and login).",
            own.len()
        )
    };
    serde_json::json!({ "ok": false, "message": msg })
}

async fn change_ip_url() -> Option<Value> {
    let rotate_url = load_saved().rotate_url;
    if rotate_url.is_empty() {
        return None;
    }
    let ok = reqwest::Client::builder()
        .timeout(Duration::from_secs(15))
        .build()
        .ok()?
        .get(&rotate_url)
        .send()
        .await
        .is_ok_and(|r| r.status().is_success());
    if !ok {
        return Some(serde_json::json!({ "ok": false, "message": "The change-IP URL did not answer." }));
    }
    tokio::time::sleep(Duration::from_secs(2)).await;
    None
}

pub(super) async fn rotate_proxy() -> Value {
    if let Some(failed) = change_ip_url().await {
        return failed;
    }
    pick_proxy().await
}

pub(super) async fn rotate_socks() -> Value {
    let s = load_saved();
    let pool: Vec<Value> = s
        .socks
        .split(|c: char| matches!(c, ',' | ';') || c.is_whitespace())
        .filter_map(|t| {
            parse_socks(t.into())
                .ok()
                .filter(|v| v.get("host").is_some())
        })
        .collect();
    if pool.is_empty() {
        return serde_json::json!({ "ok": false, "message": "Add SOCKS5 servers in Settings → Advanced first." });
    }
    let current = s.socks_current.clone().unwrap_or_default();
    let rest: Vec<Value> = pool
        .iter()
        .filter(|e| format_socks(e) != current)
        .cloned()
        .collect();
    let mut order = if rest.is_empty() { pool } else { rest };
    shuffle_vec(&mut order);
    spawn_socks_bridge(SOCKS_HTTP, false);
    let url = format!("http://127.0.0.1:{SOCKS_HTTP}");
    let checked = order.len().min(20);
    let before = s.socks_current.clone();
    for entry in order.into_iter().take(20) {
        let mut cur = load_saved();
        cur.socks_current = Some(format_socks(&entry));
        save_saved(&cur);
        let (ok, out) =
            run_clean_async("curl", &["-s", "-m", "8", "-x", &url, super::TRACE], 10_000).await;
        if ok
            && let Some(ip) = parse_trace_field(&out, "ip")
            && !is_burned(&ip)
        {
            drop_tunnels(SOCKS_HTTP);
            save_saved(&cur);
            return serde_json::json!({
                "ok": true,
                "ip": ip,
                "message": format!("SOCKS5 {}:{}", entry["host"].as_str().unwrap_or(""), entry["port"].as_u64().unwrap_or(0))
            });
        }
    }
    // Each try saved its server so the bridge would use it; when none answered, the last dead one
    // must not stay selected.
    let mut cur = load_saved();
    cur.socks_current = before;
    save_saved(&cur);
    serde_json::json!({ "ok": false, "message": format!("None of the last {checked} SOCKS5 servers answered.") })
}

pub(super) async fn rotate_vpn(client: &str) -> Result<Value, String> {
    let raw_locs = load_saved().vpn_locations;
    let locs: Vec<String> = raw_locs
        .split(|c: char| c.is_whitespace() || matches!(c, ',' | ';'))
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned)
        .collect();
    let last = st()
        .lock()
        .ok()
        .and_then(|g| g.last_vpn.get(client).cloned());
    let pool: Vec<String> = if !locs.is_empty() {
        locs
    } else if client == "MULLVAD" {
        ["se", "de", "nl", "ch", "no", "fi", "ro", "at"]
            .into_iter()
            .map(ToOwned::to_owned)
            .collect()
    } else {
        Vec::new()
    };
    let others: Vec<String> = pool
        .iter()
        .filter(|x| last.as_deref() != Some(x.as_str()))
        .cloned()
        .collect();
    let list = if others.is_empty() { pool } else { others };
    let location = if list.is_empty() {
        None
    } else {
        let idx = ((pinned::random() * (list.len() as f64)).floor() as usize).min(list.len() - 1);
        Some(list[idx].clone())
    };
    let exe = vpn_exe(client);
    let label = if client == "MULLVAD" {
        "Mullvad"
    } else {
        "Windscribe"
    };
    if !Path::new(&exe).exists() {
        return Ok(
            serde_json::json!({ "ok": false, "message": format!("{label} is not installed.") }),
        );
    }
    if client == "MULLVAD" {
        if let Some(ref loc) = location {
            let (ok, out) = run_clean_async(&exe, &["relay", "set", "location", loc], 60_000).await;
            if !ok {
                return Ok(serde_json::json!({
                    "ok": false,
                    "message": format!("Mullvad refused {loc}: {}", first_line(&out))
                }));
            }
        }
        let (ok, out) = run_clean_async(&exe, &["connect", "--wait"], 90_000).await;
        if !ok {
            return Ok(serde_json::json!({
                "ok": false,
                "message": format!("Mullvad did not connect: {}", first_line(&out))
            }));
        }
        crate::vpn_clients::mark_owned(client, true);
        if let Ok(mut g) = st().lock() {
            if let Some(loc) = location.clone() {
                g.last_vpn.insert(client.to_string(), loc);
            } else {
                g.last_vpn.remove(client);
            }
        }
        let net = super::check_ip().await?;
        let msg = format!(
            "Mullvad connected{}",
            location.map_or_else(String::new, |l| format!(" ({l})"))
        );
        Ok(serde_json::json!({ "ok": true, "ip": net["ip"], "message": msg }))
    } else {
        let target = location.clone().unwrap_or_else(|| "best".to_string());
        let (ok, out) = run_clean_async(&exe, &["connect", &target], 90_000).await;
        if !ok {
            return Ok(serde_json::json!({
                "ok": false,
                "message": format!("Windscribe did not connect: {}", first_line(&out))
            }));
        }
        crate::vpn_clients::mark_owned(client, true);
        if let Ok(mut g) = st().lock() {
            if let Some(loc) = location {
                g.last_vpn.insert(client.to_string(), loc);
            } else {
                g.last_vpn.remove(client);
            }
        }
        let net = super::check_ip().await?;
        Ok(
            serde_json::json!({ "ok": true, "ip": net["ip"], "message": format!("Windscribe connected ({target})") }),
        )
    }
}

/// The Mullvad or Windscribe command-line client: the installer's path on Windows, `PATH` elsewhere.
pub(super) fn vpn_exe(client: &str) -> String {
    match (client, cfg!(windows)) {
        ("MULLVAD", true) => r"C:\Program Files\Mullvad VPN\resources\mullvad.exe".to_string(),
        ("MULLVAD", false) => on_path("mullvad"),
        (_, true) => r"C:\Program Files\Windscribe\windscribe-cli.exe".to_string(),
        (_, false) => on_path("windscribe-cli"),
    }
}

/// A CLI's first non-empty output line: the status bar has room for one.
fn first_line(out: &str) -> &str {
    out.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or("unknown error")
}

#[cfg(test)]
mod tor_auth_tests {
    #[test]
    fn the_cookie_is_sent_as_lowercase_hex() {
        assert_eq!(super::hex(&[0x00, 0xff, 0x10, 0xab]), "00ff10ab");
    }

    #[test]
    fn no_geoip_means_no_country_filter() {
        assert!(super::geo_dir(r"C:\nowhere\tor\Tor\tor.exe").is_none());
    }
}

#[cfg(test)]
mod geonode_tests {
    #[test]
    fn geonode_rows_become_http_proxies_and_socks_only_rows_are_skipped() {
        let text = r#"{"data":[
            {"ip":"203.0.113.7","port":3128,"protocols":["http"]},
            {"ip":"198.51.100.9","port":"8080","protocols":["https","socks5"]},
            {"ip":"192.0.2.4","port":1080,"protocols":["socks5"]},
            {"ip":"","port":3128,"protocols":["http"]},
            {"ip":"203.0.113.8","port":"x","protocols":["http"]}
        ]}"#;
        assert_eq!(
            super::parse_geonode(text),
            vec![
                "http://203.0.113.7:3128".to_string(),
                "http://198.51.100.9:8080".to_string(),
            ]
        );
        assert!(super::parse_geonode("not json").is_empty());
        assert!(super::parse_geonode("{}").is_empty());
    }
}

#[cfg(test)]
mod vpn_tests {
    use super::first_line;

    #[test]
    fn vpn_errors_keep_only_the_first_line() {
        assert_eq!(first_line("\n  Error: account expired\nhelp: run `mullvad account login`\n"), "Error: account expired");
        assert_eq!(first_line("   \n"), "unknown error");
    }
}
