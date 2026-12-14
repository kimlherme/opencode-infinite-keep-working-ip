//! The Rust port of `tokens.ts`.

#![forbid(unsafe_code)]

use rusqlite::{Connection, OpenFlags};
use serde_json::{Map, Value};
use std::collections::HashMap;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

const MAX_IP_ENTRIES: usize = 500;

#[derive(Clone, Default, PartialEq, Eq)]
struct Counts {
    input: u64,
    output: u64,
    reasoning: u64,
    cache_read: u64,
    cache_write: u64,
}

impl Counts {
    fn total(&self) -> u64 {
        self.input
            .saturating_add(self.output)
            .saturating_add(self.reasoning)
            .saturating_add(self.cache_read)
            .saturating_add(self.cache_write)
    }

    fn to_json(&self) -> Value {
        serde_json::json!({
            "input": self.input as f64,
            "output": self.output as f64,
            "reasoning": self.reasoning as f64,
            "cacheRead": self.cache_read as f64,
            "cacheWrite": self.cache_write as f64,
            "total": self.total() as f64,
        })
    }

    fn add(&mut self, delta: &Counts) {
        self.input = self.input.saturating_add(delta.input);
        self.output = self.output.saturating_add(delta.output);
        self.reasoning = self.reasoning.saturating_add(delta.reasoning);
        self.cache_read = self.cache_read.saturating_add(delta.cache_read);
        self.cache_write = self.cache_write.saturating_add(delta.cache_write);
    }

    fn max_with(&self, next: &Counts) -> Counts {
        Counts {
            input: self.input.max(next.input),
            output: self.output.max(next.output),
            reasoning: self.reasoning.max(next.reasoning),
            cache_read: self.cache_read.max(next.cache_read),
            cache_write: self.cache_write.max(next.cache_write),
        }
    }

    fn delta_to(&self, next: &Counts) -> Counts {
        Counts {
            input: next.input.saturating_sub(self.input),
            output: next.output.saturating_sub(self.output),
            reasoning: next.reasoning.saturating_sub(self.reasoning),
            cache_read: next.cache_read.saturating_sub(self.cache_read),
            cache_write: next.cache_write.saturating_sub(self.cache_write),
        }
    }
}

#[derive(Clone, Default)]
struct IpEntry {
    counts: Counts,
    updated_at: u64,
}

#[derive(Clone, Default)]
struct StoreData {
    seeded_db: bool,
    all_time: Counts,
    by_ip: HashMap<String, IpEntry>,
    sessions: HashMap<String, Counts>,
}

struct TrackerSlot {
    state: Option<StoreData>,
    db_synced: bool,
}

static NEXT_ID: AtomicU64 = AtomicU64::new(1);
static TRACKERS: OnceLock<Mutex<HashMap<u64, TrackerSlot>>> = OnceLock::new();

fn trackers() -> &'static Mutex<HashMap<u64, TrackerSlot>> {
    TRACKERS.get_or_init(|| Mutex::new(HashMap::new()))
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

fn to_count(v: &Value) -> u64 {
    match v {
        Value::Number(n) => n
            .as_f64()
            .filter(|x| x.is_finite() && *x >= 0.0)
            .map(|x| x.round() as u64)
            .unwrap_or(0),
        Value::String(s) => s
            .trim()
            .parse::<f64>()
            .ok()
            .filter(|x| x.is_finite() && *x >= 0.0)
            .map(|x| x.round() as u64)
            .unwrap_or(0),
        _ => 0,
    }
}

fn parse_raw_counts(raw: Option<&Value>) -> Counts {
    let Some(v) = raw.filter(|v| v.is_object()) else {
        return Counts::default();
    };
    let cache_read = v
        .get("cache")
        .and_then(|c| c.get("read"))
        .or_else(|| v.get("cacheRead"))
        .map(to_count)
        .unwrap_or(0);
    let cache_write = v
        .get("cache")
        .and_then(|c| c.get("write"))
        .or_else(|| v.get("cacheWrite"))
        .map(to_count)
        .unwrap_or(0);
    Counts {
        input: to_count(&v["input"]),
        output: to_count(&v["output"]),
        reasoning: to_count(&v["reasoning"]),
        cache_read,
        cache_write,
    }
}

fn parse_counts_value(v: Option<&Value>) -> Counts {
    let Some(obj) = v.filter(|x| x.is_object()) else {
        return Counts::default();
    };
    Counts {
        input: to_count(&obj["input"]),
        output: to_count(&obj["output"]),
        reasoning: to_count(&obj["reasoning"]),
        cache_read: to_count(&obj["cacheRead"]),
        cache_write: to_count(&obj["cacheWrite"]),
    }
}

