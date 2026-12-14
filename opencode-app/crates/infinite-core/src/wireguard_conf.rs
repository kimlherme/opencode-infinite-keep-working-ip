//! The Rust port of `wireguard-conf.ts`.

#![forbid(unsafe_code)]

use crate::js_shim as js;
use std::collections::HashMap;

fn is_ws(c: char) -> bool {
    c.is_whitespace() || c == '\u{feff}'
}

fn trim_js(s: &str) -> &str {
    s.trim_matches(is_ws)
}

fn key_ok(v: Option<&String>) -> bool {
    v.is_some_and(|s| {
        let b = s.as_bytes();
        b.len() == 44
            && b[43] == b'='
            && b[..43]
                .iter()
                .all(|c| c.is_ascii_alphanumeric() || *c == b'+' || *c == b'/')
    })
}

fn endpoint_ok(v: Option<&String>) -> bool {
    let Some((host, p)) = v.and_then(|s| s.rsplit_once(':')) else {
        return false;
    };
    let port_ok = !p.is_empty()
        && p.len() <= 5
        && p.bytes().all(|b| b.is_ascii_digit())
        && p.parse::<u32>().is_ok_and(|n| (1..=65535).contains(&n));
    let host_ok = match host.strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
        Some(v6) => {
            !v6.is_empty()
                && v6
                    .bytes()
                    .all(|b| b.is_ascii_hexdigit() || b == b':' || b == b'.')
        }
        None => {
            !host.is_empty()
                && !host
                    .chars()
                    .any(|c| is_ws(c) || matches!(c, ':' | '[' | ']'))
        }
    };
    port_ok && host_ok
}

fn list(v: Option<&String>) -> Vec<String> {
    v.map(|s| {
        s.split(',')
            .map(trim_js)
            .filter(|x| !x.is_empty())
            .map(ToOwned::to_owned)
            .collect()
    })
    .unwrap_or_default()
}

fn js_number(raw: &str) -> f64 {
    let s = trim_js(raw);
    if s.is_empty() {
        return 0.0;
    }
    // `s[..2]` panics when the first character is not ASCII: a value such as `€25` in a pasted
    // config makes byte 1 the middle of a three-byte character. `get` refuses instead.
    if let Some((_, radix)) = [("0x", 16), ("0b", 2), ("0o", 8)]
        .into_iter()
        .find(|(p, _)| s.get(..2).is_some_and(|head| head.eq_ignore_ascii_case(p)))
    {
        return u64::from_str_radix(&s[2..], radix)
            .map(|n| n as f64)
            .unwrap_or(f64::NAN);
    }
    match s {
        "Infinity" | "+Infinity" => f64::INFINITY,
        "-Infinity" => f64::NEG_INFINITY,
        _ if s.eq_ignore_ascii_case("nan")
            || s.eq_ignore_ascii_case("inf")
            || s.eq_ignore_ascii_case("-inf")
            || s.eq_ignore_ascii_case("+inf")
            || s.eq_ignore_ascii_case("infinity")
            || s.eq_ignore_ascii_case("-infinity") =>
        {
            f64::NAN
        }
        _ => s.parse::<f64>().unwrap_or(f64::NAN),
    }
}

fn strip_comment(raw: &str) -> std::borrow::Cow<'_, str> {
    let Some(idx) = raw.find('#') else {
        return std::borrow::Cow::Borrowed(raw);
    };
    match raw[idx..].find(['\u{2028}', '\u{2029}']) {
        Some(sep) => std::borrow::Cow::Owned(format!("{}{}", &raw[..idx], &raw[idx + sep..])),
        None => std::borrow::Cow::Borrowed(&raw[..idx]),
    }
}

