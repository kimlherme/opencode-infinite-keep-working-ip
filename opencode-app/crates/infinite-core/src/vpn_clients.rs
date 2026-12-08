//! The Rust port of `vpn-clients.ts`.

#![forbid(unsafe_code)]

use crate::engine::pinned;
use crate::js_shim as js;
#[cfg(target_os = "windows")]
use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::Command;

const MULLVAD_DEFAULT: [&str; 8] = ["se", "de", "nl", "ch", "no", "fi", "ro", "at"];

fn client_exes(client: &str) -> &'static [&'static str] {
    if cfg!(target_os = "windows") {
        match client {
            "MULLVAD" => &[r"C:\Program Files\Mullvad VPN\resources\mullvad.exe"],
            "WINDSCRIBE" => &[r"C:\Program Files\Windscribe\windscribe-cli.exe"],
            _ => &[],
        }
    } else if cfg!(target_os = "macos") {
        match client {
            "MULLVAD" => &[
                "/Applications/Mullvad VPN.app/Contents/Resources/mullvad",
                "/usr/local/bin/mullvad",
                "mullvad",
            ],
            "WINDSCRIBE" => &[
                "/Applications/Windscribe.app/Contents/MacOS/windscribe-cli",
                "/usr/local/bin/windscribe-cli",
                "windscribe-cli",
            ],
            _ => &[],
        }
    } else {
        match client {
            "MULLVAD" => &["/usr/bin/mullvad", "/usr/local/bin/mullvad", "mullvad"],
            "WINDSCRIBE" => &[
                "/usr/bin/windscribe-cli",
                "/usr/local/bin/windscribe-cli",
                "windscribe-cli",
            ],
            _ => &[],
        }
    }
}

fn name_of(client: &str) -> Option<&'static str> {
    match client {
        "MULLVAD" => Some("Mullvad"),
        "WINDSCRIBE" => Some("Windscribe"),
        _ => None,
    }
}

fn command_path(client: &str) -> Result<String, String> {
    let candidates = client_exes(client);
    if candidates.is_empty() {
        return Err(format!("TypeError: unknown client {client}"));
    }
    Ok(candidates
        .iter()
        .find(|p| Path::new(p).exists())
        .or_else(|| candidates.last())
        .copied()
        .unwrap_or_default()
        .to_string())
}

fn run_cli(exe: &str, args: &[&str]) -> (bool, String) {
    let mut cmd = Command::new(exe);
    cmd.args(args);
    #[cfg(target_os = "windows")]
    cmd.creation_flags(0x0800_0000);
    match cmd.output() {
        Ok(o) => (
            o.status.success(),
            format!(
                "{}{}",
                String::from_utf8_lossy(&o.stdout),
                String::from_utf8_lossy(&o.stderr)
            ),
        ),
        Err(_) => (false, String::new()),
    }
}

/// Port of `clientName` (`vpn-clients.ts:50`).
pub fn client_name(client: String) -> Result<serde_json::Value, String> {
    Ok(name_of(&client)
        .map(|s| serde_json::Value::String(s.to_string()))
        .unwrap_or_else(js::undefined))
}

/// Port of `installed` (`vpn-clients.ts:52`).
pub async fn installed(client: String) -> Result<serde_json::Value, String> {
    Ok(serde_json::Value::Bool(
        std::fs::metadata(command_path(&client)?).is_ok(),
    ))
}

/// The client's executable, when it is installed.
pub fn installed_exe(client: &str) -> Option<String> {
    command_path(client).ok().filter(|exe| std::fs::metadata(exe).is_ok())
}

/// Reads a `status` answer: `mullvad status` prints "Connected" while up and "Disconnected"
/// otherwise; `windscribe-cli status` prints "Connect state: Connected".
pub fn status_says_connected(out: &str) -> bool {
    // "disconnected" contains "connected"; drop it before looking for the state word.
    out.to_ascii_lowercase().replace("disconnected", "").contains("connected")
}

/// A file per client the app itself connected. A switch to None disconnects only these, so a VPN
/// the person started on their own is never touched. On disk, so it outlives an app restart.
fn owned_marker(client: &str) -> std::path::PathBuf {
    crate::host::state_dir().join(format!("vpn-owned-{}", client.to_ascii_lowercase()))
}

/// Records whether the app connected `client` (true after its connect, false after a disconnect).
pub fn mark_owned(client: &str, owned: bool) {
    let marker = owned_marker(client);
    if owned {
        if let Some(dir) = marker.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let _ = std::fs::write(marker, "");
    } else {
        let _ = std::fs::remove_file(marker);
    }
}

