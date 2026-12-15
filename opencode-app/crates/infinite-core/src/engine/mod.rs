//! The Rust port of `infinite.ts`.

#![forbid(unsafe_code)]

mod lantern;
mod net;
pub mod pinned;
mod probe;
mod psiphon;
mod tor_proxy;
mod urnetwork;
pub(crate) mod warp;

pub(crate) use warp::kill_lingering;

pub use lantern::installed as lantern_installed;
pub use psiphon::installed as psiphon_installed;

use crate::js_shim as js;
use net::{
    drop_gate_tunnels, ensure_proxy_gate_for_mode, native_dir, parse_trace_field, reachable,
    run_clean_async, spawn_proxy_gate, spawn_socks_bridge, stop_socks_bridge,
};
use probe::{
    cli_command_impl, clean_trailing_retries as clean_trailing_retries_impl,
    cleanup_probe_sessions_impl, hunt_ip_impl, probe_ip_impl, resume_session_impl,
    session_model_impl,
};
use lantern::{rotate_lantern, start_lantern, stop_lantern};
use psiphon::{rotate_psiphon, start_psiphon, stop_psiphon};
use urnetwork::{rotate_urnetwork, start_urnetwork, stop_urnetwork};
use serde_json::{Map, Value};
use std::collections::{HashMap, HashSet};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::process::Child;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};
use tor_proxy::{
    pick_proxy, proxy_works, refill_pool, rotate_proxy, rotate_socks, rotate_tor, rotate_vpn,
    start_tor, stop_tor,
};
use warp::{connect_warp, warp_direct_stop, warp_proxy};

const WARP_PORT: u16 = 40000;
const WARP_DIRECT_PORT: u16 = 40001;
const TOR_SOCKS: u16 = 19050;
const TOR_CONTROL: u16 = 19051;
const TOR_HTTP: u16 = 18118;
const SOCKS_HTTP: u16 = 18119;
const GATE_PORT: u16 = 18120;
const PSIPHON_HTTP: u16 = 18121;
const LANTERN_HTTP: u16 = 18122;
const LANTERN_SOCKS: u16 = 18123;
const BURNED_MAX: usize = 200;
const BURNED_FORGET_MS: f64 = 24.0 * 60.0 * 60.0 * 1000.0;
const LOCK_TTL_MS: f64 = 5.0 * 60_000.0;
const TRACE: &str = "https://www.cloudflare.com/cdn-cgi/trace";
/// Where the probe lands when nothing names a model. The metered gateway is upstream's choice, but
/// an install whose gateway is already limited probes a route that cannot answer: every rotation
/// then reports `limit` and no address is ever verified. `probeModel` in `infinite.json` (or
/// `OPENCODE_PROBE_MODEL`) points the probe at a provider this install can actually reach.
const PROBE_MODEL_DEFAULT: &str = "opencode/deepseek-v4.1-flash-free";

/// The model a probe asks. Falls back to the default only when the setting is empty, so a build
/// with no `probeModel` behaves exactly like upstream.
pub(super) fn probe_model() -> String {
    if let Ok(env) = std::env::var("OPENCODE_PROBE_MODEL") {
        let env = env.trim();
        if !env.is_empty() {
            return env.to_string();
        }
    }
    let saved = load_saved().probe_model;
    if saved.trim().is_empty() {
        return PROBE_MODEL_DEFAULT.to_string();
    }
    saved
}
const LIMIT_ERROR: &str = "provider.free-limit";
const LIMIT_FRESH_MS: f64 = 60_000.0;
const RENDERER_QUIET_MS: f64 = 5_000.0;
/// How long a finished probe stays blocked. Its own free-limit event can reach the watcher after
/// the probe deleted the session, and queueing it for a resume is what woke a dead session.
const PROBE_DONE_MS: f64 = 5.0 * 60_000.0;
const AUTO_RESUME_TEXT: &str = "The free usage limit was hit. The IP has been changed and the limit is gone. Continue the previous request from where it stopped, without repeating completed work.";
const MODES: [&str; 9] = [
    "WARP",
    "TOR",
    "PROXY",
    "SOCKS",
    "MULLVAD",
    "WINDSCRIBE",
    "PSIPHON",
    "LANTERN",
    "URNETWORK",
];
const LISTS: [&str; 5] = [
    "https://api.proxyscrape.com/v4/free-proxy-list/get?request=display_proxies&protocol=http&proxy_format=protocolipport&format=text",
    "https://raw.githubusercontent.com/TheSpeedX/PROXY-List/master/http.txt",
    "https://raw.githubusercontent.com/monosans/proxy-list/main/proxies/http.txt",
    "https://raw.githubusercontent.com/proxifly/free-proxy-list/main/proxies/protocols/https/data.txt",
    "https://raw.githubusercontent.com/vakhov/fresh-proxy-list/master/https.txt",
];

#[derive(Clone, Default)]
pub(self) struct Saved {
    mode: String,
    proxy: Option<String>,
    socks_current: Option<String>,
    custom: Option<String>,
    auto: bool,
    country: String,
    fast: bool,
    attempts: i64,
    rotate_url: String,
    vpn_locations: String,
    socks: String,
    burned: Vec<String>,
    burned_at: f64,
    warp_engine: String,
    /// Opt-in WARP hardening: MTU/keepalive, wider endpoint pool, per-endpoint check, handshake timings.
    warp_stable: bool,
    /// Retry IP rotation indefinitely until a clean exit answers (stopped explicitly by user).
    rotate_forever: bool,
    /// Opt-in: automatically run `/goal resume` when a paused goal failed from free usage limit.
    auto_resume_goal: bool,
    /// `providerID/modelID` a rotation probe asks. Empty means `PROBE_MODEL_DEFAULT`.
    probe_model: String,
    /// The hosted proxy the URnetwork mode is using, with its token in the userinfo, and the client
    /// id the API knows it by. Kept between runs so coming back needs no API call.
    urn_proxy: String,
    urn_client: String,
    /// The person picked Auto: the route is the first of `AUTO_ORDER` that works, and a spent route may
    /// move on to the next one. Off after any explicit mode pick.
    auto_route: bool,
    /// Opt-in fail-closed: when Auto finds no working route, traffic stays blocked instead of falling
    /// through to a direct connection, and the gate refuses direct egress in NONE mode too.
    fail_closed: bool,
    /// Opt-in: tunnel free-list proxies through WARP first (app → WARP → proxy → target), so the
    /// pool proxy never sees the real address and WARP never sees the final target.
    chain_proxies_via_warp: bool,
}

#[derive(Default)]
pub(self) struct State {
    saved: Option<Saved>,
    warp_tunnel: bool,
    prefer_warp_client: bool,
    warp_client_failed: bool,
    /// The Cloudflare app's mode (as a `warp-cli mode` argument) and whether it was connected,
    /// before WARP put it in proxy mode. Leaving WARP puts it back.
    warp_client_prev: Option<(String, bool)>,
    last_warp_endpoint: Option<String>,
    warp_child: Option<Child>,
    locked: bool,
    locked_since: f64,
    locked_by: String,
    lock_epoch: u64,
    auto_note: String,
    /// The last status lines with when they were set, for the diagnostics copy.
    notes: std::collections::VecDeque<(f64, String)>,
    known: HashMap<String, String>,
    resumed_at: HashMap<String, f64>,
    probing: HashSet<String>,
    /// Probes that already deleted their session, with the time they finished, so a late
    /// free-limit event is not queued as a chat waiting for a resume.
    probe_done: HashMap<String, f64>,
    probes_cleaned: bool,
    gates: HashSet<u16>,
    gate_streams: Vec<(u64, TcpStream)>,
    bridges: HashSet<u16>,
    bridge_streams: HashMap<u16, Vec<(u64, TcpStream)>>,
    pool: HashMap<String, f64>,
    last_vpn: HashMap<String, String>,
    tor_child: Option<Child>,
    psiphon_child: Option<Child>,
    lantern_child: Option<Child>,
    sidecar_url: Option<String>,
    sidecar_password: Option<String>,
}

static STATE: OnceLock<Mutex<State>> = OnceLock::new();
fn st() -> &'static Mutex<State> {
    STATE.get_or_init(|| Mutex::new(State::default()))
}

pub(self) fn now_ms() -> f64 {
    pinned::now_ms()
}

fn home_dir() -> PathBuf {
    crate::host::home_dir()
}

fn user_data_dir() -> PathBuf {
    if let Some(p) = crate::host::get_host_paths().user_data_dir {
        return p;
    }
    std::env::var_os("OPENCODE_USER_DATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            if cfg!(target_os = "windows") {
                std::env::var_os("APPDATA")
                    .map(PathBuf::from)
                    .unwrap_or_else(|| home_dir().join("AppData").join("Roaming"))
                    .join("OpenCode")
            } else {
                home_dir().join(".config").join("OpenCode")
            }
        })
}

pub(self) fn state_dir() -> PathBuf {
    crate::host::state_dir()
}

fn settings_file() -> PathBuf {
    user_data_dir().join("infinite.json")
}

fn data_dir() -> PathBuf {
    crate::host::data_dir()
}

static PENDING: OnceLock<Mutex<HashSet<String>>> = OnceLock::new();
fn pending_set() -> &'static Mutex<HashSet<String>> {
    PENDING.get_or_init(|| Mutex::new(HashSet::new()))
}

pub fn pending_insert(session_id: &str) {
    if !session_id.is_empty()
        && let Ok(mut g) = pending_set().lock()
    {
        g.insert(session_id.to_string());
    }
}

pub fn pending_contains(session_id: &str) -> bool {
    pending_set()
        .lock()
        .ok()
        .is_some_and(|g| g.contains(session_id))
}

pub fn pending_is_empty() -> bool {
    pending_set().lock().ok().is_none_or(|g| g.is_empty())
}

pub fn pending_take_all() -> Vec<String> {
    pending_set()
        .lock()
        .ok()
        .map(|mut g| g.drain().collect())
        .unwrap_or_default()
}

fn attempts_of(v: Option<&Value>) -> i64 {
    match v.and_then(|x| x.as_f64()) {
        Some(n) if n.is_finite() => (n.round() as i64).clamp(15, 50),
        _ => 15,
    }
}

/// Opt-in WARP hardening (see `Saved::warp_stable`). Off keeps the behavior from before it.
pub(crate) fn warp_stable() -> bool {
    load_saved().warp_stable
}

pub(self) fn load_saved() -> Saved {
    let mut guard = match st().lock() {
        Ok(g) => g,
        Err(p) => p.into_inner(),
    };
    // Both apps and their services share this file: a copy another process changed is read again,
    // so a stale copy here never writes an old mode (such as NONE) back over the one just chosen.
    let stamp = settings_stamp();
    let mut seen = SAVED_STAMP.lock().unwrap_or_else(|p| p.into_inner());
    if let Some(s) = &guard.saved
        && *seen == stamp
    {
        return s.clone();
    }
    let raw = std::fs::read_to_string(settings_file())
        .ok()
        .and_then(|t| serde_json::from_str::<Value>(&t).ok());
    // A file caught half-written is not a reset to defaults: keep what this process already had.
    if raw.is_none()
        && stamp.is_some()
        && let Some(s) = &guard.saved
    {
        return s.clone();
    }
    *seen = stamp;
    let mut s = match raw {
        Some(raw) => Saved {
            mode: raw["mode"]
                .as_str()
                .filter(|m| MODES.contains(m))
                .unwrap_or("NONE")
                .to_string(),
            proxy: raw["proxy"].as_str().map(ToOwned::to_owned),
            socks_current: raw["socksCurrent"].as_str().map(ToOwned::to_owned),
            custom: raw["custom"].as_str().map(ToOwned::to_owned),
            auto: raw["auto"].as_bool() != Some(false),
            auto_route: raw["autoRoute"].as_bool() == Some(true),
            country: raw["country"]
                .as_str()
                .filter(|c| c.len() == 2 && c.bytes().all(|b| b.is_ascii_alphabetic()))
                .map(|c| c.to_ascii_uppercase())
                .unwrap_or_default(),
            fast: raw["fast"].as_bool() == Some(true),
            attempts: attempts_of(raw.get("attempts")),
            rotate_url: raw["rotateUrl"].as_str().unwrap_or("").to_string(),
            vpn_locations: raw["vpnLocations"].as_str().unwrap_or("").to_string(),
            socks: raw["socks"].as_str().unwrap_or("").to_string(),
            burned: raw["burned"]
                .as_array()
                .map(|a| {
                    let v: Vec<_> = a
                        .iter()
                        .filter_map(|x| x.as_str().map(ToOwned::to_owned))
                        .collect();
                    v.into_iter()
                        .rev()
                        .take(BURNED_MAX)
                        .collect::<Vec<_>>()
                        .into_iter()
                        .rev()
                        .collect()
                })
                .unwrap_or_default(),
            burned_at: raw["burnedAt"].as_f64().unwrap_or(0.0),
            warp_engine: match raw["warpEngine"].as_str() {
                Some("client") => "client".into(),
                Some("builtin") => "builtin".into(),
                _ => "auto".into(),
            },
            warp_stable: raw["warpStable"].as_bool().unwrap_or(false),
            fail_closed: raw["failClosed"].as_bool().unwrap_or(false),
            chain_proxies_via_warp: raw["chainProxiesViaWarp"].as_bool().unwrap_or(false),
            rotate_forever: raw["rotateForever"].as_bool().unwrap_or(false),
            auto_resume_goal: raw["autoResumeGoal"].as_bool().unwrap_or(false),
            probe_model: raw["probeModel"].as_str().unwrap_or("").trim().to_string(),
            urn_proxy: raw["urnProxy"].as_str().unwrap_or("").to_string(),
            urn_client: raw["urnClient"].as_str().unwrap_or("").to_string(),
        },
        None => Saved {
            mode: "NONE".into(),
            auto: true,
            auto_route: true,
            attempts: 15,
            warp_engine: "auto".into(),
            ..Saved::default()
        },
    };
    if s.burned_at > 0.0 && now_ms() - s.burned_at > BURNED_FORGET_MS {
        s.burned.clear();
        s.burned_at = 0.0;
    }
    guard.saved = Some(s.clone());
    s
}

