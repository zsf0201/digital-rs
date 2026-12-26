//! Startup argument parsing (FILE-04/13).
//!
//! Mirrors Java `Main.main`: the first existing file argument decides which
//! window opens (`.fsm` → FSM editor, `.tru` → truth table, anything else →
//! main circuit window); the `experimental` argument enables experimental
//! features; `--lib <dir>` adds an extra element-library directory.

use std::path::{Path, PathBuf};

/// Window opened on startup.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StartupTarget {
    /// Open a `.dig` circuit in the main window.
    Circuit(PathBuf),
    /// Open a `.fsm` state machine in the FSM editor.
    Fsm(PathBuf),
    /// Open a `.tru` truth table in the truth table window.
    TruthTable(PathBuf),
    /// No existing file argument: open an empty main window.
    Empty,
}

impl StartupTarget {
    /// Path of the file to open, if any.
    pub fn path(&self) -> Option<&Path> {
        match self {
            StartupTarget::Circuit(p) | StartupTarget::Fsm(p) | StartupTarget::TruthTable(p) => {
                Some(p)
            }
            StartupTarget::Empty => None,
        }
    }

    /// True when a file argument was given.
    pub fn has_file(&self) -> bool {
        self.path().is_some()
    }
}

/// Parsed command line for the GUI binary.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StartupArgs {
    pub target: StartupTarget,
    pub extra_lib_dirs: Vec<PathBuf>,
    /// `experimental` argument (FILE-10/13).
    pub experimental: bool,
}

/// Classifies a file argument by its extension (case-insensitive).
pub fn classify_file(path: &Path) -> StartupTarget {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_ascii_lowercase());
    match ext.as_deref() {
        Some("fsm") => StartupTarget::Fsm(path.to_path_buf()),
        Some("tru") => StartupTarget::TruthTable(path.to_path_buf()),
        _ => StartupTarget::Circuit(path.to_path_buf()),
    }
}

/// Parses GUI arguments using the real filesystem to test file existence.
pub fn parse_startup_args(args: &[String]) -> StartupArgs {
    parse_startup_args_with(args, |p| p.exists())
}

/// Parses GUI arguments with an injectable existence check (for tests).
pub fn parse_startup_args_with(args: &[String], exists: impl Fn(&Path) -> bool) -> StartupArgs {
    let mut target = StartupTarget::Empty;
    let mut extra_lib_dirs = Vec::new();
    let mut experimental = false;
    let mut i = 0;
    while i < args.len() {
        let arg = &args[i];
        if arg == "--lib" {
            if let Some(dir) = args.get(i + 1) {
                extra_lib_dirs.push(PathBuf::from(dir));
                i += 2;
                continue;
            }
        } else if arg == "experimental" {
            experimental = true;
        } else if !arg.starts_with('-') && !target.has_file() {
            let path = PathBuf::from(arg);
            if exists(&path) {
                target = classify_file(&path);
            }
        }
        i += 1;
    }
    StartupArgs {
        target,
        extra_lib_dirs,
        experimental,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn empty_args_open_an_empty_window() {
        let parsed = parse_startup_args_with(&[], |_| true);
        assert_eq!(parsed.target, StartupTarget::Empty);
        assert!(!parsed.experimental);
        assert!(parsed.extra_lib_dirs.is_empty());
    }

    #[test]
    fn dig_fsm_and_tru_are_dispatched_by_extension() {
        let parsed = parse_startup_args_with(&args(&["a.dig"]), |_| true);
        assert_eq!(
            parsed.target,
            StartupTarget::Circuit(PathBuf::from("a.dig"))
        );
        let parsed = parse_startup_args_with(&args(&["b.FSM"]), |_| true);
        assert_eq!(parsed.target, StartupTarget::Fsm(PathBuf::from("b.FSM")));
        let parsed = parse_startup_args_with(&args(&["c.tru"]), |_| true);
        assert_eq!(
            parsed.target,
            StartupTarget::TruthTable(PathBuf::from("c.tru"))
        );
        assert_eq!(
            classify_file(Path::new("x/y.unknown")),
            StartupTarget::Circuit(PathBuf::from("x/y.unknown"))
        );
    }

    #[test]
    fn only_the_first_existing_file_is_used() {
        let parsed =
            parse_startup_args_with(&args(&["missing.dig", "real.fsm", "other.tru"]), |p| {
                p.file_name().and_then(|n| n.to_str()) != Some("missing.dig")
            });
        assert_eq!(parsed.target, StartupTarget::Fsm(PathBuf::from("real.fsm")));
        let parsed = parse_startup_args_with(&args(&["missing.dig"]), |_| false);
        assert_eq!(parsed.target, StartupTarget::Empty);
    }

    #[test]
    fn experimental_flag_and_lib_dirs_are_parsed() {
        let parsed = parse_startup_args_with(
            &args(&[
                "experimental",
                "--lib",
                "D:/lib",
                "circuit.dig",
                "--lib",
                "E:/lib2",
            ]),
            |_| true,
        );
        assert!(parsed.experimental);
        assert_eq!(
            parsed.target,
            StartupTarget::Circuit(PathBuf::from("circuit.dig"))
        );
        assert_eq!(
            parsed.extra_lib_dirs,
            vec![PathBuf::from("D:/lib"), PathBuf::from("E:/lib2")]
        );
    }

    #[test]
    fn experimental_does_not_consume_the_file_slot() {
        let parsed = parse_startup_args_with(&args(&["experimental", "x.tru"]), |_| true);
        assert!(parsed.experimental);
        assert_eq!(
            parsed.target,
            StartupTarget::TruthTable(PathBuf::from("x.tru"))
        );
        assert_eq!(parsed.target.path(), Some(Path::new("x.tru")));
    }
}
