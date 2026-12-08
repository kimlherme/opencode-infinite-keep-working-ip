//! JS bindings for `install.ts`: generated from the signatures in `port.rs` by rust-anything.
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
        Err(payload) => Err(napi::Error::from_reason(format!(
            "Rust panic: {}",
            panic_message(&*payload)
        ))),
    }
}

#[allow(dead_code)]
async fn run_async<T>(f: impl std::future::Future<Output = Result<T, String>>) -> napi::Result<T> {
    use futures::FutureExt as _;
    match std::panic::AssertUnwindSafe(f).catch_unwind().await {
        Ok(result) => result.map_err(napi::Error::from_reason),
        Err(payload) => Err(napi::Error::from_reason(format!(
            "Rust panic: {}",
            panic_message(&*payload)
        ))),
    }
}

/// `installed`.
#[napi(js_name = "installed")]
pub async fn installed(tool: String) -> napi::Result<String> {
    run_async(async move {
        let out = port::installed(tool).await?;
        crate::js::to_json(&out)
    })
    .await
}

/// `plan`.
#[napi(js_name = "plan")]
pub async fn plan(tool: String) -> napi::Result<String> {
    run_async(async move {
        let out = port::plan(tool).await?;
        crate::js::to_json(&out)
    })
    .await
}

/// `install`.
#[napi(js_name = "install")]
pub async fn install(tool: String, confirmed: String) -> napi::Result<String> {
    run_async(async move {
        let confirmed = crate::js::from_json(&confirmed)?;
        let out = port::install(tool, confirmed).await?;
        crate::js::to_json(&out)
    })
    .await
}
