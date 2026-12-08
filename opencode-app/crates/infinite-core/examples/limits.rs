// Does the free limit actually reset when the IP changes? For each route: probe the free model,
// burn the allowance until it answers "limit", press New IP, probe again. Uses the same engine
// calls the buttons use and the same CLI the app runs, with the machine's real sign-in.
//
// `cargo run -p infinite-core --example limits`   (LIMIT_BURNS=3 to change the burn attempts)

use std::process::{Command, Stdio};
use std::time::Duration;

const MODEL: &str = "opencode/deepseek-v4.1-flash-free";

fn cli() -> String {
    if let Ok(path) = std::env::var("OPENCODE_CLI") {
        return path;
    }
    let appdata = std::env::var("APPDATA").unwrap_or_default();
    let root = std::path::Path::new(&appdata).join("rune-opencode").join("cli");
    let mut best: Option<String> = None;
    if let Ok(entries) = std::fs::read_dir(&root) {
        for entry in entries.flatten() {
            let exe = entry.path().join("opencode-cli.exe");
            if exe.exists() {
                best = Some(exe.to_string_lossy().into_owned());
            }
        }
    }
    best.unwrap_or_default()
}

fn looks_limited(text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    lower.contains("free limit")
        || lower.contains("limit reached")
        || lower.contains("usage limit")
        || lower.contains("too many requests")
        || lower.contains("rate limit")
}

fn field(v: &serde_json::Value, key: &str) -> String {
    v.get(key)
        .map(|x| match x.as_str() {
            Some(s) => s.to_string(),
            None => x.to_string(),
        })
        .unwrap_or_default()
}

/// One real model call through the current route: the engine's proxy env, the app's CLI.
async fn say(prompt: String) -> String {
    let exe = cli();
    if exe.is_empty() {
        return "no-cli".into();
    }
    let mut env_map = match infinite_core::engine::proxy_env() {
        Ok(serde_json::Value::Object(m)) => m,
        _ => serde_json::Map::new(),
    };
    // LIMIT_PROXY=http://127.0.0.1:18121 skips the shared gate port: with the app open, that port is
    // the app's own gate and would carry the probe over the app's route instead of this run's.
    // LIMIT_PROXY=upstream uses the route's own upstream (not the gate), whatever the mode.
    let wanted = std::env::var("LIMIT_PROXY").ok().and_then(|p| {
        if p == "upstream" { infinite_core::engine::upstream_url() } else { Some(p) }
    });
    if let Some(p) = wanted {
        for k in ["HTTP_PROXY", "HTTPS_PROXY", "http_proxy", "https_proxy"] {
            env_map.insert(k.into(), serde_json::Value::String(p.clone()));
        }
    }
    let res = tokio::task::spawn_blocking(move || {
        let mut cmd = Command::new(exe);
        cmd.args(["run", "--standalone", "--archived", "-m", MODEL, &prompt])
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
            return (false, String::new(), String::new());
        };
        let deadline = std::time::Instant::now() + Duration::from_secs(240);
        let ok = loop {
            match child.try_wait() {
                Ok(Some(s)) => break s.success(),
                Ok(None) if std::time::Instant::now() < deadline => {
                    std::thread::sleep(Duration::from_millis(100));
                }
                _ => {
                    let _ = child.kill();
                    let _ = child.wait();
                    break false;
                }
            }
        };
        use std::io::Read;
        let mut out = String::new();
        let mut err = String::new();
        if let Some(mut s) = child.stdout.take() {
            let _ = s.read_to_string(&mut out);
        }
        if let Some(mut s) = child.stderr.take() {
            let _ = s.read_to_string(&mut err);
        }
        (ok, out, err)
    })
    .await
    .unwrap_or((false, String::new(), String::new()));
    let (ok, out, err) = res;
    if looks_limited(&out) || looks_limited(&err) {
        return "limit".into();
    }
    if ok && out.to_ascii_lowercase().contains("pong") {
        return "ok".into();
    }
    "failed".into()
}

fn long_prompt() -> String {
    let body = "Write one short sentence about the sea and then stop. ".repeat(120);
    format!("Reply with the single word pong, then repeat the text below exactly. {body}")
}

