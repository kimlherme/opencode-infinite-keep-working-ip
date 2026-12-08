//! JS bindings for `infinite.ts`: generated from the signatures in `port.rs` by rust-anything.
//! Regenerate with `rust-anything refresh` after changing them.

use napi_derive::napi;

pub mod js;
pub mod port;
pub mod wire;

#[allow(unused_imports)]
use serde_json::Value;
pub mod utf16;

fn panic_message(payload: &(dyn std::any::Any + Send)) -> String {
    payload
        .downcast_ref::<&str>()
        .map(|s| (*s).to_string())
        .or_else(|| payload.downcast_ref::<String>().cloned())
        .unwrap_or_else(|| "unknown panic".into())
}

#[allow(dead_code)]
fn run<T>(f: impl FnOnce() -> Result<T, String>) -> napi::Result<T> {
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)) {
        Ok(result) => result.map_err(napi::Error::from_reason),
        Err(payload) => Err(napi::Error::from_reason(format!("Rust panic: {}", panic_message(&*payload)))),
    }
}


#[allow(dead_code)]
async fn run_async<T>(f: impl std::future::Future<Output = Result<T, String>>) -> napi::Result<T> {
    use futures::FutureExt as _;
    match std::panic::AssertUnwindSafe(f).catch_unwind().await {
        Ok(result) => result.map_err(napi::Error::from_reason),
        Err(payload) => Err(napi::Error::from_reason(format!("Rust panic: {}", panic_message(&*payload)))),
    }
}

/// `getOptions`.
#[napi(js_name = "getOptions")]
pub fn get_options() -> napi::Result<String> {
    run(move || {
        let out = port::get_options()?;
        crate::js::to_json(&out)
    })
}

/// `burnedExpired`.
#[napi(js_name = "burnedExpired")]
pub fn burned_expired(burned_at: f64, now: String) -> napi::Result<String> {
    run(move || {
        let now = crate::js::from_json(&now)?;
        let out = port::burned_expired(burned_at, now)?;
        crate::js::to_json(&out)
    })
}

/// `clearBurned`.
#[napi(js_name = "clearBurned")]
pub async fn clear_burned() -> napi::Result<String> {
    run_async(async move {
        let out = port::clear_burned().await?;
        crate::js::to_json(&out)
    })
    .await
}

/// `parseSocks`.
#[napi(js_name = "parseSocks")]
pub fn parse_socks(token: String) -> napi::Result<String> {
    run(move || {
        let out = port::parse_socks(token)?;
        crate::js::to_json(&out)
    })
}

/// `fetchList`.
#[napi(js_name = "fetchList")]
pub async fn fetch_list(url_str: String) -> napi::Result<String> {
    run_async(async move {
        let out = port::fetch_list(url_str).await?;
        crate::js::to_json(&out)
    })
    .await
}

/// `setOptions`.
#[napi(js_name = "setOptions")]
pub async fn set_options(next: String) -> napi::Result<String> {
    run_async(async move {
        let next = crate::js::from_json(&next)?;
        let out = port::set_options(next).await?;
        crate::js::to_json(&out)
    })
    .await
}

/// `getMode`.
#[napi(js_name = "getMode")]
pub fn get_mode() -> napi::Result<String> {
    run(move || {
        let out = port::get_mode()?;
        crate::js::to_json(&out)
    })
}

/// `setMode`.
#[napi(js_name = "setMode")]
pub async fn set_mode(next: String) -> napi::Result<String> {
    run_async(async move {
        let out = port::set_mode(next).await?;
        crate::js::to_json(&out)
    })
    .await
}

/// `proxyEnv`.
#[napi(js_name = "proxyEnv")]
pub fn proxy_env() -> napi::Result<String> {
    run(move || {
        let out = port::proxy_env()?;
        crate::js::to_json(&out)
    })
}

/// `serviceEnv`.
#[napi(js_name = "serviceEnv")]
pub fn service_env() -> napi::Result<String> {
    run(move || {
        let out = port::service_env()?;
        crate::js::to_json(&out)
    })
}

