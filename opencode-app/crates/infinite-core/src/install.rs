//! The Rust port of `install.ts`.

#![forbid(unsafe_code)]

use std::io::Read;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

#[cfg(target_os = "windows")]
use std::os::windows::process::CommandExt;

struct ToolSpec {
    exe: &'static str,
    service: &'static str,
    file: &'static str,
    publisher: &'static str,
}

fn spec_for(tool: &str) -> Result<ToolSpec, String> {
    match tool {
        "WARP" => Ok(ToolSpec {
            exe: r"C:\Program Files\Cloudflare\Cloudflare WARP\warp-cli.exe",
            service: "CloudflareWARP",
            file: "warp.msi",
            publisher: "Cloudflare, Inc.",
        }),
        "WIREGUARD" => Ok(ToolSpec {
            exe: r"C:\Program Files\WireGuard\wireguard.exe",
            service: "",
            file: "wireguard.msi",
            publisher: "WireGuard LLC",
        }),
        _ => Err(format!("TypeError: unknown tool {tool}")),
    }
}

fn downloads_dir() -> PathBuf {
    let base = std::env::var_os("LOCALAPPDATA")
        .or_else(|| std::env::var_os("XDG_STATE_HOME"))
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            let home = std::env::var_os("USERPROFILE")
                .or_else(|| std::env::var_os("HOME"))
                .map(PathBuf::from)
                .unwrap_or_else(|| PathBuf::from("."));
            if cfg!(target_os = "windows") {
                home.join("AppData").join("Local")
            } else {
                home.join(".local").join("state")
            }
        });
    base.join("opencode-infinite").join("downloads")
}

fn run_cmd(exe: &str, args: &[&str], timeout_ms: u64) -> (bool, String) {
    let mut cmd = Command::new(exe);
    cmd.args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    #[cfg(target_os = "windows")]
    cmd.creation_flags(0x0800_0000);

    let Ok(mut child) = cmd.spawn() else {
        return (false, String::new());
    };
    let deadline = Instant::now() + Duration::from_millis(timeout_ms);
    let ok = loop {
        match child.try_wait() {
            Ok(Some(st)) => break st.success(),
            Ok(None) if Instant::now() < deadline => {
                std::thread::sleep(Duration::from_millis(25));
            }
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                break false;
            }
        }
    };
    let mut out = String::new();
    if let Some(mut s) = child.stdout.take() {
        let _ = s.read_to_string(&mut out);
    }
    if let Some(mut s) = child.stderr.take() {
        let _ = s.read_to_string(&mut out);
    }
    (ok, out)
}

async fn wireguard_url() -> Result<String, String> {
    let page = reqwest::get("https://download.wireguard.com/windows-client/")
        .await
        .map_err(|e| e.to_string())?
        .text()
        .await
        .map_err(|e| e.to_string())?;
    let mut best: Option<(Vec<u32>, String)> = None;
    for chunk in page.split("href=\"wireguard-amd64-").skip(1) {
        let Some(end) = chunk.find(".msi\"") else {
            continue;
        };
        let ver_str = &chunk[..end];
        if !ver_str
            .split('.')
            .all(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()))
        {
            continue;
        }
        let ver: Vec<u32> = ver_str.split('.').filter_map(|p| p.parse().ok()).collect();
        let name = format!("wireguard-amd64-{ver_str}.msi");
        if best.as_ref().is_none_or(|(b_ver, _)| &ver > b_ver) {
            best = Some((ver, name));
        }
    }
    let (_, name) =
        best.ok_or_else(|| "Could not find the WireGuard installer on wireguard.com".to_string())?;
    Ok(format!(
        "https://download.wireguard.com/windows-client/{name}"
    ))
}

async fn tool_url(tool: &str) -> Result<String, String> {
    match tool {
        "WARP" => Ok("https://downloads.cloudflareclient.com/v1/download/windows/ga".to_string()),
        "WIREGUARD" => wireguard_url().await,
        _ => Err(format!("TypeError: unknown tool {tool}")),
    }
}

fn check_signer(tool: &str, subject: &str) -> bool {
    match tool {
        "WARP" => {
            subject.contains("CN=Cloudflare, Inc") || subject.contains("CN=\"Cloudflare, Inc")
        }
        "WIREGUARD" => subject.contains("CN=WireGuard LLC"),
        _ => false,
    }
}

