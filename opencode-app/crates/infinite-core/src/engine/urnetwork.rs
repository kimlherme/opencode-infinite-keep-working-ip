#![forbid(unsafe_code)]

//! URnetwork as an egress mode.
//!
//! URnetwork hands out hosted proxies: an ordinary HTTP proxy whose traffic leaves through a
//! member's home connection, so sites see a residential address. The network itself is created by
//! the API with no email, password or card (`POST /auth/network-create`), and a proxy is created
//! with `POST /network/auth-client`. The engine keeps the network credential and the proxy URL and
//! uses the proxy as an ordinary upstream — no binary, no driver, no system change.
//!
//! The free plan holds one proxy at a time, so rotation removes the current one and creates another.
//! The location is always the network's pick: a proxy pinned to a country is accepted by the API and
//! then never answers on the free plan.

use super::{TRACE, load_saved, run_clean_async, save_saved, user_data_dir};
use serde_json::{Value, json};
use std::path::PathBuf;
use std::time::Duration;

const API: &str = "https://api.bringyour.com";
const TIMEOUT_SECS: u64 = 45;

#[derive(Clone)]
struct Account {
    jwt: String,
    seedphrase: String,
}

fn account_path() -> PathBuf {
    user_data_dir().join("urnetwork.json")
}

fn http() -> Result<reqwest::blocking::Client, String> {
    reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(TIMEOUT_SECS))
        .build()
        .map_err(|e| format!("URnetwork client: {e}"))
}

/// Every refusal from the API arrives as HTTP 200 with an `error` object, so the status code alone
/// says nothing about whether the call worked.
fn checked(value: Value) -> Result<Value, String> {
    match value.get("error") {
        Some(err) => Err(err["message"]
            .as_str()
            .unwrap_or("URnetwork refused the request.")
            .to_string()),
        None => Ok(value),
    }
}

fn post(
    client: &reqwest::blocking::Client,
    path: &str,
    jwt: Option<&str>,
    body: Value,
) -> Result<Value, String> {
    let mut req = client.post(format!("{API}{path}")).json(&body);
    if let Some(jwt) = jwt {
        req = req.bearer_auth(jwt);
    }
    let value: Value = req
        .send()
        .and_then(|r| r.json())
        .map_err(api_error)?;
    checked(value)
}

fn get(client: &reqwest::blocking::Client, path: &str, jwt: &str) -> Result<Value, String> {
    let value: Value = client
        .get(format!("{API}{path}"))
        .bearer_auth(jwt)
        .send()
        .and_then(|r| r.json())
        .map_err(api_error)?;
    checked(value)
}

/// reqwest's own text ("error decoding response body: expected value at line 1 column 1") means
/// nothing to the person reading the status bar.
fn api_error(e: reqwest::Error) -> String {
    if e.is_decode() {
        "URnetwork answered with something unexpected. Try again later or pick another mode.".into()
    } else {
        "Could not reach URnetwork. This network may block it: pick another mode.".into()
    }
}

/// The OS credential store entry (Windows Credential Manager, macOS Keychain, Secret Service).
fn keystore() -> Option<keyring::Entry> {
    keyring::Entry::new("opencode-infinite", "urnetwork").ok()
}

fn parse_account(text: &str) -> Option<Account> {
    let value: Value = serde_json::from_str(text).ok()?;
    let jwt = value["jwt"].as_str()?.to_string();
    if jwt.is_empty() {
        return None;
    }
    Some(Account {
        jwt,
        seedphrase: value["seedphrase"].as_str().unwrap_or_default().to_string(),
    })
}

/// Reads the credential from the OS store. A plain `urnetwork.json` left by an older version is
/// moved into the store and deleted; it stays only where no store is available.
fn read_account() -> Option<Account> {
    if let Some(entry) = keystore() {
        // Raw UTF-8 bytes first (current format); a string saved by 2.63.0 reads back through get_password.
        let stored = entry
            .get_secret()
            .ok()
            .and_then(|b| String::from_utf8(b).ok())
            .and_then(|t| parse_account(&t))
            .or_else(|| entry.get_password().ok().and_then(|t| parse_account(&t)));
        if let Some(account) = stored {
            return Some(account);
        }
    }
    let account = parse_account(&std::fs::read_to_string(account_path()).ok()?)?;
    let _ = save_account(&account);
    Some(account)
}

