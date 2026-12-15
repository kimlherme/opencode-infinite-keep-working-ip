#![forbid(unsafe_code)]

use super::net::{drop_gate_tunnels, percent_encode_component, sidecar_client};
use super::tor_proxy::refill_pool_if_proxy;
use super::warp::{new_warp_registration, run_warp, warp_direct_stop};
use super::{
    apply_mode, attempt_label, auto_status, cancellable_sleep, cut_after,
    emit_rotate_progress, find_trailing_barren_resume_id, get_mode, is_burned, is_cancelled,
    load_saved, now_ms, pinned, probe_model, proxy_env, remember_result, rotate_cancellable, st,
    superseded, switch_ticket, touch_lock,
};
use base64::{Engine, engine::general_purpose::STANDARD};
use futures::stream::{FuturesUnordered, StreamExt};
use serde_json::Value;
use std::collections::HashMap;
use std::path::PathBuf;
use std::process::Stdio;
use std::time::Duration;

fn is_probe_limit(msg: &str) -> bool {
    let lower = msg.to_ascii_lowercase();
    lower.contains("free usage limit")
        || lower.contains("rate limit")
        || lower.contains("too many requests")
}

fn is_transport_retry(msg: &str) -> bool {
    let lower = msg.to_ascii_lowercase();
    lower.contains("econnreset")
        || lower.contains("econnrefused")
        || lower.contains("network error")
}

pub(super) fn mode_label(m: &str) -> &str {
    match m {
        "WARP" => "WARP",
        "TOR" => "Tor",
        "PROXY" => "Proxy",
        "SOCKS" => "SOCKS5",
        "MULLVAD" => "Mullvad",
        "WINDSCRIBE" => "Windscribe",
        "PSIPHON" => "Psiphon",
        "LANTERN" => "Lantern",
        "URNETWORK" => "URnetwork",
        _ => m,
    }
}

/// Every probe session carries one of these two markers, and nothing else in the app does. A probe
/// that dies before its own delete (a crash, a killed process) is found by the next cleanup pass,
/// so a test session never outlives the check it was made for.
const PROBE_TITLE: &str = "IP probe";
const PROBE_ID_PREFIX: &str = "ses_probe";

fn is_probe_session(id: &str, title: Option<&str>) -> bool {
    id.starts_with(PROBE_ID_PREFIX) || title == Some(PROBE_TITLE)
}

/// A session id in the shape the server makes (`ses_` + 26 base62), with the `probe` marker.
fn probe_session_id() -> String {
    const ALPHABET: &[u8] = b"0123456789abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ";
    let mut id = String::from(PROBE_ID_PREFIX);
    while id.len() < 30 {
        id.push(ALPHABET[(pinned::next_u32() as usize) % ALPHABET.len()] as char);
    }
    id
}

/// Deletes a probe session through the CLI, for the path that has no sidecar to call.
async fn delete_session_cli(command: &[String], id: &str) -> bool {
    let Some(first) = command.first().cloned() else {
        return false;
    };
    let mut args: Vec<String> = command.iter().skip(1).cloned().collect();
    args.extend(["session".into(), "delete".into(), id.to_string()]);
    tokio::task::spawn_blocking(move || {
        let mut cmd = std::process::Command::new(first);
        cmd.args(&args).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
        #[cfg(target_os = "windows")]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x0800_0000);
        }
        let Ok(mut child) = cmd.spawn() else {
            return false;
        };
        let deadline = std::time::Instant::now() + Duration::from_secs(20);
        loop {
            match child.try_wait() {
                Ok(Some(status)) => return status.success(),
                Ok(None) if std::time::Instant::now() < deadline => {
                    std::thread::sleep(Duration::from_millis(50));
                }
                _ => {
                    let _ = child.kill();
                    let _ = child.wait();
                    return false;
                }
            }
        }
    })
    .await
    .unwrap_or(false)
}

