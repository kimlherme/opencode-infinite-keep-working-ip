//! Shared pure-Rust background watcher: SSE `/api/event` stream (free-limit detection + token counting)
//! and periodic 15s IP watchdog. Used directly by Rune (and optionally any native host).

#![forbid(unsafe_code)]

use crate::engine::{
    RecoveryGuard, StatusEvent, auto_status, check_ip, cleanup_probe_sessions, decide, get_mode,
    get_options, hunt_ip, known_ip, leave_mode, limit_retry, limit_session, lock,
    pending_contains, pending_insert, pending_is_empty, pending_take_all, prepare_mode, proxy_env,
    resume_session, rotate_cancel_token, rotate_only, rotate_until_answer, rotation_cancelled,
    service_env, session_model, set_sidecar, set_status_hook, unlock_epoch,
};
use crate::host;
use serde_json::Value;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

#[derive(Clone, Debug, Default)]
pub struct TokenCounts {
    pub input: u64,
    pub output: u64,
    pub reasoning: u64,
    pub cache_read: u64,
    pub cache_write: u64,
    pub total: u64,
}

#[derive(Clone, Debug, Default)]
pub struct TokenStats {
    pub all_time: TokenCounts,
    pub ip: String,
    pub ip_tokens: TokenCounts,
    pub ip_count: u64,
}

fn parse_counts(v: &Value) -> TokenCounts {
    TokenCounts {
        input: v["input"].as_f64().unwrap_or(0.0).round() as u64,
        output: v["output"].as_f64().unwrap_or(0.0).round() as u64,
        reasoning: v["reasoning"].as_f64().unwrap_or(0.0).round() as u64,
        cache_read: v["cacheRead"].as_f64().unwrap_or(0.0).round() as u64,
        cache_write: v["cacheWrite"].as_f64().unwrap_or(0.0).round() as u64,
        total: v["total"].as_f64().unwrap_or(0.0).round() as u64,
    }
}

fn tracker_id() -> u64 {
    static TRACKER: OnceLock<u64> = OnceLock::new();
    *TRACKER.get_or_init(|| infinite_tokens::tracker_create().unwrap_or(1.0) as u64)
}

pub fn token_store_file() -> String {
    host::user_data_dir()
        .join("infinite-tokens.json")
        .to_string_lossy()
        .into_owned()
}

pub fn token_db_file() -> String {
    host::data_dir()
        .join("opencode.db")
        .to_string_lossy()
        .into_owned()
}

pub fn get_token_stats() -> TokenStats {
    let ip = known_ip()
        .ok()
        .and_then(|v| v.as_str().map(ToOwned::to_owned))
        .unwrap_or_default();
    let res = infinite_tokens::tracker_get_stats(
        tracker_id() as f64,
        token_store_file(),
        Some(token_db_file()),
        ip,
    )
    .unwrap_or(Value::Null);
    if res["dirty"].as_bool() == Some(true) {
        let _ = infinite_tokens::tracker_flush(tracker_id() as f64, token_store_file());
    }
    let st = &res["stats"];
    TokenStats {
        all_time: parse_counts(&st["allTime"]),
        ip: st["ip"].as_str().unwrap_or("").to_string(),
        ip_tokens: parse_counts(&st["ipTokens"]),
        ip_count: st["ipCount"].as_f64().unwrap_or(0.0).round() as u64,
    }
}

pub fn flush_tokens() {
    let _ = infinite_tokens::tracker_flush(tracker_id() as f64, token_store_file());
}

fn now_ms() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0.0, |d| d.as_secs_f64() * 1000.0)
}

static RUNTIME: OnceLock<tokio::runtime::Runtime> = OnceLock::new();
pub fn runtime() -> &'static tokio::runtime::Runtime {
    RUNTIME.get_or_init(|| {
        tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .thread_stack_size(4 * 1024 * 1024)
            .enable_all()
            .build()
            .expect("infinite tokio runtime")
    })
}

/// Triggers an action to restart or refresh the sidecar when the mode or IP changes.
pub type RestartSidecarFn = Arc<dyn Fn() + Send + Sync>;
pub type OnStatusFn = Arc<dyn Fn(StatusEvent) + Send + Sync>;

