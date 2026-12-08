// Two clicks in the same second: the newest one has to win, and the stale one must say so
// instead of opening a second tunnel on the port the new mode needs.
//
// `cargo run -p infinite-core --example switch-race`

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
        let first = tokio::spawn(async { infinite_core::engine::switch_mode("TOR".into()).await });
        // Let the Tor click reach the switch lock, then click WARP while it runs.
        tokio::time::sleep(std::time::Duration::from_millis(300)).await;
        let second = infinite_core::engine::switch_mode("WARP".into()).await;
        let first = first.await.expect("join").expect("switch");
        let second = second.expect("switch");

        println!(
            "first  ok={} superseded={} mode={} message={}",
            field(&first, "ok"),
            field(&first, "superseded"),
            field(&first, "mode"),
            field(&first, "message"),
        );
        println!(
            "second ok={} superseded={} mode={} ip={} message={}",
            field(&second, "ok"),
            field(&second, "superseded"),
            field(&second, "mode"),
            field(&second, "ip"),
            field(&second, "message"),
        );
        println!("saved mode: {}", infinite_core::engine::get_mode().unwrap_or_default());
        let back = infinite_core::engine::switch_mode("NONE".into()).await;
        println!("cleanup: {}", back.map(|v| field(&v, "message")).unwrap_or_default());
    });
}