pub(self) fn save_saved(s: &Saved) {
    if let Ok(mut guard) = st().lock() {
        guard.saved = Some(s.clone());
    }
    let path = settings_file();
    if let Some(p) = path.parent() {
        let _ = std::fs::create_dir_all(p);
    }
    let obj = serde_json::json!({
        "mode": s.mode,
        "proxy": s.proxy,
        "socksCurrent": s.socks_current,
        "custom": s.custom,
        "auto": s.auto,
        "country": s.country,
        "fast": s.fast,
        "attempts": s.attempts,
        "rotateUrl": s.rotate_url,
        "vpnLocations": s.vpn_locations,
        "socks": s.socks,
        "burned": s.burned,
        "burnedAt": s.burned_at,
        "warpEngine": s.warp_engine,
        "autoRoute": s.auto_route,
        "urnProxy": s.urn_proxy,
        "urnClient": s.urn_client,
        "warpStable": s.warp_stable,
        "failClosed": s.fail_closed,
        "chainProxiesViaWarp": s.chain_proxies_via_warp,
        "rotateForever": s.rotate_forever,
        "autoResumeGoal": s.auto_resume_goal,
        "probeModel": s.probe_model,
    });
    // Written beside the file and renamed over it, so a reader never sees it half-written.
    // Windows refuses the rename while another process reads the file; then it is written in place.
    let text = serde_json::to_string(&obj).unwrap_or_default();
    let tmp = path.with_extension(format!("json.{}.tmp", std::process::id()));
    if std::fs::write(&tmp, &text).is_err() || std::fs::rename(&tmp, &path).is_err() {
        let _ = std::fs::remove_file(&tmp);
        let _ = std::fs::write(&path, &text);
    }
    *SAVED_STAMP.lock().unwrap_or_else(|p| p.into_inner()) = settings_stamp();
}

static SAVED_STAMP: Mutex<Option<(std::time::SystemTime, u64)>> = Mutex::new(None);

/// When and how big the settings file last was, to notice a write from another process.
fn settings_stamp() -> Option<(std::time::SystemTime, u64)> {
    let meta = std::fs::metadata(settings_file()).ok()?;
    Some((meta.modified().ok()?, meta.len()))
}

pub(self) fn proxy_key(proxy: &str) -> String {
    let after_scheme = proxy.find("://").map(|i| &proxy[i + 3..]).unwrap_or(proxy);
    let after_auth = after_scheme
        .rsplit_once('@')
        .map(|(_, r)| r)
        .unwrap_or(after_scheme);
    let host = after_auth.split(':').next().unwrap_or("");
    if !host.is_empty() && host.bytes().all(|b| b.is_ascii_digit() || b == b'.') {
        host.to_string()
    } else {
        proxy.to_string()
    }
}

/// Tor gives every distinct SOCKS username its own circuit (IsolateSOCKSAuth, on by default), so a
/// new name is a new exit at once, without NEWNYM's one-per-10-seconds limit.
static TOR_ISOLATION: AtomicU64 = AtomicU64::new(0);

pub(self) fn tor_user() -> String {
    format!("oi{}", TOR_ISOLATION.load(Ordering::SeqCst))
}

pub(self) fn next_tor_circuit() {
    TOR_ISOLATION.fetch_add(1, Ordering::SeqCst);
}

/// The addresses Tor must not exit from: the ones already left behind (spent or limited).
pub(self) fn tor_excluded_exits() -> String {
    load_saved()
        .burned
        .iter()
        .filter(|ip| ip.parse::<std::net::Ipv4Addr>().is_ok())
        .cloned()
        .collect::<Vec<_>>()
        .join(",")
}

pub(self) fn is_burned(ip: &str) -> bool {
    !ip.is_empty() && load_saved().burned.iter().any(|b| b == ip)
}

pub(self) fn burn_ip(ip: Option<&str>) {
    let Some(ip) = ip.filter(|s| !s.is_empty()) else {
        return;
    };
    let mut s = load_saved();
    if s.burned_at == 0.0 {
        s.burned_at = now_ms();
    }
    s.burned.retain(|e| e != ip);
    s.burned.push(ip.to_string());
    if s.burned.len() > BURNED_MAX {
        let drop_n = s.burned.len() - BURNED_MAX;
        s.burned.drain(..drop_n);
    }
    save_saved(&s);
}

