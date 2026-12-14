//! Off-thread async worker bridging `infinite_core` into Rune's UI poll loop.

use serde_json::{Value, json};
use std::sync::Arc;
use std::sync::mpsc;

use rune::Waker;

#[derive(Clone, Debug)]
pub struct RouteDiagnostic {
    pub id: String,
    pub label: String,
    pub detail: String,
    pub ready: bool,
    pub advanced: bool,
}

#[derive(Clone, Debug)]
pub struct HistoryEntry {
    pub time_label: String,
    pub mode: String,
    pub ok: bool,
    pub ip: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct LookSettings {
    pub dialog_opacity: u8,
    pub modal_w: f32,
    pub modal_h: f32,
    pub bg_path: String,
    pub bg_opacity: u8,
    /// Blur of the background picture or video, 0 (sharp) to 100.
    pub bg_blur: u8,
    /// "fill" covers the window (cropping the picture), "fit" shows all of it.
    pub bg_fit: String,
    /// The video background holds still on its current frame.
    pub bg_paused: bool,
    /// Color of links, sliders and highlights ("#rrggbb"), or "" for the theme's.
    pub accent_color: String,
    pub text_color: String,
    pub composer_color: String,
    pub composer_opacity: u8,
    /// Outline drawn around the composer box ("#rrggbb"), or "" for none.
    pub composer_border: String,
    pub recovery_color: String,
    pub recovery_opacity: u8,
    pub rainbow_target: String,
    pub show_all_modes: bool,
    pub verbose_status: bool,
    pub win_dictation: bool,
}

/// The settings window opens this big. Wide enough for every tab at once.
pub const DEFAULT_MODAL_W: f32 = 1120.0;
pub const DEFAULT_MODAL_H: f32 = 840.0;

/// The sizes this window shipped with before it was made bigger. A stored value equal to one is
/// treated as untouched, so the bigger default reaches installs that never resized by hand.
const LEGACY_MODAL_W: [f32; 2] = [720.0, 960.0];
const LEGACY_MODAL_H: [f32; 2] = [640.0, 760.0];

impl Default for LookSettings {
    fn default() -> Self {
        Self {
            dialog_opacity: 95,
            modal_w: DEFAULT_MODAL_W,
            modal_h: DEFAULT_MODAL_H,
            bg_path: String::new(),
            bg_opacity: 78,
            bg_blur: 0,
            bg_fit: "fill".into(),
            bg_paused: false,
            accent_color: String::new(),
            text_color: String::new(),
            composer_color: String::new(),
            composer_opacity: 100,
            composer_border: String::new(),
            recovery_color: String::new(),
            recovery_opacity: 100,
            rainbow_target: "text".into(),
            show_all_modes: false,
            verbose_status: false,
            win_dictation: false,
        }
    }
}

pub(crate) fn look_file() -> std::path::PathBuf {
    infinite_core::host::state_dir().join("infinite-look.json")
}

fn history_file() -> std::path::PathBuf {
    infinite_core::host::state_dir().join("infinite-history.json")
}

pub fn load_look() -> LookSettings {
    let mut s = LookSettings::default();
    let Ok(raw) = std::fs::read_to_string(look_file()) else {
        return s;
    };
    let Ok(v) = serde_json::from_str::<Value>(&raw) else {
        return s;
    };
    if let Some(n) = v["dialogOpacity"].as_u64() {
        s.dialog_opacity = n.min(100) as u8;
    }
    if let Some(w) = v["modalW"].as_f64() {
        let w = (w as f32).clamp(420.0, 1280.0);
        if !LEGACY_MODAL_W.contains(&w) {
            s.modal_w = w;
        }
    }
    if let Some(h) = v["modalH"].as_f64() {
        let h = (h as f32).clamp(320.0, 960.0);
        if !LEGACY_MODAL_H.contains(&h) {
            s.modal_h = h;
        }
    }
    if let Some(p) = v["bgPath"].as_str() {
        s.bg_path = p.to_string();
    }
    if let Some(n) = v["bgOpacity"].as_u64() {
        s.bg_opacity = n.min(100) as u8;
    }
    if let Some(n) = v["bgBlur"].as_u64() {
        s.bg_blur = n.min(100) as u8;
    }
    if let Some(b) = v["bgPaused"].as_bool() {
        s.bg_paused = b;
    }
    if let Some(c) = v["accentColor"].as_str() {
        s.accent_color = c.to_string();
    }
    if let Some(f) = v["bgFit"].as_str() {
        s.bg_fit = if f == "fit" { "fit".into() } else { "fill".into() };
    }
    if let Some(c) = v["textColor"].as_str() {
        s.text_color = c.to_string();
    }
    if let Some(c) = v["composerColor"].as_str() {
        s.composer_color = c.to_string();
    }
    if let Some(n) = v["composerOpacity"].as_u64() {
        s.composer_opacity = n.min(100) as u8;
    }
    if let Some(c) = v["composerBorder"].as_str() {
        s.composer_border = c.to_string();
    }
    if let Some(c) = v["recoveryColor"].as_str() {
        s.recovery_color = c.to_string();
    }
    if let Some(n) = v["recoveryOpacity"].as_u64() {
        s.recovery_opacity = n.min(100) as u8;
    }
    if let Some(r) = v["rainbowTarget"].as_str() {
        s.rainbow_target = if r == "background" { "background".into() } else { "text".into() };
    }
    if let Some(b) = v["showAllModes"].as_bool() {
        s.show_all_modes = b;
    }
    if let Some(b) = v["verboseStatus"].as_bool() {
        s.verbose_status = b;
    }
    if let Some(b) = v["winDictation"].as_bool() {
        s.win_dictation = b;
    }
    s
}

pub fn save_look(s: &LookSettings) {
    let file = look_file();
    if let Some(parent) = file.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let body = json!({
        "dialogOpacity": s.dialog_opacity,
        "modalW": s.modal_w,
        "modalH": s.modal_h,
        "bgPath": s.bg_path,
        "bgOpacity": s.bg_opacity,
        "bgBlur": s.bg_blur,
        "bgFit": s.bg_fit,
        "bgPaused": s.bg_paused,
        "accentColor": s.accent_color,
        "textColor": s.text_color,
        "composerColor": s.composer_color,
        "composerOpacity": s.composer_opacity,
        "composerBorder": s.composer_border,
        "recoveryColor": s.recovery_color,
        "recoveryOpacity": s.recovery_opacity,
        "rainbowTarget": s.rainbow_target,
        "showAllModes": s.show_all_modes,
        "verboseStatus": s.verbose_status,
        "winDictation": s.win_dictation,
    });
    let _ = std::fs::write(file, serde_json::to_string_pretty(&body).unwrap_or_default());
}

pub fn load_history() -> Vec<HistoryEntry> {
    let Ok(raw) = std::fs::read_to_string(history_file()) else {
        return Vec::new();
    };
    let Ok(Value::Array(items)) = serde_json::from_str::<Value>(&raw) else {
        return Vec::new();
    };
    items
        .into_iter()
        .take(10)
        .map(|v| HistoryEntry {
            time_label: v["time"].as_str().unwrap_or("").to_string(),
            mode: v["mode"].as_str().unwrap_or("").to_string(),
            ok: v["ok"].as_bool().unwrap_or(false),
            ip: v["ip"].as_str().unwrap_or("").to_string(),
        })
        .collect()
}

pub fn append_history(mode: &str, ok: bool, ip: &str) -> Vec<HistoryEntry> {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let h = (secs / 3600) % 24;
    let m = (secs / 60) % 60;
    let s = secs % 60;
    let mut entries = load_history();
    entries.insert(
        0,
        HistoryEntry {
            time_label: format!("{h:02}:{m:02}:{s:02} UTC"),
            mode: mode.to_string(),
            ok,
            ip: ip.to_string(),
        },
    );
    entries.truncate(10);
    let file = history_file();
    if let Some(parent) = file.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let arr: Vec<Value> = entries
        .iter()
        .map(|e| json!({ "time": e.time_label, "mode": e.mode, "ok": e.ok, "ip": e.ip }))
        .collect();
    let _ = std::fs::write(file, serde_json::to_string_pretty(&arr).unwrap_or_default());
    entries
}

#[derive(Clone, Debug)]
pub enum WorkerMsg {
    Booted {
        mode: String,
        /// The person picked Auto; the bar highlights Auto instead of the route it found.
        auto_route: bool,
        auto_rotate: bool,
        fast_rotate: bool,
        attempts: i64,
        country: String,
        custom: String,
        rotate_url: String,
        socks: String,
        vpn_locations: String,
        warp_engine: String,
        warp_stable: bool,
        rotate_forever: bool,
        auto_resume_goal: bool,
        burned: usize,
        ok: bool,
        message: String,
        ip: String,
        provider_status: Value,
        routes: Vec<RouteDiagnostic>,
        token_stats: infinite_core::watch::TokenStats,
        look: LookSettings,
        history: Vec<HistoryEntry>,
    },
    ModeResult {
        selected: String,
        mode: String,
        ok: bool,
        locked: bool,
        message: String,
        ip: String,
        needs_restart: bool,
        history: Vec<HistoryEntry>,
        /// `action_gen()` when the action started; Stop makes older results stale.
        generation: u64,
    },
    IpChecked {
        ok: bool,
        message: String,
        ip: String,
        /// The engine's mode now: Auto at startup can pick a route after the view booted.
        mode: String,
        /// True when a person asked for this check. The 20 s poll reports the same way, and it must
        /// not clear `busy` or the status line of an action the person started while it ran.
        manual: bool,
    },
    OptionsSaved {
        auto_rotate: bool,
        fast_rotate: bool,
        attempts: i64,
        country: String,
        custom: String,
        rotate_url: String,
        socks: String,
        vpn_locations: String,
        warp_engine: String,
        warp_stable: bool,
        rotate_forever: bool,
        auto_resume_goal: bool,
        burned: usize,
        message: String,
        ok: bool,
        toggle: bool,
    },
    StatusRefreshed {
        provider_status: Value,
        routes: Vec<RouteDiagnostic>,
        burned: usize,
        message: Option<String>,
        ok: bool,
    },
    ProxyListFetched {
        ok: bool,
        appended: String,
        message: String,
    },
    ProvidersResult {
        ok: bool,
        message: String,
        provider_status: Value,
    },
    DictateResult {
        ok: bool,
        message: String,
    },
    TokensRefreshed(infinite_core::watch::TokenStats),
    WatchStatus {
        rotating: bool,
        recovering: Option<bool>,
        attempt: Option<u64>,
        budget: Option<u64>,
        forever: bool,
        message: String,
        ip: Option<String>,
    },
}

fn wake(waker: &Option<Waker>) {
    if let Some(w) = waker {
        w();
    }
}

fn send_wake(tx: &mpsc::Sender<WorkerMsg>, waker: &Option<Waker>, msg: WorkerMsg) {
    let _ = tx.send(msg);
    wake(waker);
}

// The basic routes are Electron's (`packages/app/src/shell/infinite-doctor.ts`): WARP, Tor, Psiphon,
// Lantern, URnetwork and None; the installed checks decide whether each is ready.
async fn collect_diagnostics(opts: &Value) -> Vec<RouteDiagnostic> {
    let custom = opts["custom"].as_str().unwrap_or("").trim();
    let socks = opts["socks"].as_str().unwrap_or("").trim();
    let mullvad_ok = infinite_core::vpn_clients::installed("MULLVAD".into())
        .await
        .ok()
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let windscribe_ok = infinite_core::vpn_clients::installed("WINDSCRIBE".into())
        .await
        .ok()
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let psiphon_ok = infinite_core::engine::psiphon_installed();
    let lantern_ok = infinite_core::engine::lantern_installed();

    vec![
        RouteDiagnostic {
            id: "WARP".into(),
            label: "WARP".into(),
            detail: "Cloudflare WARP tunnel, built into OpenCode.".into(),
            ready: true,
            advanced: false,
        },
        RouteDiagnostic {
            id: "TOR".into(),
            label: "Tor".into(),
            detail: "Tor network. Changes exit node on rotation.".into(),
            ready: true,
            advanced: false,
        },
        RouteDiagnostic {
            id: "PROXY".into(),
            label: "Proxy".into(),
            detail: if custom.is_empty() {
                "Free proxy list (custom list empty).".into()
            } else {
                "Using your custom HTTP/HTTPS proxy list.".into()
            },
            ready: true,
            advanced: true,
        },
        RouteDiagnostic {
            id: "SOCKS".into(),
            label: "SOCKS5".into(),
            detail: if socks.is_empty() {
                "Needs a SOCKS5 list in Settings -> Advanced.".into()
            } else {
                "SOCKS5 list configured.".into()
            },
            ready: !socks.is_empty(),
            advanced: true,
        },
        RouteDiagnostic {
            id: "MULLVAD".into(),
            label: "Mullvad".into(),
            detail: if mullvad_ok {
                "Mullvad CLI detected.".into()
            } else {
                "Mullvad app not detected.".into()
            },
            ready: mullvad_ok,
            advanced: true,
        },
        RouteDiagnostic {
            id: "WINDSCRIBE".into(),
            label: "Windscribe".into(),
            detail: if windscribe_ok {
                "Windscribe CLI detected.".into()
            } else {
                "Windscribe app not detected.".into()
            },
            ready: windscribe_ok,
            advanced: true,
        },
        RouteDiagnostic {
            id: "PSIPHON".into(),
            label: "Psiphon".into(),
            detail: if psiphon_ok {
                "Psiphon app running, or its core found.".into()
            } else {
                "Start the Psiphon app, or put psiphon-tunnel-core.exe in %LOCALAPPDATA%\\Programs\\Psiphon3.".into()
            },
            ready: psiphon_ok,
            advanced: false,
        },
        RouteDiagnostic {
            id: "LANTERN".into(),
            label: "Lantern".into(),
            detail: if lantern_ok {
                "Lantern app installed, or its engine found.".into()
            } else {
                "Install the Lantern app, or put lantern-radiance.exe in %LOCALAPPDATA%\\Programs\\Lantern.".into()
            },
            ready: lantern_ok,
            advanced: false,
        },
        RouteDiagnostic {
            id: "URNETWORK".into(),
            label: "URnetwork".into(),
            detail: "Residential exits. Account created on first use.".into(),
            ready: true,
            advanced: false,
        },
        RouteDiagnostic {
            id: "NONE".into(),
            label: "None (Direct)".into(),
            detail: "Direct internet connection without proxy.".into(),
            ready: true,
            advanced: false,
        },
    ]
}

pub fn spawn_boot(
    tx: mpsc::Sender<WorkerMsg>,
    waker: Option<Waker>,
    sidecar_fn: Arc<dyn Fn() -> Option<(String, Option<String>)> + Send + Sync>,
    restart_fn: Arc<dyn Fn() + Send + Sync>,
) {
    let tx_watch = tx.clone();
    let waker_watch = waker.clone();
    infinite_core::watch::start_background_watch(
        sidecar_fn,
        restart_fn,
        Arc::new(move |ev| {
            send_wake(
                &tx_watch,
                &waker_watch,
                WorkerMsg::WatchStatus {
                    rotating: ev.rotating,
                    recovering: ev.recovering,
                    attempt: ev.attempt,
                    budget: ev.budget,
                    forever: ev.forever,
                    message: ev.message,
                    ip: ev.ip,
                },
            );
        }),
    );

    infinite_core::watch::runtime().spawn(async move {
        let _ = infinite_core::providers::ensure_providers().await;
        let prep = infinite_core::engine::prepare_mode().await.unwrap_or(Value::Null);
        let mode = infinite_core::engine::get_mode()
            .ok()
            .and_then(|v| v.as_str().map(ToOwned::to_owned))
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "NONE".into());
        let opts = infinite_core::engine::get_options().unwrap_or(Value::Null);
        let auto_rotate = opts["auto"].as_bool().unwrap_or(true);
        let auto_route = opts["autoRoute"].as_bool().unwrap_or(false);
        let fast_rotate = opts["fast"].as_bool().unwrap_or(false);
        let attempts = opts["attempts"].as_i64().unwrap_or(20);
        let country = opts["country"].as_str().unwrap_or("").to_string();
        let custom = opts["custom"].as_str().unwrap_or("").to_string();
        let rotate_url = opts["rotateUrl"].as_str().unwrap_or("").to_string();
        let socks = opts["socks"].as_str().unwrap_or("").to_string();
        let vpn_locations = opts["vpnLocations"].as_str().unwrap_or("").to_string();
        let warp_engine = opts["warpEngine"].as_str().unwrap_or("auto").to_string();
        let warp_stable = opts["warpStable"].as_bool().unwrap_or(false);
        let rotate_forever = opts["rotateForever"].as_bool().unwrap_or(false);
        let auto_resume_goal = opts["autoResumeGoal"].as_bool().unwrap_or(false);
        let burned = opts["burned"].as_u64().unwrap_or(0) as usize;

        let checked = if prep.is_object() {
            prep
        } else {
            infinite_core::engine::check_ip().await.unwrap_or(Value::Null)
        };
        let ok = checked["ok"].as_bool().unwrap_or(true);
        let ip = checked["ip"]
            .as_str()
            .map(ToOwned::to_owned)
            .filter(|s| !s.is_empty())
            .or_else(|| infinite_core::engine::known_ip().ok().and_then(|v| v.as_str().map(ToOwned::to_owned)))
            .unwrap_or_default();
        let message = checked["message"]
            .as_str()
            .map(ToOwned::to_owned)
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| if ok { "Ready".into() } else { "Not connected".into() });

        let provider_status = infinite_core::providers::provider_status().await.unwrap_or(Value::Null);
        let routes = collect_diagnostics(&opts).await;
        let token_stats = infinite_core::watch::get_token_stats();
        let look = load_look();
        let history = load_history();

        send_wake(
            &tx,
            &waker,
            WorkerMsg::Booted {
                mode,
                auto_route,
                auto_rotate,
                fast_rotate,
                attempts,
                country,
                custom,
                rotate_url,
                socks,
                vpn_locations,
                warp_engine,
                warp_stable,
                rotate_forever,
                auto_resume_goal,
                burned,
                ok,
                message,
                ip,
                provider_status,
                routes,
                token_stats,
                look,
                history,
            },
        );
    });
}

