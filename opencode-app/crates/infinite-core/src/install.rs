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

/// The common name as a whole attribute, quoted or not. A plain `contains` accepted any subject
/// whose CN merely started with the company name, so a certificate issued for a different entity
/// called `Cloudflare, Inc …` passed the check.
fn has_cn(subject: &str, name: &str) -> bool {
    for needle in [format!("CN={name}"), format!("CN=\"{name}\"")] {
        let mut from = 0;
        while let Some(idx) = subject[from..].find(&needle) {
            let start = from + idx;
            let end = start + needle.len();
            let before_ok = start == 0
                || subject[..start].ends_with(',')
                || subject[..start].ends_with('\n')
                || subject[..start].ends_with(' ');
            let rest = &subject[end..];
            let after_ok = rest.is_empty() || rest.starts_with(',') || rest.starts_with('\n');
            if before_ok && after_ok {
                return true;
            }
            from = end;
        }
    }
    false
}

fn check_signer(tool: &str, subject: &str) -> bool {
    match tool {
        "WARP" => has_cn(subject, "Cloudflare, Inc"),
        "WIREGUARD" => has_cn(subject, "WireGuard LLC"),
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
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(300))
        .build()
        .map_err(|e| e.to_string())?;
    let mut response = client.get(&url).send().await.map_err(|e| e.to_string())?;
    if !response.status().is_success() {
        return Ok(serde_json::json!({
            "ok": false,
            "message": format!("Download failed (HTTP {}).", response.status().as_u16())
        }));
    }
    // Capped while it streams: an installer is between 1 MB and 300 MB, and a stalled or hostile
    // response must not be buffered whole before its length is looked at.
    let mut data: Vec<u8> = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|e| e.to_string())? {
        if data.len() + chunk.len() > 300_000_000 {
            return Ok(serde_json::json!({
                "ok": false,
                "message": "The download has an unexpected size; nothing was installed."
            }));
        }
        data.extend_from_slice(&chunk);
    }
    if data.len() < 1_000_000 {
        return Ok(serde_json::json!({
            "ok": false,
            "message": "The download has an unexpected size; nothing was installed."
        }));
    }

    let dir = downloads_dir();
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let file = dir.join(spec.file);
    std::fs::write(&file, &data).map_err(|e| e.to_string())?;
    // A checked installer is dead weight: dropping this removes it on every return path below, so
    // a failed verification or a refused UAC never leaves a 300 MB file behind.
    struct Discard(PathBuf);
    impl Drop for Discard {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(&self.0);
        }
    }
    let _discard = Discard(file.clone());
    // Inside a PowerShell single-quoted string, an apostrophe is escaped by doubling it.
    let fq = file.to_string_lossy().replace('\'', "''");

    let sig_ps = format!(
        "$s = Get-AuthenticodeSignature -LiteralPath '{fq}'; \"$($s.Status)|$($s.SignerCertificate.Subject)\""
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

    // One argument string, with the path quoted inside it: `Start-Process -ArgumentList` joins an
    // array with single spaces and adds no quoting of its own, so an unquoted path under a profile
    // such as `C:\Users\John Smith` reaches msiexec as two arguments and the install fails with
    // 1619 ("This installation package could not be opened").
    //
    // The PID goes to a file before the wait, because run_cmd can only kill the PowerShell it
    // started: on a timeout the elevated msiexec it launched kept installing while this function
    // reported failure and queried `installed()` mid-install.
    let pid_file = dir.join("msiexec.pid");
    let pid_path = pid_file.to_string_lossy().into_owned();
    let msi = format!(
        "$p = Start-Process -FilePath msiexec.exe -ArgumentList '/i \"{fq}\" /qn /norestart' -Verb RunAs -PassThru; Set-Content -LiteralPath '{pid_path}' -Value $p.Id; $p.WaitForExit(); $p.ExitCode"
    );
    let (ran_ok, _) = run_cmd("powershell", &["-NoProfile", "-Command", &msi], 600_000);
    if !ran_ok {
        if let Ok(text) = std::fs::read_to_string(&pid_file)
            && let Ok(pid) = text.trim().parse::<u32>()
        {
            let _ = run_cmd("taskkill", &["/F", "/T", "/PID", &pid.to_string()], 30_000);
        }
    }
    let _ = std::fs::remove_file(&pid_file);
    if !ran_ok || installed(tool.clone()).await? != serde_json::Value::Bool(true) {
        let _ = std::fs::remove_file(&file);
        return Ok(serde_json::json!({
            "ok": false,
            "message": format!("{tool} was not installed (UAC refused or the installer failed).")
        }));
    }
    let _ = std::fs::remove_file(&file);
    Ok(serde_json::json!({ "ok": true, "message": format!("{tool} installed.") }))
}

#[cfg(test)]
mod tests {
    use super::{check_signer, install};

    #[test]
    fn signer_must_be_the_whole_common_name() {
        assert!(check_signer("WARP", r#"CN="Cloudflare, Inc", O="Cloudflare, Inc.", C=US"#));
        assert!(check_signer("WARP", "CN=Cloudflare, Inc, O=Cloudflare, C=US"));
        assert!(check_signer("WIREGUARD", "CN=WireGuard LLC, O=WireGuard LLC, C=US"));
        // Right prefix, different entity.
        assert!(!check_signer("WARP", "CN=Cloudflare, Inc Malware"));
        assert!(!check_signer("WARP", "CN=Cloudflare, Income"));
        assert!(!check_signer("WIREGUARD", "CN=WireGuard LLCX"));
        assert!(!check_signer("WARP", "CN=Someone Else"));
    }

    #[test]
    fn refuses_unconfirmed_install() {
        let res =
            futures::executor::block_on(install("WARP".into(), serde_json::json!(false))).unwrap();
        assert_eq!(res["ok"], false);
    }
}
