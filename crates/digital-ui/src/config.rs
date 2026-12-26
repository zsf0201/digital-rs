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
use crate::remote::DEFAULT_REMOTE_PORT;
use crate::tokens::ThemeId;

/// Maximum number of entries kept in [`AppConfig::recent_files`].
pub const MAX_RECENT_FILES: usize = 10;
/// Font scale bounds accepted by [`AppConfig::effective_font_scale`].
pub const FONT_SCALE_MIN: f32 = 0.5;
pub const FONT_SCALE_MAX: f32 = 4.0;
/// Default and bounds for the simulation step budget.
pub const DEFAULT_MAX_STEPS: u32 = 1000;
pub const MIN_MAX_STEPS: u32 = 500;
pub const MAX_MAX_STEPS: u32 = 100_000;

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

/// Last known main-window position and size in logical pixels (GUI-06).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct WindowBoundsConfig {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Default for WindowBoundsConfig {
    fn default() -> Self {
        Self {
            x: 0.0,
            y: 0.0,
            w: 1440.0,
            h: 900.0,
        }
    }
}

impl WindowBoundsConfig {
    pub fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }

    /// True when every component is finite and the size is positive.
    pub fn is_valid(&self) -> bool {
        self.x.is_finite()
            && self.y.is_finite()
            && self.w.is_finite()
            && self.h.is_finite()
            && self.w > 0.0
            && self.h > 0.0
    }

    /// Clamps the size to at least `min_w` × `min_h` and sanitises the origin.
    pub fn clamped(self, min_w: f32, min_h: f32) -> Self {
        let x = if self.x.is_finite() { self.x } else { 0.0 };
        let y = if self.y.is_finite() { self.y } else { 0.0 };
        let w = if self.w.is_finite() {
            self.w.max(min_w)
        } else {
            min_w
        };
        let h = if self.h.is_finite() {
            self.h.max(min_h)
        } else {
            min_h
        };
        Self { x, y, w, h }
    }
}