/// Bumped by Stop: a connection action started before it reports nothing, so its late result
/// cannot overwrite what the view shows after the stop.
static ACTION_GEN: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

pub fn action_gen() -> u64 {
    ACTION_GEN.load(std::sync::atomic::Ordering::SeqCst)
}

/// The generation a None cut in at: a result from an action started before it must not put that
/// action's route back on screen.
static CUT_GEN: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

pub fn cut_since(generation: u64) -> bool {
    CUT_GEN.load(std::sync::atomic::Ordering::SeqCst) > generation
}

/// The engine lock the Electron app and the auto-rotate watch take too: while a button's action
/// holds it, a background rotation skips instead of switching under it. Released on drop.
struct EngineLock(f64);

/// Button actions of this app holding the engine lock right now; Stop leaves their lock alone.
static HELD: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

impl Drop for EngineLock {
    fn drop(&mut self) {
        let _ = infinite_core::engine::unlock_epoch(self.0);
        HELD.fetch_sub(1, std::sync::atomic::Ordering::SeqCst);
    }
}

fn engine_lock(by: &str) -> Option<EngineLock> {
    let epoch = infinite_core::engine::lock(Some(by.into()), None).ok()?.as_f64()?;
    HELD.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    Some(EngineLock(epoch))
}

fn current_mode() -> String {
    infinite_core::engine::get_mode()
        .ok()
        .and_then(|v| v.as_str().map(ToOwned::to_owned))
        .unwrap_or_else(|| "NONE".into())
}

