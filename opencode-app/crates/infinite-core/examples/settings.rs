// Every field the Settings window writes, exercised against a throwaway host dir so the real
// `infinite.json` is never touched. Prints PASS/FAIL per check and exits non-zero on a failure.
//
// `cargo run -p infinite-core --example settings`

use infinite_core::host::HostPaths;
use serde_json::json;
use std::path::PathBuf;

fn field(v: &serde_json::Value, key: &str) -> String {
    v.get(key)
        .map(|x| match x.as_str() {
            Some(s) => s.to_string(),
            None => x.to_string(),
        })
        .unwrap_or_default()
}

fn check(name: &str, ok: bool, got: String) {
    println!("{} {name}: {got}", if ok { "PASS" } else { "FAIL" });
    if !ok {
        std::process::exit(1);
    }
}

fn main() {
    let root: PathBuf = std::env::temp_dir().join("oc-settings-probe");
    let data = root.join("data");
    let state = root.join("state");
    let user = root.join("user");
    let _ = std::fs::remove_dir_all(&root);
    for dir in [&data, &state, &user] {
        std::fs::create_dir_all(dir).expect("temp dir");
    }
    infinite_core::host::set_host_paths(HostPaths {
        user_data_dir: Some(user),
        state_dir: Some(state),
        data_dir: Some(data),
        ..Default::default()
    });

    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .expect("runtime");
    rt.block_on(async move {
        let start = infinite_core::engine::get_options().unwrap_or_else(|_| json!({}));
        check("default auto", start["auto"].as_bool() == Some(true), format!("{}", start["auto"]));
        check("default attempts", start["attempts"].as_i64() == Some(15), field(&start, "attempts"));

        // Everything the Settings window saves, including the junk a person can type.
        infinite_core::engine::set_options(json!({
            "auto": false,
            "fast": true,
            "attempts": 7,
            "country": "es",
            "custom": "http://192.0.2.10:3128\n\nhttp://192.0.2.10:3128\nnot a proxy",
            "rotateUrl": "nope",
            "socks": "127.0.0.1:1080\n127.0.0.1:1080\ngarbage",
            "chain": "tor, proxy",
            "vpnLocations": "se, de; nl",
            "warpEngine": "client",
        }))
        .await
        .expect("set_options");

        let saved = infinite_core::engine::get_options().unwrap_or_else(|_| json!({}));
        check("auto persisted", saved["auto"].as_bool() == Some(false), field(&saved, "auto"));
        check("fast persisted", saved["fast"].as_bool() == Some(true), field(&saved, "fast"));
        check("attempts clamped", saved["attempts"].as_i64() == Some(15), field(&saved, "attempts"));
        check("country upper", field(&saved, "country") == "ES", field(&saved, "country"));
        check(
            "proxy list cleaned",
            field(&saved, "custom") == "http://192.0.2.10:3128",
            field(&saved, "custom").replace('\n', " | "),
        );
        check("bad rotate url dropped", field(&saved, "rotateUrl").is_empty(), field(&saved, "rotateUrl"));
        let socks: Vec<&str> = field(&saved, "socks").leak().split('\n').collect();
        check(
            "socks deduped",
            socks.len() == 1 && socks[0].ends_with("127.0.0.1:1080"),
            socks.join(" | "),
        );
        check("old chain key ignored", saved.get("chain").is_none(), field(&saved, "chain"));
        check("vpn norm", field(&saved, "vpnLocations") == "se, de, nl", field(&saved, "vpnLocations"));
        check("warp engine", field(&saved, "warpEngine") == "client", field(&saved, "warpEngine"));

        // A bad country and a bad VPN list must not stick.
        infinite_core::engine::set_options(json!({
            "auto": false,
            "fast": true,
            "attempts": 15,
            "country": "Spain",
            "custom": "http://192.0.2.10:3128",
            "rotateUrl": "",
            "socks": "127.0.0.1:1080",
            "vpnLocations": "se, de, nl",
            "warpEngine": "client",
        }))
        .await
        .expect("set_options 2");
        let saved = infinite_core::engine::get_options().unwrap_or_else(|_| json!({}));
        check("bad country dropped", field(&saved, "country").is_empty(), field(&saved, "country"));

        // Each mode must hand the CLI the address it promises.
        for (mode, expect_service, expect_proxy) in [
            ("NONE", "", ""),
            ("TOR", "http://127.0.0.1:18118", "http://127.0.0.1:18118"),
            ("WARP", "http://127.0.0.1:18120", "http://127.0.0.1:18120"),
            ("PROXY", "http://127.0.0.1:18120", "http://127.0.0.1:18120"),
            ("SOCKS", "http://127.0.0.1:18119", "http://127.0.0.1:18119"),
        ] {
            infinite_core::engine::set_mode(mode.into()).await.expect("set_mode");
            let service = infinite_core::engine::service_env().unwrap_or_default();
            let proxy = infinite_core::engine::proxy_env().unwrap_or_default();
            let svc = format!("{}", service["HTTPS_PROXY"].as_str().unwrap_or(""));
            let px = format!("{}", proxy["HTTPS_PROXY"].as_str().unwrap_or(""));
            check(&format!("env {mode} service"), svc == expect_service, svc);
            check(&format!("env {mode} proxy"), px == expect_proxy, px);
        }

        let cleared = infinite_core::engine::clear_burned().await.unwrap_or_else(|e| json!({ "error": e }));
        check("clear burned", cleared["ok"].as_bool() == Some(true), field(&cleared, "message"));

        let fetched = infinite_core::engine::fetch_list("http://127.0.0.1:1/list.txt".into())
            .await
            .unwrap_or_else(|e| json!({ "ok": false, "message": e }));
        check("dead list is honest", fetched["ok"].as_bool() == Some(false), field(&fetched, "ok"));

        let _ = infinite_core::engine::set_mode("NONE".into()).await;
        println!("settings probe done");
    });
}