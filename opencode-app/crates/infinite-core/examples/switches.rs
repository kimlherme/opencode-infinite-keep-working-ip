// Drives the mode buttons the way a user clicks them, and prints what each click cost.
//
// `cargo run -p infinite-core --example switches`

use std::net::{SocketAddr, TcpStream};
use std::time::{Duration, Instant};

fn listening(port: u16) -> bool {
    let addr = SocketAddr::from(([127, 0, 0, 1], port));
    TcpStream::connect_timeout(&addr, Duration::from_millis(150)).is_ok()
}

fn ports() -> String {
    let mut live = Vec::new();
    for (name, port) in [("warp", 40001u16), ("tor", 19050), ("tor-ctl", 19051), ("tor-http", 18118)] {
        if listening(port) {
            live.push(format!("{name}:{port}"));
        }
    }
    if live.is_empty() { "-".to_string() } else { live.join(" ") }
}

fn main() {
    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .expect("runtime");
    rt.block_on(async {
        let steps = ["NONE", "TOR", "TOR", "WARP", "TOR", "WARP", "NONE"];
        for mode in steps {
            let started = Instant::now();
            let value = infinite_core::engine::switch_mode(mode.to_string())
                .await
                .unwrap_or_else(|e| serde_json::json!({ "ok": false, "message": e }));
            println!(
                "{mode:<6} {:>6} ms  ok={:<5} cached={:<5} ip={:<40} ports=[{}]  {}",
                started.elapsed().as_millis(),
                value["ok"].as_bool().unwrap_or(false),
                value["cached"].as_bool().unwrap_or(false),
                value["ip"].as_str().unwrap_or(""),
                ports(),
                value["message"].as_str().unwrap_or(""),
            );
        }
    });
}