/// `prepareMode`.
#[napi(js_name = "prepareMode")]
pub async fn prepare_mode() -> napi::Result<String> {
    run_async(async move {
        let out = port::prepare_mode().await?;
        crate::js::to_json(&out)
    })
    .await
}

/// `rotate`.
#[napi(js_name = "rotate")]
pub async fn rotate(m: String) -> napi::Result<String> {
    run_async(async move {
        let out = port::rotate(m).await?;
        crate::js::to_json(&out)
    })
    .await
}

/// `applyMode`.
#[napi(js_name = "applyMode")]
pub async fn apply_mode(next: String) -> napi::Result<String> {
    run_async(async move {
        let out = port::apply_mode(next).await?;
        crate::js::to_json(&out)
    })
    .await
}

/// `leaveMode`.
#[napi(js_name = "leaveMode")]
pub async fn leave_mode(previous: String, next: String) -> napi::Result<String> {
    run_async(async move {
        let out = port::leave_mode(previous, next).await?;
        crate::js::to_json(&out)
    })
    .await
}

/// `shutdownChildren`.
#[napi(js_name = "shutdownChildren")]
pub fn shutdown_children() -> napi::Result<String> {
    run(move || {
        let out = port::shutdown_children()?;
        crate::js::to_json(&out)
    })
}

/// `checkIp`.
#[napi(js_name = "checkIp")]
pub async fn check_ip() -> napi::Result<String> {
    run_async(async move {
        let out = port::check_ip().await?;
        crate::js::to_json(&out)
    })
    .await
}

/// `lock`.
#[napi(js_name = "lock")]
pub fn lock(by: Option<String>, now: Option<f64>) -> napi::Result<String> {
    run(move || {
        let out = port::lock(by, now)?;
        crate::js::to_json(&out)
    })
}

/// `forceUnlock`.
#[napi(js_name = "forceUnlock")]
pub fn force_unlock(now: Option<f64>) -> napi::Result<String> {
    run(move || {
        let out = port::force_unlock(now)?;
        crate::js::to_json(&out)
    })
}

/// `lockHolder`.
#[napi(js_name = "lockHolder")]
pub fn lock_holder(now: Option<f64>) -> napi::Result<String> {
    run(move || {
        let out = port::lock_holder(now)?;
        crate::js::to_json(&out)
    })
}

/// `rotateOnly`.
#[napi(js_name = "rotateOnly")]
pub async fn rotate_only() -> napi::Result<String> {
    run_async(async move {
        let out = port::rotate_only().await?;
        crate::js::to_json(&out)
    })
    .await
}

/// `probeIp`.
#[napi(js_name = "probeIp")]
pub async fn probe_ip(command: Vec<String>, model: String) -> napi::Result<String> {
    run_async(async move {
        let model = crate::js::from_json(&model)?;
        let out = port::probe_ip(command, model).await?;
        Ok(out)
    })
    .await
}

/// `cleanupProbeSessions`.
#[napi(js_name = "cleanupProbeSessions")]
pub async fn cleanup_probe_sessions() -> napi::Result<f64> {
    run_async(async move {
        let out = port::cleanup_probe_sessions().await?;
        Ok(out)
    })
    .await
}

/// `autoConnect`.
#[napi(js_name = "autoConnect")]
pub async fn auto_connect() -> napi::Result<String> {
    run_async(async move {
        let out = port::auto_connect().await?;
        crate::js::to_json(&out)
    })
    .await
}

/// `switchMode`.
#[napi(js_name = "switchMode")]
pub async fn switch_mode(next: String) -> napi::Result<String> {
    run_async(async move {
        let out = port::switch_mode(next).await?;
        crate::js::to_json(&out)
    })
    .await
}

/// `cutToNone`.
#[napi(js_name = "cutToNone")]
pub async fn cut_to_none() -> napi::Result<String> {
    run_async(async move {
        let out = port::cut_to_none().await?;
        crate::js::to_json(&out)
    })
    .await
}

/// `routeInstalled`.
#[napi(js_name = "routeInstalled")]
pub async fn route_installed(mode: String) -> napi::Result<String> {
    run_async(async move {
        let out = port::route_installed(mode).await?;
        crate::js::to_json(&out)
    })
    .await
}

