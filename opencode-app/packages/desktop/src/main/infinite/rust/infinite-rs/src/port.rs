//! Thin N-API adapter for `infinite-core::engine` (shared with Rune).

#![forbid(unsafe_code)]

use serde_json::Value;

pub fn get_options() -> Result<Value, String> {
    infinite_core::engine::get_options()
}

pub fn burned_expired(burned_at: f64, now: Option<Value>) -> Result<Value, String> {
    infinite_core::engine::burned_expired(burned_at, now)
}

pub async fn clear_burned() -> Result<Value, String> {
    infinite_core::engine::clear_burned().await
}

pub fn parse_socks(token: String) -> Result<Value, String> {
    infinite_core::engine::parse_socks(token)
}

pub async fn fetch_list(url_str: String) -> Result<Value, String> {
    infinite_core::engine::fetch_list(url_str).await
}

pub async fn set_options(next: Value) -> Result<Value, String> {
    infinite_core::engine::set_options(next).await
}

pub fn get_mode() -> Result<Value, String> {
    infinite_core::engine::get_mode()
}

pub async fn set_mode(next: String) -> Result<Value, String> {
    infinite_core::engine::set_mode(next).await
}

pub fn proxy_env() -> Result<Value, String> {
    infinite_core::engine::proxy_env()
}

pub fn service_env() -> Result<Value, String> {
    infinite_core::engine::service_env()
}

pub async fn prepare_mode() -> Result<Value, String> {
    infinite_core::engine::prepare_mode().await
}

pub async fn rotate(m: String) -> Result<Value, String> {
    infinite_core::engine::rotate(m).await
}

pub async fn apply_mode(next: String) -> Result<Value, String> {
    infinite_core::engine::apply_mode(next).await
}

pub async fn leave_mode(previous: String, next: String) -> Result<Value, String> {
    infinite_core::engine::leave_mode(previous, next).await
}

pub fn shutdown_children() -> Result<Value, String> {
    infinite_core::engine::shutdown_children()
}

pub async fn check_ip() -> Result<Value, String> {
    infinite_core::engine::check_ip().await
}

pub fn lock(by: Option<String>, now: Option<f64>) -> Result<Value, String> {
    infinite_core::engine::lock(by, now)
}

pub fn force_unlock(now: Option<f64>) -> Result<Value, String> {
    infinite_core::engine::force_unlock(now)
}

pub fn lock_holder(now: Option<f64>) -> Result<Value, String> {
    infinite_core::engine::lock_holder(now)
}

pub async fn rotate_only() -> Result<Value, String> {
    infinite_core::engine::rotate_only().await
}

pub async fn probe_ip(command: Vec<String>, model: Option<Value>) -> Result<String, String> {
    infinite_core::engine::probe_ip(command, model).await
}

pub async fn cleanup_probe_sessions() -> Result<f64, String> {
    infinite_core::engine::cleanup_probe_sessions().await
}

pub async fn auto_connect() -> Result<Value, String> {
    infinite_core::engine::auto_connect().await
}

pub async fn switch_mode(next: String) -> Result<Value, String> {
    infinite_core::engine::switch_mode(next).await
}

pub async fn cut_to_none() -> Result<Value, String> {
    infinite_core::engine::cut_to_none().await
}

/// The engine's own check that a route's program is on this computer, as Rune's Status uses it.
pub async fn route_installed(mode: String) -> Result<Value, String> {
    match mode.as_str() {
        "PSIPHON" => Ok(Value::Bool(infinite_core::engine::psiphon_installed())),
        "LANTERN" => Ok(Value::Bool(infinite_core::engine::lantern_installed())),
        _ => infinite_core::vpn_clients::installed(mode).await,
    }
}

pub fn set_auto_route(on: bool) -> Result<Value, String> {
    infinite_core::engine::set_auto_route(on)
}

pub async fn hunt_ip(
    command: Vec<String>,
    force_probe: Option<bool>,
    model: Option<String>,
    time_str: Option<String>,
) -> Result<Value, String> {
    infinite_core::engine::hunt_ip(command, force_probe, model, time_str).await
}

pub fn auto_status(
    text: String,
    done: Option<bool>,
    time_str: Option<String>,
) -> Result<Value, String> {
    infinite_core::engine::auto_status(text, done, time_str)
}

pub fn limit_retry(block: String) -> Result<Value, String> {
    infinite_core::engine::limit_retry(block)
}

pub fn limit_session(block: String) -> Result<Value, String> {
    infinite_core::engine::limit_session(block)
}

pub fn is_session_blocked(
    session_id: String,
    from_stream: bool,
    now: Option<f64>,
) -> Result<Value, String> {
    infinite_core::engine::is_session_blocked(session_id, from_stream, now)
}

pub async fn session_model(session_id: String) -> Result<Value, String> {
    infinite_core::engine::session_model(session_id).await
}

pub fn find_trailing_barren_resume_id(msgs: Vec<Value>) -> Result<Option<String>, String> {
    infinite_core::engine::find_trailing_barren_resume_id(msgs)
}

pub async fn resume_session(session_id: String) -> Result<Value, String> {
    infinite_core::engine::resume_session(session_id).await
}

pub fn decide(state: Value) -> Result<Value, String> {
    infinite_core::engine::decide(state)
}

pub fn unlock_epoch(epoch: f64) -> Result<Value, String> {
    infinite_core::engine::unlock_epoch(epoch)
}

pub fn set_sidecar(url: Option<String>, password: Option<String>) -> Result<Value, String> {
    infinite_core::engine::set_sidecar(url, password)
}

pub fn known_ip() -> Result<Value, String> {
    infinite_core::engine::known_ip()
}

pub fn diagnostics_logs() -> Result<Value, String> {
    infinite_core::engine::diagnostics_logs()
}

pub async fn clean_trailing_retries(session_id: String) -> Result<Value, String> {
    infinite_core::engine::clean_trailing_retries(session_id).await
}

pub fn agents_md_state() -> Result<Value, String> {
    Ok(infinite_core::agents_md::state())
}

pub fn agents_md_set_enabled(enabled: bool) -> Result<Value, String> {
    infinite_core::agents_md::set_enabled(enabled)?;
    Ok(infinite_core::agents_md::state())
}

pub fn agents_md_set_content(content: String) -> Result<Value, String> {
    infinite_core::agents_md::set_content(&content)?;
    Ok(infinite_core::agents_md::state())
}

pub fn agents_md_reset() -> Result<Value, String> {
    infinite_core::agents_md::reset_content()?;
    Ok(infinite_core::agents_md::state())
}

pub fn agents_md_save_preset(name: String, content: String) -> Result<Value, String> {
    infinite_core::agents_md::save_preset(&name, &content)?;
    Ok(infinite_core::agents_md::state())
}

pub fn agents_md_delete_preset(id: String) -> Result<Value, String> {
    infinite_core::agents_md::delete_preset(&id)?;
    Ok(infinite_core::agents_md::state())
}

pub fn agents_md_select_preset(id: String) -> Result<Value, String> {
    let content = infinite_core::agents_md::preset_content(&id)
        .ok_or_else(|| "preset not found".to_string())?;
    infinite_core::agents_md::set_content(&content)?;
    Ok(infinite_core::agents_md::state())
}