/// The recovery entry point the watch loop itself uses, kept so a caller that saw the limit event on
/// its own feed can hand it over instead of rotating on its own.
static LIMIT_TRIGGER: OnceLock<Arc<dyn Fn(String, String, bool) + Send + Sync>> = OnceLock::new();

/// Asks the watch loop to recover a chat that reached the free limit.
///
/// The desktop UI reads `session.step.failed` from its own event feed and used to run its own
/// rotation: the watch loop saw the same event, waited 2 s for the engine lock the UI held, then
/// rotated again for the same chat. It answered by rotating, so it never resumed the chat either.
/// Handing the session over keeps one owner for the pending set, the rotation and the resume.
/// Returns false when no watch loop is running, so the caller can fall back to rotating itself.
pub fn request_limit_recovery(session_id: &str) -> bool {
    if session_id.is_empty() {
        return false;
    }
    let Some(trigger) = LIMIT_TRIGGER.get() else {
        return false;
    };
    // `true` for `from_stream`: the caller saw the event on the sidecar's own stream, so the quiet
    // window that only guards the renderer's duplicate deliveries must not block it.
    trigger("limit reached".into(), session_id.to_string(), true);
    true
}

struct WatchState {
    last: f64,
    streak: i64,
    swapped_at: f64,
    /// Automatic retries since the last limit event or working rotation.
    retries: u32,
}

/// How long a failed rotation waits before it is tried again for chats still waiting.
const LIMIT_RETRY_MS: u64 = 180_000;
/// Silence on the event stream that means the subscription is dead but the socket is not.
const SSE_IDLE: Duration = Duration::from_secs(90);
/// Automatic retries in a row; after that only a new limit event or the person starts another.
const LIMIT_RETRIES: u32 = 3;

/// Try the rotation again later? Only while chats wait, not after a None that cut in, and a few times at most.
fn should_retry(result: &Value, waiting: bool, retries: u32) -> bool {
    waiting
        && result["superseded"].as_bool() != Some(true)
        && result["stopped"].as_bool() != Some(true)
        && retries < LIMIT_RETRIES
}

static WATCH_STATE: OnceLock<Mutex<WatchState>> = OnceLock::new();
fn wst() -> &'static Mutex<WatchState> {
    WATCH_STATE.get_or_init(|| {
        Mutex::new(WatchState {
            last: 0.0,
            streak: 0,
            swapped_at: 0.0,
            retries: 0,
        })
    })
}

/// Takes the watch state even after a panic poisoned it. These guards live in the long-lived SSE and
/// watchdog tasks, and this state is only counters: a panic elsewhere must not kill the loop that
/// recovers chats for the rest of the session.
fn wst_lock() -> std::sync::MutexGuard<'static, WatchState> {
    wst().lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Takes the next `\n\n`-terminated block out of `buffer` as text.
///
/// The decode has to happen per block, not per chunk: a chunk can end in the middle of a multi-byte
/// character, and `String::from_utf8_lossy` on the chunk replaced that half with U+FFFD. The block
/// that followed was then invalid JSON, `limit_session` returned nothing for it, and the free limit
/// was never acted on — silently, since nothing is logged for a block that does not parse.
fn take_block(buffer: &mut Vec<u8>) -> Option<String> {
    let idx = buffer.windows(2).position(|w| w == b"\n\n")?;
    let block = String::from_utf8_lossy(&buffer[..idx]).into_owned();
    buffer.drain(..idx + 2);
    Some(block)
}

