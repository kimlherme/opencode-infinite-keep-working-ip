//! The Rust port of `deepai-machine.ts`.

#![forbid(unsafe_code)]

use sha2::{Digest, Sha256};
#[cfg(target_os = "windows")]
use std::os::windows::process::CommandExt;
use std::process::Command;
use std::sync::OnceLock;

const PLACEHOLDERS: [&str; 3] = [
    "00000000-0000-0000-0000-000000000000",
    "ffffffff-ffff-ffff-ffff-ffffffffffff",
    "03000200-0400-0500-0006-000700080009",
];

static CACHED_HEADERS: OnceLock<serde_json::Value> = OnceLock::new();

fn run_capture(file: &str, args: &[&str]) -> String {
    let mut cmd = Command::new(file);
    cmd.args(args);
    #[cfg(target_os = "windows")]
    cmd.creation_flags(0x0800_0000);
    cmd.output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
        .unwrap_or_default()
}

fn find_uuid(text: &str) -> Option<String> {
    let b = text.as_bytes();
    (0..=b.len().saturating_sub(36)).find_map(|i| {
        let s = b.get(i..i + 36)?;
        s.iter()
            .enumerate()
            .all(|(j, c)| {
                matches!(j, 8 | 13 | 18 | 23)
                    .then(|| *c == b'-')
                    .unwrap_or(c.is_ascii_hexdigit())
            })
            .then(|| text[i..i + 36].to_ascii_lowercase())
    })
}

fn smbios_uuid(output: &str) -> Option<String> {
    find_uuid(output).filter(|v| !PLACEHOLDERS.contains(&v.as_str()))
}

fn machine_guid(output: &str) -> Option<String> {
    output.lines().find_map(|line| {
        let val = line
            .split("MachineGuid")
            .nth(1)?
            .split("REG_SZ")
            .nth(1)?
            .split_whitespace()
            .next()?;
        find_uuid(val).filter(|u| u.len() == val.len())
    })
}

fn platform_uuid(ioreg: &str) -> Option<String> {
    let rest = ioreg
        .split("\"IOPlatformUUID\"")
        .nth(1)?
        .trim_start()
        .strip_prefix('=')?
        .trim_start()
        .strip_prefix('"')?;
    let val = rest.split('"').next()?;
    find_uuid(val).map(|_| val.to_ascii_lowercase())
}

fn linux_machine_id(file: &str) -> Option<String> {
    let v = file.trim().to_ascii_lowercase();
    (v.len() == 32 && v.bytes().all(|b| b.is_ascii_hexdigit()) && v.bytes().any(|b| b != b'0'))
        .then_some(v)
}

fn detect() -> Option<String> {
    if let Ok(v) = std::env::var("OPENCODE_DEEPAI_MACHINE")
        && !v.is_empty()
    {
        return Some(v);
    }
    if cfg!(target_os = "macos") {
        return platform_uuid(&run_capture(
            "ioreg",
            &["-rd1", "-c", "IOPlatformExpertDevice"],
        ));
    }
    if cfg!(target_os = "windows") {
        return smbios_uuid(&run_capture(
            "powershell",
            &[
                "-NoProfile",
                "-NonInteractive",
                "-Command",
                "(Get-CimInstance Win32_ComputerSystemProduct).UUID",
            ],
        ))
        .or_else(|| {
            machine_guid(&run_capture(
                "reg",
                &[
                    "query",
                    r"HKLM\SOFTWARE\Microsoft\Cryptography",
                    "/v",
                    "MachineGuid",
                ],
            ))
        });
    }
    if cfg!(target_os = "linux") {
        return ["/etc/machine-id", "/var/lib/dbus/machine-id"]
            .into_iter()
            .find_map(|p| {
                std::fs::read_to_string(p)
                    .ok()
                    .and_then(|s| linux_machine_id(&s))
            });
    }
    None
}

fn sha256_hex(raw: &str) -> String {
    Sha256::digest(raw.as_bytes())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// Port of `headers` (`deepai-machine.ts:61`).
pub fn headers() -> Result<serde_json::Value, String> {
    let val = CACHED_HEADERS.get_or_init(|| match detect() {
        Some(raw) => serde_json::json!({ "X-DeepAI-Code-Machine": sha256_hex(&raw) }),
        None => serde_json::json!({}),
    });
    Ok(val.clone())
}

/// Port of `rotate` (`deepai-machine.ts:70`).
pub fn rotate() -> Result<serde_json::Value, String> {
    Ok(serde_json::Value::String(uuid::Uuid::new_v4().to_string()))
}

#[cfg(test)]
mod tests {
    use super::{linux_machine_id, machine_guid, sha256_hex, smbios_uuid};

    #[test]
    fn parses_identifiers_and_hashes() {
        assert_eq!(smbios_uuid("00000000-0000-0000-0000-000000000000"), None);
        assert_eq!(
            smbios_uuid("12345678-1234-1234-1234-1234567890AB").as_deref(),
            Some("12345678-1234-1234-1234-1234567890ab")
        );
        assert_eq!(
            machine_guid("    MachineGuid    REG_SZ    aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee\n")
                .as_deref(),
            Some("aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee")
        );
        assert_eq!(linux_machine_id("00000000000000000000000000000000"), None);
        assert_eq!(sha256_hex("abc").len(), 64);
    }
}