pub fn empty_token_counts() -> Result<Value, String> {
    Ok(Counts::default().to_json())
}

pub fn normalize_token_counts(raw: Option<Value>) -> Result<Value, String> {
    Ok(parse_raw_counts(raw.as_ref()).to_json())
}

pub fn clone_token_counts(counts: Option<Value>) -> Result<Value, String> {
    Ok(parse_counts_value(counts.as_ref()).to_json())
}

pub fn delta_token_counts(prev: Option<Value>, next: Value) -> Result<Value, String> {
    let p = parse_counts_value(prev.as_ref());
    let n = parse_counts_value(Some(&next));
    Ok(p.delta_to(&n).to_json())
}

pub fn parse_sse_usage(block: String) -> Result<Value, String> {
    if !block.contains("session.usage.updated") {
        return Ok(Value::Null);
    }
    let mut data_lines = Vec::new();
    for line in block.split('\n') {
        let trimmed = line.trim_end_matches('\r');
        if let Some(rest) = trimmed.strip_prefix("data:") {
            data_lines.push(rest.trim_start());
        }
    }
    if data_lines.is_empty() {
        return Ok(Value::Null);
    }
    let raw = data_lines.join("\n");
    let Ok(parsed) = serde_json::from_str::<Value>(&raw) else {
        return Ok(Value::Null);
    };
    if parsed["type"].as_str() != Some("session.usage.updated") {
        return Ok(Value::Null);
    }
    let Some(session_id) = parsed["data"]["sessionID"].as_str().filter(|s| !s.is_empty()) else {
        return Ok(Value::Null);
    };
    let tokens = parse_raw_counts(parsed["data"].get("tokens"));
    Ok(serde_json::json!({
        "sessionID": session_id,
        "tokens": tokens.to_json(),
    }))
}

fn load_store_from_file(path: &Path) -> StoreData {
    let Ok(text) = std::fs::read_to_string(path) else {
        return StoreData::default();
    };
    let Ok(raw) = serde_json::from_str::<Value>(&text) else {
        return StoreData::default();
    };
    let mut by_ip = HashMap::new();
    if let Some(map) = raw["byIp"].as_object() {
        for (ip, entry) in map {
            if ip.is_empty() || !entry.is_object() {
                continue;
            }
            let counts = parse_counts_value(Some(entry));
            let updated_at = entry["updatedAt"]
                .as_f64()
                .filter(|x| x.is_finite() && *x >= 0.0)
                .map(|x| x as u64)
                .unwrap_or(0);
            by_ip.insert(ip.clone(), IpEntry { counts, updated_at });
        }
    }
    let mut sessions = HashMap::new();
    if let Some(map) = raw["sessions"].as_object() {
        for (id, entry) in map {
            if id.is_empty() || !entry.is_object() {
                continue;
            }
            sessions.insert(id.clone(), parse_counts_value(Some(entry)));
        }
    }
    StoreData {
        seeded_db: raw["seededDb"].as_bool() == Some(true),
        all_time: parse_counts_value(raw.get("allTime")),
        by_ip,
        sessions,
    }
}

fn prune_ip_entries(by_ip: &mut HashMap<String, IpEntry>, keep_ip: &str) {
    if by_ip.len() <= MAX_IP_ENTRIES {
        return;
    }
    let mut removable: Vec<(String, u64)> = by_ip
        .iter()
        .filter(|(k, _)| k.as_str() != keep_ip)
        .map(|(k, v)| (k.clone(), v.updated_at))
        .collect();
    removable.sort_by_key(|(_, ts)| *ts);
    let excess = by_ip.len().saturating_sub(MAX_IP_ENTRIES);
    for (k, _) in removable.into_iter().take(excess) {
        by_ip.remove(&k);
    }
}

