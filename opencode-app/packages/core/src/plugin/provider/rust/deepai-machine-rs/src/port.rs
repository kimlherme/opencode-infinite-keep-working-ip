//! Thin N-API adapter for `infinite-core::deepai_machine` (shared with Rune).

#![forbid(unsafe_code)]

use serde_json::Value;

pub fn headers() -> Result<Value, String> {
    infinite_core::deepai_machine::headers()
}

pub fn rotate() -> Result<Value, String> {
    infinite_core::deepai_machine::rotate()
}
