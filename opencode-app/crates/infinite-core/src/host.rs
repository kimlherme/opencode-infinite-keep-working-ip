//! Host path resolution shared across Electron and Rune shells.

#![forbid(unsafe_code)]

use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};

#[derive(Clone, Debug, Default)]
pub struct HostPaths {
    pub user_data_dir: Option<PathBuf>,
    pub resources_dir: Option<PathBuf>,
    pub app_path: Option<PathBuf>,
    pub state_dir: Option<PathBuf>,
    pub data_dir: Option<PathBuf>,
    pub config_dir: Option<PathBuf>,
}

static HOST_PATHS: OnceLock<Mutex<HostPaths>> = OnceLock::new();

fn lock() -> &'static Mutex<HostPaths> {
    HOST_PATHS.get_or_init(|| Mutex::new(HostPaths::default()))
}

/// Registers host-provided directories (used by Rune on startup or Electron overrides).
pub fn set_host_paths(paths: HostPaths) {
    if let Ok(mut guard) = lock().lock() {
        *guard = paths;
    }
}

pub fn get_host_paths() -> HostPaths {
    lock().lock().map(|g| g.clone()).unwrap_or_default()
}

pub fn home_dir() -> PathBuf {
    std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."))
}

pub fn user_data_dir() -> PathBuf {
    if let Some(p) = get_host_paths().user_data_dir {
        return p;
    }
    std::env::var_os("OPENCODE_USER_DATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            if cfg!(target_os = "windows") {
                std::env::var_os("APPDATA")
                    .map(PathBuf::from)
                    .unwrap_or_else(|| home_dir().join("AppData").join("Roaming"))
                    .join("ai.opencode.desktop")
            } else {
                home_dir().join(".config").join("OpenCode")
            }
        })
}

pub fn state_dir() -> PathBuf {
    if let Some(p) = get_host_paths().state_dir {
        return p;
    }
    std::env::var_os("LOCALAPPDATA")
        .or_else(|| std::env::var_os("XDG_STATE_HOME"))
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            if cfg!(target_os = "windows") {
                home_dir().join("AppData").join("Local")
            } else {
                home_dir().join(".local").join("state")
            }
        })
        .join("opencode-infinite")
}

pub fn data_dir() -> PathBuf {
    if let Some(p) = get_host_paths().data_dir {
        return p;
    }
    std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| home_dir().join(".local").join("share"))
        .join("opencode")
}

pub fn config_dir() -> PathBuf {
    if let Some(p) = get_host_paths().config_dir {
        return p;
    }
    std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| home_dir().join(".config"))
        .join("opencode")
}

/// Candidate resource directories (explicit host resources, Electron env, exe-adjacent, shared workspace dev dir).
pub fn resource_dirs() -> Vec<PathBuf> {
    let mut out = Vec::new();
    let hp = get_host_paths();
    if let Some(p) = hp.resources_dir {
        out.push(p);
    }
    if let Some(p) = hp.app_path {
        out.push(p.join("resources"));
    }
    if let Some(p) = std::env::var_os("OPENCODE_RESOURCES_PATH") {
        out.push(PathBuf::from(p));
    }
    if let Some(p) = std::env::var_os("OPENCODE_APP_PATH") {
        out.push(PathBuf::from(p).join("resources"));
    }
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        out.push(dir.to_path_buf());
        out.push(dir.join("resources"));
        out.push(dir.join("shared"));
    }
    if let Ok(mut cur) = std::env::current_dir() {
        for _ in 0..8 {
            out.push(cur.join("resources").join("shared"));
            out.push(cur.join("packages").join("desktop").join("resources"));
            if !cur.pop() {
                break;
            }
        }
    }
    out
}
