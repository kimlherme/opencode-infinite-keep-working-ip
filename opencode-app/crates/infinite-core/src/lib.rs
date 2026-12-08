//! Shared pure-Rust OpenCode Infinite core engine.
//! Used by both Electron N-API bridges (`infinite-rs`, `tokens-rs`, ...) and `opencode-rune`.

#![forbid(unsafe_code)]
#![allow(dead_code, unused_imports)]

pub mod deepai_machine;
pub mod dictate;
pub mod engine;
pub mod host;
pub mod agents_md;
pub mod install;
pub mod js_shim;
pub mod providers;
pub mod vpn_clients;
pub mod warp_direct;
pub mod watch;
pub mod wireguard_conf;

pub use infinite_tokens as tokens;
