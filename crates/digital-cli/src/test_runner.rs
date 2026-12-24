//! SUP-14 test runner: parallel test execution, per-test timeout, structured
//! reports and fail-fast, plus a port of `testing/FolderTestRunner`.

use crate::lang::Lang;
use crate::{LoadedCircuit, run_one_test};
use digital_formats::TestCaseElement;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::{Duration, Instant};

#[derive(Clone, Debug, Default)]
pub struct Extensions {
    pub lang: Option<String>,
    pub jobs: Option<String>,
    pub timeout: Option<String>,
    pub report: Option<String>,
    pub fail_fast: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExtError {
    NotEnoughArguments,
}

fn take_opt(args: &[String], i: &mut usize, name: &str) -> Result<Option<String>, ExtError> {
    let tok = &args[*i];
    if tok == name {
        if *i + 1 >= args.len() {
            return Err(ExtError::NotEnoughArguments);
        }
        let v = args[*i + 1].clone();
        *i += 2;
        Ok(Some(v))
    } else if let Some(rest) = tok.strip_prefix(name).and_then(|r| r.strip_prefix('=')) {
        *i += 1;
        Ok(Some(rest.to_string()))
    } else {
        Ok(None)
    }
}

/// Extracts `--lang` (global) and the `test` extensions (`--jobs`,
/// `--timeout`, `--report`, `--fail-fast`) while simulating the original
/// argument scanner so values consumed by `-circ` etc. are never mistaken
/// for extensions.
pub fn extract_extensions(args: &[String]) -> Result<(Vec<String>, Extensions), ExtError> {
    let mut ext = Extensions::default();
    let mut out = Vec::new();
    let mut i = 0usize;
    while i < args.len() {
        if let Some(v) = take_opt(args, &mut i, "--lang")? {
            ext.lang = Some(v);
        } else {
            break;
        }
    }
    if i >= args.len() {
        return Ok((out, ext));
    }
    let sub = args[i].clone();
    out.push(sub.clone());
    i += 1;
    let specs: &[(&str, bool)] = match sub.as_str() {
        "test" => &[
            ("circ", false),
            ("tests", false),
            ("allowMissingInputs", true),
            ("verbose", true),
        ],
        "svg" => &[
            ("dig", false),
            ("svg", false),
            ("ieee", true),
            ("LaTeX", true),
            ("pinsInMathMode", true),
            ("hideTest", true),
            ("noShapeFilling", true),
            ("smallIO", true),
            ("noPinMarker", true),
            ("thinnerLines", true),
            ("highContrast", true),
            ("monochrome", true),
        ],
        "stats" => &[("dig", false), ("csv", false)],
        "run" => &[("dig", false)],
        _ => &[],
    };
    while i < args.len() {
        let tok = args[i].clone();
        if let Some(v) = take_opt(args, &mut i, "--lang")? {
            ext.lang = Some(v);
            continue;
        }
        if sub == "test" {
            if let Some(v) = take_opt(args, &mut i, "--jobs")? {
                ext.jobs = Some(v);
                continue;
            }
            if let Some(v) = take_opt(args, &mut i, "--timeout")? {
                ext.timeout = Some(v);
                continue;
            }
            if let Some(v) = take_opt(args, &mut i, "--report")? {
                ext.report = Some(v);
                continue;
            }
            if tok == "--fail-fast" {
                ext.fail_fast = true;
                i += 1;
                continue;
            }
        }
        if let Some(name) = tok.strip_prefix('-') {
            if let Some((_, is_bool)) = specs.iter().find(|(n, _)| *n == name) {
                out.push(tok);
                i += 1;
                if !*is_bool {
                    if i >= args.len() {
                        return Err(ExtError::NotEnoughArguments);
                    }
                    out.push(args[i].clone());
                    i += 1;
                }
            } else {
                out.push(tok);
                i += 1;
            }
        } else {
            out.push(tok);
            i += 1;
        }
    }
    Ok((out, ext))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TestStatus {
    Passed,
    Failed,
    Error,
    Timeout,
}

impl TestStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            TestStatus::Passed => "passed",
            TestStatus::Failed => "failed",
            TestStatus::Error => "error",
            TestStatus::Timeout => "timeout",
        }
    }
}

