#![forbid(unsafe_code)]

use super::net::{drop_gate_tunnels, on_path, parse_trace_field, run_clean_async};
use super::{TRACE, WARP_DIRECT_PORT, WARP_PORT, load_saved, st, state_dir, warp_stable};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::Value;
use std::io::{Read, Write};
use std::net::{IpAddr, Ipv4Addr, TcpStream};
use std::sync::atomic::{AtomicU64, Ordering};
#[cfg(target_os = "windows")]
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

pub(super) fn warp_proxy() -> String {
    let port = if st().lock().ok().is_some_and(|g| g.warp_tunnel) {
        WARP_DIRECT_PORT
    } else {
        WARP_PORT
    };
    format!("http://127.0.0.1:{port}")
}

fn warp_exe() -> String {
    if cfg!(target_os = "windows") {
        return r"C:\Program Files\Cloudflare\Cloudflare WARP\warp-cli.exe".into();
    }
    if cfg!(target_os = "macos") {
        for c in [
            "/Applications/Cloudflare WARP.app/Contents/MacOS/warp-cli",
            "/Applications/Cloudflare WARP.app/Contents/Resources/warp-cli",
            "/usr/local/bin/warp-cli",
            "/opt/homebrew/bin/warp-cli",
        ] {
            if Path::new(c).exists() {
                return c.into();
            }
        }
    }
    on_path("warp-cli")
}

pub(super) async fn run_warp(args: &[&str]) -> (bool, String) {
    let exe = warp_exe();
    let mut full = vec!["--accept-tos"];
    full.extend_from_slice(args);
    let direct = run_clean_async(&exe, &full, 20_000).await;
    if direct.0 || !cfg!(target_os = "linux") {
        return direct;
    }
    let mut s_args = vec!["-n", exe.as_str()];
    s_args.extend_from_slice(&full);
    let elev = run_clean_async("sudo", &s_args, 20_000).await;
    if elev.0 { elev } else { direct }
}

pub(super) fn warp_tunnel_path() -> PathBuf {
    let arch = if cfg!(target_arch = "aarch64") {
        "arm64"
    } else {
        "x64"
    };
    let name = if cfg!(target_os = "windows") {
        "wireproxy.exe".to_string()
    } else if cfg!(target_os = "linux") {
        format!("wireproxy-linux-{arch}")
    } else {
        format!("wireproxy-darwin-{arch}")
    };
    for dir in crate::host::resource_dirs() {
        let p = dir.join("bin").join(&name);
        if p.exists() {
            return p;
        }
    }
    // Same courtesy Tor already gets: a `wireproxy` the user installed (package manager, PATH entry)
    // is a valid tunnel. Without this, a build whose `resources` directory is missing had no way to
    // find one at all, and the WARP button answered "not available" with a working binary on PATH.
    let found = on_path(&name);
    if Path::new(&found).exists() {
        return PathBuf::from(found);
    }
    PathBuf::from("resources").join("bin").join(name)
}

fn iso_now() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let days = (secs / 86_400) as i64;
    let rem = secs % 86_400;
    let (h, m, s) = (rem / 3600, (rem % 3600) / 60, rem % 60);
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let mo = if mp < 10 { mp + 3 } else { mp - 9 };
    let yr = if mo <= 2 { y + 1 } else { y };
    format!("{yr:04}-{mo:02}-{d:02}T{h:02}:{m:02}:{s:02}.000Z")
}

/// Image name (lower case) of the process with this PID, from `tasklist`. Windows only.
fn process_image(pid: &str) -> Option<String> {
    let filter = format!("PID eq {pid}");
    let mut cmd = Command::new("tasklist");
    cmd.args(["/FI", filter.as_str(), "/FO", "CSV", "/NH"]);
    #[cfg(target_os = "windows")]
    cmd.creation_flags(0x0800_0000);
    let out = cmd.output().ok()?;
    let text = String::from_utf8_lossy(&out.stdout).to_string();
    let first = text.lines().next()?.trim().trim_start_matches('"').to_string();
    let name = first.split('"').next()?.to_ascii_lowercase();
    if name.is_empty() { None } else { Some(name) }
}

/// Frees `port` by killing the process listening on it, but only when its image name contains one
/// of `names` (`tor`, `wireproxy`). Whatever else holds the port is somebody else's program and is
/// left alone; the caller then fails to bind and says so instead of killing it.
pub(crate) fn kill_lingering(port: u16, names: &[&str]) {
    if cfg!(target_os = "windows") {
        let mut cmd = Command::new("netstat");
        cmd.args(["-ano", "-p", "tcp"]);
        #[cfg(target_os = "windows")]
        cmd.creation_flags(0x0800_0000);
        if let Ok(out) = cmd.output() {
            let needle = format!("127.0.0.1:{port}");
            for line in String::from_utf8_lossy(&out.stdout).lines() {
                if line.contains(&needle)
                    && line.contains("LISTENING")
                    && let Some(pid) = line.split_whitespace().last()
                    && pid != "0"
                    && process_image(pid).is_some_and(|image| names.iter().any(|n| image.contains(*n)))
                {
                    let mut k = Command::new("taskkill");
                    k.args(["/PID", pid, "/F", "/T"]);
                    #[cfg(target_os = "windows")]
                    k.creation_flags(0x0800_0000);
                    let _ = k.output();
                }
            }
        }
    } else if let Ok(out) = Command::new("lsof")
        .args(["-ti", &format!("tcp:{port}"), "-sTCP:LISTEN"])
        .output()
    {
        for pid in String::from_utf8_lossy(&out.stdout).split_whitespace() {
            let image = Command::new("ps")
                .args(["-p", pid, "-o", "comm="])
                .output()
                .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_ascii_lowercase())
                .unwrap_or_default();
            if !image.is_empty() && names.iter().any(|n| image.contains(*n)) {
                let _ = Command::new("kill").args(["-9", pid]).output();
            }
        }
    }
}

pub(super) async fn warp_direct_stop() {
    let child = st().lock().ok().and_then(|mut g| g.warp_child.take());
    tokio::task::spawn_blocking(move || {
        if let Some(mut c) = child
            && c.try_wait().ok().flatten().is_none()
        {
            let _ = c.kill();
            let _ = c.wait();
        }
        kill_lingering(WARP_DIRECT_PORT, &["wireproxy"]);
    })
    .await
    .ok();
    // Every stream the gate routed through this tunnel is dead the moment wireproxy goes down:
    // close them so the clients reconnect through whatever answers next, instead of hanging on a
    // socket that will never carry another byte.
    drop_gate_tunnels();
}

