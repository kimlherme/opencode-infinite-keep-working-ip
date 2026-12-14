//! OpenCode Infinite feature crate for Rune.
//!
//! Wraps `infinite-core` and `infinite-tokens` so Rune desktop shares the exact same core proxy,
//! IP rotation, provider setup, and persistent token counter logic as Electron.

#[cfg(not(target_arch = "wasm32"))]
pub mod view;
#[cfg(not(target_arch = "wasm32"))]
mod worker;

#[cfg(not(target_arch = "wasm32"))]
pub use infinite_core::host::{HostPaths, set_host_paths};
#[cfg(not(target_arch = "wasm32"))]
pub use worker::{HistoryEntry, LookSettings};
#[cfg(not(target_arch = "wasm32"))]
use serde_json::Value;
#[cfg(not(target_arch = "wasm32"))]
use std::sync::{Arc, mpsc};

use opencode_ui::palette::Pal;
use rune::{Color, El, Key, KeyEvent, TextEdit, Tx};

pub const OVERLAY_ID: &str = "dialog.infinite";

pub const MODES: &[(&str, &str, &str)] = &[
    ("AUTO", "Auto", "Tries WARP, Psiphon and Lantern in that order and uses the first that works. When a route runs out of clean IPs, moves to the next one."),
    ("WARP", "WARP", "Cloudflare WARP tunnel, built into OpenCode."),
    ("TOR", "Tor", "Tor network. Changes exit node on rotation."),
    ("PROXY", "Proxy", "Your proxy list, or the free list when empty."),
    ("SOCKS", "SOCKS5", "Your SOCKS5 servers through a local bridge."),
    ("MULLVAD", "Mullvad", "Mullvad app server switcher."),
    ("WINDSCRIBE", "Windscribe", "Windscribe app server switcher."),
    ("PSIPHON", "Psiphon", "Psiphon network. Changes exit country on rotation."),
    ("LANTERN", "Lantern", "Lantern network. Changes server on rotation."),
    ("URNETWORK", "URnetwork", "URnetwork. Residential exits. Free account created on first use."),
    ("NONE", "None", "Direct connection, no proxy."),
];

pub fn mode_label(mode: &str) -> &str {
    match mode {
        "AUTO" => "Auto",
        "WARP" => "WARP",
        "TOR" => "Tor",
        "PROXY" => "Proxy",
        "SOCKS" => "SOCKS5",
        "MULLVAD" => "Mullvad",
        "WINDSCRIBE" => "Windscribe",
        "PSIPHON" => "Psiphon",
        "LANTERN" => "Lantern",
        "URNETWORK" => "URnetwork",
        "NONE" => "None",
        other => other,
    }
}

pub fn format_exact(value: u64) -> String {
    let s = value.to_string();
    let mut out = String::with_capacity(s.len() + s.len() / 3);
    for (idx, ch) in s.chars().rev().enumerate() {
        if idx > 0 && idx % 3 == 0 {
            out.push(',');
        }
        out.push(ch);
    }
    out.chars().rev().collect()
}

pub fn format_compact(value: u64) -> String {
    if value >= 1_000_000_000 {
        format!("{:.1}b", value as f64 / 1_000_000_000.0)
    } else if value >= 1_000_000 {
        format!("{:.1}m", value as f64 / 1_000_000.0)
    } else if value >= 1_000 {
        format!("{:.1}k", value as f64 / 1_000.0)
    } else {
        value.to_string()
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DialogKind {
    #[default]
    Closed,
    Status,
    SettingsBasic,
    SettingsAdvanced,
    #[allow(dead_code)]
    Providers,
    Personalization,
    AgentsMd,
}

pub fn parse_hex_color(raw: &str) -> Option<Color> {
    let hex = raw.trim().strip_prefix('#').unwrap_or(raw.trim());
    if hex.len() != 6 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let to_lin = |byte: u8| -> f32 {
        let s = f32::from(byte) / 255.0;
        if s <= 0.04045 { s / 12.92 } else { ((s + 0.055) / 1.055).powf(2.4) }
    };
    let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
    let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
    let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
    Some(Color { r: to_lin(r), g: to_lin(g), b: to_lin(b), a: 1.0 })
}

pub trait InfiniteHost: opencode_kernel::AppEnv + opencode_kernel::AppOverlays {
    fn infinite(&self) -> &InfiniteState;
    fn infinite_mut(&mut self) -> &mut InfiniteState;
    fn sidecar_endpoint(&self) -> Option<(String, Option<String>)>;
    fn restart_sidecar(&mut self);
    fn open_appearance_settings(&mut self, _tx: &mut Tx) {}
    fn appearance_scheme(&self) -> &'static str {
        "system"
    }
    fn set_appearance_scheme(&mut self, _scheme: &str, _tx: &mut Tx) {}
    fn appearance_theme(&self) -> &str {
        "oc-2"
    }
    fn set_appearance_theme(&mut self, _theme_id: &str, _tx: &mut Tx) {}
    fn appearance_zoom(&self) -> f32 {
        1.0
    }
    fn set_appearance_zoom(&mut self, _zoom: f32, _tx: &mut Tx) {}
    fn appearance_motion(&self) -> &'static str {
        "system"
    }
    fn set_appearance_motion(&mut self, _motion: &str) {}
    fn appearance_fonts(&self) -> (String, String, String) {
        (String::new(), String::new(), String::new())
    }
    fn set_appearance_fonts(&mut self, _ui: &str, _code: &str, _terminal: &str, _tx: &mut Tx) {}
    fn appearance_sound_id(&self, _channel: &str) -> String {
        "none".into()
    }
    fn cycle_appearance_sound(&mut self, _channel: &str) {}
    fn toggle_appearance_sound_none(&mut self, _channel: &str) {}
    fn test_appearance_sound(&mut self, _channel: &str) {}
    fn appearance_interface_sounds(&self) -> bool {
        true
    }
    fn toggle_appearance_interface_sounds(&mut self) {}
}

#[cfg(not(target_arch = "wasm32"))]
#[derive(Clone)]
pub struct AgentsMdPreset {
    pub id: String,
    pub name: String,
    pub length: usize,
}

#[cfg(not(target_arch = "wasm32"))]
pub struct InfiniteState {
    pub mode: String,
    pub selected: String,
    pub auto_rotate: bool,
    pub fast_rotate: bool,
    pub show_all_modes: bool,
    pub verbose_status: bool,
    pub win_dictation: bool,
    pub busy: bool,
    pub bg_rotating: bool,
    pub rotation_attempt: u64,
    pub rotation_budget: u64,
    pub recovering: bool,
    pub recovering_session: Option<String>,
    pub recovery_message: String,
    pub status_ok: Option<bool>,
    pub status_message: String,
    pub current_ip: String,
    pub burned_count: usize,
    pub warp_engine: String,
    pub warp_stable: bool,
    pub rotate_forever: bool,
    pub auto_resume_goal: bool,
    pub routes: Vec<worker::RouteDiagnostic>,
    pub history: Vec<HistoryEntry>,
    pub look: LookSettings,
    pub token_stats: infinite_core::watch::TokenStats,
    pub dialog: DialogKind,
    pub provider_status: Value,
    pub deepai_manual_key: bool,
    pub providers_busy: bool,
    pub providers_note: Option<(bool, String)>,
    pub country_note: Option<String>,
    pub reset_note: Option<(bool, String)>,
    /// Result of the last look import or export.
    pub look_note: Option<(bool, String)>,
    pub warp_note: Option<String>,
    pub rotate_forever_note: Option<String>,
    pub auto_resume_goal_note: Option<String>,
    pub proxy_note: Option<(bool, String)>,
    pub rotate_url_note: Option<String>,
    pub socks_note: Option<String>,
    pub vpn_note: Option<String>,
    pub bg_image: Option<rune::Image>,
    /// A looping, muted movie behind the window, when the background is an mp4/mov file.
    pub bg_video: Option<rune::Player>,
    pub bg_cache: Option<Arc<rune::ImageCache>>,
    pub attempts_input: TextEdit,
    pub country_input: TextEdit,
    pub proxy_url_input: TextEdit,
    pub proxy_input: TextEdit,
    pub rotate_url_input: TextEdit,
    pub socks_input: TextEdit,
    pub vpn_locations_input: TextEdit,
    pub deepai_key_input: TextEdit,
    pub omniroute_url_input: TextEdit,
    pub omniroute_key_input: TextEdit,
    pub modal_w_input: TextEdit,
    pub modal_h_input: TextEdit,
    pub text_color_input: TextEdit,
    pub composer_color_input: TextEdit,
    pub composer_border_input: TextEdit,
    pub recovery_color_input: TextEdit,
    pub accent_color_input: TextEdit,
    pub ui_font_input: TextEdit,
    pub code_font_input: TextEdit,
    pub terminal_font_input: TextEdit,
    pub booted: bool,
    pub last_token_poll: f64,
    pub last_ip_poll: f64,
    /// True while a polled `check_ip` is in flight. The gate below is a timestamp, and `check_ip`
    /// spends up to 28 s in two curls, so a 20 s tick could start a second probe beside the first.
    pub ip_checking: bool,
    pub pending_sidecar_restart: bool,
    pub agents_md_enabled: bool,
    pub agents_md_custom: bool,
    pub agents_md_active: String,
    /// Read-only, from the shared `agents/*.md` folder at the repository root.
    pub agents_md_bundled: Vec<AgentsMdPreset>,
    pub agents_md_presets: Vec<AgentsMdPreset>,
    pub agents_md_content: TextEdit,
    pub agents_md_name: TextEdit,
    pub agents_md_note: Option<(bool, String)>,
    tx: mpsc::Sender<worker::WorkerMsg>,
    rx: mpsc::Receiver<worker::WorkerMsg>,
}