fn reconcile_db(store: &mut StoreData, db_file: Option<&str>) -> bool {
    let Some(db_path) = db_file.filter(|s| !s.is_empty()) else {
        if !store.seeded_db {
            store.seeded_db = true;
            return true;
        }
        return false;
    };
    if !Path::new(db_path).exists() {
        if !store.seeded_db {
            store.seeded_db = true;
            return true;
        }
        return false;
    }
    // A database this process cannot read is not a database that was already seeded. Marking it
    // here persisted the lie with the next save: every later start skipped the historical totals the
    // first read was supposed to bring in, so "All time" stayed short for good. Nothing is persisted
    // now, and the next start reads the table as it should.
    let Ok(conn) = Connection::open_with_flags(db_path, OpenFlags::SQLITE_OPEN_READ_ONLY) else {
        return false;
    };
    // Same for a schema the statement does not match yet (a database the service has not migrated).
    let Ok(mut stmt) = conn.prepare(
        "SELECT id, tokens_input, tokens_output, tokens_reasoning, tokens_cache_read, tokens_cache_write FROM session_v2",
    ) else {
        return false;
    };
    let mut changed = !store.seeded_db;
    if let Ok(mut rows) = stmt.query([]) {
        while let Ok(Some(row)) = rows.next() {
            let Ok(id) = row.get::<_, String>(0) else {
                continue;
            };
            if id.is_empty() {
                continue;
            }
            let next = Counts {
                input: row.get::<_, i64>(1).unwrap_or(0).max(0) as u64,
                output: row.get::<_, i64>(2).unwrap_or(0).max(0) as u64,
                reasoning: row.get::<_, i64>(3).unwrap_or(0).max(0) as u64,
                cache_read: row.get::<_, i64>(4).unwrap_or(0).max(0) as u64,
                cache_write: row.get::<_, i64>(5).unwrap_or(0).max(0) as u64,
            };
            let prev = store.sessions.get(&id).cloned().unwrap_or_default();
            let delta = prev.delta_to(&next);
            if delta.total() == 0 {
                continue;
            }
            store.sessions.insert(id, prev.max_with(&next));
            store.all_time.add(&delta);
            changed = true;
        }
    }
    store.seeded_db = true;
    changed
}

fn ensure_init<'a>(slot: &'a mut TrackerSlot, store_file: &str, db_file: Option<&str>) -> (&'a mut StoreData, bool) {
    if slot.state.is_none() {
        slot.state = Some(load_store_from_file(Path::new(store_file)));
    }
    let state = slot.state.as_mut().unwrap();
    if slot.db_synced {
        return (state, false);
    }
    slot.db_synced = true;
    let dirty = reconcile_db(state, db_file);
    (state, dirty)
}

fn serialize_store(store: &StoreData) -> Value {
    let mut by_ip_map = Map::new();
    for (ip, entry) in &store.by_ip {
        let mut obj = match entry.counts.to_json() {
            Value::Object(m) => m,
            _ => Map::new(),
        };
        obj.insert("updatedAt".into(), serde_json::json!(entry.updated_at as f64));
        by_ip_map.insert(ip.clone(), Value::Object(obj));
    }
    let mut sessions_map = Map::new();
    for (id, counts) in &store.sessions {
        sessions_map.insert(id.clone(), counts.to_json());
    }
    serde_json::json!({
        "version": 1,
        "seededDb": store.seeded_db,
        "allTime": store.all_time.to_json(),
        "byIp": by_ip_map,
        "sessions": sessions_map,
    })
}

pub fn tracker_create() -> Result<f64, String> {
    let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
    let mut map = trackers().lock().map_err(|e| e.to_string())?;
    map.insert(
        id,
        TrackerSlot {
            state: None,
            db_synced: false,
        },
    );
    Ok(id as f64)
}

pub fn tracker_reconcile(id: f64, store_file: String, db_file: Option<String>) -> Result<bool, String> {
    let mut map = trackers().lock().map_err(|e| e.to_string())?;
    let slot = map.entry(id as u64).or_insert(TrackerSlot {
        state: None,
        db_synced: false,
    });
    if slot.state.is_none() {
        slot.state = Some(load_store_from_file(Path::new(&store_file)));
    }
    slot.db_synced = true;
    let changed = reconcile_db(slot.state.as_mut().unwrap(), db_file.as_deref());
    Ok(changed)
}

pub fn tracker_record_usage(
    id: f64,
    store_file: String,
    db_file: Option<String>,
    session_id: String,
    raw_tokens: Value,
    ip: String,
) -> Result<Value, String> {
    let next = parse_raw_counts(Some(&raw_tokens));
    let mut map = trackers().lock().map_err(|e| e.to_string())?;
    let slot = map.entry(id as u64).or_insert(TrackerSlot {
        state: None,
        db_synced: false,
    });
    let (store, dirty_init) = ensure_init(slot, &store_file, db_file.as_deref());
    let prev = store.sessions.get(&session_id).cloned().unwrap_or_default();
    let delta = prev.delta_to(&next);
    if delta.total() == 0 {
        return Ok(serde_json::json!({ "applied": false, "dirty": dirty_init }));
    }
    store.sessions.insert(session_id, prev.max_with(&next));
    store.all_time.add(&delta);
    let now = now_ms();
    let active_ip = if ip.trim().is_empty() {
        "unknown".to_string()
    } else {
        ip.trim().to_string()
    };
    let entry = store.by_ip.entry(active_ip.clone()).or_default();
    entry.counts.add(&delta);
    entry.updated_at = now;
    prune_ip_entries(&mut store.by_ip, &active_ip);
    Ok(serde_json::json!({ "applied": true, "dirty": true }))
}

