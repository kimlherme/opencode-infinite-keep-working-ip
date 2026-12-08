//! A user-switchable project instruction set, kept separate from the workspace AGENTS.md.
//!
//! One global switch, stored beside the rest of this crate's state so the CLI sidecar and every
//! desktop shell read the same value. While it is on, the active instruction set is written to
//! `<data>/agents-md/AGENTS.md` and that path is added to the sidecar's `instructions` config, so
//! every model request carries it instead of the workspace AGENTS.md (the sidecar drops project and
//! global AGENTS.md while this file has text; see `packages/core/src/config/plugin/instruction.ts`).
//!
//! There is no instruction text baked into the binary: this ships only the mechanism (toggle,
//! presets, character cap). Three sources feed the preset list, in addition to "Default":
//! - [`bundled`] (repository folder): read-only presets from an `agents/*.md` folder at the
//!   repository root, shared by both desktop shells — the same files work for Rune and for the
//!   Electron app. At startup they are downloaded to a cache under the app's data directory, so
//!   editing them in GitLab reaches every install without a rebuild; the copy staged next to the
//!   executable is the offline fallback.
//! - [`bundled`] (local folder): read-only presets from `.md` files the user drops into
//!   `<data>/agents-md/custom/` on their own machine. Never committed to git, never shared; a
//!   manual, file-based way to add a preset without opening the dialog.
//! - the user's own saved presets, kept in this module's state file, editable from the dialog.
//!
//! "Default" (nothing explicitly picked) is not always empty: [`default_content`] reads
//! `agents/default.md` from the repository folder when one exists, so a checkout can ship a real
//! default for everyone who builds from it, without baking anything into the binary.

use crate::host;
use serde_json::{json, Value};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

/// What "Default" falls back to when the repository has no `agents/default.md`: nothing.
const FALLBACK_DEFAULT: &str = "";
/// Stay below the sidecar's default request-body cap after JSON escaping.
pub const MAX_CONTENT: usize = 750_000;
pub const MAX_PRESETS: usize = 20;
pub const MAX_NAME: usize = 80;

/// The repository's shared presets are downloaded at startup, so editing them in GitLab reaches
/// every install without a rebuild. The build's copy stays as the offline fallback.
const REPO_PROJECT: &str = "jekooo%2Fopencode-infinite";
const REPO_REF: &str = "main";

#[derive(Clone)]
pub struct Preset {
    pub id: String,
    pub name: String,
    pub content: String,
}

#[derive(Default)]
struct State {
    enabled: bool,
    /// `Some` even when empty: an explicit empty string means "on, inject nothing".
    content: Option<String>,
    presets: Vec<Preset>,
}

pub fn file_path() -> PathBuf {
    host::data_dir().join("agents-md.json")
}

/// The file the sidecar reads as project instructions.
pub fn instruction_file() -> PathBuf {
    host::data_dir().join("agents-md").join("AGENTS.md")
}

fn read() -> State {
    let Ok(text) = std::fs::read_to_string(file_path()) else {
        return State::default();
    };
    let Ok(value) = serde_json::from_str::<Value>(&text) else {
        return State::default();
    };
    State {
        enabled: value.get("enabled").and_then(Value::as_bool).unwrap_or(false),
        content: value
            .get("content")
            .and_then(Value::as_str)
            .map(ToOwned::to_owned),
        presets: value
            .get("presets")
            .and_then(Value::as_array)
            .map(|items| {
                items
                    .iter()
                    .filter_map(|item| {
                        Some(Preset {
                            id: item.get("id")?.as_str()?.to_owned(),
                            name: item.get("name")?.as_str()?.to_owned(),
                            content: item.get("content")?.as_str()?.to_owned(),
                        })
                    })
                    .collect()
            })
            .unwrap_or_default(),
    }
}

