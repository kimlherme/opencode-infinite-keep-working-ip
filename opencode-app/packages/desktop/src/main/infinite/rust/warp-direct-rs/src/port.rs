//! Thin N-API adapter for `infinite-core::warp_direct` (shared with Rune).

#![forbid(unsafe_code)]

use serde_json::Value;

pub fn tunnel_path() -> Result<Value, String> {
    infinite_core::warp_direct::tunnel_path()
}

pub fn available() -> Result<Value, String> {
    infinite_core::warp_direct::available()
}

pub fn port_of(value: f64) -> Result<Value, String> {
    infinite_core::warp_direct::port_of(value)
}

pub async fn register() -> Result<Value, String> {
    infinite_core::warp_direct::register().await
}

pub fn config(profile: Value, port: f64) -> Result<Value, String> {
    infinite_core::warp_direct::config(profile, port)
}

pub fn forget() -> Result<Value, String> {
    infinite_core::warp_direct::forget()
}

pub fn profile() -> Result<Value, String> {
    infinite_core::warp_direct::profile()
}

pub async fn stop() -> Result<Value, String> {
    infinite_core::warp_direct::stop().await
}

pub async fn start(port: f64) -> Result<Value, String> {
    infinite_core::warp_direct::start(port).await
}

pub async fn rotate(port: f64) -> Result<Value, String> {
    infinite_core::warp_direct::rotate(port).await
}