fn save_account(account: &Account) -> Result<(), String> {
    let text = json!({ "jwt": account.jwt, "seedphrase": account.seedphrase }).to_string();
    // Bytes, not a password: Windows stores a password as UTF-16 (1280 chars max) but a secret as
    // raw bytes (2560), and a JWT plus a seedphrase can pass 1280.
    if keystore().is_some_and(|e| e.set_secret(text.as_bytes()).is_ok()) {
        let _ = std::fs::remove_file(account_path());
        return Ok(());
    }
    // shortcut: no OS credential store (e.g. Linux without a Secret Service), so the file stays plain; encrypt it if that setup matters.
    if let Some(dir) = account_path().parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("URnetwork data directory: {e}"))?;
    }
    std::fs::write(account_path(), text).map_err(|e| format!("URnetwork credential: {e}"))
}

/// The network credential, created once. `network-create` takes the terms flag and answers with a
/// JWT plus the seedphrase that restores the same network on another machine.
fn ensure_account() -> Result<Account, String> {
    if let Some(account) = read_account() {
        return Ok(account);
    }
    let client = http()?;
    let value = post(
        &client,
        "/auth/network-create",
        None,
        json!({ "terms": true, "product_updates": false }),
    )?;
    let jwt = value["network"]["by_jwt"]
        .as_str()
        .filter(|s| !s.is_empty())
        .ok_or("URnetwork: the API returned no credential.")?
        .to_string();
    let account = Account {
        jwt,
        seedphrase: value["seedphrase"].as_str().unwrap_or_default().to_string(),
    };
    save_account(&account)?;
    Ok(account)
}

fn clients(account: &Account) -> Vec<String> {
    let Ok(client) = http() else {
        return Vec::new();
    };
    let Ok(value) = get(&client, "/network/proxies", &account.jwt) else {
        return Vec::new();
    };
    value["clients"]
        .as_array()
        .map(|rows| {
            rows.iter()
                .filter_map(|row| row["client_id"].as_str().map(ToOwned::to_owned))
                .collect()
        })
        .unwrap_or_default()
}

fn remove_client(account: &Account, client_id: &str) {
    if client_id.is_empty() {
        return;
    }
    if let Ok(client) = http() {
        let _ = post(
            &client,
            "/network/remove-client",
            Some(&account.jwt),
            json!({ "client_id": client_id }),
        );
    }
}

/// Creates a hosted proxy and returns its URL with the token in the userinfo, plus its client id.
///
/// The location is always the network's own pick: on the free plan a proxy created with a
/// `country_code` is accepted by the API and then never answers, so there is nothing to pin.
fn create_proxy(account: &Account) -> Result<(String, String), String> {
    let body = json!({
        "description": "OpenCode Infinite",
        "device_spec": "opencode",
        "proxy_config": {
            "initial_device_state": {
                "location": { "connect_location_id": { "best_available": true } }
            }
        }
    });
    let client = http()?;
    let value = post(&client, "/network/auth-client", Some(&account.jwt), body)?;
    let result = &value["proxy_config_result"];
    let raw = result["http_proxy_url"].as_str().unwrap_or_default();
    let token = result["auth_token"].as_str().unwrap_or_default();
    if raw.is_empty() || token.is_empty() {
        return Err("URnetwork returned no proxy.".into());
    }
    let mut url = url::Url::parse(raw).map_err(|e| format!("URnetwork proxy URL: {e}"))?;
    let _ = url.set_username(token);
    let _ = url.set_password(Some("x"));
    let client_id = value["client_id"].as_str().unwrap_or_default().to_string();
    Ok((url.to_string().trim_end_matches('/').to_string(), client_id))
}

async fn exit_ip(proxy: &str) -> Option<String> {
    super::net::exit_ip(Some(proxy), "12", 16_000).await
}