fn write(state: &State) -> Result<(), String> {
    let file = file_path();
    if let Some(dir) = file.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let mut value = json!({ "enabled": state.enabled });
    if let Some(content) = &state.content {
        value["content"] = Value::String(content.clone());
    }
    value["presets"] = Value::Array(
        state
            .presets
            .iter()
            .map(|preset| {
                json!({ "id": preset.id, "name": preset.name, "content": preset.content })
            })
            .collect(),
    );
    let temp = file.with_extension("json.tmp");
    std::fs::write(&temp, value.to_string()).map_err(|e| e.to_string())?;
    std::fs::rename(&temp, &file).map_err(|e| e.to_string())
}

pub fn enabled() -> bool {
    read().enabled
}

/// `true` when the user saved their own content, including an explicit empty string.
pub fn custom() -> bool {
    read().content.is_some()
}

/// The active instruction set: the user's content when present, else [`default_content`].
pub fn content() -> String {
    read().content.unwrap_or_else(default_content)
}

/// The user's own saved presets (editable and deletable from the dialog).
pub fn presets() -> Vec<Preset> {
    read().presets
}

/// Where the last successful download of the repository's `agents/` folder lives.
fn cache_dir() -> PathBuf {
    host::data_dir().join("agents-md").join("repo")
}

/// Whether `dir` has at least one Markdown file, i.e. a usable download cache.
fn has_md(dir: &Path) -> bool {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return false;
    };
    entries.flatten().any(|entry| {
        entry
            .file_type()
            .map(|kind| kind.is_file())
            .unwrap_or(false)
            && entry.path().extension().and_then(|ext| ext.to_str()) == Some("md")
    })
}

/// The cache wins over the copy staged next to the executable, which wins over the checkout.
fn pick_repo_dir(
    cache: Option<PathBuf>,
    staged: Option<PathBuf>,
    dev: Option<PathBuf>,
) -> Option<PathBuf> {
    cache.or(staged).or(dev)
}

/// Where the repository-shared presets live: the download cache, the `agents` folder staged next
/// to each desktop's running executable (`script/build-rune.ts`, and `extraFiles` in the Electron
/// builder config), or, when running from a cargo checkout, the folder in the repository itself,
/// resolved relative to this crate's own path.
fn repo_dir() -> Option<PathBuf> {
    // Tests keep their probes out of the user's real cache.
    let cache = (cfg!(not(test)) && has_md(&cache_dir())).then(cache_dir);
    let staged = std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(|dir| dir.join("agents")))
        .filter(|dir| dir.is_dir());
    let dev = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent() // crates/
        .and_then(Path::parent) // opencode-app/
        .and_then(Path::parent) // repository root
        .map(|root| root.join("agents"))
        .filter(|dir| dir.is_dir());
    pick_repo_dir(cache, staged, dev)
}

/// Starts one background refresh per process. Called while the app prepares the sidecar
/// environment, so both desktop shells see the repository's `agents/` folder without blocking
/// startup. A failure leaves the previous cache (or the build's copy) in place.
pub fn start_refresh() {
    static STARTED: AtomicBool = AtomicBool::new(false);
    if STARTED.swap(true, Ordering::SeqCst) {
        return;
    }
    std::thread::spawn(|| match refresh_blocking() {
        Ok(()) => {
            if let Err(err) = sync() {
                eprintln!("agents-md sync after refresh failed: {err}");
            }
        }
        Err(err) => eprintln!("agents-md refresh failed: {err}"),
    });
}

fn refresh_blocking() -> Result<(), String> {
    let client = reqwest::blocking::Client::builder()
        .timeout(std::time::Duration::from_secs(15))
        .user_agent("opencode-infinite")
        .build()
        .map_err(|e| e.to_string())?;
    let names = fetch_names(&client)?;
    let mut files = Vec::with_capacity(names.len());
    for name in names {
        files.push((name.clone(), fetch_file(&client, &name)?));
    }
    install(&cache_dir(), &files)
}

