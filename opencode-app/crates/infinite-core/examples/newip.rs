// "New IP" end to end: one press on each route hands out a different address and leaves the
// session exactly where it was. Runs on throwaway host dirs, so the real auth.json is never read.
//
// `cargo run -p infinite-core --example newip`

use infinite_core::host::HostPaths;
use std::path::PathBuf;

fn field(v: &serde_json::Value, key: &str) -> String {
    v.get(key)
        .map(|x| match x.as_str() {
            Some(s) => s.to_string(),
            None => x.to_string(),
        })
        .unwrap_or_default()
}

fn main() {
    let root: PathBuf = std::env::temp_dir().join("oc-newip-probe");
    let data = root.join("data");
    let state = root.join("state");
    let user = root.join("user");
    let _ = std::fs::remove_dir_all(&root);
    for dir in [&data, &state, &user] {
        std::fs::create_dir_all(dir).expect("temp dir");
    }
    infinite_core::host::set_host_paths(HostPaths {
        user_data_dir: Some(user),
        state_dir: Some(state.clone()),
        data_dir: Some(data.clone()),
        ..Default::default()
    });

    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .expect("runtime");
    rt.block_on(async move {
        let auth = data.join("auth.json");
        let marker = "{\"probe\":\"newip\"}";
        std::fs::write(&auth, marker).expect("seed auth.json");

        for mode in ["TOR", "WARP", "PROXY"] {
            let switched = infinite_core::engine::switch_mode(mode.into())
                .await
                .unwrap_or_else(|e| serde_json::json!({ "ok": false, "message": e }));
            let before = infinite_core::engine::check_ip()
                .await
                .unwrap_or_else(|e| serde_json::json!({ "ok": false, "message": e }));
            let started = std::time::Instant::now();
            let first = infinite_core::engine::new_ip()
                .await
                .unwrap_or_else(|e| serde_json::json!({ "ok": false, "message": e }));
            let ms = started.elapsed().as_millis();
            let after = infinite_core::engine::check_ip()
                .await
                .unwrap_or_else(|e| serde_json::json!({ "ok": false, "message": e }));
            let changed = !field(&before, "ip").is_empty()
                && field(&before, "ip") != field(&after, "ip");
            let session_kept = std::fs::read_to_string(&auth).ok().as_deref() == Some(marker);
            println!(
                "{mode:<7} connected={} new_ip={} {} ms  ip_before={} ip_after={} different={} session_kept={}",
                field(&switched, "ok"),
                field(&first, "ok"),
                ms,
                field(&before, "ip"),
                field(&after, "ip"),
                changed,
                session_kept,
            );
            println!("        message: {}", field(&first, "message"));

            // A second press has to move again, not sit on the address it just handed out.
            let again = infinite_core::engine::new_ip()
                .await
                .unwrap_or_else(|e| serde_json::json!({ "ok": false, "message": e }));
            let third = infinite_core::engine::check_ip()
                .await
                .unwrap_or_else(|e| serde_json::json!({ "ok": false, "message": e }));
            println!(
                "        again: ok={} ip={} moved_again={}",
                field(&again, "ok"),
                field(&third, "ip"),
                field(&after, "ip") != field(&third, "ip"),
            );
        }

        // Nothing connected: one press has to connect the Auto route and leave a working address.
        let none = infinite_core::engine::switch_mode("NONE".into()).await;
        let idle = infinite_core::engine::check_ip()
            .await
            .unwrap_or_else(|e| serde_json::json!({ "ok": false, "message": e }));
        let started = std::time::Instant::now();
        let from_none = infinite_core::engine::new_ip()
            .await
            .unwrap_or_else(|e| serde_json::json!({ "ok": false, "message": e }));
        let ms = started.elapsed().as_millis();
        println!(
            "NONE    disconnected={} new_ip={} {} ms  mode_now={} ip={} message={}",
            field(&none.unwrap_or(serde_json::Value::Null), "ok"),
            field(&from_none, "ok"),
            ms,
            field(&from_none, "mode"),
            field(&from_none, "ip"),
            field(&from_none, "message"),
        );
        println!("        idle ip: {}", field(&idle, "ip"));

        let done = infinite_core::engine::switch_mode("NONE".into()).await;
        println!(
            "cleanup {}",
            done.map(|v| field(&v, "message")).unwrap_or_default()
        );
    });
}