/// Spawns background SSE + 15s IP watchdog loops inside the shared Tokio runtime.
pub fn start_background_watch(
    sidecar_url: Arc<dyn Fn() -> Option<(String, Option<String>)> + Send + Sync>,
    restart_sidecar: RestartSidecarFn,
    on_update: OnStatusFn,
) {
    static STARTED: OnceLock<()> = OnceLock::new();
    let mut first = false;
    STARTED.get_or_init(|| {
        first = true;
    });
    if !first {
        return;
    }

    set_status_hook(Arc::clone(&on_update));

    let command_cli = Arc::new(|| -> Vec<String> { vec!["opencode-cli.exe".into()] });
    let rt = runtime();

    // Sync initial sidecar credentials if already up
    if let Some((url, pass)) = sidecar_url() {
        let _ = set_sidecar(Some(url), pass);
        let _ = cleanup_probe_sessions();
    }

    let sidecar_clone = Arc::clone(&sidecar_url);
    let restart_clone = Arc::clone(&restart_sidecar);
    let update_clone = Arc::clone(&on_update);

    let trigger_rotate = Arc::new(move |why: String, session_id: String, from_stream: bool| {
        let rt = runtime();
        let sc = Arc::clone(&sidecar_clone);
        let rst = Arc::clone(&restart_clone);
        let upd = Arc::clone(&update_clone);
        let cmd_fn = Arc::clone(&command_cli);
        rt.spawn(async move {
            trigger_rotate_async(why, session_id, from_stream, sc, rst, upd, cmd_fn).await;
        });
    });
    let trigger_shared: Arc<dyn Fn(String, String, bool) + Send + Sync> = trigger_rotate.clone();
    let _ = LIMIT_TRIGGER.set(trigger_shared);

    // 15s IP connection watchdog
    let trig_wd = Arc::clone(&trigger_rotate);
    let sc_wd = Arc::clone(&sidecar_url);
    let upd_wd = Arc::clone(&on_update);
    rt.spawn(async move {
        let mut fails = 0u32;
        loop {
            tokio::time::sleep(Duration::from_secs(15)).await;
            if let Some((url, pass)) = sc_wd() {
                let _ = set_sidecar(Some(url), pass);
            }
            let mode = get_mode().ok().and_then(|v| v.as_str().map(ToOwned::to_owned)).unwrap_or_default();
            let opts = get_options().unwrap_or(Value::Null);
            let auto = opts["auto"].as_bool().unwrap_or(true);
            let custom = opts["custom"].as_str().is_some_and(|s| !s.is_empty());
            let own_list = (mode == "PROXY" && custom) || mode == "SOCKS";
            let locked = super::engine::lock_holder(Some(now_ms()))
                .ok()
                .and_then(|v| v.as_str().map(|s| !s.is_empty()))
                .unwrap_or(false);
            if mode == "NONE" || locked || (!auto && !own_list) {
                continue;
            }
            let ok = check_ip().await.ok().and_then(|r| r["ok"].as_bool()).unwrap_or(false);
            if ok {
                fails = 0;
                continue;
            }
            fails += 1;
            if fails < 2 {
                continue;
            }
            fails = 0;
            if auto {
                trig_wd("connection lost".into(), String::new(), false);
            } else if let Some(epoch) = lock(Some("proxy watchdog".into()), Some(now_ms()))
                .ok()
                .and_then(|v| v.as_f64())
            {
                let _ = auto_status("the proxy stopped answering, moving to the next one…".into(), None, None);
                let res = rotate_only().await;
                let _ = unlock_epoch(epoch);
                if let Ok(r) = res {
                    let msg = if r["ok"].as_bool() == Some(true) {
                        "moved to the next proxy".into()
                    } else {
                        r["message"].as_str().unwrap_or("").to_string()
                    };
                    let _ = auto_status(msg.clone(), Some(true), None);
                    upd_wd(StatusEvent {
                        rotating: false,
                        recovering: None,
                        attempt: None,
                        budget: None,
                        forever: false,
                        message: msg,
                        ip: r["ip"].as_str().map(ToOwned::to_owned),
                    });
                }
            }
        }
    });

    // Persistent SSE /api/event listener for limit detection + live token accumulation
    let trig_sse = Arc::clone(&trigger_rotate);
    let sc_sse = Arc::clone(&sidecar_url);
    let upd_sse = Arc::clone(&on_update);
    rt.spawn(async move {
        use base64::{Engine, engine::general_purpose::STANDARD};
        let client = reqwest::Client::builder().no_proxy().build().ok();
        loop {
            if let (Some(c), Some((base, pass))) = (&client, sc_sse()) {
                let _ = set_sidecar(Some(base.clone()), pass.clone());
                let url = format!("{}/api/event", base.trim_end_matches('/'));
                let mut req = c.get(&url);
                if let Some(p) = pass.filter(|s| !s.is_empty()) {
                    req = req.header("Authorization", format!("Basic {}", STANDARD.encode(format!("opencode:{p}"))));
                }
                if let Ok(mut resp) = req.send().await
                    && resp.status().is_success()
                {
                    if infinite_tokens::tracker_reconcile(
                        tracker_id() as f64,
                        token_store_file(),
                        Some(token_db_file()),
                    )
                    .unwrap_or(false)
                    {
                        flush_tokens();
                    }
                    let mut buffer: Vec<u8> = Vec::new();
                    // An SSE peer that stops writing does not have to close the socket: the read then
                    // waits forever on an established connection while every limit event goes by
                    // unseen, and the recovery below never runs again for the life of the process.
                    // The server heartbeats far inside this window, so silence means a dead
                    // subscription and dropping out to the reconnect is the right move.
                    loop {
                        let chunk = match tokio::time::timeout(SSE_IDLE, resp.chunk()).await {
                            Ok(Ok(Some(chunk))) => chunk,
                            _ => break,
                        };
                        buffer.extend_from_slice(&chunk);
                        while let Some(block) = take_block(&mut buffer) {
                            if let Ok(Value::String(sid)) = limit_session(block.clone())
                                && !sid.is_empty()
                            {
                                trig_sse("limit reached".into(), sid, true);
                            } else if limit_retry(block.clone()).ok().and_then(|v| v.as_bool()) == Some(true)
                            {
                                // Background swap on free-limit retry
                                let should_swap = {
                                    let now = now_ms();
                                    let mut g = wst_lock();
                                    let locked = super::engine::lock_holder(Some(now))
                                        .ok()
                                        .and_then(|v| v.as_str().map(|s| !s.is_empty()))
                                        .unwrap_or(false);
                                    let auto = get_options().ok().and_then(|v| v["auto"].as_bool()).unwrap_or(true);
                                    if auto && !locked && now - g.swapped_at >= 3_000.0 {
                                        g.swapped_at = now;
                                        true
                                    } else {
                                        false
                                    }
                                };
                                if should_swap {
                                    let rec_guard = RecoveryGuard::enter();
                                    let init_msg = "Free limit reached, changing the IP while the chat waits…".to_string();
                                    let _ = auto_status(init_msg.clone(), None, None);
                                    upd_sse(StatusEvent {
                                        rotating: true,
                                        recovering: Some(true),
                                        attempt: Some(1),
                                        budget: None,
                                        forever: get_options().ok().and_then(|v| v["rotateForever"].as_bool()).unwrap_or(false),
                                        message: init_msg,
                                        ip: None,
                                    });
                                    if let Some(epoch) = lock(Some("limit swap".into()), Some(now_ms())).ok().and_then(|v| v.as_f64()) {
                                        let budget = get_options()
                                            .ok()
                                            .and_then(|v| v["attempts"].as_i64())
                                            .unwrap_or(15);
                                        let r = rotate_until_answer(budget).await.unwrap_or(Value::Null);
                                        let _ = unlock_epoch(epoch);
                                        rec_guard.finish();
                                        upd_sse(StatusEvent {
                                            rotating: false,
                                            recovering: Some(false),
                                            attempt: r["tries"].as_u64(),
                                            budget: None,
                                            forever: false,
                                            message: r["message"].as_str().unwrap_or("").into(),
                                            ip: r["ip"].as_str().map(ToOwned::to_owned),
                                        });
                                    } else {
                                        // Another action held the lock, so no rotation ran. Close the
                                        // progress event sent above or the bar keeps spinning and the
                                        // IP poll stays off.
                                        rec_guard.finish();
                                        upd_sse(StatusEvent {
                                            rotating: false,
                                            recovering: Some(false),
                                            attempt: None,
                                            budget: None,
                                            forever: false,
                                            message: String::new(),
                                            ip: None,
                                        });
                                    }
                                }
                            }
                            if let Ok(parsed) = infinite_tokens::parse_sse_usage(block)
                                && let Some(sid) = parsed["sessionID"].as_str().filter(|s| !s.is_empty())
                            {
                                let ip = known_ip()
                                    .ok()
                                    .and_then(|v| v.as_str().map(ToOwned::to_owned))
                                    .filter(|s| !s.is_empty())
                                    .unwrap_or_else(|| "unknown".into());
                                if let Ok(r) = infinite_tokens::tracker_record_usage(
                                    tracker_id() as f64,
                                    token_store_file(),
                                    Some(token_db_file()),
                                    sid.to_string(),
                                    parsed["tokens"].clone(),
                                    ip,
                                ) && r["dirty"].as_bool() == Some(true)
                                {
                                    flush_tokens();
                                }
                            }
                        }
                    }
                }
            }
            tokio::time::sleep(Duration::from_secs(1)).await;
        }
    });
}