#[derive(Clone, Debug)]
pub struct TestOutcome {
    pub label: String,
    pub status: TestStatus,
    pub text: String,
    pub error_count: i32,
    pub message: Option<String>,
    pub failed_percent: Option<usize>,
    pub value_table: Option<String>,
    pub rows_tested: usize,
    pub duration: Duration,
}

impl TestOutcome {
    pub fn passed(label: &str, rows_tested: usize, duration: Duration) -> Self {
        TestOutcome {
            label: label.to_string(),
            status: TestStatus::Passed,
            text: format!("{label}: passed\n"),
            error_count: 0,
            message: None,
            failed_percent: None,
            value_table: None,
            rows_tested,
            duration,
        }
    }

    pub fn failed(
        label: &str,
        text: String,
        message: String,
        failed_percent: Option<usize>,
        value_table: Option<String>,
        rows_tested: usize,
        duration: Duration,
    ) -> Self {
        TestOutcome {
            label: label.to_string(),
            status: TestStatus::Failed,
            text,
            error_count: 1,
            message: Some(message),
            failed_percent,
            value_table,
            rows_tested,
            duration,
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn error(
        label: &str,
        text: String,
        error_count: i32,
        message: String,
        failed_percent: Option<usize>,
        value_table: Option<String>,
        rows_tested: usize,
        duration: Duration,
    ) -> Self {
        TestOutcome {
            label: label.to_string(),
            status: TestStatus::Error,
            text,
            error_count,
            message: Some(message),
            failed_percent,
            value_table,
            rows_tested,
            duration,
        }
    }

    pub fn timeout(label: &str, timeout: Duration, duration: Duration) -> Self {
        let secs = format_secs(timeout);
        let msg = format!("timeout after {secs}s");
        TestOutcome {
            label: label.to_string(),
            status: TestStatus::Timeout,
            text: format!("{label}: failed ({msg})\n"),
            error_count: 1,
            message: Some(msg),
            failed_percent: None,
            value_table: None,
            rows_tested: 0,
            duration,
        }
    }

    pub fn panic(label: &str, msg: String, duration: Duration) -> Self {
        let message = format!("internal error: {msg}");
        TestOutcome {
            label: label.to_string(),
            status: TestStatus::Error,
            text: format!("{label}: {message}\n"),
            error_count: 1,
            message: Some(message),
            failed_percent: None,
            value_table: None,
            rows_tested: 0,
            duration,
        }
    }
}

fn format_secs(d: Duration) -> String {
    let s = d.as_secs_f64();
    if s.fract() == 0.0 {
        format!("{}", s as u64)
    } else {
        format!("{s}")
    }
}

fn label_of(tc: &TestCaseElement) -> String {
    if tc.label.is_empty() {
        "unnamed".to_string()
    } else {
        tc.label.clone()
    }
}

fn panic_message(p: Box<dyn std::any::Any + Send>) -> String {
    if let Some(s) = p.downcast_ref::<&str>() {
        (*s).to_string()
    } else if let Some(s) = p.downcast_ref::<String>() {
        s.clone()
    } else {
        "panic".to_string()
    }
}

fn run_caught(
    label: &str,
    tc: &TestCaseElement,
    loaded: &LoadedCircuit,
    allow_missing: bool,
    verbose: bool,
) -> TestOutcome {
    let start = Instant::now();
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        run_one_test(label, tc, loaded, allow_missing, verbose)
    })) {
        Ok(o) => o,
        Err(p) => TestOutcome::panic(label, panic_message(p), start.elapsed()),
    }
}

