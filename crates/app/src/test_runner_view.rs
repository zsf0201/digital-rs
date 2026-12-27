//! Folder test runner view controller (TEST-04).
//!
//! Scans a folder recursively for `.dig` files, runs every embedded test case
//! in parallel worker threads and reports per-file pass/fail/no-test/error
//! status with progress and cancellation. Execution semantics mirror the
//! `FolderTestRunner` port in `digital-cli` without depending on that crate.

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use digital_components::{create_model_with_library, create_model_with_testcase_generic};
use digital_core::model::CoreError;
use digital_core::testing_executor::{TestResult, run_test};
use digital_core::testing_parser::{CellValue, RowItem, Runtime, Stmt, TestError, parse_test};
use digital_formats::dig::DigFile;
use digital_formats::library::Library;
use digital_formats::{CircuitData, TestCaseElement};
use digital_ui::widgets::{self, ButtonSize, ButtonVariant, ControlState, Tone, space};
use digital_ui::{Language, Theme, format_placeholders, t};
use gpui::{
    App, ClickEvent, Context, Div, EventEmitter, FocusHandle, Focusable, KeyDownEvent, Render,
    Stateful, Window, div, prelude::*, px, relative,
};

use crate::skin;

/// Overlay width as a multiple of `layout.palette_width`.
const RUNNER_WIDTH_SCALE: f32 = 2.2;
/// Overlay height in `layout.row` units.
const RUNNER_HEIGHT_ROWS: f32 = 24.0;
/// Maximum recursion depth while scanning a folder (matches `FolderTestRunner`).
const MAX_SCAN_DEPTH: usize = 16;
/// Poll interval for worker messages while a folder run is active.
const POLL_INTERVAL_MS: u64 = 50;
/// Height of the result-row detail panel in `layout.row` units.
const DETAIL_ROWS: f32 = 10.0;
/// Maximum result rows rendered per test case in the detail panel.
const MAX_DETAIL_ROWS: usize = 200;

// ---------------------------------------------------------------------------
// Pure test execution helpers
// ---------------------------------------------------------------------------

/// Status of one test case execution.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CaseStatus {
    Passed,
    Failed,
    Error,
    Skipped,
}

/// One row of a test case result (aligned with `TestResult::row_results`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RowResult {
    /// 1-based row number.
    pub row: usize,
    pub passed: bool,
    pub values: Vec<String>,
    pub description: Option<String>,
}

/// Outcome of running one test case against a circuit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CaseRunOutcome {
    pub label: String,
    pub status: CaseStatus,
    pub passed: usize,
    pub failed: usize,
    pub failed_percent: Option<usize>,
    /// CLI exit-code contribution: 1 for a failed/error case, 2 when the model
    /// recorded an error after `init()` (Java `ErrorDetector` double count).
    pub error_count: i32,
    pub message: Option<String>,
    /// Extra parser detail (for example the line-numbered parse error).
    pub detail: Option<String>,
    pub rows: Vec<RowResult>,
    /// 0-based index of the first failing row.
    pub first_failed_row: Option<usize>,
    pub duration_ms: u128,
}

impl CaseRunOutcome {
    pub fn skipped(label: &str) -> Self {
        Self {
            label: label.to_string(),
            status: CaseStatus::Skipped,
            passed: 0,
            failed: 0,
            failed_percent: None,
            error_count: 0,
            message: None,
            detail: None,
            rows: Vec::new(),
            first_failed_row: None,
            duration_ms: 0,
        }
    }

    pub fn error(label: &str, error_count: i32, message: String, detail: Option<String>) -> Self {
        Self {
            label: label.to_string(),
            status: CaseStatus::Error,
            passed: 0,
            failed: 0,
            failed_percent: None,
            error_count,
            message: Some(message),
            detail,
            rows: Vec::new(),
            first_failed_row: None,
            duration_ms: 0,
        }
    }
}

fn label_of(tc: &TestCaseElement) -> String {
    if tc.label.is_empty() {
        "unnamed".to_string()
    } else {
        tc.label.clone()
    }
}

fn panic_message(payload: Box<dyn std::any::Any + Send>) -> String {
    if let Some(s) = payload.downcast_ref::<&str>() {
        (*s).to_string()
    } else if let Some(s) = payload.downcast_ref::<String>() {
        s.clone()
    } else {
        "panic".to_string()
    }
}

fn build_rows(tr: &TestResult) -> Vec<RowResult> {
    let table = tr.value_table();
    tr.row_results()
        .iter()
        .enumerate()
        .map(|(index, passed)| {
            let (values, description) = match table.get_table_row(index) {
                Some(row) => (
                    row.values.clone(),
                    if row.description.is_empty() {
                        None
                    } else {
                        Some(row.description.clone())
                    },
                ),
                None => (Vec::new(), None),
            };
            RowResult {
                row: index + 1,
                passed: *passed,
                values,
                description,
            }
        })
        .collect()
}

/// Runs one test case and returns its structured outcome.
///
/// Mirrors `digital-cli`'s `run_one_test` (including the Java error-count
/// quirk where a model error recorded after `init()` contributes 2 to the
/// exit code) and catches panics so a worker thread never dies silently.
pub fn run_case_with_label(
    label: &str,
    circuit: &CircuitData,
    library: &Library,
    tc: &TestCaseElement,
    allow_missing: bool,
) -> CaseRunOutcome {
    let start = Instant::now();
    let label = label.to_string();
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        run_case_inner(&label, circuit, library, tc, allow_missing)
    }));
    match result {
        Ok(mut outcome) => {
            outcome.duration_ms = start.elapsed().as_millis();
            outcome
        }
        Err(payload) => {
            let msg = panic_message(payload);
            CaseRunOutcome {
                label,
                status: CaseStatus::Error,
                passed: 0,
                failed: 0,
                failed_percent: None,
                error_count: 1,
                message: Some(format!("internal error: {msg}")),
                detail: None,
                rows: Vec::new(),
                first_failed_row: None,
                duration_ms: start.elapsed().as_millis(),
            }
        }
    }
}

fn run_case_inner(
    label: &str,
    circuit: &CircuitData,
    library: &Library,
    tc: &TestCaseElement,
    allow_missing: bool,
) -> CaseRunOutcome {
    let parsed = match parse_test(&tc.test_data) {
        Ok(parsed) => parsed,
        Err(err) => {
            return CaseRunOutcome::error(
                label,
                1,
                "Error parsing the test data.".to_string(),
                Some(err.to_string()),
            );
        }
    };
    let tc_generic = tc.generic.as_deref().filter(|s| !s.is_empty());
    let model = match create_model_with_testcase_generic(circuit, library, tc_generic) {
        Ok(model) => model,
        Err(CoreError { message }) => {
            return CaseRunOutcome::error(label, 1, message, None);
        }
    };
    let tr = match run_test(label, &parsed, model, allow_missing, None) {
        Ok(tr) => tr,
        Err(err) => {
            let msg = match err {
                TestError::Parser(msg) => msg,
                TestError::Runtime(_) => {
                    format!("During the execution of the tests \"{label}\" an error has occurred!")
                }
            };
            return CaseRunOutcome::error(label, 1, msg, None);
        }
    };
    let rows = build_rows(&tr);
    let passed = tr.passed_count();
    let failed = tr.failed_count();
    let first_failed_row = tr.first_failed_row();
    if tr.all_passed() {
        return CaseRunOutcome {
            label: label.to_string(),
            status: CaseStatus::Passed,
            passed,
            failed,
            failed_percent: Some(0),
            error_count: 0,
            message: None,
            detail: None,
            rows,
            first_failed_row: None,
            duration_ms: 0,
        };
    }
    if tr.error_occurred {
        let (error_count, message) = match &tr.error {
            Some(err) => (2, err.message.clone()),
            None => (1, "failed due to an error".to_string()),
        };
        return CaseRunOutcome {
            label: label.to_string(),
            status: CaseStatus::Error,
            passed,
            failed,
            failed_percent: None,
            error_count,
            message: Some(message),
            detail: None,
            rows,
            first_failed_row,
            duration_ms: 0,
        };
    }
    let pct = tr.failed_percent();
    CaseRunOutcome {
        label: label.to_string(),
        status: CaseStatus::Failed,
        passed,
        failed,
        failed_percent: Some(pct),
        error_count: 1,
        message: Some(format!("failed ({pct}%)")),
        detail: None,
        rows,
        first_failed_row,
        duration_ms: 0,
    }
}

// ---------------------------------------------------------------------------
// Test row state restoration (TEST-03)
// ---------------------------------------------------------------------------

/// Maximum number of test rows evaluated while restoring a row.
const MAX_RESTORE_ROWS: usize = 1_000_000;

/// One input assignment restored from a test row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RestoreInput {
    pub name: String,
    pub value: u64,
    pub high_z: u64,
    /// True when the test cell is a clock (`C`); the shell should toggle the
    /// clock instead of driving a static value.
    pub clock: bool,
}

struct InputColumn {
    col: usize,
    name: String,
    bits: u32,
}

