#![forbid(unsafe_code)]

//! Psiphon as an egress mode.
//!
//! Psiphon's Windows client is a shell around `psiphon-tunnel-core.exe`: it writes a JSON config
//! with the network's public bootstrap values and runs the core, which fetches a signed server list
//! and opens a local HTTP proxy. The client keeps that config in `%APPDATA%\Psiphon3`, so the engine
//! does the same job directly and uses the proxy as an ordinary upstream. No GUI, no system proxy
//! change, no driver.
//!
//! Bootstrap values are the ones the public Windows client embeds (PropagationChannelId, SponsorId,
//! remote server list URLs and signature keys). They identify the client to the Psiphon network; they
//! are not credentials.

use super::net::{on_path, parse_trace_field, run_clean, run_clean_async};
use super::{PSIPHON_HTTP, TRACE, kill_lingering, load_saved, st, user_data_dir};
use serde_json::{Value, json};
#[cfg(target_os = "windows")]
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU16, Ordering};
use std::time::{Duration, Instant};

/// The official Psiphon app's HTTP proxy port while the mode uses it; 0 means the engine's own core.
static APP_PORT: AtomicU16 = AtomicU16::new(0);

/// Where the PSIPHON mode's HTTP proxy answers: the official app's when the mode is using it.
pub(super) fn http_port() -> u16 {
    match APP_PORT.load(Ordering::Relaxed) {
        0 => PSIPHON_HTTP,
        port => port,
    }
}

/// The official Windows app picks fresh proxy ports on every run and writes them to
/// `HKCU\Software\Psiphon3\PsiphonProxyInfo` while it runs (also with "don't set system proxy"); it
/// empties the value on quit. Its own core runs from %TEMP%, so the engine only borrows the port.
fn app_port() -> Option<u16> {
    if !cfg!(target_os = "windows") {
        return None;
    }
    let (ok, out) = run_clean(
        "reg",
        &["query", r"HKCU\Software\Psiphon3", "/v", "PsiphonProxyInfo"],
        3_000,
    );
    let port = parse_app_port(&out).filter(|_| ok)?;
    std::net::TcpStream::connect_timeout(
        &std::net::SocketAddr::from(([127, 0, 0, 1], port)),
        Duration::from_millis(150),
    )
    .is_ok()
    .then_some(port)
}

fn parse_app_port(text: &str) -> Option<u16> {
    const KEY: &str = "http=127.0.0.1:";
    let rest = &text[text.find(KEY)? + KEY.len()..];
    rest.split(|c: char| !c.is_ascii_digit())
        .next()?
        .parse()
        .ok()
        .filter(|port| *port != 0)
}

const CLIENT_VERSION: &str = "45";
const PROPAGATION_CHANNEL_ID: &str = "92AACC5BABE0944C";
const SPONSOR_ID: &str = "1BC527D3D09985CF";
const REMOTE_SERVER_LIST_SIGNATURE_PUBLIC_KEY: &str = "MIICIDANBgkqhkiG9w0BAQEFAAOCAg0AMIICCAKCAgEAt7Ls+/39r+T6zNW7GiVpJfzq/xvL9SBH5rIFnk0RXYEYavax3WS6HOD35eTAqn8AniOwiH+DOkvgSKF2caqk/y1dfq47Pdymtwzp9ikpB1C5OfAysXzBiwVJlCdajBKvBZDerV1cMvRzCKvKwRmvDmHgphQQ7WfXIGbRbmmk6opMBh3roE42KcotLFtqp0RRwLtcBRNtCdsrVsjiI1Lqz/lH+T61sGjSjQ3CHMuZYSQJZo/KrvzgQXpkaCTdbObxHqb6/+i1qaVOfEsvjoiyzTxJADvSytVtcTjijhPEV6XskJVHE1Zgl+7rATr/pDQkw6DPCNBS1+Y6fy7GstZALQXwEDN/qhQI9kWkHijT8ns+i1vGg00Mk/6J75arLhqcodWsdeG/M/moWgqQAnlZAGVtJI1OgeF5fsPpXu4kctOfuZlGjVZXQNW34aOzm8r8S0eVZitPlbhcPiR4gT/aSMz/wd8lZlzZYsje/Jr8u/YtlwjjreZrGRmG8KMOzukV3lLmMppXFMvl4bxv6YFEmIuTsOhbLTwFgh7KYNjodLj/LsqRVfwz31PgWQFTEPICV7GCvgVlPRxnofqKSjgTWI4mxDhBpVcATvaoBl1L/6WLbFvBsoAUBItWwctO2xalKxF5szhGm8lccoc5MZr8kfE0uxMgsxz4er68iCID+rsCAQM=";
const SERVER_ENTRY_SIGNATURE_PUBLIC_KEY: &str = "sHuUVTWaRyh5pZwy4UguSgkwmBe0EHtJJkoF5WrxmvA=";