fn run_chunk_parallel(
    loaded: &LoadedCircuit,
    chunk: &[TestCaseElement],
    allow_missing: bool,
    verbose: bool,
) -> Vec<TestOutcome> {
    let mut handles = Vec::new();
    for tc in chunk {
        let loaded = loaded.clone();
        let tc = tc.clone();
        handles.push(std::thread::spawn(move || {
            let label = label_of(&tc);
            run_caught(&label, &tc, &loaded, allow_missing, verbose)
        }));
    }
    handles
        .into_iter()
        .map(|h| {
            h.join().unwrap_or_else(|_| {
                TestOutcome::panic("unnamed", "thread panicked".to_string(), Duration::ZERO)
            })
        })
        .collect()
}

fn run_chunk_with_timeout(
    loaded: &LoadedCircuit,
    chunk: &[TestCaseElement],
    allow_missing: bool,
    verbose: bool,
    timeout: Duration,
) -> Vec<TestOutcome> {
    let (tx, rx) = mpsc::channel();
    let start = Instant::now();
    let mut handles = Vec::new();
    for (pos, tc) in chunk.iter().enumerate() {
        let tx = tx.clone();
        let loaded = loaded.clone();
        let tc = tc.clone();
        handles.push(std::thread::spawn(move || {
            let label = label_of(&tc);
            let outcome = run_caught(&label, &tc, &loaded, allow_missing, verbose);
            let _ = tx.send((pos, outcome));
        }));
    }
    drop(tx);
    let mut slots: Vec<Option<TestOutcome>> = (0..chunk.len()).map(|_| None).collect();
    let mut remaining = chunk.len();
    let deadline = start + timeout;
    while remaining > 0 {
        let now = Instant::now();
        if now >= deadline {
            break;
        }
        match rx.recv_timeout(deadline - now) {
            Ok((pos, outcome)) => {
                if slots[pos].is_none() {
                    slots[pos] = Some(outcome);
                    remaining -= 1;
                }
            }
            Err(_) => break,
        }
    }
    // Timed-out worker threads are detached; the process exits after the CLI
    // finishes, which terminates them.
    drop(handles);
    slots
        .into_iter()
        .enumerate()
        .map(|(pos, slot)| {
            slot.unwrap_or_else(|| {
                let label = label_of(&chunk[pos]);
                TestOutcome::timeout(&label, timeout, start.elapsed())
            })
        })
        .collect()
}

/// Runs test cases in input order, optionally in parallel chunks, with
/// per-test timeout and fail-fast. Output order always matches input order.
pub(crate) fn run_test_cases(
    loaded: &LoadedCircuit,
    test_cases: &[TestCaseElement],
    allow_missing: bool,
    verbose: bool,
    jobs: usize,
    timeout: Option<Duration>,
    fail_fast: bool,
) -> Vec<TestOutcome> {
    let jobs = jobs.max(1);
    let mut results = Vec::new();
    if (jobs == 1 || test_cases.len() == 1) && timeout.is_none() {
        for tc in test_cases {
            let label = label_of(tc);
            let outcome = run_one_test(&label, tc, loaded, allow_missing, verbose);
            let failed = outcome.error_count > 0;
            results.push(outcome);
            if fail_fast && failed {
                break;
            }
        }
        return results;
    }
    for chunk_start in (0..test_cases.len()).step_by(jobs) {
        let chunk_end = (chunk_start + jobs).min(test_cases.len());
        let chunk = &test_cases[chunk_start..chunk_end];
        let outcomes = match timeout {
            Some(t) => run_chunk_with_timeout(loaded, chunk, allow_missing, verbose, t),
            None => run_chunk_parallel(loaded, chunk, allow_missing, verbose),
        };
        let mut stop = false;
        for outcome in outcomes {
            let failed = outcome.error_count > 0;
            results.push(outcome);
            if fail_fast && failed {
                stop = true;
                break;
            }
        }
        if stop {
            break;
        }
    }
    results
}