/// The quota resets and WARP hands the same pool of exits back, so an address that answers now is
/// not spent: a working address leaves the burned list instead of being skipped on the next run.
pub(self) fn unburn_ip(ip: &str) {
    if ip.is_empty() {
        return;
    }
    let mut s = load_saved();
    let had = s.burned.len();
    s.burned.retain(|e| e != ip);
    if s.burned.len() == had {
        return;
    }
    if s.burned.is_empty() {
        s.burned_at = 0.0;
    }
    save_saved(&s);
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(self) enum AddressVerdict {
    Works,
    Spent,
    Unknown,
}

/// What a probe's answer says about the address it was tested on. Only "ok" and "limit" are a
/// verdict: a transport failure says nothing about the address itself.
pub(self) fn address_verdict(state: &str) -> AddressVerdict {
    match state {
        "ok" => AddressVerdict::Works,
        "limit" => AddressVerdict::Spent,
        _ => AddressVerdict::Unknown,
    }
}

pub(self) fn apply_address_verdict(verdict: AddressVerdict, ip: Option<&str>) {
    match verdict {
        AddressVerdict::Works => {
            if let Some(ip) = ip {
                unburn_ip(ip);
            }
        }
        AddressVerdict::Spent => burn_ip(ip),
        AddressVerdict::Unknown => {}
    }
}

fn from_colons(text: &str) -> String {
    let parts: Vec<&str> = text.splitn(4, ':').collect();
    if parts.len() == 4
        && !parts[0].contains('/')
        && !parts[0].contains('@')
        && !parts[0].chars().any(char::is_whitespace)
        && (1..=5).contains(&parts[1].len())
        && parts[1].bytes().all(|b| b.is_ascii_digit())
        && !parts[2].is_empty()
        && !parts[2].chars().any(char::is_whitespace)
        && !parts[3].is_empty()
        && !parts[3].chars().any(char::is_whitespace)
    {
        let u = url::form_urlencoded::byte_serialize(parts[2].as_bytes()).collect::<String>();
        let p = url::form_urlencoded::byte_serialize(parts[3].as_bytes()).collect::<String>();
        return format!("{u}:{p}@{}:{}", parts[0], parts[1]);
    }
    text.to_string()
}

fn normalize_proxy(value: &str) -> Option<String> {
    let text = from_colons(value.trim());
    if text.is_empty() {
        return None;
    }
    // The gate speaks plain HTTP to its upstream, so an https:// proxy (TLS to the proxy) is refused.
    if let Some(pos) = text.find("://") {
        let scheme = &text[..pos];
        if !scheme.eq_ignore_ascii_case("http") {
            return None;
        }
    }
    let check = text.strip_suffix('/').unwrap_or(&text);
    let (_, port_part) = check.rsplit_once(':')?;
    if port_part.is_empty() || port_part.len() > 5 || !port_part.bytes().all(|b| b.is_ascii_digit())
    {
        return None;
    }
    let full = if text.len() >= 7 && text[..7].eq_ignore_ascii_case("http://") {
        text
    } else {
        format!("http://{text}")
    };
    let parsed = url::Url::parse(&full).ok()?;
    parsed.host_str().filter(|h| !h.is_empty()).map(|_| full)
}

fn normalize_proxies(text: &str) -> Vec<String> {
    let mut seen = HashSet::new();
    text.split(|c: char| c.is_whitespace() || matches!(c, ',' | ';'))
        .filter_map(normalize_proxy)
        .filter(|u| seen.insert(u.clone()))
        .take(500)
        .collect()
}

pub(self) fn format_socks(v: &Value) -> String {
    let host = v["host"].as_str().unwrap_or("");
    let port = v["port"].as_u64().unwrap_or(0);
    let auth = match (
        v.get("user").and_then(|x| x.as_str()),
        v.get("pass").and_then(|x| x.as_str()),
    ) {
        (Some(u), Some(p)) if !u.is_empty() => format!(
            "{}:{}@",
            url::form_urlencoded::byte_serialize(u.as_bytes()).collect::<String>(),
            url::form_urlencoded::byte_serialize(p.as_bytes()).collect::<String>()
        ),
        (Some(u), _) if !u.is_empty() => format!(
            "{}@",
            url::form_urlencoded::byte_serialize(u.as_bytes()).collect::<String>()
        ),
        _ => String::new(),
    };
    format!("socks5://{auth}{host}:{port}")
}

pub(self) fn decode_percent(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let (Some(h), Some(l)) = (
                (bytes[i + 1] as char).to_digit(16),
                (bytes[i + 2] as char).to_digit(16),
            )
        {
            out.push(((h << 4) | l) as u8);
            i += 3;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

pub fn upstream_url() -> Option<String> {
    let s = load_saved();
    match s.mode.as_str() {
        "WARP" => Some(warp_proxy()),
        "TOR" => Some(format!("http://127.0.0.1:{TOR_HTTP}")),
        "PROXY" => s.proxy,
        "SOCKS" => Some(format!("http://127.0.0.1:{SOCKS_HTTP}")),
        "PSIPHON" => Some(format!("http://127.0.0.1:{}", psiphon::http_port())),
        "LANTERN" => Some(format!("http://127.0.0.1:{}", lantern::http_port())),
        "URNETWORK" => Some(s.urn_proxy).filter(|u| !u.is_empty()),
        _ => None,
    }
}

pub(self) fn remember_result(res: Value) -> Value {
    let mode = load_saved().mode;
    if res["ok"].as_bool() == Some(true)
        && let Some(ip) = res["ip"].as_str().filter(|s| !s.is_empty())
    {
        let prev = st().lock().ok().and_then(|g| g.known.get(&mode).cloned());
        // Moving off an address is not evidence that it is spent, and this wraps every connect path:
        // Warp, Tor, Psiphon, Lantern, URnetwork, the proxy lists and every reconnect. Burning the
        // address it left filled `burned` (200 entries, forgotten only 24 h after the first one) with
        // healthy exits until rotation could no longer accept any of them and Auto answered "no
        // working IP" with a fine connection — an empty list after a reinstall "fixed" it.
        if prev.as_deref() != Some(ip) {
            drop_gate_tunnels();
        }
        if let Ok(mut g) = st().lock() {
            g.known.insert(mode, ip.to_string());
        }
        note_egress(ip);
    }
    res
}

/// The identity epoch the `EgressIdentity` plugin salts session ids with. A new exit address has to
/// mint a new epoch or the same `ses_` hash rides out across addresses and the provider still
/// groups the chat as one session — the IP changes and nothing else does.
fn egress_epoch_file() -> PathBuf {
    state_dir().join("egress-epoch")
}

fn egress_ip_file() -> PathBuf {
    state_dir().join("egress-ip")
}

/// The address this process already stamped, so a reconnect on the same exit writes nothing.
static EGRESS_STAMPED: Mutex<Option<String>> = Mutex::new(None);

/// `N-T`: the counter the previous epoch carried, bumped, plus the time it was minted. A file that
/// is missing, empty or malformed reads as counter zero, so an unreadable epoch starts the count
/// over instead of carrying a value nobody can parse.
fn next_epoch(previous: &str, unix_secs: u64) -> String {
    let counter = previous
        .split('-')
        .next()
        .and_then(|n| n.parse::<u64>().ok())
        .unwrap_or(0);
    format!("{}-{}", counter.saturating_add(1), unix_secs)
}

/// Mints a new identity epoch when `ip` differs from the one last stamped. Every path that records
/// an exit reaches this through `remember_result`, so Tor, the proxy lists, Psiphon and Lantern
/// rotate the identity exactly like WARP does. A write that fails leaves the previous epoch in
/// place: the plugin then keeps hashing under it, which is a stale identity, not a broken one.
pub(self) fn note_egress(ip: &str) {
    if ip.is_empty() {
        return;
    }
    {
        let mut stamped = EGRESS_STAMPED.lock().unwrap_or_else(|p| p.into_inner());
        if stamped.as_deref() == Some(ip) {
            return;
        }
        *stamped = Some(ip.to_string());
    }
    let dir = state_dir();
    if std::fs::create_dir_all(&dir).is_err() {
        return;
    }
    // The file survives a restart, so an unchanged exit after a relaunch keeps its epoch and the
    // chat keeps its cache affinity instead of re-identifying on every launch.
    if std::fs::read_to_string(egress_ip_file())
        .is_ok_and(|seen| seen.trim() == ip)
    {
        return;
    }
    let previous = std::fs::read_to_string(egress_epoch_file()).unwrap_or_default();
    let epoch = next_epoch(previous.trim(), (now_ms() / 1000.0) as u64);
    // Written beside the file and renamed over it: the sidecar reads this on every request, and a
    // half-written value would hash one request under a different identity than the next.
    let tmp = dir.join(format!("egress-epoch.{}.tmp", std::process::id()));
    if std::fs::write(&tmp, &epoch).is_err() || std::fs::rename(&tmp, egress_epoch_file()).is_err() {
        let _ = std::fs::remove_file(&tmp);
        return;
    }
    let _ = std::fs::write(egress_ip_file(), ip);
}

/// Port of `getOptions` (`infinite.ts:181`).
pub fn get_options() -> Result<Value, String> {
    let s = load_saved();
    Ok(serde_json::json!({
        "auto": s.auto,
        "country": s.country,
        "custom": s.custom.unwrap_or_default(),
        "fast": s.fast,
        "attempts": s.attempts,
        "rotateUrl": s.rotate_url,
        "vpnLocations": s.vpn_locations,
        "socks": s.socks,
        "warpEngine": s.warp_engine,
        "burned": s.burned.len(),
        "autoRoute": s.auto_route,
        "warpStable": s.warp_stable,
        "failClosed": s.fail_closed,
        "chainProxiesViaWarp": s.chain_proxies_via_warp,
        "rotateForever": s.rotate_forever,
        "autoResumeGoal": s.auto_resume_goal,
        "probeModel": s.probe_model,
    }))
}

/// Port of `burnedExpired` (`infinite.ts:218`).
pub fn burned_expired(burned_at: f64, now: Option<Value>) -> Result<Value, String> {
    let now_val = now.as_ref().and_then(js::as_number).unwrap_or_else(now_ms);
    Ok(Value::Bool(
        burned_at > 0.0 && now_val - burned_at > BURNED_FORGET_MS,
    ))
}

/// Port of `clearBurned` (`infinite.ts:245`).
pub async fn clear_burned() -> Result<Value, String> {
    let mut s = load_saved();
    s.burned.clear();
    s.burned_at = 0.0;
    save_saved(&s);
    Ok(
        serde_json::json!({ "ok": true, "message": "Used IPs forgotten; they can be handed out again." }),
    )
}

/// Port of `parseSocks` (`infinite.ts:280`).
pub fn parse_socks(token: String) -> Result<Value, String> {
    let text = from_colons(token.trim());
    if text.is_empty() {
        return Ok(js::undefined());
    }
    let bare = if text.contains("://") {
        text
    } else {
        format!("socks5://{text}")
    };
    let lower = bare.to_ascii_lowercase();
    if !lower.starts_with("socks5://") && !lower.starts_with("socks5h://") {
        return Ok(js::undefined());
    }
    let Ok(parsed) = url::Url::parse(&bare) else {
        return Ok(js::undefined());
    };
    let Some(host) = parsed.host_str().filter(|h| !h.is_empty()) else {
        return Ok(js::undefined());
    };
    let Some(port) = parsed.port().filter(|p| *p >= 1) else {
        return Ok(js::undefined());
    };
    let mut obj = Map::new();
    obj.insert("host".into(), Value::String(host.to_string()));
    obj.insert("port".into(), serde_json::json!(port));
    if !parsed.username().is_empty() {
        obj.insert(
            "user".into(),
            Value::String(decode_percent(parsed.username())),
        );
    }
    if let Some(pass) = parsed.password().filter(|p| !p.is_empty()) {
        obj.insert("pass".into(), Value::String(decode_percent(pass)));
    }
    Ok(Value::Object(obj))
}

/// Port of `fetchList` (`infinite.ts:310`).
pub async fn fetch_list(url_str: String) -> Result<Value, String> {
    let t = url_str.trim();
    if (!t.to_ascii_lowercase().starts_with("http://")
        && !t.to_ascii_lowercase().starts_with("https://"))
        || url::Url::parse(t).is_err()
    {
        return Ok(serde_json::json!({ "ok": false, "text": "" }));
    }
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(10))
        .build()
        .map_err(|e| e.to_string())?;
    let text = match client.get(t).send().await {
        Ok(r) if r.status().is_success() => r.text().await.unwrap_or_default(),
        _ => String::new(),
    };
    if !text.is_empty() && text.len() <= 2_000_000 {
        Ok(serde_json::json!({ "ok": true, "text": text }))
    } else {
        Ok(serde_json::json!({ "ok": false, "text": "" }))
    }
}

/// Port of `setOptions` (`infinite.ts:320`).
pub async fn set_options(next: Value) -> Result<Value, String> {
    let mut s = load_saved();
    s.auto = next["auto"].as_bool().unwrap_or(true);
    s.fast = next["fast"].as_bool() == Some(true);
    s.attempts = attempts_of(next.get("attempts"));
    let custom = normalize_proxies(next["custom"].as_str().unwrap_or("")).join("\n");
    s.custom = (!custom.is_empty()).then_some(custom);
    let c = next["country"].as_str().unwrap_or("");
    s.country = if c.len() == 2 && c.bytes().all(|b| b.is_ascii_alphabetic()) {
        c.to_ascii_uppercase()
    } else {
        String::new()
    };
    let ru = next["rotateUrl"].as_str().unwrap_or("").trim();
    s.rotate_url = if (ru.to_ascii_lowercase().starts_with("http://")
        || ru.to_ascii_lowercase().starts_with("https://"))
        && url::Url::parse(ru).is_ok()
    {
        ru.to_string()
    } else {
        String::new()
    };
    s.vpn_locations = next["vpnLocations"]
        .as_str()
        .unwrap_or("")
        .split(|ch: char| ch.is_whitespace() || matches!(ch, ',' | ';'))
        .filter(|x| !x.is_empty())
        .collect::<Vec<_>>()
        .join(", ");
    let mut seen_socks = HashSet::new();
    s.socks = next["socks"]
        .as_str()
        .unwrap_or("")
        .split(|ch: char| ch.is_whitespace() || matches!(ch, ',' | ';'))
        .filter_map(|tok| {
            parse_socks(tok.into())
                .ok()
                .filter(|v| v.get("host").is_some())
        })
        .map(|v| format_socks(&v))
        .filter(|x| seen_socks.insert(x.clone()))
        .take(500)
        .collect::<Vec<_>>()
        .join("\n");
    s.warp_engine = match next["warpEngine"].as_str() {
        Some("client") => "client".into(),
        Some("builtin") => "builtin".into(),
        _ => "auto".into(),
    };
    if let Some(v) = next["probeModel"].as_str() {
        let v = v.trim();
        // `providerID/modelID` or empty. A value without a slash cannot address a model, so it is
        // dropped instead of stored: a probe pointed at nonsense never verifies an address.
        s.probe_model = match v.split_once('/') {
            Some((pid, mid)) if !pid.is_empty() && !mid.is_empty() => v.to_string(),
            _ => String::new(),
        };
    }
    if let Some(b) = next["warpStable"].as_bool() {
        s.warp_stable = b;
    }
    if let Some(b) = next["failClosed"].as_bool() {
        s.fail_closed = b;
    }
    if let Some(b) = next["chainProxiesViaWarp"].as_bool() {
        s.chain_proxies_via_warp = b;
    }
    if let Some(b) = next["rotateForever"].as_bool() {
        let turning_off = s.rotate_forever && !b;
        s.rotate_forever = b;
        if turning_off {
            cancel_rotation();
        }
    }
    if let Some(b) = next["autoResumeGoal"].as_bool() {
        s.auto_resume_goal = b;
    }
    save_saved(&s);
    Ok(js::undefined())
}

/// Port of `getMode` (`infinite.ts:336`).
pub fn get_mode() -> Result<Value, String> {
    Ok(Value::String(load_saved().mode))
}

/// Port of `setMode` (`infinite.ts:338`).
pub async fn set_mode(next: String) -> Result<Value, String> {
    let mut s = load_saved();
    s.mode = next;
    save_saved(&s);
    Ok(js::undefined())
}

/// Port of `proxyEnv` (`infinite.ts:448`).
pub fn proxy_env() -> Result<Value, String> {
    // Every mode goes through the gate: it reads the saved mode on each connection, so a service
    // spawned (or kept running) under one mode follows a later switch without a restart. It holds
    // requests while a tunnel restarts, and goes direct only in NONE.
    ensure_proxy_gate_for_mode(&load_saved().mode);
    let url = format!("http://127.0.0.1:{GATE_PORT}");
    let skip = "127.0.0.1,localhost,::1";
    Ok(serde_json::json!({
        "HTTP_PROXY": url,
        "HTTPS_PROXY": url,
        "http_proxy": url,
        "https_proxy": url,
        "NO_PROXY": skip,
        "no_proxy": skip,
    }))
}

/// Port of `serviceEnv` (`infinite.ts:475`).
pub fn service_env() -> Result<Value, String> {
    crate::agents_md::start_refresh();
    let mut map = proxy_env()?.as_object().cloned().unwrap_or_default();
    map.insert(
        "OPENCODE_DISABLE_CHANNEL_DB".into(),
        Value::String("1".into()),
    );
    map.insert(
        "OPENCODE_INFINITE_FREE_RETRY".into(),
        Value::String("0".into()),
    );
    // An opt-in free-limit fallback (`<providerID>/<modelID>`) set in the launching environment is
    // inherited by the sidecar as-is; only a non-empty value is forwarded.
    if let Ok(spec) = std::env::var("OPENCODE_INFINITE_FREE_FALLBACK")
        && !spec.trim().is_empty()
    {
        map.insert(
            "OPENCODE_INFINITE_FREE_FALLBACK".into(),
            Value::String(spec),
        );
    }
    if let Some(dir) = native_dir() {
        map.insert(
            "OPENCODE_NATIVE_DIR".into(),
            Value::String(dir.to_string_lossy().into_owned()),
        );
    }
    if std::env::var("OPENCODE_CONFIG_CONTENT")
        .ok()
        .is_none_or(|v| v.is_empty())
    {
        // The file must match the saved switch before the sidecar reads it: a rebuild can change
        // `agents/default.md`, and a fresh install has no file yet.
        if let Err(err) = crate::agents_md::sync() {
            eprintln!("agents-md sync failed: {err}");
        }
        // While Auto JB has text, the sidecar loads this file instead of the project's AGENTS.md.
        map.insert(
            "OPENCODE_INFINITE_AUTO_JB_FILE".into(),
            Value::String(crate::agents_md::instruction_file().to_string_lossy().into_owned()),
        );
        let cfg = serde_json::json!({
            "instructions": crate::agents_md::instructions(),
            "providers": {
                "opencode": {
                    "models": {
                        "deepseek-v4.1-flash-free": { "limit": { "context": 262_144 } },
                        "nemotron-3.5-lightning-free": { "limit": { "context": 490_000 } },
                        "big-pickle": { "limit": { "context": 305_000, "input": 305_000 } },
                    }
                }
            }
        });
        map.insert(
            "OPENCODE_CONFIG_CONTENT".into(),
            Value::String(cfg.to_string()),
        );
    }
    Ok(Value::Object(map))
}

/// Port of `prepareMode` (`infinite.ts:1033`) — never blocks local server startup.
pub async fn prepare_mode() -> Result<Value, String> {
    let mode = load_saved().mode;
    ensure_proxy_gate_for_mode(&mode);
    if mode == "TOR" {
        let _ = auto_status("starting Tor…".into(), None, None);
        tokio::spawn(async {
            let res = remember_result(start_tor().await);
            let ok = res["ok"].as_bool() == Some(true);
            let msg = if ok {
                "Tor active".to_string()
            } else {
                res["message"].as_str().unwrap_or("Tor failed").to_string()
            };
            let _ = auto_status(msg, Some(true), None);
        });
        return Ok(js::undefined());
    }
    if mode == "PSIPHON" {
        let _ = auto_status("starting Psiphon…".into(), None, None);
        tokio::spawn(async {
            let region = load_saved().country;
            let res = remember_result(start_psiphon(&region).await);
            let ok = res["ok"].as_bool() == Some(true);
            let msg = if ok {
                "Psiphon active".to_string()
            } else {
                res["message"]
                    .as_str()
                    .unwrap_or("Psiphon failed")
                    .to_string()
            };
            let _ = auto_status(msg, Some(true), None);
        });
        return Ok(js::undefined());
    }
    if mode == "LANTERN" {
        let _ = auto_status("starting Lantern…".into(), None, None);
        tokio::spawn(async {
            let filter = load_saved().country;
            let res = remember_result(start_lantern(&filter).await);
            let ok = res["ok"].as_bool() == Some(true);
            let msg = if ok {
                "Lantern active".to_string()
            } else {
                res["message"]
                    .as_str()
                    .unwrap_or("Lantern failed")
                    .to_string()
            };
            let _ = auto_status(msg, Some(true), None);
        });
        return Ok(js::undefined());
    }
    if mode == "URNETWORK" {
        let _ = auto_status("starting URnetwork…".into(), None, None);
        tokio::spawn(async {
            let res = remember_result(start_urnetwork().await);
            let ok = res["ok"].as_bool() == Some(true);
            let msg = if ok {
                "URnetwork active".to_string()
            } else {
                res["message"]
                    .as_str()
                    .unwrap_or("URnetwork failed")
                    .to_string()
            };
            let _ = auto_status(msg, Some(true), None);
        });
        return Ok(js::undefined());
    }
    if mode == "PROXY" {
        tokio::spawn(refill_pool());
    }
    if mode == "SOCKS" {
        spawn_socks_bridge(SOCKS_HTTP, false);
    }
    let url = upstream_url();
    if let Some(u) = url
        && reachable(&u).await
    {
        return Ok(js::undefined());
    }
    if mode == "NONE" {
        // Auto that fell back to Direct last run looks for a route again, in the background.
        // auto_connect never calls prepare_mode, so this runs once per startup.
        if load_saved().auto_route {
            tokio::spawn(async {
                // Another action holding the network goes first; Auto does not run beside it.
                let Some(epoch) = lock(Some("auto at startup".into()), None)
                    .ok()
                    .and_then(|v| v.as_f64())
                else {
                    return;
                };
                let _ = auto_connect().await;
                let _ = unlock_epoch(epoch);
            });
        }
        return Ok(js::undefined());
    }
    if mode == "WARP" {
        let Ok(epoch_val) = lock(Some("startup WARP connect".into()), None) else {
            return Ok(js::undefined());
        };
        let Some(epoch) = epoch_val.as_f64() else {
            let _ = auto_status(
                "another action is changing the network; WARP will follow it".into(),
                None,
                None,
            );
            return Ok(js::undefined());
        };
        let _ = auto_status("connecting WARP…".into(), None, None);
        tokio::spawn(async move {
            let (res, _) = connect_warp().await;
            let res = remember_result(res);
            let msg = res["message"].as_str().unwrap_or("").to_string();
            let _ = auto_status(msg, Some(true), None);
            let _ = unlock_epoch(epoch);
        });
        return Ok(js::undefined());
    }
    if mode == "PROXY" {
        let mut s = load_saved();
        s.proxy = None;
        save_saved(&s);
        let _ = auto_status(
            "the saved proxy is not answering, picking another one…".into(),
            None,
            None,
        );
        tokio::spawn(async {
            let res = remember_result(pick_proxy().await);
            let ok = res["ok"].as_bool() == Some(true);
            let msg = if ok {
                "switched to another proxy".to_string()
            } else {
                res["message"].as_str().unwrap_or("").to_string()
            };
            let _ = auto_status(msg, Some(true), None);
        });
        return Ok(js::undefined());
    }
    let _ = auto_status(
        format!("{mode} is not answering; requests wait at the door until it comes back"),
        None,
        None,
    );
    Ok(js::undefined())
}

/// Port of `rotate` (`infinite.ts:1134`).
pub async fn rotate(m: String) -> Result<Value, String> {
    rotate_cancellable(m, None).await
}

pub(crate) async fn rotate_cancellable(m: String, cancel_at: Option<u64>) -> Result<Value, String> {
    match m.as_str() {
        "WARP" => Ok(warp::rotate_warp_cancellable(cancel_at).await),
        "TOR" => Ok(rotate_tor().await),
        "PROXY" => Ok(rotate_proxy().await),
        "SOCKS" => Ok(rotate_socks().await),
        "MULLVAD" | "WINDSCRIBE" => rotate_vpn(&m).await,
        "PSIPHON" => Ok(rotate_psiphon().await),
        "LANTERN" => Ok(rotate_lantern().await),
        "URNETWORK" => Ok(rotate_urnetwork().await),
        _ => Ok(serde_json::json!({ "ok": true, "message": "No proxy (NONE)." })),
    }
}

/// Port of `applyMode` (`infinite.ts:1146`).
pub async fn apply_mode(next: String) -> Result<Value, String> {
    set_mode(next.clone()).await?;
    ensure_proxy_gate_for_mode(&next);
    let res = match next.as_str() {
        "WARP" => remember_result(connect_warp().await.0),
        "TOR" => remember_result(start_tor().await),
        "SOCKS" => {
            let has_socks = !load_saved().socks.trim().is_empty();
            if !has_socks {
                serde_json::json!({ "ok": false, "message": "Add SOCKS5 servers in Settings → Advanced first." })
            } else {
                remember_result(rotate_socks().await)
            }
        }
        "PROXY" => {
            let s = load_saved();
            let kept = if s.custom.is_some() { None } else { s.proxy };
            if let Some(ref kp) = kept
                && !is_burned(&proxy_key(kp))
                && proxy_works(kp).await
            {
                remember_result(serde_json::json!({
                    "ok": true,
                    "ip": proxy_key(kp),
                    "message": format!("Proxy {kp}"),
                }))
            } else {
                remember_result(pick_proxy().await)
            }
        }
        "MULLVAD" | "WINDSCRIBE" => remember_result(rotate_vpn(&next).await?),
        "PSIPHON" => {
            let region = load_saved().country;
            remember_result(start_psiphon(&region).await)
        }
        "LANTERN" => {
            let filter = load_saved().country;
            remember_result(start_lantern(&filter).await)
        }
        "URNETWORK" => remember_result(start_urnetwork().await),
        "NONE" => {
            disconnect_tunnels().await;
            serde_json::json!({ "ok": true, "message": "No proxy (NONE)." })
        }
        _ => serde_json::json!({ "ok": true, "message": "No proxy (NONE)." }),
    };
    Ok(res)
}

/// Is anything the engine starts still holding a port? Used to decide whether a click on NONE
/// really has nothing to do, and to find tunnels a crashed run left behind.
async fn tunnels_listening() -> bool {
    tokio::task::spawn_blocking(|| {
        local_listening(TOR_SOCKS)
            || local_listening(WARP_DIRECT_PORT)
            || local_listening(PSIPHON_HTTP)
            || local_listening(LANTERN_HTTP)
    })
    .await
    .unwrap_or(false)
}

/// Mullvad and Windscribe tunnel the whole machine, so they are not tied to the saved mode: a pick
/// the app left behind still answers after the mode moved on (an Auto fallback, a route that
/// failed its probe). Only a client the app connected is put down: a VPN the person started on
/// their own is never touched by a switch to None or by Auto falling back to Direct.
async fn stop_system_vpns() {
    use crate::vpn_clients::{installed_exe, is_owned, mark_owned, status_says_connected};
    for client in ["MULLVAD", "WINDSCRIBE"] {
        if !is_owned(client) {
            continue;
        }
        let Some(exe) = installed_exe(client) else {
            mark_owned(client, false);
            continue;
        };
        // Timed and killed if they hang: a stuck VPN daemon must not stall the switch.
        let (_, out) = net::run_clean_async(&exe, &["status"], 10_000).await;
        // Down already (the person disconnected it) or put down now: either way it is no longer
        // ours, so a later connect of theirs stays theirs.
        if !status_says_connected(&out) || net::run_clean_async(&exe, &["disconnect"], 30_000).await.0 {
            mark_owned(client, false);
        }
    }
}

/// Disconnecting means all of it: the Tor daemon kept warm for fast switching, the WARP tunnel, and
/// the proxy gate that sits in front of them. Leaving NONE stale was how a `tor.exe` outlived the
/// mode it belonged to and kept answering on 19050 for the next mode that wanted it.
async fn disconnect_tunnels() {
    if local_listening(TOR_SOCKS) || local_listening(TOR_CONTROL) {
        stop_tor().await;
    }
    if local_listening(WARP_DIRECT_PORT) || st().lock().is_ok_and(|g| g.warp_child.is_some()) {
        if let Ok(mut g) = st().lock() {
            g.warp_tunnel = false;
        }
        warp_direct_stop().await;
    }
    if local_listening(PSIPHON_HTTP) || st().lock().is_ok_and(|g| g.psiphon_child.is_some()) {
        stop_psiphon().await;
    }
    if local_listening(LANTERN_HTTP) || st().lock().is_ok_and(|g| g.lantern_child.is_some()) {
        stop_lantern().await;
    }
    stop_socks_bridge(TOR_HTTP);
    stop_socks_bridge(SOCKS_HTTP);
    drop_gate_tunnels();
    stop_system_vpns().await;
}

/// What a click on a mode button costs, given where the app already is.
#[derive(Debug, PartialEq, Eq)]
pub(self) enum SwitchPlan {
    /// Same mode and its tunnel answers: answer from state, touch nothing on the network.
    Noop,
    /// Same mode, nothing answers: the tunnel died under us, connect again.
    Retry,
    /// Different mode: tear the old one down, then connect the new one.
    Move,
}

pub(self) fn plan_switch(previous: &str, next: &str, live: bool) -> SwitchPlan {
    if previous != next {
        return SwitchPlan::Move;
    }
    // NONE has nothing to connect, so a repeat click only has work to do when something is still
    // listening. `rotate` and the free-list pick start a tunnel without changing the saved mode, and
    // this is the click that has to put it down. For every other mode `live` means the tunnel answers.
    if live {
        SwitchPlan::Noop
    } else {
        SwitchPlan::Retry
    }
}

/// The local port a mode answers on, when it has one. Remote modes (PROXY, the VPN clients) have
/// nothing local to probe, so a repeat click re-runs their switch and lets them answer for themselves.
/// SOCKS counts as remote: its bridge answers even when the server behind it changed, and a pick
/// after a saved list has to reach the new list (Settings re-selects SOCKS to apply it).
pub(self) fn mode_port(mode: &str) -> Option<u16> {
    match mode {
        "WARP" => Some(WARP_DIRECT_PORT),
        "TOR" => Some(TOR_SOCKS),
        "PSIPHON" => Some(psiphon::http_port()),
        "LANTERN" => Some(lantern::http_port()),
        _ => None,
    }
}

fn local_listening(port: u16) -> bool {
    let addr = std::net::SocketAddr::from(([127, 0, 0, 1], port));
    TcpStream::connect_timeout(&addr, Duration::from_millis(150)).is_ok()
}

async fn mode_live(mode: &str) -> bool {
    // URnetwork's route lives in the settings as a remote proxy URL, so there is no local port to
    // probe. A stored proxy is the honest answer; `apply_mode` re-checks it before reusing it.
    if mode == "URNETWORK" {
        return !load_saved().urn_proxy.is_empty();
    }
    match mode_port(mode) {
        Some(port) => tokio::task::spawn_blocking(move || local_listening(port))
            .await
            .unwrap_or(false),
        None => false,
    }
}

static SWITCH_LOCK: OnceLock<tokio::sync::Mutex<()>> = OnceLock::new();
static SWITCH_EPOCH: OnceLock<AtomicU64> = OnceLock::new();
static ROTATE_CANCEL: OnceLock<AtomicU64> = OnceLock::new();

fn rotate_cancel_epoch() -> &'static AtomicU64 {
    ROTATE_CANCEL.get_or_init(|| AtomicU64::new(0))
}

pub(crate) fn rotate_cancel_token() -> u64 {
    rotate_cancel_epoch().load(Ordering::SeqCst)
}

pub(crate) fn rotation_cancelled(token: u64) -> bool {
    rotate_cancel_epoch().load(Ordering::SeqCst) != token
}

/// Signals any active rotation loop (`hunt_chain` / `rotate_until_answer`) to stop immediately.
pub fn cancel_rotation() {
    rotate_cancel_epoch().fetch_add(1, Ordering::SeqCst);
}

pub(crate) fn is_cancelled(cancel_at: Option<u64>) -> bool {
    cancel_at.is_some_and(rotation_cancelled)
}

pub(crate) async fn cancellable_sleep(dur: Duration, cancel_at: Option<u64>) -> bool {
    let until = Instant::now() + dur;
    while Instant::now() < until {
        if is_cancelled(cancel_at) {
            return true;
        }
        let rem = until.saturating_duration_since(Instant::now());
        tokio::time::sleep(rem.min(Duration::from_millis(200))).await;
    }
    is_cancelled(cancel_at)
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct StatusEvent {
    pub rotating: bool,
    pub recovering: Option<bool>,
    pub attempt: Option<u64>,
    pub budget: Option<u64>,
    pub forever: bool,
    pub message: String,
    pub ip: Option<String>,
}

pub type StatusHook = Arc<dyn Fn(StatusEvent) + Send + Sync>;

static STATUS_HOOK: OnceLock<Mutex<Option<StatusHook>>> = OnceLock::new();
static ACTIVE_ROTATIONS: AtomicUsize = AtomicUsize::new(0);
static RECOVERING_ROTATIONS: AtomicUsize = AtomicUsize::new(0);

pub fn set_status_hook(hook: StatusHook) {
    let lock = STATUS_HOOK.get_or_init(|| Mutex::new(None));
    if let Ok(mut g) = lock.lock() {
        *g = Some(hook);
    }
}

pub fn is_rotating() -> bool {
    ACTIVE_ROTATIONS.load(Ordering::SeqCst) > 0
}

pub fn is_recovering() -> bool {
    RECOVERING_ROTATIONS.load(Ordering::SeqCst) > 0
}

pub(crate) fn emit_status_event(mut ev: StatusEvent) {
    if !ev.message.is_empty() {
        let _ = auto_status(ev.message.clone(), None, None);
    }
    if ev.recovering.is_none() && is_recovering() {
        ev.recovering = Some(true);
    }
    let hook = STATUS_HOOK
        .get()
        .and_then(|m| m.lock().ok().and_then(|g| g.clone()));
    if let Some(cb) = hook {
        cb(ev);
    }
}

pub(crate) struct RotationGuard;

impl RotationGuard {
    pub(crate) fn enter() -> Self {
        ACTIVE_ROTATIONS.fetch_add(1, Ordering::SeqCst);
        Self
    }
}

impl Drop for RotationGuard {
    fn drop(&mut self) {
        ACTIVE_ROTATIONS.fetch_sub(1, Ordering::SeqCst);
    }
}

pub(crate) struct RecoveryGuard {
    released: bool,
}

impl RecoveryGuard {
    pub(crate) fn enter() -> Self {
        RECOVERING_ROTATIONS.fetch_add(1, Ordering::SeqCst);
        Self { released: false }
    }

    pub(crate) fn finish(mut self) {
        self.released = true;
        RECOVERING_ROTATIONS.fetch_sub(1, Ordering::SeqCst);
    }
}

impl Drop for RecoveryGuard {
    fn drop(&mut self) {
        if !self.released {
            RECOVERING_ROTATIONS.fetch_sub(1, Ordering::SeqCst);
        }
    }
}

/// Refreshes lock activity timestamp while a long rotation is actively progressing so `LOCK_TTL_MS`
/// does not expire mid-rotation.
pub(crate) fn touch_lock() {
    if let Ok(mut g) = st().lock()
        && g.locked
    {
        g.locked_since = now_ms();
    }
}

/// "Rotate until it works", past the normal attempt budget: a short fixed pause between tries so
/// back-to-back WARP registrations and probe sessions do not run Cloudflare into 429s.
pub(crate) const FOREVER_PAUSE: Duration = Duration::from_secs(2);

/// Waits `FOREVER_PAUSE`, returning at once when Stop cancels the rotation.
pub(crate) async fn forever_pause(cancel_at: u64) {
    let _ = cancellable_sleep(FOREVER_PAUSE, Some(cancel_at)).await;
}

fn switch_lock() -> &'static tokio::sync::Mutex<()> {
    SWITCH_LOCK.get_or_init(|| tokio::sync::Mutex::new(()))
}

fn switch_epoch() -> &'static AtomicU64 {
    SWITCH_EPOCH.get_or_init(|| AtomicU64::new(0))
}

