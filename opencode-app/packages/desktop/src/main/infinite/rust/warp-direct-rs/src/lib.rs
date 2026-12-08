//! JS bindings for `warp-direct.ts`: generated from the signatures in `port.rs` by rust-anything.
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

/// `tunnelPath`.
#[napi(js_name = "tunnelPath")]
pub fn tunnel_path() -> napi::Result<String> {
    run(move || {
        let out = port::tunnel_path()?;
        crate::js::to_json(&out)
    })
}

/// `available`.
#[napi(js_name = "available")]
pub fn available() -> napi::Result<String> {
    run(move || {
        let out = port::available()?;
        crate::js::to_json(&out)
    })
}

/// `portOf`.
#[napi(js_name = "portOf")]
pub fn port_of(value: f64) -> napi::Result<String> {
    run(move || {
        let out = port::port_of(value)?;
        crate::js::to_json(&out)
    })
}

/// `register`.
#[napi(js_name = "register")]
pub async fn register() -> napi::Result<String> {
    run_async(async move {
        let out = port::register().await?;
        crate::js::to_json(&out)
    })
    .await
}

/// `config`.
#[napi(js_name = "config")]
pub fn config(profile: String, port: f64) -> napi::Result<String> {
    run(move || {
        let profile = crate::js::from_json(&profile)?;
        let out = port::config(profile, port)?;
        crate::js::to_json(&out)
    })
}

/// `forget`.
#[napi(js_name = "forget")]
pub fn forget() -> napi::Result<String> {
    run(move || {
        let out = port::forget()?;
        crate::js::to_json(&out)
    })
}

/// `profile`.
#[napi(js_name = "profile")]
pub fn profile() -> napi::Result<String> {
    run(move || {
        let out = port::profile()?;
        crate::js::to_json(&out)
    })
}

/// `stop`.
#[napi(js_name = "stop")]
pub async fn stop() -> napi::Result<String> {
    run_async(async move {
        let out = port::stop().await?;
        crate::js::to_json(&out)
    })
    .await
}

/// `start`.
#[napi(js_name = "start")]
pub async fn start(port: f64) -> napi::Result<String> {
    run_async(async move {
        let out = port::start(port).await?;
        crate::js::to_json(&out)
    })
    .await
}

/// `rotate`.
#[napi(js_name = "rotate")]
pub async fn rotate(port: f64) -> napi::Result<String> {
    run_async(async move {
        let out = port::rotate(port).await?;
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

static S_TUNNEL_PATH_OUT: wire::Schema = wire::Schema::Dyn;

/// `tunnelPath` over the binary wire.
#[napi(js_name = "tunnelPathWire")]
pub fn tunnel_path_wire() -> napi::Result<f64> {
    wire_io(|_r, w| {
        let out = &port::tunnel_path()?;
        wire::write_value(w, out, &S_TUNNEL_PATH_OUT)?;
        Ok(())
    })
}

static S_AVAILABLE_OUT: wire::Schema = wire::Schema::Dyn;

/// `available` over the binary wire.
#[napi(js_name = "availableWire")]
pub fn available_wire() -> napi::Result<f64> {
    wire_io(|_r, w| {
        let out = &port::available()?;
        wire::write_value(w, out, &S_AVAILABLE_OUT)?;
        Ok(())
    })
}

static S_PORT_OF_OUT: wire::Schema = wire::Schema::Dyn;

/// `portOf` over the binary wire.
#[napi(js_name = "portOfWire")]
pub fn port_of_wire() -> napi::Result<f64> {
    wire_io(|r, w| {
        let value: f64 = r.f64()?;
        let out = &port::port_of(value)?;
        wire::write_value(w, out, &S_PORT_OF_OUT)?;
        Ok(())
    })
}

static S_CONFIG_0: wire::Schema = wire::Schema::Dyn;
static S_CONFIG_OUT: wire::Schema = wire::Schema::Dyn;

/// `config` over the binary wire.
#[napi(js_name = "configWire")]
pub fn config_wire() -> napi::Result<f64> {
    wire_io(|r, w| {
        let profile: Value = wire::read_value(r, &S_CONFIG_0)?;
        let port: f64 = r.f64()?;
        let out = &port::config(profile, port)?;
        wire::write_value(w, out, &S_CONFIG_OUT)?;
        Ok(())
    })
}

static S_FORGET_OUT: wire::Schema = wire::Schema::Dyn;

/// `forget` over the binary wire.
#[napi(js_name = "forgetWire")]
pub fn forget_wire() -> napi::Result<f64> {
    wire_io(|_r, w| {
        let out = &port::forget()?;
        wire::write_value(w, out, &S_FORGET_OUT)?;
        Ok(())
    })
}

static S_PROFILE_OUT: wire::Schema = wire::Schema::Dyn;

/// `profile` over the binary wire.
#[napi(js_name = "profileWire")]
pub fn profile_wire() -> napi::Result<f64> {
    wire_io(|_r, w| {
        let out = &port::profile()?;
        wire::write_value(w, out, &S_PROFILE_OUT)?;
        Ok(())
    })
}