/// Did the app connect `client` (and not disconnect it since)?
pub fn is_owned(client: &str) -> bool {
    owned_marker(client).exists()
}

/// Port of `pickLocation` (`vpn-clients.ts:60`).
pub fn pick_location(
    client: String,
    locations: Vec<String>,
    current: Option<String>,
) -> Result<Option<String>, String> {
    let pool: Vec<String> = if !locations.is_empty() {
        locations
    } else if client == "MULLVAD" {
        MULLVAD_DEFAULT.iter().map(|s| (*s).to_string()).collect()
    } else {
        Vec::new()
    };
    let others: Vec<String> = pool
        .iter()
        .filter(|i| current.as_ref() != Some(*i))
        .cloned()
        .collect();
    let list = if others.is_empty() { &pool } else { &others };
    if list.is_empty() {
        return Ok(None);
    }
    let idx = (pinned::random() * (list.len() as f64)).floor() as usize;
    Ok(Some(list[idx.min(list.len() - 1)].clone()))
}

/// Port of `connectClient` (`vpn-clients.ts:67`).
pub async fn connect_client(
    client: String,
    location: Option<String>,
) -> Result<serde_json::Value, String> {
    let name = name_of(&client).ok_or_else(|| format!("TypeError: unknown client {client}"))?;
    let exe = command_path(&client)?;
    if std::fs::metadata(&exe).is_err() {
        return Ok(
            serde_json::json!({ "ok": false, "message": format!("{name} is not installed.") }),
        );
    }
    let loc = location.as_deref().filter(|s| !s.is_empty());
    let (ok, out, connected_msg, fail_prefix) = if client == "MULLVAD" {
        if let Some(l) = loc {
            let (set_ok, set_out) = run_cli(&exe, &["relay", "set", "location", l]);
            if !set_ok {
                let d = set_out.trim();
                return Ok(serde_json::json!({
                    "ok": false,
                    "message": format!("Mullvad refused {l}: {}", if d.is_empty() { "unknown error" } else { d })
                }));
            }
        }
        let (ok, out) = run_cli(&exe, &["connect", "--wait"]);
        let suffix = loc.map(|l| format!(" ({l})")).unwrap_or_default();
        (
            ok,
            out,
            format!("Mullvad connected{suffix}"),
            "Mullvad did not connect",
        )
    } else {
        let target = loc.unwrap_or("best");
        let (ok, out) = run_cli(&exe, &["connect", target]);
        (
            ok,
            out,
            format!("Windscribe connected ({target})"),
            "Windscribe did not connect",
        )
    };
    if ok {
        mark_owned(&client, true);
        Ok(serde_json::json!({ "ok": true, "message": connected_msg }))
    } else {
        let d = out.trim();
        Ok(serde_json::json!({
            "ok": false,
            "message": format!("{fail_prefix}: {}", if d.is_empty() { "unknown error" } else { d })
        }))
    }
}

/// Port of `disconnectClient` (`vpn-clients.ts:87`).
pub async fn disconnect_client(client: String) -> Result<serde_json::Value, String> {
    let name = name_of(&client).ok_or_else(|| format!("TypeError: unknown client {client}"))?;
    let exe = command_path(&client)?;
    if std::fs::metadata(&exe).is_err() {
        return Ok(
            serde_json::json!({ "ok": true, "message": format!("{name} is not installed; nothing to disconnect.") }),
        );
    }
    let (ok, _) = run_cli(&exe, &["disconnect"]);
    if ok {
        mark_owned(&client, false);
    }
    let msg = if ok {
        format!("{name} disconnected.")
    } else {
        format!("{name} did not disconnect.")
    };
    Ok(serde_json::json!({ "ok": ok, "message": msg }))
}

#[cfg(test)]
mod tests {
    use super::{client_name, pick_location, status_says_connected};

    #[test]
    fn status_answers_are_read_right() {
        assert!(status_says_connected("Connected to se-got-wg-001 in Gothenburg, Sweden"));
        assert!(status_says_connected("Connect state: Connected"));
        assert!(!status_says_connected("Disconnected"));
        assert!(!status_says_connected("Connect state: Disconnected"));
        assert!(!status_says_connected(""));
    }

    #[test]
    fn picks_distinct_location_and_names() {
        assert_eq!(client_name("MULLVAD".into()).unwrap(), "Mullvad");
        assert_eq!(
            pick_location(
                "MULLVAD".into(),
                vec!["se".into(), "de".into()],
                Some("se".into())
            )
            .unwrap()
            .as_deref(),
            Some("de")
        );
        assert_eq!(
            pick_location("WINDSCRIBE".into(), vec![], None).unwrap(),
            None
        );
    }
}