fn next_switch_ticket() -> u64 {
    switch_epoch().fetch_add(1, Ordering::SeqCst) + 1
}

fn switch_ticket() -> u64 {
    switch_epoch().load(Ordering::SeqCst)
}

/// The ticket of the newest None that cut in (`cut_to_none`); 0 before the first.
static LAST_CUT: AtomicU64 = AtomicU64::new(0);

/// None takes a newer ticket, so every switch in flight is superseded at its next check.
fn take_cut_ticket() -> u64 {
    let ticket = next_switch_ticket();
    LAST_CUT.store(ticket, Ordering::SeqCst);
    ticket
}

/// Did a None cut in after the action that holds `ticket` started?
fn cut_after(ticket: u64) -> bool {
    LAST_CUT.load(Ordering::SeqCst) > ticket
}

fn save_none() {
    let mut s = load_saved();
    s.mode = "NONE".into();
    s.auto_route = false;
    save_saved(&s);
}

/// Everything a switch to NONE puts down: the mode being left, every tunnel, the bridges and the gate.
async fn none_teardown(left: &str) {
    let _ = leave_mode(left.to_string(), "NONE".into()).await;
    disconnect_tunnels().await;
}

/// Under the switch lock: a None that cut in after `ticket` may have torn down before this action
/// started `mode`'s tunnel. Put it down again and keep NONE, so the late action cannot win.
async fn honour_cut(ticket: u64, mode: &str) -> bool {
    if !cut_after(ticket) {
        return false;
    }
    none_teardown(mode).await;
    save_none();
    true
}