pub(super) async fn probe_ip_impl(
    command: Vec<String>,
    model: Option<Value>,
    cancel_at: Option<u64>,
) -> Result<String, String> {
    if is_cancelled(cancel_at) {
        return Ok("stopped".into());
    }
    // The caller's model wins (a hunt names one), then the setting, then the built-in default.
    let setting = probe_model();
    let m = model
        .as_ref()
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
        .unwrap_or(setting.as_str());
    let sidecar = st()
        .lock()
        .ok()
        .map(|g| (g.sidecar_url.clone(), g.sidecar_password.clone()))
        .unwrap_or((None, None));

    let (Some(base), pass) = sidecar else {
        return probe_cli(command, m, cancel_at).await;
    };

    let client = sidecar_client(15)?;
    let auth = pass.map(|p| format!("Basic {}", STANDARD.encode(format!("opencode:{p}"))));
    let mut parts = m.splitn(2, '/');
    let model_obj = match (parts.next(), parts.next()) {
        (Some(pid), Some(mid)) if !pid.is_empty() && !mid.is_empty() => {
            serde_json::json!({ "providerID": pid, "id": mid, "variant": "default" })
        }
        _ => Value::Null,
    };

    let mut create_req = client
        .post(format!("{base}/api/session"))
        .json(&serde_json::json!({
            "title": PROBE_TITLE,
            "model": if model_obj.is_null() { Value::Null } else { model_obj },
        }));
    if let Some(a) = &auth {
        create_req = create_req.header("Authorization", a);
    }
    let Ok(created_res) = create_req.send().await else {
        return Ok("failed".into());
    };
    if !created_res.status().is_success() {
        return Ok("failed".into());
    }
    let created_body: Value = created_res.json().await.unwrap_or(Value::Null);
    let Some(id) = created_body["data"]["id"].as_str().map(ToOwned::to_owned) else {
        return Ok("failed".into());
    };
    if let Ok(mut g) = st().lock() {
        g.probing.insert(id.clone());
    }
    let enc_id = percent_encode_component(&id);

    let outcome: String = async {
        let mut sent_req = client
            .post(format!("{base}/api/session/{enc_id}/prompt"))
            .json(&serde_json::json!({ "text": "Reply with exactly the word: pong" }));
        if let Some(a) = &auth {
            sent_req = sent_req.header("Authorization", a);
        }
        let Ok(sent_res) = sent_req.send().await else {
            return "failed".to_string();
        };
        if !sent_res.status().is_success() {
            return "failed".to_string();
        }
        for _ in 0..80 {
            if cancellable_sleep(Duration::from_millis(500), cancel_at).await {
                return "stopped".to_string();
            }
            let mut msg_req = client.get(format!("{base}/api/session/{enc_id}/message"));
            if let Some(a) = &auth {
                msg_req = msg_req.header("Authorization", a);
            }
            let Ok(msg_res) = msg_req.send().await else {
                continue;
            };
            if !msg_res.status().is_success() {
                continue;
            }
            let body: Value = msg_res.json().await.unwrap_or(Value::Null);
            let Some(list) = body["data"].as_array() else {
                continue;
            };
            let errors: Vec<&Value> = list
                .iter()
                .filter_map(|item| item.get("error").filter(|e| e.is_object()))
                .collect();
            if errors.iter().any(|e| {
                let t = e["type"].as_str().unwrap_or("");
                let msg = e["message"].as_str().unwrap_or("");
                t.contains("free-limit") || is_probe_limit(msg)
            }) {
                return "limit".to_string();
            }
            if errors.iter().any(|e| {
                let t = e["type"].as_str().unwrap_or("");
                let msg = e["message"].as_str().unwrap_or("");
                t.contains("transport") || is_transport_retry(msg)
            }) {
                return "retry".to_string();
            }
            if !errors.is_empty() {
                return "failed".to_string();
            }
            let mut text_parts = Vec::new();
            for item in list {
                if let Some(contents) = item["content"].as_array() {
                    for part in contents {
                        if part["type"].as_str() == Some("text")
                            && let Some(t) = part["text"].as_str()
                            && !t.trim().is_empty()
                        {
                            text_parts.push(t.trim());
                        }
                    }
                }
            }
            if text_parts.join(" ").to_ascii_lowercase().contains("pong") {
                return "ok".to_string();
            }
        }
        "failed".to_string()
    }
    .await;

    // Let the run settle before the session is deleted: deleting it mid-drain is what left the
    // client asking /inbox, /permission and /form for a session that no longer existed (the 404s).
    if outcome != "stopped" {
        let _ = cancellable_sleep(Duration::from_millis(800), cancel_at).await;
    }
    // A probe is thrown away, never kept: three tries, then the next cleanup pass finds it by title.
    let mut del_ok = false;
    for attempt in 0..3 {
        if attempt > 0 {
            tokio::time::sleep(Duration::from_millis(300)).await;
        }
        let mut del_req = client.delete(format!("{base}/api/session/{enc_id}"));
        if let Some(a) = &auth {
            del_req = del_req.header("Authorization", a);
        }
        if let Ok(res) = del_req.send().await {
            let status = res.status();
            if status.is_success() || status.as_u16() == 404 {
                del_ok = true;
                break;
            }
        }
    }
    if !del_ok {
        let _ = auto_status(
            format!("probe session {id} was not deleted; cleanup will retry"),
            None,
            None,
        );
    }
    if let Ok(mut g) = st().lock() {
        g.probing.remove(&id);
        // The prompt's own free-limit event can land after this point. Keep the id blocked for a
        // while so the watcher does not queue a session that is already gone for a resume.
        let done = now_ms();
        g.probe_done.retain(|_, at| done - *at < super::PROBE_DONE_MS);
        g.probe_done.insert(id, done);
    }
    Ok(outcome)
}