const REMOTE_SERVER_LIST_URLS: &[(&str, i64, bool)] = &[
    (
        "aHR0cHM6Ly9zMy5hbWF6b25hd3MuY29tL3BzaXBob24vd2ViL21qcjQtcDIzci1wdXdsL3NlcnZlcl9saXN0X2NvbXByZXNzZWQ=",
        0,
        false,
    ),
    (
        "aHR0cHM6Ly93d3cucmFjZWVnZ3V4ZGFzLmNvbS93ZWIvbWpyNC1wMjNyLXB1d2wvc2VydmVyX2xpc3RfY29tcHJlc3NlZA==",
        2,
        true,
    ),
    (
        "aHR0cHM6Ly93d3cuc3lzdGVtc2FmYXJpdW5pdmVyc2l0eWRlYnQuY29tL3dlYi9tanI0LXAyM3ItcHV3bC9zZXJ2ZXJfbGlzdF9jb21wcmVzc2Vk",
        2,
        true,
    ),
    (
        "aHR0cHM6Ly93d3cuYmxvZ3NmbWNhbmNlcmNpdGl6ZW4uY29tL3dlYi9tanI0LXAyM3ItcHV3bC9zZXJ2ZXJfbGlzdF9jb21wcmVzc2Vk",
        2,
        true,
    ),
];

const OBFUSCATED_SERVER_LIST_ROOT_URLS: &[(&str, i64, bool)] = &[
    (
        "aHR0cHM6Ly9zMy5hbWF6b25hd3MuY29tL3BzaXBob24vd2ViL21qcjQtcDIzci1wdXdsL29zbA==",
        0,
        false,
    ),
    (
        "aHR0cHM6Ly93d3cucmFjZWVnZ3V4ZGFzLmNvbS93ZWIvbWpyNC1wMjNyLXB1d2wvb3Ns",
        2,
        true,
    ),
    (
        "aHR0cHM6Ly93d3cuc3lzdGVtc2FmYXJpdW5pdmVyc2l0eWRlYnQuY29tL3dlYi9tanI0LXAyM3ItcHV3bC9vc2w=",
        2,
        true,
    ),
    (
        "aHR0cHM6Ly93d3cuYmxvZ3NmbWNhbmNlcmNpdGl6ZW4uY29tL3dlYi9tanI0LXAyM3ItcHV3bC9vc2w=",
        2,
        true,
    ),
];

// Regions the public network offers. Rotation walks this list; a region the network refuses falls
// back to "best server anywhere" rather than leaving the mode dead.
const REGIONS: &[&str] = &[
    "AT", "AU", "BE", "BR", "CA", "CH", "CZ", "DE", "DK", "ES", "FI", "FR", "GB", "HK", "IE", "IN",
    "IT", "JP", "KR", "MX", "NL", "NO", "NZ", "PL", "RO", "RS", "SE", "SG", "SK", "US", "ZA",
];

fn url_entries(list: &[(&str, i64, bool)]) -> Value {
    Value::Array(
        list.iter()
            .map(|(url, after, skip)| {
                json!({ "URL": url, "OnlyAfterAttempts": after, "SkipVerify": skip })
            })
            .collect(),
    )
}

/// Whether the core binary is where the engine looks for it. Used by the route list.
pub fn installed() -> bool {
    core_exe().exists() || app_port().is_some()
}