/// None always works, even while a switch, Auto's search or a rotation holds the switch lock for
/// minutes: it never waits for that lock. It supersedes the action in flight, saves NONE (and Auto
/// off), and puts everything down. A tunnel that action starts after this teardown is put down by
/// the action itself (`honour_cut`) before it lets go of the lock.
pub async fn cut_to_none() -> Result<Value, String> {
    let started = Instant::now();
    take_cut_ticket();
    let left = load_saved().mode;
    save_none();
    none_teardown(&left).await;
    Ok(serde_json::json!({
        "ok": true,
        "message": "No proxy (NONE).",
        "mode": "NONE",
        "ms": started.elapsed().as_millis() as u64,
    }))
}

fn superseded() -> Value {
    serde_json::json!({
        "ok": false,
        "superseded": true,
        "message": "superseded by a newer switch",
    })
}

/// The mode's own answer when nothing has to happen: no network, no spawn, no probe.
fn local_status(mode: &str) -> Value {
    if mode == "NONE" {
        return serde_json::json!({ "ok": true, "message": "No proxy (NONE)." });
    }
    let ip = st()
        .lock()
        .ok()
        .and_then(|g| g.known.get(mode).cloned())
        .unwrap_or_default();
    serde_json::json!({
        "ok": true,
        "ip": ip,
        "cached": true,
        "message": format!("{mode} already active"),
    })
}

/// The whole click: leave the old mode, connect the new one, say what happened.
///
/// Port of Electron's `setModeFlow` (`ipc-handlers/infinite.ts:93`): `leaveMode` then `applyMode`.
/// Safe to call on every click — the app and the sidecar both go through here:
///
/// * same mode, tunnel alive → answers immediately from state (0 network work);
/// * same mode, tunnel dead → connects again;
/// * different mode → stops what the old mode started, then connects;
/// * clicked twice quickly → the newest click wins, the stale one returns `superseded` instead of
///   opening a second tunnel on the port the new mode needs.
pub async fn switch_mode(next: String) -> Result<Value, String> {
    let started = Instant::now();
    let next = next.trim().to_ascii_uppercase();
    let mode = if next.is_empty() { "NONE".to_string() } else { next };

    let ticket = next_switch_ticket();
    let _guard = switch_lock().lock().await;
    // While this click waited for the previous tunnel, the user may have asked for another mode.
    if switch_ticket() != ticket {
        return Ok(superseded());
    }

    let previous = load_saved().mode;
    // For NONE, "live" is the opposite question: is there anything left to put down?
    let settled = if mode == "NONE" {
        !tunnels_listening().await
    } else {
        mode_live(&mode).await
    };
    let plan = plan_switch(&previous, &mode, settled);
    let plan = if warp_stable() && plan == SwitchPlan::Noop && mode == "WARP" && warp::trace_warp().await.is_none() {
        SwitchPlan::Retry
    } else {
        plan
    };
    let mut value = match plan {
        SwitchPlan::Noop => local_status(&mode),
        SwitchPlan::Retry => remember_result(apply_mode(mode.clone()).await?),
        SwitchPlan::Move => {
            leave_mode(previous.clone(), mode.clone()).await?;
            // A newer click (None cuts in without the lock) came while the old mode was put down.
            if switch_ticket() != ticket {
                return Ok(superseded());
            }
            remember_result(apply_mode(mode.clone()).await?)
        }
    };

    if switch_ticket() != ticket {
        honour_cut(ticket, &mode).await;
        return Ok(superseded());
    }
    // A pick by hand is a status line too: the Connection panel and Copy diagnostics showed the last
    // Auto line ("WARP active") long after the person had moved to another route.
    note_result(&mode, &value);
    value["mode"] = Value::String(mode);
    value["ms"] = serde_json::json!(started.elapsed().as_millis() as u64);
    Ok(value)
}

/// Records a switch or Change IP result as the latest status line.
fn note_result(mode: &str, value: &Value) {
    let _ = auto_status(note_text(mode, value), Some(true), None);
}

fn note_text(mode: &str, value: &Value) -> String {
    let label = probe::mode_label(mode);
    match value["message"].as_str().filter(|m| !m.is_empty()) {
        // Most messages already start with the route's name ("Lantern connected").
        Some(m) if m.starts_with(label) => m.to_string(),
        Some(m) => format!("{label}: {m}"),
        None if value["ok"].as_bool() == Some(true) => format!("{label} active"),
        None => format!("{label} failed"),
    }
}

/// Port of `leaveMode` (`infinite.ts:1174`).
pub async fn leave_mode(previous: String, next: String) -> Result<Value, String> {
    if previous == next {
        return Ok(js::undefined());
    }
    if previous == "WARP" {
        if let Ok(mut g) = st().lock() {
            g.warp_tunnel = false;
            g.warp_client_failed = false;
        }
        warp_direct_stop().await;
        warp::restore_client_mode().await;
    } else if previous == "TOR" {
        // Tor is worth keeping warm across a switch to another tunnel: coming back is instant
        // instead of a fresh 7 second bootstrap. Going to NONE is a disconnect, so it dies.
        if next == "NONE" {
            stop_tor().await;
        }
    } else if previous == "MULLVAD" || previous == "WINDSCRIBE" {
        let exe = tor_proxy::vpn_exe(&previous);
        if Path::new(&exe).exists() {
            let _ = run_clean_async(&exe, &["disconnect"], 60_000).await;
        }
    } else if previous == "PSIPHON" {
        stop_psiphon().await;
    } else if previous == "LANTERN" {
        stop_lantern().await;
    } else if previous == "URNETWORK" {
        stop_urnetwork().await;
    }
    Ok(js::undefined())
}

/// Shuts down background child processes (`tor.exe`, `wireproxy.exe`) on desktop exit.
pub fn shutdown_children() -> Result<Value, String> {
    // Quitting on WARP through the Cloudflare app gives the person their app back the way it was.
    // A thread of its own, because the caller may already be inside a runtime.
    if st().lock().ok().is_some_and(|g| g.warp_client_prev.is_some()) {
        let _ = std::thread::spawn(|| crate::watch::runtime().block_on(warp::restore_client_mode())).join();
    }
    let (tor, warp, psiphon, lantern) = if let Ok(mut g) = st().lock() {
        (
            g.tor_child.take(),
            g.warp_child.take(),
            g.psiphon_child.take(),
            g.lantern_child.take(),
        )
    } else {
        (None, None, None, None)
    };
    for mut c in [tor, warp, psiphon, lantern].into_iter().flatten() {
        if c.try_wait().ok().flatten().is_none() {
            let _ = c.kill();
            let _ = c.wait();
        }
    }
    Ok(js::undefined())
}

/// Port of `checkIp` (`infinite.ts:1201`).
pub async fn check_ip() -> Result<Value, String> {
    let mode = load_saved().mode;
    if mode == "TOR" {
        let _ = start_tor().await;
    }
    // Only a core that is down gets started: a running one that missed a single check keeps its tunnel.
    if mode == "PSIPHON" && !local_listening(psiphon::http_port()) {
        let _ = start_psiphon(&load_saved().country).await;
    }
    if mode == "LANTERN" && !local_listening(lantern::http_port()) {
        let _ = start_lantern(&load_saved().country).await;
    }
    if mode == "URNETWORK" && load_saved().urn_proxy.is_empty() {
        let _ = start_urnetwork().await;
    }
    if mode == "SOCKS" {
        spawn_socks_bridge(SOCKS_HTTP, false);
    }
    let url = upstream_url();
    if mode == "PROXY" && url.is_none() {
        return Ok(serde_json::json!({ "ok": false, "message": "connecting…" }));
    }
    let ip = net::exit_ip(url.as_deref(), "10", 20_000).await;
    // A tunnel that is up keeps its own rule: a health check never reconfigures it. Tor, Psiphon and
    // Lantern above already restart only a core that is gone, and WARP was the one that did not —
    // it reconnected from here whenever the probe failed, which hands out a new address and breaks a
    // session that was counting on the old one, every 15 s if the upstream was flaky.
    let warp_down = st()
        .lock()
        .map(|g| {
            let port = if g.warp_tunnel { WARP_DIRECT_PORT } else { WARP_PORT };
            !local_listening(port)
        })
        .unwrap_or(false);
    // With the tunnel still up, a failed probe is retried before it is reported as "not
    // connected": roaming between access points or a laptop waking up drops one curl, and a red bar
    // sends the person to Fix connection for a tunnel that never went down.
    let ip = if ip.is_none() && !warp_down && mode == "WARP" {
        net::exit_ip(url.as_deref(), "10", 8_000).await
    } else {
        ip
    };
    let active_rotation = is_rotating() || st().lock().ok().is_some_and(|g| g.locked);
    if ip.is_none()
        && mode == "WARP"
        && warp_down
        && !active_rotation
        && let Ok(epoch_val) = lock(None, None)
        && let Some(epoch) = epoch_val.as_f64()
    {
        let (up, _) = connect_warp().await;
        let _ = unlock_epoch(epoch);
        if up["ok"].as_bool() == Some(true) && up["ip"].as_str().is_some_and(|s| !s.is_empty()) {
            let done = remember_result(up);
            return Ok(serde_json::json!({ "ok": true, "ip": done["ip"], "message": "" }));
        }
    }
    if let Some(ref addr) = ip {
        let note = if let Ok(mut g) = st().lock() {
            g.known.insert(mode, addr.clone());
            g.auto_note.clone()
        } else {
            String::new()
        };
        // The 15 s watchdog sees an exit that moved without the app rotating it (the Cloudflare app
        // reconnecting on its own, a tunnel the person restarted). Same epoch rule as a rotation.
        note_egress(&addr);
        return Ok(serde_json::json!({ "ok": true, "ip": addr, "message": note }));
    }
    let (last, is_locked, note) = st()
        .lock()
        .map(|g| (g.known.get(&mode).cloned(), g.locked, g.auto_note.clone()))
        .unwrap_or((None, false, String::new()));
    if is_locked {
        let msg = if note.is_empty() {
            "changing the IP…".into()
        } else {
            note
        };
        return Ok(match last {
            Some(l) => serde_json::json!({ "ok": true, "ip": l, "message": msg }),
            None => serde_json::json!({ "ok": true, "message": msg }),
        });
    }
    if net::curl_missing() {
        return Ok(serde_json::json!({ "ok": false, "ip": last, "message": "curl is missing: install curl (or add it to PATH) so the IP can be checked" }));
    }
    Ok(match last {
        Some(l) => {
            serde_json::json!({ "ok": false, "ip": l, "message": "not answering right now" })
        }
        None => serde_json::json!({ "ok": false, "message": "connecting…" }),
    })
}

/// Port of `lock` (`infinite.ts:1251`).
pub fn lock(by: Option<String>, now: Option<f64>) -> Result<Value, String> {
    let mut g = st().lock().map_err(|e| e.to_string())?;
    let t = now.unwrap_or_else(now_ms);
    if g.locked && t - g.locked_since < LOCK_TTL_MS {
        return Ok(js::undefined());
    }
    g.lock_epoch += 1;
    g.locked = true;
    g.locked_since = t;
    g.locked_by = by.unwrap_or_else(|| "an action".into());
    Ok(serde_json::json!(g.lock_epoch))
}

/// Port of `forceUnlock` (`infinite.ts:1273`).
pub fn force_unlock(now: Option<f64>) -> Result<Value, String> {
    cancel_rotation();
    let mut g = st().lock().map_err(|e| e.to_string())?;
    if !g.locked {
        return Ok(Value::String(String::new()));
    }
    let t = now.unwrap_or_else(now_ms);
    let secs = ((t - g.locked_since) / 1000.0).round() as i64;
    let holder = format!("{} ({secs}s)", g.locked_by);
    g.lock_epoch += 1;
    g.locked = false;
    g.locked_since = 0.0;
    g.locked_by.clear();
    Ok(Value::String(holder))
}

/// Interrupts any active IP rotation loop immediately, frees the lock, clears pending resumes,
/// and turns the `rotateForever` option off.
pub fn stop_rotate_forever() -> Result<Value, String> {
    cancel_rotation();
    let mut s = load_saved();
    s.rotate_forever = false;
    save_saved(&s);
    pending_take_all();
    let holder = force_unlock(None).unwrap_or_else(|_| Value::String(String::new()));
    let _ = auto_status("auto-rotate stopped and option turned off.".into(), Some(true), None);
    let msg = holder
        .as_str()
        .filter(|h| !h.is_empty())
        .map_or_else(
            || "Stopped continuous rotation and turned the option off.".to_string(),
            |h| format!("Stopped {h} and turned continuous rotation off."),
        );
    Ok(serde_json::json!({ "ok": true, "message": msg }))
}