pub(crate) fn ready_probe(port: u16, timeout_ms: u64) -> bool {
    let addr = std::net::SocketAddr::from(([127, 0, 0, 1], port));
    let Ok(mut stream) = TcpStream::connect_timeout(&addr, Duration::from_millis(timeout_ms))
    else {
        return false;
    };
    let _ = stream.set_read_timeout(Some(Duration::from_millis(timeout_ms)));
    let _ = stream.set_write_timeout(Some(Duration::from_millis(timeout_ms)));
    if stream
        .write_all(b"CONNECT www.cloudflare.com:443 HTTP/1.1\r\nHost: www.cloudflare.com:443\r\n\r\n")
        .is_err()
    {
        return false;
    }
    let mut buf = [0u8; 32];
    let Ok(n) = stream.read(&mut buf) else {
        return false;
    };
    let head = String::from_utf8_lossy(&buf[..n]);
    head.starts_with("HTTP/1.1 200") || head.starts_with("HTTP/1.0 200")
}

fn read_warp_log() -> String {
    std::fs::read_to_string(state_dir().join("warp-direct.log")).unwrap_or_default()
}

/// The last lines of wireproxy's log without its `DEBUG:` and timestamp prefixes, for messages.
fn tail_warp_log() -> String {
    let log = read_warp_log();
    let lines: Vec<_> = log.trim().lines().map(clean_log_line).collect();
    let start = lines.len().saturating_sub(2);
    lines[start..].join(" / ")
}

fn clean_log_line(line: &str) -> &str {
    let l = line.strip_prefix("DEBUG: ").unwrap_or(line);
    let mut parts = l.splitn(3, ' ');
    match (parts.next(), parts.next(), parts.next()) {
        (Some(date), Some(_time), Some(rest)) if date.len() == 10 && date.as_bytes()[4] == b'/' => rest,
        _ => l,
    }
}

pub(crate) const WARP_MTU: u16 = 1280;
pub(crate) const WARP_KEEPALIVE_SECS: u16 = 15;

/// Networks that block WARP often block a specific anycast IP or UDP port, or drop larger
/// WireGuard packets (PPPoE / mobile hotspot / VLAN MTU) or idle NAT sessions.
/// Keeping MTU at 1280, Keepalive at 15s, and trying multiple Cloudflare anycast IPs and ports
/// handles restrictive Wi-Fi networks without losing established streams mid-answer.
pub(crate) const WARP_ENDPOINTS: [&str; 12] = [
    "162.159.192.1:2408",
    "162.159.195.1:2408",
    "162.159.192.1:4198",
    "162.159.192.1:1701",
    "188.114.97.1:4500",
    "162.159.192.1:4500",
    "162.159.193.1:2408",
    "188.114.96.1:2408",
    "162.159.192.1:500",
    "162.159.193.1:500",
    "162.159.193.1:4500",
    "162.159.192.1:854",
];

/// The four endpoints tried before the wider pool; used when the hardening is off.
const LEGACY_WARP_ENDPOINTS: [&str; 4] = [
    "162.159.192.1:2408",
    "162.159.192.1:500",
    "162.159.192.1:1701",
    "162.159.192.1:4500",
];

const DEFAULT_WARP_HOST: &str = "engage.cloudflareclient.com:2408";

pub(crate) fn build_wireproxy_conf(
    addr_line: &str,
    private_key: &str,
    peer_key: &str,
    endpoint: &str,
    port: u16,
    stable: bool,
) -> String {
    let (mtu, keepalive) = if stable {
        (format!("MTU = {WARP_MTU}\n"), format!("PersistentKeepalive = {WARP_KEEPALIVE_SECS}\n"))
    } else {
        (String::new(), String::new())
    };
    format!(
        "# Generated by OpenCode Infinite. Delete this file to force a new registration.\n[Interface]\nAddress = {addr_line}\nPrivateKey = {private_key}\nDNS = 1.1.1.1\n{mtu}\n[Peer]\nPublicKey = {peer_key}\nEndpoint = {endpoint}\nAllowedIPs = 0.0.0.0/0, ::/0\n{keepalive}\n[HTTP]\nBindAddress = 127.0.0.1:{port}\n"
    )
}

pub(crate) fn endpoint_candidates(saved_ep: &str, stable: bool) -> Vec<String> {
    let all: &[&str] = if stable { &WARP_ENDPOINTS } else { &LEGACY_WARP_ENDPOINTS };
    let mut endpoints = Vec::with_capacity(all.len() + 1);
    // Under hardening, skip engage.cloudflareclient.com:2408 ahead of WARP_ENDPOINTS since it
    // resolves to 162.159.192.1:2408 and duplicates WARP_ENDPOINTS[0].
    if !saved_ep.is_empty() && (!stable || saved_ep != DEFAULT_WARP_HOST) {
        endpoints.push(saved_ep.to_string());
    }
    for &ep in all {
        if ep != saved_ep {
            endpoints.push(ep.to_string());
        }
    }
    endpoints
}

fn remember_endpoint(ep: &str) {
    if !ep.is_empty()
        && ep != DEFAULT_WARP_HOST
        && let Ok(mut g) = st().lock()
    {
        g.last_warp_endpoint = Some(ep.to_string());
    }
}

fn remembered_endpoint() -> Option<String> {
    st().lock().ok().and_then(|g| g.last_warp_endpoint.clone())
}