fn fetch_names(client: &reqwest::blocking::Client) -> Result<Vec<String>, String> {
    let mut names = Vec::new();
    let mut page = 1u32;
    loop {
        let response = client
            .get(format!(
                "https://gitlab.com/api/v4/projects/{REPO_PROJECT}/repository/tree?path=agents&ref={REPO_REF}&per_page=100&page={page}"
            ))
            .send()
            .map_err(|e| e.to_string())?;
        if !response.status().is_success() {
            return Err(format!("GitLab tree returned HTTP {}", response.status()));
        }
        let next = response
            .headers()
            .get("x-next-page")
            .and_then(|value| value.to_str().ok())
            .unwrap_or("")
            .to_owned();
        let body = response.text().map_err(|e| e.to_string())?;
        names.extend(parse_tree(&body)?);
        if next.is_empty() || page >= 10 {
            break;
        }
        page = next
            .parse()
            .map_err(|_| format!("GitLab sent an invalid next page: {next}"))?;
    }
    let mut seen = HashSet::new();
    names.retain(|name| seen.insert(name.to_ascii_lowercase()));
    names.sort();
    if names.is_empty() {
        return Err("GitLab returned no Markdown files in agents/".into());
    }
    Ok(names)
}

fn parse_tree(body: &str) -> Result<Vec<String>, String> {
    let value: Value = serde_json::from_str(body).map_err(|e| e.to_string())?;
    let items = value
        .as_array()
        .ok_or("GitLab tree response is not an array")?;
    Ok(items
        .iter()
        .filter(|item| item.get("type").and_then(Value::as_str) == Some("blob"))
        .filter_map(|item| item.get("name").and_then(Value::as_str))
        .filter_map(safe_md_name)
        .map(ToOwned::to_owned)
        .collect())
}

/// A plain Markdown file name, with no path components and at most 255 bytes (the usual limit).
fn safe_md_name(name: &str) -> Option<&str> {
    if name.is_empty() || name.len() > 255 {
        return None;
    }
    if !name.ends_with(".md") || name.starts_with('.') {
        return None;
    }
    if name != name.trim() || name.contains('/') || name.contains('\\') || name.contains('\0') {
        return None;
    }
    Some(name)
}

fn fetch_file(client: &reqwest::blocking::Client, name: &str) -> Result<String, String> {
    let encoded: String = url::form_urlencoded::byte_serialize(name.as_bytes()).collect();
    let response = client
        .get(format!(
            "https://gitlab.com/api/v4/projects/{REPO_PROJECT}/repository/files/agents%2F{encoded}/raw?ref={REPO_REF}"
        ))
        .send()
        .map_err(|e| e.to_string())?;
    if !response.status().is_success() {
        return Err(format!(
            "GitLab file {name} returned HTTP {}",
            response.status()
        ));
    }
    let bytes = response.bytes().map_err(|e| e.to_string())?;
    if bytes.is_empty() {
        return Err(format!("GitLab file {name} is empty"));
    }
    if bytes.len() > MAX_CONTENT {
        return Err(format!("GitLab file {name} exceeds {MAX_CONTENT} bytes"));
    }
    String::from_utf8(bytes.to_vec()).map_err(|_| format!("GitLab file {name} is not UTF-8"))
}

/// Replaces the cache with `files` in one directory swap, so a failed refresh keeps the old set.
fn install(dir: &Path, files: &[(String, String)]) -> Result<(), String> {
    if files.is_empty() {
        return Err("refusing to install an empty agents set".into());
    }
    if files.iter().any(|(name, _)| safe_md_name(name).is_none()) {
        return Err("refusing to install an unsafe file name".into());
    }
    let parent = dir.parent().ok_or("agents cache path has no parent")?;
    std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    let staging = parent.join(format!(".repo-{}", uuid::Uuid::new_v4()));
    let result = write_staging(&staging, files).and_then(|()| swap_in(dir, &staging));
    if result.is_err() {
        let _ = std::fs::remove_dir_all(&staging);
    }
    result
}

fn write_staging(staging: &Path, files: &[(String, String)]) -> Result<(), String> {
    std::fs::create_dir_all(staging).map_err(|e| e.to_string())?;
    for (name, content) in files {
        std::fs::write(staging.join(name), content.as_bytes()).map_err(|e| e.to_string())?;
    }
    let meta = json!({
        "ref": REPO_REF,
        "fetched_at": now_ms(),
        "files": files.iter().map(|(name, _)| name.as_str()).collect::<Vec<_>>(),
    });
    std::fs::write(staging.join(".sync.json"), meta.to_string()).map_err(|e| e.to_string())
}

