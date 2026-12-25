//! User configuration persisted as JSON under the per-user config directory
//! (never the Windows registry, SUP-08). Writes are atomic (SUP-07): the file
//! is written to a unique sibling temp path, fsynced and renamed into place.
//!
//! Reliability rules:
//! - Unknown JSON keys are preserved across load/save (`AppConfig::extra`), so
//!   newer builds can add fields without older builds dropping them.
//! - A missing file yields defaults without touching the disk.
//! - A corrupt file is backed up as `config.json.corrupt` and defaults are
//!   returned; [`load_from_with_report`] / [`load_with_report`] expose the
//!   outcome through [`ConfigLoadReport`].

use std::collections::BTreeMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use serde::{Deserialize, Serialize};
use serde_json::Value;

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
    /// Unknown keys read from the config file, preserved verbatim on save.
    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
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
            extra: BTreeMap::new(),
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

/// Outcome of loading the configuration file, including recovery details.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ConfigLoadReport {
    /// File that was read.
    pub path: PathBuf,
    /// `true` when the file existed and parsed successfully.
    pub loaded: bool,
    /// `true` when defaults were returned (missing, unreadable or corrupt file).
    pub defaulted: bool,
    /// `true` when a corrupt file was backed up and defaults were returned.
    pub recovered: bool,
    /// Where the corrupt file was moved, when recovery succeeded.
    pub corrupt_backup: Option<PathBuf>,
    /// Parse or I/O error detail, when loading did not succeed cleanly.
    pub error: Option<String>,
}

impl ConfigLoadReport {
    /// Path of the corrupt backup, if one was written.
    pub fn corrupt_backup_path(&self) -> Option<&Path> {
        self.corrupt_backup.as_deref()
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

/// Backup path used when a corrupt config file is recovered.
pub fn corrupt_backup_path(path: &Path) -> PathBuf {
    path.with_extension("json.corrupt")
}

/// Loads configuration; a missing or corrupt file yields defaults. A corrupt
/// file is preserved as `config.json.corrupt` so the user can inspect it.
pub fn load_from(path: &Path) -> AppConfig {
    load_from_with_report(path).0
}

/// Loads configuration and reports how it was obtained (loaded, defaulted or
/// recovered from a corrupt file).
pub fn load_from_with_report(path: &Path) -> (AppConfig, ConfigLoadReport) {
    let mut report = ConfigLoadReport {
        path: path.to_path_buf(),
        ..Default::default()
    };
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            report.defaulted = true;
            return (AppConfig::default(), report);
        }
        Err(e) => {
            report.defaulted = true;
            report.error = Some(format!("{}: {e}", path.display()));
            return (AppConfig::default(), report);
        }
    };
    let text = text.strip_prefix('\u{feff}').unwrap_or(&text);
    match serde_json::from_str::<AppConfig>(text) {
        Ok(cfg) => {
            report.loaded = true;
            (cfg, report)
        }
        Err(e) => {
            report.defaulted = true;
            report.recovered = true;
            report.error = Some(e.to_string());
            match backup_corrupt(path) {
                Ok(backup) => report.corrupt_backup = Some(backup),
                Err(backup_err) => {
                    report.error = Some(format!("{}: {e}; {backup_err}", path.display()));
                }
            }
            (AppConfig::default(), report)
        }
    }
}

fn backup_corrupt(path: &Path) -> Result<PathBuf, String> {
    let backup = corrupt_backup_path(path);
    match std::fs::rename(path, &backup) {
        Ok(()) => Ok(backup),
        Err(rename_err) => {
            // Fall back to copy + remove when rename is blocked (for example
            // by another process holding the file open).
            std::fs::copy(path, &backup).map_err(|copy_err| {
                format!(
                    "备份损坏配置到 {} 失败：{rename_err}；{copy_err}",
                    backup.display()
                )
            })?;
            let _ = std::fs::remove_file(path);
            Ok(backup)
        }
    }
}

static TMP_COUNTER: AtomicU64 = AtomicU64::new(0);

fn unique_tmp_path(path: &Path) -> PathBuf {
    let seq = TMP_COUNTER.fetch_add(1, Ordering::Relaxed);
    let file_name = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| "config.json".to_string());
    let tmp_name = format!("{file_name}.tmp-{}-{seq}", std::process::id());
    match path.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent.join(tmp_name),
        _ => PathBuf::from(tmp_name),
    }
}

