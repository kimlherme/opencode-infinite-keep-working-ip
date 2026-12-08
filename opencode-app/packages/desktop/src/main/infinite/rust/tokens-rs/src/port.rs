//! Thin N-API adapter for `crates/infinite-tokens` (shared with Rune).

#![forbid(unsafe_code)]

use crate::js;
use serde_json::Value;

pub fn empty_token_counts() -> Result<Value, String> {
    infinite_tokens::empty_token_counts()
}

pub fn normalize_token_counts(raw: Option<Value>) -> Result<Value, String> {
    infinite_tokens::normalize_token_counts(raw)
}

pub fn clone_token_counts(counts: Option<Value>) -> Result<Value, String> {
    infinite_tokens::clone_token_counts(counts)
}

pub fn delta_token_counts(prev: Option<Value>, next: Value) -> Result<Value, String> {
    infinite_tokens::delta_token_counts(prev, next)
}

pub fn parse_sse_usage(block: String) -> Result<Value, String> {
    let v = infinite_tokens::parse_sse_usage(block)?;
    Ok(if v.is_null() { js::undefined() } else { v })
}

pub fn tracker_create() -> Result<f64, String> {
    infinite_tokens::tracker_create()
}

pub fn tracker_reconcile(id: f64, store_file: String, db_file: Option<String>) -> Result<bool, String> {
    infinite_tokens::tracker_reconcile(id, store_file, db_file)
}

pub fn tracker_record_usage(
    id: f64,
    store_file: String,
    db_file: Option<String>,
    session_id: String,
    raw_tokens: Value,
    ip: String,
) -> Result<Value, String> {
    infinite_tokens::tracker_record_usage(id, store_file, db_file, session_id, raw_tokens, ip)
}

pub fn tracker_get_stats(
    id: f64,
    store_file: String,
    db_file: Option<String>,
    ip: String,
) -> Result<Value, String> {
    infinite_tokens::tracker_get_stats(id, store_file, db_file, ip)
}

pub fn tracker_flush(id: f64, store_file: String) -> Result<Value, String> {
    infinite_tokens::tracker_flush(id, store_file)?;
    Ok(js::undefined())
}