/// Runtime value of one settings-dialog control, keyed by the matching
/// [`AppConfig`] field name.
#[derive(Clone, Debug, PartialEq)]
pub enum SettingValue {
    Bool(bool),
    Integer(i64),
    Float(f32),
    Text(String),
    Theme(ThemeChoice),
    Language(Language),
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
    /// Appearance: UI font scale (1.0 = 100 %).
    pub font_scale: f32,
    /// Appearance: disable transitions regardless of the system setting.
    pub reduce_motion: bool,
    /// Appearance: draw wire bit-width badges.
    pub show_wire_width: bool,
    /// Editor: connect a placed element to nearby wires automatically.
    pub auto_wire: bool,
    /// Editor: show pin names on the canvas.
    pub show_pin_names: bool,
    /// Editor: snap dragged elements and wires to the grid.
    pub snap_to_grid: bool,
    /// Editor: Ctrl + wheel zooms the canvas.
    pub wheel_zoom: bool,
    /// Editor: draw gates with IEEE shapes (`SETTINGS_IEEE_SHAPES`).
    pub ieee_shapes: bool,
    /// Editor: draw wires and bodies with thin strokes.
    pub thin_lines: bool,
    /// Editor: macOS-style mouse modifiers (`SETTINGS_MAC_MOUSE`).
    pub mac_mouse: bool,
    /// Editor: ask for a new label when renaming a tab.
    pub rename_tabs: bool,
    /// Editor: ask for a new net name when renaming a tunnel.
    pub rename_tunnels: bool,
    /// Editor: accept `=` as `+` in expression input.
    pub equals_as_plus: bool,
    /// Simulation: run clocks in real time.
    pub realtime_clock: bool,
    /// Simulation: maximum steps executed per simulation tick.
    pub max_steps: u32,
    /// Simulation: recover from oscillating networks instead of failing.
    pub oscillation_recovery: bool,
    /// Files: periodically save the open document.
    pub auto_save: bool,
    /// Files: offer to restore the last session on startup.
    pub auto_recover: bool,
    /// Files: number of entries kept in [`AppConfig::recent_files`].
    pub recent_limit: usize,
    /// Tutorial: the first-run tutorial has been completed or skipped.
    pub tutorial_seen: bool,
    /// Last main-window bounds, restored on startup (GUI-06).
    pub window_bounds: Option<WindowBoundsConfig>,
    /// Updates: check for a new release on startup.
    pub check_update_on_startup: bool,
    /// Remote control: start the TCP server on launch.
    pub remote_enabled: bool,
    /// Remote control: TCP port.
    pub remote_port: u16,
    /// HDL toolchain configuration file (`.config`) injected into the menu bar.
    pub toolchain_config: String,
    /// Optional GHDL executable override (EXT-01).
    pub ghdl_path: String,
    /// Optional Icarus Verilog executable override (EXT-02).
    pub iverilog_path: String,
    /// Custom element-library directory (FILE-06); empty uses the bundled `lib/`.
    pub library_path: String,
    /// Experimental features (FILE-13 `experimental` startup argument).
    pub experimental_mode: bool,
    /// Show the component tree at startup (`SETTINGS_DEFAULT_TREESELECT`).
    pub default_tree_select: bool,
    /// Remembered positions/sizes of secondary windows keyed by dialog name (FILE-14).
    pub dialog_positions: BTreeMap<String, WindowBoundsConfig>,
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
            font_scale: 1.0,
            reduce_motion: false,
            show_wire_width: false,
            auto_wire: true,
            show_pin_names: true,
            snap_to_grid: true,
            wheel_zoom: true,
            ieee_shapes: true,
            thin_lines: false,
            mac_mouse: false,
            rename_tabs: true,
            rename_tunnels: true,
            equals_as_plus: false,
            realtime_clock: false,
            max_steps: DEFAULT_MAX_STEPS,
            oscillation_recovery: true,
            auto_save: false,
            auto_recover: false,
            recent_limit: MAX_RECENT_FILES,
            tutorial_seen: false,
            window_bounds: None,
            check_update_on_startup: false,
            remote_enabled: false,
            remote_port: DEFAULT_REMOTE_PORT,
            toolchain_config: String::new(),
            ghdl_path: String::new(),
            iverilog_path: String::new(),
            library_path: String::new(),
            experimental_mode: false,
            default_tree_select: false,
            dialog_positions: BTreeMap::new(),
            extra: BTreeMap::new(),
        }
    }
}

impl AppConfig {
    /// Effective recent-file cap (1..=[`MAX_RECENT_FILES`]).
    pub fn effective_recent_limit(&self) -> usize {
        self.recent_limit.clamp(1, MAX_RECENT_FILES)
    }

    /// Adds `path` at the front of the recent list, de-duplicating and
    /// truncating to the configured limit.
    pub fn add_recent(&mut self, path: &Path) {
        let text = path.to_string_lossy().into_owned();
        if text.is_empty() {
            return;
        }
        self.recent_files.retain(|p| p != &text);
        self.recent_files.insert(0, text);
        self.recent_files.truncate(self.effective_recent_limit());
    }

    /// Removes one entry from the recent list; returns `true` when removed.
    pub fn remove_recent(&mut self, path: &Path) -> bool {
        self.remove_recent_entry(&path.to_string_lossy())
    }

    /// Removes one entry by its stored string; returns `true` when removed.
    pub fn remove_recent_entry(&mut self, path: &str) -> bool {
        let before = self.recent_files.len();
        self.recent_files.retain(|p| p != path);
        self.recent_files.len() != before
    }

    /// Drops recent entries whose file no longer exists; returns the number
    /// of removed entries.
    pub fn prune_missing(&mut self) -> usize {
        let before = self.recent_files.len();
        self.recent_files.retain(|p| Path::new(p).exists());
        before - self.recent_files.len()
    }

    /// Existing recent entries, newest first.
    pub fn existing_recent(&self) -> Vec<&str> {
        self.recent_files
            .iter()
            .map(String::as_str)
            .filter(|p| Path::new(p).exists())
            .collect()
    }