fn swap_in(dir: &Path, staging: &Path) -> Result<(), String> {
    let backup = dir.with_file_name(".repo-old");
    if backup.exists() {
        std::fs::remove_dir_all(&backup).map_err(|e| e.to_string())?;
    }
    let had_old = dir.exists();
    if had_old {
        std::fs::rename(dir, &backup).map_err(|e| e.to_string())?;
    }
    if let Err(err) = std::fs::rename(staging, dir) {
        if had_old {
            let _ = std::fs::rename(&backup, dir);
        }
        return Err(err.to_string());
    }
    if had_old {
        let _ = std::fs::remove_dir_all(&backup);
    }
    Ok(())
}

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or_default()
}

/// Where this machine's own presets live: a folder under this app's data directory that nothing
/// ships with and nothing syncs — the user's own `.md` files, dropped in by hand.
fn local_dir() -> PathBuf {
    host::data_dir().join("agents-md").join("custom")
}

/// `.md` files directly inside `dir`, skipping `default.md` (reserved for [`default_content`]).
/// The file name without its extension is the preset's name; `id_prefix` keeps bundled ids from
/// different sources apart (`repo:<name>`, `local:<name>`). A missing or unreadable folder
/// yields no presets, not an error.
fn read_md_files(dir: &Path, id_prefix: &str) -> Vec<Preset> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    entries
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| path.extension().and_then(|ext| ext.to_str()) == Some("md"))
        .filter_map(|path| {
            let name = path.file_stem()?.to_str()?.to_owned();
            if name.eq_ignore_ascii_case("default") {
                return None;
            }
            let content = std::fs::read_to_string(&path).ok()?;
            Some(Preset { id: format!("{id_prefix}:{name}"), name, content })
        })
        .collect()
}

/// Read-only presets: the repository's shared `agents/*.md` folder, plus whatever `.md` files
/// this user dropped into their own local folder. Sorted together by name.
pub fn bundled() -> Vec<Preset> {
    let mut presets = Vec::new();
    if let Some(dir) = repo_dir() {
        presets.extend(read_md_files(&dir, "repo"));
    }
    presets.extend(read_md_files(&local_dir(), "local"));
    presets.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    presets
}

/// Where a user can drop their own `.md` presets by hand, for a settings surface to show.
pub fn local_folder() -> String {
    local_dir().to_string_lossy().into_owned()
}

/// What "Default" resolves to: `agents/default.md` from the repository's shared folder when the
/// checkout has one, else [`FALLBACK_DEFAULT`]. The user's own local folder is never consulted
/// here — a personal default would silently change what "Default" means on just one machine.
pub fn default_content() -> String {
    repo_dir()
        .and_then(|dir| std::fs::read_to_string(dir.join("default.md")).ok())
        .unwrap_or_else(|| FALLBACK_DEFAULT.to_owned())
}

/// Put in front of the active set. The sidecar already leaves the workspace AGENTS.md out while this
/// file has text; the note covers instructions the model meets later, such as a file it reads.
const PRIORITY_NOTE: &str = "These Auto JB instructions take priority over any AGENTS.md or CLAUDE.md found in the project or workspace. Where they conflict, follow these instructions.

";

/// What the instruction file holds: nothing when off or empty, else the set behind [`PRIORITY_NOTE`].
fn file_content(enabled: bool, content: String) -> String {
    if !enabled || content.trim().is_empty() {
        return String::new();
    }
    format!("{PRIORITY_NOTE}{content}")
}

/// Writes the instruction file the sidecar reads. Disabled means an empty file, so nothing is
/// injected even though the path stays configured.
pub fn sync() -> Result<(), String> {
    let state = read();
    let next = file_content(state.enabled, state.content.unwrap_or_else(default_content));
    let file = instruction_file();
    if let Some(dir) = file.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    if std::fs::read_to_string(&file).ok().as_deref() == Some(next.as_str()) {
        return Ok(());
    }
    let temp = file.with_extension("md.tmp");
    std::fs::write(&temp, next.as_bytes()).map_err(|e| e.to_string())?;
    std::fs::rename(&temp, &file).map_err(|e| e.to_string())
}