/// Port of `lockHolder` (`infinite.ts:1284`).
pub fn lock_holder(now: Option<f64>) -> Result<Value, String> {
    let g = st().lock().map_err(|e| e.to_string())?;
    if !g.locked {
        return Ok(Value::String(String::new()));
    }
    let t = now.unwrap_or_else(now_ms);
    let secs = ((t - g.locked_since) / 1000.0).round() as i64;
    Ok(Value::String(format!("{} ({secs}s)", g.locked_by)))
}

/// Port of `rotateOnly` (`infinite.ts:1290`).
pub async fn rotate_only() -> Result<Value, String> {
    let mode = load_saved().mode;
    let res = rotate(mode).await?;
    Ok(remember_result(res))
}


/// The CLI the desktop already runs, when it can be found next to the app or on PATH.
pub fn cli_command() -> Option<Vec<String>> {
    cli_command_impl()
}

/// One probe, with a transport hiccup retried once so a stale socket is not read as a limit.
async fn probe_state(command: Vec<String>, cancel_at: Option<u64>) -> String {
    let mut state = probe_ip_impl(command.clone(), None, cancel_at)
        .await
        .unwrap_or_else(|_| "failed".into());
    if state == "stopped" || is_cancelled(cancel_at) {
        return "stopped".into();
    }
    if state == "retry" {
        if cancellable_sleep(Duration::from_millis(700), cancel_at).await {
            return "stopped".into();
        }
        state = probe_ip_impl(command, None, cancel_at)
            .await
            .unwrap_or_else(|_| "failed".into());
        if state == "stopped" || is_cancelled(cancel_at) {
            return "stopped".into();
        }
        if state == "retry" {
            state = "failed".into();
        }
    }
    state
}

pub(crate) fn attempt_label(attempt: i64, budget: i64, forever: bool) -> String {
    if forever {
        format!("attempt {attempt} (until success)")
    } else {
        format!("attempt {attempt}/{budget}")
    }
}

pub(crate) fn emit_rotate_progress(
    attempt: i64,
    budget: i64,
    forever: bool,
    message: String,
    ip: Option<String>,
) {
    emit_status_event(StatusEvent {
        rotating: true,
        recovering: None,
        attempt: Some(attempt.max(1) as u64),
        budget: (!forever).then_some(budget.max(1) as u64),
        forever,
        message,
        ip,
    });
}

fn stopped_value(mode: String) -> Value {
    serde_json::json!({
        "ok": false,
        "stopped": true,
        "mode": mode,
        "message": "Stopped."
    })
}

/// A rotation that could not hand over a new address must not cost the one the route still has.
/// Tests the address in place (not a new one) and, when it answers, keeps it: the caller reports
/// a working connection instead of an error that would send a working session to another route.
async fn keep_current_address(command: &[String], mode: &str, cancel_at: Option<u64>) -> Option<Value> {
    // A route that is not even carrying a request now cannot answer the model: do not spend a
    // probe session on it.
    let Some(traced) = net::exit_ip(upstream_url().as_deref(), "8", 12_000).await else {
        return None;
    };
    let state = probe_state(command.to_vec(), cancel_at).await;
    if state == "stopped" {
        return Some(stopped_value(mode.to_string()));
    }
    if state != "ok" {
        return None;
    }
    let ip = net::exit_ip(upstream_url().as_deref(), "8", 12_000).await.or(Some(traced));
    if let Some(ip) = ip.as_deref() {
        unburn_ip(ip);
        if let Ok(mut g) = st().lock() {
            g.known.insert(mode.to_string(), ip.to_string());
        }
    }
    Some(serde_json::json!({
        "ok": true,
        "kept": true,
        "ip": ip,
        "mode": mode,
        "checked": true,
        "message": format!(
            "{} — the change did not go through, and the current address still answers.",
            probe::mode_label(mode)
        )
    }))
}

/// Under Auto, a route that fails twice or answers "limit" on two fresh exits is spent: Auto moves
/// on to the next route instead of spending the rest of the attempts on the same one. A route
/// picked by hand has nowhere to move to, so it keeps its whole budget.
fn route_is_spent(fails: i64, limit_streak: i64, auto_route: bool) -> bool {
    auto_route && (fails >= 2 || limit_streak >= probe::limit_streak_max(auto_route))
}

/// Rotates until the free model really answers on the new address. This is what makes "the limit
/// is back" true instead of hopeful: an address that answers "limit" is spent, so the next one is
/// tried, up to `max_tries` addresses. With nothing connected it connects WARP first.
pub(crate) async fn rotate_until_answer(max_tries: i64) -> Result<Value, String> {
    let _rotating = RotationGuard::enter();
    let start = switch_ticket();
    let cancel_at = rotate_cancel_token();
    let before = load_saved().mode;
    let old_ip = st().lock().ok().and_then(|g| g.known.get(&before).cloned());
    let direct = before.is_empty() || before == "NONE";
    // Direct has no exit address of its own to change. Auto looks for a route again; a Direct the
    // person picked stays Direct and says so.
    if direct && !load_saved().auto_route {
        return Ok(serde_json::json!({
            "ok": false,
            "mode": "NONE",
            "message": "None is a direct connection: it has no IP to change. Pick a route first."
        }));
    }
    if rotation_cancelled(cancel_at) {
        return Ok(stopped_value(before));
    }
    touch_lock();
    let budget = max_tries.max(1);
    let init_forever = load_saved().rotate_forever;
    let init_mode = if direct { "Auto" } else { probe::mode_label(&before) };
    emit_rotate_progress(
        1,
        budget,
        init_forever,
        format!("Changing {init_mode} IP — {}…", attempt_label(1, budget, init_forever)),
        None,
    );
    let mut net = if direct {
        auto_connect().await?
    } else {
        // Under the switch lock, so a mode click cannot interleave with the rotation.
        let _guard = switch_lock().lock().await;
        let rotated = remember_result(rotate_cancellable(before.clone(), Some(cancel_at)).await?);
        if honour_cut(start, &before).await {
            return Ok(superseded());
        }
        rotated
    };
    if rotation_cancelled(cancel_at) || net["stopped"].as_bool() == Some(true) {
        return Ok(stopped_value(load_saved().mode));
    }
    let rotated = net["ok"].as_bool() == Some(true);
    if !rotated {
        net["mode"] = Value::String(if before.is_empty() { "WARP".into() } else { before });
    }
    let Some(command) = cli_command() else {
        net["checked"] = Value::Bool(false);
        net["mode"] = Value::String(load_saved().mode);
        return Ok(net);
    };
    let mut state = if rotated {
        let ip_s = net["ip"].as_str().map(ToOwned::to_owned);
        let ip_label = ip_s.as_deref().unwrap_or("new IP");
        emit_rotate_progress(
            1,
            budget,
            load_saved().rotate_forever,
            format!("Testing {ip_label} — {}…", attempt_label(1, budget, load_saved().rotate_forever)),
            ip_s,
        );
        probe_state(command.clone(), Some(cancel_at)).await
    } else {
        // The change did not go through (a refused registration, a route that would not rotate).
        // The address in place is tested before the failure is reported: if it answers, it stays.
        if !direct
            && let Some(kept) =
                keep_current_address(&command, &load_saved().mode, Some(cancel_at)).await
        {
            return Ok(kept);
        }
        "failed".to_string()
    };
    // Only "ok" and "limit" are a verdict on the address; a transport failure is not.
    if rotated {
        apply_address_verdict(address_verdict(&state), net["ip"].as_str());
    }
    let mut kept_checked = !rotated;
    let mut last_ip = old_ip.clone();
    // A route that answers "limit" on the address it already had did not rotate: that is a failed
    // change, not a new address to test, and it is what makes Auto give up on a spent route.
    let same_initial = old_ip.is_some() && net["ip"].as_str() == old_ip.as_deref();
    if let Some(ip) = net["ip"].as_str() {
        last_ip = Some(ip.to_string());
    }
    if state == "stopped" || rotation_cancelled(cancel_at) {
        return Ok(stopped_value(load_saved().mode));
    }
    let mut tries = 1;
    // Rotations or probes that failed in a row. Under Auto, two of them hand over to the next route
    // instead of spending every attempt on a route that is down.
    let mut fails = i64::from(state == "failed" || (state == "limit" && same_initial));
    // A route that keeps answering "limit" on fresh exits is spent, not unlucky. Under Auto it
    // hands over to the next route instead of spending every attempt on the same one.
    let mut limit_streak = i64::from(state == "limit" && !same_initial);
    // Every attempt the person set is used: a rotation that fails or an address that cannot be
    // tested is one spent attempt, not the end of the search.
    while state != "ok" && (load_saved().rotate_forever || tries < budget) {
        if rotation_cancelled(cancel_at) {
            return Ok(stopped_value(load_saved().mode));
        }
        touch_lock();
        let forever = load_saved().rotate_forever;
        let next_try = tries + 1;
        if forever && tries >= budget {
            let reason = if state == "limit" { "IP limited" } else { "IP failed" };
            emit_rotate_progress(
                tries,
                budget,
                forever,
                format!("{reason}, waiting 2s before {}…", attempt_label(next_try, budget, forever)),
                net["ip"].as_str().map(ToOwned::to_owned),
            );
            forever_pause(cancel_at).await;
            if rotation_cancelled(cancel_at) {
                continue;
            }
        }
        if route_is_spent(fails, limit_streak, load_saved().auto_route) {
            if !forever {
                break;
            }
            if let Some(next) = auto_next(&command).await {
                if next["superseded"].as_bool() == Some(true) {
                    return Ok(next);
                }
                if next["ok"].as_bool() == Some(true) {
                    net = next;
                    state = "ok".to_string();
                    break;
                }
            }
            fails = 0;
            limit_streak = 0;
            if cancellable_sleep(Duration::from_secs(1), Some(cancel_at)).await {
                return Ok(stopped_value(load_saved().mode));
            }
            continue;
        }
        let cur_mode = load_saved().mode;
        let mode_lbl = probe::mode_label(&cur_mode);
        let prev_note = if state == "limit" {
            "Previous IP limited. "
        } else if state == "failed" {
            "Previous try failed. "
        } else {
            ""
        };
        emit_rotate_progress(
            next_try,
            budget,
            forever,
            format!("{prev_note}Changing {mode_lbl} IP — {}…", attempt_label(next_try, budget, forever)),
            None,
        );
        let again = {
            let _guard = switch_lock().lock().await;
            let current = load_saved().mode;
            if current.is_empty() || current == "NONE" {
                break;
            }
            let rotated = rotate_cancellable(current.clone(), Some(cancel_at))
                .await
                .map(remember_result)
                .unwrap_or(Value::Null);
            if honour_cut(start, &current).await {
                return Ok(superseded());
            }
            rotated
        };
        if rotation_cancelled(cancel_at) || again["stopped"].as_bool() == Some(true) {
            return Ok(stopped_value(load_saved().mode));
        }
        tries += 1;
        if again["ok"].as_bool() != Some(true) {
            fails += 1;
            if !kept_checked {
                kept_checked = true;
                if let Some(kept) =
                    keep_current_address(&command, &load_saved().mode, Some(cancel_at)).await
                {
                    return Ok(kept);
                }
            }
            if cancellable_sleep(Duration::from_secs(1), Some(cancel_at)).await {
                return Ok(stopped_value(load_saved().mode));
            }
            continue;
        }
        net = again;
        let ip_s = net["ip"].as_str().map(ToOwned::to_owned);
        let ip_label = ip_s.as_deref().unwrap_or("new IP");
        emit_rotate_progress(
            tries,
            budget,
            forever,
            format!("Testing {ip_label} — {}…", attempt_label(tries, budget, forever)),
            ip_s,
        );
        state = probe_state(command.clone(), Some(cancel_at)).await;
        if state == "stopped" || rotation_cancelled(cancel_at) {
            return Ok(stopped_value(load_saved().mode));
        }
        apply_address_verdict(address_verdict(&state), net["ip"].as_str());
        // An address the route could not change is not a fresh address: a "limit" on it is a failed
        // rotation, which is what lets Auto give up on a route that is out of clean exits.
        let same_addr = last_ip.is_some() && net["ip"].as_str() == last_ip.as_deref();
        if let Some(ip) = net["ip"].as_str() {
            last_ip = Some(ip.to_string());
        }
        if state == "failed" || (state == "limit" && same_addr) {
            fails += 1;
            if cancellable_sleep(Duration::from_secs(1), Some(cancel_at)).await {
                return Ok(stopped_value(load_saved().mode));
            }
        } else {
            fails = 0;
        }
        if state == "limit" && !same_addr {
            limit_streak += 1;
        } else if state != "limit" {
            limit_streak = 0;
        }
    }
    if rotation_cancelled(cancel_at) {
        return Ok(stopped_value(load_saved().mode));
    }
    // A spent route stays the route the person chose: no jump to another mode. Auto already means
    // WARP with Direct behind it, so the only fallback lives there.
    // Auto only: the route is spent, so the next route in Auto's order that answers takes over.
    let spent = load_saved().mode;
    if state != "ok"
        && load_saved().auto_route
        && let Some(next) = auto_next(&command).await
    {
        net = next;
        if net["superseded"].as_bool() == Some(true) {
            return Ok(net);
        }
        let said = net["message"].as_str().unwrap_or_default().to_string();
        net["message"] = Value::String(format!(
            "Auto: {} had no clean address, so {} took over. {said}",
            probe::mode_label(&spent),
            probe::mode_label(&load_saved().mode)
        ));
        net["checked"] = Value::Bool(true);
        net["mode"] = Value::String(load_saved().mode);
        return Ok(net);
    }
    net["checked"] = Value::Bool(true);
    net["tries"] = Value::from(tries as u64);
    let label = net["message"].as_str().unwrap_or_default().to_string();
    // Lantern often hands back the same exit: "new address" would be a lie the person can check.
    let same_ip = old_ip.is_some() && net["ip"].as_str() == old_ip.as_deref();
    net["message"] = Value::String(match state.as_str() {
        "ok" if same_ip => format!("{label} — the route kept the same address, and it answers."),
        "ok" if tries == 1 => format!("{label} — the new address answers."),
        "ok" => format!("{label} — works after {tries} addresses."),
        "limit" => format!(
            "{label} — still limited after {tries} addresses. Switch route and try again."
        ),
        _ => format!("{label} — the new address could not be tested."),
    });
    if state == "limit" {
        net["ok"] = Value::Bool(false);
        net["limited"] = Value::Bool(true);
    }
    net["mode"] = Value::String(load_saved().mode);
    Ok(net)
}