/// Another action holds the lock: nothing changed, so the view keeps the route it shows.
fn send_locked(tx: &mpsc::Sender<WorkerMsg>, waker: &Option<Waker>, generation: u64) {
    let holder = infinite_core::engine::lock_holder(None)
        .ok()
        .and_then(|v| v.as_str().map(ToOwned::to_owned))
        .unwrap_or_default();
    let mode = current_mode();
    send_wake(
        tx,
        waker,
        WorkerMsg::ModeResult {
            selected: if auto_route() { "AUTO".into() } else { mode.clone() },
            mode,
            ok: false,
            locked: true,
            message: format!("Another action is still running: {holder}."),
            ip: String::new(),
            needs_restart: false,
            history: Vec::new(),
            generation,
        },
    );
}

/// Auto lives in the engine, shared with the Electron app: WARP, Psiphon, Lantern, in that order,
/// and Direct when none connects. `prefix` (a failed pick's message) goes before Auto's answer.
async fn send_auto(tx: &mpsc::Sender<WorkerMsg>, waker: &Option<Waker>, generation: u64, prefix: String) {
    let v = infinite_core::engine::auto_connect().await.unwrap_or(Value::Null);
    let mode = v["mode"].as_str().unwrap_or("NONE").to_string();
    let ok = v["ok"].as_bool().unwrap_or(false);
    let ip = v["ip"].as_str().unwrap_or("").to_string();
    let history = append_history(&mode, ok, &ip);
    let message = v["message"].as_str().unwrap_or("Auto");
    send_wake(
        tx,
        waker,
        WorkerMsg::ModeResult {
            selected: "AUTO".into(),
            mode,
            ok,
            locked: false,
            message: if prefix.is_empty() { message.to_string() } else { format!("{prefix} {message}") },
            ip,
            needs_restart: true,
            history,
            generation,
        },
    );
}