/// Atomically writes `bytes` to `path`: create parent directories, write a
/// unique sibling temp file, fsync it, then rename it over the target. The
/// temp file is removed if any step fails.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> Result<(), String> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
    }
    let tmp = unique_tmp_path(path);
    let result = (|| -> Result<(), String> {
        let mut file =
            std::fs::File::create(&tmp).map_err(|e| format!("{}: {e}", tmp.display()))?;
        file.write_all(bytes)
            .map_err(|e| format!("{}: {e}", tmp.display()))?;
        file.sync_all()
            .map_err(|e| format!("{}: {e}", tmp.display()))?;
        drop(file);
        std::fs::rename(&tmp, path).map_err(|e| format!("{}: {e}", path.display()))
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    result
}

/// Atomic save: serialize to JSON and write via [`write_atomic`]. Unknown keys
/// captured in [`AppConfig::extra`] are written back unchanged.
pub fn save_to(path: &Path, cfg: &AppConfig) -> Result<(), String> {
    let mut json = serde_json::to_string_pretty(cfg).map_err(|e| e.to_string())?;
    json.push('\n');
    write_atomic(path, json.as_bytes())
}

pub fn load() -> AppConfig {
    load_with_report().0
}

/// Loads the per-user configuration and reports how it was obtained.
pub fn load_with_report() -> (AppConfig, ConfigLoadReport) {
    load_from_with_report(&config_path())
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

    fn tmp_leftovers(dir: &Path) -> Vec<String> {
        std::fs::read_dir(dir)
            .unwrap()
            .filter_map(|e| e.ok())
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .filter(|name| name.contains(".tmp-"))
            .collect()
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
        assert!(tmp_leftovers(&dir).is_empty());
        assert_eq!(load_from(&path), cfg);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn all_theme_choices_roundtrip() {
        let dir = temp_dir("themes");
        let path = dir.join("config.json");
        let choices = [
            ThemeChoice::System,
            ThemeChoice::ClearLight,
            ThemeChoice::ClearDark,
            ThemeChoice::FrostLight,
            ThemeChoice::FrostDark,
            ThemeChoice::Inkline,
            ThemeChoice::Graphite,
            ThemeChoice::Blueprint,
            ThemeChoice::Phosphor,
        ];
        for choice in choices {
            let cfg = AppConfig {
                theme: choice,
                ..Default::default()
            };
            save_to(&path, &cfg).unwrap();
            let loaded = load_from(&path);
            assert_eq!(loaded.theme, choice);
            assert_eq!(loaded, cfg);
        }
        // Serialized names stay snake_case for every variant.
        for (choice, name) in [
            (ThemeChoice::System, "system"),
            (ThemeChoice::ClearLight, "clear_light"),
            (ThemeChoice::ClearDark, "clear_dark"),
            (ThemeChoice::FrostLight, "frost_light"),
            (ThemeChoice::FrostDark, "frost_dark"),
            (ThemeChoice::Inkline, "inkline"),
            (ThemeChoice::Graphite, "graphite"),
            (ThemeChoice::Blueprint, "blueprint"),
            (ThemeChoice::Phosphor, "phosphor"),
        ] {
            let json = serde_json::to_string(&choice).unwrap();
            assert_eq!(json, format!("\"{name}\""));
            let parsed: ThemeChoice = serde_json::from_str(&json).unwrap();
            assert_eq!(parsed, choice);
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn unknown_keys_are_preserved_across_save_and_load() {
        let dir = temp_dir("unknown");
        let path = dir.join("config.json");
        std::fs::write(
            &path,
            r#"{
                "theme": "frost_dark",
                "language": "en",
                "show_grid": false,
                "future_flag": true,
                "future_text": "keep me",
                "future_nested": {"a": [1, 2, 3], "b": null},
                "future_number": 42
            }"#,
        )
        .unwrap();
        let (mut cfg, report) = load_from_with_report(&path);
        assert!(report.loaded);
        assert!(!report.defaulted && !report.recovered);
        assert_eq!(cfg.theme, ThemeChoice::FrostDark);
        assert_eq!(cfg.language, Language::En);
        assert!(!cfg.show_grid);
        assert!(cfg.left_panel && cfg.right_panel);
        assert_eq!(cfg.extra.len(), 4);
        assert!(!cfg.extra.contains_key("theme"));
        assert_eq!(cfg.extra["future_flag"], Value::Bool(true));
        assert_eq!(cfg.extra["future_text"], Value::String("keep me".into()));
        assert_eq!(cfg.extra["future_number"], Value::from(42));

        cfg.add_recent(Path::new("C:/work/New.dig"));
        save_to(&path, &cfg).unwrap();
        let raw: Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(raw["theme"], "frost_dark");
        assert_eq!(raw["language"], "en");
        assert_eq!(raw["show_grid"], false);
        assert_eq!(raw["recent_files"][0], "C:/work/New.dig");
        assert_eq!(raw["future_flag"], true);
        assert_eq!(raw["future_text"], "keep me");
        assert_eq!(raw["future_nested"]["a"], serde_json::json!([1, 2, 3]));
        assert_eq!(raw["future_nested"]["b"], Value::Null);
        assert_eq!(raw["future_number"], 42);
        assert_eq!(load_from(&path), cfg);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn corrupt_file_recovers_defaults_and_is_preserved() {
        let dir = temp_dir("corrupt");
        let path = dir.join("config.json");
        std::fs::write(&path, "{ not json").unwrap();
        let (cfg, report) = load_from_with_report(&path);
        assert_eq!(cfg, AppConfig::default());
        assert!(!report.loaded);
        assert!(report.defaulted);
        assert!(report.recovered);
        assert!(report.error.is_some());
        let backup = path.with_extension("json.corrupt");
        assert_eq!(report.corrupt_backup, Some(backup.clone()));
        assert_eq!(report.corrupt_backup_path(), Some(backup.as_path()));
        assert!(backup.exists());
        assert_eq!(std::fs::read_to_string(&backup).unwrap(), "{ not json");
        assert!(!path.exists());
        // The plain API behaves the same way.
        std::fs::write(&path, "not json at all").unwrap();
        assert_eq!(load_from(&path), AppConfig::default());
        assert!(backup.exists());
        assert!(!path.exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn corrupt_file_with_wrong_field_type_is_recovered() {
        let dir = temp_dir("corrupt-type");
        let path = dir.join("config.json");
        std::fs::write(&path, r#"{"theme":"no_such_theme"}"#).unwrap();
        let (cfg, report) = load_from_with_report(&path);
        assert_eq!(cfg, AppConfig::default());
        assert!(report.recovered);
        assert!(report.corrupt_backup.is_some());
        assert!(path.with_extension("json.corrupt").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn missing_file_reports_defaults_without_recovery() {
        let dir = temp_dir("missing");
        let path = dir.join("config.json");
        let (cfg, report) = load_from_with_report(&path);
        assert_eq!(cfg, AppConfig::default());
        assert!(!report.loaded);
        assert!(report.defaulted);
        assert!(!report.recovered);
        assert_eq!(report.corrupt_backup, None);
        assert_eq!(report.error, None);
        assert!(!path.exists());
        assert!(!path.with_extension("json.corrupt").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn partial_json_uses_defaults_for_missing_fields() {
        let dir = temp_dir("partial");
        let path = dir.join("config.json");
        std::fs::write(&path, r#"{"theme":"phosphor","language":"en"}"#).unwrap();
        let (cfg, report) = load_from_with_report(&path);
        assert!(report.loaded);
        assert!(!report.defaulted && !report.recovered);
        assert_eq!(cfg.theme, ThemeChoice::Phosphor);
        assert_eq!(cfg.language, Language::En);
        assert!(cfg.show_grid);
        assert!(cfg.left_panel && cfg.right_panel);
        assert!(cfg.recent_files.is_empty());
        assert!(cfg.extra.is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn bom_prefixed_config_loads() {
        let dir = temp_dir("bom");
        let path = dir.join("config.json");
        std::fs::write(&path, "\u{feff}{\"theme\":\"inkline\"}").unwrap();
        let (cfg, report) = load_from_with_report(&path);
        assert!(report.loaded);
        assert_eq!(cfg.theme, ThemeChoice::Inkline);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn atomic_write_replaces_existing_and_cleans_up_on_failure() {
        let dir = temp_dir("atomic");
        let path = dir.join("nested").join("config.json");
        write_atomic(&path, b"first").unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "first");
        write_atomic(&path, b"second").unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "second");
        assert!(tmp_leftovers(path.parent().unwrap()).is_empty());

        // Renaming over a directory fails; the temp file must be removed.
        let blocked = dir.join("blocked");
        std::fs::create_dir_all(&blocked).unwrap();
        assert!(write_atomic(&blocked, b"data").is_err());
        assert!(tmp_leftovers(&dir).is_empty());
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