pub(crate) async fn register_warp_profile() -> Result<Value, String> {
    use x25519_dalek::{PublicKey, StaticSecret};
    let secret = StaticSecret::random_from_rng(rand_core::OsRng);
    let pubkey = STANDARD.encode(PublicKey::from(&secret).as_bytes());
    let privkey = STANDARD.encode(secret.to_bytes());
    let payload = serde_json::json!({
        "key": pubkey,
        "install_id": "",
        "fcm_token": "",
        "tos": iso_now(),
        "model": "PC",
        "serial_number": "",
        "locale": "en_US",
        "type": if cfg!(windows) { "Windows" } else if cfg!(target_os = "macos") { "macOS" } else { "Linux" },
        "warp_enabled": true
    });
    let send_reg = |ipv4_only: bool| {
        let payload = payload.clone();
        async move {
            let mut builder = reqwest::Client::builder()
                .no_proxy()
                .timeout(Duration::from_secs(30));
            if ipv4_only {
                builder = builder.local_address(IpAddr::V4(Ipv4Addr::UNSPECIFIED));
            }
            let client = builder.build().map_err(|e| e.to_string())?;
            client
                .post("https://api.cloudflareclient.com/v0a2158/reg")
                .header("Content-Type", "application/json")
                .header("CF-Client-Version", "a-6.10-2158")
                .header("User-Agent", "okhttp/3.12.1")
                .header("Accept", "application/json")
                .json(&payload)
                .send()
                .await
                .map_err(|e| e.to_string())
        }
    };
    let unreachable = || {
        "Could not reach Cloudflare to register WARP. This network may block it: try Psiphon or Lantern."
            .to_string()
    };
    // A burst of rotations is exactly what Cloudflare rate-limits: 429 (or a 5xx during an
    // outage) means "not now", not "never". Backing off here is what keeps a refused
    // registration from becoming a failed rotation and a run of probe sessions in a row.
    let mut last_err = unreachable();
    let mut refused_429 = false;
    for attempt in 0..3u32 {
        // The direct attempt first, then IPv4-only: some networks break IPv6 without saying so.
        let resp = match send_reg(false).await {
            Ok(r) => r,
            Err(_) => match send_reg(true).await {
                Ok(r) => r,
                Err(_) => {
                    last_err = unreachable();
                    if attempt < 2 {
                        tokio::time::sleep(Duration::from_secs(1)).await;
                    }
                    continue;
                }
            },
        };
        let status = resp.status().as_u16();
        let retry_after = resp
            .headers()
            .get("retry-after")
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.trim().parse::<u64>().ok());
        let body: Value = resp.json().await.unwrap_or(Value::Null);
        let addr = body["config"]["interface"]["addresses"]["v4"]
            .as_str()
            .unwrap_or("");
        let addr6 = body["config"]["interface"]["addresses"]["v6"]
            .as_str()
            .unwrap_or("");
        let pk = body["config"]["peers"][0]["public_key"]
            .as_str()
            .unwrap_or("");
        let ep = body["config"]["peers"][0]["endpoint"]["host"]
            .as_str()
            .unwrap_or("");
        if (200..300).contains(&status) && !addr.is_empty() && !pk.is_empty() && !ep.is_empty() {
            return Ok(serde_json::json!({
                "privateKey": privkey,
                "address": addr,
                "address6": addr6,
                "peerKey": pk,
                "endpoint": ep,
            }));
        }
        last_err = if (200..300).contains(&status) {
            format!("Cloudflare answered the WARP registration without an address (HTTP {status}).")
        } else if status == 429 {
            refused_429 = true;
            "Cloudflare refused the WARP registration (HTTP 429, rate limited).".to_string()
        } else {
            format!("Cloudflare refused the WARP registration (HTTP {status}).")
        };
        match registration_retry_delay(status, attempt, retry_after) {
            Some(d) => tokio::time::sleep(d).await,
            None => {
                if refused_429 {
                    // The mint itself is what the limiter counts. Pausing it keeps the rotation on
                    // the bundled tunnel's cached profile instead of digging the block deeper.
                    mark_registration_blocked();
                }
                return Err(last_err);
            }
        }
    }
    Err(last_err)
}

/// How long to wait before asking Cloudflare for a registration again. `None` means the answer is
/// final: a 4xx that is not 429, a success with a bad body, or the last attempt.
fn registration_retry_delay(
    status: u16,
    attempt: u32,
    retry_after: Option<u64>,
) -> Option<Duration> {
    if attempt >= 2 {
        return None;
    }
    let base = match status {
        429 => 3,
        500..=599 => 1,
        _ => return None,
    };
    // Never wait longer than ten seconds: the person is waiting on the rotation.
    Some(Duration::from_secs(
        retry_after.map(|s| s.min(10)).unwrap_or(base * (attempt as u64 + 1)),
    ))
}

async fn verify_tunnel_trace(
    port: u16,
    cancel_at: Option<u64>,
) -> Result<Option<(String, Option<String>)>, String> {
    // Off: no per-endpoint HTTPS check, as before; the caller waits for the proxy instead.
    if !warp_stable() {
        return Ok(None);
    }
    let deadline = Instant::now() + Duration::from_secs(7);
    while Instant::now() < deadline {
        if super::is_cancelled(cancel_at) {
            return Err("Stopped.".into());
        }
        if let Some(found) = trace_warp_on(port).await {
            return Ok(Some(found));
        }
        if super::net::curl_missing() {
            return Ok(None);
        }
        if super::cancellable_sleep(Duration::from_millis(250), cancel_at).await {
            return Err("Stopped.".into());
        }
    }
    Err(String::new())
}

async fn try_profile_endpoints(
    exe: &Path,
    conf_f: &Path,
    log_f: &Path,
    state_f: &Path,
    port: u16,
    profile: &Value,
    max_endpoints: Option<usize>,
    cancel_at: Option<u64>,
) -> Result<Option<(String, Option<String>)>, String> {
    let pk = profile["privateKey"].as_str().unwrap_or("");
    let peer = profile["peerKey"].as_str().unwrap_or("");
    let saved_ep = profile["endpoint"].as_str().unwrap_or("");
    let a4 = profile["address"].as_str().unwrap_or("");
    let a6 = profile["address6"].as_str().filter(|s| !s.is_empty());
    let addr_line = a6.map_or_else(|| format!("{a4}/32"), |v6| format!("{a4}/32, {v6}/128"));
    let stable = warp_stable();
    let mut endpoints = endpoint_candidates(saved_ep, stable);
    if stable && let Some(limit) = max_endpoints {
        endpoints.truncate(limit);
    }
    for ep in &endpoints {
        if super::is_cancelled(cancel_at) {
            warp_direct_stop().await;
            return Err("Stopped.".into());
        }
        let conf = build_wireproxy_conf(&addr_line, pk, peer, ep, port, stable);
        let _ = std::fs::write(conf_f, conf);
        match spawn_warp_tunnel(exe, conf_f, log_f, port, cancel_at).await {
            Ok(()) => match verify_tunnel_trace(port, cancel_at).await {
                Ok(found) => {
                    if stable {
                        remember_endpoint(ep);
                        // Persist only verified working profiles so a dud registration never
                        // poisons warp-direct.json across restarts or rotations.
                        let mut verified = profile.clone();
                        verified["endpoint"] = Value::String(ep.clone());
                        write_state_profile(state_f, &verified);
                    } else if ep != saved_ep
                        && let Ok(txt) = std::fs::read_to_string(state_f)
                        && let Ok(mut v) = serde_json::from_str::<Value>(&txt)
                        // Indexing with `v["profile"]["endpoint"]` panics when the file holds
                        // `{}` or `"profile": null`; a malformed file must be skipped, not fatal.
                        && let Some(profile) = v.get_mut("profile").and_then(Value::as_object_mut)
                    {
                        profile.insert("endpoint".into(), Value::String(ep.clone()));
                        let _ = std::fs::write(state_f, v.to_string());
                    }
                    return Ok(found);
                }
                Err(msg) => {
                    warp_direct_stop().await;
                    if super::is_cancelled(cancel_at) || msg == "Stopped." {
                        return Err("Stopped.".into());
                    }
                }
            },
            Err(Some(e)) => {
                warp_direct_stop().await;
                return Err(e);
            }
            Err(None) => warp_direct_stop().await,
        }
    }
    Err(format!(
        "Cloudflare did not answer the WARP handshake or HTTPS check on any address ({}). This network may block WARP: try Psiphon or Lantern, or Change IP for a new WARP registration.",
        endpoints.join(", ")
    ))
}

