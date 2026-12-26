//! Crash logging and uncaught exception handling (GUI-04).
//!
//! Mirrors Java `DigitalUncaughtExceptionHandler`: panics are appended to a
//! crash log under the user's local application data folder so a crash can be
//! located and reported afterwards.

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

/// Directory holding Digital-RS logs.
pub fn log_dir() -> PathBuf {
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        return PathBuf::from(local).join("Digital-RS").join("logs");
    }
    if let Some(home) = std::env::var_os("HOME") {
        return PathBuf::from(home).join(".local/share/digital-rs/logs");
    }
    std::env::temp_dir().join("digital-rs-logs")
}

/// Path of the crash log file.
pub fn crash_log_path() -> PathBuf {
    log_dir().join("crash.log")
}

/// Appends `message` to `<dir>/crash.log` and returns the file path.
pub fn write_crash_report_to(dir: &Path, message: &str) -> Option<PathBuf> {
    fs::create_dir_all(dir).ok()?;
    let path = dir.join("crash.log");
    let mut file = OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)
        .ok()?;
    let ts = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    writeln!(file, "=== crash at {ts} ===\n{message}\n").ok()?;
    Some(path)
}

/// Appends `message` to the user's crash log.
pub fn write_crash_report(message: &str) -> Option<PathBuf> {
    write_crash_report_to(&log_dir(), message)
}

/// Reads the crash log, if any.
pub fn last_crash_report() -> Option<String> {
    fs::read_to_string(crash_log_path()).ok()
}

/// Formats a panic payload and location into a crash report body.
pub fn format_panic(payload: &(dyn std::any::Any + Send), location: Option<&str>) -> String {
    let msg = payload
        .downcast_ref::<&str>()
        .map(|s| (*s).to_string())
        .or_else(|| payload.downcast_ref::<String>().cloned())
        .unwrap_or_else(|| "unknown panic".to_string());
    match location {
        Some(loc) if !loc.is_empty() => format!("panic: {msg}\nlocation: {loc}"),
        _ => format!("panic: {msg}"),
    }
}

/// Installs a panic hook that writes a crash report before chaining to the
/// previous hook.
pub fn install_panic_hook() {
    let default = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let location = info
            .location()
            .map(|l| format!("{}:{}:{}", l.file(), l.line(), l.column()));
        let report = format_panic(info.payload(), location.as_deref());
        write_crash_report(&report);
        default(info);
    }));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crash_report_is_appended_to_log_file() {
        let dir = std::env::temp_dir().join(format!("digital-rs-log-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let path = write_crash_report_to(&dir, "panic: boom\nlocation: a.rs:1:1").unwrap();
        assert_eq!(path, dir.join("crash.log"));
        write_crash_report_to(&dir, "panic: second").unwrap();
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.contains("panic: boom"));
        assert!(text.contains("panic: second"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn panic_payload_is_formatted_with_location() {
        let payload: Box<dyn std::any::Any + Send> = Box::new("bad thing");
        let report = format_panic(payload.as_ref(), Some("x.rs:9:2"));
        assert_eq!(report, "panic: bad thing\nlocation: x.rs:9:2");
        let payload: Box<dyn std::any::Any + Send> = Box::new(String::from("owned"));
        assert_eq!(format_panic(payload.as_ref(), None), "panic: owned");
    }
}