// ---------------------------------------------------------------------------
// Structured reports
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReportFormat {
    Json,
    JUnit,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ReportDest {
    Stdout,
    File(PathBuf),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReportSpec {
    pub format: ReportFormat,
    pub dest: ReportDest,
}

pub fn parse_report_spec(s: &str) -> Result<ReportSpec, String> {
    let (fmt, path) = match s.find([':', '=']) {
        Some(idx) => (&s[..idx], Some(&s[idx + 1..])),
        None => (s, None),
    };
    let format = match fmt {
        "json" => ReportFormat::Json,
        "junit" => ReportFormat::JUnit,
        _ => return Err(s.to_string()),
    };
    let dest = match path {
        Some(p) if !p.is_empty() => ReportDest::File(PathBuf::from(p)),
        Some(_) => return Err(s.to_string()),
        None => ReportDest::Stdout,
    };
    Ok(ReportSpec { format, dest })
}

fn json_escape(s: &str) -> String {
    let mut out = String::new();
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{08}' => out.push_str("\\b"),
            '\u{0c}' => out.push_str("\\f"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out
}

fn xml_escape(s: &str) -> String {
    let mut out = String::new();
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            c => out.push(c),
        }
    }
    out
}

fn json_opt_str(v: Option<&str>) -> String {
    match v {
        Some(s) => format!("\"{}\"", json_escape(s)),
        None => "null".to_string(),
    }
}

fn json_opt_usize(v: Option<usize>) -> String {
    match v {
        Some(n) => n.to_string(),
        None => "null".to_string(),
    }
}

pub fn format_json_report(
    circuit: &str,
    tests_file: Option<&str>,
    outcomes: &[TestOutcome],
    duration: Duration,
    exit_code: i32,
    no_test_cases: bool,
) -> String {
    let passed = outcomes
        .iter()
        .filter(|o| o.status == TestStatus::Passed)
        .count();
    let failed = outcomes
        .iter()
        .filter(|o| o.status == TestStatus::Failed)
        .count();
    let errors = outcomes
        .iter()
        .filter(|o| o.status == TestStatus::Error)
        .count();
    let timed_out = outcomes
        .iter()
        .filter(|o| o.status == TestStatus::Timeout)
        .count();
    let mut out = String::new();
    out.push_str("{\n");
    out.push_str(&format!(
        "  \"circuit\": {},\n",
        json_opt_str(Some(circuit))
    ));
    out.push_str(&format!(
        "  \"tests_file\": {},\n",
        json_opt_str(tests_file)
    ));
    out.push_str(&format!("  \"total\": {},\n", outcomes.len()));
    out.push_str(&format!("  \"passed\": {passed},\n"));
    out.push_str(&format!("  \"failed\": {failed},\n"));
    out.push_str(&format!("  \"errors\": {errors},\n"));
    out.push_str(&format!("  \"timed_out\": {timed_out},\n"));
    out.push_str(&format!("  \"exit_code\": {exit_code},\n"));
    out.push_str(&format!("  \"duration_ms\": {},\n", duration.as_millis()));
    out.push_str(&format!(
        "  \"message\": {},\n",
        if no_test_cases {
            "\"no test cases given\"".to_string()
        } else {
            "null".to_string()
        }
    ));
    out.push_str("  \"tests\": [");
    if !outcomes.is_empty() {
        out.push('\n');
    }
    for (i, o) in outcomes.iter().enumerate() {
        out.push_str("    {\n");
        out.push_str(&format!(
            "      \"label\": {},\n",
            json_opt_str(Some(&o.label))
        ));
        out.push_str(&format!("      \"status\": \"{}\",\n", o.status.as_str()));
        out.push_str(&format!(
            "      \"duration_ms\": {},\n",
            o.duration.as_millis()
        ));
        out.push_str(&format!("      \"error_count\": {},\n", o.error_count));
        out.push_str(&format!(
            "      \"message\": {},\n",
            json_opt_str(o.message.as_deref())
        ));
        out.push_str(&format!(
            "      \"failed_percent\": {},\n",
            json_opt_usize(o.failed_percent)
        ));
        out.push_str(&format!(
            "      \"value_table\": {}\n",
            json_opt_str(o.value_table.as_deref())
        ));
        out.push_str("    }");
        if i + 1 < outcomes.len() {
            out.push(',');
        }
        out.push('\n');
    }
    if !outcomes.is_empty() {
        out.push_str("  ");
    }
    out.push_str("]\n}\n");
    out
}

pub fn format_junit_report(
    circuit: &str,
    outcomes: &[TestOutcome],
    duration: Duration,
    no_test_cases: bool,
) -> String {
    let failures = outcomes
        .iter()
        .filter(|o| matches!(o.status, TestStatus::Failed | TestStatus::Timeout))
        .count();
    let errors = outcomes
        .iter()
        .filter(|o| o.status == TestStatus::Error)
        .count();
    let tests = if no_test_cases { 1 } else { outcomes.len() };
    let failures = if no_test_cases { 0 } else { failures };
    let errors = if no_test_cases { 1 } else { errors };
    let time = format!("{:.3}", duration.as_secs_f64());
    let classname = xml_escape(circuit);
    let mut out = String::new();
    out.push_str("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
    out.push_str(&format!(
        "<testsuites name=\"digital-rs CLI test\" tests=\"{tests}\" failures=\"{failures}\" errors=\"{errors}\" time=\"{time}\">\n"
    ));
    out.push_str(&format!(
        "  <testsuite name=\"{classname}\" tests=\"{tests}\" failures=\"{failures}\" errors=\"{errors}\" time=\"{time}\">\n"
    ));
    if no_test_cases {
        out.push_str(&format!(
            "    <testcase name=\"no test cases given\" classname=\"{classname}\" time=\"0.000\">\n"
        ));
        out.push_str(
            "      <error message=\"no test cases given\" type=\"error\">no test cases given</error>\n",
        );
        out.push_str("    </testcase>\n");
    } else {
        for o in outcomes {
            let name = xml_escape(&o.label);
            let t = format!("{:.3}", o.duration.as_secs_f64());
            match o.status {
                TestStatus::Passed => {
                    out.push_str(&format!(
                        "    <testcase name=\"{name}\" classname=\"{classname}\" time=\"{t}\"/>\n"
                    ));
                }
                TestStatus::Failed => {
                    let msg = xml_escape(o.message.as_deref().unwrap_or("failed"));
                    let body = xml_escape(o.value_table.as_deref().unwrap_or(&o.text));
                    out.push_str(&format!(
                        "    <testcase name=\"{name}\" classname=\"{classname}\" time=\"{t}\">\n"
                    ));
                    out.push_str(&format!(
                        "      <failure message=\"{msg}\" type=\"failure\">{body}</failure>\n"
                    ));
                    out.push_str("    </testcase>\n");
                }
                TestStatus::Error => {
                    let msg = xml_escape(o.message.as_deref().unwrap_or("error"));
                    let body = xml_escape(&o.text);
                    out.push_str(&format!(
                        "    <testcase name=\"{name}\" classname=\"{classname}\" time=\"{t}\">\n"
                    ));
                    out.push_str(&format!(
                        "      <error message=\"{msg}\" type=\"error\">{body}</error>\n"
                    ));
                    out.push_str("    </testcase>\n");
                }
                TestStatus::Timeout => {
                    let msg = xml_escape(o.message.as_deref().unwrap_or("timeout"));
                    let body = xml_escape(&o.text);
                    out.push_str(&format!(
                        "    <testcase name=\"{name}\" classname=\"{classname}\" time=\"{t}\">\n"
                    ));
                    out.push_str(&format!(
                        "      <failure message=\"{msg}\" type=\"timeout\">{body}</failure>\n"
                    ));
                    out.push_str("    </testcase>\n");
                }
            }
        }
    }
    out.push_str("  </testsuite>\n");
    out.push_str("</testsuites>\n");
    out
}

// ---------------------------------------------------------------------------
// FolderTestRunner port
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FolderStatus {
    Unknown,
    Passed,
    Error,
    Failed,
}

impl FolderStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            FolderStatus::Unknown => "unknown",
            FolderStatus::Passed => "passed",
            FolderStatus::Error => "error",
            FolderStatus::Failed => "failed",
        }
    }
}

