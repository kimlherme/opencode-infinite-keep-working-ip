//! Thin N-API adapter for `infinite-core::dictate` (shared with Rune).

#![forbid(unsafe_code)]

use serde_json::Value;

pub fn voice_typing() -> Result<Value, String> {
    infinite_core::dictate::voice_typing()
}