fn bits_mask(bits: u32) -> u64 {
    if bits >= 64 {
        u64::MAX
    } else if bits == 0 {
        0
    } else {
        (1u64 << bits) - 1
    }
}

fn now_millis() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

fn resolve_restore_names(names: &[String], model: &digital_core::model::Model) -> Vec<String> {
    names
        .iter()
        .map(|name| {
            if let Some(rest) = name.strip_prefix('/') {
                let pin = rest.trim();
                for s in &model.inputs {
                    if s.pin_number.as_deref().map(str::trim) == Some(pin) {
                        return s.name.clone();
                    }
                }
                for s in &model.outputs {
                    if s.pin_number.as_deref().map(str::trim) == Some(pin) {
                        return s.name.clone();
                    }
                }
                for s in &model.test_outputs {
                    if s.pin_number.as_deref().map(str::trim) == Some(pin) {
                        return s.name.clone();
                    }
                }
                for c in &model.clocks {
                    if c.pin_number.as_deref().map(str::trim) == Some(pin) {
                        return c.label.clone();
                    }
                }
            }
            name.clone()
        })
        .collect()
}

fn restore_input_columns(names: &[String], model: &digital_core::model::Model) -> Vec<InputColumn> {
    let resolved = resolve_restore_names(names, model);
    let mut cols = Vec::new();
    for (col, name) in resolved.iter().enumerate() {
        if let Some(inp) = model.inputs.iter().find(|i| &i.name == name) {
            cols.push(InputColumn {
                col,
                name: inp.name.clone(),
                bits: inp.bits,
            });
        } else if let Some(clock) = model.clocks.iter().find(|c| &c.label == name) {
            cols.push(InputColumn {
                col,
                name: clock.label.clone(),
                bits: 1,
            });
        }
    }
    cols
}

fn eval_row_items(
    row: &digital_core::testing_parser::RowDef,
    rt: &mut Runtime,
    names_len: usize,
) -> Result<Vec<CellValue>, String> {
    let mut vals = Vec::new();
    for item in &row.items {
        match item {
            RowItem::Value(v) => vals.push(v.clone()),
            RowItem::Bits { count, expr } => {
                let value = expr.eval(rt, None).map_err(|e| e.to_string())?;
                let mut m: i64 = 1i64.wrapping_shl(count.wrapping_sub(1) as u32);
                for _ in 0..*count {
                    let bit = (value & m) != 0;
                    vals.push(CellValue::Normal(if bit { 1 } else { 0 }));
                    m = ((m as u64) >> 1) as i64;
                }
            }
            RowItem::Expr(expr) => {
                let v = expr.eval(rt, None).map_err(|e| e.to_string())?;
                vals.push(CellValue::Normal(v as u64));
            }
        }
    }
    if vals.len() != names_len {
        return Err(format!(
            "Expected {names_len} but found {} values in line {}!",
            vals.len(),
            row.line
        ));
    }
    Ok(vals)
}

#[allow(clippy::too_many_arguments)]
fn walk_restore_rows(
    stmts: &[Stmt],
    names_len: usize,
    rt: &mut Runtime,
    cols: &[InputColumn],
    target: usize,
    row_index: &mut usize,
    found: &mut Option<Vec<RestoreInput>>,
) -> Result<(), String> {
    for st in stmts {
        match st {
            Stmt::Row(row) => {
                let vals = eval_row_items(row, rt, names_len)?;
                let mut dc: Vec<usize> = Vec::new();
                for c in cols {
                    if matches!(vals[c.col], CellValue::DontCare) {
                        dc.push(c.col);
                    }
                }
                let count = if dc.is_empty() {
                    1
                } else {
                    1usize << dc.len().min(20)
                };
                for n in 0..count {
                    let mut v = vals.clone();
                    let mut mask = 1usize;
                    for &col in &dc {
                        let bit = (n & mask) != 0;
                        v[col] = CellValue::Normal(if bit { 1 } else { 0 });
                        mask *= 2;
                    }
                    if *row_index == target {
                        let mut inputs = Vec::with_capacity(cols.len());
                        for c in cols {
                            let (value, high_z, clock) = match &v[c.col] {
                                CellValue::Normal(x) => (*x & bits_mask(c.bits), 0, false),
                                CellValue::HighZ => (0, bits_mask(c.bits), false),
                                CellValue::Clock => (1, 0, true),
                                CellValue::DontCare => (0, 0, false),
                            };
                            inputs.push(RestoreInput {
                                name: c.name.clone(),
                                value,
                                high_z,
                                clock,
                            });
                        }
                        *found = Some(inputs);
                    }
                    *row_index += 1;
                    if *row_index > MAX_RESTORE_ROWS {
                        return Err("test has too many rows".to_string());
                    }
                }
            }
            Stmt::Let { name, expr } => {
                let v = expr.eval(rt, None).map_err(|e| e.to_string())?;
                rt.set_var(name, v);
            }
            Stmt::ResetRandom => rt.reset_random(),
            Stmt::Repeat { var, count, inner } => {
                rt.push_scope();
                let mut i: i64 = 0;
                while i < *count {
                    rt.set_var(var, i);
                    walk_restore_rows(inner, names_len, rt, cols, target, row_index, found)?;
                    i += 1;
                }
                rt.pop_scope();
            }
            Stmt::While { cond, inner } => loop {
                let c = cond.eval(rt, None).map_err(|e| e.to_string())?;
                if c == 0 {
                    break;
                }
                walk_restore_rows(inner, names_len, rt, cols, target, row_index, found)?;
            },
        }
    }
    Ok(())
}

fn evaluate_case_rows(
    circuit: &CircuitData,
    library: &Library,
    test_data: &str,
    generic: Option<&str>,
    target: Option<usize>,
) -> Result<(usize, Option<Vec<RestoreInput>>), String> {
    let parsed = parse_test(test_data).map_err(|e| e.to_string())?;
    let model =
        create_model_with_testcase_generic(circuit, library, generic).map_err(|e| e.message)?;
    let cols = restore_input_columns(&parsed.names, &model);
    let mut rt = Runtime::new(now_millis());
    let mut row_index = 0usize;
    let mut found = None;
    walk_restore_rows(
        &parsed.stmts,
        parsed.names.len(),
        &mut rt,
        &cols,
        target.unwrap_or(usize::MAX),
        &mut row_index,
        &mut found,
    )?;
    Ok((row_index, found))
}

/// Counts the emitted rows of one test case (including `X` expansion).
pub fn count_test_rows(
    circuit: &CircuitData,
    library: &Library,
    test_data: &str,
    generic: Option<&str>,
) -> Result<usize, String> {
    let (count, _) = evaluate_case_rows(circuit, library, test_data, generic, None)?;
    Ok(count)
}

/// Computes the input values of one test case at `row` (0-based emitted row
/// index, including `X` expansion), mirroring Java `TestExecutor.executeTo`.
pub fn restore_row_inputs(
    circuit: &CircuitData,
    library: &Library,
    test_data: &str,
    generic: Option<&str>,
    row: usize,
) -> Result<Vec<RestoreInput>, String> {
    let (count, found) = evaluate_case_rows(circuit, library, test_data, generic, Some(row))?;
    found.ok_or_else(|| format!("row {row} out of range (0..{count})"))
}

/// Computes the input values at `flat_row` across the enabled test cases of
/// `circuit` in order (the same order the folder runner executes them).
pub fn restore_row_inputs_for_cases(
    circuit: &CircuitData,
    library: &Library,
    cases: &[TestCaseElement],
    flat_row: usize,
) -> Result<Vec<RestoreInput>, String> {
    let mut offset = 0usize;
    for tc in cases {
        let generic = tc.generic.as_deref().filter(|s| !s.is_empty());
        let target = flat_row.checked_sub(offset);
        let (count, found) = evaluate_case_rows(circuit, library, &tc.test_data, generic, target)?;
        if let Some(inputs) = found {
            return Ok(inputs);
        }
        offset += count;
    }
    Err(format!("row {flat_row} out of range (0..{offset})"))
}

/// Loads `path` and computes the input values at `flat_row` across its
/// enabled test cases.
pub fn restore_row_inputs_for_file(
    path: &Path,
    flat_row: usize,
) -> Result<Vec<RestoreInput>, String> {
    let (data, library) = load_circuit(path)?;
    let cases = data.test_cases();
    restore_row_inputs_for_cases(&data, &library, &cases, flat_row)
}

// ---------------------------------------------------------------------------
// Folder scanning and loading
// ---------------------------------------------------------------------------

/// Recursively collects `.dig` files below `dir`, sorted case-insensitively.
pub fn scan_dig_files(dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    collect_dig(dir, &mut out, 0);
    out.sort_by_key(|p| p.to_string_lossy().to_lowercase());
    out
}

fn collect_dig(dir: &Path, out: &mut Vec<PathBuf>, depth: usize) {
    if depth > MAX_SCAN_DEPTH {
        return;
    }
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    let mut entries: Vec<PathBuf> = rd.flatten().map(|e| e.path()).collect();
    entries.sort_by_key(|p| p.to_string_lossy().to_lowercase());
    for path in entries {
        if path.is_dir() {
            collect_dig(&path, out, depth + 1);
        } else if path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("dig"))
        {
            out.push(path);
        }
    }
}