/// `setAutoRoute`.
#[napi(js_name = "setAutoRoute")]
pub fn set_auto_route(on: bool) -> napi::Result<String> {
    run(move || {
        let out = port::set_auto_route(on)?;
        crate::js::to_json(&out)
    })
}

/// `huntIp`.
#[napi(js_name = "huntIp")]
pub async fn hunt_ip(command: Vec<String>, force_probe: Option<bool>, model: Option<String>, time_str: Option<String>) -> napi::Result<String> {
    run_async(async move {
        let out = port::hunt_ip(command, force_probe, model, time_str).await?;
        crate::js::to_json(&out)
    })
    .await
}

/// `autoStatus`.
#[napi(js_name = "autoStatus")]
pub fn auto_status(text: String, done: Option<bool>, time_str: Option<String>) -> napi::Result<String> {
    run(move || {
        let out = port::auto_status(text, done, time_str)?;
        crate::js::to_json(&out)
    })
}

/// `limitRetry`.
#[napi(js_name = "limitRetry")]
pub fn limit_retry(block: String) -> napi::Result<String> {
    run(move || {
        let out = port::limit_retry(block)?;
        crate::js::to_json(&out)
    })
}

/// `limitSession`.
#[napi(js_name = "limitSession")]
pub fn limit_session(block: String) -> napi::Result<String> {
    run(move || {
        let out = port::limit_session(block)?;
        crate::js::to_json(&out)
    })
}

/// `isSessionBlocked`.
#[napi(js_name = "isSessionBlocked")]
pub fn is_session_blocked(session_id: String, from_stream: bool, now: Option<f64>) -> napi::Result<String> {
    run(move || {
        let out = port::is_session_blocked(session_id, from_stream, now)?;
        crate::js::to_json(&out)
    })
}

/// `sessionModel`.
#[napi(js_name = "sessionModel")]
pub async fn session_model(session_id: String) -> napi::Result<String> {
    run_async(async move {
        let out = port::session_model(session_id).await?;
        crate::js::to_json(&out)
    })
    .await
}

/// `findTrailingBarrenResumeId`.
#[napi(js_name = "findTrailingBarrenResumeId")]
pub fn find_trailing_barren_resume_id(msgs: String) -> napi::Result<napi::bindgen_prelude::Either<String, ()>> {
    run(move || {
        let msgs = crate::js::from_json(&msgs)?;
        let out = port::find_trailing_barren_resume_id(msgs)?;
        Ok(out.map_or(napi::bindgen_prelude::Either::B(()), napi::bindgen_prelude::Either::A))
    })
}

/// `resumeSession`.
#[napi(js_name = "resumeSession")]
pub async fn resume_session(session_id: String) -> napi::Result<String> {
    run_async(async move {
        let out = port::resume_session(session_id).await?;
        crate::js::to_json(&out)
    })
    .await
}

/// `decide`.
#[napi(js_name = "decide")]
pub fn decide(state: String) -> napi::Result<String> {
    run(move || {
        let state = crate::js::from_json(&state)?;
        let out = port::decide(state)?;
        crate::js::to_json(&out)
    })
}

/// `unlockEpoch`.
#[napi(js_name = "unlockEpoch")]
pub fn unlock_epoch(epoch: f64) -> napi::Result<String> {
    run(move || {
        let out = port::unlock_epoch(epoch)?;
        crate::js::to_json(&out)
    })
}

/// `setSidecar`.
#[napi(js_name = "setSidecar")]
pub fn set_sidecar(url: Option<String>, password: Option<String>) -> napi::Result<String> {
    run(move || {
        let out = port::set_sidecar(url, password)?;
        crate::js::to_json(&out)
    })
}

/// `knownIp`.
#[napi(js_name = "knownIp")]
pub fn known_ip() -> napi::Result<String> {
    run(move || {
        let out = port::known_ip()?;
        crate::js::to_json(&out)
    })
}

