//! Thin N-API adapter for `infinite-core::vpn_clients` (shared with Rune).

#![forbid(unsafe_code)]

use serde_json::Value;

pub fn client_name(client: String) -> Result<Value, String> {
    infinite_core::vpn_clients::client_name(client)
}

pub async fn installed(client: String) -> Result<Value, String> {
    infinite_core::vpn_clients::installed(client).await
}

pub fn pick_location(
    client: String,
    locations: Vec<String>,
    current: Option<String>,
) -> Result<Option<String>, String> {
    infinite_core::vpn_clients::pick_location(client, locations, current)
}

pub async fn connect_client(client: String, location: Option<String>) -> Result<Value, String> {
    infinite_core::vpn_clients::connect_client(client, location).await
}

pub async fn disconnect_client(client: String) -> Result<Value, String> {
    infinite_core::vpn_clients::disconnect_client(client).await
}
