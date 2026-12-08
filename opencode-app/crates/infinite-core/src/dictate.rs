//! The Rust port of `dictate.ts`.

#![forbid(unsafe_code)]

use base64::{Engine, engine::general_purpose::STANDARD};
#[cfg(target_os = "windows")]
use std::os::windows::process::CommandExt;
use std::process::Command;

const SCRIPT: &str = "\nAdd-Type -Namespace OC -Name Keys -MemberDefinition '[DllImport(\"user32.dll\")] public static extern void keybd_event(byte vk, byte scan, uint flags, System.UIntPtr extra);'\n[OC.Keys]::keybd_event(0x5B, 0, 0, [UIntPtr]::Zero)\n[OC.Keys]::keybd_event(0x48, 0, 0, [UIntPtr]::Zero)\n[OC.Keys]::keybd_event(0x48, 0, 2, [UIntPtr]::Zero)\n[OC.Keys]::keybd_event(0x5B, 0, 2, [UIntPtr]::Zero)\n";

/// Port of `voiceTyping` (`dictate.ts:13`).
pub fn voice_typing() -> Result<serde_json::Value, String> {
    if !cfg!(target_os = "windows") {
        return Ok(serde_json::json!({ "ok": false, "message": "Dictation needs Windows." }));
    }
    let bytes: Vec<u8> = SCRIPT
        .encode_utf16()
        .flat_map(|u| u.to_le_bytes())
        .collect();
    let encoded = STANDARD.encode(bytes);
    let mut cmd = Command::new("powershell.exe");
    cmd.args([
        "-NoProfile",
        "-NonInteractive",
        "-ExecutionPolicy",
        "Bypass",
        "-EncodedCommand",
        &encoded,
    ]);
    #[cfg(target_os = "windows")]
    cmd.creation_flags(0x0800_0000);
    match cmd.output() {
        Ok(out) if out.status.success() => Ok(serde_json::json!({ "ok": true, "message": "" })),
        Ok(out) => {
            let err = String::from_utf8_lossy(&out.stderr);
            let msg = err
                .trim()
                .lines()
                .next()
                .filter(|l| !l.is_empty())
                .unwrap_or("Could not open Windows voice typing.");
            Ok(serde_json::json!({ "ok": false, "message": msg }))
        }
        Err(_) => Ok(
            serde_json::json!({ "ok": false, "message": "Could not open Windows voice typing." }),
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::STANDARD;
    use base64::Engine;

    #[test]
    fn encodes_utf16le() {
        let bytes: Vec<u8> = "ab".encode_utf16().flat_map(|u| u.to_le_bytes()).collect();
        assert_eq!(STANDARD.encode(bytes), "YQBiAA==");
    }
}
