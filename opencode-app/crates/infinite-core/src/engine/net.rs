#![forbid(unsafe_code)]

use super::{GATE_PORT, SOCKS_HTTP, TOR_SOCKS, decode_percent, load_saved, st, upstream_url};
use base64::{Engine, engine::general_purpose::STANDARD};
use std::io::{Read, Write};
use std::net::{Shutdown, TcpListener, TcpStream, ToSocketAddrs};
#[cfg(target_os = "windows")]
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};

const GATE_WAIT_MS: u64 = 75_000;
/// Enough for any CONNECT head the gate has to read; a peer that sends more before ending its
/// headers is dropped instead of buffered forever.
const GATE_HEAD_MAX: usize = 64 * 1024;
const TOR_HOLD_MS: u64 = 60_000;

pub(super) fn on_path(name: &str) -> String {
    if let Ok(path_env) = std::env::var("PATH") {
        for entry in std::env::split_paths(&path_env) {
            let p = entry.join(name);
            if p.exists() {
                return p.to_string_lossy().into_owned();
            }
        }
    }
    name.to_string()
}

pub(super) fn run_clean(file: &str, args: &[&str], timeout_ms: u64) -> (bool, String) {
    let mut cmd = Command::new(file);
    cmd.args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    for k in [
        "HTTP_PROXY",
        "HTTPS_PROXY",
        "ALL_PROXY",
        "http_proxy",
        "https_proxy",
        "all_proxy",
    ] {
        cmd.env_remove(k);
    }
    #[cfg(target_os = "windows")]
    cmd.creation_flags(0x0800_0000);
    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) => {
            if file == "curl" && e.kind() == std::io::ErrorKind::NotFound {
                CURL_MISSING.store(true, Ordering::Relaxed);
            }
            return (false, String::new());
        }
    };
    if file == "curl" {
        CURL_MISSING.store(false, Ordering::Relaxed);
    }
    let deadline = Instant::now() + Duration::from_millis(timeout_ms);
    let ok = loop {
        match child.try_wait() {
            Ok(Some(s)) => break s.success(),
            Ok(None) if Instant::now() < deadline => {
                std::thread::sleep(Duration::from_millis(20));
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

pub(super) async fn run_clean_async(
    file: impl Into<String>,
    args: &[&str],
    timeout_ms: u64,
) -> (bool, String) {
    let file_owned = file.into();
    let args_owned: Vec<String> = args.iter().map(|s| (*s).to_string()).collect();
    tokio::task::spawn_blocking(move || {
        let refs: Vec<&str> = args_owned.iter().map(String::as_str).collect();
        run_clean(&file_owned, &refs, timeout_ms)
    })
    .await
    .unwrap_or((false, String::new()))
}

static CURL_MISSING: AtomicBool = AtomicBool::new(false);

/// The last try to start curl failed because it is not installed (or not on PATH).
pub(super) fn curl_missing() -> bool {
    CURL_MISSING.load(Ordering::Relaxed)
}

const IPIFY: &str = "https://api.ipify.org";

/// The exit IP through `proxy` (none: direct): Cloudflare's trace, then ipify once if that fails.
/// The `warp=` check stays on the Cloudflare trace (see `warp::trace_warp`).
pub(super) async fn exit_ip(proxy: Option<&str>, secs: &str, timeout_ms: u64) -> Option<String> {
    let mut args = vec!["-s", "-m", secs];
    if let Some(p) = proxy {
        args.extend_from_slice(&["-x", p]);
    }
    let (ok, out) = run_clean_async("curl", &[&args[..], &[super::TRACE]].concat(), timeout_ms).await;
    if let Some(ip) = parse_trace_field(&out, "ip").filter(|_| ok) {
        return Some(ip);
    }
    let (ok, out) = run_clean_async("curl", &[&args[..], &[IPIFY]].concat(), timeout_ms).await;
    if ok { parse_ipify(&out) } else { None }
}

/// ipify answers with the bare address; anything else (an error page, a captive portal) is no IP.
fn parse_ipify(out: &str) -> Option<String> {
    out.trim().parse::<std::net::IpAddr>().ok().map(|ip| ip.to_string())
}

pub(super) fn parse_trace_field(out: &str, key: &str) -> Option<String> {
    let prefix = format!("{key}=");
    out.lines()
        .find_map(|l| l.strip_prefix(&prefix))
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

pub(super) async fn reachable(url_str: &str) -> bool {
    let Ok(parsed) = url::Url::parse(url_str) else {
        return false;
    };
    let Some(host) = parsed.host_str().map(ToOwned::to_owned) else {
        return false;
    };
    let Some(port) = parsed.port_or_known_default() else {
        return false;
    };
    tokio::time::timeout(
        Duration::from_secs(2),
        tokio::net::TcpStream::connect((host.as_str(), port)),
    )
    .await
    .is_ok_and(|res| res.is_ok())
}

fn connect_with_timeout(host: &str, port: u16, timeout: Duration) -> Option<TcpStream> {
    let addrs: Vec<_> = (host, port).to_socket_addrs().ok()?.collect();
    for addr in addrs {
        if let Ok(stream) = TcpStream::connect_timeout(&addr, timeout) {
            return Some(stream);
        }
    }
    None
}

pub(super) fn with_proxy_auth(head: &[u8], url: &url::Url) -> Vec<u8> {
    if url.username().is_empty() {
        return head.to_vec();
    }
    // The offset has to come from the raw bytes: a byte that is not valid UTF-8 becomes three
    // bytes in a lossy copy, and the offset into that copy then points past the original.
    let Some(end) = head.windows(4).position(|w| w == b"\r\n\r\n") else {
        return head.to_vec();
    };
    let u = decode_percent(url.username());
    let p = decode_percent(url.password().unwrap_or(""));
    let auth = STANDARD.encode(format!("{u}:{p}").as_bytes());
    let mut out = Vec::with_capacity(head.len() + auth.len() + 32);
    out.extend_from_slice(&head[..end]);
    out.extend_from_slice(format!("\r\nProxy-Authorization: Basic {auth}").as_bytes());
    out.extend_from_slice(&head[end..]);
    out
}

/// Tags each tracked tunnel so its copy loop can untrack it when it ends.
fn next_stream_id() -> u64 {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

pub(super) fn drop_gate_tunnels() {
    let streams = if let Ok(mut g) = st().lock() {
        std::mem::take(&mut g.gate_streams)
    } else {
        Vec::new()
    };
    for (_, s) in streams {
        let _ = s.shutdown(Shutdown::Both);
    }
}

pub(super) fn drop_tunnels(port: u16) {
    let streams = if let Ok(mut g) = st().lock() {
        g.bridge_streams
            .get_mut(&port)
            .map(std::mem::take)
            .unwrap_or_default()
    } else {
        Vec::new()
    };
    for (_, s) in streams {
        let _ = s.shutdown(Shutdown::Both);
    }
}

pub(super) fn spawn_proxy_gate(listen: u16) {
    {
        let Ok(mut g) = st().lock() else { return };
        if !g.gates.insert(listen) {
            return;
        }
    }
    std::thread::spawn(move || {
        // Rune and the Electron app share this port: when the other app holds it, take it over once it is freed.
        let listener = loop {
            match TcpListener::bind(("127.0.0.1", listen)) {
                Ok(l) => break l,
                Err(_) => std::thread::sleep(Duration::from_secs(2)),
            }
        };
        for stream in listener.incoming().flatten() {
            std::thread::spawn(move || handle_gate_client(stream));
        }
    });
}

/// Reads a client's request head: everything up to and including the blank line, plus whatever
/// arrived in the same read after it (the first tunnel payload).
///
/// One `read` is not enough. A CONNECT whose headers span more than one segment left the tail in the
/// socket: the partial head went upstream without its `Proxy-Authorization` (no `\r\n\r\n` to insert
/// before), and the rest was piped as tunnel payload once the proxy answered, so the proxy read
/// leftover header text as the first bytes of the stream. The bound is generous and finite, so a peer
/// that never ends its headers is dropped instead of buffered forever.
fn read_request_head(client: &mut TcpStream, max: usize) -> Option<Vec<u8>> {
    let mut head = Vec::with_capacity(8192);
    let mut chunk = [0u8; 8192];
    let mut scanned = 0usize;
    loop {
        let n = client.read(&mut chunk).ok()?;
        if n == 0 {
            return None;
        }
        head.extend_from_slice(&chunk[..n]);
        // Only the bytes that are new can hold the boundary; `windows` from the start each time would
        // rescan the whole buffer for every segment. Everything read is kept: a segment that ends the
        // head usually carries the first tunnel payload after it.
        if find_head_end(&head, scanned).is_some() {
            return Some(head);
        }
        scanned = head.len().saturating_sub(3);
        if head.len() >= max {
            return None;
        }
    }
}

/// Index just past the blank line that ends a request head, searching from `from`.
fn find_head_end(buf: &[u8], from: usize) -> Option<usize> {
    let start = from.min(buf.len().saturating_sub(3));
    buf.get(start..)?
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .map(|i| start + i + 4)
}

fn handle_gate_client(mut client: TcpStream) {
    let _ = client.set_read_timeout(Some(Duration::from_secs(10)));
    // The whole head, not one read: a split CONNECT was forwarded without its Proxy-Authorization
    // and its tail ended up as tunnel payload (see `read_request_head`).
    let Some(head) = read_request_head(&mut client, GATE_HEAD_MAX) else {
        return;
    };
    let _ = client.set_read_timeout(None);
    let req_head = head.as_slice();
    // Only a CONNECT is safe to replay: nothing reached the site yet. A plain http:// request goes
    // out once, since a retry could send a POST twice or swallow the site's own 5xx.
    let is_connect = req_head.starts_with(b"CONNECT ");
    let deadline = Instant::now() + Duration::from_millis(GATE_WAIT_MS);
    while Instant::now() < deadline {
        // NONE turns the app's routes off, not the user's own: their proxy if they have one, else
        // direct. It is not a gap between tunnels, so nothing waits.
        let upstream = match upstream_url() {
            None if load_saved().mode == "NONE" => match own_proxy(|k| std::env::var(k).ok()) {
                Some(u) => Some(u),
                // Fail-closed: NONE must not become a direct leak either. Falling through as
                // no-upstream makes the loop hold the request until the deadline, then 502.
                None if load_saved().fail_closed => None,
                None => {
                    gate_direct(client, req_head, is_connect);
                    return;
                }
            },
            other => other,
        };
        let Some(target) = upstream.and_then(|u| url::Url::parse(&u).ok()) else {
            std::thread::sleep(Duration::from_millis(400));
            continue;
        };
        let Some(port) = target.port_or_known_default() else {
            std::thread::sleep(Duration::from_millis(400));
            continue;
        };
        let host = target.host_str().unwrap_or("127.0.0.1");
        // Chaining (PROXY mode): reach the pool proxy through WARP first, then let it carry the
        // request. A loopback pool proxy is already local, so there is nothing to chain through.
        let saved = load_saved();
        if saved.mode == "PROXY"
            && saved.chain_proxies_via_warp
            && !matches!(host, "127.0.0.1" | "localhost" | "::1" | "[::1]")
        {
            match chain_tunnel(req_head, is_connect, &target) {
                Some((stream, reply)) => {
                    splice(client, stream, &reply);
                    return;
                }
                None => {
                    std::thread::sleep(Duration::from_millis(400));
                    continue;
                }
            }
        }
        let Some(mut up) = connect_with_timeout(host, port, Duration::from_secs(5)) else {
            std::thread::sleep(Duration::from_millis(400));
            continue;
        };
        let _ = up.set_write_timeout(Some(Duration::from_secs(10)));
        let _ = up.set_read_timeout(Some(Duration::from_secs(10)));
        let payload = with_proxy_auth(req_head, &target);
        if up.write_all(&payload).is_err() {
            if !is_connect {
                break;
            }
            std::thread::sleep(Duration::from_millis(400));
            continue;
        }
        let mut reply = [0u8; 4096];
        let mut rn = 0;
        if is_connect {
            let Ok(got) = up.read(&mut reply) else {
                std::thread::sleep(Duration::from_millis(400));
                continue;
            };
            if got == 0 {
                std::thread::sleep(Duration::from_millis(400));
                continue;
            }
            let head_str = String::from_utf8_lossy(&reply[..got.min(12)]);
            if head_str.starts_with("HTTP/1.") && head_str.as_bytes().get(9) == Some(&b'5') {
                std::thread::sleep(Duration::from_millis(400));
                continue;
            }
            rn = got;
        }
        splice(client, up, &reply[..rn]);
        return;
    }
    let _ = client.write_all(b"HTTP/1.1 502 Bad Gateway\r\nContent-Length: 0\r\n\r\n");
}

/// The user's own http proxy from the app's environment, if any. One of the app's own ports (an
/// app started from a shell that already points at it) does not count.
fn own_proxy(var: impl Fn(&str) -> Option<String>) -> Option<String> {
    const OURS: [u16; 6] = [18118, 18119, 18120, 19050, 40000, 40001];
    let raw = ["HTTPS_PROXY", "https_proxy", "HTTP_PROXY", "http_proxy", "ALL_PROXY", "all_proxy"]
        .into_iter()
        .find_map(|k| var(k).map(|v| v.trim().to_string()).filter(|v| !v.is_empty()))?;
    let with_scheme = if raw.contains("://") { raw } else { format!("http://{raw}") };
    let url = url::Url::parse(&with_scheme).ok()?;
    // shortcut: only http:// proxies; a socks5:// or https:// one goes direct. Add when asked.
    if url.scheme() != "http" {
        return None;
    }
    let local = matches!(url.host_str(), Some("127.0.0.1" | "localhost" | "[::1]" | "::1"));
    if local && OURS.contains(&url.port_or_known_default()?) {
        return None;
    }
    Some(with_scheme)
}

/// The CONNECT head that asks `authority` for a tunnel, without any proxy credentials: the first
/// hop (to WARP) must not see the pool proxy's userinfo.
fn connect_head(authority: &str) -> Vec<u8> {
    format!("CONNECT {authority} HTTP/1.1\r\nHost: {authority}\r\n\r\n").into_bytes()
}

fn reply_is_5xx(reply: &[u8]) -> bool {
    reply.len() > 9
        && reply.starts_with(b"HTTP/1.")
        && reply.get(9) == Some(&b'5')
}

/// Tunnels `head` through WARP to the pool proxy, then hands the pool the request itself. Returns
/// the chained stream plus the bytes the client should see first (the pool's reply to a CONNECT,
/// empty for a plain request the pool answers itself). Any failed hop is `None`, and the gate loop
/// retries until its deadline like every other unreachable upstream.
fn chain_tunnel(head: &[u8], is_connect: bool, pool: &url::Url) -> Option<(TcpStream, Vec<u8>)> {
    let warp = url::Url::parse(&super::warp::warp_proxy()).ok()?;
    let mut up = connect_with_timeout(
        warp.host_str()?,
        warp.port_or_known_default()?,
        Duration::from_secs(5),
    )?;
    let _ = up.set_write_timeout(Some(Duration::from_secs(10)));
    let _ = up.set_read_timeout(Some(Duration::from_secs(10)));
    let authority = format!(
        "{}:{}",
        pool.host_str()?,
        pool.port_or_known_default()?
    );
    up.write_all(&connect_head(&authority)).ok()?;
    let mut first = [0u8; 4096];
    let got = up.read(&mut first).ok()?;
    if got == 0 || reply_is_5xx(&first[..got]) {
        return None;
    }
    up.write_all(&with_proxy_auth(head, pool)).ok()?;
    if !is_connect {
        return Some((up, Vec::new()));
    }
    let mut reply = [0u8; 4096];
    let got = up.read(&mut reply).ok()?;
    if got == 0 || reply_is_5xx(&reply[..got]) {
        return None;
    }
    Some((up, reply[..got].to_vec()))
}

/// Where a request to the gate goes when there is no proxy, and the bytes the site gets first:
/// nothing for a CONNECT, the head in origin form for a plain http:// request.
fn direct_target(head: &[u8], is_connect: bool) -> Option<(String, u16, Vec<u8>)> {
    let end = head.windows(2).position(|w| w == b"\r\n")?;
    let line = std::str::from_utf8(&head[..end]).ok()?;
    let mut parts = line.split(' ');
    let (method, target, version) = (parts.next()?, parts.next()?, parts.next()?);
    if is_connect {
        let (host, port) = target.rsplit_once(':')?;
        let host = host.trim_start_matches('[').trim_end_matches(']');
        return Some((host.to_string(), port.parse().ok()?, Vec::new()));
    }
    let url = url::Url::parse(target).ok()?;
    let host = url.host_str()?.trim_start_matches('[').trim_end_matches(']').to_string();
    let port = url.port_or_known_default()?;
    let path = &url[url::Position::BeforePath..url::Position::AfterQuery];
    let mut out = format!("{method} {path} {version}").into_bytes();
    out.extend_from_slice(&head[end..]);
    Some((host, port, out))
}

fn gate_direct(mut client: TcpStream, head: &[u8], is_connect: bool) {
    let Some((host, port, first)) = direct_target(head, is_connect) else {
        let _ = client.write_all(b"HTTP/1.1 400 Bad Request\r\nContent-Length: 0\r\n\r\n");
        return;
    };
    let Some(mut up) = connect_with_timeout(&host, port, Duration::from_secs(10)) else {
        let _ = client.write_all(b"HTTP/1.1 502 Bad Gateway\r\nContent-Length: 0\r\n\r\n");
        return;
    };
    let reply: &[u8] = if is_connect {
        b"HTTP/1.1 200 Connection established\r\n\r\n"
    } else {
        if up.write_all(&first).is_err() {
            let _ = client.write_all(b"HTTP/1.1 502 Bad Gateway\r\nContent-Length: 0\r\n\r\n");
            return;
        }
        b""
    };
    splice(client, up, reply);
}

/// Sends `reply` to the client, then pipes both ways. The streams are listed so a mode change
/// (`drop_gate_tunnels`) cuts them.
fn splice(mut client: TcpStream, mut up: TcpStream, reply: &[u8]) {
    if super::warp_stable() {
        let _ = client.set_nodelay(true);
        let _ = up.set_nodelay(true);
    }
    let _ = up.set_read_timeout(None);
    let _ = up.set_write_timeout(None);
    if client.write_all(reply).is_err() {
        return;
    }
    let id = next_stream_id();
    if let (Ok(c_keep), Ok(u_keep)) = (client.try_clone(), up.try_clone())
        && let Ok(mut g) = st().lock()
    {
        g.gate_streams.push((id, c_keep));
        g.gate_streams.push((id, u_keep));
    }
    let (Ok(mut cr), Ok(mut uw)) = (client.try_clone(), up.try_clone()) else {
        return;
    };
    let t1 = std::thread::spawn(move || {
        let _ = std::io::copy(&mut cr, &mut uw);
        let _ = uw.shutdown(Shutdown::Write);
    });
    let _ = std::io::copy(&mut up, &mut client);
    let _ = client.shutdown(Shutdown::Both);
    let _ = up.shutdown(Shutdown::Both);
    let _ = t1.join();
    if let Ok(mut g) = st().lock() {
        g.gate_streams.retain(|(i, _)| *i != id);
    }
}

/// Lists the bridge as running and starts its accept loop. The loop polls the registry instead of
/// blocking in `incoming()`: that is what lets `stop_socks_bridge` actually close the port when the
/// user disconnects, instead of leaving 18118 listening for the rest of the app's life.
pub(super) fn spawn_socks_bridge(local_port: u16, is_tor: bool) {
    {
        let Ok(mut g) = st().lock() else { return };
        if g.bridges.contains(&local_port) {
            return;
        }
        g.bridges.insert(local_port);
        g.bridge_streams.entry(local_port).or_default();
    }
    std::thread::spawn(move || {
        // Retried like the gate: both apps share these ports, so the other one may still hold this
        // one for a moment. Binding once and giving up removed the registration while the mode had
        // already been marked up against `reachable()`, which then answered for whatever other
        // process was listening here and every request went there instead of through the bridge.
        let mut bound = None;
        for _ in 0..300 {
            let running = st()
                .lock()
                .map(|g| g.bridges.contains(&local_port))
                .unwrap_or(false);
            if !running {
                break;
            }
            if let Ok(listener) = TcpListener::bind(("127.0.0.1", local_port)) {
                bound = Some(listener);
                break;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        let Some(listener) = bound else {
            if let Ok(mut g) = st().lock() {
                g.bridges.remove(&local_port);
            }
            return;
        };
        let _ = listener.set_nonblocking(true);
        loop {
            let running = st()
                .lock()
                .map(|g| g.bridges.contains(&local_port))
                .unwrap_or(false);
            if !running {
                break;
            }
            match listener.accept() {
                Ok((client, _)) => {
                    let _ = client.set_nonblocking(false);
                    std::thread::spawn(move || handle_socks_client(client, local_port, is_tor));
                }
                Err(ref e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    std::thread::sleep(Duration::from_millis(5));
                }
                Err(_) => break,
            }
        }
        if let Ok(mut g) = st().lock() {
            g.bridges.remove(&local_port);
        }
    });
}

/// Stops a bridge and closes its port. Wakes on the next poll (<= 5 ms).
pub(super) fn stop_socks_bridge(port: u16) {
    if let Ok(mut g) = st().lock() {
        g.bridges.remove(&port);
    }
    drop_tunnels(port);
}

fn handle_socks_client(mut client: TcpStream, local_port: u16, is_tor: bool) {
    let _ = client.set_read_timeout(Some(Duration::from_secs(10)));
    let mut head = [0u8; 4096];
    let Ok(n) = client.read(&mut head) else {
        return;
    };
    let _ = client.set_read_timeout(None);
    let text = String::from_utf8_lossy(&head[..n]);
    let Some(rest) = text.strip_prefix("CONNECT ") else {
        // shortcut: plain http:// is refused, not forwarded through SOCKS; forward it if clients need it.
        let _ = client.write_all(b"HTTP/1.1 501 Not Implemented\r\nContent-Length: 0\r\n\r\n");
        return;
    };
    let Some(target) = rest.split_whitespace().next().and_then(socks_addr) else {
        return;
    };
    let hold_ms = if is_tor { TOR_HOLD_MS } else { 0 };
    let deadline = Instant::now() + Duration::from_millis(hold_ms);

    loop {
        let (shost, sport, user, pass) = if is_tor {
            // The name picks the circuit (see `tor_user`); Tor ignores the password.
            ("127.0.0.1".to_string(), TOR_SOCKS, Some(super::tor_user()), Some("x".to_string()))
        } else {
            let cur = super::load_saved().socks_current.unwrap_or_default();
            let Ok(parsed) = super::parse_socks(cur) else {
                return;
            };
            let Some(h) = parsed["host"].as_str().map(ToOwned::to_owned) else {
                return;
            };
            (
                h,
                parsed["port"].as_u64().unwrap_or(0) as u16,
                parsed
                    .get("user")
                    .and_then(|v| v.as_str())
                    .map(ToOwned::to_owned),
                parsed
                    .get("pass")
                    .and_then(|v| v.as_str())
                    .map(ToOwned::to_owned),
            )
        };
        let Some(mut up) = connect_with_timeout(shost.as_str(), sport, Duration::from_secs(5))
        else {
            if hold_ms > 0 && Instant::now() < deadline {
                std::thread::sleep(Duration::from_millis(250));
                continue;
            }
            return;
        };
        let _ = up.set_read_timeout(Some(Duration::from_secs(15)));
        let _ = up.set_write_timeout(Some(Duration::from_secs(10)));
        let greeting: &[u8] = if user.is_some() {
            &[5, 2, 0, 2]
        } else {
            &[5, 1, 0]
        };
        if up.write_all(greeting).is_err() {
            if hold_ms > 0 && Instant::now() < deadline {
                std::thread::sleep(Duration::from_millis(250));
                continue;
            }
            return;
        }
        let mut rep = [0u8; 2];
        if up.read_exact(&mut rep).is_err() || rep[0] != 5 {
            if hold_ms > 0 && Instant::now() < deadline {
                std::thread::sleep(Duration::from_millis(250));
                continue;
            }
            return;
        }
        if rep[1] == 2 {
            let Some(u) = user else { return };
            let p = pass.unwrap_or_default();
            // RFC 1929 carries the lengths in one byte each. Casting `as u8` wrapped anything
            // longer into a short length and sent a mangled sub-negotiation; refuse it instead.
            let (Ok(ulen), Ok(plen)) = (u8::try_from(u.len()), u8::try_from(p.len())) else {
                return;
            };
            let mut auth = vec![1, ulen];
            auth.extend_from_slice(u.as_bytes());
            auth.push(plen);
            auth.extend_from_slice(p.as_bytes());
            if up.write_all(&auth).is_err() || up.read_exact(&mut rep).is_err() || rep[1] != 0 {
                return;
            }
        } else if rep[1] != 0 {
            return;
        }
        let mut req = vec![5, 1, 0];
        req.extend_from_slice(&target);
        if up.write_all(&req).is_err() {
            return;
        }
        let mut hdr = [0u8; 4];
        if up.read_exact(&mut hdr).is_err() || hdr[0] != 5 || hdr[1] != 0 {
            if hold_ms > 0 && Instant::now() < deadline {
                std::thread::sleep(Duration::from_millis(250));
                continue;
            }
            return;
        }
        let tail_ok = match hdr[3] {
            1 => up.read_exact(&mut [0u8; 6]).is_ok(),
            4 => up.read_exact(&mut [0u8; 18]).is_ok(),
            3 => {
                let mut l = [0u8; 1];
                up.read_exact(&mut l).is_ok()
                    && up.read_exact(&mut vec![0u8; l[0] as usize + 2]).is_ok()
            }
            _ => false,
        };
        if !tail_ok {
            return;
        }
        let _ = up.set_read_timeout(None);
        let _ = up.set_write_timeout(None);
        if client
            .write_all(b"HTTP/1.1 200 Connection Established\r\n\r\n")
            .is_err()
        {
            return;
        }
        let id = next_stream_id();
        if let (Ok(c_keep), Ok(u_keep)) = (client.try_clone(), up.try_clone())
            && let Ok(mut g) = st().lock()
        {
            let vec = g.bridge_streams.entry(local_port).or_default();
            vec.push((id, c_keep));
            vec.push((id, u_keep));
        }
        let (Ok(mut cr), Ok(mut uw)) = (client.try_clone(), up.try_clone()) else {
            return;
        };
        let t1 = std::thread::spawn(move || {
            let _ = std::io::copy(&mut cr, &mut uw);
            let _ = uw.shutdown(Shutdown::Write);
        });
        let _ = std::io::copy(&mut up, &mut client);
        let _ = client.shutdown(Shutdown::Both);
        let _ = up.shutdown(Shutdown::Both);
        let _ = t1.join();
        if let Ok(mut g) = st().lock()
            && let Some(vec) = g.bridge_streams.get_mut(&local_port)
        {
            vec.retain(|(i, _)| *i != id);
        }
        return;
    }
}

/// The SOCKS5 address (type, address, port) of a CONNECT target `host:port`. An IPv6 literal
/// (`[::1]:443`) goes as an address without its brackets; anything else goes as a name.
fn socks_addr(addr: &str) -> Option<Vec<u8>> {
    let (host, port_s) = addr.rsplit_once(':')?;
    let port = port_s.parse::<u16>().ok()?;
    let host = host.strip_prefix('[').and_then(|h| h.strip_suffix(']')).unwrap_or(host);
    let mut out = if let Ok(ip) = host.parse::<std::net::Ipv6Addr>() {
        let mut v = vec![4];
        v.extend_from_slice(&ip.octets());
        v
    } else {
        if host.len() > 255 {
            return None;
        }
        let mut v = vec![3, host.len() as u8];
        v.extend_from_slice(host.as_bytes());
        v
    };
    out.extend_from_slice(&port.to_be_bytes());
    Some(out)
}

pub(super) fn native_dir() -> Option<PathBuf> {
    if let Some(d) = std::env::var_os("OPENCODE_NATIVE_DIR").map(PathBuf::from)
        && d.join("deepai-machine-rs").join("index.cjs").exists()
    {
        return Some(d);
    }
    if let Some(rp) = std::env::var_os("OPENCODE_RESOURCES_PATH").map(PathBuf::from) {
        let d = rp.join("native");
        if d.join("deepai-machine-rs").join("index.cjs").exists() {
            return Some(d);
        }
    }
    if let Some(ap) = std::env::var_os("OPENCODE_APP_PATH").map(PathBuf::from) {
        let d = ap.join("resources").join("native");
        if d.join("deepai-machine-rs").join("index.cjs").exists() {
            return Some(d);
        }
    }
    None
}

pub(super) fn percent_encode_component(s: &str) -> String {
    url::form_urlencoded::byte_serialize(s.as_bytes()).collect()
}

pub(super) fn sidecar_client(timeout_secs: u64) -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .no_proxy()
        .timeout(Duration::from_secs(timeout_secs))
        .build()
        .map_err(|e| e.to_string())
}

pub(super) fn ensure_proxy_gate_for_mode(mode: &str) {
    spawn_proxy_gate(GATE_PORT);
    if mode == "SOCKS" {
        spawn_socks_bridge(SOCKS_HTTP, false);
    }
}

#[cfg(test)]
mod tests {
    use super::{
        connect_head, direct_target, find_head_end, own_proxy, parse_ipify, read_request_head,
        reply_is_5xx, socks_addr, spawn_proxy_gate, with_proxy_auth,
    };

    #[test]
    fn chain_first_hop_carries_no_credentials_and_5xx_is_spotted() {
        assert_eq!(
            connect_head("203.0.113.7:3128"),
            b"CONNECT 203.0.113.7:3128 HTTP/1.1\r\nHost: 203.0.113.7:3128\r\n\r\n".to_vec()
        );
        assert!(reply_is_5xx(b"HTTP/1.1 502 Bad Gateway\r\n\r\n"));
        assert!(!reply_is_5xx(b"HTTP/1.1 200 Connection established\r\n\r\n"));
        assert!(!reply_is_5xx(b"HTTP/1.1 407 Proxy Authentication Required\r\n\r\n"));
        assert!(!reply_is_5xx(b""));
    }

    #[test]
    fn the_request_head_is_found_across_segments() {
        let connect = b"CONNECT a:1 HTTP/1.1\r\n\r\npayload";
        let head = b"CONNECT a:1 HTTP/1.1\r\n\r\n".len();
        // Bytes before the boundary are never re-scanned from a stale offset.
        assert_eq!(find_head_end(connect, 0), Some(head));
        assert_eq!(find_head_end(b"abc\r\n\r\n", 3), Some(7));
        assert_eq!(find_head_end(b"\r\n\r\n", 0), Some(4));
        assert_eq!(find_head_end(b"CONNECT a:1 HTTP/1.1\r", 0), None);
        assert_eq!(find_head_end(b"CONNECT a:1 HTTP/1.1\r\n\r", 4), None);
        assert_eq!(find_head_end(b"payload", 9), None);
    }

    #[test]
    fn a_head_split_over_two_reads_is_reassembled() {
        use std::io::Write;
        let listener = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let addr = listener.local_addr().unwrap();
        let mut sender = std::net::TcpStream::connect(addr).unwrap();
        let (mut server, _) = listener.accept().unwrap();
        // The opening line lands alone, so the first read the gate does cannot see the blank line.
        sender.write_all(b"CONNECT example.test:443 HTTP/1.1\r\n").unwrap();
        sender.flush().unwrap();
        std::thread::sleep(std::time::Duration::from_millis(100));
        sender.write_all(b"Host: example.test\r\n\r\nTUNNEL").unwrap();
        sender.flush().unwrap();
        let head = read_request_head(&mut server, 64 * 1024).unwrap();
        assert_eq!(
            head,
            b"CONNECT example.test:443 HTTP/1.1\r\nHost: example.test\r\n\r\nTUNNEL".to_vec()
        );
    }

    #[test]
    fn proxy_auth_lands_before_the_end_of_the_head_even_when_it_is_not_utf8() {
        let url = url::Url::parse("http://user:pass@proxy.example:3128").unwrap();
        // A stray byte that is not valid UTF-8 grows to three bytes in a lossy copy, so an offset
        // taken from that copy slices the wrong place (or past the end).
        let mut head = b"GET http://example.com/ HTTP/1.1\r\nX-Raw: ".to_vec();
        head.push(0xff);
        head.extend_from_slice(b"\r\nHost: example.com\r\n\r\n");
        let out = with_proxy_auth(&head, &url);
        let text = String::from_utf8_lossy(&out);
        assert_eq!(
            text,
            String::from_utf8_lossy(&head)
                .replace("\r\n\r\n", "\r\nProxy-Authorization: Basic dXNlcjpwYXNz\r\n\r\n")
        );
        // A head without the blank line is left alone instead of being cut.
        let bare = b"GET http://example.com/ HTTP/1.1\r\n".to_vec();
        assert_eq!(with_proxy_auth(&bare, &url), bare);
        // No credentials in the proxy URL: nothing to add.
        let plain = url::Url::parse("http://proxy.example:3128").unwrap();
        assert_eq!(with_proxy_auth(&head, &plain), head);
    }

    #[test]
    fn gate_takes_over_its_port_once_the_other_app_frees_it() {
        let held = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = held.local_addr().unwrap().port();
        spawn_proxy_gate(port);
        std::thread::sleep(std::time::Duration::from_millis(300));
        drop(held);
        let up = (0..40).any(|_| {
            std::thread::sleep(std::time::Duration::from_millis(250));
            std::net::TcpStream::connect(("127.0.0.1", port)).is_ok()
        });
        assert!(up, "gate never bound port {port} after it was freed");
    }

    #[test]
    fn none_keeps_the_users_own_proxy() {
        let env = |pairs: &'static [(&'static str, &'static str)]| {
            move |k: &str| pairs.iter().find(|(n, _)| *n == k).map(|(_, v)| v.to_string())
        };
        assert_eq!(
            own_proxy(env(&[("HTTPS_PROXY", "http://proxy.corp:3128")])),
            Some("http://proxy.corp:3128".into())
        );
        assert_eq!(own_proxy(env(&[("http_proxy", "proxy.corp:8080")])), Some("http://proxy.corp:8080".into()));
        assert_eq!(own_proxy(env(&[("HTTPS_PROXY", "http://127.0.0.1:18120")])), None);
        assert_eq!(own_proxy(env(&[("HTTPS_PROXY", "http://localhost:40000")])), None);
        assert_eq!(own_proxy(env(&[("ALL_PROXY", "socks5://127.0.0.1:1080")])), None);
        assert_eq!(own_proxy(env(&[("HTTPS_PROXY", " ")])), None);
        assert_eq!(own_proxy(env(&[])), None);
    }

    #[test]
    fn no_proxy_goes_straight_to_the_site() {
        let (host, port, first) =
            direct_target(b"CONNECT api.example.com:443 HTTP/1.1\r\nHost: x\r\n\r\n", true).unwrap();
        assert_eq!((host.as_str(), port, first.len()), ("api.example.com", 443, 0));
        let (host, port, first) = direct_target(
            b"GET http://example.com:8080/a/b?c=1 HTTP/1.1\r\nHost: example.com\r\n\r\n",
            false,
        )
        .unwrap();
        assert_eq!((host.as_str(), port), ("example.com", 8080));
        assert_eq!(first, b"GET /a/b?c=1 HTTP/1.1\r\nHost: example.com\r\n\r\n");
        let (host, _, _) = direct_target(b"CONNECT [::1]:443 HTTP/1.1\r\n\r\n", true).unwrap();
        assert_eq!(host, "::1");
        assert!(direct_target(b"garbage", false).is_none());
    }

    #[test]
    fn ipify_answer_must_be_an_ip() {
        assert_eq!(parse_ipify("203.0.113.7
").as_deref(), Some("203.0.113.7"));
        assert_eq!(parse_ipify("2001:db8::1").as_deref(), Some("2001:db8::1"));
        assert_eq!(parse_ipify("<html>blocked</html>"), None);
        assert_eq!(parse_ipify(""), None);
    }

    #[test]
    fn connect_targets_become_socks_addresses() {
        assert_eq!(socks_addr("[::1]:443"), Some([&[4u8][..], &[0; 15], &[1, 1, 187]].concat()));
        assert_eq!(socks_addr("a.io:80"), Some(vec![3, 4, b'a', b'.', b'i', b'o', 0, 80]));
        assert_eq!(socks_addr("a.io"), None);
        assert_eq!(socks_addr("a.io:x"), None);
    }
}