/// The delayed retry, boxed with an explicit `Send` type: spawning `trigger_rotate_async` from
/// inside itself is a type cycle the compiler cannot prove `Send` through.
fn retry_later(
    sidecar_url: Arc<dyn Fn() -> Option<(String, Option<String>)> + Send + Sync>,
    restart_sidecar: RestartSidecarFn,
    on_update: OnStatusFn,
    command_cli: Arc<dyn Fn() -> Vec<String> + Send + Sync>,
    cancel_at: u64,
) -> std::pin::Pin<Box<dyn std::future::Future<Output = ()> + Send>> {
    Box::pin(async move {
        let mut waited = 0u64;
        while waited < LIMIT_RETRY_MS {
            if rotation_cancelled(cancel_at) || pending_is_empty() {
                return;
            }
            let step = (LIMIT_RETRY_MS - waited).min(500);
            tokio::time::sleep(Duration::from_millis(step)).await;
            waited += step;
        }
        if rotation_cancelled(cancel_at) || pending_is_empty() {
            return;
        }
        trigger_rotate_async(
            "free limit still reached".into(),
            String::new(),
            false,
            sidecar_url,
            restart_sidecar,
            on_update,
            command_cli,
        )
        .await;
    })
}

fn is_limit_reason(why: &str) -> bool {
    let lower = why.to_ascii_lowercase();
    lower.contains("limit")
}