fn read_cached_profile(state_f: &Path) -> Option<Value> {
    let txt = std::fs::read_to_string(state_f).ok()?;
    let v = serde_json::from_str::<Value>(&txt).ok()?;
    v["profile"]["address6"]
        .as_str()
        .is_some_and(|s| !s.is_empty())
        .then(|| v["profile"].clone())
}

fn seed_endpoint(mut profile: Value, ep: Option<&str>) -> Value {
    if let Some(ep) = ep.filter(|s| !s.is_empty() && *s != DEFAULT_WARP_HOST) {
        profile["endpoint"] = Value::String(ep.to_string());
    }
    profile
}

fn write_state_profile(state_f: &Path, profile: &Value) {
    let _ = std::fs::write(
        state_f,
        serde_json::json!({ "profile": profile, "registeredAt": iso_now() }).to_string(),
    );
}

pub(super) async fn warp_direct_start(
    port: u16,
    force_new: bool,
    cancel_at: Option<u64>,
) -> Result<Option<(String, Option<String>)>, String> {
    if super::is_cancelled(cancel_at) {
        return Err("Stopped.".into());
    }
    let exe = warp_tunnel_path();
    if !exe.exists() {
        return Err("The WARP tunnel (wireproxy) is missing from this build.".into());
    }
    let state_f = state_dir().join("warp-direct.json");
    let _ = std::fs::create_dir_all(state_dir());
    let conf_f = state_dir().join("warp-direct.conf");
    let log_f = state_dir().join("warp-direct.log");

    // A rotation registers the new device BEFORE the live tunnel is put down: when Cloudflare
    // refuses the registration (429 during a burst, an outage), the connection the person is
    // using stays exactly as it was instead of WARP going dark with nothing to fall back to.
    let prev_profile = read_cached_profile(&state_f);
    let preferred_ep = prev_profile
        .as_ref()
        .and_then(|p| p["endpoint"].as_str())
        .filter(|s| !s.is_empty() && *s != DEFAULT_WARP_HOST)
        .map(ToOwned::to_owned)
        .or_else(remembered_endpoint);
    let fresh = if force_new {
        match register_warp_profile().await {
            Ok(p) => Some(seed_endpoint(p, preferred_ep.as_deref())),
            Err(e) => {
                if prev_profile.is_some() {
                    // Nothing was touched: the tunnel that was up is still up and still answers.
                    return Err(format!(
                        "Could not get a new WARP address ({e}). The previous WARP connection is still on."
                    ));
                }
                return Err(e);
            }
        }
    } else {
        None
    };

    warp_direct_stop().await;
    if force_new {
        let _ = std::fs::remove_file(&state_f);
    }
    let profile = match fresh {
        Some(p) => {
            write_state_profile(&state_f, &p);
            p
        }
        None => match prev_profile.clone() {
            Some(p) => p,
            None => {
                let p = match register_warp_profile().await {
                    Ok(p) => p,
                    Err(e) => {
                        if let Ok(mut g) = st().lock() {
                            g.warp_tunnel = false;
                        }
                        return Err(e);
                    }
                };
                write_state_profile(&state_f, &p);
                p
            }
        },
    };
    match try_profile_endpoints(&exe, &conf_f, &log_f, &state_f, port, &profile, None, cancel_at).await
    {
        Ok(found) => Ok(found),
        Err(first_err) => {
            if super::is_cancelled(cancel_at) || first_err == "Stopped." {
                return Err("Stopped.".into());
            }
            // The address Cloudflare handed out may not answer on this network. One more
            // registration, then the profile that was working before: an address that answers
            // beats a failed rotation that also loses the previous connection.
            if let Ok(backup) = register_warp_profile().await {
                let backup = seed_endpoint(backup, preferred_ep.as_deref());
                if let Ok(found) = try_profile_endpoints(
                    &exe, &conf_f, &log_f, &state_f, port, &backup, None, cancel_at,
                )
                .await
                {
                    return Ok(found);
                }
            }
            if let Some(prev) = prev_profile
                && !super::is_cancelled(cancel_at)
                && let Ok(found) = try_profile_endpoints(
                    &exe, &conf_f, &log_f, &state_f, port, &prev, Some(3), cancel_at,
                )
                .await
            {
                write_state_profile(&state_f, &prev);
                if let Ok(mut g) = st().lock() {
                    g.warp_tunnel = true;
                }
                return Ok(found);
            }
            if let Ok(mut g) = st().lock() {
                g.warp_tunnel = false;
            }
            Err(first_err)
        }
    }
}

