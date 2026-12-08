//! Thin N-API adapter for `infinite-core::providers` (shared with Rune).

#![forbid(unsafe_code)]

use serde_json::Value;

pub async fn ensure_providers() -> Result<Value, String> {
    infinite_core::providers::ensure_providers().await
}

pub async fn provider_status() -> Result<Value, String> {
    infinite_core::providers::provider_status().await
}