fn io_cause(path: &Path, err: std::io::Error) -> String {
    if err.kind() == std::io::ErrorKind::NotFound {
        format!(
            "{} (The system cannot find the file specified)",
            path.display()
        )
    } else {
        format!("{} ({err})", path.display())
    }
}

fn bundled_library_roots() -> Vec<PathBuf> {
    let mut roots = Vec::new();
    if let Some(value) = std::env::var_os("DIGITAL_RS_LIB") {
        roots.extend(std::env::split_paths(&value));
    }
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        roots.push(dir.join("lib"));
    }
    roots
}

/// Loads a `.dig` circuit and its sibling/bundled library (CLI `load_circuit`).
pub fn load_circuit(path: &Path) -> Result<(CircuitData, Library), String> {
    let bytes = std::fs::read(path).map_err(|e| io_cause(path, e))?;
    let text = String::from_utf8(bytes).map_err(|e| format!("{} ({e})", path.display()))?;
    let file =
        DigFile::parse(&text, Some(path)).map_err(|e| format!("{} ({e})", path.display()))?;
    let data = file.circuit();
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let mut library = Library::scan(parent);
    for extra in bundled_library_roots() {
        if extra.is_dir() {
            library.merge(Library::scan(&extra));
        }
    }
    Ok((data, library))
}

// ---------------------------------------------------------------------------
// Folder result model
// ---------------------------------------------------------------------------

/// Per-file status in the folder runner.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RunnerFileStatus {
    Pending,
    Running,
    Passed,
    Failed,
    NoTest,
    Error,
    Cancelled,
}

impl RunnerFileStatus {
    pub fn is_finished(self) -> bool {
        !matches!(self, RunnerFileStatus::Pending | RunnerFileStatus::Running)
    }
}

/// Result of running all test cases of one `.dig` file.
#[derive(Clone, Debug)]
pub struct RunnerFileResult {
    pub path: PathBuf,
    /// Path relative to the scanned folder (or the full path when outside).
    pub name: String,
    pub status: RunnerFileStatus,
    pub message: String,
    /// Number of passing test rows (CLI `FolderTestFile.row_count`).
    pub row_count: usize,
    pub passed_cases: usize,
    pub failed_cases: usize,
    pub error_cases: usize,
    /// Exit-code semantics: failed case count (sum of `error_count`).
    pub exit_code: i32,
    pub duration_ms: u128,
    /// Per-case outcomes in execution order (used to show result rows and
    /// restore the circuit state at a clicked row).
    pub outcomes: Vec<CaseRunOutcome>,
}

impl RunnerFileResult {
    pub fn pending(path: PathBuf, name: String) -> Self {
        Self {
            path,
            name,
            status: RunnerFileStatus::Pending,
            message: String::new(),
            row_count: 0,
            passed_cases: 0,
            failed_cases: 0,
            error_cases: 0,
            exit_code: 0,
            duration_ms: 0,
            outcomes: Vec::new(),
        }
    }

    pub fn no_test(path: PathBuf, name: String, duration: Duration) -> Self {
        Self {
            path,
            name,
            status: RunnerFileStatus::NoTest,
            message: String::new(),
            row_count: 0,
            passed_cases: 0,
            failed_cases: 0,
            error_cases: 0,
            exit_code: 0,
            duration_ms: duration.as_millis(),
            outcomes: Vec::new(),
        }
    }

    pub fn error(path: PathBuf, name: String, message: String, duration: Duration) -> Self {
        Self {
            path,
            name,
            status: RunnerFileStatus::Error,
            message,
            row_count: 0,
            passed_cases: 0,
            failed_cases: 0,
            error_cases: 0,
            exit_code: 1,
            duration_ms: duration.as_millis(),
            outcomes: Vec::new(),
        }
    }
}

/// Aggregated folder-run counts.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RunnerSummary {
    pub total: usize,
    pub passed: usize,
    pub failed: usize,
    pub no_test: usize,
    pub errors: usize,
    pub passed_rows: usize,
    /// Sum of failed case counts across failed/error files.
    pub failed_cases: usize,
    /// Folder exit code: number of failed + error files (CLI folder mode).
    pub exit_code: i32,
    pub duration_ms: u128,
}

impl RunnerSummary {
    pub fn from_results(results: &[RunnerFileResult]) -> Self {
        let mut summary = Self {
            total: results.len(),
            ..Self::default()
        };
        for result in results {
            summary.duration_ms += result.duration_ms;
            match result.status {
                RunnerFileStatus::Passed => {
                    summary.passed += 1;
                    summary.passed_rows += result.row_count;
                }
                RunnerFileStatus::Failed => {
                    summary.failed += 1;
                    summary.passed_rows += result.row_count;
                    summary.failed_cases += result.exit_code.max(0) as usize;
                }
                RunnerFileStatus::NoTest => summary.no_test += 1,
                RunnerFileStatus::Error => {
                    summary.errors += 1;
                    summary.failed_cases += result.exit_code.max(0) as usize;
                }
                RunnerFileStatus::Pending
                | RunnerFileStatus::Running
                | RunnerFileStatus::Cancelled => {}
            }
        }
        summary.exit_code = (summary.failed + summary.errors) as i32;
        summary
    }
}

/// Runs all test cases of one `.dig` file (CLI `run_folder_file`).
pub fn run_file_tests(folder: &Path, path: &Path) -> RunnerFileResult {
    let start = Instant::now();
    let name = path
        .strip_prefix(folder)
        .unwrap_or(path)
        .to_string_lossy()
        .to_string();
    let (data, library) = match load_circuit(path) {
        Ok(loaded) => loaded,
        Err(err) => {
            return RunnerFileResult::error(path.to_path_buf(), name, err, start.elapsed());
        }
    };
    let test_cases = data.test_cases();
    if test_cases.is_empty() {
        return match create_model_with_library(&data, &library) {
            Ok(_) => RunnerFileResult::no_test(path.to_path_buf(), name, start.elapsed()),
            Err(_) => RunnerFileResult::error(
                path.to_path_buf(),
                name,
                "Error creating the circuit".to_string(),
                start.elapsed(),
            ),
        };
    }
    let mut row_count = 0usize;
    let mut passed_cases = 0usize;
    let mut failed_cases = 0usize;
    let mut error_cases = 0usize;
    let mut exit_code = 0i32;
    let mut failures: Vec<String> = Vec::new();
    let mut outcomes: Vec<CaseRunOutcome> = Vec::with_capacity(test_cases.len());
    for tc in &test_cases {
        let label = label_of(tc);
        let outcome = run_case_with_label(&label, &data, &library, tc, false);
        match outcome.status {
            CaseStatus::Passed => {
                row_count += outcome.passed;
                passed_cases += 1;
            }
            CaseStatus::Failed => {
                failed_cases += 1;
                exit_code += outcome.error_count.max(1);
                failures.push(format!("{label} failed"));
            }
            CaseStatus::Error => {
                error_cases += 1;
                exit_code += outcome.error_count.max(1);
                let msg = outcome
                    .message
                    .clone()
                    .unwrap_or_else(|| "error".to_string());
                failures.push(format!("{label}: {msg}"));
            }
            CaseStatus::Skipped => {}
        }
        outcomes.push(outcome);
    }
    let status = if failures.is_empty() {
        RunnerFileStatus::Passed
    } else {
        RunnerFileStatus::Failed
    };
    RunnerFileResult {
        path: path.to_path_buf(),
        name,
        status,
        message: failures.join("; "),
        row_count,
        passed_cases,
        failed_cases,
        error_cases,
        exit_code,
        duration_ms: start.elapsed().as_millis(),
        outcomes,
    }
}

fn run_file_tests_guarded(folder: &Path, path: &Path) -> RunnerFileResult {
    let start = Instant::now();
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        run_file_tests(folder, path)
    })) {
        Ok(result) => result,
        Err(payload) => RunnerFileResult::error(
            path.to_path_buf(),
            relative_name(folder, path),
            format!("internal error: {}", panic_message(payload)),
            start.elapsed(),
        ),
    }
}

/// Runs all `.dig` files below `folder`, parallelizing across files in chunks
/// of `jobs` and preserving the sorted file order.
pub fn run_folder_tests(folder: &Path, jobs: usize) -> Vec<RunnerFileResult> {
    let files = scan_dig_files(folder);
    let jobs = jobs.max(1);
    let mut results = Vec::with_capacity(files.len());
    for chunk in files.chunks(jobs) {
        let mut handles = Vec::new();
        for path in chunk {
            let path = path.clone();
            let folder = folder.to_path_buf();
            handles.push(std::thread::spawn(move || {
                run_file_tests_guarded(&folder, &path)
            }));
        }
        for (path, handle) in chunk.iter().cloned().zip(handles) {
            results.push(handle.join().unwrap_or_else(|_| {
                let name = relative_name(folder, &path);
                RunnerFileResult::error(
                    path.clone(),
                    name,
                    "thread panicked".to_string(),
                    Duration::ZERO,
                )
            }));
        }
    }
    results
}