/// Starts wireproxy with `conf_f` and waits until its HTTP port carries a request.
/// `Err(None)`: Cloudflare never answered the handshake, so another endpoint may work.
/// `Err(Some(_))`: a failure a different endpoint would not fix.
async fn spawn_warp_tunnel(
    exe: &std::path::Path,
    conf_f: &std::path::Path,
    log_f: &std::path::Path,
    port: u16,
    cancel_at: Option<u64>,
) -> Result<(), Option<String>> {
    // A second try only when the port was taken: a tunnel left over from another start (or another
    // copy of the app starting WARP at the same moment) is put down, and this one binds again.
    'start: for attempt in 0..2 {
        let _ = std::fs::write(log_f, "");
        let log_out = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(log_f)
            .ok();
        let mut cmd = Command::new(exe);
        cmd.args(["-c", &conf_f.to_string_lossy()])
            .stdin(Stdio::null());
        if let Some(f) = log_out
            && let Ok(f2) = f.try_clone()
        {
            cmd.stdout(Stdio::from(f)).stderr(Stdio::from(f2));
        } else {
            cmd.stdout(Stdio::null()).stderr(Stdio::null());
        }
        #[cfg(target_os = "windows")]
        cmd.creation_flags(0x0800_0000);
        let child = cmd.spawn().map_err(|e| Some(e.to_string()))?;
        if let Ok(mut g) = st().lock() {
            g.warp_child = Some(child);
        }

        let started = Instant::now();
        let stable = warp_stable();
        let handshake_deadline = started + Duration::from_millis(5_500);
        let deadline = started + Duration::from_secs(if stable { 10 } else { 25 });
        while Instant::now() < deadline {
            if super::is_cancelled(cancel_at) {
                return Err(Some("Stopped.".into()));
            }
            let alive = st()
                .lock()
                .ok()
                .and_then(|mut g| {
                    g.warp_child
                        .as_mut()
                        .map(|c| c.try_wait().ok().flatten().is_none())
                })
                .unwrap_or(false);
            if !alive {
                let said = tail_warp_log();
                if attempt == 0 && port_taken(&said) {
                    let _ = tokio::task::spawn_blocking(move || kill_lingering(port, &["wireproxy"])).await;
                    tokio::time::sleep(Duration::from_millis(500)).await;
                    continue 'start;
                }
                if port_taken(&said) {
                    return Err(Some(format!(
                        "Port {port} is used by another program (another copy of this app?). Close it or pick another mode."
                    )));
                }
                return Err(Some(format!("The WARP tunnel stopped as soon as it started: {said}")));
            }
            let log = read_warp_log();
            // wireproxy logs "Handshake did not complete after 5 seconds" on the first miss;
            // bail quickly so blocked UDP ports fail over without wasting the full deadline.
            if started.elapsed() > Duration::from_secs(if stable { 5 } else { 8 })
                && handshake_unanswered(&log)
            {
                return Err(None);
            }
            if stable {
                // Wait for the handshake response before sending ready_probe so early CONNECT
                // requests do not jam wireproxy's DNS resolver into 5s i/o timeouts.
                if !log.contains("Received handshake response") {
                    if Instant::now() >= handshake_deadline {
                        return Err(None);
                    }
                    tokio::time::sleep(Duration::from_millis(100)).await;
                    continue;
                }
                if started.elapsed() > Duration::from_secs(7) && log.contains("i/o timeout") {
                    return Err(None);
                }
            }
            let left = deadline
                .saturating_duration_since(Instant::now())
                .as_millis() as u64;
            if tokio::task::spawn_blocking(move || ready_probe(port, left.clamp(250, 2_000)))
                .await
                .unwrap_or(false)
            {
                return Ok(());
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        if !read_warp_log().contains("Received handshake response") {
            return Err(None);
        }
        if stable {
            return Err(None);
        }
        return Err(Some(format!(
            "The WARP tunnel did not answer in time: {}",
            tail_warp_log()
        )));
    }
    Err(Some("The WARP tunnel could not start.".into()))
}

pub(crate) fn handshake_unanswered(log: &str) -> bool {
    log.contains("Handshake did not complete") && !log.contains("Received handshake response")
}

/// wireproxy's own words when its HTTP port is held: Go's Unix text, and Windows' WSAEADDRINUSE.
pub(super) fn port_taken(log: &str) -> bool {
    log.contains("address already in use") || log.contains("Only one usage of each socket address")
}

fn warp_engine() -> String {
    if std::env::var("OPENCODE_INFINITE_WARP").ok().as_deref() == Some("direct") {
        return "builtin".into();
    }
    load_saved().warp_engine
}

/// The engine the person picked is the one used. "Built in" is always the bundled tunnel, even with
/// the Cloudflare app installed and connected; only "Automatic" lets the app (or a rotation that
/// asked for it) take over.
async fn should_warp_direct() -> bool {
    let engine = warp_engine();
    if engine == "builtin" {
        return warp_tunnel_path().exists();
    }
    if engine == "auto" {
        let (prefer_client, client_down) = st()
            .lock()
            .map(|g| (g.prefer_warp_client, g.warp_client_failed))
            .unwrap_or((false, false));
        if prefer_client {
            return false;
        }
        if warp_stable() && client_down && warp_tunnel_path().exists() {
            return true;
        }
    }
    if run_warp(&["status"]).await.0 {
        return false;
    }
    warp_tunnel_path().exists()
}

/// Starts the bundled tunnel and waits for its first answer.
async fn connect_builtin(force_new: bool, cancel_at: Option<u64>) -> (Value, Option<String>) {
    if super::is_cancelled(cancel_at) {
        return (serde_json::json!({ "ok": false, "stopped": true, "message": "Stopped." }), None);
    }
    // No gate streams are dropped here: a failed rotation keeps the live tunnel, and the streams
    // only have to go once the exit address really changed (`remember_result` does that).
    let found = match warp_direct_start(WARP_DIRECT_PORT, force_new, cancel_at).await {
        Ok(f) => f,
        Err(e) => {
            let stopped = e == "Stopped." || super::is_cancelled(cancel_at);
            return (
                serde_json::json!({ "ok": false, "stopped": stopped, "message": e }),
                None,
            );
        }
    };
    if let Ok(mut g) = st().lock() {
        g.warp_tunnel = true;
    }
    let verified = match found {
        Some(pair) => Some(pair),
        None => wait_warp_proxy(cancel_at).await,
    };
    if super::is_cancelled(cancel_at) {
        if let Ok(mut g) = st().lock() {
            g.warp_tunnel = false;
        }
        warp_direct_stop().await;
        return (serde_json::json!({ "ok": false, "stopped": true, "message": "Stopped." }), None);
    }
    match verified {
        Some((ip, loc)) => (
            serde_json::json!({ "ok": true, "ip": ip, "message": "WARP active (built in)" }),
            loc,
        ),
        None => {
            // Put it down: a tunnel left listening would make the next click look already active.
            if let Ok(mut g) = st().lock() {
                g.warp_tunnel = false;
            }
            warp_direct_stop().await;
            (
                serde_json::json!({ "ok": false, "message": "The built-in WARP tunnel started but does not answer." }),
                None,
            )
        }
    }
}

/// The Cloudflare app failed (no registration, it will not run as a proxy on 40000, or it does not
/// answer). Under "Automatic" the bundled tunnel takes over instead of WARP failing outright.
async fn client_failed(res: Value, cancel_at: Option<u64>) -> (Value, Option<String>) {
    if warp_engine() == "client" || !warp_tunnel_path().exists() {
        return (res, None);
    }
    if let Ok(mut g) = st().lock() {
        g.prefer_warp_client = false;
        g.warp_client_failed = true;
    }
    run_warp(&["disconnect"]).await;
    // The Stop token goes through: the fallback is a registration plus up to twelve endpoint
    // attempts, and a Stop pressed while the Cloudflare app was failing used to be ignored for all
    // of it.
    connect_builtin(false, cancel_at).await
}

/// The trace says the request went through WARP: `warp=on`, `warp=plus` (WARP+), anything but `off`.
fn warp_traced(trace: &str) -> bool {
    parse_trace_field(trace, "warp").is_some_and(|v| v != "off")
}

async fn trace_warp_on(port: u16) -> Option<(String, Option<String>)> {
    let wp = format!("http://127.0.0.1:{port}");
    let (ok, out) = run_clean_async("curl", &["-s", "-m", "5", "-x", &wp, TRACE], 7_000).await;
    if !ok || !warp_traced(&out) {
        return None;
    }
    let ip = parse_trace_field(&out, "ip")?;
    Some((ip, parse_trace_field(&out, "loc")))
}

pub(super) async fn trace_warp() -> Option<(String, Option<String>)> {
    let port = if st().lock().ok().is_some_and(|g| g.warp_tunnel) {
        WARP_DIRECT_PORT
    } else {
        WARP_PORT
    };
    trace_warp_on(port).await
}

async fn wait_warp_proxy(cancel_at: Option<u64>) -> Option<(String, Option<String>)> {
    let deadline = Instant::now() + Duration::from_secs(30);
    while Instant::now() < deadline {
        if super::is_cancelled(cancel_at) {
            return None;
        }
        if let Some(found) = trace_warp().await {
            return Some(found);
        }
        if super::cancellable_sleep(Duration::from_millis(250), cancel_at).await {
            return None;
        }
    }
    None
}

pub(super) async fn connect_warp() -> (Value, Option<String>) {
    connect_warp_cancellable(None).await
}

async fn connect_warp_cancellable(cancel_at: Option<u64>) -> (Value, Option<String>) {
    if super::is_cancelled(cancel_at) {
        return (serde_json::json!({ "ok": false, "stopped": true, "message": "Stopped." }), None);
    }
    if should_warp_direct().await {
        return connect_builtin(false, cancel_at).await;
    }
    // The bundled tunnel is put down so the app's proxy on 40000 is what answers.
    warp_direct_stop().await;
    if let Ok(mut g) = st().lock() {
        g.warp_tunnel = false;
    }
    if !run_warp(&["status"]).await.0 {
        return (
            serde_json::json!({ "ok": false, "message": "WARP is not available: the Cloudflare app is not installed and the built-in tunnel is missing." }),
            None,
        );
    }
    let mut reg_ok = run_warp(&["registration", "show"]).await.0;
    if !reg_ok {
        // A refused registration means the IP is already on Cloudflare's limiter: retrying sooner
        // than the window only re-triggers it (six fresh keys in 42 seconds is what burned the
        // user's machine into a permanent 429). Two attempts, ten seconds apart, then the bundled
        // tunnel or the next engine mode takes over.
        if registration_blocked() {
            return client_failed(serde_json::json!({
                "ok": false,
                "message": "Cloudflare is refusing new WARP registrations from this network right now (HTTP 429). The built-in tunnel or another mode takes over; try Change IP again later."
            }), cancel_at).await;
        }
        for wait_ms in [0u64, 10_000] {
            if wait_ms > 0
                && super::cancellable_sleep(Duration::from_millis(wait_ms), cancel_at).await
            {
                return (serde_json::json!({ "ok": false, "stopped": true, "message": "Stopped." }), None);
            }
            let (new_ok, new_out) = run_warp(&["registration", "new"]).await;
            if new_ok {
                reg_ok = true;
                break;
            }
            if registration_refused(&new_out) {
                mark_registration_blocked();
                break;
            }
        }
    }
    if !reg_ok {
        return client_failed(serde_json::json!({ "ok": false, "message": "Could not create a WARP registration (Cloudflare is refusing new ones for now)." }), cancel_at).await;
    }
    remember_client_mode().await;
    run_warp(&["mode", "proxy"]).await;
    let port_s = WARP_PORT.to_string();
    run_warp(&["proxy", "port", &port_s]).await;
    if !run_warp(&["connect"]).await.0 {
        return client_failed(serde_json::json!({ "ok": false, "message": "warp-cli connect failed." }), cancel_at).await;
    }
    match wait_warp_proxy(cancel_at).await {
        Some((ip, loc)) => (
            serde_json::json!({ "ok": true, "ip": ip, "message": "WARP active" }),
            loc,
        ),
        None if super::is_cancelled(cancel_at) => (
            serde_json::json!({ "ok": false, "stopped": true, "message": "Stopped." }),
            None,
        ),
        None => {
            client_failed(serde_json::json!({ "ok": false, "message": "WARP does not answer on 127.0.0.1:40000." }), cancel_at).await
        }
    }
}

/// The app's mode before it was put in proxy mode, as a `warp-cli mode` argument, from the
/// `Mode:` line of `warp-cli settings`. None when it already is a proxy or the name is unknown.
fn client_mode_arg(settings: &str) -> Option<&'static str> {
    let line = settings.lines().find(|l| l.contains("Mode:"))?;
    let name = line.split("Mode:").nth(1)?.split_whitespace().next()?;
    match name {
        "Warp" => Some("warp"),
        "DnsOverHttps" => Some("doh"),
        "WarpWithDnsOverHttps" => Some("warp+doh"),
        "DnsOverTls" => Some("dot"),
        "WarpWithDnsOverTls" => Some("warp+dot"),
        "TunnelOnly" => Some("tunnel_only"),
        _ => None,
    }
}