pub fn spawn_set_mode(tx: mpsc::Sender<WorkerMsg>, waker: Option<Waker>, choice: String) {
    if choice == "NONE" {
        return spawn_cut_to_none(tx, waker);
    }
    let generation = action_gen();
    infinite_core::watch::runtime().spawn(async move {
        let Some(_lock) = engine_lock("switching connection") else {
            return send_locked(&tx, &waker, generation);
        };
        if choice == "AUTO" {
            return send_auto(&tx, &waker, generation, String::new()).await;
        }

        // Every button goes through the same switch: leave the old mode, connect, answer. A plain
        // `set_mode` only saved the name and never started a tunnel, so the mode changed on screen
        // and nothing was connected.
        let res = infinite_core::engine::switch_mode(choice.clone()).await;
        // A mode picked by name stays that mode: no Auto fallback behind it. A failed pick keeps Auto.
        if res.as_ref().is_ok_and(|v| v["ok"].as_bool() == Some(true)) {
            let _ = infinite_core::engine::set_auto_route(false);
        } else if auto_route() {
            // The switch already left Auto's route and saved the failed mode, so Auto connects again.
            let failed = match &res {
                Ok(v) => v["message"].as_str().unwrap_or("").to_string(),
                Err(e) => e.clone(),
            };
            append_history(&choice, false, "");
            return send_auto(&tx, &waker, generation, failed).await;
        }
        let current = current_mode();
        let fallback = if auto_route() { "AUTO".to_string() } else { current.clone() };
        match res {
            Ok(v) => {
                let ok = v["ok"].as_bool().unwrap_or(false);
                let ip = v["ip"].as_str().unwrap_or("").to_string();
                let selected = if ok { choice.clone() } else { fallback };
                let history = append_history(&choice, ok, &ip);
                send_wake(
                    &tx,
                    &waker,
                    WorkerMsg::ModeResult {
                        selected,
                        mode: current,
                        ok,
                        locked: false,
                        message: v["message"].as_str().unwrap_or("").to_string(),
                        ip,
                        needs_restart: ok,
                        history,
                        generation,
                    },
                );
            }
            Err(e) => {
                let history = append_history(&choice, false, "");
                send_wake(
                    &tx,
                    &waker,
                    WorkerMsg::ModeResult {
                        selected: fallback,
                        mode: current,
                        ok: false,
                        locked: false,
                        message: e,
                        ip: String::new(),
                        needs_restart: false,
                        history,
                        generation,
                    },
                );
            }
        }
    });
}