enum TurnDecision {
    Abort,
    Run(Option<super::engine::RecoveryGuard>),
}

enum RetryStep {
    RetryMs(u64),
    Stop,
    Proceed(Option<super::engine::RecoveryGuard>),
}

/// Drives the retry sleep iteratively so long waits keep O(1) stack depth.
async fn run_turn_loop<F>(
    mut step: F,
    mut session_id: String,
    mut from_stream: bool,
) -> TurnDecision
where
    F: FnMut(&str, bool) -> RetryStep,
{
    loop {
        match step(&session_id, from_stream) {
            RetryStep::Stop => return TurnDecision::Abort,
            RetryStep::Proceed(guard) => return TurnDecision::Run(guard),
            RetryStep::RetryMs(retry_ms) => {
                let cancel_at = rotate_cancel_token();
                let wait_ms = retry_ms.max(1);
                let mut elapsed = 0u64;
                while elapsed < wait_ms {
                    if rotation_cancelled(cancel_at) || pending_is_empty() {
                        return TurnDecision::Abort;
                    }
                    let chunk = (wait_ms - elapsed).min(250);
                    tokio::time::sleep(Duration::from_millis(chunk)).await;
                    elapsed += chunk;
                }
                if rotation_cancelled(cancel_at) || pending_is_empty() {
                    return TurnDecision::Abort;
                }
                session_id.clear();
                from_stream = false;
            }
        }
    }
}