/// Notes the app's mode and connection once, before the first `mode proxy`, so leaving WARP can
/// give the person their app back the way it was.
async fn remember_client_mode() {
    if st().lock().ok().is_some_and(|g| g.warp_client_prev.is_some()) {
        return;
    }
    let (_, settings) = run_warp(&["settings"]).await;
    let Some(mode) = client_mode_arg(&settings) else {
        return;
    };
    // "Status update: Connected"; "Disconnected" has no capital C.
    let connected = run_warp(&["status"]).await.1.contains("Connected");
    if let Ok(mut g) = st().lock() {
        g.warp_client_prev = Some((mode.to_string(), connected));
    }
}

/// Puts the Cloudflare app back in the mode it had before this app switched it to proxy mode.
pub(super) async fn restore_client_mode() {
    let Some((mode, connected)) = st().lock().ok().and_then(|mut g| g.warp_client_prev.take())
    else {
        return;
    };
    if !connected {
        run_warp(&["disconnect"]).await;
    }
    run_warp(&["mode", &mode]).await;
}

/// Only a free registration is thrown away to get a new address. WARP+ and Teams (or an output
/// this does not recognise) are the person's enrollment, so those rotate by reconnecting.
fn registration_is_free(show: &str) -> bool {
    show.lines().any(|l| {
        let l = l.to_ascii_lowercase();
        l.contains("account type") && l.contains("free")
    })
}

