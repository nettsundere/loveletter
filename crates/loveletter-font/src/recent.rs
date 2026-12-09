//! The fonts a person opened lately, so the next session starts from
//! recognition rather than recall. The list is one small JSON file in the
//! user's config directory. `LOVELETTER_CONFIG_DIR` overrides that directory,
//! which keeps tests hermetic.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::{Error, ErrorCode, Result};

/// How many fonts to remember.
pub const LIMIT: usize = 10;
pub const CONFIG_DIR_ENV: &str = "LOVELETTER_CONFIG_DIR";

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct RecentFonts {
    /// Most recent first. Each is a designspace, UFO or directory path.
    pub fonts: Vec<PathBuf>,
}

/// Where the config lives: the override, or the platform's usual place
/// (on Windows `%APPDATA%\Loveletter`, the folder that follows the person
/// from one computer to the next).
pub fn config_dir() -> PathBuf {
    if let Some(dir) = std::env::var_os(CONFIG_DIR_ENV) {
        return PathBuf::from(dir);
    }
    if cfg!(windows)
        && let Some(roaming) = std::env::var_os("APPDATA").filter(|d| !d.is_empty())
    {
        return PathBuf::from(roaming).join("Loveletter");
    }
    let home = std::env::home_dir().unwrap_or_else(|| PathBuf::from("."));
    if cfg!(target_os = "macos") {
        home.join("Library")
            .join("Application Support")
            .join("Loveletter")
    } else {
        std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| home.join(".config"))
            .join("loveletter")
    }
}

fn file() -> PathBuf {
    config_dir().join("recent.json")
}

impl RecentFonts {
    /// The list as saved. A missing or unreadable file is an empty list: the
    /// list is a convenience, never a reason to fail.
    pub fn load() -> Self {
        std::fs::read(file())
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default()
    }

    pub fn save(&self) -> Result<()> {
        let path = file();
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let text = serde_json::to_string_pretty(self)
            .map_err(|e| Error::new(ErrorCode::Internal, e.to_string()))?;
        std::fs::write(&path, text)?;
        Ok(())
    }

    /// Put `path` first, dropping any earlier mention and anything past the limit.
    pub fn add(&mut self, path: &Path) {
        let path = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
        self.fonts.retain(|p| p != &path);
        self.fonts.insert(0, path);
        self.fonts.truncate(LIMIT);
    }

    pub fn remove(&mut self, path: &Path) {
        let path = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
        self.fonts.retain(|p| p != &path);
    }

    pub fn clear(&mut self) {
        self.fonts.clear();
    }

    /// Load, apply `f`, save: the whole edit in one call.
    pub fn update(f: impl FnOnce(&mut RecentFonts)) -> Result<Self> {
        let mut recent = Self::load();
        f(&mut recent);
        recent.save()?;
        Ok(recent)
    }
}