/// Waits iteratively until `decide()` clears a watch-triggered rotation or cancels it.
///
/// Running this as a `loop` instead of recursive `Box::pin(...).await` keeps the Tokio worker
/// stack at O(1) depth: previously, holding the engine lock for ~13+ minutes stacked ~390 nested
/// `Future::poll` frames on a 2 MB Windows thread stack and crashed with `0xC00000FD`.
async fn await_rotation_turn(
    why: &str,
    session_id: String,
    from_stream: bool,
    on_update: &OnStatusFn,
) -> TurnDecision {
    run_turn_loop(
        |sid, from_s| {
            let now = now_ms();
            if !sid.is_empty()
                && super::engine::is_session_blocked(sid.to_string(), from_s, Some(now))
                    .ok()
                    .and_then(|v| v.as_bool())
                    == Some(true)
            {
                return RetryStep::Stop;
            }
            if get_options().ok().and_then(|v| v["auto"].as_bool()) != Some(true) {
                return RetryStep::Stop;
            }
            if !sid.is_empty() {
                pending_insert(sid);
                // A new limit event starts a new round of automatic retries.
                wst_lock().retries = 0;
            }
            let (last, streak) = {
                let mut g = wst_lock();
                if now - g.last > 180_000.0 {
                    g.streak = 0;
                }
                (g.last, g.streak)
            };
            let locked = super::engine::lock_holder(Some(now))
                .ok()
                .and_then(|v| v.as_str().map(|s| !s.is_empty()))
                .unwrap_or(false);
            let decision = decide(serde_json::json!({
                "now": now,
                "last": last,
                "streak": streak,
                "locked": locked,
                "pending": !pending_is_empty(),
            }))
            .unwrap_or(Value::Null);
            if let Some(retry_ms) = decision["retryMs"].as_f64() {
                return RetryStep::RetryMs(retry_ms.max(100.0) as u64);
            }
            if decision["run"].as_bool() != Some(true) {
                if decision["pause"].as_bool() == Some(true) {
                    let msg =
                        "auto-rotate paused: 10 rotations in a row, it tries again in 3 minutes"
                            .to_string();
                    let _ = auto_status(msg.clone(), Some(true), None);
                    on_update(StatusEvent {
                        rotating: false,
                        recovering: Some(false),
                        message: msg,
                        ..Default::default()
                    });
                }
                return RetryStep::Stop;
            }
            RetryStep::Proceed(is_limit_reason(why).then(RecoveryGuard::enter))
        },
        session_id,
        from_stream,
    )
    .await
}