/// Port of `installed` (`install.ts:70`).
pub async fn installed(tool: String) -> Result<serde_json::Value, String> {
    let spec = spec_for(&tool)?;
    if !cfg!(target_os = "windows") || std::fs::metadata(spec.exe).is_err() {
        return Ok(serde_json::Value::Bool(false));
    }
    if spec.service.is_empty() {
        return Ok(serde_json::Value::Bool(true));
    }
    let (ok, _) = run_cmd("sc", &["query", spec.service], 10_000);
    Ok(serde_json::Value::Bool(ok))
}

/// Port of `plan` (`install.ts:80`).
pub async fn plan(tool: String) -> Result<serde_json::Value, String> {
    let spec = spec_for(&tool)?;
    if installed(tool.clone()).await? == serde_json::Value::Bool(true) {
        return Ok(serde_json::json!({ "installed": true }));
    }
    let url = tool_url(&tool).await?;
    Ok(serde_json::json!({
        "installed": false,
        "url": url,
        "publisher": spec.publisher,
    }))
}

/// Port of `install` (`install.ts:87`).
pub async fn install(
    tool: String,
    confirmed: serde_json::Value,
) -> Result<serde_json::Value, String> {
    if !cfg!(target_os = "windows") {
        return Ok(serde_json::json!({
            "ok": false,
            "message": format!("Automatic {tool} installation is Windows-only. Install it with your system package manager, then choose the mode again.")
        }));
    }
    if confirmed != serde_json::Value::Bool(true) {
        return Ok(
            serde_json::json!({ "ok": false, "message": "Installation needs your confirmation." }),
        );
    }
    let spec = spec_for(&tool)?;
    if installed(tool.clone()).await? == serde_json::Value::Bool(true) {
        return Ok(
            serde_json::json!({ "ok": true, "message": format!("{tool} is already installed.") }),
        );
    }

    let url = tool_url(&tool).await?;
    let response = reqwest::get(&url).await.map_err(|e| e.to_string())?;
    if !response.status().is_success() {
        return Ok(serde_json::json!({
            "ok": false,
            "message": format!("Download failed (HTTP {}).", response.status().as_u16())
        }));
    }
    let data = response.bytes().await.map_err(|e| e.to_string())?;
    if data.len() < 1_000_000 || data.len() > 300_000_000 {
        return Ok(serde_json::json!({
            "ok": false,
            "message": "The download has an unexpected size; nothing was installed."
        }));
    }

    let dir = downloads_dir();
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let file = dir.join(spec.file);
    std::fs::write(&file, &data).map_err(|e| e.to_string())?;
    let fstr = file.to_string_lossy().into_owned();

    let sig_ps = format!(
        "$s = Get-AuthenticodeSignature -LiteralPath '{fstr}'; \"$($s.Status)|$($s.SignerCertificate.Subject)\""
    );
    let (sig_ok, sig_out) = run_cmd("powershell", &["-NoProfile", "-Command", &sig_ps], 60_000);
    let mut parts = sig_out.trim().splitn(2, '|');
    let status = parts.next().unwrap_or("");
    let subject = parts.next().unwrap_or("");
    if !sig_ok || status != "Valid" || !check_signer(&tool, subject) {
        let who = if tool == "WARP" {
            "Cloudflare"
        } else {
            "WireGuard LLC"
        };
        return Ok(serde_json::json!({
            "ok": false,
            "message": format!("The downloaded file is not signed by {who}; nothing was installed.")
        }));
    }

    let msi = format!(
        "Start-Process -FilePath msiexec.exe -ArgumentList '/i','{fstr}','/qn','/norestart' -Verb RunAs -Wait -PassThru | ForEach-Object {{ $_.ExitCode }}"
    );
    let (ran_ok, _) = run_cmd("powershell", &["-NoProfile", "-Command", &msi], 600_000);
    if !ran_ok || installed(tool.clone()).await? != serde_json::Value::Bool(true) {
        return Ok(serde_json::json!({
            "ok": false,
            "message": format!("{tool} was not installed (UAC refused or the installer failed).")
        }));
    }
    Ok(serde_json::json!({ "ok": true, "message": format!("{tool} installed.") }))
}

#[cfg(test)]
mod tests {
    use super::install;

    #[test]
    fn refuses_unconfirmed_install() {
        let res =
            futures::executor::block_on(install("WARP".into(), serde_json::json!(false))).unwrap();
        assert_eq!(res["ok"], false);
    }
}