async fn probe_cli(
    command: Vec<String>,
    model: &str,
    cancel_at: Option<u64>,
) -> Result<String, String> {
    if is_cancelled(cancel_at) {
        return Ok("stopped".into());
    }
    let Some(first) = command.first().cloned() else {
        return Ok("failed".into());
    };
    let mut args: Vec<String> = command.iter().skip(1).cloned().collect();
    // The id is ours, so the delete below always names the session the probe made. No `--archived`:
    // that kept every check in the database, which is exactly what a probe must not do.
    let id = probe_session_id();
    args.extend(
        [
            "run",
            "--standalone",
            "-s",
            &id,
            "-m",
            model,
            "Reply with exactly the word: pong",
        ]
        .map(ToOwned::to_owned),
    );
    let env_map = match proxy_env() {
        Ok(Value::Object(m)) => m,
        _ => serde_json::Map::new(),
    };
    let res = tokio::task::spawn_blocking(move || {
        let mut cmd = std::process::Command::new(first);
        cmd.args(&args)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        for (k, v) in env_map {
            if let Some(vs) = v.as_str() {
                cmd.env(k, vs);
            }
        }
        cmd.env("OPENCODE_DISABLE_CHANNEL_DB", "1");
        #[cfg(target_os = "windows")]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x0800_0000);
        }
        let Ok(mut child) = cmd.spawn() else {
            return (false, false, String::new(), String::new());
        };
        // Drain both pipes while the probe runs. Reading them only after the child exits deadlocks
        // as soon as it writes more than the pipe buffer: it blocks on a write nobody is reading,
        // the deadline kills a healthy run, and the route is marked broken for nothing.
        fn drain<R: std::io::Read + Send + 'static>(
            pipe: Option<R>,
        ) -> Option<std::thread::JoinHandle<String>> {
            pipe.map(|mut p| {
                std::thread::spawn(move || {
                    use std::io::Read as _;
                    let mut buf = String::new();
                    let _ = p.read_to_string(&mut buf);
                    buf
                })
            })
        }
        let out_reader = drain(child.stdout.take());
        let err_reader = drain(child.stderr.take());
        let deadline = std::time::Instant::now() + Duration::from_secs(60);
        let (ok, cancelled) = loop {
            if is_cancelled(cancel_at) {
                let _ = child.kill();
                let _ = child.wait();
                break (false, true);
            }
            match child.try_wait() {
                Ok(Some(s)) => break (s.success(), false),
                Ok(None) if std::time::Instant::now() < deadline => {
                    std::thread::sleep(Duration::from_millis(50));
                }
                _ => {
                    let _ = child.kill();
                    let _ = child.wait();
                    break (false, false);
                }
            }
        };
        let out = out_reader.and_then(|h| h.join().ok()).unwrap_or_default();
        let err = err_reader.and_then(|h| h.join().ok()).unwrap_or_default();
        if cancelled {
            return (false, true, String::new(), String::new());
        }
        (ok, false, out, err)
    })
    .await
    .unwrap_or((false, false, String::new(), String::new()));

    let (ok, cancelled, stdout, stderr) = res;
    // Deleted on every path: a probe that answered, hit the limit, or died is not worth keeping.
    let _ = delete_session_cli(&command, &id).await;
    if cancelled || is_cancelled(cancel_at) {
        return Ok("stopped".into());
    }
    if ok && stdout.to_ascii_lowercase().contains("pong") {
        return Ok("ok".into());
    }
    if is_probe_limit(&stderr) || is_probe_limit(&stdout) {
        Ok("limit".into())
    } else {
        Ok("failed".into())
    }
}

pub(super) async fn cleanup_probe_sessions_impl() -> Result<f64, String> {
    let (cleaned, base, pass, probing) = {
        let g = st().lock().map_err(|e| e.to_string())?;
        (
            g.probes_cleaned,
            g.sidecar_url.clone(),
            g.sidecar_password.clone(),
            g.probing.clone(),
        )
    };
    if cleaned {
        return Ok(0.0);
    }
    let Some(base) = base else { return Ok(0.0) };
    let client = sidecar_client(15)?;
    let auth = pass.map(|p| format!("Basic {}", STANDARD.encode(format!("opencode:{p}"))));
    let mut list_futs = FuturesUnordered::new();
    for q in ["?archived=true&limit=1000", "?limit=1000"] {
        let c = client.clone();
        let url = format!("{base}/api/session{q}");
        let a = auth.clone();
        list_futs.push(async move {
            let mut req = c.get(url);
            if let Some(auth_hdr) = &a {
                req = req.header("Authorization", auth_hdr);
            }
            req.send().await.ok()
        });
    }
    let mut seen = HashMap::<String, Value>::new();
    while let Some(res_opt) = list_futs.next().await {
        if let Some(r) = res_opt
            && r.status().is_success()
            && let Ok(body) = r.json::<Value>().await
            && let Some(arr) = body["data"].as_array()
        {
            for item in arr {
                if let Some(id) = item["id"].as_str() {
                    seen.insert(id.to_string(), item.clone());
                }
            }
        }
    }
    let mut removed = 0.0;
    let mut failed = false;
    for (id, item) in seen {
        if is_probe_session(&id, item["title"].as_str()) && !probing.contains(&id) {
            let enc = percent_encode_component(&id);
            let mut gone = false;
            for attempt in 0..3 {
                if attempt > 0 {
                    tokio::time::sleep(Duration::from_millis(250)).await;
                }
                let mut req = client.delete(format!("{base}/api/session/{enc}"));
                if let Some(a) = &auth {
                    req = req.header("Authorization", a);
                }
                if let Ok(r) = req.send().await {
                    let status = r.status();
                    if status.is_success() || status.as_u16() == 404 {
                        gone = true;
                        break;
                    }
                }
            }
            if gone {
                removed += 1.0;
            } else {
                failed = true;
            }
        }
    }
    // A pass that left something behind is not "cleaned": the next one retries instead of skipping.
    if !failed && let Ok(mut g) = st().lock() {
        g.probes_cleaned = true;
    }
    Ok(removed)
}

