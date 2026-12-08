// Switches to a mode and keeps it open, so anything else on this machine can be pointed at the
// tunnel while it is up. Prints the proxy endpoints the mode exposes and exits after N seconds.
//
// `cargo run -p infinite-core --example hold -- TOR 45`

use std::time::Duration;

fn field(v: &serde_json::Value, key: &str) -> String {
    v.get(key)
        .map(|x| match x.as_str() {
            Some(s) => s.to_string(),
            None => x.to_string(),
        })
        .unwrap_or_default()
}

fn main() {
    let mut args = std::env::args().skip(1);
    let mode = args.next().unwrap_or_else(|| "TOR".into()).to_uppercase();
    let secs: u64 = args
        .next()
        .and_then(|s| s.parse().ok())
        .unwrap_or(45);
    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .expect("runtime");
    rt.block_on(async move {
        let started = std::time::Instant::now();
        let value = infinite_core::engine::switch_mode(mode.clone())
            .await
            .unwrap_or_else(|e| serde_json::json!({ "ok": false, "message": e }));
        println!(
            "mode={mode} ok={} ip={} ms={} message={}",
            field(&value, "ok"),
            field(&value, "ip"),
            started.elapsed().as_millis(),
            field(&value, "message"),
        );
        println!("endpoints: http=127.0.0.1:18118 socks5=127.0.0.1:19050 gate=127.0.0.1:18120 warp=127.0.0.1:40001 socks-mode=127.0.0.1:18119");
        println!("holding for {secs}s");
        tokio::time::sleep(Duration::from_secs(secs)).await;
        let none = infinite_core::engine::switch_mode("NONE".into()).await;
        println!("closed: {}", none.map(|v| field(&v, "message")).unwrap_or_default());
    });
}