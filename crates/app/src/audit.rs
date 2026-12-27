//! Opt-in interaction audit log used by `scripts/ui_audit.ps1`.
//!
//! When `DIGITAL_RS_AUDIT_LOG` is set, state transitions (zoom, view, overlay
//! open/close, simulation start/stop, commands, toasts) are appended as one
//! line per event so the real-machine audit can assert input-routing
//! invariants without reading pixels. With the variable unset every call is a
//! cheap no-op.

use std::fs::OpenOptions;
use std::io::Write;
use std::path::PathBuf;
use std::sync::Mutex;

static LOCK: Mutex<()> = Mutex::new(());

fn log_path() -> Option<PathBuf> {
    std::env::var_os("DIGITAL_RS_AUDIT_LOG").map(PathBuf::from)
}

/// True when the audit log is enabled.
pub fn enabled() -> bool {
    log_path().is_some()
}

/// Appends one event line to the audit log (no-op when disabled).
pub fn log(event: &str) {
    let Some(path) = log_path() else {
        return;
    };
    let _guard = LOCK.lock();
    if let Ok(mut file) = OpenOptions::new().create(true).append(true).open(&path) {
        let line = event.replace(['\r', '\n'], " ");
        let _ = writeln!(file, "{line}");
    }
}

/// Reads the `DIGITAL_RS_AUDIT_OPEN` overlay name requested at startup.
pub fn startup_overlay() -> Option<String> {
    std::env::var("DIGITAL_RS_AUDIT_OPEN")
        .ok()
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| !s.is_empty())
}
