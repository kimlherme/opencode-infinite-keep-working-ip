//! Thin N-API adapter for `infinite-core::install` (shared with Rune).

#![forbid(unsafe_code)]

use serde_json::Value;

pub async fn installed(tool: String) -> Result<Value, String> {
    infinite_core::install::installed(tool).await
}

pub async fn plan(tool: String) -> Result<Value, String> {
    infinite_core::install::plan(tool).await
}

pub async fn install(tool: String, confirmed: Value) -> Result<Value, String> {
    infinite_core::install::install(tool, confirmed).await
}