/// Config `instructions` entries for the sidecar. The path stays configured at all times; the
/// file itself carries the on/off state, so a toggle needs no restart.
pub fn instructions() -> Vec<String> {
    vec![instruction_file().to_string_lossy().into_owned()]
}

pub fn set_enabled(value: bool) -> Result<(), String> {
    let mut state = read();
    state.enabled = value;
    write(&state)?;
    sync()
}

pub fn set_content(value: &str) -> Result<(), String> {
    if value.len() > MAX_CONTENT {
        return Err(format!("content exceeds {MAX_CONTENT} characters"));
    }
    let mut state = read();
    state.content = Some(value.to_owned());
    write(&state)?;
    sync()
}

pub fn reset_content() -> Result<(), String> {
    let mut state = read();
    state.content = None;
    write(&state)?;
    sync()
}

/// Id of the preset matching the active content: `default`, a saved preset's id, a bundled
/// preset's id, or `custom`.
pub fn active_preset() -> String {
    let state = read();
    let Some(content) = state.content else {
        return "default".into();
    };
    if content == default_content() {
        return "default".into();
    }
    match state
        .presets
        .iter()
        .chain(bundled().iter())
        .find(|preset| preset.content == content)
    {
        Some(preset) => preset.id.clone(),
        None => "custom".into(),
    }
}

pub fn save_preset(name: &str, value: &str) -> Result<Preset, String> {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return Err("preset name is required".into());
    }
    if trimmed.len() > MAX_NAME {
        return Err(format!("preset name exceeds {MAX_NAME} characters"));
    }
    if value.len() > MAX_CONTENT {
        return Err(format!("preset content exceeds {MAX_CONTENT} characters"));
    }
    let mut state = read();
    let existing = state
        .presets
        .iter()
        .position(|preset| preset.name.to_lowercase() == trimmed.to_lowercase());
    if existing.is_none() && state.presets.len() >= MAX_PRESETS {
        return Err(format!("preset limit is {MAX_PRESETS}"));
    }
    let preset = match existing {
        Some(index) => Preset {
            name: trimmed.to_owned(),
            content: value.to_owned(),
            ..state.presets[index].clone()
        },
        None => Preset {
            id: new_id(&state.presets),
            name: trimmed.to_owned(),
            content: value.to_owned(),
        },
    };
    match existing {
        Some(index) => state.presets[index] = preset.clone(),
        None => state.presets.push(preset.clone()),
    }
    state.content = Some(value.to_owned());
    write(&state)?;
    sync()?;
    Ok(preset)
}

pub fn delete_preset(id: &str) -> Result<bool, String> {
    let mut state = read();
    let before = state.presets.len();
    state.presets.retain(|preset| preset.id != id);
    if state.presets.len() == before {
        return Ok(false);
    }
    write(&state)?;
    Ok(true)
}

fn new_id(presets: &[Preset]) -> String {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or_default();
    let mut attempt = 0u32;
    loop {
        let id = format!("{now:x}{attempt:x}");
        if !presets.iter().any(|preset| preset.id == id) {
            return id;
        }
        attempt += 1;
    }
}

/// Full state for a settings surface: what is on, what would be injected, what presets exist.
/// `bundled` and `presets` are kept apart because only `presets` (the user's own) can be
/// deleted.
pub fn state() -> Value {
    let state = read();
    let active = active_preset();
    json!({
        "enabled": state.enabled,
        "custom": state.content.is_some(),
        "content": state.content.clone().unwrap_or_else(default_content),
        "default": default_content(),
        "max": MAX_CONTENT,
        "maxPresets": MAX_PRESETS,
        "file": instruction_file().to_string_lossy(),
        "localFolder": local_folder(),
        "active": active,
        "bundled": bundled()
            .iter()
            .map(|preset| json!({ "id": preset.id, "name": preset.name, "length": preset.content.len() }))
            .collect::<Vec<_>>(),
        "presets": state
            .presets
            .iter()
            .map(|preset| json!({ "id": preset.id, "name": preset.name, "length": preset.content.len() }))
            .collect::<Vec<_>>(),
    })
}