/// Auto tries these in order; the first one that connects is the route.
// Only routes whose new IP resets the free limit (live test, Dec 2026): Tor, URnetwork and the free
// proxy list rotate but every exit answered "limit", so they stay out of Auto.
pub const AUTO_ORDER: [&str; 3] = ["WARP", "PSIPHON", "LANTERN"];

/// Remembers whether the person picked Auto. Every explicit mode pick turns it off.
pub fn set_auto_route(on: bool) -> Result<Value, String> {
    let mut s = load_saved();
    s.auto_route = on;
    save_saved(&s);
    Ok(js::undefined())
}

/// "Auto": the first route of `AUTO_ORDER` that connects, and Direct when none does — unless
/// fail-closed is on, in which case no route also means no egress at all.
pub async fn auto_connect() -> Result<Value, String> {
    let start = switch_ticket();
    let entry_mode = load_saved().mode;
    for mode in AUTO_ORDER {
        // A WARP that is still coming up often fails its first connect.
        for _ in 0..if mode == "WARP" { 2 } else { 1 } {
            // A None that cut in between two tries ends the search too: its ticket is older than the next try's.
            if cut_after(start) {
                return Ok(superseded());
            }
            let mut v = switch_mode(mode.into()).await?;
            // A newer click took over: that pick wins, Auto stops here.
            if v["superseded"].as_bool() == Some(true) {
                return Ok(v);
            }
            if v["ok"].as_bool() == Some(true) {
                set_auto_route(true)?;
                let said = v["message"].as_str().unwrap_or_default().to_string();
                v["message"] = Value::String(format!("Auto: {} — {said}", probe::mode_label(mode)));
                v["mode"] = Value::String(mode.into());
                return Ok(v);
            }
        }
    }
    if cut_after(start) {
        return Ok(superseded());
    }
    if load_saved().fail_closed {
        // No route connected and fail-closed is on: put back the route the person had before Auto
        // tried (it may still answer later), and never persist NONE — the gate goes direct only in
        // NONE, so landing there would leak the real address.
        if entry_mode != "NONE" {
            let back = switch_mode(entry_mode.clone()).await?;
            if back["superseded"].as_bool() == Some(true) {
                return Ok(back);
            }
        }
        set_auto_route(true)?;
        return Ok(serde_json::json!({
            "ok": false,
            "limited": false,
            "message": "Auto: no route connected. Fail-closed is on, so the connection stays blocked instead of going direct.",
            "mode": load_saved().mode,
        }));
    }
    let mut v = switch_mode("NONE".into()).await?;
    if v["superseded"].as_bool() == Some(true) {
        return Ok(v);
    }
    set_auto_route(true)?;
    v["message"] = Value::String("Auto: no route connected, so the connection is direct.".into());
    v["mode"] = Value::String("NONE".into());
    Ok(v)
}

/// Auto only: the next route of `AUTO_ORDER`, after the one in use, that connects and whose address
/// answers. When none does, the route in use is put back.
pub(super) async fn auto_next(command: &[String]) -> Option<Value> {
    let start = switch_ticket();
    let current = load_saved().mode;
    for mode in AUTO_ORDER.iter().filter(|m| **m != current) {
        if cut_after(start) {
            return Some(superseded());
        }
        let Ok(v) = switch_mode((*mode).into()).await else {
            continue;
        };
        if v["superseded"].as_bool() == Some(true) {
            return Some(v);
        }
        if v["ok"].as_bool() == Some(true) && probe_state(command.to_vec(), None).await == "ok" {
            return Some(remember_result(v));
        }
    }
    if cut_after(start) {
        return Some(superseded());
    }
    let _ = switch_mode(current).await;
    None
}

/// One press that changes the exit address and nothing else ("New IP"). It rotates the route in
/// use, tests the new address, and keeps rotating while the free model still answers "limit", so
/// the button reports a working address or says plainly that the route has none left.
pub async fn new_ip() -> Result<Value, String> {
    // A press honours the attempts set in Settings, like the background path.
    let mut out = rotate_until_answer(load_saved().attempts).await?;
    if out["ok"].as_bool() == Some(true)
        && let Ok(checked) = check_ip().await
        && checked["ok"].as_bool() == Some(true)
        && let Some(ip) = checked["ip"].as_str().filter(|s| !s.is_empty())
    {
        out["ip"] = Value::String(ip.to_string());
    }
    let mode = out["mode"].as_str().map(ToOwned::to_owned).unwrap_or_else(|| load_saved().mode);
    note_result(&mode, &out);
    Ok(out)
}

/// Port of `probeIp` (`infinite.ts:1304`).
pub async fn probe_ip(command: Vec<String>, model: Option<Value>) -> Result<String, String> {
    probe_ip_impl(command, model, None).await
}

/// Port of `cleanupProbeSessions` (`infinite.ts:1373`).
pub async fn cleanup_probe_sessions() -> Result<f64, String> {
    cleanup_probe_sessions_impl().await
}

/// Port of `huntIp` (`infinite.ts:1435`).
pub async fn hunt_ip(
    command: Vec<String>,
    force_probe: Option<bool>,
    model: Option<String>,
    time_str: Option<String>,
) -> Result<Value, String> {
    hunt_ip_impl(command, force_probe, model, time_str).await
}

/// Port of `autoStatus` (`infinite.ts:1443`).
pub fn auto_status(
    text: String,
    done: Option<bool>,
    time_str: Option<String>,
) -> Result<Value, String> {
    if let Ok(mut g) = st().lock() {
        g.auto_note = if done == Some(true) {
            let suffix = time_str
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| "done".into());
            format!("{text} ({suffix})")
        } else {
            text
        };
        if g.notes.back().map(|(_, t)| t) != Some(&g.auto_note) {
            let note = (now_ms(), g.auto_note.clone());
            g.notes.push_back(note);
            if g.notes.len() > 20 {
                g.notes.pop_front();
            }
        }
    }
    Ok(js::undefined())
}

/// Recent status lines plus the tail of the WARP and Tor logs, as plain text for "Copy diagnostics".
pub fn diagnostics_logs() -> Result<Value, String> {
    fn tail(path: PathBuf) -> String {
        let text = std::fs::read_to_string(path).unwrap_or_default();
        let lines: Vec<&str> = text.lines().filter(|l| !l.trim().is_empty()).collect();
        if lines.is_empty() {
            return "  (none)".into();
        }
        lines[lines.len().saturating_sub(20)..]
            .iter()
            .map(|l| format!("  {l}"))
            .collect::<Vec<_>>()
            .join("\n")
    }
    let now = now_ms();
    let notes = st()
        .lock()
        .map(|g| {
            g.notes
                .iter()
                .map(|(t, s)| format!("  {}s ago: {s}", ((now - t) / 1000.0).max(0.0).round()))
                .collect::<Vec<_>>()
                .join("\n")
        })
        .unwrap_or_default();
    let notes = if notes.is_empty() { "  (none)".into() } else { notes };
    Ok(Value::String(format!(
        "recent status:\n{notes}\nWARP log:\n{}\nTor log:\n{}",
        tail(state_dir().join("warp-direct.log")),
        tail(user_data_dir().join("tor").join("tor.log"))
    )))
}

fn sse_event(block: &str) -> Option<Value> {
    let data: String = block
        .split('\n')
        .filter(|l| l.starts_with("data:"))
        .map(|l| l[5..].trim())
        .collect();
    serde_json::from_str(&data).ok()
}

/// Port of `limitRetry` (`infinite.ts:1548`).
pub fn limit_retry(block: String) -> Result<Value, String> {
    let Some(ev) = sse_event(&block) else {
        return Ok(Value::Bool(false));
    };
    if ev["type"].as_str() != Some("session.retry.scheduled")
        || ev["data"]["error"]["type"].as_str() != Some(LIMIT_ERROR)
    {
        return Ok(Value::Bool(false));
    }
    let fresh = match ev["created"].as_f64() {
        Some(c) => now_ms() - c <= LIMIT_FRESH_MS,
        None => true,
    };
    Ok(Value::Bool(fresh))
}

/// Port of `limitSession` (`infinite.ts:1567`).
pub fn limit_session(block: String) -> Result<Value, String> {
    let Some(ev) = sse_event(&block) else {
        return Ok(js::undefined());
    };
    let t = ev["type"].as_str().unwrap_or("");
    // `session.step.failed` is the failure of a step that was already streaming, and
    // `session.execution.failed` is the failure of the whole drain. A failure that happens before any
    // step exists — a compaction that cannot run, the model refused before the first token — only
    // ever produces the second one, and the two carry the same shape (`sessionID` plus `error.type`).
    // Without it, a chat that hit the free limit while compacting looked exactly like a chat with no
    // limit at all: Auto never rotated for it, while a fresh chat (limit inside a step) rotated fine.
    if t != "session.step.failed" && t != "session.execution.failed" && t != "session.error" {
        return Ok(js::undefined());
    }
    let body = if ev.get("data").is_some_and(|v| !v.is_null()) {
        &ev["data"]
    } else {
        &ev["properties"]
    };
    if body["error"]["type"].as_str() != Some(LIMIT_ERROR) {
        return Ok(js::undefined());
    }
    let created = ev["created"].as_f64();
    if created.is_some_and(|c| now_ms() - c > LIMIT_FRESH_MS) {
        return Ok(js::undefined());
    }
    let id = body["sessionID"].as_str().unwrap_or("");
    let last_resumed = st()
        .lock()
        .ok()
        .and_then(|g| g.resumed_at.get(id).copied())
        .unwrap_or(0.0);
    if created.is_some_and(|c| c < last_resumed) {
        return Ok(js::undefined());
    }
    Ok(Value::String(id.to_string()))
}

/// Returns true when a session is currently being probed or inside the post-resume quiet window.
pub fn is_session_blocked(
    session_id: String,
    from_stream: bool,
    now: Option<f64>,
) -> Result<Value, String> {
    if session_id.is_empty() {
        return Ok(Value::Bool(false));
    }
    let g = st().lock().map_err(|e| e.to_string())?;
    if g.probing.contains(&session_id) {
        return Ok(Value::Bool(true));
    }
    let t = now.unwrap_or_else(now_ms);
    if g.probe_done
        .get(&session_id)
        .is_some_and(|&done| t - done < PROBE_DONE_MS)
    {
        return Ok(Value::Bool(true));
    }
    if !from_stream {
        if let Some(&resumed) = g.resumed_at.get(&session_id)
            && t - resumed < RENDERER_QUIET_MS
        {
            return Ok(Value::Bool(true));
        }
    }
    Ok(Value::Bool(false))
}

/// Port of `sessionModel` (`infinite.ts:1593`).
pub async fn session_model(session_id: String) -> Result<Value, String> {
    session_model_impl(session_id).await
}

fn assistant_has_output(raw: &Value, m: &Value) -> bool {
    let parts = m
        .get("content")
        .and_then(|v| v.as_array())
        .or_else(|| raw.get("parts").and_then(|v| v.as_array()));
    let tok_out = m["tokens"]["output"].as_f64().unwrap_or(0.0)
        + m["tokens"]["reasoning"].as_f64().unwrap_or(0.0);
    let has_content = parts.is_some_and(|arr| {
        arr.iter().any(|p| {
            let pt = p["type"].as_str().unwrap_or("");
            pt == "tool"
                || ((pt == "text" || pt == "reasoning")
                    && !p["text"].as_str().unwrap_or("").trim().is_empty())
        })
    });
    let has_text = !m["text"].as_str().unwrap_or("").trim().is_empty();
    tok_out > 0.0 || has_content || has_text
}

/// Port of `findTrailingBarrenResumeId` (`infinite.ts:1627`).
pub fn find_trailing_barren_resume_id(msgs: Vec<Value>) -> Result<Option<String>, String> {
    let mut earliest: Option<String> = None;
    for raw in msgs.iter().rev() {
        let m = raw.get("info").filter(|v| !v.is_null()).unwrap_or(raw);
        let m_type = m["type"]
            .as_str()
            .or_else(|| m["role"].as_str())
            .unwrap_or("");
        let raw_text = m["text"].as_str().unwrap_or("").trim();
        let m_text = raw_text.to_ascii_lowercase();
        match m_type {
            "user" => {
                let has_extras = m["files"].as_array().is_some_and(|a| !a.is_empty())
                    || m["agents"].as_array().is_some_and(|a| !a.is_empty())
                    || m["skills"].as_array().is_some_and(|a| !a.is_empty());
                if m_text == "continue" && !has_extras {
                    continue;
                }
                break;
            }
            "synthetic" => {
                let is_auto = m["metadata"]["autoResume"].as_bool() == Some(true)
                    || raw_text == AUTO_RESUME_TEXT;
                if is_auto && let Some(id) = m["id"].as_str().filter(|s| !s.is_empty()) {
                    earliest = Some(id.to_string());
                    continue;
                }
                break;
            }
            "assistant" => {
                if assistant_has_output(raw, m) {
                    break;
                }
                let failed = !m["error"].is_null() && m["error"].as_bool() != Some(false)
                    || !m["retry"].is_null() && m["retry"].as_bool() != Some(false)
                    || m["finish"].as_str() == Some("error");
                if failed {
                    continue;
                }
                break;
            }
            "idle" => {
                if m["outcome"].as_str() == Some("failed")
                    || (!m["error"].is_null() && m["error"].as_bool() != Some(false))
                {
                    continue;
                }
                break;
            }
            _ => break,
        }
    }
    Ok(earliest)
}