#[cfg(not(target_arch = "wasm32"))]
impl Default for InfiniteState {
    fn default() -> Self {
        let (tx, rx) = mpsc::channel();
        let look = LookSettings::default();
        Self {
            mode: "NONE".into(),
            selected: "AUTO".into(),
            auto_rotate: true,
            fast_rotate: false,
            show_all_modes: false,
            verbose_status: false,
            win_dictation: false,
            busy: false,
            bg_rotating: false,
            rotation_attempt: 0,
            rotation_budget: 0,
            recovering: false,
            recovering_session: None,
            recovery_message: "Free limit reached. Changing the IP…".into(),
            status_ok: None,
            status_message: String::new(),
            current_ip: String::new(),
            burned_count: 0,
            warp_engine: "auto".into(),
            warp_stable: false,
            rotate_forever: false,
            auto_resume_goal: false,
            routes: Vec::new(),
            history: Vec::new(),
            token_stats: infinite_core::watch::TokenStats::default(),
            dialog: DialogKind::Closed,
            provider_status: Value::Null,
            deepai_manual_key: false,
            providers_busy: false,
            providers_note: None,
            country_note: None,
            reset_note: None,
            look_note: None,
            warp_note: None,
            rotate_forever_note: None,
            auto_resume_goal_note: None,
            proxy_note: None,
            rotate_url_note: None,
            socks_note: None,
            vpn_note: None,
            bg_image: None,
            bg_video: None,
            bg_cache: None,
            attempts_input: TextEdit::new("15"),
            country_input: TextEdit::new(""),
            proxy_url_input: TextEdit::new(""),
            proxy_input: TextEdit::new(""),
            rotate_url_input: TextEdit::new(""),
            socks_input: TextEdit::new(""),
            vpn_locations_input: TextEdit::new(""),
            deepai_key_input: TextEdit::new(""),
            omniroute_url_input: TextEdit::new(""),
            omniroute_key_input: TextEdit::new(""),
            modal_w_input: TextEdit::new(&(look.modal_w as u32).to_string()),
            modal_h_input: TextEdit::new(&(look.modal_h as u32).to_string()),
            text_color_input: TextEdit::new(&look.text_color),
            composer_color_input: TextEdit::new(&look.composer_color),
            composer_border_input: TextEdit::new(&look.composer_border),
            recovery_color_input: TextEdit::new(&look.recovery_color),
            accent_color_input: TextEdit::new(&look.accent_color),
            ui_font_input: TextEdit::new(""),
            code_font_input: TextEdit::new(""),
            terminal_font_input: TextEdit::new(""),
            look,
            booted: false,
            last_token_poll: 0.0,
            last_ip_poll: 0.0,
            ip_checking: false,
            pending_sidecar_restart: false,
            agents_md_enabled: false,
            agents_md_custom: false,
            agents_md_active: "default".into(),
            agents_md_bundled: Vec::new(),
            agents_md_presets: Vec::new(),
            agents_md_content: TextEdit::new(""),
            agents_md_name: TextEdit::new(""),
            agents_md_note: None,
            tx,
            rx,
        }
    }
}

#[cfg(target_arch = "wasm32")]
#[derive(Default)]
pub struct InfiniteState {
    pub dialog: DialogKind,
}

#[cfg(not(target_arch = "wasm32"))]
/// Movie files the native player opens (H.264 or HEVC inside mp4/mov).
pub fn is_video_path(path: &str) -> bool {
    std::path::Path::new(path)
        .extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| ["mp4", "m4v", "mov"].iter().any(|v| ext.eq_ignore_ascii_case(v)))
}

// Puts a whole look in place: the settings, the text fields that edit them and the background.
#[cfg(not(target_arch = "wasm32"))]
fn apply_look(st: &mut InfiniteState, look: LookSettings, waker: Option<rune::Waker>) {
    st.modal_w_input = TextEdit::new(&(look.modal_w as u32).to_string());
    st.modal_h_input = TextEdit::new(&(look.modal_h as u32).to_string());
    st.text_color_input = TextEdit::new(&look.text_color);
    st.composer_color_input = TextEdit::new(&look.composer_color);
    st.composer_border_input = TextEdit::new(&look.composer_border);
    st.recovery_color_input = TextEdit::new(&look.recovery_color);
    st.accent_color_input = TextEdit::new(&look.accent_color);
    st.look = look;
    reload_bg_image(st, waker);
}

#[cfg(not(target_arch = "wasm32"))]
fn reload_bg_image(st: &mut InfiniteState, waker: Option<rune::Waker>) {
    let path = st.look.bg_path.trim().to_string();
    st.bg_video = None;
    if is_video_path(&path) && std::path::Path::new(&path).is_file() {
        st.bg_image = None;
        let player = rune::Player::file(&path);
        player.set_looping(true);
        if !st.look.bg_paused {
            player.play();
        }
        st.bg_video = Some(player);
        return;
    }
    if path.is_empty() {
        st.bg_image = None;
        return;
    }
    let Ok(bytes) = std::fs::read(&path) else {
        st.bg_image = None;
        return;
    };
    let cache = st.bg_cache.get_or_insert_with(|| {
        let w = waker.unwrap_or_else(|| Arc::new(|| {}));
        Arc::new(rune::ImageCache::new(w))
    });
    st.bg_image = Some(cache.load(bytes));
}

#[cfg(not(target_arch = "wasm32"))]
pub fn boot(
    host: &mut dyn InfiniteHost,
    paths: HostPaths,
    sidecar_fn: Arc<dyn Fn() -> Option<(String, Option<String>)> + Send + Sync>,
    restart_fn: Arc<dyn Fn() + Send + Sync>,
) {
    let waker = host.waker();
    let st = host.infinite_mut();
    if st.booted {
        return;
    }
    st.booted = true;
    infinite_core::host::set_host_paths(paths);
    let cache_waker = waker.clone().unwrap_or_else(|| Arc::new(|| {}));
    st.bg_cache = Some(Arc::new(rune::ImageCache::new(cache_waker)));
    st.busy = true;
    st.status_message = "Preparing connection…".into();
    worker::spawn_boot(st.tx.clone(), waker, sidecar_fn, restart_fn);
}