/// Cloudflare rate-limits new device registrations per exit IP (HTTP 429 on `ConsumerRegistration`).
/// Every retry with a fresh key re-triggers the limiter and digs the block deeper — the user log
/// showed nine refused registrations in seven minutes with the daemon left unregistered. Once a
/// refusal comes back, registration pauses for this long and the bundled tunnel (a cached profile
/// reconnects without the API) or another engine mode carries the traffic instead.
const REG_BLOCK_MS: u64 = 15 * 60_000;
static REG_BLOCKED_UNTIL: AtomicU64 = AtomicU64::new(0);

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// True while a refused registration is still fresh enough that another one would only re-trigger
/// the limiter.
pub(super) fn registration_blocked() -> bool {
    now_ms() < REG_BLOCKED_UNTIL.load(Ordering::Relaxed)
}

fn mark_registration_blocked() {
    REG_BLOCKED_UNTIL.store(now_ms() + REG_BLOCK_MS, Ordering::Relaxed);
}

/// The shapes a refusal takes: warp-cli's API error text and the bundled tunnel's own register
/// error ("Cloudflare refused the WARP registration (HTTP 429).").
fn registration_refused(out: &str) -> bool {
    let l = out.to_ascii_lowercase();
    l.contains("429") || l.contains("rate limit") || l.contains("too many requests") || l.contains("exceeded")
}

pub(super) async fn new_warp_registration() -> (Value, Option<String>) {
    new_warp_registration_cancellable(None).await
}