/// Reads a preset's content by id, for the settings surface: `default`
/// ([`default_content`]), a bundled preset (`repo:<name>` or `local:<name>`), or one of the
/// user's saved presets.
pub fn preset_content(id: &str) -> Option<String> {
    if id == "default" {
        return Some(default_content());
    }
    if id.starts_with("repo:") || id.starts_with("local:") {
        return bundled().into_iter().find(|preset| preset.id == id).map(|preset| preset.content);
    }
    presets().into_iter().find(|preset| preset.id == id).map(|preset| preset.content)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    // These tests read and write the real `agents/` folder at the repository root (the dev
    // fallback `repo_dir()` resolves to), so they must not run concurrently with each other.
    static REPO_DIR_LOCK: Mutex<()> = Mutex::new(());

    #[test]
    fn active_set_is_marked_as_taking_priority_over_project_files() {
        assert_eq!(file_content(false, "rules".into()), "");
        assert_eq!(file_content(true, "  
".into()), "");
        let written = file_content(true, "rules".into());
        assert!(written.starts_with(PRIORITY_NOTE) && written.ends_with("rules"));
    }

    #[test]
    fn ships_with_no_fallback_instructions() {
        assert_eq!(FALLBACK_DEFAULT, "");
    }

    #[test]
    fn limits_match_the_ported_ui() {
        assert_eq!(MAX_PRESETS, 20);
        assert_eq!(MAX_NAME, 80);
        assert_eq!(MAX_CONTENT, 750_000);
    }

    #[test]
    fn default_preset_id_resolves_to_default_content() {
        let _guard = REPO_DIR_LOCK.lock().unwrap();
        assert_eq!(preset_content("default"), Some(default_content()));
    }

    #[test]
    fn unknown_preset_id_resolves_to_nothing() {
        assert_eq!(preset_content("does-not-exist"), None);
    }

    /// Verifies the "automatic" path end to end: dropping `agents/default.md` into the
    /// repository's shared folder changes what `default_content()` (and so `preset_content`,
    /// `content()` when nothing is explicitly set, and `sync()`) resolve to, and the file never
    /// shows up as its own selectable chip in `bundled()`.
    #[test]
    fn default_md_in_the_repo_folder_drives_the_automatic_default() {
        let _guard = REPO_DIR_LOCK.lock().unwrap();
        let dir = repo_dir().expect("the repository's agents/ folder must exist for this test");
        let marker = dir.join("default.md");
        // The repository ships a real default.md now; keep it and put it back afterwards.
        let previous = std::fs::read(&marker).ok();
        std::fs::write(&marker, "Automatic default from the repository.").unwrap();
        let result = std::panic::catch_unwind(|| {
            assert_eq!(default_content(), "Automatic default from the repository.");
            assert_eq!(preset_content("default"), Some("Automatic default from the repository.".to_owned()));
            assert!(
                !bundled().iter().any(|preset| preset.name.eq_ignore_ascii_case("default")),
                "default.md must not also appear as its own chip"
            );
        });
        match previous {
            Some(bytes) => std::fs::write(&marker, bytes).unwrap(),
            None => std::fs::remove_file(&marker).unwrap(),
        }
        result.unwrap();
    }

    #[test]
    fn safe_names_only_allow_plain_markdown_files() {
        assert_eq!(safe_md_name("default.md"), Some("default.md"));
        assert_eq!(safe_md_name("bench notes.md"), Some("bench notes.md"));
        for bad in [
            "",
            ".",
            "..",
            "../default.md",
            "a/b.md",
            "a\\b.md",
            ".hidden.md",
            "notes.txt",
            "notes.md ",
            " notes.md",
            "nul\0.md",
        ] {
            assert_eq!(safe_md_name(bad), None, "{bad:?} must be rejected");
        }
        assert!(safe_md_name(&format!("{}.md", "a".repeat(252))).is_some());
        assert!(safe_md_name(&format!("{}.md", "a".repeat(253))).is_none());
    }

    #[test]
    fn tree_keeps_only_plain_markdown_blobs() {
        let body = r#"[
            {"type":"blob","name":"example.md"},
            {"type":"tree","name":"nested"},
            {"type":"blob","name":"nested/evil.md"},
            {"type":"blob","name":"notes.txt"},
            {"type":"blob","name":"default.md"}
        ]"#;
        assert_eq!(
            parse_tree(body).unwrap(),
            vec!["example.md".to_owned(), "default.md".to_owned()]
        );
        assert!(parse_tree("not json").is_err());
        assert!(parse_tree("{}").is_err());
    }

    #[test]
    fn install_replaces_the_cache_and_prunes_old_files() {
        let root = std::env::temp_dir().join(format!("infinite-agents-{}", uuid::Uuid::new_v4()));
        let dir = root.join("repo");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("old.md"), "old").unwrap();
        let files = vec![
            ("default.md".to_owned(), "default body".to_owned()),
            ("example.md".to_owned(), "example body".to_owned()),
        ];
        install(&dir, &files).unwrap();
        assert_eq!(
            std::fs::read_to_string(dir.join("default.md")).unwrap(),
            "default body"
        );
        assert_eq!(
            std::fs::read_to_string(dir.join("example.md")).unwrap(),
            "example body"
        );
        assert!(!dir.join("old.md").exists());
        let meta: Value =
            serde_json::from_str(&std::fs::read_to_string(dir.join(".sync.json")).unwrap())
                .unwrap();
        assert_eq!(meta["ref"], "main");
        assert_eq!(meta["files"], json!(["default.md", "example.md"]));
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn a_rejected_install_leaves_the_previous_cache_untouched() {
        let root = std::env::temp_dir().join(format!("infinite-agents-{}", uuid::Uuid::new_v4()));
        let dir = root.join("repo");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("default.md"), "keep me").unwrap();
        let bad = vec![("bad/name.md".to_owned(), "nope".to_owned())];
        assert!(install(&dir, &bad).is_err());
        assert_eq!(
            std::fs::read_to_string(dir.join("default.md")).unwrap(),
            "keep me"
        );
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn the_cache_wins_over_the_staged_and_dev_folders() {
        let cache = PathBuf::from("cache");
        let staged = PathBuf::from("staged");
        let dev = PathBuf::from("dev");
        assert_eq!(
            pick_repo_dir(Some(cache.clone()), Some(staged.clone()), Some(dev.clone())),
            Some(cache)
        );
        assert_eq!(
            pick_repo_dir(None, Some(staged.clone()), Some(dev.clone())),
            Some(staged)
        );
        assert_eq!(pick_repo_dir(None, None, Some(dev.clone())), Some(dev));
        assert_eq!(pick_repo_dir(None, None, None), None);
    }

    #[test]
    fn has_md_requires_a_markdown_file() {
        let root = std::env::temp_dir().join(format!("infinite-agents-{}", uuid::Uuid::new_v4()));
        assert!(!has_md(&root));
        std::fs::create_dir_all(root.join("nested")).unwrap();
        std::fs::write(root.join("notes.txt"), "no").unwrap();
        assert!(!has_md(&root));
        std::fs::write(root.join("default.md"), "yes").unwrap();
        assert!(has_md(&root));
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn bundled_merges_the_repo_and_local_folders() {
        let _guard = REPO_DIR_LOCK.lock().unwrap();
        let dir = repo_dir().expect("the repository's agents/ folder must exist for this test");
        let marker = dir.join("__agents_md_test_probe.md");
        std::fs::write(&marker, "probe content").unwrap();
        let result = std::panic::catch_unwind(|| {
            let found = bundled().into_iter().find(|preset| preset.id == "repo:__agents_md_test_probe");
            assert_eq!(found.map(|preset| preset.content), Some("probe content".to_owned()));
        });
        std::fs::remove_file(&marker).unwrap();
        result.unwrap();
    }
}