#[cfg(not(target_arch = "wasm32"))]
pub fn shutdown() {
    infinite_core::watch::flush_tokens();
    let _ = infinite_core::engine::shutdown_children();
}

#[cfg(not(target_arch = "wasm32"))]
pub fn poll(host: &mut dyn InfiniteHost, now: f64, _tx: &mut Tx) -> bool {
    let mut changed = false;
    let mut do_restart = false;
    let waker = host.waker();

    loop {
        let msg = {
            let st = host.infinite_mut();
            st.rx.try_recv().ok()
        };
        let Some(msg) = msg else { break };
        changed = true;
        let st = host.infinite_mut();
        match msg {
            worker::WorkerMsg::Booted {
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
            } => {
                st.busy = false;
                st.selected = if auto_route { "AUTO".into() } else { mode.clone() };
                st.mode = mode;
                st.auto_rotate = auto_rotate;
                st.fast_rotate = fast_rotate;
                st.warp_engine = warp_engine;
                st.warp_stable = warp_stable;
                st.rotate_forever = rotate_forever;
                st.auto_resume_goal = auto_resume_goal;
                st.burned_count = burned;
                st.attempts_input = TextEdit::new(&attempts.to_string());
                st.country_input = TextEdit::new(&country);
                st.proxy_input = TextEdit::new(&custom);
                st.rotate_url_input = TextEdit::new(&rotate_url);
                st.socks_input = TextEdit::new(&socks);
                st.vpn_locations_input = TextEdit::new(&vpn_locations);
                st.status_ok = Some(ok);
                st.status_message = message;
                st.current_ip = ip;
                if let Some(u) = provider_status["omnirouteUrl"].as_str().filter(|s| !s.is_empty()) {
                    st.omniroute_url_input = TextEdit::new(u);
                }
                st.provider_status = provider_status;
                st.routes = routes;
                st.token_stats = token_stats;
                st.history = history;
                st.show_all_modes = look.show_all_modes;
                st.verbose_status = look.verbose_status;
                st.win_dictation = look.win_dictation;
                apply_look(st, look, waker.clone());
                st.last_token_poll = now;
                st.last_ip_poll = now;
            }
            // Started before a Stop: the view already moved on, but the route it left is real.
            // Started before a None that cut in: None put that route down, so None stays on screen.
            worker::WorkerMsg::ModeResult { generation, .. } if worker::cut_since(generation) => {
                // The action announced `rotating: true` before it noticed the cut (the step emits
                // its progress, then reads the mode and breaks), and this discarded result is the
                // only thing that would have closed it. Left set, `bg_rotating` sticks for the rest
                // of the session: the IP poll stops and the limit trigger refuses to rotate, which
                // is the opposite of what the Stop or None was asking for. A rotation that is
                // really live keeps it, because its own result will arrive.
                if !infinite_core::engine::is_rotating() && !infinite_core::engine::is_recovering() {
                    st.bg_rotating = false;
                    st.recovering = false;
                    st.recovering_session = None;
                    st.rotation_attempt = 0;
                    st.rotation_budget = 0;
                }
            }
            worker::WorkerMsg::ModeResult { generation, selected, mode, ip, .. }
                if generation != worker::action_gen() =>
            {
                st.selected = selected;
                st.mode = mode;
                if !ip.is_empty() {
                    st.current_ip = ip;
                }
            }
            worker::WorkerMsg::ModeResult {
                selected,
                mode,
                ok,
                locked,
                message,
                ip,
                needs_restart,
                history,
                generation: _,
            } => {
                st.busy = false;
                let bg_active = st.bg_rotating
                    || infinite_core::engine::is_rotating()
                    || infinite_core::engine::is_recovering();
                if locked && bg_active {
                    // A foreground press/trigger collided with the background rotation already in
                    // flight: keep showing the live background progress instead of hiding it.
                    if !st.status_message.is_empty() && st.recovering {
                        // preserve active recovery text
                    } else if !message.is_empty() {
                        st.status_message = message;
                    }
                } else {
                    // The action is over, so any progress event it sent through the engine hook is
                    // stale: without this, a foreground rotation leaves `bg_rotating` on and the
                    // IP poll and the limit trigger stay blocked until the next stop.
                    st.bg_rotating = false;
                    st.recovering = false;
                    st.recovering_session = None;
                    st.rotation_attempt = 0;
                    st.rotation_budget = 0;
                    st.selected = selected;
                    st.mode = mode;
                    st.status_ok = Some(ok);
                    st.status_message = message;
                    // A restore reports no history of its own; keep the one already on screen.
                    if !history.is_empty() {
                        st.history = history;
                    }
                    if !ip.is_empty() {
                        st.current_ip = ip;
                    }
                    if needs_restart {
                        do_restart = true;
                    }
                }
            }
            worker::WorkerMsg::IpChecked {
                ok,
                message,
                ip,
                mode,
                manual,
            } => {
                // The probe is over, whatever it found: the gate above can start the next one now.
                st.ip_checking = false;
                // The poll reports on the connection, not on whatever action the person started
                // while it ran: clearing `busy` here ended a mode switch with the check's status.
                if manual {
                    st.busy = false;
                    st.status_ok = Some(ok);
                    if !message.is_empty() {
                        st.status_message = message;
                    }
                } else if !st.busy {
                    st.status_ok = Some(ok);
                    if !message.is_empty() {
                        st.status_message = message;
                    }
                }
                st.mode = mode;
                if !ip.is_empty() {
                    st.current_ip = ip;
                }
            }
            worker::WorkerMsg::OptionsSaved {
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
                message,
                ok,
                toggle,
            } => {
                st.busy = false;
                st.auto_rotate = auto_rotate;
                st.fast_rotate = fast_rotate;
                st.warp_engine = warp_engine;
                st.warp_stable = warp_stable;
                st.rotate_forever = rotate_forever;
                st.auto_resume_goal = auto_resume_goal;
                st.burned_count = burned;
                // A save says nothing about the connection: the dot keeps what the last check found.
                st.status_message = if ok { message } else { "Failed saving settings".into() };
                // A toggle saved only its flag: the text boxes keep what is being typed.
                if toggle {
                    continue;
                }
                st.attempts_input = TextEdit::new(&attempts.to_string());
                st.country_input = TextEdit::new(&country);
                st.proxy_input = TextEdit::new(&custom);
                st.rotate_url_input = TextEdit::new(&rotate_url);
                st.socks_input = TextEdit::new(&socks);
                st.vpn_locations_input = TextEdit::new(&vpn_locations);
            }
            worker::WorkerMsg::StatusRefreshed {
                provider_status,
                routes,
                burned,
                message,
                ok,
            } => {
                if let Some(u) = provider_status["omnirouteUrl"].as_str().filter(|s| !s.is_empty())
                    && st.omniroute_url_input.text.trim().is_empty()
                {
                    st.omniroute_url_input = TextEdit::new(u);
                }
                st.provider_status = provider_status;
                st.routes = routes;
                st.burned_count = burned;
                if let Some(m) = message {
                    st.status_ok = Some(ok);
                    st.status_message = m;
                }
            }
            worker::WorkerMsg::ProxyListFetched { ok, appended, message } => {
                st.busy = false;
                if ok && !appended.trim().is_empty() {
                    let cur = st.proxy_input.text.trim();
                    let next = if cur.is_empty() {
                        appended
                    } else {
                        format!("{cur}\n{appended}")
                    };
                    st.proxy_input = TextEdit::new(&next);
                    st.proxy_url_input = TextEdit::new("");
                }
                // The download says nothing about the connection: the dot keeps what the last check
                // found, the same rule OptionsSaved follows. Painted red here, a typo in the list URL
                // read as "Not connected" while the tunnel was fine.
                st.status_message = message;
            }
            worker::WorkerMsg::ProvidersResult {
                ok,
                message,
                provider_status,
            } => {
                st.providers_busy = false;
                if ok {
                    st.deepai_key_input = TextEdit::new("");
                    st.omniroute_key_input = TextEdit::new("");
                    st.deepai_manual_key = false;
                }
                if let Some(u) = provider_status["omnirouteUrl"].as_str().filter(|s| !s.is_empty()) {
                    st.omniroute_url_input = TextEdit::new(u);
                }
                st.provider_status = provider_status;
                st.providers_note = Some((ok, message.clone()));
                // Same rule: a provider save or a sign-in is not a connection check. The note beside
                // the key fields says what happened; the dot stays with the tunnel.
                st.status_message = message;
            }
            worker::WorkerMsg::DictateResult { ok, message } => {
                if !ok && !message.is_empty() {
                    // A microphone or permission problem is not a lost connection either.
                    st.status_message = message;
                }
            }
            worker::WorkerMsg::TokensRefreshed(stats) => {
                st.token_stats = stats;
            }
            worker::WorkerMsg::WatchStatus {
                rotating,
                recovering,
                attempt,
                budget,
                forever,
                message,
                ip,
            } => {
                st.bg_rotating = rotating;
                if let Some(a) = attempt {
                    st.rotation_attempt = a;
                    st.rotation_budget = if forever { 0 } else { budget.unwrap_or(st.rotation_budget) };
                } else if !rotating && !st.busy {
                    st.rotation_attempt = 0;
                    st.rotation_budget = 0;
                }
                if let Some(rec) = recovering {
                    if rec {
                        st.recovering = true;
                    } else if !rotating {
                        // The rotation this banner describes is over, so the banner is stale even
                        // when an unrelated action happens to hold `busy`: dropping it there left
                        // "changing the IP…" up until the next recovery, with the IP already new.
                        st.recovering = false;
                        st.recovering_session = None;
                    }
                }
                if !message.is_empty() {
                    st.status_message = message.clone();
                    if st.recovering {
                        st.recovery_message = message;
                    }
                }
                if let Some(ip_str) = ip.filter(|s| !s.is_empty()) {
                    st.current_ip = ip_str;
                }
            }
        }
    }

    if let Some((url, pass)) = host.sidecar_endpoint() {
        let _ = infinite_core::engine::set_sidecar(Some(url), pass);
    }

    if do_restart || host.infinite().pending_sidecar_restart {
        host.infinite_mut().pending_sidecar_restart = false;
        host.restart_sidecar();
    }

    if !host.is_headless() && host.infinite().booted {
        let waker = host.waker();
        if now - host.infinite().last_token_poll >= 3.0 {
            let tx = {
                let st = host.infinite_mut();
                st.last_token_poll = now;
                st.tx.clone()
            };
            worker::spawn_refresh_tokens(tx, waker.clone());
        }
        if !host.infinite().busy
            && !host.infinite().bg_rotating
            && !host.infinite().ip_checking
            && now - host.infinite().last_ip_poll >= 20.0
        {
            let tx = {
                let st = host.infinite_mut();
                st.last_ip_poll = now;
                st.ip_checking = true;
                st.tx.clone()
            };
            // A poll, not an action: it must not clear `busy` for whatever the person started.
            worker::spawn_check_ip(tx, waker, false);
        }
    }

    changed
}