#[derive(Clone, Debug)]
pub struct FolderTestFile {
    pub path: PathBuf,
    pub name: String,
    pub status: FolderStatus,
    pub message: String,
    pub row_count: usize,
}

fn collect_dig(dir: &Path, out: &mut Vec<PathBuf>, depth: usize) {
    if depth > 16 {
        return;
    }
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    let mut entries: Vec<PathBuf> = rd.flatten().map(|e| e.path()).collect();
    entries.sort_by_key(|p| p.to_string_lossy().to_lowercase());
    for p in entries {
        if p.is_dir() {
            collect_dig(&p, out, depth + 1);
        } else if p
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("dig"))
        {
            out.push(p);
        }
    }
}

fn run_folder_file(folder: &Path, path: &Path, timeout: Option<Duration>) -> FolderTestFile {
    let name = path
        .strip_prefix(folder)
        .unwrap_or(path)
        .to_string_lossy()
        .to_string();
    let loaded = match crate::load_circuit(path) {
        Ok(l) => l,
        Err(e) => {
            return FolderTestFile {
                path: path.to_path_buf(),
                name,
                status: FolderStatus::Error,
                message: e,
                row_count: 0,
            };
        }
    };
    let test_cases = loaded.data.test_cases();
    if test_cases.is_empty() {
        return match digital_components::create_model_with_library(&loaded.data, &loaded.library) {
            Ok(_) => FolderTestFile {
                path: path.to_path_buf(),
                name,
                status: FolderStatus::Unknown,
                message: Lang::En.get("err_noTestData").to_string(),
                row_count: 0,
            },
            Err(_) => FolderTestFile {
                path: path.to_path_buf(),
                name,
                status: FolderStatus::Error,
                message: Lang::En.get("msg_errorCreatingModel").to_string(),
                row_count: 0,
            },
        };
    }
    let outcomes = run_test_cases(&loaded, &test_cases, false, false, 1, timeout, false);
    let mut row_count = 0usize;
    let mut failures: Vec<String> = Vec::new();
    for o in &outcomes {
        if o.status == TestStatus::Passed {
            row_count += o.rows_tested;
        } else {
            let msg = match o.status {
                TestStatus::Failed => Lang::En.format("msg_test_N_Failed", &[&o.label]),
                _ => format!(
                    "{}: {}",
                    o.label,
                    o.message
                        .clone()
                        .unwrap_or_else(|| o.status.as_str().into())
                ),
            };
            failures.push(msg);
        }
    }
    if failures.is_empty() {
        FolderTestFile {
            path: path.to_path_buf(),
            name,
            status: FolderStatus::Passed,
            message: Lang::En.format("msg_testPassed_N", &[&row_count.to_string()]),
            row_count,
        }
    } else {
        FolderTestFile {
            path: path.to_path_buf(),
            name,
            status: FolderStatus::Failed,
            message: failures.join("; "),
            row_count,
        }
    }
}