pub(super) async fn clean_trailing_retries(session_id: &str) -> bool {
    let (base, pass) = st()
        .lock()
        .map(|g| (g.sidecar_url.clone(), g.sidecar_password.clone()))
        .unwrap_or((None, None));
    let Some(base) = base else { return false };
    let Ok(client) = sidecar_client(15) else {
        return false;
    };
    let enc = percent_encode_component(session_id);
    let base_url = format!("{base}/api/session/{enc}");
    let auth = pass.map(|p| format!("Basic {}", STANDARD.encode(format!("opencode:{p}"))));
    let mut req = client.get(format!("{base_url}/message?limit=100&order=desc"));
    if let Some(a) = &auth {
        req = req.header("Authorization", a);
    }
    let Ok(res) = req.send().await else {
        return false;
    };
    if !res.status().is_success() {
        return false;
    }
    let json: Value = res.json().await.unwrap_or(Value::Null);
    let mut raw_msgs = if let Some(arr) = json.as_array() {
        arr.clone()
    } else if let Some(arr) = json["data"].as_array() {
        arr.clone()
    } else {
        return false;
    };
    if raw_msgs.is_empty() {
        return false;
    }
    raw_msgs.reverse();
    let Ok(Some(target_id)) = find_trailing_barren_resume_id(raw_msgs) else {
        return false;
    };
    let mut stage_req = client
        .post(format!("{base_url}/revert/stage"))
        .json(&serde_json::json!({ "messageID": target_id, "files": false }));
    if let Some(a) = &auth {
        stage_req = stage_req.header("Authorization", a);
    }
    let Ok(stage_res) = stage_req.send().await else {
        return false;
    };
    if !stage_res.status().is_success() {
        return false;
    }
    let mut commit_req = client
        .post(format!("{base_url}/revert/commit"))
        .json(&serde_json::json!({}));
    if let Some(a) = &auth {
        commit_req = commit_req.header("Authorization", a);
    }
    commit_req
        .send()
        .await
        .is_ok_and(|r| r.status().is_success())
}

/// Only auto-resume a paused `/goal` when its pause reason came from `provider.free-limit`.
/// Manual pauses, user stops, round caps, stalls, and other failures stay paused untouched.
pub(crate) fn is_free_limit_goal_pause(goal: &Value) -> bool {
    if goal["status"].as_str() != Some("paused") {
        return false;
    }
    let reason = goal["reason"].as_str().unwrap_or("").trim().to_ascii_lowercase();
    reason.starts_with("the session failed:") && reason.contains("free usage limit reached")
}

async fn session_directory(
    client: &reqwest::Client,
    base: &str,
    auth: &Option<String>,
    enc_session_id: &str,
) -> Option<String> {
    let mut req = client.get(format!("{base}/api/session/{enc_session_id}"));
    if let Some(a) = auth {
        req = req.header("Authorization", a);
    }
    let res = req.send().await.ok()?;
    if !res.status().is_success() {
        return None;
    }
    let body: Value = res.json().await.ok()?;
    body["data"]["location"]["directory"]
        .as_str()
        .or_else(|| body["data"]["directory"].as_str())
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned)
}

async fn is_goal_paused_by_free_limit(
    client: &reqwest::Client,
    base: &str,
    auth: &Option<String>,
    session_id: &str,
    enc_session_id: &str,
) -> bool {
    let dir = session_directory(client, base, auth, enc_session_id).await;
    let url = match dir.as_deref() {
        Some(d) => format!(
            "{base}/api/rpc/opencode.goal/get?location%5Bdirectory%5D={}",
            percent_encode_component(d)
        ),
        None => format!("{base}/api/rpc/opencode.goal/get"),
    };
    let mut req = client
        .post(url)
        .json(&serde_json::json!({ "input": { "sessionID": session_id } }));
    if let Some(a) = auth {
        req = req.header("Authorization", a);
    }
    let Ok(res) = req.send().await else {
        return false;
    };
    if !res.status().is_success() {
        return false;
    }
    let body: Value = res.json().await.unwrap_or(Value::Null);
    let goal = body
        .get("output")
        .filter(|v| !v.is_null())
        .or_else(|| body.get("data").and_then(|d| d.get("output")))
        .unwrap_or(&Value::Null);
    is_free_limit_goal_pause(goal)
}

