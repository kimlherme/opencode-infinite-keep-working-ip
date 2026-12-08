// Exercises the bar's action buttons at the level they actually do work: rotate, check IP,
// clear burned entries, and the environment the sidecar is restarted with.
//
// `cargo run -p infinite-core --example actions`

fn field(v: &serde_json::Value, key: &str) -> String {
    v.get(key)
        .map(|x| match x.as_str() {
            Some(s) => s.to_string(),
            None => x.to_string(),
        })
        .unwrap_or_default()
}

fn main() {
    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .expect("runtime");
    rt.block_on(async {
        for mode in ["TOR", "WARP", "PROXY", "SOCKS", "NONE"] {
            let switched = infinite_core::engine::switch_mode(mode.into())
                .await
                .unwrap_or_else(|e| serde_json::json!({ "ok": false, "message": e }));
            let env = infinite_core::engine::service_env().unwrap_or(serde_json::json!({}));
            println!(
                "{mode:<5} ok={:<5} {:>6} ms  sidecar HTTPS_PROXY={}",
                field(&switched, "ok"),
                field(&switched, "ms"),
                if field(&env, "HTTPS_PROXY").is_empty() {
                    "(none)".to_string()
                } else {
                    field(&env, "HTTPS_PROXY")
                },
            );
        }

        let started = std::time::Instant::now();
        let rotated = infinite_core::engine::rotate("TOR".into())
            .await
            .unwrap_or_else(|e| serde_json::json!({ "ok": false, "message": e }));
        println!(
            "rotate TOR  ok={} {} ms  ip={}  {}",
            field(&rotated, "ok"),
            started.elapsed().as_millis(),
            field(&rotated, "ip"),
            field(&rotated, "message"),
        );

        let checked = infinite_core::engine::check_ip()
            .await
            .unwrap_or_else(|e| serde_json::json!({ "ok": false, "message": e }));
        println!("check_ip   ok={} ip={}", field(&checked, "ok"), field(&checked, "ip"));

        let cleared = infinite_core::engine::clear_burned()
            .await
            .unwrap_or_else(|e| serde_json::json!({ "ok": false, "message": e }));
        println!("clear_burned {}", field(&cleared, "message"));

        let none = infinite_core::engine::switch_mode("NONE".into()).await;
        println!("cleanup    {}", none.map(|v| field(&v, "message")).unwrap_or_default());
    });
}