/// Port of `testing/FolderTestRunner`: scans `folder` recursively for `.dig`
/// files and runs all test cases, parallelizing across files.
pub fn run_folder_tests(
    folder: &Path,
    jobs: usize,
    timeout: Option<Duration>,
) -> Vec<FolderTestFile> {
    let mut files = Vec::new();
    collect_dig(folder, &mut files, 0);
    files.sort_by_key(|p| p.to_string_lossy().to_lowercase());
    let jobs = jobs.max(1);
    let mut results = Vec::new();
    for chunk in files.chunks(jobs) {
        let mut handles = Vec::new();
        for path in chunk {
            let path = path.clone();
            let folder = folder.to_path_buf();
            handles.push(std::thread::spawn(move || {
                run_folder_file(&folder, &path, timeout)
            }));
        }
        for h in handles {
            results.push(h.join().unwrap_or_else(|_| FolderTestFile {
                path: PathBuf::new(),
                name: String::new(),
                status: FolderStatus::Error,
                message: "thread panicked".to_string(),
                row_count: 0,
            }));
        }
    }
    results
}

pub fn format_folder_json_report(
    folder: &Path,
    files: &[FolderTestFile],
    duration: Duration,
    exit_code: i32,
) -> String {
    let passed = files
        .iter()
        .filter(|f| f.status == FolderStatus::Passed)
        .count();
    let failed = files
        .iter()
        .filter(|f| f.status == FolderStatus::Failed)
        .count();
    let errors = files
        .iter()
        .filter(|f| f.status == FolderStatus::Error)
        .count();
    let mut out = String::new();
    out.push_str("{\n");
    out.push_str(&format!(
        "  \"folder\": {},\n",
        json_opt_str(Some(&folder.to_string_lossy()))
    ));
    out.push_str(&format!("  \"total\": {},\n", files.len()));
    out.push_str(&format!("  \"passed\": {passed},\n"));
    out.push_str(&format!("  \"failed\": {failed},\n"));
    out.push_str(&format!("  \"errors\": {errors},\n"));
    out.push_str(&format!("  \"exit_code\": {exit_code},\n"));
    out.push_str(&format!("  \"duration_ms\": {},\n", duration.as_millis()));
    out.push_str("  \"files\": [");
    if !files.is_empty() {
        out.push('\n');
    }
    for (i, f) in files.iter().enumerate() {
        out.push_str("    {\n");
        out.push_str(&format!(
            "      \"path\": {},\n",
            json_opt_str(Some(&f.name))
        ));
        out.push_str(&format!("      \"status\": \"{}\",\n", f.status.as_str()));
        out.push_str(&format!("      \"rows\": {},\n", f.row_count));
        out.push_str(&format!(
            "      \"message\": {}\n",
            json_opt_str(Some(&f.message))
        ));
        out.push_str("    }");
        if i + 1 < files.len() {
            out.push(',');
        }
        out.push('\n');
    }
    if !files.is_empty() {
        out.push_str("  ");
    }
    out.push_str("]\n}\n");
    out
}