/// `diagnosticsLogs`.
#[napi(js_name = "diagnosticsLogs")]
pub fn diagnostics_logs() -> napi::Result<String> {
    run(move || {
        let out = port::diagnostics_logs()?;
        crate::js::to_json(&out)
    })
}

/// `cleanTrailingRetries`.
#[napi(js_name = "cleanTrailingRetries")]
pub async fn clean_trailing_retries(session_id: String) -> napi::Result<String> {
    run_async(async move {
        let out = port::clean_trailing_retries(session_id).await?;
        crate::js::to_json(&out)
    })
    .await
}

// ---- the binary wire ------------------------------------------------------------------------

type WireBuffers = (
    napi::bindgen_prelude::Uint8Array,
    napi::bindgen_prelude::Uint8Array,
    napi::bindgen_prelude::Uint32Array,
);

thread_local! {
    static WIRE: std::cell::RefCell<Option<WireBuffers>> = const { std::cell::RefCell::new(None) };
    static PENDING: std::cell::RefCell<Vec<u8>> = const { std::cell::RefCell::new(Vec::new()) };
    static SCRATCH: std::cell::RefCell<Vec<u8>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// Registers the argument, result and argument-length buffers `index.cjs` uses.
#[napi(js_name = "rustAnythingWireInit")]
pub fn rust_anything_wire_init(
    input: napi::bindgen_prelude::Uint8Array,
    output: napi::bindgen_prelude::Uint8Array,
    len: napi::bindgen_prelude::Uint32Array,
) {
    WIRE.with(|w| *w.borrow_mut() = Some((input, output, len)));
}

/// Copies a result that did not fit into the (now larger) result buffer.
#[napi(js_name = "rustAnythingWireFlush")]
pub fn rust_anything_wire_flush() -> f64 {
    let bytes = PENDING.with(|p| std::mem::take(&mut *p.borrow_mut()));
    WIRE.with(|w| {
        let mut w = w.borrow_mut();
        let Some((_, output, _)) = w.as_mut() else {
            return -1.0;
        };
        // SAFETY: the call is synchronous; JS does not touch `output` until it returns.
        let out = unsafe { output.as_mut() };
        let n = bytes.len().min(out.len());
        out[..n].copy_from_slice(&bytes[..n]);
        n as f64
    })
}

/// Reads the argument bytes (`wLen[0]` of them), runs `f`, and writes its result; a negative
/// return is the size of a result that did not fit, kept for `rustAnythingWireFlush`.
fn wire_io(f: impl FnOnce(&mut wire::Reader, &mut wire::Writer) -> Result<(), String>) -> napi::Result<f64> {
    WIRE.with(|cell| {
        let mut guard = cell.borrow_mut();
        let Some((input, output, len)) = guard.as_mut() else {
            return Err(napi::Error::from_reason("rust-anything: the wire buffers are not registered"));
        };
        let len = (len.first().copied().unwrap_or(0) as usize).min(input.len());
        let mut w = wire::Writer(SCRATCH.with(|s| std::mem::take(&mut *s.borrow_mut())));
        w.0.clear();
        let result = run(|| f(&mut wire::Reader::new(&input[..len]), &mut w));
        let keep = |w: wire::Writer| SCRATCH.with(|s| *s.borrow_mut() = w.0);
        match result {
            // A result of another shape than the TS type: JS runs the call through JSON.
            Err(e) if e.reason.starts_with(wire::MISMATCH) => {
                keep(w);
                return Ok(f64::NAN);
            }
            Err(e) => {
                keep(w);
                let mut m = wire::Writer::default();
                m.string16(&e.reason);
                // SAFETY: the call is synchronous; JS does not touch `output` until it returns.
                let out = unsafe { output.as_mut() };
                if m.0.len() > out.len() {
                    return Err(e);
                }
                out[..m.0.len()].copy_from_slice(&m.0);
                return Ok(f64::INFINITY);
            }
            Ok(()) => {}
        }
        // SAFETY: the call is synchronous; JS does not touch `output` until it returns.
        let out = unsafe { output.as_mut() };
        let n = w.0.len();
        if n > out.len() {
            PENDING.with(|p| *p.borrow_mut() = w.0);
            return Ok(-(n as f64));
        }
        out[..n].copy_from_slice(&w.0);
        keep(w);
        Ok(n as f64)
    })
}

static S_GET_OPTIONS_OUT: wire::Schema = wire::Schema::Obj(&[("auto", wire::Schema::Bool), ("country", wire::Schema::Str16), ("custom", wire::Schema::Str16), ("fast", wire::Schema::Bool), ("attempts", wire::Schema::Num), ("rotateUrl", wire::Schema::Str16), ("vpnLocations", wire::Schema::Str16), ("socks", wire::Schema::Str16), ("chain", wire::Schema::Str16), ("warpEngine", wire::Schema::Str16), ("burned", wire::Schema::Num)]);

/// `getOptions` over the binary wire.
#[napi(js_name = "getOptionsWire")]
pub fn get_options_wire() -> napi::Result<f64> {
    wire_io(|_r, w| {
        let out = &port::get_options()?;
        wire::write_value(w, out, &S_GET_OPTIONS_OUT)?;
        Ok(())
    })
}

static S_BURNED_EXPIRED_OUT: wire::Schema = wire::Schema::Dyn;

/// `burnedExpired` over the binary wire.
#[napi(js_name = "burnedExpiredWire")]
pub fn burned_expired_wire() -> napi::Result<f64> {
    wire_io(|r, w| {
        let burned_at: f64 = r.f64()?;
        let now: Option<Value> = wire::read_dyn_opt(r)?;
        let out = &port::burned_expired(burned_at, now)?;
        wire::write_value(w, out, &S_BURNED_EXPIRED_OUT)?;
        Ok(())
    })
}

static S_PARSE_SOCKS_OUT: wire::Schema = wire::Schema::OptJs(&wire::Schema::Obj(&[("host", wire::Schema::Str16), ("port", wire::Schema::Num), ("user", wire::Schema::OptJs(&wire::Schema::Str16)), ("pass", wire::Schema::OptJs(&wire::Schema::Str16))]));

/// `parseSocks` over the binary wire.
#[napi(js_name = "parseSocksWire")]
pub fn parse_socks_wire() -> napi::Result<f64> {
    wire_io(|r, w| {
        let token: String = r.string16()?;
        let out = &port::parse_socks(token)?;
        wire::write_value(w, out, &S_PARSE_SOCKS_OUT)?;
        Ok(())
    })
}

static S_GET_MODE_OUT: wire::Schema = wire::Schema::Dyn;

/// `getMode` over the binary wire.
#[napi(js_name = "getModeWire")]
pub fn get_mode_wire() -> napi::Result<f64> {
    wire_io(|_r, w| {
        let out = &port::get_mode()?;
        wire::write_value(w, out, &S_GET_MODE_OUT)?;
        Ok(())
    })
}

static S_PROXY_ENV_OUT: wire::Schema = wire::Schema::Map16(&wire::Schema::Str16);

/// `proxyEnv` over the binary wire.
#[napi(js_name = "proxyEnvWire")]
pub fn proxy_env_wire() -> napi::Result<f64> {
    wire_io(|_r, w| {
        let out = &port::proxy_env()?;
        wire::write_value(w, out, &S_PROXY_ENV_OUT)?;
        Ok(())
    })
}

static S_SERVICE_ENV_OUT: wire::Schema = wire::Schema::Map16(&wire::Schema::Str16);

/// `serviceEnv` over the binary wire.
#[napi(js_name = "serviceEnvWire")]
pub fn service_env_wire() -> napi::Result<f64> {
    wire_io(|_r, w| {
        let out = &port::service_env()?;
        wire::write_value(w, out, &S_SERVICE_ENV_OUT)?;
        Ok(())
    })
}

static S_LIMIT_RETRY_OUT: wire::Schema = wire::Schema::Dyn;

/// `limitRetry` over the binary wire.
#[napi(js_name = "limitRetryWire")]
pub fn limit_retry_wire() -> napi::Result<f64> {
    wire_io(|r, w| {
        let block: String = r.string16()?;
        let out = &port::limit_retry(block)?;
        wire::write_value(w, out, &S_LIMIT_RETRY_OUT)?;
        Ok(())
    })
}

static S_LIMIT_SESSION_OUT: wire::Schema = wire::Schema::Dyn;

/// `limitSession` over the binary wire.
#[napi(js_name = "limitSessionWire")]
pub fn limit_session_wire() -> napi::Result<f64> {
    wire_io(|r, w| {
        let block: String = r.string16()?;
        let out = &port::limit_session(block)?;
        wire::write_value(w, out, &S_LIMIT_SESSION_OUT)?;
        Ok(())
    })
}

static S_FIND_TRAILING_BARREN_RESUME_ID_0: wire::Schema = wire::Schema::List(&wire::Schema::Dyn);

/// `findTrailingBarrenResumeId` over the binary wire.
#[napi(js_name = "findTrailingBarrenResumeIdWire")]
pub fn find_trailing_barren_resume_id_wire() -> napi::Result<f64> {
    wire_io(|r, w| {
        let msgs: Vec<Value> = r.list(|r| wire::read_value(r, S_FIND_TRAILING_BARREN_RESUME_ID_0.inner()))?;
        let out = &port::find_trailing_barren_resume_id(msgs)?;
        match out { Some(x0) => { w.tag(1); w.string16(x0); } None => w.tag(0) }
        Ok(())
    })
}

static S_DECIDE_0: wire::Schema = wire::Schema::Dyn;
static S_DECIDE_OUT: wire::Schema = wire::Schema::Obj(&[("run", wire::Schema::Bool), ("pause", wire::Schema::OptJs(&wire::Schema::Bool)), ("retryMs", wire::Schema::OptJs(&wire::Schema::Num))]);

/// `agentsMdState`.
#[napi(js_name = "agentsMdState")]
pub fn agents_md_state() -> napi::Result<String> {
    run(move || {
        let out = port::agents_md_state()?;
        crate::js::to_json(&out)
    })
}

/// `agentsMdSetEnabled`.
#[napi(js_name = "agentsMdSetEnabled")]
pub fn agents_md_set_enabled(enabled: bool) -> napi::Result<String> {
    run(move || {
        let out = port::agents_md_set_enabled(enabled)?;
        crate::js::to_json(&out)
    })
}

/// `agentsMdSetContent`.
#[napi(js_name = "agentsMdSetContent")]
pub fn agents_md_set_content(content: String) -> napi::Result<String> {
    run(move || {
        let out = port::agents_md_set_content(content)?;
        crate::js::to_json(&out)
    })
}

/// `agentsMdReset`.
#[napi(js_name = "agentsMdReset")]
pub fn agents_md_reset() -> napi::Result<String> {
    run(move || {
        let out = port::agents_md_reset()?;
        crate::js::to_json(&out)
    })
}

/// `agentsMdSavePreset`.
#[napi(js_name = "agentsMdSavePreset")]
pub fn agents_md_save_preset(name: String, content: String) -> napi::Result<String> {
    run(move || {
        let out = port::agents_md_save_preset(name, content)?;
        crate::js::to_json(&out)
    })
}

/// `agentsMdDeletePreset`.
#[napi(js_name = "agentsMdDeletePreset")]
pub fn agents_md_delete_preset(id: String) -> napi::Result<String> {
    run(move || {
        let out = port::agents_md_delete_preset(id)?;
        crate::js::to_json(&out)
    })
}

/// `agentsMdSelectPreset`.
#[napi(js_name = "agentsMdSelectPreset")]
pub fn agents_md_select_preset(id: String) -> napi::Result<String> {
    run(move || {
        let out = port::agents_md_select_preset(id)?;
        crate::js::to_json(&out)
    })
}

/// `decide` over the binary wire.
#[napi(js_name = "decideWire")]
pub fn decide_wire() -> napi::Result<f64> {
    wire_io(|r, w| {
        let state: Value = wire::read_value(r, &S_DECIDE_0)?;
        let out = &port::decide(state)?;
        wire::write_value(w, out, &S_DECIDE_OUT)?;
        Ok(())
    })
}
