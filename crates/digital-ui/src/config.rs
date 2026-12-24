//! User configuration persisted as JSON under the per-user config directory
//! (never the Windows registry, SUP-08). Writes are atomic (SUP-07): the file
//! is written to a sibling temp path and renamed into place.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::i18n::Language;
use crate::tokens::ThemeId;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ThemeChoice {
    #[default]
    System,
    ClearLight,
    ClearDark,
    FrostLight,
    FrostDark,
    Inkline,
    Graphite,
    Blueprint,
    Phosphor,
}

impl ThemeChoice {
    pub fn resolve(self, system_dark: bool) -> ThemeId {
        match self {
            ThemeChoice::System => ThemeId::for_system(system_dark),
            ThemeChoice::ClearLight => ThemeId::ClearLight,
            ThemeChoice::ClearDark => ThemeId::ClearDark,
            ThemeChoice::FrostLight => ThemeId::FrostLight,
            ThemeChoice::FrostDark => ThemeId::FrostDark,
            ThemeChoice::Inkline => ThemeId::Inkline,
            ThemeChoice::Graphite => ThemeId::Graphite,
            ThemeChoice::Blueprint => ThemeId::Blueprint,
            ThemeChoice::Phosphor => ThemeId::Phosphor,
        }
    }

    pub fn from_theme(id: ThemeId) -> Self {
        match id {
            ThemeId::ClearLight => ThemeChoice::ClearLight,
            ThemeId::ClearDark => ThemeChoice::ClearDark,
            ThemeId::FrostLight => ThemeChoice::FrostLight,
            ThemeId::FrostDark => ThemeChoice::FrostDark,
            ThemeId::Inkline => ThemeChoice::Inkline,
            ThemeId::Graphite => ThemeChoice::Graphite,
            ThemeId::Blueprint => ThemeChoice::Blueprint,
            ThemeId::Phosphor => ThemeChoice::Phosphor,
        }
    }

    pub fn fixed(self) -> Option<ThemeId> {
        match self {
            ThemeChoice::System => None,
            other => Some(other.resolve(false)),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppConfig {
    pub theme: ThemeChoice,
    pub language: Language,
    pub show_grid: bool,
    pub left_panel: bool,
    pub right_panel: bool,
    pub recent_files: Vec<String>,
}

impl Default for AppConfig {
    fn default() -> Self {
        AppConfig {
            theme: ThemeChoice::System,
            language: Language::Zh,
            show_grid: true,
            left_panel: true,
            right_panel: true,
            recent_files: Vec::new(),
        }
    }
}

impl AppConfig {
    pub fn add_recent(&mut self, path: &Path) {
        let text = path.to_string_lossy().into_owned();
        self.recent_files.retain(|p| p != &text);
        self.recent_files.insert(0, text);
        self.recent_files.truncate(10);
    }
}

/// `%APPDATA%\Digital-RS` on Windows; XDG/HOME fallback keeps the config layer
/// portable. `DIGITAL_RS_CONFIG_DIR` overrides for tests and portable setups.
pub fn config_dir() -> PathBuf {
    if let Some(dir) = std::env::var_os("DIGITAL_RS_CONFIG_DIR")
        && !dir.is_empty()
    {
        return PathBuf::from(dir);
    }
    if cfg!(windows)
        && let Some(appdata) = std::env::var_os("APPDATA")
        && !appdata.is_empty()
    {
        return PathBuf::from(appdata).join("Digital-RS");
    }
    if let Some(xdg) = std::env::var_os("XDG_CONFIG_HOME")
        && !xdg.is_empty()
    {
        return PathBuf::from(xdg).join("digital-rs");
    }
    if let Some(home) = std::env::var_os("HOME") {
        return PathBuf::from(home).join(".config").join("digital-rs");
    }
    PathBuf::from(".digital-rs")
}

pub fn config_path() -> PathBuf {
    config_dir().join("config.json")
}

/// Loads configuration; a missing or corrupt file yields defaults. A corrupt
/// file is preserved as `config.json.corrupt` so the user can inspect it.
pub fn load_from(path: &Path) -> AppConfig {
    let Ok(text) = std::fs::read_to_string(path) else {
        return AppConfig::default();
    };
    match serde_json::from_str::<AppConfig>(&text) {
        Ok(cfg) => cfg,
        Err(_) => {
            let backup = path.with_extension("json.corrupt");
            let _ = std::fs::rename(path, backup);
            AppConfig::default()
        }
    }
}

/// Atomic save: write to `<file>.tmp`, then rename over the target.
pub fn save_to(path: &Path, cfg: &AppConfig) -> Result<(), String> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
    }
    let json = serde_json::to_string_pretty(cfg).map_err(|e| e.to_string())?;
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, json.as_bytes()).map_err(|e| format!("{}: {e}", tmp.display()))?;
    std::fs::rename(&tmp, path).map_err(|e| format!("{}: {e}", path.display()))
}

pub fn load() -> AppConfig {
    load_from(&config_path())
}

pub fn save(cfg: &AppConfig) -> Result<(), String> {
    save_to(&config_path(), cfg)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("digital_rs_ui_{name}_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn roundtrip_save_and_load() {
        let dir = temp_dir("roundtrip");
        let path = dir.join("config.json");
        let mut cfg = AppConfig {
            theme: ThemeChoice::Blueprint,
            language: Language::En,
            show_grid: false,
            left_panel: false,
            right_panel: true,
            ..Default::default()
        };
        cfg.add_recent(Path::new("C:/work/FullAdder.dig"));
        cfg.add_recent(Path::new("C:/work/Other.dig"));
        cfg.add_recent(Path::new("C:/work/FullAdder.dig"));
        assert_eq!(cfg.recent_files.len(), 2);
        assert_eq!(cfg.recent_files[0], "C:/work/FullAdder.dig");
        save_to(&path, &cfg).unwrap();
        assert!(!path.with_extension("json.tmp").exists());
        assert_eq!(load_from(&path), cfg);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn corrupt_file_recovers_defaults_and_is_preserved() {
        let dir = temp_dir("corrupt");
        let path = dir.join("config.json");
        std::fs::write(&path, "{ not json").unwrap();
        let cfg = load_from(&path);
        assert_eq!(cfg, AppConfig::default());
        assert!(path.with_extension("json.corrupt").exists());
        assert!(!path.exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn partial_json_uses_defaults_for_missing_fields() {
        let dir = temp_dir("partial");
        let path = dir.join("config.json");
        std::fs::write(&path, r#"{"theme":"phosphor","language":"en"}"#).unwrap();
        let cfg = load_from(&path);
        assert_eq!(cfg.theme, ThemeChoice::Phosphor);
        assert_eq!(cfg.language, Language::En);
        assert!(cfg.show_grid);
        assert!(cfg.left_panel && cfg.right_panel);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn theme_choice_resolves_system_and_fixed() {
        assert_eq!(ThemeChoice::System.resolve(false), ThemeId::ClearLight);
        assert_eq!(ThemeChoice::System.resolve(true), ThemeId::ClearDark);
        assert_eq!(ThemeChoice::Phosphor.resolve(false), ThemeId::Phosphor);
        assert_eq!(ThemeChoice::FrostDark.resolve(false), ThemeId::FrostDark);
        assert_eq!(
            ThemeChoice::fixed(ThemeChoice::Blueprint),
            Some(ThemeId::Blueprint)
        );
    }
}
