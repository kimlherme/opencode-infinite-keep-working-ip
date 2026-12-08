//! Thin N-API adapter for `infinite-core::wireguard_conf` (shared with Rune).

#![forbid(unsafe_code)]

use serde_json::Value;

pub fn parse_wire_guard_conf(text: String) -> Result<Value, String> {
    infinite_core::wireguard_conf::parse_wire_guard_conf(text)
}
