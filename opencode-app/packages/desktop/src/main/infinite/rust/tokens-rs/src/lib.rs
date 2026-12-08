//! JS bindings for `tokens.ts`: generated from the signatures in `port.rs` by rust-anything.
//! Regenerate with `rust-anything refresh` after changing them.

use napi_derive::napi;

pub mod js;
pub mod port;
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


/// `emptyTokenCounts`.
#[napi(js_name = "emptyTokenCounts")]
pub fn empty_token_counts() -> napi::Result<String> {
    run(move || {
        let out = port::empty_token_counts()?;
        crate::js::to_json(&out)
    })
}

/// `normalizeTokenCounts`.
#[napi(js_name = "normalizeTokenCounts")]
pub fn normalize_token_counts(raw: String) -> napi::Result<String> {
    run(move || {
        let raw = crate::js::from_json(&raw)?;
        let out = port::normalize_token_counts(raw)?;
        crate::js::to_json(&out)
    })
}

/// `cloneTokenCounts`.
#[napi(js_name = "cloneTokenCounts")]
pub fn clone_token_counts(counts: String) -> napi::Result<String> {
    run(move || {
        let counts = crate::js::from_json(&counts)?;
        let out = port::clone_token_counts(counts)?;
        crate::js::to_json(&out)
    })
}

/// `deltaTokenCounts`.
#[napi(js_name = "deltaTokenCounts")]
pub fn delta_token_counts(prev: String, next: String) -> napi::Result<String> {
    run(move || {
        let prev = crate::js::from_json(&prev)?;
        let next = crate::js::from_json(&next)?;
        let out = port::delta_token_counts(prev, next)?;
        crate::js::to_json(&out)
    })
}

/// `parseSseUsage`.
#[napi(js_name = "parseSseUsage")]
pub fn parse_sse_usage(block: String) -> napi::Result<String> {
    run(move || {
        let out = port::parse_sse_usage(block)?;
        crate::js::to_json(&out)
    })
}

/// `trackerCreate`.
#[napi(js_name = "trackerCreate")]
pub fn tracker_create() -> napi::Result<f64> {
    run(move || {
        let out = port::tracker_create()?;
        Ok(out)
    })
}

/// `trackerReconcile`.
#[napi(js_name = "trackerReconcile")]
pub fn tracker_reconcile(id: f64, store_file: String, db_file: Option<String>) -> napi::Result<bool> {
    run(move || {
        let out = port::tracker_reconcile(id, store_file, db_file)?;
        Ok(out)
    })
}

/// `trackerRecordUsage`.
#[napi(js_name = "trackerRecordUsage")]
pub fn tracker_record_usage(id: f64, store_file: String, db_file: Option<String>, session_id: String, raw_tokens: String, ip: String) -> napi::Result<String> {
    run(move || {
        let raw_tokens = crate::js::from_json(&raw_tokens)?;
        let out = port::tracker_record_usage(id, store_file, db_file, session_id, raw_tokens, ip)?;
        crate::js::to_json(&out)
    })
}

/// `trackerGetStats`.
#[napi(js_name = "trackerGetStats")]
pub fn tracker_get_stats(id: f64, store_file: String, db_file: Option<String>, ip: String) -> napi::Result<String> {
    run(move || {
        let out = port::tracker_get_stats(id, store_file, db_file, ip)?;
        crate::js::to_json(&out)
    })
}

/// `trackerFlush`.
#[napi(js_name = "trackerFlush")]
pub fn tracker_flush(id: f64, store_file: String) -> napi::Result<String> {
    run(move || {
        let out = port::tracker_flush(id, store_file)?;
        crate::js::to_json(&out)
    })
}