// ---------------------------------------------------------------------------
// View state and controller
// ---------------------------------------------------------------------------

enum RunnerMessage {
    Started(usize),
    Finished(usize, RunnerFileResult),
    Done,
}

fn spawn_workers(
    folder: PathBuf,
    files: Vec<PathBuf>,
    jobs: usize,
    cancel: Arc<AtomicBool>,
    tx: Sender<RunnerMessage>,
) {
    let queue = Arc::new(Mutex::new(VecDeque::from_iter(
        files.into_iter().enumerate(),
    )));
    let jobs = jobs.max(1);
    std::thread::spawn(move || {
        let mut handles = Vec::new();
        for _ in 0..jobs {
            let queue = queue.clone();
            let cancel = cancel.clone();
            let tx = tx.clone();
            let folder = folder.clone();
            handles.push(std::thread::spawn(move || {
                loop {
                    if cancel.load(Ordering::Relaxed) {
                        break;
                    }
                    let next = match queue.lock() {
                        Ok(mut queue) => queue.pop_front(),
                        Err(_) => None,
                    };
                    let Some((index, path)) = next else {
                        break;
                    };
                    if cancel.load(Ordering::Relaxed) {
                        break;
                    }
                    let _ = tx.send(RunnerMessage::Started(index));
                    let result = run_file_tests_guarded(&folder, &path);
                    let _ = tx.send(RunnerMessage::Finished(index, result));
                }
            }));
        }
        for handle in handles {
            let _ = handle.join();
        }
        let _ = tx.send(RunnerMessage::Done);
    });
}

fn relative_name(folder: &Path, path: &Path) -> String {
    path.strip_prefix(folder)
        .unwrap_or(path)
        .to_string_lossy()
        .to_string()
}

struct TestRunnerState {
    lang: Language,
    dir: Option<PathBuf>,
    entries: Vec<RunnerFileResult>,
    selected: Option<usize>,
    running: bool,
    cancel_requested: bool,
    elapsed_ms: u128,
}

impl TestRunnerState {
    fn new(lang: Language) -> Self {
        Self {
            lang,
            dir: None,
            entries: Vec::new(),
            selected: None,
            running: false,
            cancel_requested: false,
            elapsed_ms: 0,
        }
    }

    fn begin_scan(&mut self, dir: PathBuf, files: &[PathBuf]) {
        self.entries = files
            .iter()
            .map(|path| RunnerFileResult::pending(path.clone(), relative_name(&dir, path)))
            .collect();
        self.dir = Some(dir);
        self.selected = None;
        self.running = true;
        self.cancel_requested = false;
        self.elapsed_ms = 0;
    }

    fn apply_started(&mut self, index: usize) {
        if let Some(entry) = self.entries.get_mut(index) {
            entry.status = RunnerFileStatus::Running;
        }
    }

    fn apply_finished(&mut self, index: usize, result: RunnerFileResult) {
        if let Some(entry) = self.entries.get_mut(index) {
            *entry = result;
        }
    }

    fn finish(&mut self, elapsed_ms: u128) {
        self.running = false;
        self.elapsed_ms = elapsed_ms;
        for entry in &mut self.entries {
            if !entry.status.is_finished() {
                entry.status = RunnerFileStatus::Cancelled;
            }
        }
    }

    fn request_cancel(&mut self) {
        self.cancel_requested = true;
    }

    fn select(&mut self, index: usize) {
        if index < self.entries.len() {
            self.selected = Some(index);
        }
    }

    fn selected_entry(&self) -> Option<&RunnerFileResult> {
        self.selected.and_then(|index| self.entries.get(index))
    }

    fn summary(&self) -> RunnerSummary {
        RunnerSummary::from_results(&self.entries)
    }

    fn progress(&self) -> (usize, usize) {
        let done = self
            .entries
            .iter()
            .filter(|entry| entry.status.is_finished())
            .count();
        (done, self.entries.len())
    }
}

/// Events emitted by [`TestRunnerView`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TestRunnerViewEvent {
    Close,
    Toast(String),
    OpenFile(PathBuf),
    /// A result row was clicked: restore the circuit state at `row` (0-based
    /// flat row index across the file's enabled test cases).
    RestoreRow {
        file: Option<PathBuf>,
        row: usize,
    },
}

/// Folder test runner view controller.
pub struct TestRunnerView {
    state: TestRunnerState,
    lang: Language,
    jobs: usize,
    cancel: Arc<AtomicBool>,
    rx: Option<Receiver<RunnerMessage>>,
    started_at: Option<Instant>,
    run_seq: u64,
    focus_handle: FocusHandle,
}

impl EventEmitter<TestRunnerViewEvent> for TestRunnerView {}

impl Focusable for TestRunnerView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Drop for TestRunnerView {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

impl TestRunnerView {
    pub fn new(lang: Language, cx: &mut Context<Self>) -> Self {
        Self {
            state: TestRunnerState::new(lang),
            lang,
            jobs: std::thread::available_parallelism()
                .map(|n| n.get())
                .unwrap_or(1),
            cancel: Arc::new(AtomicBool::new(false)),
            rx: None,
            started_at: None,
            run_seq: 0,
            focus_handle: cx.focus_handle(),
        }
    }

    /// Creates the view and immediately starts running `dir`.
    pub fn new_with_directory(dir: PathBuf, lang: Language, cx: &mut Context<Self>) -> Self {
        let mut view = Self::new(lang, cx);
        view.start_folder(dir, cx);
        view
    }

    pub fn set_language(&mut self, lang: Language, cx: &mut Context<Self>) {
        self.lang = lang;
        self.state.lang = lang;
        cx.notify();
    }

    pub fn set_jobs(&mut self, jobs: usize) {
        self.jobs = jobs.max(1);
    }

    pub fn jobs(&self) -> usize {
        self.jobs
    }

    pub fn directory(&self) -> Option<&Path> {
        self.state.dir.as_deref()
    }

    pub fn entries(&self) -> &[RunnerFileResult] {
        &self.state.entries
    }

    pub fn summary(&self) -> RunnerSummary {
        self.state.summary()
    }

    pub fn is_running(&self) -> bool {
        self.state.running
    }

    pub fn progress(&self) -> (usize, usize) {
        self.state.progress()
    }

    pub fn selected(&self) -> Option<usize> {
        self.state.selected
    }

    pub fn select(&mut self, index: usize, cx: &mut Context<Self>) {
        self.state.select(index);
        cx.notify();
    }