    /// Sets the recent-file cap (clamped to 1..=[`MAX_RECENT_FILES`]) and
    /// truncates the list accordingly.
    pub fn set_recent_limit(&mut self, limit: usize) {
        self.recent_limit = limit.clamp(1, MAX_RECENT_FILES);
        self.recent_files.truncate(self.recent_limit);
    }

    /// Font scale clamped to the supported range.
    pub fn effective_font_scale(&self) -> f32 {
        if self.font_scale.is_finite() {
            self.font_scale.clamp(FONT_SCALE_MIN, FONT_SCALE_MAX)
        } else {
            1.0
        }
    }

    /// Simulation step budget clamped to the supported range.
    pub fn effective_max_steps(&self) -> u32 {
        self.max_steps.clamp(MIN_MAX_STEPS, MAX_MAX_STEPS)
    }

    /// Custom library directory when configured and non-empty (FILE-06).
    pub fn library_path_buf(&self) -> Option<PathBuf> {
        let trimmed = self.library_path.trim();
        if trimmed.is_empty() {
            None
        } else {
            Some(PathBuf::from(trimmed))
        }
    }

    /// Remembered bounds of a secondary window (FILE-14); invalid entries are
    /// ignored.
    pub fn dialog_position(&self, key: &str) -> Option<WindowBoundsConfig> {
        self.dialog_positions
            .get(key)
            .copied()
            .filter(WindowBoundsConfig::is_valid)
    }

    /// Stores the bounds of a secondary window; invalid bounds are ignored.
    pub fn set_dialog_position(&mut self, key: &str, bounds: WindowBoundsConfig) -> bool {
        if key.is_empty() || !bounds.is_valid() {
            return false;
        }
        self.dialog_positions.insert(key.to_string(), bounds);
        true
    }

    /// Forgets the remembered bounds of a secondary window.
    pub fn clear_dialog_position(&mut self, key: &str) -> bool {
        self.dialog_positions.remove(key).is_some()
    }

    /// Remote-control port, falling back to the default when zero.
    pub fn effective_remote_port(&self) -> u16 {
        if self.remote_port == 0 {
            DEFAULT_REMOTE_PORT
        } else {
            self.remote_port
        }
    }

    /// Reads one setting by its field name.
    pub fn get_setting(&self, key: &str) -> Option<SettingValue> {
        Some(match key {
            "theme" => SettingValue::Theme(self.theme),
            "language" => SettingValue::Language(self.language),
            "show_grid" => SettingValue::Bool(self.show_grid),
            "left_panel" => SettingValue::Bool(self.left_panel),
            "right_panel" => SettingValue::Bool(self.right_panel),
            "font_scale" => SettingValue::Float(self.font_scale),
            "reduce_motion" => SettingValue::Bool(self.reduce_motion),
            "show_wire_width" => SettingValue::Bool(self.show_wire_width),
            "auto_wire" => SettingValue::Bool(self.auto_wire),
            "show_pin_names" => SettingValue::Bool(self.show_pin_names),
            "snap_to_grid" => SettingValue::Bool(self.snap_to_grid),
            "wheel_zoom" => SettingValue::Bool(self.wheel_zoom),
            "ieee_shapes" => SettingValue::Bool(self.ieee_shapes),
            "thin_lines" => SettingValue::Bool(self.thin_lines),
            "mac_mouse" => SettingValue::Bool(self.mac_mouse),
            "rename_tabs" => SettingValue::Bool(self.rename_tabs),
            "rename_tunnels" => SettingValue::Bool(self.rename_tunnels),
            "equals_as_plus" => SettingValue::Bool(self.equals_as_plus),
            "realtime_clock" => SettingValue::Bool(self.realtime_clock),
            "max_steps" => SettingValue::Integer(i64::from(self.max_steps)),
            "oscillation_recovery" => SettingValue::Bool(self.oscillation_recovery),
            "auto_save" => SettingValue::Bool(self.auto_save),
            "auto_recover" => SettingValue::Bool(self.auto_recover),
            "recent_limit" => SettingValue::Integer(self.recent_limit as i64),
            "tutorial_seen" => SettingValue::Bool(self.tutorial_seen),
            "check_update_on_startup" => SettingValue::Bool(self.check_update_on_startup),
            "remote_enabled" => SettingValue::Bool(self.remote_enabled),
            "remote_port" => SettingValue::Integer(i64::from(self.remote_port)),
            "toolchain_config" => SettingValue::Text(self.toolchain_config.clone()),
            "ghdl_path" => SettingValue::Text(self.ghdl_path.clone()),
            "iverilog_path" => SettingValue::Text(self.iverilog_path.clone()),
            "library_path" => SettingValue::Text(self.library_path.clone()),
            "experimental_mode" => SettingValue::Bool(self.experimental_mode),
            "default_tree_select" => SettingValue::Bool(self.default_tree_select),
            _ => return None,
        })
    }