async fn new_warp_registration_cancellable(cancel_at: Option<u64>) -> (Value, Option<String>) {
    if super::is_cancelled(cancel_at) {
        return (serde_json::json!({ "ok": false, "stopped": true, "message": "Stopped." }), None);
    }
    if should_warp_direct().await {
        return connect_builtin(true, cancel_at).await;
    }
    warp_direct_stop().await;
    if let Ok(mut g) = st().lock() {
        g.warp_tunnel = false;
    }
    run_warp(&["disconnect"]).await;
    drop_gate_tunnels();
    // Deleting the registration to mint a new one is exactly the call Cloudflare rate-limits, and
    // the machine ends up with no registration at all when it is refused. While the block is
    // fresh, rotate through the bundled tunnel instead: a cached profile reconnects without the
    // registration API, and Auto falls through to Psiphon or Lantern for a genuinely new exit.
    if registration_blocked() {
        return connect_builtin(true, cancel_at).await;
    }
    if registration_is_free(&run_warp(&["registration", "show"]).await.1) {
        run_warp(&["registration", "delete"]).await;
        for _ in 0..15 {
            if super::is_cancelled(cancel_at) {
                return (serde_json::json!({ "ok": false, "stopped": true, "message": "Stopped." }), None);
            }
            if !run_warp(&["registration", "show"]).await.0 {
                break;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    }
    connect_warp_cancellable(cancel_at).await
}

pub(super) async fn rotate_warp_cancellable(cancel_at: Option<u64>) -> Value {
    let want = load_saved().country;
    let tries = if want.is_empty() { 1 } else { 8 };
    let mut last = serde_json::json!({ "ok": false, "message": "" });
    let mut last_loc = None;
    for attempt in 1..=tries {
        if super::is_cancelled(cancel_at) {
            return serde_json::json!({ "ok": false, "stopped": true, "message": "Stopped." });
        }
        let (res, loc) = new_warp_registration_cancellable(cancel_at).await;
        last = res;
        last_loc = loc;
        if last["stopped"].as_bool() == Some(true) || last["ok"].as_bool() != Some(true) {
            return last;
        }
        // Eight tries are eight fresh registrations; once the limiter answers, the rest of the
        // loop is only more fuel.
        if registration_blocked() {
            return last;
        }
        if want.is_empty()
            || last_loc
                .as_deref()
                .is_some_and(|l| l.eq_ignore_ascii_case(&want))
        {
            if !want.is_empty() {
                let msg = format!(
                    "{} ({want}, try {attempt})",
                    last["message"].as_str().unwrap_or("")
                );
                last["message"] = Value::String(msg);
            }
            return last;
        }
    }
    let ip = last["ip"].as_str().unwrap_or("");
    let l = last_loc.as_deref().unwrap_or("?");
    serde_json::json!({
        "ok": false,
        "ip": ip,
        "message": format!("No {want} exit after {tries} tries (last: {l}, IP {ip}).")
    })
}

#[cfg(test)]
mod tests {
    use super::{
        WARP_ENDPOINTS, build_wireproxy_conf, clean_log_line, client_mode_arg, endpoint_candidates,
        handshake_unanswered, registration_blocked, registration_is_free, registration_refused,
        registration_retry_delay, warp_traced,
    };

    #[test]
    fn a_refused_registration_waits_before_asking_again() {
        use std::time::Duration;
        // 429 and 5xx are "not now": back off, a little longer on the second try.
        assert_eq!(registration_retry_delay(429, 0, None), Some(Duration::from_secs(3)));
        assert_eq!(registration_retry_delay(429, 1, None), Some(Duration::from_secs(6)));
        assert_eq!(registration_retry_delay(503, 0, None), Some(Duration::from_secs(1)));
        assert_eq!(registration_retry_delay(503, 1, None), Some(Duration::from_secs(2)));
        // The last attempt is final, and a refusal that is not "not now" is reported at once.
        assert_eq!(registration_retry_delay(429, 2, None), None);
        assert_eq!(registration_retry_delay(403, 0, None), None);
        assert_eq!(registration_retry_delay(200, 0, None), None);
    }

    #[test]
    fn retry_after_from_cloudflare_is_honoured_up_to_ten_seconds() {
        use std::time::Duration;
        assert_eq!(registration_retry_delay(429, 0, Some(7)), Some(Duration::from_secs(7)));
        assert_eq!(registration_retry_delay(429, 0, Some(60)), Some(Duration::from_secs(10)));
    }

    #[test]
    fn a_refused_registration_is_recognised_in_both_error_shapes() {
        assert!(registration_refused("Cloudflare refused the WARP registration (HTTP 429)."));
        assert!(registration_refused("Error: API returned rate limit response"));
        assert!(registration_refused("too many requests"));
        assert!(!registration_refused("Cloudflare refused the WARP registration (HTTP 500)."));
        assert!(!registration_refused("Unable to reach the Cloudflare API."));
        assert!(!registration_refused(""));
    }

    #[test]
    fn the_registration_block_expires_on_its_own() {
        use super::{REG_BLOCK_MS, now_ms};
        assert!(!registration_blocked());
        super::REG_BLOCKED_UNTIL.store(now_ms() + REG_BLOCK_MS - 1_000, std::sync::atomic::Ordering::Relaxed);
        assert!(registration_blocked());
        super::REG_BLOCKED_UNTIL.store(now_ms() - 1, std::sync::atomic::Ordering::Relaxed);
        assert!(!registration_blocked());
    }

    #[test]
    fn any_warp_trace_but_off_counts() {
        assert!(warp_traced("ip=1.2.3.4\nwarp=on\n"));
        assert!(warp_traced("ip=1.2.3.4\nwarp=plus\n"));
        assert!(!warp_traced("ip=1.2.3.4\nwarp=off\n"));
        assert!(!warp_traced("ip=1.2.3.4\n"));
    }

    #[test]
    fn only_free_registrations_are_deleted() {
        assert!(registration_is_free("Account type: Free\nDevice ID: x"));
        assert!(!registration_is_free("Account type: Unlimited\nDevice ID: x"));
        assert!(!registration_is_free("Account type: Team\nOrganization: acme"));
        assert!(!registration_is_free(""));
    }

    #[test]
    fn the_app_mode_maps_back_to_a_cli_argument() {
        assert_eq!(client_mode_arg("(user set)\tMode: Warp"), Some("warp"));
        assert_eq!(client_mode_arg("Mode: WarpWithDnsOverHttps"), Some("warp+doh"));
        assert_eq!(client_mode_arg("Mode: WarpProxy on port 40000"), None);
        assert_eq!(client_mode_arg("nothing here"), None);
    }

    #[test]
    fn log_lines_lose_debug_and_timestamp() {
        assert_eq!(
            clean_log_line("DEBUG: 2026/12/04 15:49:53 peer(bmXO…fgyo) - Handshake did not complete after 5 seconds, retrying (try 2)"),
            "peer(bmXO…fgyo) - Handshake did not complete after 5 seconds, retrying (try 2)"
        );
        assert_eq!(
            clean_log_line("2026/12/04 15:22:53 listen tcp failed: bind"),
            "listen tcp failed: bind"
        );
        assert_eq!(clean_log_line("plain text line"), "plain text line");
    }

    #[test]
    fn only_an_unanswered_handshake_moves_to_the_next_endpoint() {
        let missed = "Sending handshake initiation\nHandshake did not complete after 5 seconds, retrying (try 2)";
        assert!(handshake_unanswered(missed));
        assert!(!handshake_unanswered(&format!("{missed}\nReceived handshake response")));
        assert!(!handshake_unanswered("Sending handshake initiation"));
    }

    #[test]
    fn wireproxy_conf_sets_safe_mtu_and_keepalive() {
        let conf = build_wireproxy_conf("172.16.0.2/32, 2606:4700::2/128", "priv", "peer", "162.159.193.1:500", 40001, true);
        assert!(conf.contains("MTU = 1280"));
        assert!(conf.contains("PersistentKeepalive = 15"));
        assert!(conf.contains("Endpoint = 162.159.193.1:500"));
        assert!(conf.contains("BindAddress = 127.0.0.1:40001"));
    }

    #[test]
    fn endpoint_candidates_prioritize_saved_and_span_multiple_ips() {
        let list = endpoint_candidates("162.159.193.1:500", true);
        assert_eq!(list.first().map(String::as_str), Some("162.159.193.1:500"));
        assert_eq!(list.iter().filter(|e| e.as_str() == "162.159.193.1:500").count(), 1);
        assert_eq!(list.len(), WARP_ENDPOINTS.len());
        assert!(list.iter().any(|e| e.starts_with("162.159.192.1:")));
        assert!(list.iter().any(|e| e.starts_with("162.159.195.1:")));
        assert!(list.iter().any(|e| e.starts_with("188.114.96.1:")));

        let fresh = endpoint_candidates("engage.cloudflareclient.com:2408", true);
        assert!(!fresh.iter().any(|e| e == "engage.cloudflareclient.com:2408"));
        assert_eq!(fresh.first().map(String::as_str), Some(WARP_ENDPOINTS[0]));
        assert_eq!(fresh.get(1).map(String::as_str), Some("162.159.195.1:2408"));
        assert_eq!(fresh.get(2).map(String::as_str), Some("162.159.192.1:4198"));
    }

    #[test]
    fn hardening_off_keeps_previous_endpoints_and_no_mtu() {
        let conf = build_wireproxy_conf("172.16.0.2/32", "priv", "peer", "162.159.192.1:500", 40001, false);
        assert!(!conf.contains("MTU"));
        assert!(!conf.contains("PersistentKeepalive"));
        assert_eq!(endpoint_candidates("", false).len(), 4);
        assert_eq!(
            endpoint_candidates("engage.cloudflareclient.com:2408", false)
                .first()
                .map(String::as_str),
            Some("engage.cloudflareclient.com:2408")
        );
    }
}