    /// Scans `dir` and starts running all `.dig` files found below it.
    pub fn start_folder(&mut self, dir: PathBuf, cx: &mut Context<Self>) {
        self.cancel.store(true, Ordering::Relaxed);
        self.rx = None;
        self.run_seq = self.run_seq.wrapping_add(1);
        let seq = self.run_seq;
        let files = scan_dig_files(&dir);
        self.state.begin_scan(dir.clone(), &files);
        self.started_at = Some(Instant::now());
        if files.is_empty() {
            self.state.finish(0);
            self.started_at = None;
            cx.emit(TestRunnerViewEvent::Toast(
                t(self.lang, "test_runner.no_files").to_string(),
            ));
            cx.notify();
            return;
        }
        let (tx, rx) = mpsc::channel();
        let cancel = Arc::new(AtomicBool::new(false));
        self.cancel = cancel.clone();
        self.rx = Some(rx);
        spawn_workers(dir, files, self.jobs, cancel, tx);
        cx.spawn(async move |weak, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(POLL_INTERVAL_MS))
                    .await;
                let done = match weak.update(cx, |view, cx| {
                    if view.run_seq != seq {
                        return true;
                    }
                    view.poll(cx);
                    !view.state.running
                }) {
                    Ok(done) => done,
                    Err(_) => break,
                };
                if done {
                    break;
                }
            }
        })
        .detach();
        cx.notify();
    }

    /// Re-runs the current folder, if any.
    pub fn refresh(&mut self, cx: &mut Context<Self>) {
        if let Some(dir) = self.state.dir.clone() {
            self.start_folder(dir, cx);
        }
    }

    /// Requests cancellation of the active run; running files finish first.
    pub fn cancel(&mut self, cx: &mut Context<Self>) {
        if !self.state.running {
            return;
        }
        self.cancel.store(true, Ordering::Relaxed);
        self.state.request_cancel();
        cx.notify();
    }

    /// Opens the native folder picker and starts a run for the chosen folder.
    pub fn pick_directory(&mut self, cx: &mut Context<Self>) {
        let mut dialog = rfd::FileDialog::new();
        if let Some(dir) = self.state.dir.as_deref() {
            dialog = dialog.set_directory(dir);
        }
        if let Some(dir) = dialog.pick_folder() {
            self.start_folder(dir, cx);
        }
    }

    /// Emits [`TestRunnerViewEvent::OpenFile`] for the entry at `index`.
    pub fn open_entry(&mut self, index: usize, cx: &mut Context<Self>) {
        if let Some(entry) = self.state.entries.get(index)
            && !entry.path.as_os_str().is_empty()
        {
            cx.emit(TestRunnerViewEvent::OpenFile(entry.path.clone()));
        }
    }

    pub fn open_selected(&mut self, cx: &mut Context<Self>) {
        if let Some(index) = self.state.selected {
            self.open_entry(index, cx);
        }
    }

    /// Emits [`TestRunnerViewEvent::RestoreRow`] for a result row of the
    /// entry at `entry_index`.
    pub fn restore_row(&mut self, entry_index: usize, row: usize, cx: &mut Context<Self>) -> bool {
        let Some((file, row)) = self.restore_row_inner(entry_index, row) else {
            return false;
        };
        cx.emit(TestRunnerViewEvent::RestoreRow {
            file: Some(file),
            row,
        });
        true
    }

    fn restore_row_inner(&mut self, entry_index: usize, row: usize) -> Option<(PathBuf, usize)> {
        let entry = self.state.entries.get(entry_index)?;
        let total: usize = entry.outcomes.iter().map(|o| o.rows.len()).sum();
        if row >= total {
            return None;
        }
        Some((entry.path.clone(), row))
    }

    /// Total number of result rows across all test cases of an entry.
    pub fn entry_row_count(&self, entry_index: usize) -> usize {
        self.state
            .entries
            .get(entry_index)
            .map(|entry| entry.outcomes.iter().map(|o| o.rows.len()).sum())
            .unwrap_or(0)
    }

    fn poll(&mut self, cx: &mut Context<Self>) {
        let Some(rx) = self.rx.take() else {
            return;
        };
        let mut done = false;
        loop {
            match rx.try_recv() {
                Ok(RunnerMessage::Started(index)) => self.state.apply_started(index),
                Ok(RunnerMessage::Finished(index, result)) => {
                    self.state.apply_finished(index, result);
                }
                Ok(RunnerMessage::Done) => {
                    done = true;
                    break;
                }
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    done = true;
                    break;
                }
            }
        }
        if done {
            let elapsed = self
                .started_at
                .take()
                .map(|start| start.elapsed().as_millis())
                .unwrap_or(0);
            self.state.finish(elapsed);
            self.rx = None;
            let msg = if self.state.cancel_requested {
                t(self.lang, "test_runner.cancelled").to_string()
            } else {
                let summary = self.state.summary();
                let passed = summary.passed.to_string();
                let failed = summary.failed.to_string();
                let no_test = summary.no_test.to_string();
                let errors = summary.errors.to_string();
                format_placeholders(
                    t(self.lang, "test_runner.finished"),
                    &[&passed, &failed, &no_test, &errors],
                )
            };
            cx.emit(TestRunnerViewEvent::Toast(msg));
        } else {
            self.rx = Some(rx);
        }
        cx.notify();
    }

    fn on_row_click(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.state.select(index);
        window.focus(&self.focus_handle, cx);
        self.open_entry(index, cx);
        cx.notify();
    }

    fn on_key_down(&mut self, ev: &KeyDownEvent, _window: &mut Window, cx: &mut Context<Self>) {
        match ev.keystroke.key.as_str() {
            "escape" => {
                cx.stop_propagation();
                cx.emit(TestRunnerViewEvent::Close);
            }
            "space" | "enter" | "return" => {
                if let Some(index) = self.state.selected {
                    cx.stop_propagation();
                    self.open_entry(index, cx);
                }
            }
            _ => {}
        }
    }
}

// ---------------------------------------------------------------------------
// Rendering
// ---------------------------------------------------------------------------

fn status_tone(status: RunnerFileStatus) -> Tone {
    match status {
        RunnerFileStatus::Passed => Tone::Ok,
        RunnerFileStatus::Failed | RunnerFileStatus::Error => Tone::Err,
        RunnerFileStatus::Running => Tone::Info,
        RunnerFileStatus::Pending | RunnerFileStatus::NoTest | RunnerFileStatus::Cancelled => {
            Tone::Neutral
        }
    }
}

fn status_glyph(status: RunnerFileStatus) -> &'static str {
    match status {
        RunnerFileStatus::Passed => "\u{2713}",
        RunnerFileStatus::Failed => "\u{00d7}",
        RunnerFileStatus::Error => "!",
        RunnerFileStatus::NoTest => "\u{2013}",
        RunnerFileStatus::Pending => "\u{00b7}",
        RunnerFileStatus::Running => "\u{2026}",
        RunnerFileStatus::Cancelled => "\u{2013}",
    }
}

fn status_key(status: RunnerFileStatus) -> &'static str {
    match status {
        RunnerFileStatus::Passed => "tests.passed",
        RunnerFileStatus::Failed => "tests.failed",
        RunnerFileStatus::Error => "test_runner.error",
        RunnerFileStatus::NoTest => "test_runner.no_test",
        RunnerFileStatus::Pending => "test_runner.pending",
        RunnerFileStatus::Running => "test_runner.running",
        RunnerFileStatus::Cancelled => "test_runner.cancelled",
    }
}

fn display_message(lang: Language, entry: &RunnerFileResult) -> String {
    match entry.status {
        RunnerFileStatus::NoTest => t(lang, "test_runner.no_test_data").to_string(),
        RunnerFileStatus::Failed | RunnerFileStatus::Error => entry.message.clone(),
        RunnerFileStatus::Pending
        | RunnerFileStatus::Running
        | RunnerFileStatus::Passed
        | RunnerFileStatus::Cancelled => String::new(),
    }
}

fn case_status_label(lang: Language, status: CaseStatus) -> (String, Tone) {
    match status {
        CaseStatus::Passed => (t(lang, "tests.passed").to_string(), Tone::Ok),
        CaseStatus::Failed => (t(lang, "tests.failed").to_string(), Tone::Err),
        CaseStatus::Error => (t(lang, "test_runner.error").to_string(), Tone::Err),
        CaseStatus::Skipped => (t(lang, "tests.skipped").to_string(), Tone::Neutral),
    }
}

fn case_detail_text(lang: Language, outcome: &CaseRunOutcome) -> String {
    let total = outcome.passed + outcome.failed;
    let passed = outcome.passed.to_string();
    let total_text = total.to_string();
    let rows = format_placeholders(t(lang, "test_editor.rows_passed"), &[&passed, &total_text]);
    match outcome.status {
        CaseStatus::Passed => rows,
        CaseStatus::Failed => {
            let pct = outcome.failed_percent.unwrap_or(0).to_string();
            let pct_text = format_placeholders(t(lang, "test_editor.failed_percent"), &[&pct]);
            format!("{rows} \u{00b7} {pct_text}")
        }
        CaseStatus::Error => outcome
            .message
            .clone()
            .unwrap_or_else(|| t(lang, "test_runner.error").to_string()),
        CaseStatus::Skipped => t(lang, "tests.skipped").to_string(),
    }
}

fn action_button(
    theme: &Theme,
    id: &'static str,
    label: impl Into<gpui::SharedString>,
    variant: ButtonVariant,
    state: ControlState,
    cx: &mut Context<TestRunnerView>,
    action: impl Fn(&mut TestRunnerView, &mut Context<TestRunnerView>) + 'static,
) -> Stateful<Div> {
    widgets::button(theme, id, label, variant, ButtonSize::Sm, state, None)
        .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| action(this, cx)))
}