/// Replaces every proxy on the network with a new one. The free plan holds a single proxy, so the
/// old one has to go before the new one is accepted.
fn provision() -> Result<(String, String), String> {
    let account = ensure_account()?;
    let old = load_saved();
    let mut stale = clients(&account);
    if !old.urn_client.is_empty() && !stale.contains(&old.urn_client) {
        stale.push(old.urn_client.clone());
    }
    for client_id in stale {
        remove_client(&account, &client_id);
    }
    create_proxy(&account)
}

pub(super) async fn start_urnetwork() -> Value {
    connect_urnetwork(true).await
}

/// `reuse`: an existing proxy that still answers is kept. Rotation passes `false`, because the whole
/// point of a rotation is a different exit and that needs a new proxy.
async fn connect_urnetwork(reuse: bool) -> Value {
    let saved = load_saved();
    if reuse
        && !saved.urn_proxy.is_empty()
        && let Some(ip) = exit_ip(&saved.urn_proxy).await
    {
        return json!({ "ok": true, "ip": ip, "message": "URnetwork already active" });
    }

    let created = tokio::task::spawn_blocking(provision)
        .await
        .unwrap_or_else(|e| Err(format!("URnetwork: {e}")));
    let (proxy, client_id) = match created {
        Ok(pair) => pair,
        Err(message) => return json!({ "ok": false, "message": message }),
    };

    // The proxy answers as soon as the edge has the client; a couple of tries covers the handoff.
    let mut ip = None;
    for _ in 0..6 {
        ip = exit_ip(&proxy).await;
        if ip.is_some() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(1200)).await;
    }
    let Some(ip) = ip else {
        tokio::task::spawn_blocking(move || {
            if let Some(account) = read_account() {
                remove_client(&account, &client_id);
            }
        })
        .await
        .ok();
        // The proxy this replaced was deleted on the way in, so the stored URL now points at
        // nothing. Keeping it made `mode_live` answer "already active" and fed every request to a
        // dead proxy until the mode was switched or a rotation forced a new one.
        let mut cleared = load_saved();
        cleared.urn_proxy.clear();
        cleared.urn_client.clear();
        save_saved(&cleared);
        return json!({ "ok": false, "message": "URnetwork proxy did not answer." });
    };

    let mut next = load_saved();
    next.urn_proxy = proxy;
    next.urn_client = client_id;
    save_saved(&next);
    json!({ "ok": true, "ip": ip, "message": "URnetwork connected" })
}

/// Leaving the mode keeps the account and the proxy: coming back is instant and costs no API call.
pub(super) async fn stop_urnetwork() {}

/// A new proxy is a new residential exit.
pub(super) async fn rotate_urnetwork() -> Value {
    connect_urnetwork(false).await
}

#[cfg(test)]
mod tests {
    use super::parse_account;

    #[test]
    fn parses_stored_credential() {
        let a = parse_account(r#"{"jwt":"j","seedphrase":"s"}"#).unwrap();
        assert_eq!((a.jwt.as_str(), a.seedphrase.as_str()), ("j", "s"));
        assert!(parse_account(r#"{"jwt":"","seedphrase":"s"}"#).is_none());
        assert!(parse_account("not json").is_none());
    }

    /// A credential past the 1280-char password limit round-trips as bytes. Uses its own entry, never
    /// the real one; skipped where no store exists (CI on Linux has no Secret Service).
    #[cfg(target_os = "windows")]
    #[test]
    fn a_long_credential_fits_the_windows_store() {
        let entry = keyring::Entry::new("opencode-infinite-test", "urnetwork-long").unwrap();
        let text = format!(r#"{{"jwt":"{}","seedphrase":"s"}}"#, "j".repeat(2000));
        entry.set_secret(text.as_bytes()).unwrap();
        let back = String::from_utf8(entry.get_secret().unwrap()).unwrap();
        let _ = entry.delete_credential();
        assert_eq!(parse_account(&back).unwrap().jwt.len(), 2000);
    }
}