pub fn tracker_get_stats(
    id: f64,
    store_file: String,
    db_file: Option<String>,
    ip: String,
) -> Result<Value, String> {
    let mut map = trackers().lock().map_err(|e| e.to_string())?;
    let slot = map.entry(id as u64).or_insert(TrackerSlot {
        state: None,
        db_synced: false,
    });
    let (store, dirty) = ensure_init(slot, &store_file, db_file.as_deref());
    let clean_ip = ip.trim().to_string();
    let ip_tokens = if clean_ip.is_empty() {
        Counts::default().to_json()
    } else {
        store
            .by_ip
            .get(&clean_ip)
            .map(|e| e.counts.to_json())
            .unwrap_or_else(|| Counts::default().to_json())
    };
    Ok(serde_json::json!({
        "dirty": dirty,
        "stats": {
            "allTime": store.all_time.to_json(),
            "ip": clean_ip,
            "ipTokens": ip_tokens,
            "ipCount": store.by_ip.len() as f64,
        }
    }))
}

pub fn tracker_flush(id: f64, store_file: String) -> Result<Value, String> {
    let payload = {
        let mut map = trackers().lock().map_err(|e| e.to_string())?;
        let slot = map.entry(id as u64).or_insert(TrackerSlot {
            state: None,
            db_synced: false,
        });
        if slot.state.is_none() {
            slot.state = Some(load_store_from_file(Path::new(&store_file)));
        }
        serde_json::to_string(&serialize_store(slot.state.as_ref().unwrap())).unwrap_or_default()
    };
    let target = Path::new(&store_file);
    if let Some(parent) = target.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let tmp = target.with_extension(format!("json.{}.tmp", std::process::id()));
    if std::fs::write(&tmp, &payload).is_ok() {
        if std::fs::rename(&tmp, target).is_err() {
            let _ = std::fs::remove_file(&tmp);
            let _ = std::fs::write(target, &payload);
        }
    } else {
        let _ = std::fs::write(target, &payload);
    }
    Ok(Value::Null)
}

#[cfg(test)]
mod tests {
    use super::{
        parse_sse_usage, tracker_create, tracker_flush, tracker_get_stats, tracker_record_usage,
    };

    #[test]
    fn a_database_that_cannot_be_read_does_not_count_as_seeded() {
        // A locked WAL database or a transient EPERM must not be recorded as "already seeded": that
        // flag is saved and every later start skips the historical totals for good.
        let dir = std::env::temp_dir().join(format!("tokens_rs_seed_{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        // Present, so it is not the "no database at all" branch, but not a database this can read.
        let junk = dir.join("junk.db");
        std::fs::write(&junk, b"not a database").unwrap();
        let mut store = super::StoreData::default();

        assert!(!super::reconcile_db(&mut store, Some(&junk.to_string_lossy())));
        assert!(!store.seeded_db);

        // No database at all is not a failure, and it does mark the store: that is what stops the
        // reconcile from running again on every tick.
        assert!(super::reconcile_db(&mut store, None));
        assert!(store.seeded_db);
    }

    #[test]
    fn parses_sse_and_isolates_per_ip_tokens() {
        let blk = "event: message\ndata: {\"type\":\"session.usage.updated\",\"data\":{\"sessionID\":\"ses_1\",\"tokens\":{\"input\":100,\"output\":25,\"reasoning\":10,\"cache\":{\"read\":400,\"write\":5}}}}\n\n";
        let parsed = parse_sse_usage(blk.into()).unwrap();
        assert_eq!(parsed["sessionID"], "ses_1");
        assert_eq!(parsed["tokens"]["total"], 540.0);

        let dir = std::env::temp_dir().join(format!("tokens_rs_test_{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let store = dir.join("infinite-tokens.json").to_string_lossy().into_owned();
        let id = tracker_create().unwrap();

        tracker_record_usage(
            id,
            store.clone(),
            None,
            "s1".into(),
            serde_json::json!({"input": 100, "output": 50, "cache": {"read": 200, "write": 0}}),
            "10.0.0.1".into(),
        )
        .unwrap();
        tracker_record_usage(
            id,
            store.clone(),
            None,
            "s1".into(),
            serde_json::json!({"input": 200, "output": 100, "cache": {"read": 500, "write": 10}}),
            "10.0.0.2".into(),
        )
        .unwrap();
        tracker_flush(id, store.clone()).unwrap();

        let stats1 = tracker_get_stats(id, store.clone(), None, "10.0.0.1".into()).unwrap();
        assert_eq!(stats1["stats"]["allTime"]["total"], 810.0);
        assert_eq!(stats1["stats"]["ipTokens"]["total"], 350.0);
        assert_eq!(stats1["stats"]["ipCount"], 2.0);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