/// None always works, even while another action runs: no engine lock, and the action in flight is
/// superseded in the engine and made stale here, like Stop does.
fn spawn_cut_to_none(tx: mpsc::Sender<WorkerMsg>, waker: Option<Waker>) {
    let generation = ACTION_GEN.fetch_add(1, std::sync::atomic::Ordering::SeqCst) + 1;
    CUT_GEN.store(generation, std::sync::atomic::Ordering::SeqCst);
    infinite_core::watch::runtime().spawn(async move {
        let (ok, message) = match infinite_core::engine::cut_to_none().await {
            Ok(v) => (v["ok"].as_bool().unwrap_or(true), v["message"].as_str().unwrap_or("").to_string()),
            Err(e) => (false, e),
        };
        let history = append_history("NONE", ok, "");
        send_wake(
            &tx,
            &waker,
            WorkerMsg::ModeResult {
                selected: "NONE".into(),
                mode: current_mode(),
                ok,
                locked: false,
                message,
                ip: String::new(),
                needs_restart: ok,
                history,
                generation,
            },
        );
    });
}

/// "New IP": rotates the route in use and reports the address it got. Nothing about the session
/// changes, so the chat, the settings and the sign-in stay where they are; a route that had to be
/// connected first needs the service restarted with its new proxy.
fn auto_route() -> bool {
    infinite_core::engine::get_options().is_ok_and(|o| o["autoRoute"].as_bool() == Some(true))
}

pub fn spawn_new_ip(tx: mpsc::Sender<WorkerMsg>, waker: Option<Waker>) {
    let generation = action_gen();
    infinite_core::watch::runtime().spawn(async move {
        let Some(_lock) = engine_lock("getting a new IP") else {
            return send_locked(&tx, &waker, generation);
        };
        let before = infinite_core::engine::get_mode()
            .ok()
            .and_then(|v| v.as_str().map(ToOwned::to_owned))
            .unwrap_or_default();
        let res = infinite_core::engine::new_ip().await;
        let after = infinite_core::engine::get_mode()
            .ok()
            .and_then(|v| v.as_str().map(ToOwned::to_owned))
            .unwrap_or(before.clone());
        match res {
            Ok(v) => {
                let ok = v["ok"].as_bool().unwrap_or(false);
                let ip = v["ip"].as_str().unwrap_or("").to_string();
                let used = v["mode"].as_str().unwrap_or(&after).to_string();
                let history = append_history(&used, ok, &ip);
                send_wake(
                    &tx,
                    &waker,
                    WorkerMsg::ModeResult {
                        selected: if auto_route() { "AUTO".into() } else { used.clone() },
                        mode: after.clone(),
                        ok,
                        locked: false,
                        message: v["message"].as_str().unwrap_or("New IP").to_string(),
                        ip,
                        needs_restart: ok && before != after,
                        history,
                        generation,
                    },
                );
            }
            Err(e) => {
                let history = append_history(&after, false, "");
                send_wake(
                    &tx,
                    &waker,
                    WorkerMsg::ModeResult {
                        selected: if auto_route() { "AUTO".into() } else { after.clone() },
                        mode: after,
                        ok: false,
                        locked: false,
                        message: e,
                        ip: String::new(),
                        needs_restart: false,
                        history,
                        generation,
                    },
                );
            }
        }
    });
}

pub fn spawn_fix_connection(tx: mpsc::Sender<WorkerMsg>, waker: Option<Waker>) {
    let generation = action_gen();
    infinite_core::watch::runtime().spawn(async move {
        let Some(_lock) = engine_lock("fixing the connection") else {
            return send_locked(&tx, &waker, generation);
        };
        // "Fix connection" is Auto: the same order, and the bar then shows Auto.
        let v = infinite_core::engine::auto_connect().await.unwrap_or(Value::Null);
        let mode = v["mode"].as_str().unwrap_or("NONE").to_string();
        let ok = v["ok"].as_bool().unwrap_or(false);
        let ip = v["ip"].as_str().unwrap_or("").to_string();
        let history = append_history(&mode, ok, &ip);
        send_wake(
            &tx,
            &waker,
            WorkerMsg::ModeResult {
                selected: "AUTO".into(),
                mode,
                ok,
                locked: false,
                message: v["message"].as_str().unwrap_or("No working route found").to_string(),
                ip,
                needs_restart: true,
                history,
                generation,
            },
        );
    });
}

pub fn spawn_stop_lock(tx: mpsc::Sender<WorkerMsg>, waker: Option<Waker>) {
    ACTION_GEN.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    infinite_core::engine::cancel_rotation();
    // A running action keeps the lock until it ends (its guard frees it), as in the Electron app;
    // a new action meanwhile answers "Another action is still running". Only a stale lock is freed.
    if HELD.load(std::sync::atomic::Ordering::SeqCst) == 0 {
        let _ = infinite_core::engine::force_unlock(None);
    }
    infinite_core::watch::runtime().spawn(async move {
        let checked = infinite_core::engine::check_ip().await.unwrap_or(Value::Null);
        send_wake(
            &tx,
            &waker,
            WorkerMsg::IpChecked {
                ok: checked["ok"].as_bool().unwrap_or(false),
                message: match checked["message"].as_str().filter(|s| !s.is_empty()) {
                    Some(reason) => format!("Stopped pending connection change ({reason})"),
                    None => "Stopped pending connection change".into(),
                },
                ip: checked["ip"].as_str().unwrap_or("").to_string(),
                mode: current_mode(),
                manual: true,
            },
        );
    });
}