fn core_exe() -> PathBuf {
    if let Some(p) = std::env::var_os("OPENCODE_PSIPHON_CORE").map(PathBuf::from)
        && p.exists()
    {
        return p;
    }
    let names: &[&str] = if cfg!(target_os = "windows") {
        &["psiphon-tunnel-core.exe"]
    } else {
        &["psiphon-tunnel-core", "psiphon-tunnel-core.exe"]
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
        let mut installed: Vec<PathBuf> = [
            r"C:\Program Files\Psiphon3\psiphon-tunnel-core.exe",
            r"C:\Program Files (x86)\Psiphon3\psiphon-tunnel-core.exe",
        ]
        .into_iter()
        .map(PathBuf::from)
        .collect();
        if let Some(local) = std::env::var_os("LOCALAPPDATA").map(PathBuf::from) {
            installed.push(
                local
                    .join("Programs")
                    .join("Psiphon3")
                    .join("psiphon-tunnel-core.exe"),
            );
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
    user_data_dir().join("psiphon")
}

fn config_path() -> PathBuf {
    user_data_dir().join("psiphon.config.json")
}

fn write_config(region: &str) -> Result<PathBuf, String> {
    let data = data_dir();
    std::fs::create_dir_all(&data).map_err(|e| format!("Psiphon data directory: {e}"))?;
    let mut config = json!({
        "ClientPlatform": "Windows",
        "ClientVersion": CLIENT_VERSION,
        "PropagationChannelId": PROPAGATION_CHANNEL_ID,
        "SponsorId": SPONSOR_ID,
        "RemoteServerListURLs": url_entries(REMOTE_SERVER_LIST_URLS),
        "ObfuscatedServerListRootURLs": url_entries(OBFUSCATED_SERVER_LIST_ROOT_URLS),
        "RemoteServerListSignaturePublicKey": REMOTE_SERVER_LIST_SIGNATURE_PUBLIC_KEY,
        "ServerEntrySignaturePublicKey": SERVER_ENTRY_SIGNATURE_PUBLIC_KEY,
        "DataRootDirectory": data.to_string_lossy(),
        "EmitDiagnosticNotices": true,
        "UseIndistinguishableTLS": true,
        "DisableTactics": false,
        "LocalHttpProxyPort": PSIPHON_HTTP,
        "DisableLocalHttpProxy": false,
        "LocalSocksProxyPort": 0,
        "DisableLocalSocksProxy": true,
    });
    if !region.is_empty() {
        config["EgressRegion"] = Value::String(region.to_string());
    }
    let path = config_path();
    let text = serde_json::to_string(&config).map_err(|e| e.to_string())?;
    std::fs::write(&path, text).map_err(|e| format!("Psiphon config: {e}"))?;
    Ok(path)
}

fn spawn_core(exe: &Path, config: &Path) -> Result<std::process::Child, String> {
    let mut cmd = Command::new(exe);
    cmd.args(["-config", &config.to_string_lossy(), "-formatNotices"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    #[cfg(target_os = "windows")]
    cmd.creation_flags(0x0800_0000);
    cmd.spawn()
        .map_err(|e| format!("Psiphon could not start: {e}"))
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

/// Starts the core and waits for a tunnel. `region` is a two-letter Psiphon region; empty asks the
/// network for its best server.
pub(super) async fn start_psiphon(region: &str) -> Value {
    let region = region.trim().to_ascii_uppercase();
    // The person's own running app comes first. It picks its own region, so `region` does not apply.
    if let Some(port) = tokio::task::spawn_blocking(app_port).await.ok().flatten() {
        APP_PORT.store(port, Ordering::Relaxed);
        if let Some(ip) = exit_ip().await {
            stop_psiphon().await;
            return json!({ "ok": true, "ip": ip, "message": "Using the Psiphon app" });
        }
    }
    APP_PORT.store(0, Ordering::Relaxed);
    if listening()
        && let Some(ip) = exit_ip().await
    {
        return json!({ "ok": true, "ip": ip, "message": "Psiphon already active" });
    }
    stop_psiphon().await;

    let exe = core_exe();
    if !exe.exists() {
        return json!({
            "ok": false,
            "message": "Psiphon is not running: start the Psiphon app, or put your own psiphon-tunnel-core.exe in %LOCALAPPDATA%\\Programs\\Psiphon3, on PATH, or set OPENCODE_PSIPHON_CORE."
        });
    }
    let config = match write_config(&region) {
        Ok(path) => path,
        Err(message) => return json!({ "ok": false, "message": message }),
    };
    let child = match spawn_core(&exe, &config) {
        Ok(child) => child,
        Err(message) => return json!({ "ok": false, "message": message }),
    };
    if let Ok(mut g) = st().lock() {
        g.psiphon_child = Some(child);
    }

    let deadline = Instant::now() + Duration::from_secs(60);
    let mut last_probe = Instant::now() - Duration::from_secs(2);
    loop {
        if Instant::now() >= deadline {
            stop_psiphon().await;
            return json!({ "ok": false, "message": "Psiphon did not connect in 60 s." });
        }
        let exited = st()
            .lock()
            .ok()
            .and_then(|mut g| g.psiphon_child.as_mut().map(|c| !child_running(c)))
            .unwrap_or(false);
        if exited {
            stop_psiphon().await;
            return json!({ "ok": false, "message": "Psiphon exited before connecting." });
        }
        if listening() && last_probe.elapsed() >= Duration::from_secs(2) {
            last_probe = Instant::now();
            if let Some(ip) = exit_ip().await {
                let suffix = if region.is_empty() {
                    String::new()
                } else {
                    format!(" ({region})")
                };
                return json!({ "ok": true, "ip": ip, "message": format!("Psiphon connected{suffix}") });
            }
        }
        tokio::time::sleep(Duration::from_millis(400)).await;
    }
}

pub(super) async fn stop_psiphon() {
    let child = st().lock().ok().and_then(|mut g| g.psiphon_child.take());
    tokio::task::spawn_blocking(move || {
        if let Some(mut c) = child
            && child_running(&mut c)
        {
            let _ = c.kill();
            let _ = c.wait();
        }
        kill_lingering(PSIPHON_HTTP, &["psiphon"]);
    })
    .await
    .ok();
    // The borrowed app port is only good while the app answers. Left set after it quits,
    // `http_port()` kept handing `upstream_url()` a dead port, so every request failed until the
    // mode was started again.
    if !tokio::task::spawn_blocking(|| app_port().is_some())
        .await
        .unwrap_or(false)
    {
        APP_PORT.store(0, Ordering::Relaxed);
    }
}

fn next_region(previous: &str) -> String {
    let configured = load_saved().country.trim().to_ascii_uppercase();
    if !configured.is_empty() {
        return configured;
    }
    let pool: Vec<&str> = REGIONS
        .iter()
        .copied()
        .filter(|region| *region != previous)
        .collect();
    if pool.is_empty() {
        return String::new();
    }
    let idx = (super::pinned::random() * (pool.len() as f64)).floor() as usize;
    pool[idx.min(pool.len() - 1)].to_string()
}

/// Rotation is a new core process on a new region: the network hands out a different exit address.
pub(super) async fn rotate_psiphon() -> Value {
    let previous = st()
        .lock()
        .ok()
        .and_then(|g| g.last_vpn.get("PSIPHON").cloned())
        .unwrap_or_default();
    // The official app keeps its own exit: a reconnect hands back the same address. Saying so lets
    // Auto move on to the next route instead of spending every attempt here.
    if tokio::task::spawn_blocking(app_port).await.ok().flatten().is_some() {
        return json!({ "ok": false, "message": "The Psiphon app picks its own exit: change the region in the app to get a new IP." });
    }
    let region = next_region(&previous);
    // A running core answers the already-active shortcut with its old address, so rotation has to
    // put it down before asking for another region.
    stop_psiphon().await;
    let res = start_psiphon(&region).await;
    if res["ok"].as_bool() == Some(true) {
        if let Ok(mut g) = st().lock() {
            if region.is_empty() {
                g.last_vpn.remove("PSIPHON");
            } else {
                g.last_vpn.insert("PSIPHON".into(), region.clone());
            }
        }
        return res;
    }
    // A region the network refuses must not leave the mode dead: one retry on the best server.
    if !region.is_empty() && load_saved().country.is_empty() {
        let fallback = start_psiphon("").await;
        if fallback["ok"].as_bool() == Some(true) {
            if let Ok(mut g) = st().lock() {
                g.last_vpn.remove("PSIPHON");
            }
            return fallback;
        }
    }
    res
}

#[cfg(test)]
mod tests {
    use super::parse_app_port;

    #[test]
    fn app_port_from_registry() {
        let running = r#"    PsiphonProxyInfo    REG_SZ    {"proxies":[{"bypass":"<local>","flags":2,"name":"","proxy":"http=127.0.0.1:49748;https=127.0.0.1:49748;socks=127.0.0.1:49747"}]}"#;
        assert_eq!(parse_app_port(running), Some(49748));
        assert_eq!(parse_app_port(r#"    PsiphonProxyInfo    REG_SZ    {"proxies":[]}"#), None);
        assert_eq!(parse_app_port("http=127.0.0.1:0;"), None);
    }
}