/// Port of `parseWireGuardConf` (`wireguard-conf.ts:32`).
pub fn parse_wire_guard_conf(text: String) -> Result<serde_json::Value, String> {
    let mut errors = Vec::new();
    let mut sections: Vec<(&'static str, HashMap<String, String>)> = Vec::new();

    for raw in text.split('\n') {
        let cleaned = strip_comment(raw.strip_suffix('\r').unwrap_or(raw));
        let line = trim_js(&cleaned);
        if line.is_empty() {
            continue;
        }
        if let Some(inner) = line.strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
            if inner.eq_ignore_ascii_case("interface") {
                sections.push(("interface", HashMap::new()));
                continue;
            }
            if inner.eq_ignore_ascii_case("peer") {
                sections.push(("peer", HashMap::new()));
                continue;
            }
        }
        if let (Some((k, v)), Some((_, fields))) = (line.split_once('='), sections.last_mut()) {
            let key = k.trim_end_matches(is_ws);
            let val = v.trim_start_matches(is_ws);
            if !key.is_empty() && key.bytes().all(|b| b.is_ascii_alphabetic()) && !val.is_empty() {
                fields.insert(key.to_ascii_lowercase(), trim_js(val).to_string());
                continue;
            }
        }
        errors.push("a line is not a [Section] or Key = value".to_string());
    }

    let iface: Vec<_> = sections.iter().filter(|(n, _)| *n == "interface").collect();
    let peers: Vec<_> = sections.iter().filter(|(n, _)| *n == "peer").collect();
    if iface.len() != 1 {
        errors.push("the file needs exactly one [Interface] section".to_string());
    }
    if peers.is_empty() {
        errors.push("the file needs at least one [Peer] section".to_string());
    }
    if !errors.is_empty() {
        return Ok(serde_json::json!({ "ok": false, "errors": errors }));
    }

    let i_fields = &iface[0].1;
    if !key_ok(i_fields.get("privatekey")) {
        errors.push("Interface PrivateKey is missing or is not a WireGuard key".to_string());
    }
    let iface_addr = list(i_fields.get("address"));
    if iface_addr.is_empty() {
        errors.push("Interface Address is missing".to_string());
    }

    let parsed_peers: Vec<_> = peers
        .iter()
        .enumerate()
        .map(|(n, (_, f))| {
            if !key_ok(f.get("publickey")) {
                errors.push(format!("Peer {}: PublicKey is missing or is not a WireGuard key", n + 1));
            }
            if !endpoint_ok(f.get("endpoint")) {
                errors.push(format!("Peer {}: Endpoint must be host:port", n + 1));
            }
            let allowed = list(f.get("allowedips"));
            if allowed.is_empty() {
                errors.push(format!("Peer {}: AllowedIPs is missing", n + 1));
            }
            serde_json::json!({
                "publicKey": f.get("publickey").cloned().unwrap_or_default(),
                "endpoint": f.get("endpoint").cloned().unwrap_or_default(),
                "allowedIPs": allowed,
                "presharedKey": f.get("presharedkey").cloned().map(serde_json::Value::String).unwrap_or_else(js::undefined),
                "keepalive": f.get("persistentkeepalive").filter(|s| !s.is_empty() && *s != "off").map(|s| js::number(js_number(s))).unwrap_or_else(js::undefined),
            })
        })
        .collect();

    if !errors.is_empty() {
        return Ok(serde_json::json!({ "ok": false, "errors": errors }));
    }

    let dns = list(i_fields.get("dns"));
    Ok(serde_json::json!({
        "ok": true,
        "conf": {
            "interface": {
                "privateKey": i_fields.get("privatekey").cloned().unwrap_or_default(),
                "address": iface_addr,
                "dns": if dns.is_empty() { js::undefined() } else { serde_json::json!(dns) },
            },
            "peers": parsed_peers,
        }
    }))
}

#[cfg(test)]
mod tests {
    use super::parse_wire_guard_conf;

    const KEY: &str = "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=";

    #[test]
    fn parses_valid_conf_and_rejects_bad_port() {
        let good = format!(
            "[Interface]\nPrivateKey = {KEY}\nAddress = 10.0.0.2/32\nDNS = 1.1.1.1\n\n[Peer]\nPublicKey = {KEY}\nEndpoint = [2001:db8::1]:51820\nAllowedIPs = ::/0\nPersistentKeepalive = 25\n"
        );
        let ok = parse_wire_guard_conf(good.clone()).unwrap();
        assert_eq!(ok["ok"], true);
        assert_eq!(ok["conf"]["peers"][0]["keepalive"], 25);
        assert_eq!(
            parse_wire_guard_conf(good.replace("51820", "99999")).unwrap()["ok"],
            false
        );
    }

    #[test]
    fn a_keepalive_that_starts_with_a_multibyte_character_does_not_panic() {
        let conf = format!(
            "[Interface]\nPrivateKey = {KEY}\nAddress = 10.0.0.2/32\n\n[Peer]\nPublicKey = {KEY}\nEndpoint = 1.2.3.4:51820\nAllowedIPs = 0.0.0.0/0\nPersistentKeepalive = €25\n"
        );
        let out = parse_wire_guard_conf(conf).unwrap();
        assert_eq!(out["ok"], true);
        // Not a number: the value comes back as the NaN marker instead of a sliced-up string.
        assert_eq!(out["conf"]["peers"][0]["keepalive"]["$num"], "NaN");
    }
}