pub fn spawn_stop_rotate_forever(tx: mpsc::Sender<WorkerMsg>, waker: Option<Waker>) {
    ACTION_GEN.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    let stopped = infinite_core::engine::stop_rotate_forever().unwrap_or(Value::Null);
    let msg = stopped["message"]
        .as_str()
        .unwrap_or("Stopped continuous rotation and turned the option off.")
        .to_string();
    infinite_core::watch::runtime().spawn(async move {
        let saved = infinite_core::engine::get_options().unwrap_or_else(|_| json!({}));
        send_wake(
            &tx,
            &waker,
            WorkerMsg::OptionsSaved {
                auto_rotate: saved["auto"].as_bool().unwrap_or(true),
                fast_rotate: saved["fast"].as_bool().unwrap_or(false),
                attempts: saved["attempts"].as_i64().unwrap_or(20),
                country: saved["country"].as_str().unwrap_or("").to_string(),
                custom: saved["custom"].as_str().unwrap_or("").to_string(),
                rotate_url: saved["rotateUrl"].as_str().unwrap_or("").to_string(),
                socks: saved["socks"].as_str().unwrap_or("").to_string(),
                vpn_locations: saved["vpnLocations"].as_str().unwrap_or("").to_string(),
                warp_engine: saved["warpEngine"].as_str().unwrap_or("auto").to_string(),
                warp_stable: saved["warpStable"].as_bool().unwrap_or(false),
                rotate_forever: false,
                auto_resume_goal: saved["autoResumeGoal"].as_bool().unwrap_or(false),
                burned: saved["burned"].as_u64().unwrap_or(0) as usize,
                message: msg,
                ok: true,
                toggle: true,
            },
        );
    });
}

pub fn spawn_check_ip(tx: mpsc::Sender<WorkerMsg>, waker: Option<Waker>, manual: bool) {
    infinite_core::watch::runtime().spawn(async move {
        match infinite_core::engine::check_ip().await {
            Ok(v) => send_wake(
                &tx,
                &waker,
                WorkerMsg::IpChecked {
                    ok: v["ok"].as_bool().unwrap_or(false),
                    message: v["message"].as_str().unwrap_or("").to_string(),
                    ip: v["ip"].as_str().unwrap_or("").to_string(),
                    mode: current_mode(),
                    manual,
                },
            ),
            Err(e) => send_wake(
                &tx,
                &waker,
                WorkerMsg::IpChecked {
                    ok: false,
                    message: e,
                    ip: String::new(),
                    mode: current_mode(),
                    manual,
                },
            ),
        }
    });
}

#[derive(Clone, Debug)]
pub struct SaveOptionsInput {
    pub auto: bool,
    pub fast: bool,
    pub attempts: i64,
    pub country: String,
    pub custom: String,
    pub rotate_url: String,
    pub socks: String,
    pub vpn_locations: String,
    pub warp_engine: String,
    pub warp_stable: bool,
    pub rotate_forever: bool,
    pub auto_resume_goal: bool,
    /// Saved by a toggle: the answer leaves the text boxes alone.
    pub toggle: bool,
}

pub fn spawn_save_options(tx: mpsc::Sender<WorkerMsg>, waker: Option<Waker>, input: SaveOptionsInput) {
    spawn_save_and_reapply(tx, waker, input, None);
}

/// Saves, then picks `reapply` again when it is the mode in use, so a saved Proxy or SOCKS5 list
/// takes effect at once, as Electron's Settings does (`packages/app/src/shell/settings-dialog.tsx`).
pub fn spawn_save_and_reapply(
    tx: mpsc::Sender<WorkerMsg>,
    waker: Option<Waker>,
    input: SaveOptionsInput,
    reapply: Option<&'static str>,
) {
    infinite_core::watch::runtime().spawn(async move {
        let mut opts = infinite_core::engine::get_options().unwrap_or_else(|_| json!({}));
        if let Some(obj) = opts.as_object_mut() {
            obj.insert("auto".into(), Value::Bool(input.auto));
            obj.insert("fast".into(), Value::Bool(input.fast));
            obj.insert("attempts".into(), serde_json::json!(input.attempts.clamp(15, 50)));
            obj.insert("country".into(), Value::String(input.country));
            obj.insert("custom".into(), Value::String(input.custom));
            obj.insert("rotateUrl".into(), Value::String(input.rotate_url));
            obj.insert("socks".into(), Value::String(input.socks));
            obj.insert("vpnLocations".into(), Value::String(input.vpn_locations));
            obj.insert("warpEngine".into(), Value::String(input.warp_engine));
            obj.insert("warpStable".into(), Value::Bool(input.warp_stable));
            obj.insert("rotateForever".into(), Value::Bool(input.rotate_forever));
            obj.insert("autoResumeGoal".into(), Value::Bool(input.auto_resume_goal));
        }
        let ok = infinite_core::engine::set_options(opts).await.is_ok();
        let saved = infinite_core::engine::get_options().unwrap_or_else(|_| json!({}));
        send_wake(
            &tx,
            &waker,
            WorkerMsg::OptionsSaved {
                auto_rotate: saved["auto"].as_bool().unwrap_or(input.auto),
                fast_rotate: saved["fast"].as_bool().unwrap_or(input.fast),
                attempts: saved["attempts"].as_i64().unwrap_or(20),
                country: saved["country"].as_str().unwrap_or("").to_string(),
                custom: saved["custom"].as_str().unwrap_or("").to_string(),
                rotate_url: saved["rotateUrl"].as_str().unwrap_or("").to_string(),
                socks: saved["socks"].as_str().unwrap_or("").to_string(),
                vpn_locations: saved["vpnLocations"].as_str().unwrap_or("").to_string(),
                warp_engine: saved["warpEngine"].as_str().unwrap_or("auto").to_string(),
                warp_stable: saved["warpStable"].as_bool().unwrap_or(input.warp_stable),
                rotate_forever: saved["rotateForever"].as_bool().unwrap_or(input.rotate_forever),
                auto_resume_goal: saved["autoResumeGoal"].as_bool().unwrap_or(input.auto_resume_goal),
                burned: saved["burned"].as_u64().unwrap_or(0) as usize,
                message: if ok { "Infinite settings saved".into() } else { "Failed saving settings".into() },
                ok,
                toggle: input.toggle,
            },
        );
        if let Some(mode) = reapply.filter(|m| ok && current_mode() == *m) {
            spawn_set_mode(tx, waker, mode.into());
        }
    });
}