    /// Applies one setting by its field name, clamping numeric values.
    /// Returns `false` for unknown keys or mismatched value types.
    pub fn apply_setting(&mut self, key: &str, value: &SettingValue) -> bool {
        match (key, value) {
            ("theme", SettingValue::Theme(theme)) => self.theme = *theme,
            ("language", SettingValue::Language(lang)) => self.language = *lang,
            ("show_grid", SettingValue::Bool(v)) => self.show_grid = *v,
            ("left_panel", SettingValue::Bool(v)) => self.left_panel = *v,
            ("right_panel", SettingValue::Bool(v)) => self.right_panel = *v,
            ("font_scale", SettingValue::Float(v)) => {
                if !v.is_finite() {
                    return false;
                }
                self.font_scale = v.clamp(FONT_SCALE_MIN, FONT_SCALE_MAX);
            }
            ("reduce_motion", SettingValue::Bool(v)) => self.reduce_motion = *v,
            ("show_wire_width", SettingValue::Bool(v)) => self.show_wire_width = *v,
            ("auto_wire", SettingValue::Bool(v)) => self.auto_wire = *v,
            ("show_pin_names", SettingValue::Bool(v)) => self.show_pin_names = *v,
            ("snap_to_grid", SettingValue::Bool(v)) => self.snap_to_grid = *v,
            ("wheel_zoom", SettingValue::Bool(v)) => self.wheel_zoom = *v,
            ("ieee_shapes", SettingValue::Bool(v)) => self.ieee_shapes = *v,
            ("thin_lines", SettingValue::Bool(v)) => self.thin_lines = *v,
            ("mac_mouse", SettingValue::Bool(v)) => self.mac_mouse = *v,
            ("rename_tabs", SettingValue::Bool(v)) => self.rename_tabs = *v,
            ("rename_tunnels", SettingValue::Bool(v)) => self.rename_tunnels = *v,
            ("equals_as_plus", SettingValue::Bool(v)) => self.equals_as_plus = *v,
            ("realtime_clock", SettingValue::Bool(v)) => self.realtime_clock = *v,
            ("max_steps", SettingValue::Integer(v)) => {
                self.max_steps =
                    (*v).clamp(i64::from(MIN_MAX_STEPS), i64::from(MAX_MAX_STEPS)) as u32;
            }
            ("oscillation_recovery", SettingValue::Bool(v)) => self.oscillation_recovery = *v,
            ("auto_save", SettingValue::Bool(v)) => self.auto_save = *v,
            ("auto_recover", SettingValue::Bool(v)) => self.auto_recover = *v,
            ("recent_limit", SettingValue::Integer(v)) => {
                self.set_recent_limit((*v).clamp(1, MAX_RECENT_FILES as i64) as usize);
            }
            ("tutorial_seen", SettingValue::Bool(v)) => self.tutorial_seen = *v,
            ("check_update_on_startup", SettingValue::Bool(v)) => {
                self.check_update_on_startup = *v;
            }
            ("remote_enabled", SettingValue::Bool(v)) => self.remote_enabled = *v,
            ("remote_port", SettingValue::Integer(v)) => {
                if !(1..=i64::from(u16::MAX)).contains(v) {
                    return false;
                }
                self.remote_port = *v as u16;
            }
            ("toolchain_config", SettingValue::Text(v)) => self.toolchain_config = v.clone(),
            ("ghdl_path", SettingValue::Text(v)) => self.ghdl_path = v.clone(),
            ("iverilog_path", SettingValue::Text(v)) => self.iverilog_path = v.clone(),
            ("library_path", SettingValue::Text(v)) => self.library_path = v.clone(),
            ("experimental_mode", SettingValue::Bool(v)) => self.experimental_mode = *v,
            ("default_tree_select", SettingValue::Bool(v)) => self.default_tree_select = *v,
            _ => return false,
        }
        true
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

    #[test]
    fn recent_files_dedupe_cap_remove_and_prune() {
        let dir = temp_dir("recent");
        let mut cfg = AppConfig::default();
        assert_eq!(cfg.effective_recent_limit(), MAX_RECENT_FILES);
        for i in 0..15 {
            cfg.add_recent(&dir.join(format!("c{i}.dig")));
        }
        assert_eq!(cfg.recent_files.len(), MAX_RECENT_FILES);
        assert_eq!(cfg.recent_files[0], dir.join("c14.dig").to_string_lossy());
        assert_eq!(cfg.recent_files[9], dir.join("c5.dig").to_string_lossy());
        // Re-adding moves the entry to the front without duplicating it.
        cfg.add_recent(&dir.join("c7.dig"));
        assert_eq!(cfg.recent_files.len(), MAX_RECENT_FILES);
        assert_eq!(cfg.recent_files[0], dir.join("c7.dig").to_string_lossy());
        assert_eq!(
            cfg.recent_files
                .iter()
                .filter(|p| *p == &dir.join("c7.dig").to_string_lossy())
                .count(),
            1
        );
        // Lowering the limit truncates immediately.
        cfg.set_recent_limit(3);
        assert_eq!(cfg.recent_limit, 3);
        assert_eq!(cfg.recent_files.len(), 3);
        cfg.set_recent_limit(99);
        assert_eq!(cfg.recent_limit, MAX_RECENT_FILES);
        // remove_recent removes by path.
        let first = cfg.recent_files[0].clone();
        assert!(cfg.remove_recent(Path::new(&first)));
        assert!(!cfg.remove_recent(Path::new(&first)));
        assert!(!cfg.recent_files.contains(&first));
        // prune_missing keeps only files that exist on disk.
        cfg.recent_files.clear();
        let keep = dir.join("keep.dig");
        std::fs::write(&keep, "<circuit/>").unwrap();
        cfg.add_recent(&keep);
        cfg.add_recent(&dir.join("missing.dig"));
        assert_eq!(cfg.prune_missing(), 1);
        assert_eq!(cfg.recent_files, vec![keep.to_string_lossy().into_owned()]);
        assert_eq!(cfg.existing_recent(), vec![keep.to_string_lossy().as_ref()]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn settings_roundtrip_and_apply() {
        let dir = temp_dir("settings");
        let path = dir.join("config.json");
        let mut cfg = AppConfig::default();
        assert_eq!(cfg.font_scale, 1.0);
        assert_eq!(cfg.max_steps, DEFAULT_MAX_STEPS);
        assert_eq!(cfg.remote_port, DEFAULT_REMOTE_PORT);
        assert!(!cfg.tutorial_seen);
        assert_eq!(cfg.window_bounds, None);
        assert!(cfg.auto_wire && cfg.show_pin_names && cfg.snap_to_grid);
        assert!(!cfg.auto_save && !cfg.auto_recover);
        assert!(!cfg.check_update_on_startup && !cfg.remote_enabled);

        let updates: Vec<(&str, SettingValue)> = vec![
            ("theme", SettingValue::Theme(ThemeChoice::Graphite)),
            ("language", SettingValue::Language(Language::En)),
            ("show_grid", SettingValue::Bool(false)),
            ("font_scale", SettingValue::Float(1.5)),
            ("reduce_motion", SettingValue::Bool(true)),
            ("show_wire_width", SettingValue::Bool(true)),
            ("auto_wire", SettingValue::Bool(false)),
            ("show_pin_names", SettingValue::Bool(false)),
            ("snap_to_grid", SettingValue::Bool(false)),
            ("wheel_zoom", SettingValue::Bool(false)),
            ("rename_tabs", SettingValue::Bool(false)),
            ("rename_tunnels", SettingValue::Bool(false)),
            ("equals_as_plus", SettingValue::Bool(true)),
            ("realtime_clock", SettingValue::Bool(true)),
            ("max_steps", SettingValue::Integer(5000)),
            ("oscillation_recovery", SettingValue::Bool(false)),
            ("auto_save", SettingValue::Bool(true)),
            ("auto_recover", SettingValue::Bool(true)),
            ("recent_limit", SettingValue::Integer(5)),
            ("tutorial_seen", SettingValue::Bool(true)),
            ("check_update_on_startup", SettingValue::Bool(true)),
            ("remote_enabled", SettingValue::Bool(true)),
            ("remote_port", SettingValue::Integer(41234)),
        ];
        for (key, value) in &updates {
            assert!(cfg.apply_setting(key, value), "{key}");
            assert_eq!(cfg.get_setting(key).as_ref(), Some(value), "{key}");
        }
        // Out-of-range values are clamped or rejected.
        assert!(cfg.apply_setting("font_scale", &SettingValue::Float(99.0)));
        assert_eq!(cfg.font_scale, FONT_SCALE_MAX);
        assert!(cfg.apply_setting("max_steps", &SettingValue::Integer(1)));
        assert_eq!(cfg.max_steps, MIN_MAX_STEPS);
        assert!(cfg.apply_setting("recent_limit", &SettingValue::Integer(999)));
        assert_eq!(cfg.recent_limit, MAX_RECENT_FILES);
        assert!(!cfg.apply_setting("remote_port", &SettingValue::Integer(0)));
        assert!(!cfg.apply_setting("remote_port", &SettingValue::Integer(70000)));
        assert!(!cfg.apply_setting("font_scale", &SettingValue::Float(f32::NAN)));
        assert!(!cfg.apply_setting("show_grid", &SettingValue::Integer(1)));
        assert!(!cfg.apply_setting("no_such_setting", &SettingValue::Bool(true)));
        assert_eq!(cfg.get_setting("no_such_setting"), None);

        cfg.window_bounds = Some(WindowBoundsConfig::new(120.0, 80.0, 1280.0, 800.0));
        save_to(&path, &cfg).unwrap();
        let loaded = load_from(&path);
        assert_eq!(loaded, cfg);
        let raw: Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(raw["font_scale"], 4.0);
        assert_eq!(raw["max_steps"], 500);
        assert_eq!(raw["tutorial_seen"], true);
        assert_eq!(raw["window_bounds"]["x"], 120.0);
        assert_eq!(raw["window_bounds"]["w"], 1280.0);
        assert_eq!(raw["remote_port"], 41234);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn old_config_without_new_fields_uses_defaults_and_keeps_unknown_keys() {
        let dir = temp_dir("old-config");
        let path = dir.join("config.json");
        std::fs::write(
            &path,
            r#"{"theme":"inkline","language":"zh","show_grid":false,"future_key":[1,2]}"#,
        )
        .unwrap();
        let (cfg, report) = load_from_with_report(&path);
        assert!(report.loaded);
        assert_eq!(cfg.theme, ThemeChoice::Inkline);
        assert!(!cfg.show_grid);
        assert_eq!(cfg.font_scale, 1.0);
        assert_eq!(cfg.max_steps, DEFAULT_MAX_STEPS);
        assert_eq!(cfg.recent_limit, MAX_RECENT_FILES);
        assert_eq!(cfg.remote_port, DEFAULT_REMOTE_PORT);
        assert!(!cfg.tutorial_seen);
        assert_eq!(cfg.window_bounds, None);
        assert_eq!(cfg.extra.len(), 1);
        assert_eq!(cfg.extra["future_key"], serde_json::json!([1, 2]));
        save_to(&path, &cfg).unwrap();
        let raw: Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(raw["future_key"], serde_json::json!([1, 2]));
        assert_eq!(raw["tutorial_seen"], false);
        assert!(raw.get("window_bounds").is_some_and(Value::is_null));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn window_bounds_validation_and_clamping() {
        let valid = WindowBoundsConfig::new(10.0, 20.0, 1280.0, 720.0);
        assert!(valid.is_valid());
        assert_eq!(valid.clamped(1080.0, 680.0), valid);
        let small = WindowBoundsConfig::new(f32::NAN, 5.0, 100.0, 50.0);
        assert!(!small.is_valid());
        let clamped = small.clamped(1080.0, 680.0);
        assert_eq!(clamped, WindowBoundsConfig::new(0.0, 5.0, 1080.0, 680.0));
        let zero = WindowBoundsConfig::new(0.0, 0.0, 0.0, 0.0);
        assert!(!zero.is_valid());
        assert_eq!(
            zero.clamped(1080.0, 680.0),
            WindowBoundsConfig::new(0.0, 0.0, 1080.0, 680.0)
        );
        let parsed: WindowBoundsConfig =
            serde_json::from_str(r#"{"x":1,"y":2,"w":3,"h":4}"#).unwrap();
        assert_eq!(parsed, WindowBoundsConfig::new(1.0, 2.0, 3.0, 4.0));
        let partial: WindowBoundsConfig = serde_json::from_str(r#"{"w":800}"#).unwrap();
        assert_eq!(partial, WindowBoundsConfig::new(0.0, 0.0, 800.0, 900.0));
    }

    #[test]
    fn library_path_and_experimental_mode_roundtrip() {
        let mut cfg = AppConfig::default();
        assert_eq!(cfg.library_path_buf(), None);
        assert!(!cfg.experimental_mode);
        assert!(cfg.apply_setting(
            "library_path",
            &SettingValue::Text("  D:/my-lib  ".to_string())
        ));
        assert!(cfg.apply_setting("experimental_mode", &SettingValue::Bool(true)));
        assert_eq!(cfg.library_path_buf(), Some(PathBuf::from("D:/my-lib")));
        assert_eq!(
            cfg.get_setting("library_path"),
            Some(SettingValue::Text("  D:/my-lib  ".to_string()))
        );
        assert_eq!(
            cfg.get_setting("experimental_mode"),
            Some(SettingValue::Bool(true))
        );
        let dir = temp_dir("library-path");
        let path = dir.join("config.json");
        save_to(&path, &cfg).unwrap();
        let loaded = load_from(&path);
        assert_eq!(loaded.library_path, "  D:/my-lib  ");
        assert!(loaded.experimental_mode);
        assert_eq!(loaded.library_path_buf(), Some(PathBuf::from("D:/my-lib")));
        cfg.library_path = "   ".to_string();
        assert_eq!(cfg.library_path_buf(), None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn dialog_positions_are_validated_and_persisted() {
        let mut cfg = AppConfig::default();
        assert_eq!(cfg.dialog_position("stats"), None);
        let bounds = WindowBoundsConfig::new(40.0, 60.0, 640.0, 420.0);
        assert!(cfg.set_dialog_position("stats", bounds));
        assert!(!cfg.set_dialog_position("", bounds));
        assert!(!cfg.set_dialog_position("bad", WindowBoundsConfig::new(0.0, 0.0, 0.0, 0.0)));
        assert_eq!(cfg.dialog_position("stats"), Some(bounds));
        assert_eq!(cfg.dialog_position("bad"), None);
        let dir = temp_dir("dialog-positions");
        let path = dir.join("config.json");
        save_to(&path, &cfg).unwrap();
        let loaded = load_from(&path);
        assert_eq!(loaded.dialog_position("stats"), Some(bounds));
        let mut loaded = loaded;
        assert!(loaded.clear_dialog_position("stats"));
        assert!(!loaded.clear_dialog_position("stats"));
        assert_eq!(loaded.dialog_position("stats"), None);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