pub fn format_folder_junit_report(
    folder: &Path,
    files: &[FolderTestFile],
    duration: Duration,
) -> String {
    let failures = files
        .iter()
        .filter(|f| f.status == FolderStatus::Failed)
        .count();
    let errors = files
        .iter()
        .filter(|f| f.status == FolderStatus::Error)
        .count();
    let time = format!("{:.3}", duration.as_secs_f64());
    let suite = xml_escape(&folder.to_string_lossy());
    let mut out = String::new();
    out.push_str("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
    out.push_str(&format!(
        "<testsuites name=\"digital-rs CLI test\" tests=\"{}\" failures=\"{failures}\" errors=\"{errors}\" time=\"{time}\">\n",
        files.len()
    ));
    out.push_str(&format!(
        "  <testsuite name=\"{suite}\" tests=\"{}\" failures=\"{failures}\" errors=\"{errors}\" time=\"{time}\">\n",
        files.len()
    ));
    for f in files {
        let name = xml_escape(&f.name);
        match f.status {
            FolderStatus::Passed | FolderStatus::Unknown => {
                out.push_str(&format!(
                    "    <testcase name=\"{name}\" classname=\"{suite}\" time=\"0.000\"/>\n"
                ));
            }
            FolderStatus::Failed => {
                let msg = xml_escape(&f.message);
                out.push_str(&format!(
                    "    <testcase name=\"{name}\" classname=\"{suite}\" time=\"0.000\">\n"
                ));
                out.push_str(&format!(
                    "      <failure message=\"{msg}\" type=\"failure\">{msg}</failure>\n"
                ));
                out.push_str("    </testcase>\n");
            }
            FolderStatus::Error => {
                let msg = xml_escape(&f.message);
                out.push_str(&format!(
                    "    <testcase name=\"{name}\" classname=\"{suite}\" time=\"0.000\">\n"
                ));
                out.push_str(&format!(
                    "      <error message=\"{msg}\" type=\"error\">{msg}</error>\n"
                ));
                out.push_str("    </testcase>\n");
            }
        }
    }
    out.push_str("  </testsuite>\n");
    out.push_str("</testsuites>\n");
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(v: &[&str]) -> Vec<String> {
        v.iter().map(|x| x.to_string()).collect()
    }

    #[test]
    fn extracts_test_extensions_without_breaking_original_args() {
        let (args, ext) = extract_extensions(&s(&[
            "test",
            "-circ",
            "a.dig",
            "--jobs",
            "4",
            "--timeout=2",
            "--report=json:out.json",
            "--fail-fast",
        ]))
        .unwrap();
        assert_eq!(args, s(&["test", "-circ", "a.dig"]));
        assert_eq!(ext.jobs.as_deref(), Some("4"));
        assert_eq!(ext.timeout.as_deref(), Some("2"));
        assert_eq!(ext.report.as_deref(), Some("json:out.json"));
        assert!(ext.fail_fast);
    }

    #[test]
    fn extension_after_value_is_not_extracted() {
        let (args, ext) = extract_extensions(&s(&["test", "-circ", "--jobs", "4"])).unwrap();
        assert_eq!(args, s(&["test", "-circ", "--jobs", "4"]));
        assert!(ext.jobs.is_none());
    }

    #[test]
    fn extracts_global_lang() {
        let (args, ext) =
            extract_extensions(&s(&["--lang", "zh", "test", "-circ", "a.dig"])).unwrap();
        assert_eq!(args, s(&["test", "-circ", "a.dig"]));
        assert_eq!(ext.lang.as_deref(), Some("zh"));
        let (args, ext) = extract_extensions(&s(&["test", "--lang=zh", "-circ", "a.dig"])).unwrap();
        assert_eq!(args, s(&["test", "-circ", "a.dig"]));
        assert_eq!(ext.lang.as_deref(), Some("zh"));
    }

    #[test]
    fn parses_report_specs() {
        assert_eq!(
            parse_report_spec("json").unwrap(),
            ReportSpec {
                format: ReportFormat::Json,
                dest: ReportDest::Stdout
            }
        );
        assert_eq!(
            parse_report_spec("junit:out.xml").unwrap(),
            ReportSpec {
                format: ReportFormat::JUnit,
                dest: ReportDest::File(PathBuf::from("out.xml"))
            }
        );
        assert!(parse_report_spec("xml").is_err());
        assert!(parse_report_spec("json:").is_err());
    }

    #[test]
    fn json_and_junit_reports_escape_and_count() {
        let outcomes = vec![
            TestOutcome::passed("ok", 3, Duration::from_millis(5)),
            TestOutcome::failed(
                "bad",
                "bad: failed (50%)\n".into(),
                "failed (50%)".into(),
                Some(50),
                Some("A Y\n0 0\n".into()),
                2,
                Duration::from_millis(7),
            ),
            TestOutcome::error(
                "err",
                "err: boom\n".into(),
                1,
                "boom".into(),
                None,
                None,
                0,
                Duration::from_millis(1),
            ),
        ];
        let json = format_json_report(
            "a\"b.dig",
            None,
            &outcomes,
            Duration::from_millis(20),
            2,
            false,
        );
        assert!(json.contains("\"circuit\": \"a\\\"b.dig\""));
        assert!(json.contains("\"total\": 3"));
        assert!(json.contains("\"passed\": 1"));
        assert!(json.contains("\"failed\": 1"));
        assert!(json.contains("\"errors\": 1"));
        assert!(json.contains("\"exit_code\": 2"));
        let junit = format_junit_report("a&b.dig", &outcomes, Duration::from_millis(20), false);
        assert!(junit.contains("tests=\"3\" failures=\"1\" errors=\"1\""));
        assert!(junit.contains("classname=\"a&amp;b.dig\""));
        assert!(junit.contains("<failure message=\"failed (50%)\" type=\"failure\">"));
        assert!(junit.contains("<error message=\"boom\" type=\"error\">"));
    }
}