pub fn spawn_clear_burned(tx: mpsc::Sender<WorkerMsg>, waker: Option<Waker>) {
    infinite_core::watch::runtime().spawn(async move {
        let res = infinite_core::engine::clear_burned().await;
        let opts = infinite_core::engine::get_options().unwrap_or(Value::Null);
        let provider_status = infinite_core::providers::provider_status().await.unwrap_or(Value::Null);
        let routes = collect_diagnostics(&opts).await;
        let burned = opts["burned"].as_u64().unwrap_or(0) as usize;
        let (ok, message) = match res {
            Ok(v) => (true, v["message"].as_str().map(ToOwned::to_owned)),
            Err(e) => (false, Some(e)),
        };
        send_wake(
            &tx,
            &waker,
            WorkerMsg::StatusRefreshed {
                provider_status,
                routes,
                burned,
                message,
                ok,
            },
        );
    });
}

pub fn spawn_ensure_providers(tx: mpsc::Sender<WorkerMsg>, waker: Option<Waker>) {
    infinite_core::watch::runtime().spawn(async move {
        let res = infinite_core::providers::ensure_providers().await;
        let opts = infinite_core::engine::get_options().unwrap_or(Value::Null);
        let provider_status = infinite_core::providers::provider_status().await.unwrap_or(Value::Null);
        let routes = collect_diagnostics(&opts).await;
        let burned = opts["burned"].as_u64().unwrap_or(0) as usize;
        let (ok, msg) = match res {
            Ok(v) => (
                true,
                Some(format!(
                    "Providers synced ({})",
                    v["added"]
                        .as_array()
                        .map(|a| if a.is_empty() { "up to date".into() } else { format!("+{}", a.len()) })
                        .unwrap_or_else(|| "ok".into())
                )),
            ),
            Err(e) => (false, Some(e)),
        };
        send_wake(
            &tx,
            &waker,
            WorkerMsg::StatusRefreshed {
                provider_status,
                routes,
                burned,
                message: msg,
                ok,
            },
        );
    });
}

pub fn spawn_refresh_status(tx: mpsc::Sender<WorkerMsg>, waker: Option<Waker>) {
    infinite_core::watch::runtime().spawn(async move {
        let opts = infinite_core::engine::get_options().unwrap_or(Value::Null);
        let provider_status = infinite_core::providers::provider_status().await.unwrap_or(Value::Null);
        let routes = collect_diagnostics(&opts).await;
        let burned = opts["burned"].as_u64().unwrap_or(0) as usize;
        send_wake(
            &tx,
            &waker,
            WorkerMsg::StatusRefreshed {
                provider_status,
                routes,
                burned,
                message: None,
                ok: true,
            },
        );
    });
}

pub fn spawn_refresh_tokens(tx: mpsc::Sender<WorkerMsg>, waker: Option<Waker>) {
    infinite_core::watch::runtime().spawn(async move {
        let stats = infinite_core::watch::get_token_stats();
        send_wake(&tx, &waker, WorkerMsg::TokensRefreshed(stats));
    });
}

pub fn spawn_fetch_proxy_list(tx: mpsc::Sender<WorkerMsg>, waker: Option<Waker>, url: String) {
    infinite_core::watch::runtime().spawn(async move {
        let trimmed = url.trim().to_string();
        if trimmed.is_empty() {
            return;
        }
        match infinite_core::engine::fetch_list(trimmed).await {
            Ok(v) if v["ok"].as_bool() == Some(true) => {
                let text = v["text"].as_str().unwrap_or("").trim().to_string();
                let count = text.lines().filter(|l| !l.trim().is_empty()).count();
                send_wake(
                    &tx,
                    &waker,
                    WorkerMsg::ProxyListFetched {
                        ok: true,
                        appended: text,
                        message: format!("List downloaded (+{count} entries). Press Save to use it."),
                    },
                );
            }
            Ok(v) => {
                send_wake(
                    &tx,
                    &waker,
                    WorkerMsg::ProxyListFetched {
                        ok: false,
                        appended: String::new(),
                        message: v["message"]
                            .as_str()
                            .unwrap_or("Could not download proxy list URL.")
                            .to_string(),
                    },
                );
            }
            Err(e) => {
                send_wake(
                    &tx,
                    &waker,
                    WorkerMsg::ProxyListFetched {
                        ok: false,
                        appended: String::new(),
                        message: e,
                    },
                );
            }
        }
    });
}

pub fn spawn_use_free_list(tx: mpsc::Sender<WorkerMsg>, waker: Option<Waker>) {
    infinite_core::watch::runtime().spawn(async move {
        let mut opts = infinite_core::engine::get_options().unwrap_or_else(|_| json!({}));
        if let Some(obj) = opts.as_object_mut() {
            obj.insert("custom".into(), Value::String(String::new()));
        }
        let ok = infinite_core::engine::set_options(opts).await.is_ok();
        let saved = infinite_core::engine::get_options().unwrap_or_else(|_| json!({}));
        let active_proxy = infinite_core::engine::get_mode()
            .ok()
            .and_then(|v| v.as_str().map(|s| s == "PROXY"))
            .unwrap_or(false);
        if ok && active_proxy {
            let _ = infinite_core::engine::switch_mode("PROXY".into()).await;
        }
        send_wake(
            &tx,
            &waker,
            WorkerMsg::OptionsSaved {
                auto_rotate: saved["auto"].as_bool().unwrap_or(true),
                fast_rotate: saved["fast"].as_bool().unwrap_or(false),
                attempts: saved["attempts"].as_i64().unwrap_or(20),
                country: saved["country"].as_str().unwrap_or("").to_string(),
                custom: String::new(),
                rotate_url: saved["rotateUrl"].as_str().unwrap_or("").to_string(),
                socks: saved["socks"].as_str().unwrap_or("").to_string(),
                vpn_locations: saved["vpnLocations"].as_str().unwrap_or("").to_string(),
                warp_engine: saved["warpEngine"].as_str().unwrap_or("auto").to_string(),
                warp_stable: saved["warpStable"].as_bool().unwrap_or(false),
                rotate_forever: saved["rotateForever"].as_bool().unwrap_or(false),
                auto_resume_goal: saved["autoResumeGoal"].as_bool().unwrap_or(false),
                burned: saved["burned"].as_u64().unwrap_or(0) as usize,
                message: "Cleared custom list. Proxy uses the free list.".into(),
                ok,
                toggle: false,
            },
        );
    });
}