impl Render for TestRunnerView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = Theme::of(cx).clone();
        let tokens = &theme.tokens;
        let lang = self.lang;
        let running = self.state.running;
        let (overlay_w, overlay_h) = skin::fit_overlay_size(
            window,
            theme.layout.palette_width * RUNNER_WIDTH_SCALE,
            theme.layout.row * RUNNER_HEIGHT_ROWS,
        );

        let close = widgets::button(
            &theme,
            "test-runner-close",
            t(lang, "view.close"),
            ButtonVariant::Ghost,
            ButtonSize::Sm,
            ControlState::new(),
            None,
        )
        .on_click(cx.listener(|_, _: &ClickEvent, _window, cx| {
            cx.emit(TestRunnerViewEvent::Close);
        }));
        let subtitle = match self.state.dir.as_deref() {
            Some(dir) => dir.to_string_lossy().to_string(),
            None => t(lang, "test_runner.no_folder").to_string(),
        };
        let header = div()
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .gap(px(space::S3))
            .h(px(theme.layout.toolbar))
            .px(px(space::S3))
            .bg(tokens.surface)
            .border_b_1()
            .border_color(tokens.line)
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(space::S2))
                    .min_w(px(0.))
                    .child(
                        div()
                            .text_size(px(theme.sizes.sm))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(tokens.ink)
                            .whitespace_nowrap()
                            .child(t(lang, "test_runner.title")),
                    )
                    .child(
                        div()
                            .font_family(theme.fonts.mono.clone())
                            .text_size(px(theme.sizes.xs))
                            .text_color(tokens.ink3)
                            .truncate()
                            .child(subtitle),
                    ),
            )
            .child(close);

        let has_dir = self.state.dir.is_some();
        let has_selection = self.state.selected.is_some();
        let choose = action_button(
            &theme,
            "test-runner-choose",
            t(lang, "test_runner.choose_folder"),
            ButtonVariant::Primary,
            ControlState::new(),
            cx,
            |view, cx| view.pick_directory(cx),
        );
        let rerun_state = if has_dir && !running {
            ControlState::new()
        } else {
            ControlState::disabled()
        };
        let rerun = action_button(
            &theme,
            "test-runner-rerun",
            t(lang, "test_runner.rerun"),
            ButtonVariant::Secondary,
            rerun_state,
            cx,
            |view, cx| view.refresh(cx),
        );
        let cancel_state = if running {
            ControlState::new()
        } else {
            ControlState::disabled()
        };
        let cancel = action_button(
            &theme,
            "test-runner-cancel",
            t(lang, "test_runner.cancel"),
            ButtonVariant::Secondary,
            cancel_state,
            cx,
            |view, cx| view.cancel(cx),
        );
        let open_state = if has_selection {
            ControlState::new()
        } else {
            ControlState::disabled()
        };
        let open = action_button(
            &theme,
            "test-runner-open",
            t(lang, "view.open"),
            ButtonVariant::Secondary,
            open_state,
            cx,
            |view, cx| view.open_selected(cx),
        );
        let toolbar = div()
            .flex()
            .flex_row()
            .flex_wrap()
            .items_center()
            .gap(px(space::S2))
            .px(px(space::S3))
            .py(px(space::S2))
            .bg(tokens.surface)
            .border_b_1()
            .border_color(tokens.line)
            .child(choose)
            .child(rerun)
            .child(cancel)
            .child(open);

        let summary = self.state.summary();
        let (done, total) = self.state.progress();
        let mut status_bar = div()
            .flex()
            .flex_row()
            .flex_wrap()
            .items_center()
            .gap(px(space::S2))
            .px(px(space::S3))
            .py(px(space::S2))
            .bg(tokens.bg)
            .border_b_1()
            .border_color(tokens.line);
        if running {
            let fraction = if total == 0 {
                0.0
            } else {
                done as f32 / total as f32
            };
            status_bar = status_bar
                .child(
                    div()
                        .text_size(px(theme.sizes.xs))
                        .text_color(tokens.ink2)
                        .child(format!("{} {done}/{total}", t(lang, "tests.running"))),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w(px(theme.layout.row * 3.0))
                        .h(px(space::S1))
                        .rounded(px(theme.radii.xs))
                        .bg(tokens.line)
                        .overflow_hidden()
                        .child(
                            div()
                                .h_full()
                                .w(relative(fraction))
                                .rounded(px(theme.radii.xs))
                                .bg(tokens.accent),
                        ),
                );
        } else {
            status_bar = status_bar
                .child(widgets::status_badge(
                    &theme,
                    format!("{} {}", t(lang, "tests.passed"), summary.passed),
                    Tone::Ok,
                ))
                .child(widgets::status_badge(
                    &theme,
                    format!("{} {}", t(lang, "tests.failed"), summary.failed),
                    Tone::Err,
                ))
                .child(widgets::status_badge(
                    &theme,
                    format!("{} {}", t(lang, "test_runner.no_test"), summary.no_test),
                    Tone::Neutral,
                ))
                .child(widgets::status_badge(
                    &theme,
                    format!("{} {}", t(lang, "test_runner.error"), summary.errors),
                    Tone::Err,
                ))
                .child(widgets::status_badge(
                    &theme,
                    format!("{} {}", t(lang, "test_runner.exit_code"), summary.exit_code),
                    Tone::Info,
                ))
                .child(
                    div()
                        .text_size(px(theme.sizes.xs))
                        .text_color(tokens.ink3)
                        .child(format!(
                            "{} {} \u{00b7} {} {} ms",
                            t(lang, "test_runner.failed_cases"),
                            summary.failed_cases,
                            t(lang, "tests.duration"),
                            summary.duration_ms
                        )),
                );
        }

        let body: gpui::AnyElement = if self.state.entries.is_empty() {
            let hint = if has_dir {
                t(lang, "test_runner.no_files")
            } else {
                t(lang, "test_runner.choose_hint")
            };
            div()
                .flex_1()
                .min_h(px(0.))
                .flex()
                .items_center()
                .justify_center()
                .child(widgets::empty_state(&theme, hint, None))
                .into_any_element()
        } else {
            let mut list = div()
                .id("test-runner-list")
                .flex_1()
                .min_h(px(0.))
                .overflow_y_scroll()
                .flex()
                .flex_col();
            for (index, entry) in self.state.entries.iter().enumerate() {
                let selected = self.state.selected == Some(index);
                let tone = status_tone(entry.status);
                let glyph_color = tone.color(tokens);
                let status_label = t(lang, status_key(entry.status));
                let message = display_message(lang, entry);
                let meta = if entry.status.is_finished() {
                    format!(
                        "{} {} \u{00b7} {} {}",
                        entry.row_count,
                        t(lang, "test_runner.rows"),
                        t(lang, "test_runner.exit_code"),
                        entry.exit_code
                    )
                } else {
                    String::new()
                };
                let mut row = div()
                    .id(format!("test-runner-row-{index}"))
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(space::S2))
                    .px(px(space::S3))
                    .py(px(space::S1))
                    .cursor_pointer()
                    .bg(if selected {
                        tokens.selection
                    } else {
                        tokens.bg
                    })
                    .hover(|style| {
                        style.bg(if selected {
                            skin::mix(tokens.selection, tokens.glass_rim, 0.35)
                        } else {
                            tokens.hover
                        })
                    })
                    .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                        this.on_row_click(index, window, cx);
                    }))
                    .child(
                        div()
                            .w(px(theme.layout.row))
                            .flex()
                            .justify_center()
                            .text_size(px(theme.sizes.sm))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(glyph_color)
                            .child(status_glyph(entry.status)),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_w(px(0.))
                            .gap(px(space::S0))
                            .child(
                                div()
                                    .font_family(theme.fonts.mono.clone())
                                    .text_size(px(theme.sizes.sm))
                                    .text_color(tokens.ink)
                                    .truncate()
                                    .child(entry.name.clone()),
                            )
                            .child(
                                div()
                                    .text_size(px(theme.sizes.xs))
                                    .text_color(tokens.ink3)
                                    .truncate()
                                    .child(if message.is_empty() {
                                        meta.clone()
                                    } else {
                                        message.clone()
                                    }),
                            ),
                    )
                    .child(
                        div()
                            .text_size(px(theme.sizes.xs))
                            .text_color(glyph_color)
                            .whitespace_nowrap()
                            .child(status_label),
                    );
                if !message.is_empty() && !meta.is_empty() {
                    row = row.child(
                        div()
                            .text_size(px(theme.sizes.xs))
                            .text_color(tokens.ink3)
                            .whitespace_nowrap()
                            .child(meta),
                    );
                }
                list = list.child(row);
            }
            list.into_any_element()
        };

        let selected_index = self.state.selected;
        let detail = self.state.selected_entry().map(|entry| {
            let message = display_message(lang, entry);
            let mut detail = div()
                .flex()
                .flex_col()
                .gap(px(space::S1))
                .px(px(space::S3))
                .py(px(space::S2))
                .bg(tokens.surface)
                .border_t_1()
                .border_color(tokens.line)
                .child(
                    div()
                        .font_family(theme.fonts.mono.clone())
                        .text_size(px(theme.sizes.xs))
                        .text_color(tokens.ink2)
                        .truncate()
                        .child(entry.path.to_string_lossy().to_string()),
                )
                .child(
                    div()
                        .text_size(px(theme.sizes.xs))
                        .text_color(
                            if entry.status == RunnerFileStatus::Failed
                                || entry.status == RunnerFileStatus::Error
                            {
                                tokens.err
                            } else {
                                tokens.ink3
                            },
                        )
                        .child(if message.is_empty() {
                            format!(
                                "{} {} \u{00b7} {} {}",
                                entry.row_count,
                                t(lang, "test_runner.rows"),
                                t(lang, "test_runner.exit_code"),
                                entry.exit_code
                            )
                        } else {
                            message
                        }),
                );
            if !entry.outcomes.is_empty() {
                let entry_index = selected_index.unwrap_or(0);
                let mut rows_box = div()
                    .id("test-runner-detail-rows")
                    .flex()
                    .flex_col()
                    .max_h(px(theme.layout.row * DETAIL_ROWS))
                    .overflow_y_scroll()
                    .border_1()
                    .border_color(tokens.line)
                    .rounded(px(theme.radii.sm));
                let mut flat = 0usize;
                for outcome in &entry.outcomes {
                    let (status_label, tone) = case_status_label(lang, outcome.status);
                    rows_box = rows_box.child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(space::S2))
                            .px(px(space::S3))
                            .py(px(space::S1))
                            .bg(tokens.bg)
                            .border_b_1()
                            .border_color(tokens.line)
                            .child(
                                div()
                                    .text_size(px(theme.sizes.xs))
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .text_color(tokens.ink)
                                    .truncate()
                                    .child(outcome.label.clone()),
                            )
                            .child(widgets::status_badge(&theme, status_label, tone))
                            .child(
                                div()
                                    .text_size(px(theme.sizes.xs))
                                    .text_color(tokens.ink3)
                                    .child(case_detail_text(lang, outcome)),
                            ),
                    );
                    if let Some(msg) = &outcome.message
                        && outcome.status == CaseStatus::Error
                    {
                        rows_box = rows_box.child(
                            div()
                                .px(px(space::S3))
                                .py(px(space::S1))
                                .text_size(px(theme.sizes.xs))
                                .text_color(tokens.err)
                                .child(msg.clone()),
                        );
                    }
                    let visible = outcome.rows.len().min(MAX_DETAIL_ROWS);
                    for (row_index, row) in outcome.rows.iter().take(visible).enumerate() {
                        let flat_row = flat + row_index;
                        let color = if row.passed { tokens.ok } else { tokens.err };
                        let values = row.values.join(" ");
                        let description = row.description.clone().unwrap_or_default();
                        rows_box = rows_box.child(
                            div()
                                .id(format!("test-runner-result-row-{flat_row}"))
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap(px(space::S2))
                                .px(px(space::S3))
                                .py(px(space::S0))
                                .border_b_1()
                                .border_color(tokens.line)
                                .cursor_pointer()
                                .hover(|style| style.bg(tokens.hover))
                                .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                                    this.restore_row(entry_index, flat_row, cx);
                                }))
                                .child(
                                    div()
                                        .w(px(theme.layout.row))
                                        .font_family(theme.fonts.mono.clone())
                                        .text_size(px(theme.sizes.xs))
                                        .text_color(tokens.ink3)
                                        .child(row.row.to_string()),
                                )
                                .child(
                                    div()
                                        .w(px(theme.layout.row))
                                        .text_size(px(theme.sizes.xs))
                                        .text_color(color)
                                        .child(if row.passed { "\u{2713}" } else { "\u{00d7}" }),
                                )
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w(px(0.))
                                        .font_family(theme.fonts.mono.clone())
                                        .text_size(px(theme.sizes.xs))
                                        .text_color(if row.passed {
                                            tokens.ink2
                                        } else {
                                            tokens.err
                                        })
                                        .truncate()
                                        .child(values),
                                )
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w(px(0.))
                                        .text_size(px(theme.sizes.xs))
                                        .text_color(tokens.ink3)
                                        .truncate()
                                        .child(description),
                                ),
                        );
                    }
                    if outcome.rows.len() > MAX_DETAIL_ROWS {
                        let remaining = (outcome.rows.len() - MAX_DETAIL_ROWS).to_string();
                        rows_box = rows_box.child(
                            div()
                                .px(px(space::S3))
                                .py(px(space::S1))
                                .text_size(px(theme.sizes.xs))
                                .text_color(tokens.ink3)
                                .child(format_placeholders(
                                    t(lang, "test_editor.more_rows"),
                                    &[&remaining],
                                )),
                        );
                    }
                    flat += outcome.rows.len();
                }
                detail = detail.child(rows_box);
            }
            detail
        });

        let mut root = skin::glass_overlay(&theme)
            .flex()
            .flex_col()
            .w(px(overlay_w))
            .h(px(overlay_h))
            .overflow_hidden()
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(Self::on_key_down))
            .child(header)
            .child(toolbar)
            .child(status_bar)
            .child(body);
        if let Some(detail) = detail {
            root = root.child(detail);
        }
        root
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    struct TempDirGuard(PathBuf);

    impl TempDirGuard {
        fn new(tag: &str) -> Self {
            let stamp = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0);
            let dir = std::env::temp_dir().join(format!(
                "digital-rs-runner-{tag}-{}-{stamp}",
                std::process::id()
            ));
            std::fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }
    }

    impl Drop for TempDirGuard {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    const PASS_CIRCUIT: &str = r#"<circuit><version>1</version><visualElements>
<visualElement><elementName>In</elementName><elementAttributes><entry><string>Label</string><string>A</string></entry></elementAttributes><pos x="100" y="100"/></visualElement>
<visualElement><elementName>Out</elementName><elementAttributes><entry><string>Label</string><string>Y</string></entry></elementAttributes><pos x="200" y="100"/></visualElement>
<visualElement><elementName>Testcase</elementName><elementAttributes><entry><string>Label</string><string>ok</string></entry><entry><string>Testdata</string><testData><dataString>A Y
0 0
1 1
</dataString></testData></entry></elementAttributes><pos x="0" y="200"/></visualElement>
</visualElements><wires><wire><p1 x="100" y="100"/><p2 x="200" y="100"/></wire></wires></circuit>"#;

    const FAIL_CIRCUIT: &str = r#"<circuit><version>1</version><visualElements>
<visualElement><elementName>In</elementName><elementAttributes><entry><string>Label</string><string>A</string></entry></elementAttributes><pos x="100" y="100"/></visualElement>
<visualElement><elementName>Out</elementName><elementAttributes><entry><string>Label</string><string>Y</string></entry></elementAttributes><pos x="200" y="100"/></visualElement>
<visualElement><elementName>Testcase</elementName><elementAttributes><entry><string>Label</string><string>bad</string></entry><entry><string>Testdata</string><testData><dataString>A Y
0 1
</dataString></testData></entry></elementAttributes><pos x="0" y="200"/></visualElement>
</visualElements><wires><wire><p1 x="100" y="100"/><p2 x="200" y="100"/></wire></wires></circuit>"#;

    const NO_TEST_CIRCUIT: &str = r#"<circuit><version>1</version><visualElements>
<visualElement><elementName>In</elementName><elementAttributes><entry><string>Label</string><string>A</string></entry></elementAttributes><pos x="100" y="100"/></visualElement>
<visualElement><elementName>Out</elementName><elementAttributes><entry><string>Label</string><string>Y</string></entry></elementAttributes><pos x="200" y="100"/></visualElement>
</visualElements><wires><wire><p1 x="100" y="100"/><p2 x="200" y="100"/></wire></wires></circuit>"#;

    fn circuit(xml: &str) -> CircuitData {
        DigFile::parse(xml, None).unwrap().circuit()
    }

    fn testcase(label: &str, data: &str) -> TestCaseElement {
        TestCaseElement {
            label: label.to_string(),
            enabled: true,
            test_data: data.to_string(),
            generic: None,
        }
    }

    #[test]
    fn run_case_passes_and_reports_rows() {
        let data = circuit(PASS_CIRCUIT);
        let tc = testcase("ok", "A Y\n0 0\n1 1\n");
        let outcome = run_case_with_label("ok", &data, &Library::empty(), &tc, false);
        assert_eq!(outcome.status, CaseStatus::Passed);
        assert_eq!(outcome.passed, 2);
        assert_eq!(outcome.failed, 0);
        assert_eq!(outcome.error_count, 0);
        assert_eq!(outcome.rows.len(), 2);
        assert!(outcome.rows.iter().all(|row| row.passed));
        assert_eq!(outcome.rows[0].row, 1);
        assert_eq!(outcome.rows[1].row, 2);
        assert_eq!(outcome.rows[0].values, vec!["0", "0"]);
        assert_eq!(outcome.rows[1].values, vec!["1", "1"]);
    }

    #[test]
    fn run_case_failure_reports_percent_and_first_row() {
        let data = circuit(FAIL_CIRCUIT);
        let tc = testcase("bad", "A Y\n0 1\n");
        let outcome = run_case_with_label("bad", &data, &Library::empty(), &tc, false);
        assert_eq!(outcome.status, CaseStatus::Failed);
        assert_eq!(outcome.passed, 0);
        assert_eq!(outcome.failed, 1);
        assert_eq!(outcome.failed_percent, Some(100));
        assert_eq!(outcome.error_count, 1);
        assert_eq!(outcome.first_failed_row, Some(0));
        assert_eq!(outcome.rows.len(), 1);
        assert!(!outcome.rows[0].passed);
        assert_eq!(outcome.message.as_deref(), Some("failed (100%)"));
    }

    #[test]
    fn zero_row_case_is_not_passed() {
        let data = circuit(PASS_CIRCUIT);
        let tc = testcase("empty", "A Y\n");
        let outcome = run_case_with_label("empty", &data, &Library::empty(), &tc, false);
        assert_eq!(outcome.status, CaseStatus::Failed);
        assert_eq!(outcome.passed, 0);
        assert_eq!(outcome.failed, 0);
        assert_eq!(outcome.failed_percent, Some(100));
        assert!(outcome.rows.is_empty());
    }

    #[test]
    fn parse_error_and_model_error_are_reported() {
        let data = circuit(PASS_CIRCUIT);
        let tc = testcase("broken", "A Y\n0 @\n");
        let outcome = run_case_with_label("broken", &data, &Library::empty(), &tc, false);
        assert_eq!(outcome.status, CaseStatus::Error);
        assert_eq!(outcome.error_count, 1);
        assert_eq!(
            outcome.message.as_deref(),
            Some("Error parsing the test data.")
        );
        assert!(
            outcome
                .detail
                .as_deref()
                .is_some_and(|detail| detail.contains("in line 2"))
        );

        let bad = circuit(
            r#"<circuit><version>1</version><visualElements>
<visualElement><elementName>NoSuchElement</elementName><elementAttributes/><pos x="0" y="0"/></visualElement>
</visualElements></circuit>"#,
        );
        let tc = testcase("x", "A Y\n0 0\n");
        let outcome = run_case_with_label("x", &bad, &Library::empty(), &tc, false);
        assert_eq!(outcome.status, CaseStatus::Error);
        assert_eq!(outcome.error_count, 1);
        assert!(outcome.message.is_some());
    }

    #[test]
    fn scan_dig_files_recurses_and_sorts() {
        let dir = TempDirGuard::new("scan");
        std::fs::create_dir_all(dir.0.join("sub")).unwrap();
        std::fs::write(dir.0.join("b.dig"), "").unwrap();
        std::fs::write(dir.0.join("A.DIG"), "").unwrap();
        std::fs::write(dir.0.join("note.txt"), "").unwrap();
        std::fs::write(dir.0.join("sub").join("c.dig"), "").unwrap();
        let files = scan_dig_files(&dir.0);
        let names: Vec<String> = files
            .iter()
            .map(|p| {
                p.strip_prefix(&dir.0)
                    .unwrap()
                    .to_string_lossy()
                    .replace('\\', "/")
            })
            .collect();
        assert_eq!(names, vec!["A.DIG", "b.dig", "sub/c.dig"]);
    }

    #[test]
    fn folder_run_reports_all_statuses_and_summary() {
        let dir = TempDirGuard::new("folder");
        std::fs::write(dir.0.join("pass.dig"), PASS_CIRCUIT).unwrap();
        std::fs::write(dir.0.join("fail.dig"), FAIL_CIRCUIT).unwrap();
        std::fs::write(dir.0.join("notest.dig"), NO_TEST_CIRCUIT).unwrap();
        std::fs::write(dir.0.join("broken.dig"), "<circuit>").unwrap();
        let results = run_folder_tests(&dir.0, 2);
        assert_eq!(results.len(), 4);
        let by_name = |name: &str| {
            results
                .iter()
                .find(|r| r.name == name)
                .unwrap_or_else(|| panic!("missing {name}"))
        };
        let pass = by_name("pass.dig");
        assert_eq!(pass.status, RunnerFileStatus::Passed);
        assert_eq!(pass.row_count, 2);
        assert_eq!(pass.exit_code, 0);
        assert_eq!(pass.passed_cases, 1);

        let fail = by_name("fail.dig");
        assert_eq!(fail.status, RunnerFileStatus::Failed);
        assert_eq!(fail.exit_code, 1);
        assert_eq!(fail.failed_cases, 1);
        assert!(fail.message.contains("bad failed"));

        let notest = by_name("notest.dig");
        assert_eq!(notest.status, RunnerFileStatus::NoTest);
        assert_eq!(notest.exit_code, 0);

        let broken = by_name("broken.dig");
        assert_eq!(broken.status, RunnerFileStatus::Error);
        assert_eq!(broken.exit_code, 1);
        assert!(!broken.message.is_empty());

        let summary = RunnerSummary::from_results(&results);
        assert_eq!(summary.total, 4);
        assert_eq!(summary.passed, 1);
        assert_eq!(summary.failed, 1);
        assert_eq!(summary.no_test, 1);
        assert_eq!(summary.errors, 1);
        assert_eq!(summary.passed_rows, 2);
        assert_eq!(summary.failed_cases, 2);
        assert_eq!(summary.exit_code, 2);
    }

    #[test]
    fn state_tracks_progress_cancel_and_summary() {
        let mut state = TestRunnerState::new(Language::En);
        let files = vec![PathBuf::from("a.dig"), PathBuf::from("b.dig")];
        state.begin_scan(PathBuf::from("root"), &files);
        assert!(state.running);
        assert_eq!(state.progress(), (0, 2));
        assert_eq!(state.entries[0].name, "a.dig");

        state.apply_started(0);
        assert_eq!(state.entries[0].status, RunnerFileStatus::Running);
        assert_eq!(state.progress(), (0, 2));

        let mut done = RunnerFileResult::pending(PathBuf::from("root/a.dig"), "a.dig".into());
        done.status = RunnerFileStatus::Passed;
        done.row_count = 3;
        state.apply_finished(0, done);
        assert_eq!(state.progress(), (1, 2));
        assert_eq!(state.summary().passed, 1);
        assert_eq!(state.summary().passed_rows, 3);

        state.request_cancel();
        state.finish(42);
        assert!(!state.running);
        assert!(state.cancel_requested);
        assert_eq!(state.entries[1].status, RunnerFileStatus::Cancelled);
        assert_eq!(state.progress(), (2, 2));
        assert_eq!(state.elapsed_ms, 42);
        assert_eq!(state.summary().exit_code, 0);

        state.select(1);
        assert_eq!(state.selected, Some(1));
        assert!(state.selected_entry().is_some());
        state.select(99);
        assert_eq!(state.selected, Some(1));
    }

    #[test]
    fn summary_counts_failed_cases_and_folder_exit_code() {
        let mut a = RunnerFileResult::pending(PathBuf::new(), "a.dig".into());
        a.status = RunnerFileStatus::Failed;
        a.exit_code = 3;
        a.row_count = 1;
        let mut b = RunnerFileResult::pending(PathBuf::new(), "b.dig".into());
        b.status = RunnerFileStatus::Error;
        b.exit_code = 1;
        let summary = RunnerSummary::from_results(&[a, b]);
        assert_eq!(summary.failed, 1);
        assert_eq!(summary.errors, 1);
        assert_eq!(summary.failed_cases, 4);
        assert_eq!(summary.exit_code, 2);
    }

    #[test]
    fn restore_row_inputs_returns_values_at_row() {
        let data = circuit(PASS_CIRCUIT);
        let inputs =
            restore_row_inputs(&data, &Library::empty(), "A Y\n0 0\n1 1\n", None, 0).unwrap();
        assert_eq!(
            inputs,
            vec![RestoreInput {
                name: "A".into(),
                value: 0,
                high_z: 0,
                clock: false
            }]
        );
        let inputs =
            restore_row_inputs(&data, &Library::empty(), "A Y\n0 0\n1 1\n", None, 1).unwrap();
        assert_eq!(inputs[0].value, 1);
        assert!(restore_row_inputs(&data, &Library::empty(), "A Y\n0 0\n1 1\n", None, 2).is_err());
    }

    #[test]
    fn restore_row_inputs_expands_dont_care_and_high_z() {
        let data = circuit(PASS_CIRCUIT);
        let inputs = restore_row_inputs(&data, &Library::empty(), "A Y\nX 0\n", None, 0).unwrap();
        assert_eq!(inputs[0].value, 0);
        let inputs = restore_row_inputs(&data, &Library::empty(), "A Y\nX 0\n", None, 1).unwrap();
        assert_eq!(inputs[0].value, 1);
        let inputs = restore_row_inputs(&data, &Library::empty(), "A Y\nZ 0\n", None, 0).unwrap();
        assert_eq!(inputs[0].value, 0);
        assert_eq!(inputs[0].high_z, 1);
    }

    #[test]
    fn restore_row_inputs_for_cases_uses_flat_index() {
        let data = circuit(PASS_CIRCUIT);
        let cases = vec![
            testcase("first", "A Y\n0 0\n1 1\n"),
            testcase("second", "A Y\n1 1\n0 0\n"),
        ];
        let row0 = restore_row_inputs_for_cases(&data, &Library::empty(), &cases, 0).unwrap();
        assert_eq!(row0[0].value, 0);
        let row1 = restore_row_inputs_for_cases(&data, &Library::empty(), &cases, 1).unwrap();
        assert_eq!(row1[0].value, 1);
        let row2 = restore_row_inputs_for_cases(&data, &Library::empty(), &cases, 2).unwrap();
        assert_eq!(row2[0].value, 1);
        let row3 = restore_row_inputs_for_cases(&data, &Library::empty(), &cases, 3).unwrap();
        assert_eq!(row3[0].value, 0);
        assert!(restore_row_inputs_for_cases(&data, &Library::empty(), &cases, 4).is_err());
    }

    #[test]
    fn run_file_tests_records_outcomes_and_restores_file_row() {
        let dir = TempDirGuard::new("restore");
        let path = dir.0.join("pass.dig");
        std::fs::write(&path, PASS_CIRCUIT).unwrap();
        let result = run_file_tests(&dir.0, &path);
        assert_eq!(result.status, RunnerFileStatus::Passed);
        assert_eq!(result.outcomes.len(), 1);
        assert_eq!(result.outcomes[0].rows.len(), 2);
        let inputs = restore_row_inputs_for_file(&path, 1).unwrap();
        assert_eq!(inputs[0].name, "A");
        assert_eq!(inputs[0].value, 1);
        assert!(restore_row_inputs_for_file(&path, 2).is_err());
    }
}