fn main() {
    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .expect("runtime");
    rt.block_on(async {
        let burns: usize = std::env::var("LIMIT_BURNS")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(3);
        println!("model {MODEL} · burn attempts {burns} · cli {}", cli());
        // The route the person had is put back at the end; None cannot change the IP, so it is not tested.
        let before = infinite_core::engine::get_mode()
            .ok()
            .and_then(|v| v.as_str().map(ToOwned::to_owned))
            .unwrap_or_else(|| "NONE".into());
        let socks = infinite_core::engine::get_options()
            .ok()
            .is_some_and(|o| !field(&o, "socks").trim().is_empty());
        // LIMIT_MODES=TOR,WARP tests only those routes.
        let only = std::env::var("LIMIT_MODES").unwrap_or_default().to_ascii_uppercase();
        let modes: Vec<&str> = [
            "WARP",
            "TOR",
            "PROXY",
            "PSIPHON",
            "LANTERN",
            "URNETWORK",
        ]
            .into_iter()
            .chain(socks.then_some("SOCKS"))
            .filter(|m| only.is_empty() || only.split(',').any(|o| o.trim() == *m))
            .collect();
        for mode in modes {
            let switched = infinite_core::engine::switch_mode(mode.into())
                .await
                .unwrap_or_else(|e| serde_json::json!({ "ok": false, "message": e }));
            let ip0 = infinite_core::engine::check_ip()
                .await
                .map(|v| field(&v, "ip"))
                .unwrap_or_default();
            // LIMIT_EVERY=N: press New IP before each of N heavy requests, and log every exit IP and result.
            if let Some(n) = std::env::var("LIMIT_EVERY").ok().and_then(|v| v.parse::<usize>().ok()) {
                let mut seen = std::collections::HashSet::new();
                let mut good = 0;
                for i in 1..=n {
                    let res = infinite_core::engine::new_ip()
                        .await
                        .unwrap_or_else(|e| serde_json::json!({ "ok": false, "message": e }));
                    let ip = field(&res, "ip");
                    let state = say(long_prompt()).await;
                    good += usize::from(state == "ok");
                    println!("        req {i}: rotate={} ip={ip} new={} probe={state}", field(&res, "ok"), seen.insert(ip.clone()));
                }
                println!("{mode:<7} every: {good}/{n} ok, {} distinct IPs (start {ip0})", seen.len());
                continue;
            }
            let mut state = say("Reply with exactly the word: pong".into()).await;
            let mut burnt = 0;
            while state == "ok" && burnt < burns {
                burnt += 1;
                state = say(long_prompt()).await;
            }
            let attempts: usize = std::env::var("LIMIT_ATTEMPTS")
                .ok()
                .and_then(|v| v.parse().ok())
                .unwrap_or(4);
            let mut after = "not limited, nothing to reset".to_string();
            if state == "limit" {
                let mut tries = 0;
                let mut last_ip = String::new();
                while tries < attempts && state == "limit" {
                    tries += 1;
                    let res = infinite_core::engine::new_ip()
                        .await
                        .unwrap_or_else(|e| serde_json::json!({ "ok": false, "message": e }));
                    last_ip = field(&res, "ip");
                    state = say("Reply with exactly the word: pong".into()).await;
                    println!(
                        "        press {tries}: ok={} ip={last_ip} probe={state} msg={}",
                        field(&res, "ok"),
                        field(&res, "message").chars().take(60).collect::<String>(),
                    );
                }
                after = format!("new_ip presses={tries} ip={last_ip} probe={state}");
            }
            println!(
                "{mode:<7} switch={} ip={} first={state} burns={burnt} -> {after}",
                field(&switched, "ok"),
                ip0,
            );
        }
        // Only this run's own tunnels are put down. Reconnecting the saved route here started a second
        // wireproxy on the app's port while the app was using it.
        let _ = infinite_core::engine::leave_mode(
            infinite_core::engine::get_mode()
                .ok()
                .and_then(|v| v.as_str().map(ToOwned::to_owned))
                .unwrap_or_default(),
"NONE".into()).await;
        let _ = infinite_core::engine::shutdown_children();
        let _ = infinite_core::engine::set_mode(before).await;
        println!("cleanup done");
    });
}