pub fn spawn_providers_login(tx: mpsc::Sender<WorkerMsg>, waker: Option<Waker>) {
    infinite_core::watch::runtime().spawn(async move {
        let res = infinite_core::providers::deepai_login().await;
        let status = infinite_core::providers::provider_status().await.unwrap_or(Value::Null);
        let (ok, message) = match res {
            Ok(v) => (
                v["ok"].as_bool().unwrap_or(false),
                v["message"].as_str().unwrap_or("DeepAI sign-in finished.").to_string(),
            ),
            Err(e) => (false, e),
        };
        send_wake(
            &tx,
            &waker,
            WorkerMsg::ProvidersResult {
                ok,
                message,
                provider_status: status,
            },
        );
    });
}

pub fn spawn_providers_save(
    tx: mpsc::Sender<WorkerMsg>,
    waker: Option<Waker>,
    deepai_key: String,
    omniroute_url: String,
    omniroute_key: String,
) {
    infinite_core::watch::runtime().spawn(async move {
        let res = infinite_core::providers::save_providers(deepai_key, omniroute_url, omniroute_key, true).await;
        let status = infinite_core::providers::provider_status().await.unwrap_or(Value::Null);
        let (ok, message) = match res {
            Ok(v) => (
                v["ok"].as_bool().unwrap_or(true),
                v["message"].as_str().unwrap_or("Providers saved.").to_string(),
            ),
            Err(e) => (false, e),
        };
        send_wake(
            &tx,
            &waker,
            WorkerMsg::ProvidersResult {
                ok,
                message,
                provider_status: status,
            },
        );
    });
}

pub fn spawn_restore_defaults(tx: mpsc::Sender<WorkerMsg>, waker: Option<Waker>) {
    infinite_core::watch::runtime().spawn(async move {
        let mut opts = infinite_core::engine::get_options().unwrap_or_else(|_| json!({}));
        if let Some(obj) = opts.as_object_mut() {
            obj.insert("auto".into(), Value::Bool(true));
            obj.insert("fast".into(), Value::Bool(false));
            obj.insert("rotateForever".into(), Value::Bool(false));
            obj.insert("autoResumeGoal".into(), Value::Bool(false));
            obj.insert("country".into(), Value::String(String::new()));
            obj.insert("custom".into(), Value::String(String::new()));
        }
        let ok = infinite_core::engine::set_options(opts).await.is_ok();
        let saved = infinite_core::engine::get_options().unwrap_or_else(|_| json!({}));
        send_wake(
            &tx,
            &waker,
            WorkerMsg::OptionsSaved {
                auto_rotate: saved["auto"].as_bool().unwrap_or(true),
                fast_rotate: saved["fast"].as_bool().unwrap_or(false),
                attempts: saved["attempts"].as_i64().unwrap_or(20),
                country: saved["country"].as_str().unwrap_or("").to_string(),
                custom: saved["custom"].as_str().unwrap_or("").to_string(),
                rotate_url: saved["rotateUrl"].as_str().unwrap_or("").to_string(),
                socks: saved["socks"].as_str().unwrap_or("").to_string(),
                vpn_locations: saved["vpnLocations"].as_str().unwrap_or("").to_string(),
                warp_engine: saved["warpEngine"].as_str().unwrap_or("auto").to_string(),
                warp_stable: saved["warpStable"].as_bool().unwrap_or(false),
                rotate_forever: saved["rotateForever"].as_bool().unwrap_or(false),
                auto_resume_goal: saved["autoResumeGoal"].as_bool().unwrap_or(false),
                burned: saved["burned"].as_u64().unwrap_or(0) as usize,
                message: "Defaults restored: free proxy list, Auto-rotate on, theme colors.".into(),
                ok,
                toggle: false,
            },
        );
    });
}

pub fn spawn_dictate(tx: mpsc::Sender<WorkerMsg>, waker: Option<Waker>) {
    std::thread::Builder::new()
        .name("infinite-dictate".into())
        .spawn(move || {
            let (ok, message) = match infinite_core::dictate::voice_typing() {
                Ok(v) => (
                    v["ok"].as_bool().unwrap_or(false),
                    v["message"].as_str().unwrap_or("").to_string(),
                ),
                Err(e) => (false, e),
            };
            send_wake(&tx, &waker, WorkerMsg::DictateResult { ok, message });
        })
        .ok();
}

#[cfg(test)]
mod look_tests {
    use super::*;

    fn with_state(contents: Option<&str>) -> std::path::PathBuf {
        let root = std::env::temp_dir().join(format!("oc-look-{}-{}", std::process::id(), contents.map(str::len).unwrap_or(0)));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).expect("temp state dir");
        if let Some(text) = contents {
            std::fs::write(root.join("infinite-look.json"), text).expect("write look file");
        }
        infinite_core::host::set_host_paths(infinite_core::host::HostPaths {
            state_dir: Some(root.clone()),
            ..Default::default()
        });
        root
    }

    #[test]
    fn settings_window_defaults_bigger_and_keeps_a_chosen_size() {
        // No file at all: the bigger default.
        let root = with_state(None);
        let fresh = load_look();
        assert_eq!(fresh.modal_w, DEFAULT_MODAL_W);
        assert_eq!(fresh.modal_h, DEFAULT_MODAL_H);
        assert!(DEFAULT_MODAL_W > LEGACY_MODAL_W[1] && DEFAULT_MODAL_H > LEGACY_MODAL_H[1]);

        // The size this window shipped with before counts as untouched, so the bigger default wins.
        std::fs::write(root.join("infinite-look.json"), r#"{"modalW":720,"modalH":640}"#).expect("legacy file");
        let legacy = load_look();
        assert_eq!(legacy.modal_w, DEFAULT_MODAL_W);
        assert_eq!(legacy.modal_h, DEFAULT_MODAL_H);

        // A size the person actually chose is kept.
        std::fs::write(root.join("infinite-look.json"), r#"{"modalW":880,"modalH":700}"#).expect("chosen file");
        let chosen = load_look();
        assert_eq!(chosen.modal_w, 880.0);
        assert_eq!(chosen.modal_h, 700.0);

        let _ = std::fs::remove_dir_all(&root);
    }
}