pub(super) async fn resume_session_impl(session_id: String) -> Result<Value, String> {
    if session_id.is_empty() {
        return Ok(Value::Bool(false));
    }
    if let Ok(mut g) = st().lock() {
        // Pruned on the way in: only the quiet window is ever read back, so an id that expires
        // would otherwise sit in the map for as long as the app runs.
        let now = now_ms();
        g.resumed_at
            .retain(|_, at| now - *at < super::RENDERER_QUIET_MS);
        g.resumed_at.insert(session_id.clone(), now);
    }
    let _ = clean_trailing_retries(&session_id).await;
    let client = sidecar_client(15)?;
    let enc = percent_encode_component(&session_id);
    let mut try_goal_resume = super::load_saved().auto_resume_goal;
    for _ in 0..20 {
        let (base, pass) = st()
            .lock()
            .map(|g| (g.sidecar_url.clone(), g.sidecar_password.clone()))
            .unwrap_or((None, None));
        if let Some(base) = base {
            let auth = pass.map(|p| format!("Basic {}", STANDARD.encode(format!("opencode:{p}"))));
            if try_goal_resume {
                if is_goal_paused_by_free_limit(&client, &base, &auth, &session_id, &enc).await {
                    let mut cmd = client
                        .post(format!("{base}/api/session/{enc}/command"))
                        .json(&serde_json::json!({ "name": "goal", "text": "resume" }));
                    if let Some(a) = &auth {
                        cmd = cmd.header("Authorization", a);
                    }
                    match cmd.send().await {
                        Ok(r) if r.status().is_success() => return Ok(Value::Bool(true)),
                        Ok(r) if r.status().as_u16() < 500 => {
                            try_goal_resume = false;
                        }
                        _ => {
                            tokio::time::sleep(Duration::from_millis(500)).await;
                            continue;
                        }
                    }
                } else {
                    try_goal_resume = false;
                }
            }
            let mut req = client
                .post(format!("{base}/api/session/{enc}/synthetic"))
                .json(&serde_json::json!({ "text": super::AUTO_RESUME_TEXT, "metadata": { "autoResume": true } }));
            if let Some(a) = &auth {
                req = req.header("Authorization", a);
            }
            if let Some(r) = req.send().await.ok() {
                if r.status().is_success() {
                    return Ok(Value::Bool(true));
                }
                if r.status().as_u16() < 500 {
                    break;
                }
            }
        }
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
    Ok(Value::Bool(false))
}

pub(super) async fn session_model_impl(session_id: String) -> Result<Value, String> {
    if session_id.is_empty() {
        return Ok(crate::js_shim::undefined());
    }
    let (base, pass) = st()
        .lock()
        .map(|g| (g.sidecar_url.clone(), g.sidecar_password.clone()))
        .unwrap_or((None, None));
    let Some(base) = base else {
        return Ok(crate::js_shim::undefined());
    };
    let client = sidecar_client(10)?;
    let enc = percent_encode_component(&session_id);
    let mut req = client.get(format!("{base}/api/session/{enc}"));
    if let Some(p) = pass {
        req = req.header(
            "Authorization",
            format!("Basic {}", STANDARD.encode(format!("opencode:{p}"))),
        );
    }
    let Ok(res) = req.send().await else {
        return Ok(crate::js_shim::undefined());
    };
    if !res.status().is_success() {
        return Ok(crate::js_shim::undefined());
    }
    let body: Value = res.json().await.unwrap_or(Value::Null);
    let model = &body["data"]["model"];
    match (model["providerID"].as_str(), model["id"].as_str()) {
        (Some(pid), Some(mid)) if !pid.is_empty() && !mid.is_empty() => {
            Ok(Value::String(format!("{pid}/{mid}")))
        }
        _ => Ok(crate::js_shim::undefined()),
    }
}

/// The CLI this app runs. A rotation is only trusted once this binary answers on the new address:
/// the staged copy in the app's own data directory first, then the one beside the resources, then
/// whatever PATH has.
pub(super) fn cli_command_impl() -> Option<Vec<String>> {
    let exe = if cfg!(windows) {
        "opencode-cli.exe"
    } else {
        "opencode-cli"
    };
    let mut dirs: Vec<PathBuf> = Vec::new();
    let staged = crate::host::user_data_dir().join("cli");
    if let Ok(entries) = std::fs::read_dir(&staged) {
        let mut stages: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
        stages.sort();
        dirs.extend(stages.into_iter().rev());
    }
    dirs.extend(crate::host::resource_dirs());
    if let Some(path) = std::env::var_os("PATH") {
        dirs.extend(std::env::split_paths(&path));
    }
    for dir in dirs {
        let candidate = dir.join(exe);
        if candidate.is_file() {
            return Some(vec![candidate.to_string_lossy().into_owned()]);
        }
    }
    None
}

/// Walks the route in use, and nothing else; under Auto a spent route hands over to the next.
pub(super) async fn hunt_ip_impl(
    command: Vec<String>,
    force_probe: Option<bool>,
    model: Option<String>,
    time_str: Option<String>,
) -> Result<Value, String> {
    let _rotating = super::RotationGuard::enter();
    let cancel_at = super::rotate_cancel_token();
    // Auto that settled on Direct has no route to walk: look for one again instead of failing.
    if get_mode()?.as_str().unwrap_or("NONE") == "NONE" && load_saved().auto_route {
        return super::auto_connect().await;
    }
    loop {
        if super::rotation_cancelled(cancel_at) {
            return Ok(serde_json::json!({ "ok": false, "stopped": true, "message": "Stopped." }));
        }
        touch_lock();
        let mut net = hunt_chain(command.clone(), force_probe, model.clone(), time_str.clone(), cancel_at).await?;
        let exhausted = net
            .as_object_mut()
            .and_then(|o| o.remove("exhausted"))
            .is_some();
        if net["ok"].as_bool() == Some(true)
            || net["superseded"].as_bool() == Some(true)
            || net["stopped"].as_bool() == Some(true)
        {
            return Ok(net);
        }
        // A route the person picked stays picked. Only Auto moves on to the next route that answers.
        let spent = load_saved().mode;
        if exhausted
            && load_saved().auto_route
            && let Some(mut next) = super::auto_next(&command).await
        {
            if next["superseded"].as_bool() == Some(true) {
                return Ok(next);
            }
            let said = next["message"].as_str().unwrap_or_default().to_string();
            next["message"] = Value::String(format!(
                "Auto: {} had no clean address, so {} took over. {said}",
                mode_label(&spent),
                mode_label(&load_saved().mode)
            ));
            return Ok(next);
        }
        if !load_saved().rotate_forever || super::rotation_cancelled(cancel_at) {
            return Ok(net);
        }
        if cancellable_sleep(Duration::from_secs(2), Some(cancel_at)).await {
            return Ok(serde_json::json!({ "ok": false, "stopped": true, "message": "Stopped." }));
        }
    }
}

/// Moves to the next stage. The last stage keeps the remaining attempts instead of
/// ending the hunt early, with a short pause so a tunnel that is still coming up gets a chance.
async fn next_stage(stage: &mut usize, len: usize, cancel_at: u64) {
    if *stage + 1 < len {
        *stage += 1;
    } else {
        let _ = cancellable_sleep(Duration::from_secs(1), Some(cancel_at)).await;
    }
}

async fn hunt_chain(
    command: Vec<String>,
    force_probe: Option<bool>,
    model: Option<String>,
    time_str: Option<String>,
    cancel_at: u64,
) -> Result<Value, String> {
    let start_mode = get_mode()?.as_str().unwrap_or("NONE").to_string();
    // Only the route in use is walked: moving to another route is Auto's job (`auto_next`).
    let chain = vec![start_mode.clone()];
    if start_mode == "NONE" {
        let msg = "pick WARP, Psiphon, Lantern, URnetwork, Tor, Proxy or SOCKS5 first (None cannot change the IP)";
        let _ = auto_status(format!("auto-rotate failed: {msg}"), Some(true), time_str);
        return Ok(serde_json::json!({ "ok": false, "message": msg }));
    }
    let mut stage = 0usize;
    let mut broken = 0i64;
    let mut rotate_fails = 0i64;
    let mut limit_streak = 0i64;
    let mut tries = 0i64;
    // A None that cuts in while the hunt runs must stop it: otherwise the hunt keeps connecting
    // routes after the person asked for no proxy, and a VPN client has no port to be noticed by.
    let cut_ticket = switch_ticket();
    let mut attempt: i64 = 1;
    loop {
        let saved = load_saved();
        let forever = saved.rotate_forever;
        let max = saved.attempts;
        if !forever && attempt > max {
            break;
        }
        if forever && attempt > max {
            super::forever_pause(cancel_at).await;
        }
        if super::rotation_cancelled(cancel_at) {
            let _ = auto_status("auto-rotate stopped by user.".into(), Some(true), time_str);
            return Ok(serde_json::json!({ "ok": false, "stopped": true, "message": "Stopped." }));
        }
        tries = attempt;
        attempt += 1;
        touch_lock();
        if cut_after(cut_ticket) {
            let _ = auto_status("auto-rotate stopped: no proxy (NONE).".into(), Some(true), time_str);
            return Ok(superseded());
        }
        let mode = chain[stage].clone();
        if mode != get_mode()?.as_str().unwrap_or("") {
            let _ = auto_status(
                format!(
                    "switching to {} ({}/{})…",
                    mode_label(&mode),
                    stage + 1,
                    chain.len()
                ),
                None,
                None,
            );
            let applied = apply_mode(mode.clone()).await?;
            if cut_after(cut_ticket) {
                super::none_teardown(&mode).await;
                return Ok(superseded());
            }
            if super::rotation_cancelled(cancel_at) {
                let _ = auto_status("auto-rotate stopped by user.".into(), Some(true), time_str);
                return Ok(serde_json::json!({ "ok": false, "stopped": true, "message": "Stopped." }));
            }
            if applied["ok"].as_bool() != Some(true) {
                next_stage(&mut stage, chain.len(), cancel_at).await;
                continue;
            }
            refill_pool_if_proxy();
        }
        let attempt_msg = format!("Changing IP — {}…", attempt_label(tries, max, forever));
        emit_rotate_progress(tries, max, forever, attempt_msg, None);
        let cur_mode = get_mode()?.as_str().unwrap_or("NONE").to_string();
        let before = st()
            .lock()
            .ok()
            .and_then(|g| g.known.get(&cur_mode).cloned());
        let mut net = remember_result(rotate_cancellable(cur_mode.clone(), Some(cancel_at)).await?);
        if cut_after(cut_ticket) {
            super::none_teardown(&cur_mode).await;
            return Ok(superseded());
        }
        if super::rotation_cancelled(cancel_at) || net["stopped"].as_bool() == Some(true) {
            let _ = auto_status("auto-rotate stopped by user.".into(), Some(true), time_str);
            return Ok(serde_json::json!({ "ok": false, "stopped": true, "message": "Stopped." }));
        }
        if net["ok"].as_bool() != Some(true) {
            rotate_fails += 1;
            if rotate_fails < 2 {
                continue;
            }
            // Auto: a route that will not rotate twice in a row hands over to the next one.
            if load_saved().auto_route {
                break;
            }
            next_stage(&mut stage, chain.len(), cancel_at).await;
            rotate_fails = 0;
            continue;
        }
        rotate_fails = 0;
        // Handing WARP to the Cloudflare app is only for "Automatic": a chosen engine stays chosen.
        let auto_engine = load_saved().warp_engine == "auto";
        if cur_mode == "WARP"
            && auto_engine
            && let Some(ref ip) = net["ip"].as_str().map(ToOwned::to_owned)
            && before.as_deref() == Some(ip.as_str())
            && run_warp(&["status"]).await.0
        {
            if let Ok(mut g) = st().lock() {
                g.prefer_warp_client = true;
                g.warp_client_failed = false;
            }
            let (client_res, _) = new_warp_registration().await;
            if client_res["ok"].as_bool() == Some(true) {
                net = remember_result(client_res);
            } else if let Ok(mut g) = st().lock() {
                g.prefer_warp_client = false;
                g.warp_client_failed = true;
            }
        }
        let ip = net["ip"].as_str().map(ToOwned::to_owned);
        // A burned or unchanged address is only a hint from an earlier run, never a verdict: the
        // free quota resets, and WARP tends to hand the same small pool of exits back. Probe it
        // like any other candidate, so a working exit is kept instead of silently skipped.
        let reused = ip
            .as_deref()
            .is_some_and(|addr| before.as_deref() == Some(addr) || is_burned(addr));
        if load_saved().fast && force_probe != Some(true) && !reused {
            let msg = format!(
                "{} - not checked (fast mode)",
                net["message"].as_str().unwrap_or("")
            );
            return Ok(serde_json::json!({ "ok": true, "ip": net["ip"], "message": msg }));
        }
        let ip_label = ip.as_deref().unwrap_or("the new IP");
        let test_msg = format!("Testing {ip_label} — {}…", attempt_label(tries, max, forever));
        emit_rotate_progress(tries, max, forever, test_msg, ip.clone());
        let mut state = probe_ip_impl(command.clone(), model.clone().map(Value::String), Some(cancel_at)).await?;
        if state == "stopped" || super::rotation_cancelled(cancel_at) {
            let _ = auto_status("auto-rotate stopped by user.".into(), Some(true), time_str);
            return Ok(serde_json::json!({ "ok": false, "stopped": true, "message": "Stopped." }));
        }
        if state == "retry" {
            if cancellable_sleep(Duration::from_millis(700), Some(cancel_at)).await {
                let _ = auto_status("auto-rotate stopped by user.".into(), Some(true), time_str);
                return Ok(serde_json::json!({ "ok": false, "stopped": true, "message": "Stopped." }));
            }
            state = probe_ip_impl(command.clone(), model.clone().map(Value::String), Some(cancel_at)).await?;
            if state == "stopped" || super::rotation_cancelled(cancel_at) {
                let _ = auto_status("auto-rotate stopped by user.".into(), Some(true), time_str);
                return Ok(serde_json::json!({ "ok": false, "stopped": true, "message": "Stopped." }));
            }
            if state == "retry" {
                state = "failed".into();
            }
        }
        if state == "ok" {
            let unit = if tries == 1 { "try" } else { "tries" };
            let msg = format!(
                "{} - works after {tries} {unit}",
                net["message"].as_str().unwrap_or("")
            );
            return Ok(serde_json::json!({ "ok": true, "ip": net["ip"], "message": msg }));
        }
        let is_tunnel = st().lock().ok().is_some_and(|g| g.warp_tunnel);
        if state == "limit"
            && !reused
            && cur_mode == "WARP"
            && auto_engine
            && is_tunnel
            && run_warp(&["status"]).await.0
        {
            if let Ok(mut g) = st().lock() {
                g.prefer_warp_client = true;
                g.warp_client_failed = false;
                g.warp_tunnel = false;
            }
            warp_direct_stop().await;
            drop_gate_tunnels();
        }
        // The same account answering "limit" on two fresh exits is spent, not the route: stop
        // making probe sessions and let Auto move on. Waking one probe per try was the cascade of
        // twelve sessions in a row, each one a "Failed to drain Session" and a 404 after its delete.
        // A route picked by hand has nowhere to move on to, so it gets a few more fresh exits;
        // in Rotate until it works mode, keep looping unless Auto can rotate to another route.
        if state == "limit" {
            // A re-tested burned/same address is expected to answer "limit"; that says the quota
            // is still spent on that exit, not that the account is, so it must not fill the
            // fresh-limit streak that makes Auto give up on the route.
            if !reused {
                limit_streak += 1;
                if limit_streak >= limit_streak_max(load_saved().auto_route)
                    && (!forever || load_saved().auto_route)
                {
                    break;
                }
            }
        } else {
            limit_streak = 0;
        }
        broken = if state == "failed" { broken + 1 } else { 0 };
        let bmax = if get_mode()?.as_str() == Some("PROXY") {
            max
        } else {
            2
        };
        if broken >= bmax {
            if load_saved().auto_route {
                break;
            }
            next_stage(&mut stage, chain.len(), cancel_at).await;
            broken = 0;
        }
    }
    if cut_after(cut_ticket) {
        return Ok(superseded());
    }
    let unit = if tries == 1 { "try" } else { "tries" };
    let msg = format!("no free IP after {tries} {unit}");
    let _ = auto_status(format!("auto-rotate failed: {msg}"), Some(true), time_str);
    Ok(serde_json::json!({ "ok": false, "message": msg, "exhausted": true }))
}

/// "limit" answers in a row before the hunt stops: Auto moves on to the next route after two, a
/// route picked by hand keeps trying fresh exits a little longer.
pub(super) fn limit_streak_max(auto_route: bool) -> i64 {
    if auto_route { 2 } else { 5 }
}

#[cfg(test)]
mod limit_streak_tests {
    #[test]
    fn a_hand_picked_route_tries_longer_than_auto() {
        assert_eq!(super::limit_streak_max(true), 2);
        assert!(super::limit_streak_max(false) > super::limit_streak_max(true));
    }
}

#[cfg(test)]
mod probe_session_tests {
    use super::{is_probe_session, probe_session_id};

    #[test]
    fn a_probe_session_is_recognised_by_its_id_or_its_title() {
        assert!(is_probe_session("ses_probe0123456789abcdefghijkl", None));
        assert!(is_probe_session("ses_dbf222629ffeXsOrbJsjN882cH", Some("IP probe")));
        assert!(!is_probe_session("ses_dbf222629ffeXsOrbJsjN882cH", Some("Pong reply")));
        assert!(!is_probe_session("ses_dbf222629ffeXsOrbJsjN882cH", None));
    }

    #[test]
    fn a_probe_id_has_the_shape_the_server_makes() {
        let id = probe_session_id();
        assert_eq!(id.len(), 30);
        assert!(id.starts_with("ses_probe"));
        assert!(id.chars().all(|c| c.is_ascii_alphanumeric() || c == '_'));
        assert_ne!(id, probe_session_id());
    }

    #[test]
    fn goal_auto_resume_only_matches_free_limit_pause() {
        use super::is_free_limit_goal_pause;
        assert!(is_free_limit_goal_pause(&serde_json::json!({
            "status": "paused",
            "reason": "The session failed: Free usage limit reached. Connect a provider or subscribe to OpenCode Go to keep going, or switch models."
        })));
        assert!(!is_free_limit_goal_pause(&serde_json::json!({
            "status": "active",
            "reason": "The session failed: Free usage limit reached."
        })));
        assert!(!is_free_limit_goal_pause(&serde_json::json!({
            "status": "paused",
            "reason": "Paused by the user"
        })));
        assert!(!is_free_limit_goal_pause(&serde_json::json!({
            "status": "paused",
            "reason": "Stopped by the user"
        })));
        assert!(!is_free_limit_goal_pause(&serde_json::json!({
            "status": "paused",
            "reason": "The session failed: Context window exceeded."
        })));
        assert!(!is_free_limit_goal_pause(&serde_json::json!({
            "status": "paused",
            "reason": "Reached the limit of 50 rounds"
        })));
    }
}
