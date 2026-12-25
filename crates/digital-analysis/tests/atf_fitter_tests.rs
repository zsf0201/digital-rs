//! Tests for the external ATF15xx fitter invocation helpers
//! (`StartATF150xFitter` / `OSExecute` semantics).

use digital_analysis::builder::atf::{
    ATFDevice, DEFAULT_FITTER_DIR, FITTER_SUCCESS_MARKER, FitterConfig, default_fitter_dir,
    fitter_executable_name, jed_file_for, run_fitter, run_fitter_with_dir,
};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

fn temp_dir(name: &str) -> PathBuf {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let n = COUNTER.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!(
        "digital_atf_fitter_{name}_{}_{}",
        std::process::id(),
        n
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn cmd_exe() -> PathBuf {
    std::env::var_os("COMSPEC")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("cmd.exe"))
}

fn write_script(dir: &Path, name: &str, body: &str) -> PathBuf {
    let path = dir.join(name);
    let content = format!("@echo off\r\n{body}\r\n");
    std::fs::write(&path, content).unwrap();
    path
}

fn cmd_config(script: &Path) -> FitterConfig {
    FitterConfig::new()
        .with_executable(cmd_exe())
        .with_args_prefix(vec!["/C".to_string(), script.display().to_string()])
        .with_timeout_secs(10)
}

#[test]
fn fitter_names_and_jed_paths() {
    assert_eq!(
        fitter_executable_name(ATFDevice::ATF1502PLCC44),
        "fit1502.exe"
    );
    assert_eq!(
        fitter_executable_name(ATFDevice::ATF1504PLCC44),
        "fit1504.exe"
    );
    assert_eq!(
        fitter_executable_name(ATFDevice::ATF1508PLCC84),
        "fit1508.exe"
    );
    assert_eq!(DEFAULT_FITTER_DIR, "c:/Wincupl/WinCupl/Fitters");
    assert_eq!(default_fitter_dir(), PathBuf::from(DEFAULT_FITTER_DIR));

    assert_eq!(
        jed_file_for(Path::new("C:/work/design.tt2")),
        PathBuf::from("C:/work/design.jed")
    );
    assert_eq!(
        jed_file_for(Path::new("C:/work/design.foo")),
        PathBuf::from("C:/work/design.foo.jed")
    );
    assert_eq!(
        jed_file_for(Path::new("C:/work/design")),
        PathBuf::from("C:/work/design.jed")
    );

    let cfg = FitterConfig::new().with_fitter_dir("C:/fitters");
    assert_eq!(
        cfg.executable_for(ATFDevice::ATF1504PLCC44).unwrap(),
        PathBuf::from("C:/fitters/fit1504.exe")
    );
    let cfg = FitterConfig::new().with_executable("C:/custom/fit.exe");
    assert_eq!(
        cfg.executable_for(ATFDevice::ATF1502PLCC44).unwrap(),
        PathBuf::from("C:/custom/fit.exe")
    );
    let cfg = FitterConfig::new();
    assert_eq!(
        cfg.executable_for(ATFDevice::ATF1508TQFP100).unwrap(),
        PathBuf::from(DEFAULT_FITTER_DIR).join("fit1508.exe")
    );
}

#[test]
fn run_fitter_invokes_program_with_tt2_name_env_and_cwd() {
    let dir = temp_dir("echo");
    let script = write_script(
        &dir,
        "fake_fitter.cmd",
        "echo ARGS:%*\r\necho FITTERDIR:%FITTERDIR%\r\necho CWD:%CD%\r\necho Design fits successfully",
    );
    let tt2 = dir.join("design.tt2");
    std::fs::write(&tt2, "test").unwrap();

    let result = run_fitter(ATFDevice::ATF1502PLCC44, &tt2, &cmd_config(&script)).unwrap();
    assert!(result.fits_successfully);
    assert_eq!(result.exit_code, Some(0));
    assert_eq!(result.jed_file, dir.join("design.jed"));
    assert!(
        result.output.contains("ARGS:design.tt2"),
        "output: {}",
        result.output
    );
    let fitter_dir = cmd_exe().parent().unwrap().display().to_string();
    assert!(
        result.output.contains(&format!("FITTERDIR:{fitter_dir}")),
        "output: {}",
        result.output
    );
    assert!(
        result.output.contains(&format!("CWD:{}", dir.display())),
        "output: {}",
        result.output
    );
    assert!(result.output.contains(FITTER_SUCCESS_MARKER));

    // Explicit environment variables override the default FITTERDIR.
    let cfg = cmd_config(&script).with_env("FITTERDIR", "C:/custom/fitter");
    let result = run_fitter(ATFDevice::ATF1502PLCC44, &tt2, &cfg).unwrap();
    assert!(
        result.output.contains("FITTERDIR:C:/custom/fitter"),
        "output: {}",
        result.output
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn run_fitter_program_prefix_matches_os_execute_command() {
    let dir = temp_dir("prefix");
    let script = write_script(&dir, "fake_fitter.cmd", "echo ARGS:%*");
    let tt2 = dir.join("design.tt2");
    std::fs::write(&tt2, "test").unwrap();
    let fake_fitter = dir.join("fit1502.exe");
    let cfg = FitterConfig::new()
        .with_executable(&fake_fitter)
        .with_program_prefix(vec![
            cmd_exe().display().to_string(),
            "/C".to_string(),
            script.display().to_string(),
        ])
        .with_timeout_secs(10);
    let result = run_fitter(ATFDevice::ATF1502PLCC44, &tt2, &cfg).unwrap();
    assert!(
        result
            .output
            .contains(&format!("ARGS:{} design.tt2", fake_fitter.display())),
        "output: {}",
        result.output
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn run_fitter_reports_non_zero_exit_code_and_output() {
    let dir = temp_dir("fail");
    let script = write_script(&dir, "fail_fitter.cmd", "echo boom\r\nexit /b 3");
    let tt2 = dir.join("design.tt2");
    std::fs::write(&tt2, "test").unwrap();
    let err = run_fitter(ATFDevice::ATF1502PLCC44, &tt2, &cmd_config(&script)).unwrap_err();
    assert!(
        err.0.contains("The process returns the non zero value 3"),
        "error: {}",
        err.0
    );
    assert!(err.0.contains("boom"), "error: {}", err.0);

    let cfg = cmd_config(&script).with_ignore_return_code(true);
    let result = run_fitter(ATFDevice::ATF1502PLCC44, &tt2, &cfg).unwrap();
    assert_eq!(result.exit_code, Some(3));
    assert!(result.output.contains("boom"));
    assert!(!result.fits_successfully);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn run_fitter_reports_timeout() {
    let dir = temp_dir("timeout");
    let script = write_script(&dir, "slow_fitter.cmd", "ping -n 10 127.0.0.1 >nul");
    let tt2 = dir.join("design.tt2");
    std::fs::write(&tt2, "test").unwrap();
    let cfg = cmd_config(&script).with_timeout_secs(1);
    let err = run_fitter(ATFDevice::ATF1502PLCC44, &tt2, &cfg).unwrap_err();
    assert!(err.0.contains("does not return!"), "error: {}", err.0);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn run_fitter_rejects_whitespace_in_tt2_name() {
    let dir = temp_dir("space");
    let tt2 = dir.join("bad name.tt2");
    std::fs::write(&tt2, "test").unwrap();
    let cfg = FitterConfig::new().with_executable(cmd_exe());
    let err = run_fitter(ATFDevice::ATF1502PLCC44, &tt2, &cfg).unwrap_err();
    assert_eq!(
        err.0,
        "No white space is allowed in the name of the TT2 file!"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn run_fitter_reports_missing_executable() {
    let dir = temp_dir("missing");
    let tt2 = dir.join("design.tt2");
    std::fs::write(&tt2, "test").unwrap();
    let cfg = FitterConfig::new().with_executable(dir.join("no_such_fitter.exe"));
    let err = run_fitter(ATFDevice::ATF1502PLCC44, &tt2, &cfg).unwrap_err();
    assert!(
        err.0.contains("Error starting the external fitter!"),
        "error: {}",
        err.0
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn run_fitter_with_dir_resolves_device_executable() {
    let dir = temp_dir("dir");
    let tt2 = dir.join("design.tt2");
    std::fs::write(&tt2, "test").unwrap();
    // The default fitter executable does not exist in the temp dir, so the
    // error must mention the resolved fit1504.exe path.
    let err = run_fitter_with_dir(ATFDevice::ATF1504PLCC44, &tt2, &dir).unwrap_err();
    assert!(err.0.contains("fit1504.exe"), "error: {}", err.0);
    let _ = std::fs::remove_dir_all(&dir);
}