async fn trigger_rotate_async(
    why: String,
    session_id: String,
    from_stream: bool,
    sidecar_url: Arc<dyn Fn() -> Option<(String, Option<String>)> + Send + Sync>,
    restart_sidecar: RestartSidecarFn,
    on_update: OnStatusFn,
    _command_cli: Arc<dyn Fn() -> Vec<String> + Send + Sync>,
) {
    let rec_guard = match await_rotation_turn(&why, session_id, from_stream, &on_update).await {
        TurnDecision::Abort => return,
        TurnDecision::Run(guard) => guard,
    };
    let now = now_ms();
    {
        let mut g = wst_lock();
        g.last = now;
        g.streak += 1;
    }
    let cancel_at = rotate_cancel_token();
    let start_msg = format!("{why}, changing the IP…");
    let _ = auto_status(start_msg.clone(), None, None);
    let Some(epoch) = lock(Some("auto-rotate".into()), Some(now_ms()))
        .ok()
        .and_then(|v| v.as_f64())
    else {
        if let Some(g) = rec_guard {
            g.finish();
        }
        return;
    };
    let opts = get_options().unwrap_or(Value::Null);
    let budget = opts["attempts"].as_i64().unwrap_or(15);
    let forever = opts["rotateForever"].as_bool().unwrap_or(false);
    on_update(StatusEvent {
        rotating: true,
        recovering: Some(is_limit_reason(&why)),
        attempt: Some(1),
        budget: (!forever).then_some(budget.max(1) as u64),
        forever,
        message: start_msg,
        ip: None,
    });
    // A new address is only worth resuming the chat on when the free model really answers on it;
    // an address that still says "limit" is spent, so the next one is tried before the wait ends.
    let res = rotate_until_answer(budget).await;
    let _ = unlock_epoch(epoch);
    let r = res.unwrap_or(Value::Null);
    // A rotation that found no working address is not a reason to wake the chats: they would each
    // drain on the same spent IP and fail with the free limit. They stay pending, and since a
    // waiting chat sends no new limit event, the rotation itself is tried again a little later.
    if r["ok"].as_bool() != Some(true) {
        let again = {
            let mut g = wst_lock();
            let again = should_retry(&r, !pending_is_empty(), g.retries);
            if again {
                g.retries += 1;
            }
            again
        };
        if let Some(g) = rec_guard {
            g.finish();
        }
        if again {
            let msg = "no working address yet; waiting chats stay paused, trying again in 3 minutes".to_string();
            let _ = auto_status(msg.clone(), None, None);
            on_update(StatusEvent {
                rotating: false,
                recovering: Some(true),
                attempt: r["tries"].as_u64(),
                budget: (!forever).then_some(budget.max(1) as u64),
                forever,
                message: msg,
                ip: r["ip"].as_str().map(ToOwned::to_owned),
            });
            runtime().spawn(retry_later(sidecar_url, restart_sidecar, on_update, _command_cli, cancel_at));
        } else if !r.is_null() {
            on_update(StatusEvent {
                rotating: false,
                recovering: Some(false),
                attempt: r["tries"].as_u64(),
                budget: (!forever).then_some(budget.max(1) as u64),
                forever,
                message: r["message"].as_str().unwrap_or("").into(),
                ip: r["ip"].as_str().map(ToOwned::to_owned),
            });
        }
        return;
    }
    if let Some(g) = rec_guard {
        g.finish();
    }
    if !r.is_null() {
        on_update(StatusEvent {
            rotating: false,
            recovering: Some(false),
            attempt: r["tries"].as_u64(),
            budget: (!forever).then_some(budget.max(1) as u64),
            forever,
            message: r["message"].as_str().unwrap_or("").into(),
            ip: r["ip"].as_str().map(ToOwned::to_owned),
        });
    }
    wst_lock().retries = 0;
    let mode = get_mode().ok().and_then(|v| v.as_str().map(ToOwned::to_owned)).unwrap_or_default();
    if mode != "WARP" && mode != "PROXY" {
        restart_sidecar();
    }
    for sid in pending_take_all() {
        // A restarted sidecar publishes a new address and password a moment later, and a chat that
        // never woke must stay queued: nothing else triggers another rotation for it.
        let mut woke = false;
        for _ in 0..3 {
            if let Some((url, pass)) = sidecar_url() {
                let _ = set_sidecar(Some(url), pass);
            }
            if resume_session(sid.clone()).await.unwrap_or(Value::Bool(false)).as_bool() == Some(true) {
                woke = true;
                break;
            }
            tokio::time::sleep(Duration::from_secs(2)).await;
        }
        if !woke {
            pending_insert(&sid);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{LIMIT_RETRIES, should_retry, take_block};
    use serde_json::json;

    #[test]
    fn a_failed_rotation_is_retried_only_while_chats_wait() {
        let failed = json!({ "ok": false });
        assert!(should_retry(&failed, true, 0));
        assert!(!should_retry(&failed, false, 0), "no chat waits");
        assert!(!should_retry(&failed, true, LIMIT_RETRIES), "retries used up");
        assert!(!should_retry(&json!({ "ok": false, "superseded": true }), true, 0), "None cut in");
        assert!(!should_retry(&json!({ "ok": false, "stopped": true }), true, 0), "user stopped");
        assert!(should_retry(&serde_json::Value::Null, true, 0), "an error result is retried too");
    }

    #[test]
    fn a_chunk_split_inside_a_character_keeps_the_event() {
        // A chunk can end between the two bytes of `ñ`. Decoding the chunk on its own put U+FFFD
        // there, the block became invalid JSON and the limit it carried was dropped without a word.
        let event = "data: {\"t\":\"ñ\"}\n\n".as_bytes();
        // Ends right after the 0xC3 that opens `ñ`, i.e. between its two bytes.
        let split = event.iter().position(|b| *b == 0xC3).expect("ñ is there") + 1;
        let mut buffer = Vec::new();

        buffer.extend_from_slice(&event[..split]);
        assert!(take_block(&mut buffer).is_none(), "no terminator yet");

        buffer.extend_from_slice(&event[split..]);
        let block = take_block(&mut buffer).expect("the block is complete now");
        assert_eq!(block, "data: {\"t\":\"ñ\"}");
        assert!(take_block(&mut buffer).is_none(), "buffer drained");
    }

    #[test]
    fn retry_loop_runs_hundreds_of_waits_on_a_small_stack() {
        let handle = std::thread::Builder::new()
            .stack_size(256 * 1024)
            .spawn(|| {
                super::pending_insert("ses_retry_stack_test");
                let rt = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                    .unwrap();
                let mut count = 0usize;
                let decision = rt.block_on(super::run_turn_loop(
                    |_sid, _from| {
                        count += 1;
                        if count <= 600 {
                            super::RetryStep::RetryMs(1)
                        } else {
                            super::RetryStep::Proceed(None)
                        }
                    },
                    "ses_retry_stack_test".into(),
                    true,
                ));
                let _ = super::pending_take_all();
                assert_eq!(count, 601);
                assert!(matches!(decision, super::TurnDecision::Run(None)));
            })
            .unwrap();
        handle.join().unwrap();
    }
}