#[cfg(not(target_arch = "wasm32"))]
fn options_snapshot(st: &InfiniteState) -> worker::SaveOptionsInput {
    let attempts = st
        .attempts_input
        .text
        .trim()
        .parse::<i64>()
        .unwrap_or(20)
        .clamp(15, 50);
    worker::SaveOptionsInput {
        auto: st.auto_rotate,
        fast: st.fast_rotate,
        attempts,
        country: st.country_input.text.clone(),
        custom: st.proxy_input.text.clone(),
        rotate_url: st.rotate_url_input.text.clone(),
        socks: st.socks_input.text.clone(),
        vpn_locations: st.vpn_locations_input.text.clone(),
        warp_engine: st.warp_engine.clone(),
        warp_stable: st.warp_stable,
        rotate_forever: st.rotate_forever,
        auto_resume_goal: st.auto_resume_goal,
        toggle: false,
    }
}

/// What the engine has saved: a toggle changes only its own field on top of it, so half-typed
/// text in the Settings boxes is not saved along with it.
#[cfg(not(target_arch = "wasm32"))]
fn saved_options() -> worker::SaveOptionsInput {
    let o = infinite_core::engine::get_options().unwrap_or(Value::Null);
    let text = |key: &str| o[key].as_str().unwrap_or("").to_string();
    worker::SaveOptionsInput {
        auto: o["auto"].as_bool().unwrap_or(true),
        fast: o["fast"].as_bool().unwrap_or(false),
        attempts: o["attempts"].as_i64().unwrap_or(20),
        country: text("country"),
        custom: text("custom"),
        rotate_url: text("rotateUrl"),
        socks: text("socks"),
        vpn_locations: text("vpnLocations"),
        warp_engine: o["warpEngine"].as_str().unwrap_or("auto").to_string(),
        warp_stable: o["warpStable"].as_bool().unwrap_or(false),
        rotate_forever: o["rotateForever"].as_bool().unwrap_or(false),
        auto_resume_goal: o["autoResumeGoal"].as_bool().unwrap_or(false),
        toggle: true,
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub fn select_mode(host: &mut dyn InfiniteHost, choice: String) {
    let waker = host.waker();
    let st = host.infinite_mut();
    // None cuts in even while another action runs.
    if st.busy && choice != "NONE" {
        return;
    }
    st.busy = true;
    st.selected = choice.clone();
    st.status_message = format!("Switching connection ({})…", mode_label(&choice));
    worker::spawn_set_mode(st.tx.clone(), waker, choice);
}

fn seed_rotation_counter(st: &mut InfiniteState) {
    st.rotation_attempt = 1;
    st.rotation_budget = if st.rotate_forever {
        0
    } else {
        st.attempts_input
            .text
            .trim()
            .parse::<u64>()
            .unwrap_or(15)
            .clamp(15, 50)
    };
}

#[cfg(not(target_arch = "wasm32"))]
pub fn rotate_now(host: &mut dyn InfiniteHost) {
    let waker = host.waker();
    let st = host.infinite_mut();
    if st.busy {
        return;
    }
    st.busy = true;
    seed_rotation_counter(st);
    st.status_message = "Rotating IP…".into();
    // The engine's New IP path: it remembers the address and keeps Auto showing as Auto.
    worker::spawn_new_ip(st.tx.clone(), waker);
}

/// "New IP": one press, same mode, a different exit address. The session is never touched.
#[cfg(not(target_arch = "wasm32"))]
pub fn new_ip_now(host: &mut dyn InfiniteHost) {
    let waker = host.waker();
    let st = host.infinite_mut();
    if st.busy {
        return;
    }
    st.busy = true;
    seed_rotation_counter(st);
    st.status_message = "Getting a new IP…".into();
    worker::spawn_new_ip(st.tx.clone(), waker);
}

#[cfg(not(target_arch = "wasm32"))]
pub fn fix_connection(host: &mut dyn InfiniteHost) {
    let waker = host.waker();
    let st = host.infinite_mut();
    if st.busy {
        return;
    }
    st.busy = true;
    st.status_message = "Finding a working route…".into();
    worker::spawn_fix_connection(st.tx.clone(), waker);
}

#[cfg(not(target_arch = "wasm32"))]
pub fn stop_connection_lock(host: &mut dyn InfiniteHost) {
    let waker = host.waker();
    let st = host.infinite_mut();
    st.busy = false;
    st.bg_rotating = false;
    st.recovering = false;
    st.recovering_session = None;
    st.rotation_attempt = 0;
    st.rotation_budget = 0;
    st.status_message = "Stopping pending connection action…".into();
    worker::spawn_stop_lock(st.tx.clone(), waker);
}

#[cfg(not(target_arch = "wasm32"))]
pub fn check_ip_now(host: &mut dyn InfiniteHost) {
    let waker = host.waker();
    let st = host.infinite_mut();
    if st.busy {
        return;
    }
    st.busy = true;
    worker::spawn_check_ip(st.tx.clone(), waker, true);
}

#[cfg(not(target_arch = "wasm32"))]
/// The text "Copy diagnostics" puts on the clipboard: the connection the app is on, the options
/// that change how it rotates, and every route with what it found. Proxy URLs and keys are left
/// out on purpose: they belong to the person, not to a report.
pub fn diagnostics_text(st: &InfiniteState) -> String {
    let mut out = String::new();
    out.push_str("OpenCode Infinite diagnostics\n");
    out.push_str(&format!("mode: {} (selected: {})\n", st.mode, st.selected));
    out.push_str(&format!(
        "auto-rotate: {}  fast: {}  warp engine: {}  used IPs: {}\n",
        st.auto_rotate, st.fast_rotate, st.warp_engine, st.burned_count
    ));
    out.push_str("\nroutes:\n");
    for r in &st.routes {
        out.push_str(&format!(
            "- {}: {}{} - {}\n",
            r.label,
            if r.ready { "ready" } else { "not ready" },
            if r.advanced { " (advanced)" } else { "" },
            redact(&r.detail)
        ));
    }
    if !st.status_message.is_empty() {
        out.push_str(&format!("\nlast: {}\n", redact(&st.status_message)));
    }
    if let Ok(serde_json::Value::String(logs)) = infinite_core::engine::diagnostics_logs() {
        out.push_str(&format!("\n{}\n", redact(&logs)));
    }
    out
}

/// Hides proxy credentials: `//user:pass@` becomes `//***@`, like the Electron copy.
#[cfg(not(target_arch = "wasm32"))]
fn redact(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(i) = rest.find("//") {
        out.push_str(&rest[..i + 2]);
        rest = &rest[i + 2..];
        let end = rest.find(|c: char| c == '/' || c == '@' || c.is_whitespace());
        if let Some(e) = end.filter(|&e| e > 0 && rest[e..].starts_with('@')) {
            out.push_str("***");
            rest = &rest[e..];
        }
    }
    out.push_str(rest);
    out
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    #[test]
    fn redact_hides_proxy_credentials() {
        assert_eq!(
            super::redact("http://u:p@1.2.3.4:80 and socks5://x@h ok https://a.b/c@d //@e"),
            "http://***@1.2.3.4:80 and socks5://***@h ok https://a.b/c@d //@e"
        );
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub fn toggle_auto_rotate(host: &mut dyn InfiniteHost) {
    let waker = host.waker();
    let st = host.infinite_mut();
    if st.busy {
        return;
    }
    st.busy = true;
    st.auto_rotate = !st.auto_rotate;
    let mut snap = saved_options();
    snap.auto = st.auto_rotate;
    worker::spawn_save_options(st.tx.clone(), waker, snap);
}

#[cfg(not(target_arch = "wasm32"))]
pub fn toggle_fast_rotate(host: &mut dyn InfiniteHost) {
    let waker = host.waker();
    let st = host.infinite_mut();
    if st.busy {
        return;
    }
    st.busy = true;
    st.fast_rotate = !st.fast_rotate;
    let mut snap = saved_options();
    snap.fast = st.fast_rotate;
    worker::spawn_save_options(st.tx.clone(), waker, snap);
}

#[cfg(not(target_arch = "wasm32"))]
pub fn set_warp_engine(host: &mut dyn InfiniteHost, engine: &str) {
    let waker = host.waker();
    let st = host.infinite_mut();
    if st.busy {
        return;
    }
    st.busy = true;
    st.warp_engine = engine.to_string();
    st.warp_note = Some(match engine {
        "builtin" => "Built-in tunnel selected. Pick WARP in the bottom bar to use it.".into(),
        "client" => "Cloudflare app selected. It is used when installed; otherwise the built-in tunnel is used.".into(),
        _ => "Saved. The app is used when it is installed, the tunnel otherwise.".into(),
    });
    let mut snap = saved_options();
    snap.warp_engine = st.warp_engine.clone();
    worker::spawn_save_options(st.tx.clone(), waker, snap);
}

#[cfg(not(target_arch = "wasm32"))]
pub fn toggle_warp_stable(host: &mut dyn InfiniteHost) {
    let waker = host.waker();
    let st = host.infinite_mut();
    if st.busy {
        return;
    }
    st.busy = true;
    st.warp_stable = !st.warp_stable;
    st.warp_note = Some("Saved. Turn WARP off and on again to apply it.".into());
    let mut snap = saved_options();
    snap.warp_stable = st.warp_stable;
    worker::spawn_save_options(st.tx.clone(), waker, snap);
}

#[cfg(not(target_arch = "wasm32"))]
pub fn toggle_rotate_forever(host: &mut dyn InfiniteHost) {
    let waker = host.waker();
    let st = host.infinite_mut();
    if st.busy {
        return;
    }
    st.busy = true;
    st.rotate_forever = !st.rotate_forever;
    st.rotate_forever_note = Some(if st.rotate_forever {
        "Auto-rotate will keep trying new IPs until one succeeds.".into()
    } else {
        "Continuous rotation turned off.".into()
    });
    let mut snap = saved_options();
    snap.rotate_forever = st.rotate_forever;
    worker::spawn_save_options(st.tx.clone(), waker, snap);
}

#[cfg(not(target_arch = "wasm32"))]
pub fn stop_rotate_forever_now(host: &mut dyn InfiniteHost) {
    let waker = host.waker();
    let st = host.infinite_mut();
    st.busy = false;
    st.bg_rotating = false;
    st.recovering = false;
    st.recovering_session = None;
    st.rotation_attempt = 0;
    st.rotation_budget = 0;
    st.rotate_forever = false;
    st.rotate_forever_note = Some("Stopped continuous rotation and turned the option off.".into());
    st.status_message = "Stopped continuous rotation and turned the option off.".into();
    worker::spawn_stop_rotate_forever(st.tx.clone(), waker);
}

#[cfg(not(target_arch = "wasm32"))]
pub fn toggle_auto_resume_goal(host: &mut dyn InfiniteHost) {
    let waker = host.waker();
    let st = host.infinite_mut();
    if st.busy {
        return;
    }
    st.busy = true;
    st.auto_resume_goal = !st.auto_resume_goal;
    st.auto_resume_goal_note = Some(if st.auto_resume_goal {
        "Will automatically resume a goal only when paused by \"Free usage limit reached\".".into()
    } else {
        "Auto-resume goal turned off (paused goals stay paused until you click Resume).".into()
    });
    let mut snap = saved_options();
    snap.auto_resume_goal = st.auto_resume_goal;
    worker::spawn_save_options(st.tx.clone(), waker, snap);
}

#[cfg(not(target_arch = "wasm32"))]
pub fn save_proxies_section(host: &mut dyn InfiniteHost) {
    let waker = host.waker();
    let st = host.infinite_mut();
    if st.busy {
        return;
    }
    st.busy = true;
    let count = st.proxy_input.text.lines().filter(|l| !l.trim().is_empty()).count();
    st.proxy_note = Some((
        true,
        if count == 0 {
            "Saved. Proxy uses the free list.".into()
        } else {
            format!("Saved {count} {}. Used when you pick Proxy.", if count == 1 { "proxy" } else { "proxies" })
        },
    ));
    let snap = options_snapshot(st);
    // Proxy in use: pick it again so the saved list is used now.
    worker::spawn_save_and_reapply(st.tx.clone(), waker, snap, Some("PROXY"));
}

#[cfg(not(target_arch = "wasm32"))]
pub fn save_rotate_url_section(host: &mut dyn InfiniteHost) {
    let waker = host.waker();
    let st = host.infinite_mut();
    if st.busy {
        return;
    }
    st.busy = true;
    let trimmed = st.rotate_url_input.text.trim().to_string();
    st.rotate_url_input = TextEdit::new(&trimmed);
    st.rotate_url_note = Some(if trimmed.is_empty() { "Cleared.".into() } else { "Saved.".into() });
    let snap = options_snapshot(st);
    worker::spawn_save_options(st.tx.clone(), waker, snap);
}

#[cfg(not(target_arch = "wasm32"))]
pub fn save_socks_section(host: &mut dyn InfiniteHost) {
    let waker = host.waker();
    let st = host.infinite_mut();
    if st.busy {
        return;
    }
    st.busy = true;
    let count = st.socks_input.text.lines().filter(|l| !l.trim().is_empty()).count();
    st.socks_note = Some(if count == 0 {
        "Cleared.".into()
    } else {
        format!("Saved {count} {}. Used when you pick SOCKS5.", if count == 1 { "server" } else { "servers" })
    });
    let snap = options_snapshot(st);
    // SOCKS5 in use: pick it again so the saved list is used now.
    worker::spawn_save_and_reapply(st.tx.clone(), waker, snap, Some("SOCKS"));
}

#[cfg(not(target_arch = "wasm32"))]
pub fn save_vpn_section(host: &mut dyn InfiniteHost) {
    let waker = host.waker();
    let st = host.infinite_mut();
    if st.busy {
        return;
    }
    st.busy = true;
    st.vpn_note = Some("Saved.".into());
    let snap = options_snapshot(st);
    worker::spawn_save_options(st.tx.clone(), waker, snap);
}

#[cfg(not(target_arch = "wasm32"))]
pub fn save_text_options(host: &mut dyn InfiniteHost) {
    let waker = host.waker();
    let st = host.infinite_mut();
    if st.busy {
        return;
    }
    st.busy = true;
    let snap = options_snapshot(st);
    worker::spawn_save_options(st.tx.clone(), waker, snap);
}

#[cfg(not(target_arch = "wasm32"))]
pub fn clear_burned_now(host: &mut dyn InfiniteHost) {
    let waker = host.waker();
    let st = host.infinite_mut();
    if st.busy {
        return;
    }
    st.busy = true;
    worker::spawn_clear_burned(st.tx.clone(), waker);
}

#[cfg(not(target_arch = "wasm32"))]
pub fn ensure_providers_now(host: &mut dyn InfiniteHost) {
    let waker = host.waker();
    let st = host.infinite_mut();
    if st.busy {
        return;
    }
    st.busy = true;
    worker::spawn_ensure_providers(st.tx.clone(), waker);
}

#[cfg(not(target_arch = "wasm32"))]
pub fn refresh_tokens_now(host: &mut dyn InfiniteHost) {
    let waker = host.waker();
    let tx = host.infinite().tx.clone();
    worker::spawn_refresh_tokens(tx, waker);
}

#[cfg(not(target_arch = "wasm32"))]
pub fn start_recovering(host: &mut dyn InfiniteHost, sid: &str, message: &str) {
    let st = host.infinite_mut();
    st.recovering = true;
    if !sid.is_empty() {
        st.recovering_session = Some(sid.to_string());
    }
    if !st.bg_rotating || st.recovery_message.is_empty() || st.rotation_attempt == 0 {
        st.recovery_message = message.to_string();
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub fn finish_recovering(host: &mut dyn InfiniteHost) {
    let st = host.infinite_mut();
    st.recovering = false;
    st.recovering_session = None;
}

#[cfg(not(target_arch = "wasm32"))]
pub fn toggle_win_dictation(host: &mut dyn InfiniteHost) {
    let st = host.infinite_mut();
    st.win_dictation = !st.win_dictation;
    st.look.win_dictation = st.win_dictation;
    worker::save_look(&st.look);
}

#[cfg(not(target_arch = "wasm32"))]
pub fn dictate_now(host: &mut dyn InfiniteHost) {
    let waker = host.waker();
    let st = host.infinite();
    worker::spawn_dictate(st.tx.clone(), waker);
}

#[cfg(not(target_arch = "wasm32"))]
pub fn fetch_proxy_url(host: &mut dyn InfiniteHost) {
    let waker = host.waker();
    let st = host.infinite_mut();
    let val = st.proxy_url_input.text.trim().to_string();
    if val.is_empty() || st.busy {
        return;
    }
    let looks_like_host_port = val
        .rsplit_once(':')
        .is_some_and(|(_, port)| {
            let clean = port.trim_end_matches('/');
            !clean.is_empty() && clean.len() <= 5 && clean.bytes().all(|b| b.is_ascii_digit())
        });
    if looks_like_host_port {
        let cur = st.proxy_input.text.trim();
        let next = if cur.is_empty() {
            val
        } else {
            format!("{cur}\n{val}")
        };
        st.proxy_input = TextEdit::new(&next);
        st.proxy_url_input = TextEdit::new("");
        st.status_ok = Some(true);
        st.status_message = "Proxy added to the list. Press Save to use it.".into();
        return;
    }
    st.busy = true;
    st.status_ok = Some(true);
    st.status_message = "Downloading the proxy list…".into();
    worker::spawn_fetch_proxy_list(st.tx.clone(), waker, val);
}

#[cfg(not(target_arch = "wasm32"))]
pub fn load_proxy_file(host: &mut dyn InfiniteHost, path: &std::path::Path) {
    let st = host.infinite_mut();
    match std::fs::read_to_string(path) {
        Ok(text) => {
            let trimmed = text.trim();
            if !trimmed.is_empty() {
                let cur = st.proxy_input.text.trim();
                let next = if cur.is_empty() {
                    trimmed.to_string()
                } else {
                    format!("{cur}\n{trimmed}")
                };
                st.proxy_input = TextEdit::new(&next);
            }
            let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("file");
            st.status_ok = Some(true);
            st.status_message = format!("Loaded {name}. Press Save to use it.");
        }
        Err(e) => {
            st.status_ok = Some(false);
            st.status_message = format!("Failed reading file: {e}");
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub fn use_free_proxy_list(host: &mut dyn InfiniteHost) {
    let waker = host.waker();
    let st = host.infinite_mut();
    if st.busy {
        return;
    }
    st.busy = true;
    st.status_ok = Some(true);
    st.status_message = "Clearing custom list…".into();
    worker::spawn_use_free_list(st.tx.clone(), waker);
}


#[cfg(not(target_arch = "wasm32"))]
pub fn providers_login_deepai(host: &mut dyn InfiniteHost) {
    let waker = host.waker();
    let st = host.infinite_mut();
    if st.providers_busy {
        return;
    }
    st.providers_busy = true;
    st.providers_note = Some((true, "Opening the DeepAI sign-in page in your browser…".into()));
    worker::spawn_providers_login(st.tx.clone(), waker);
}

#[cfg(not(target_arch = "wasm32"))]
pub fn providers_save_now(host: &mut dyn InfiniteHost) {
    let waker = host.waker();
    let st = host.infinite_mut();
    if st.providers_busy {
        return;
    }
    st.providers_busy = true;
    st.providers_note = Some((true, "Saving and reading the OmniRoute model list…".into()));
    let deepai_key = st.deepai_key_input.text.clone();
    let omni_url = st.omniroute_url_input.text.clone();
    let omni_key = st.omniroute_key_input.text.clone();
    worker::spawn_providers_save(st.tx.clone(), waker, deepai_key, omni_url, omni_key);
}

#[cfg(not(target_arch = "wasm32"))]
pub fn toggle_show_all_modes(host: &mut dyn InfiniteHost) {
    let st = host.infinite_mut();
    st.show_all_modes = !st.show_all_modes;
    st.look.show_all_modes = st.show_all_modes;
    if !st.show_all_modes && st.dialog == DialogKind::SettingsAdvanced {
        st.dialog = DialogKind::SettingsBasic;
    }
    worker::save_look(&st.look);
}

#[cfg(not(target_arch = "wasm32"))]
pub fn toggle_verbose_status(host: &mut dyn InfiniteHost) {
    let st = host.infinite_mut();
    st.verbose_status = !st.verbose_status;
    st.look.verbose_status = st.verbose_status;
    worker::save_look(&st.look);
}

#[cfg(not(target_arch = "wasm32"))]
pub fn set_rainbow_target(host: &mut dyn InfiniteHost, target: &str) {
    let st = host.infinite_mut();
    st.look.rainbow_target = if target == "background" { "background".into() } else { "text".into() };
    worker::save_look(&st.look);
}

#[cfg(not(target_arch = "wasm32"))]
pub fn apply_fonts(host: &mut dyn InfiniteHost, tx: &mut Tx) {
    let (u, c, t) = {
        let st = host.infinite();
        (
            st.ui_font_input.text.trim().to_string(),
            st.code_font_input.text.trim().to_string(),
            st.terminal_font_input.text.trim().to_string(),
        )
    };
    host.set_appearance_fonts(&u, &c, &t, tx);
}

#[cfg(not(target_arch = "wasm32"))]
pub fn save_country(host: &mut dyn InfiniteHost) {
    let waker = host.waker();
    let st = host.infinite_mut();
    if st.busy {
        return;
    }
    let raw = st.country_input.text.trim().to_ascii_uppercase();
    if !raw.is_empty() && !(raw.len() == 2 && raw.bytes().all(|b| b.is_ascii_uppercase())) {
        st.country_note = Some("Use two letters, like ES.".into());
        return;
    }
    st.country_input = TextEdit::new(&raw);
    st.country_note = Some(if raw.is_empty() {
        "Any country.".into()
    } else {
        format!("Exit country set to {raw}.")
    });
    st.busy = true;
    let snap = options_snapshot(st);
    worker::spawn_save_options(st.tx.clone(), waker, snap);
}

#[cfg(not(target_arch = "wasm32"))]
pub fn restore_defaults_now(host: &mut dyn InfiniteHost) {
    let waker = host.waker();
    let st = host.infinite_mut();
    if st.busy {
        return;
    }
    st.busy = true;
    st.rotate_forever = false;
    st.rotate_forever_note = None;
    st.auto_resume_goal = false;
    st.auto_resume_goal_note = None;
    st.look.bg_path.clear();
    st.look.text_color.clear();
    st.look.composer_color.clear();
    st.look.composer_border.clear();
    st.look.recovery_color.clear();
    st.text_color_input = TextEdit::new("");
    st.composer_color_input = TextEdit::new("");
    st.composer_border_input = TextEdit::new("");
    st.recovery_color_input = TextEdit::new("");
    st.bg_image = None;
    st.bg_video = None;
    st.reset_note = Some((
        true,
        "Defaults restored: free proxy list, Auto-rotate on, no background, theme colors.".into(),
    ));
    worker::save_look(&st.look);
    worker::spawn_restore_defaults(st.tx.clone(), waker);
}

#[cfg(not(target_arch = "wasm32"))]
pub fn load_background_file(host: &mut dyn InfiniteHost, path: &std::path::Path) {
    let waker = host.waker();
    let st = host.infinite_mut();
    st.look.bg_path = path.to_string_lossy().into_owned();
    worker::save_look(&st.look);
    reload_bg_image(st, waker);
}

#[cfg(not(target_arch = "wasm32"))]
pub fn clear_background(host: &mut dyn InfiniteHost) {
    let st = host.infinite_mut();
    st.look.bg_path.clear();
    st.bg_image = None;
    st.bg_video = None;
    worker::save_look(&st.look);
}

#[cfg(not(target_arch = "wasm32"))]
pub fn step_dialog_opacity(host: &mut dyn InfiniteHost, delta: i16) {
    let st = host.infinite_mut();
    let next = (st.look.dialog_opacity as i16 + delta).clamp(0, 100) as u8;
    st.look.dialog_opacity = next;
    worker::save_look(&st.look);
}

#[cfg(not(target_arch = "wasm32"))]
pub fn step_bg_opacity(host: &mut dyn InfiniteHost, delta: i16) {
    let st = host.infinite_mut();
    let next = (st.look.bg_opacity as i16 + delta).clamp(0, 100) as u8;
    st.look.bg_opacity = next;
    worker::save_look(&st.look);
}

#[cfg(not(target_arch = "wasm32"))]
pub fn toggle_bg_paused(host: &mut dyn InfiniteHost) {
    let st = host.infinite_mut();
    st.look.bg_paused = !st.look.bg_paused;
    if let Some(player) = &st.bg_video {
        if st.look.bg_paused { player.pause() } else { player.play() }
    }
    worker::save_look(&st.look);
}

#[cfg(not(target_arch = "wasm32"))]
pub fn set_accent_color(host: &mut dyn InfiniteHost, raw: &str) {
    let st = host.infinite_mut();
    let norm = if parse_hex_color(raw).is_some() { raw.trim().to_string() } else { String::new() };
    st.look.accent_color = norm.clone();
    st.accent_color_input = TextEdit::new(&norm);
    worker::save_look(&st.look);
}

/// Back to the default look: opacities, blur, fit and colors. The background file, the window
/// size and the non-look switches stay.
#[cfg(not(target_arch = "wasm32"))]
pub fn reset_look(host: &mut dyn InfiniteHost) {
    let waker = host.waker();
    let st = host.infinite_mut();
    let old = &st.look;
    let look = LookSettings {
        bg_path: old.bg_path.clone(),
        modal_w: old.modal_w,
        modal_h: old.modal_h,
        show_all_modes: old.show_all_modes,
        verbose_status: old.verbose_status,
        win_dictation: old.win_dictation,
        ..LookSettings::default()
    };
    worker::save_look(&look);
    apply_look(st, look, waker);
    st.look_note = Some((true, "Look reset to the defaults.".into()));
}

/// Writes the look settings to a file the user picked, to keep or to share. The background file's
/// path stays out: it names a folder on this computer and means nothing on another one (the
/// Electron app's export leaves it out too, `packages/app/src/shell/infinite-look.ts`).
#[cfg(not(target_arch = "wasm32"))]
pub fn export_look(host: &mut dyn InfiniteHost, path: &std::path::Path) {
    let st = host.infinite_mut();
    worker::save_look(&st.look);
    let shared = std::fs::read_to_string(worker::look_file())
        .ok()
        .and_then(|raw| serde_json::from_str::<serde_json::Value>(&raw).ok())
        .map(|mut v| {
            if let Some(o) = v.as_object_mut() {
                o.remove("bgPath");
            }
            serde_json::to_string_pretty(&v).unwrap_or_default()
        });
    st.look_note = Some(match shared.map(|text| std::fs::write(path, text)) {
        Some(Ok(())) => (true, format!("Look saved to {}.", path.display())),
        Some(Err(e)) => (false, format!("Could not save the look: {e}")),
        None => (false, "Could not read the current look.".into()),
    });
}

/// Reads a look file saved by Export (here or in the Electron app) and applies it.
#[cfg(not(target_arch = "wasm32"))]
pub fn import_look(host: &mut dyn InfiniteHost, path: &std::path::Path) {
    let waker = host.waker();
    let st = host.infinite_mut();
    let valid = std::fs::read_to_string(path)
        .ok()
        .and_then(|raw| serde_json::from_str::<serde_json::Value>(&raw).ok())
        .filter(serde_json::Value::is_object);
    let Some(mut look) = valid else {
        st.look_note = Some((false, "That file is not a saved look.".into()));
        return;
    };
    // The background is this computer's own file: an imported look keeps it, whatever path the
    // file carries (older exports included one).
    look["bgPath"] = serde_json::Value::String(st.look.bg_path.clone());
    let raw = look.to_string();
    if let Err(e) = std::fs::write(worker::look_file(), raw) {
        st.look_note = Some((false, format!("Could not apply the look: {e}")));
        return;
    }
    // Loading clamps every value, so a hand-edited file cannot break the window.
    let look = worker::load_look();
    worker::save_look(&look);
    apply_look(st, look, waker);
    st.look_note = Some((true, "Look applied.".into()));
}

#[cfg(not(target_arch = "wasm32"))]
pub fn step_bg_blur(host: &mut dyn InfiniteHost, delta: i16) {
    let st = host.infinite_mut();
    st.look.bg_blur = (st.look.bg_blur as i16 + delta).clamp(0, 100) as u8;
    worker::save_look(&st.look);
}

#[cfg(not(target_arch = "wasm32"))]
pub fn set_bg_fit(host: &mut dyn InfiniteHost, fit: &str) {
    let st = host.infinite_mut();
    st.look.bg_fit = if fit == "fit" { "fit".into() } else { "fill".into() };
    worker::save_look(&st.look);
}

#[cfg(not(target_arch = "wasm32"))]
pub fn step_composer_opacity(host: &mut dyn InfiniteHost, delta: i16) {
    let st = host.infinite_mut();
    let next = (st.look.composer_opacity as i16 + delta).clamp(0, 100) as u8;
    st.look.composer_opacity = next;
    worker::save_look(&st.look);
}

#[cfg(not(target_arch = "wasm32"))]
pub fn step_recovery_opacity(host: &mut dyn InfiniteHost, delta: i16) {
    let st = host.infinite_mut();
    let next = (st.look.recovery_opacity as i16 + delta).clamp(0, 100) as u8;
    st.look.recovery_opacity = next;
    worker::save_look(&st.look);
}

#[cfg(not(target_arch = "wasm32"))]
pub fn apply_modal_size(host: &mut dyn InfiniteHost) {
    let st = host.infinite_mut();
    let w = st.modal_w_input.text.trim().parse::<f32>().unwrap_or(st.look.modal_w).clamp(420.0, 1280.0);
    let h = st.modal_h_input.text.trim().parse::<f32>().unwrap_or(st.look.modal_h).clamp(320.0, 960.0);
    st.look.modal_w = w;
    st.look.modal_h = h;
    st.modal_w_input = TextEdit::new(&(w as u32).to_string());
    st.modal_h_input = TextEdit::new(&(h as u32).to_string());
    worker::save_look(&st.look);
}

#[cfg(not(target_arch = "wasm32"))]
pub fn reset_modal_size(host: &mut dyn InfiniteHost) {
    let st = host.infinite_mut();
    st.look.modal_w = worker::DEFAULT_MODAL_W;
    st.look.modal_h = worker::DEFAULT_MODAL_H;
    st.modal_w_input = TextEdit::new(&(worker::DEFAULT_MODAL_W as u32).to_string());
    st.modal_h_input = TextEdit::new(&(worker::DEFAULT_MODAL_H as u32).to_string());
    worker::save_look(&st.look);
}

#[cfg(not(target_arch = "wasm32"))]
pub fn set_composer_border(host: &mut dyn InfiniteHost, c: &str) {
    let st = host.infinite_mut();
    let norm = if parse_hex_color(c).is_some() { c.trim().to_string() } else { String::new() };
    st.look.composer_border = norm.clone();
    st.composer_border_input = TextEdit::new(&norm);
    worker::save_look(&st.look);
}

#[cfg(not(target_arch = "wasm32"))]
pub fn set_look_colors(host: &mut dyn InfiniteHost, text_c: Option<&str>, comp_c: Option<&str>, rec_c: Option<&str>) {
    let st = host.infinite_mut();
    if let Some(c) = text_c {
        let norm = if parse_hex_color(c).is_some() { c.trim().to_string() } else { String::new() };
        st.look.text_color = norm.clone();
        st.text_color_input = TextEdit::new(&norm);
    }
    if let Some(c) = comp_c {
        let norm = if parse_hex_color(c).is_some() { c.trim().to_string() } else { String::new() };
        st.look.composer_color = norm.clone();
        st.composer_color_input = TextEdit::new(&norm);
    }
    if let Some(c) = rec_c {
        let norm = if parse_hex_color(c).is_some() { c.trim().to_string() } else { String::new() };
        st.look.recovery_color = norm.clone();
        st.recovery_color_input = TextEdit::new(&norm);
    }
    worker::save_look(&st.look);
}

#[cfg(not(target_arch = "wasm32"))]
pub fn recovery_banner<H: InfiniteHost + 'static>(s: &H, p: &Pal) -> Option<El> {
    view::recovery_banner(s, p)
}

#[cfg(not(target_arch = "wasm32"))]
pub fn dictate_button<H: InfiniteHost + 'static>(s: &H, p: &Pal, on_before_dictate: impl Fn(&mut H, &mut Tx) + 'static) -> Option<El> {
    view::dictate_button(s, p, on_before_dictate)
}

pub fn open_dialog(host: &mut dyn InfiniteHost, kind: DialogKind) {
    let was_closed = host.infinite().dialog == DialogKind::Closed;
    #[cfg(not(target_arch = "wasm32"))]
    {
        let (ui_f, code_f, term_f) = host.appearance_fonts();
        let st = host.infinite_mut();
        st.dialog = kind;
        if kind == DialogKind::Personalization {
            st.ui_font_input = TextEdit::new(&ui_f);
            st.code_font_input = TextEdit::new(&code_f);
            st.terminal_font_input = TextEdit::new(&term_f);
        }
        if kind == DialogKind::AgentsMd {
            refresh_agents_md(host);
        }
    }
    #[cfg(target_arch = "wasm32")]
    {
        host.infinite_mut().dialog = kind;
    }
    if was_closed && kind != DialogKind::Closed {
        host.on_overlay_opened(OVERLAY_ID, None);
    }
    #[cfg(not(target_arch = "wasm32"))]
    if kind != DialogKind::Closed {
        refresh_tokens_now(host);
        let waker = host.waker();
        let tx = host.infinite().tx.clone();
        worker::spawn_refresh_status(tx, waker);
    }
}

/// Pulls the whole AGENTS.md state from the core, so the dialog always matches the file on disk.
#[cfg(not(target_arch = "wasm32"))]
pub fn refresh_agents_md(host: &mut dyn InfiniteHost) {
    let enabled = infinite_core::agents_md::enabled();
    let custom = infinite_core::agents_md::custom();
    let active = infinite_core::agents_md::active_preset();
    let content = infinite_core::agents_md::content();
    let to_preset = |preset: infinite_core::agents_md::Preset| AgentsMdPreset {
        id: preset.id,
        name: preset.name,
        length: preset.content.len(),
    };
    let bundled = infinite_core::agents_md::bundled().into_iter().map(to_preset).collect();
    let presets = infinite_core::agents_md::presets().into_iter().map(to_preset).collect();
    let st = host.infinite_mut();
    st.agents_md_enabled = enabled;
    st.agents_md_custom = custom;
    st.agents_md_active = active;
    st.agents_md_content = TextEdit::new(&content);
    st.agents_md_bundled = bundled;
    st.agents_md_presets = presets;
}

pub fn close_dialog(host: &mut dyn InfiniteHost, tx: &mut Tx) {
    if host.infinite().dialog == DialogKind::Closed {
        return;
    }
    tx.instant();
    host.infinite_mut().dialog = DialogKind::Closed;
    host.on_overlay_closed(OVERLAY_ID);
}

pub fn dialog_key(host: &mut dyn InfiniteHost, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if host.infinite().dialog == DialogKind::Closed {
        return false;
    }
    if ev.key == Key::Escape {
        close_dialog(host, tx);
        return true;
    }
    false
}

#[cfg(not(target_arch = "wasm32"))]
pub fn bottom_bar<H: InfiniteHost + 'static>(s: &H, p: &Pal) -> El {
    view::bottom_bar(s, p)
}

#[cfg(target_arch = "wasm32")]
pub fn bottom_bar<H: InfiniteHost + 'static>(_s: &H, _p: &Pal) -> El {
    rune::col()
}

#[cfg(not(target_arch = "wasm32"))]
pub fn header_tokens<H: InfiniteHost + opencode_ui::popup::PopupHost + 'static>(
    s: &H,
    p: &Pal,
    compact: bool,
) -> El {
    view::header_tokens(s, p, compact)
}

#[cfg(target_arch = "wasm32")]
pub fn header_tokens<H: InfiniteHost + opencode_ui::popup::PopupHost + 'static>(
    _s: &H,
    _p: &Pal,
    _compact: bool,
) -> El {
    rune::col()
}