/// Port of `resumeSession` (`infinite.ts:1727`).
pub async fn resume_session(session_id: String) -> Result<Value, String> {
    resume_session_impl(session_id).await
}

/// Port of `decide` (`infinite.ts:1754`).
pub fn decide(state: Value) -> Result<Value, String> {
    let now = state["now"].as_f64().unwrap_or(0.0);
    let last = state["last"].as_f64().unwrap_or(0.0);
    let streak = state["streak"].as_f64().unwrap_or(0.0);
    let locked = state["locked"].as_bool() == Some(true);
    let pending = state["pending"].as_bool() == Some(true);
    if locked {
        return Ok(serde_json::json!({
            "run": false,
            "retryMs": if pending { serde_json::json!(2_000) } else { js::undefined() }
        }));
    }
    if now - last < 3_000.0 {
        return Ok(serde_json::json!({
            "run": false,
            "retryMs": if pending { js::number(3_000.0 - (now - last)) } else { js::undefined() }
        }));
    }
    if streak >= 10.0 {
        return Ok(serde_json::json!({
            "run": false,
            "pause": true,
            "retryMs": if pending { serde_json::json!(180_000) } else { js::undefined() }
        }));
    }
    Ok(serde_json::json!({ "run": true }))
}

/// Releases the lock only if the active lock epoch matches.
pub fn unlock_epoch(epoch: f64) -> Result<Value, String> {
    let mut g = st().lock().map_err(|e| e.to_string())?;
    if g.locked && g.lock_epoch == epoch as u64 {
        g.locked = false;
        g.locked_since = 0.0;
        g.locked_by.clear();
    }
    Ok(js::undefined())
}

/// Updates the sidecar URL and Basic password used by probe/resume HTTP calls.
pub fn set_sidecar(url: Option<String>, password: Option<String>) -> Result<Value, String> {
    let mut g = st().lock().map_err(|e| e.to_string())?;
    g.sidecar_url = url;
    g.sidecar_password = password;
    Ok(js::undefined())
}

/// Returns the last observed IP for the active mode, if any.
pub fn known_ip() -> Result<Value, String> {
    let mode = load_saved().mode;
    let ip = st()
        .lock()
        .ok()
        .and_then(|g| g.known.get(&mode).cloned());
    Ok(ip.map(Value::String).unwrap_or_else(js::undefined))
}

/// Reverts trailing barren resume/"continue" attempts before sending another resume.
pub async fn clean_trailing_retries(session_id: String) -> Result<Value, String> {
    Ok(Value::Bool(clean_trailing_retries_impl(&session_id).await))
}

#[cfg(test)]
mod tests {
    use super::{
        PROBE_DONE_MS, SwitchPlan, burned_expired, cut_after, decide, is_session_blocked, limit_retry,
        limit_session, lock, lock_holder, mode_port, next_switch_ticket, now_ms, parse_socks,
        plan_switch, st, switch_ticket, take_cut_ticket, find_trailing_barren_resume_id, unlock_epoch,
    };

    #[test]
    fn auto_hands_over_a_spent_route_to_the_next_one() {
        assert!(!super::route_is_spent(0, 0, true));
        assert!(!super::route_is_spent(1, 1, true));
        assert!(super::route_is_spent(2, 0, true), "two failed rotations");
        assert!(super::route_is_spent(0, 2, true), "two fresh exits still limited");
        // A route picked by hand has nowhere to move on to: it keeps the attempts it was given.
        assert!(!super::route_is_spent(0, 5, false));
        assert!(!super::route_is_spent(9, 9, false));
    }

    #[test]
    fn only_a_verdict_burns_or_unburns_an_address() {
        use super::{AddressVerdict, address_verdict};
        assert_eq!(address_verdict("ok"), AddressVerdict::Works);
        assert_eq!(address_verdict("limit"), AddressVerdict::Spent);
        // A transport failure says nothing about the address: it must not burn it.
        assert_eq!(address_verdict("failed"), AddressVerdict::Unknown);
        assert_eq!(address_verdict("retry"), AddressVerdict::Unknown);
        assert_eq!(address_verdict("stopped"), AddressVerdict::Unknown);
    }

    #[test]
    fn diagnostics_keep_the_last_twenty_status_lines() {
        for i in 0..25 {
            super::auto_status(format!("diag-note-{i:02}"), None, None).unwrap();
        }
        super::auto_status("diag-note-24".into(), None, None).unwrap();
        let text = super::diagnostics_logs().unwrap();
        let text = text.as_str().unwrap();
        assert_eq!(text.matches("diag-note-24").count(), 1);
        for i in 0..5 {
            assert!(!text.contains(&format!("diag-note-{i:02}")));
        }
        assert!(text.contains("diag-note-05"));
        assert!(text.contains("WARP log:") && text.contains("Tor log:"));
    }

    #[test]
    fn a_pick_by_hand_becomes_a_status_line() {
        use serde_json::json;
        let label = super::probe::mode_label("LANTERN");
        assert_eq!(super::note_text("LANTERN", &json!({ "ok": true, "message": "up" })), format!("{label}: up"));
        let own = format!("{label} connected");
        assert_eq!(super::note_text("LANTERN", &json!({ "ok": true, "message": own })), own);
        assert_eq!(super::note_text("LANTERN", &json!({ "ok": true })), format!("{label} active"));
        assert_eq!(super::note_text("LANTERN", &json!({ "ok": false })), format!("{label} failed"));
    }

    #[test]
    fn a_taken_warp_port_is_recognised() {
        use super::warp::port_taken;
        assert!(port_taken("listen tcp 127.0.0.1:40001: bind: address already in use"));
        assert!(port_taken("bind: Only one usage of each socket address (protocol/network address/port) is normally permitted."));
        assert!(!port_taken("Handshake did not complete after 5 seconds"));
    }

    #[test]
    fn a_click_costs_only_what_it_has_to() {
        // Same mode, tunnel answering: nothing to do.
        assert_eq!(plan_switch("TOR", "TOR", true), SwitchPlan::Noop);
        assert_eq!(plan_switch("WARP", "WARP", true), SwitchPlan::Noop);
        assert_eq!(plan_switch("NONE", "NONE", true), SwitchPlan::Noop);
        // Same mode, nothing listening: the tunnel died, connect again.
        // For NONE the flag is inverted by the caller: false means a tunnel is still up, and that
        // is exactly the leftover a rotate leaves behind without touching the saved mode.
        assert_eq!(plan_switch("NONE", "NONE", false), SwitchPlan::Retry);
        assert_eq!(plan_switch("TOR", "TOR", false), SwitchPlan::Retry);
        assert_eq!(plan_switch("WARP", "WARP", false), SwitchPlan::Retry);
        // A different mode always tears the old one down first.
        assert_eq!(plan_switch("TOR", "WARP", true), SwitchPlan::Move);
        assert_eq!(plan_switch("WARP", "NONE", true), SwitchPlan::Move);
        // Local ports are the ones the engine binds; remote modes have none to probe.
        assert_eq!(mode_port("WARP"), Some(super::WARP_DIRECT_PORT));
        assert_eq!(mode_port("TOR"), Some(super::TOR_SOCKS));
        assert_eq!(mode_port("SOCKS"), None);
        assert_eq!(mode_port("PROXY"), None);
        assert_eq!(mode_port("MULLVAD"), None);
        assert_eq!(mode_port("NONE"), None);
    }

    #[test]
    fn none_cuts_in_on_a_running_switch() {
        // A switch in flight holds its ticket; None takes a newer one without waiting for the lock.
        let running = next_switch_ticket();
        assert!(!cut_after(running));
        let cut = take_cut_ticket();
        // The running switch sees it is superseded and that a None came after it.
        assert_ne!(switch_ticket(), running);
        assert!(cut_after(running));
        assert!(!cut_after(cut));
        // A click after the None is not undone by it.
        assert!(!cut_after(next_switch_ticket()));
    }

    #[test]
    fn a_limit_that_fails_the_drain_is_still_a_limit() {
        // A failure that happens before a step exists (a compaction that cannot run) only produces
        // session.execution.failed. Auto-rotate has to see it too, or that chat never rotates while
        // a fresh one, whose limit lands inside a step, rotates fine.
        let drain = r#"data: {"type":"session.execution.failed","data":{"sessionID":"ses_drain_limit","error":{"type":"provider.free-limit","message":"Free usage limit reached."}}}"#;
        assert_eq!(limit_session(drain.into()).unwrap(), "ses_drain_limit");
        // The same event carrying any other error is not a reason to rotate.
        let other = r#"data: {"type":"session.execution.failed","data":{"sessionID":"ses_drain_limit","error":{"type":"provider.transport","message":"x"}}}"#;
        assert_eq!(
            limit_session(other.into()).unwrap(),
            crate::js_shim::undefined()
        );
    }

    #[test]
    fn core_pure_functions_match_contract() {
        let s = parse_socks("127.0.0.1:1080:u:p".into()).unwrap();
        assert_eq!(s["host"], "127.0.0.1");
        assert_eq!(s["port"], 1080);
        assert_eq!(s["user"], "u");
        assert_eq!(
            burned_expired(1000.0, Some(serde_json::json!(90_000_000.0))).unwrap(),
            true
        );
        let d = decide(
            serde_json::json!({ "now": 100_000, "last": 0, "streak": 0, "locked": false, "pending": false }),
        )
        .unwrap();
        assert_eq!(d["run"], true);
        let block = r#"data: {"type":"session.step.failed","data":{"sessionID":"s1","error":{"type":"provider.free-limit"}}}"#;
        assert_eq!(limit_session(block.into()).unwrap(), "s1");
        assert_eq!(limit_retry(block.into()).unwrap(), false);
        assert_eq!(find_trailing_barren_resume_id(vec![]).unwrap(), None);
        let epoch = lock(Some("test".into()), Some(1000.0))
            .unwrap()
            .as_f64()
            .unwrap();
        assert_eq!(
            lock(Some("test2".into()), Some(100_000.0)).unwrap(),
            crate::js_shim::undefined()
        );
        let taken = lock(Some("test3".into()), Some(400_000.0))
            .unwrap()
            .as_f64()
            .unwrap();
        assert!(
            lock_holder(Some(405_000.0))
                .unwrap()
                .as_str()
                .unwrap()
                .starts_with("test3")
        );
        unlock_epoch(epoch).unwrap();
        assert!(
            !lock_holder(Some(405_000.0))
                .unwrap()
                .as_str()
                .unwrap()
                .is_empty()
        );
        unlock_epoch(taken).unwrap();
    }

    #[test]
    fn a_finished_probe_stays_blocked_for_a_late_limit_event() {
        let fresh = "ses_probe_done_fresh";
        let old = "ses_probe_done_old";
        {
            let mut g = st().lock().unwrap();
            g.probe_done.insert(fresh.into(), now_ms());
            g.probe_done.insert(old.into(), now_ms() - PROBE_DONE_MS - 1.0);
        }
        assert_eq!(is_session_blocked(fresh.into(), true, None).unwrap(), true);
        assert_eq!(is_session_blocked(old.into(), true, None).unwrap(), false);
        if let Ok(mut g) = st().lock() {
            g.probe_done.remove(fresh);
            g.probe_done.remove(old);
        }
    }

    #[test]
    fn cancelling_rotation_invalidates_token() {
        let tok = super::rotate_cancel_token();
        assert!(!super::rotation_cancelled(tok));
        super::cancel_rotation();
        assert!(super::rotation_cancelled(tok));
    }

    #[test]
    fn forever_pause_ends_at_once_on_stop() {
        let tok = super::rotate_cancel_token();
        super::cancel_rotation();
        let rt = tokio::runtime::Builder::new_current_thread().enable_time().build().unwrap();
        let t = std::time::Instant::now();
        rt.block_on(super::forever_pause(tok));
        assert!(t.elapsed() < super::FOREVER_PAUSE);
    }

    #[test]
    fn touch_lock_keeps_active_rotation_locked() {
        let _ = lock(Some("long".into()), Some(1_000.0));
        super::touch_lock();
        let held = st().lock().unwrap().locked_since;
        assert!(held > 1_000.0);
        let epoch = st().lock().unwrap().lock_epoch as f64;
        let _ = unlock_epoch(epoch);
    }

    #[test]
    fn rotation_and_recovery_guards_balance_and_emit_progress() {
        use std::sync::{Arc, Mutex};
        let events = Arc::new(Mutex::new(Vec::new()));
        let sink = Arc::clone(&events);
        super::set_status_hook(Arc::new(move |ev| {
            sink.lock().unwrap().push(ev);
        }));
        {
            let _rot = super::RotationGuard::enter();
            let rec = super::RecoveryGuard::enter();
            assert!(super::is_rotating());
            assert!(super::is_recovering());
            super::emit_rotate_progress(3, 15, false, "Testing — attempt 3/15".into(), None);
            rec.finish();
            assert!(!super::is_recovering());
        }
        assert!(!super::is_rotating());
        let recorded = events.lock().unwrap();
        let last = recorded.last().unwrap();
        assert_eq!(last.attempt, Some(3));
        assert_eq!(last.budget, Some(15));
        assert_eq!(last.recovering, Some(true));
    }
}
