//! Headless CLI: port of `de.neemann.digital.cli.*` argument handling.
//!
//! `run_cli` mirrors the Java `Muxer`/`BasicCommand` behaviour, including
//! the documented quirks (all messages on stdout, boolean switches toggle,
//! positional args overwrite earlier named values, help shows current
//! default values). The returned `String` is the complete stdout text.

use digital_components::{
    create_model_with_library, create_model_with_testcase_generic, preload_program_memory,
};
use digital_core::model::CoreError;
use digital_core::testing_executor::run_test;
use digital_core::testing_parser::{TestError, parse_test};
use digital_formats::Library;
use digital_formats::dig::DigFile;

mod lang;
mod svg;
mod svg_metrics;
mod test_runner;
pub use lang::Lang;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
pub use svg::SvgOptions;
use test_runner::run_test_cases;
pub use test_runner::{
    Extensions, FolderStatus, FolderTestFile, ReportDest, ReportFormat, ReportSpec, TestOutcome,
    TestStatus, extract_extensions, format_folder_json_report, format_folder_junit_report,
    format_json_report, format_junit_report, parse_report_spec, run_folder_tests,
};

pub const ROOT_NAME: &str = "digital-rs CLI";

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Str,
    Bool,
}

struct ArgState {
    name: &'static str,
    optional: bool,
    kind: Kind,
    sval: String,
    bval: bool,
    set: bool,
}

impl ArgState {
    fn new(name: &'static str, optional: bool, kind: Kind) -> Self {
        ArgState {
            name,
            optional,
            kind,
            sval: String::new(),
            bval: false,
            set: false,
        }
    }

    fn is_bool(&self) -> bool {
        self.kind == Kind::Bool
    }

    fn placeholder(&self) -> String {
        let s = if self.is_bool() {
            format!("-{}", self.name)
        } else {
            format!("-{} [String]", self.name)
        };
        if self.optional { format!("[{s}]") } else { s }
    }

    fn to_def_string(&self) -> String {
        let s = if self.is_bool() {
            format!("-{}(def: {})", self.name, self.bval)
        } else {
            format!("-{} [String(def: {})]", self.name, self.sval)
        };
        if self.optional { format!("[{s}]") } else { s }
    }

    fn set_string(&mut self, val: &str) {
        if self.is_bool() {
            match val.to_ascii_lowercase().as_str() {
                "yes" | "1" | "true" => self.bval = true,
                "no" | "0" | "false" => self.bval = false,
                _ => self.bval = false,
            }
        } else {
            self.sval = val.to_string();
        }
        self.set = true;
    }
}

struct Command {
    name: &'static str,
    args: Vec<ArgState>,
}

impl Command {
    fn new(name: &'static str, args: Vec<ArgState>) -> Self {
        Command { name, args }
    }

    fn index_of(&self, name: &str) -> Option<usize> {
        self.args.iter().position(|a| a.name == name)
    }

    fn str_arg(&self, name: &str) -> &str {
        &self.args[self.index_of(name).unwrap()].sval
    }

    fn bool_arg(&self, name: &str) -> bool {
        let a = &self.args[self.index_of(name).unwrap()];
        a.bval
    }
}

struct CliError {
    msg: String,
    cause: Option<String>,
    code: i32,
    hide_help: bool,
}

impl CliError {
    fn new(msg: impl Into<String>, code: i32) -> Self {
        CliError {
            msg: msg.into(),
            cause: None,
            code,
            hide_help: false,
        }
    }
    fn with_cause(msg: impl Into<String>, cause: impl Into<String>) -> Self {
        CliError {
            msg: msg.into(),
            cause: Some(cause.into()),
            code: 200,
            hide_help: false,
        }
    }
    fn hide(mut self) -> Self {
        self.hide_help = true;
        self
    }
}

pub struct Cli {
    commands: Vec<Command>,
    lang: Lang,
}

/// `--diagnostics=json` output mode (SUP-11). Default (None) keeps the
/// original text output byte for byte.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum DiagnosticsFormat {
    Json,
}

/// One CLI-level diagnostic serialized by `--diagnostics=json`.
///
/// JSON schema matches `digital_hgs::diagnostics_to_json`: an array of
/// `{severity, code, message, span:{line,column,length}, notes, fixes}` with
/// 1-based line/column.
struct CliDiagnostic {
    severity: &'static str,
    code: String,
    message: String,
    line: u32,
    column: u32,
    length: u32,
    notes: Vec<String>,
    fixes: Vec<(String, String)>,
}

fn json_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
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
    out.push('"');
    out
}

fn diagnostics_json(items: &[CliDiagnostic]) -> String {
    let mut out = String::from("[");
    for (i, d) in items.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        out.push_str("{\"severity\":");
        out.push_str(&json_escape(d.severity));
        out.push_str(",\"code\":");
        out.push_str(&json_escape(&d.code));
        out.push_str(",\"message\":");
        out.push_str(&json_escape(&d.message));
        out.push_str(",\"span\":{\"line\":");
        out.push_str(&d.line.to_string());
        out.push_str(",\"column\":");
        out.push_str(&d.column.to_string());
        out.push_str(",\"length\":");
        out.push_str(&d.length.to_string());
        out.push_str("},\"notes\":[");
        for (j, note) in d.notes.iter().enumerate() {
            if j > 0 {
                out.push(',');
            }
            out.push_str(&json_escape(note));
        }
        out.push_str("],\"fixes\":[");
        for (j, (title, replacement)) in d.fixes.iter().enumerate() {
            if j > 0 {
                out.push(',');
            }
            out.push_str("{\"title\":");
            out.push_str(&json_escape(title));
            out.push_str(",\"replacement\":");
            out.push_str(&json_escape(replacement));
            out.push('}');
        }
        out.push_str("]}");
    }
    out.push(']');
    out
}

/// Extracts `--diagnostics=json` / `--diagnostics json` from the argument
/// list, leaving the original arguments untouched for the legacy parser.
fn extract_diagnostics(
    args: &[String],
) -> Result<(Vec<String>, Option<DiagnosticsFormat>), String> {
    let mut out = Vec::with_capacity(args.len());
    let mut mode = None;
    let mut i = 0usize;
    while i < args.len() {
        let tok = &args[i];
        if tok == "--diagnostics" {
            let Some(value) = args.get(i + 1) else {
                return Err("Invalid value for --diagnostics: (missing)".to_string());
            };
            if value != "json" {
                return Err(format!("Invalid value for --diagnostics: {value}"));
            }
            mode = Some(DiagnosticsFormat::Json);
            i += 2;
            continue;
        }
        if let Some(value) = tok.strip_prefix("--diagnostics=") {
            if value != "json" {
                return Err(format!("Invalid value for --diagnostics: {value}"));
            }
            mode = Some(DiagnosticsFormat::Json);
            i += 1;
            continue;
        }
        out.push(tok.clone());
        i += 1;
    }
    Ok((out, mode))
}

/// Extracts a 1-based line number from HGS/CLI error text (`(line N)` or
/// `; line N`).
fn extract_line_number(msg: &str) -> Option<u32> {
    if let Some(pos) = msg.rfind("(line ") {
        let rest = &msg[pos + 6..];
        if let Some(end) = rest.find(')')
            && let Ok(n) = rest[..end].trim().parse::<u32>()
        {
            return Some(n);
        }
    }
    if let Some(pos) = msg.rfind("; line ") {
        let rest = &msg[pos + 7..];
        let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
        if let Ok(n) = digits.parse::<u32>() {
            return Some(n);
        }
    }
    None
}

fn cli_error_diagnostics(e: &CliError) -> Vec<CliDiagnostic> {
    let (message, notes) = match &e.cause {
        Some(cause) => (cause.clone(), vec![e.msg.clone()]),
        None => (e.msg.clone(), Vec::new()),
    };
    let line = extract_line_number(&message)
        .or_else(|| e.cause.as_deref().and_then(extract_line_number))
        .unwrap_or(1);
    vec![CliDiagnostic {
        severity: "error",
        code: format!("CLI{}", e.code),
        message,
        line,
        column: 1,
        length: 1,
        notes,
        fixes: Vec::new(),
    }]
}

fn test_outcome_diagnostics(outcomes: &[TestOutcome], no_test_cases: bool) -> Vec<CliDiagnostic> {
    if no_test_cases {
        return vec![CliDiagnostic {
            severity: "error",
            code: "CLI-TEST-NO-CASES".to_string(),
            message: "no test cases given".to_string(),
            line: 1,
            column: 1,
            length: 1,
            notes: Vec::new(),
            fixes: Vec::new(),
        }];
    }
    outcomes
        .iter()
        .filter(|o| !matches!(o.status, TestStatus::Passed))
        .map(|o| {
            let message = o
                .message
                .clone()
                .unwrap_or_else(|| o.text.trim().to_string());
            let line = extract_line_number(&message).unwrap_or(1);
            CliDiagnostic {
                severity: "error",
                code: format!("CLI-TEST-{}", o.status.as_str().to_ascii_uppercase()),
                message,
                line,
                column: 1,
                length: 1,
                notes: vec![format!("test: {}", o.label)],
                fixes: Vec::new(),
            }
        })
        .collect()
}

fn arg_description(lang: Lang, cmd: &str, arg: &str) -> String {
    lang.get(&format!("cli_help_{cmd}_{arg}")).to_string()
}

fn command_help(lang: Lang, cmd: &str) -> String {
    lang.get(&format!("cli_help_{cmd}")).to_string()
}

/// Port of `BasicCommand.printString`: word wrap at column 70, newlines
/// become spaces, repeated spaces collapse.
fn write_wrapped(out: &mut String, wrap_prefix: &str, message: &str) {
    let mut last_was_space = false;
    let mut col = wrap_prefix.chars().count();
    for ch in message.chars() {
        let c = if ch == '\n' { ' ' } else { ch };
        if c != ' ' || !last_was_space {
            if c == ' ' {
                if col > 70 {
                    out.push('\n');
                    out.push_str(wrap_prefix);
                    col = wrap_prefix.chars().count();
                } else {
                    out.push(c);
                    col += 1;
                }
            } else {
                out.push(c);
                col += 1;
            }
        }
        last_was_space = c == ' ';
    }
    out.push('\n');
}

impl Cli {
    pub fn new() -> Self {
        Self::with_lang(Lang::En)
    }

    pub fn with_lang(lang: Lang) -> Self {
        let test = Command::new(
            "test",
            vec![
                ArgState::new("circ", false, Kind::Str),
                ArgState::new("tests", true, Kind::Str),
                ArgState::new("allowMissingInputs", true, Kind::Bool),
                ArgState::new("verbose", true, Kind::Bool),
            ],
        );
        let mut svg_args = vec![
            ArgState::new("dig", false, Kind::Str),
            ArgState::new("svg", true, Kind::Str),
            ArgState::new("ieee", true, Kind::Bool),
        ];
        for name in [
            "LaTeX",
            "pinsInMathMode",
            "hideTest",
            "noShapeFilling",
            "smallIO",
            "noPinMarker",
            "thinnerLines",
            "highContrast",
            "monochrome",
        ] {
            svg_args.push(ArgState::new(name, true, Kind::Bool));
        }
        let svg = Command::new("svg", svg_args);
        let stats = Command::new(
            "stats",
            vec![
                ArgState::new("dig", false, Kind::Str),
                ArgState::new("csv", true, Kind::Str),
            ],
        );
        let run = Command::new("run", vec![ArgState::new("dig", false, Kind::Str)]);
        Cli {
            commands: vec![test, svg, stats, run],
            lang,
        }
    }

    fn print_command_description(&self, out: &mut String, cmd: &Command, prefix: &str) {
        let mut sb = String::new();
        sb.push_str(cmd.name);
        for a in &cmd.args {
            sb.push(' ');
            sb.push_str(&a.placeholder());
        }
        sb.push(':');
        out.push_str(prefix);
        let hdr_prefix = format!("{prefix}      ");
        write_wrapped(out, &hdr_prefix, &sb);

        let prefix2 = format!("{prefix}  ");
        let help_prefix = format!("{prefix2}  ");
        out.push_str(&help_prefix);
        write_wrapped(out, &help_prefix, &command_help(self.lang, cmd.name));
        out.push_str(&prefix2);
        out.push_str(self.lang.get("cli_options"));
        out.push('\n');
        for a in &cmd.args {
            out.push_str(&prefix2);
            out.push_str("  ");
            out.push_str(&a.to_def_string());
            out.push('\n');
            let desc_prefix = format!("{prefix2}    ");
            out.push_str(&desc_prefix);
            write_wrapped(
                out,
                &desc_prefix,
                &arg_description(self.lang, cmd.name, a.name),
            );
        }
    }

    fn print_root_description(&self, out: &mut String) {
        out.push_str(ROOT_NAME);
        out.push('\n');
        for cmd in &self.commands {
            self.print_command_description(out, cmd, "  ");
        }
    }

    fn parse_command_args(lang: Lang, cmd: &mut Command, args: &[String]) -> Result<(), CliError> {
        let mut non_optional = 0usize;
        let mut i = 0usize;
        while i < args.len() {
            let n = args[i].clone();
            i += 1;
            if let Some(arg_name) = n.strip_prefix('-') {
                match cmd.index_of(arg_name) {
                    None => {
                        return Err(CliError::new(
                            lang.format("cli_noArgument_N_available", &[arg_name]),
                            104,
                        ));
                    }
                    Some(ai) => {
                        if cmd.args[ai].is_bool() {
                            cmd.args[ai].bval = !cmd.args[ai].bval;
                            cmd.args[ai].set = true;
                        } else {
                            if i >= args.len() {
                                return Err(CliError::new(
                                    lang.get("cli_notEnoughArgumentsGiven"),
                                    100,
                                ));
                            }
                            let val = args[i].clone();
                            i += 1;
                            cmd.args[ai].set_string(&val);
                        }
                    }
                }
            } else {
                while non_optional < cmd.args.len() && cmd.args[non_optional].optional {
                    non_optional += 1;
                }
                if non_optional == cmd.args.len() {
                    return Err(CliError::new(lang.get("cli_toMuchArguments"), 105));
                }
                cmd.args[non_optional].set_string(&n);
                non_optional += 1;
            }
        }
        for a in &cmd.args {
            if !a.optional && !a.set {
                return Err(CliError::new(
                    lang.format("cli_nonOptionalArgumentMissing_N", &[&a.placeholder()]),
                    105,
                ));
            }
        }
        Ok(())
    }
}

impl Default for Cli {
    fn default() -> Self {
        Self::new()
    }
}

/// Runs the CLI with the arguments after the `CLI` keyword.
/// Returns `(exit_code, stdout_text)`.
pub fn run_cli(args: &[String]) -> (i32, String) {
    let env_lang = std::env::var("DIGITAL_LANG").ok();
    run_cli_with_env(args, env_lang.as_deref())
}

/// Like [`run_cli`], with an explicit `DIGITAL_LANG` value (used by tests).
pub fn run_cli_with_env(args: &[String], env_lang: Option<&str>) -> (i32, String) {
    let mut out = String::new();
    let (args, diagnostics) = match extract_diagnostics(args) {
        Ok(v) => v,
        Err(msg) => {
            let lang = env_lang.and_then(Lang::from_code).unwrap_or(Lang::En);
            let cli = Cli::with_lang(lang);
            out.push_str(&msg);
            out.push('\n');
            out.push('\n');
            cli.print_root_description(&mut out);
            return (200, out);
        }
    };
    let (clean_args, ext) = match test_runner::extract_extensions(&args) {
        Ok(v) => v,
        Err(_) => {
            let lang = env_lang.and_then(Lang::from_code).unwrap_or(Lang::En);
            let cli = Cli::with_lang(lang);
            if diagnostics == Some(DiagnosticsFormat::Json) {
                let diag = CliDiagnostic {
                    severity: "error",
                    code: "CLI100".to_string(),
                    message: lang.get("cli_notEnoughArgumentsGiven").to_string(),
                    line: 1,
                    column: 1,
                    length: 1,
                    notes: Vec::new(),
                    fixes: Vec::new(),
                };
                out.push_str(&diagnostics_json(&[diag]));
                out.push('\n');
                return (100, out);
            }
            out.push_str(lang.get("cli_notEnoughArgumentsGiven"));
            out.push('\n');
            out.push('\n');
            cli.print_root_description(&mut out);
            return (100, out);
        }
    };
    let lang = match &ext.lang {
        Some(code) => Lang::from_code(code).unwrap_or(Lang::En),
        None => env_lang.and_then(Lang::from_code).unwrap_or(Lang::En),
    };
    let mut cli = Cli::with_lang(lang);
    match run_inner(&mut cli, &clean_args, &ext, &mut out, diagnostics) {
        Ok(code) => (code, out),
        Err(e) => {
            if diagnostics == Some(DiagnosticsFormat::Json) {
                let diags = cli_error_diagnostics(&e);
                out.push_str(&diagnostics_json(&diags));
                out.push('\n');
            } else {
                out.push_str(&e.msg);
                out.push('\n');
                if let Some(c) = &e.cause {
                    out.push_str(c);
                    out.push('\n');
                }
                if !e.hide_help {
                    out.push('\n');
                    cli.print_root_description(&mut out);
                }
            }
            (e.code, out)
        }
    }
}

fn run_inner(
    cli: &mut Cli,
    args: &[String],
    ext: &Extensions,
    out: &mut String,
    diagnostics: Option<DiagnosticsFormat>,
) -> Result<i32, CliError> {
    let lang = cli.lang;
    if args.is_empty() {
        return Err(CliError::new(lang.get("cli_notEnoughArgumentsGiven"), 100));
    }
    let sub = &args[0];
    let Some(idx) = cli.commands.iter().position(|c| c.name == sub.as_str()) else {
        return Err(CliError::new(
            lang.format("cli_command_N_hasNoSubCommand_N", &[ROOT_NAME, sub]),
            101,
        ));
    };
    Cli::parse_command_args(lang, &mut cli.commands[idx], &args[1..])?;
    let cmd = std::mem::replace(
        &mut cli.commands[idx],
        Command::new("__placeholder", Vec::new()),
    );
    let res = match cmd.name {
        "test" => run_test_command(&cmd, out, ext, lang, diagnostics),
        "svg" => run_svg_command(&cmd, out, lang),
        "stats" => run_stats_command(&cmd, out, lang),
        "run" => run_run_command(&cmd, out, lang),
        name => Err(CliError::with_cause(
            format!("The sub-command \"{name}\" is not implemented yet."),
            "This Digital-RS build implements `CLI test`, `CLI stats` and `CLI run`.",
        )),
    };
    cli.commands[idx] = cmd;
    res
}

// ---------------------------------------------------------------------------
// `svg` command
// ---------------------------------------------------------------------------

fn svg_options_from_cmd(cmd: &Command) -> SvgOptions {
    SvgOptions {
        ieee: cmd.bool_arg("ieee"),
        latex: cmd.bool_arg("LaTeX"),
        pins_in_math_mode: cmd.bool_arg("pinsInMathMode"),
        hide_test: cmd.bool_arg("hideTest"),
        no_shape_filling: cmd.bool_arg("noShapeFilling"),
        small_io: cmd.bool_arg("smallIO"),
        no_pin_marker: cmd.bool_arg("noPinMarker"),
        thinner_lines: cmd.bool_arg("thinnerLines"),
        high_contrast: cmd.bool_arg("highContrast"),
        monochrome: cmd.bool_arg("monochrome"),
    }
}

fn localize_svg_error(lang: Lang, msg: String) -> String {
    if msg == "Circuit contains no components!" {
        lang.get("err_circuitContainsNoComponents").to_string()
    } else {
        msg
    }
}

fn run_svg_command(cmd: &Command, _out: &mut String, lang: Lang) -> Result<i32, CliError> {
    let err = |cause: String| CliError::with_cause(lang.get("cli_errorCreatingSVG"), cause);
    let path = PathBuf::from(cmd.str_arg("dig"));
    let loaded = load_circuit(&path).map_err(err)?;
    let opts = svg_options_from_cmd(cmd);
    let out_name = if cmd.args[1].set {
        PathBuf::from(cmd.str_arg("svg"))
    } else {
        PathBuf::from(format!("{}.svg", cmd.str_arg("dig")))
    };
    let svg = svg::export_svg(&loaded.data, &loaded.library, &opts, None)
        .map_err(|e| err(localize_svg_error(lang, e)))?;
    std::fs::write(&out_name, svg).map_err(|_| {
        err(lang.format("err_errorWritingFile_N", &[&out_name.display().to_string()]))
    })?;
    Ok(0)
}

// ---------------------------------------------------------------------------
// `stats` command
// ---------------------------------------------------------------------------

fn run_stats_command(cmd: &Command, out: &mut String, lang: Lang) -> Result<i32, CliError> {
    let path = PathBuf::from(cmd.str_arg("dig"));
    let err = |cause: String| CliError::with_cause(lang.get("cli_errorCreatingStats"), cause);
    let loaded = load_circuit(&path).map_err(err)?;
    let model = create_model_with_library(&loaded.data, &loaded.library)
        .map_err(|e| err(format!("{} ({})", path.display(), e.message)))?;

    // Java `Statistics`: aggregate model nodes by (name, inputs, bits, addrBits).
    // Pull-resistor rows are recorded by the builder alongside the nodes.
    let mut rows: BTreeMap<(String, u32, u32, u32), u32> = BTreeMap::new();
    for e in &model.stats_entries {
        *rows
            .entry((e.name.clone(), e.inputs, e.data_bits, e.addr_bits))
            .or_insert(0) += 1;
    }

    let mut csv = String::new();
    csv.push_str("Component,Inputs,Bits,Addr. Bits,Number\n");
    let cell = |v: u32| if v == 0 { String::new() } else { v.to_string() };
    for ((name, inputs, bits, addr), count) in rows {
        csv.push_str(&format!(
            "{name},{},{},{},{count}\n",
            cell(inputs),
            cell(bits),
            cell(addr)
        ));
    }

    if cmd.args[1].set {
        let csv_path = PathBuf::from(cmd.str_arg("csv"));
        std::fs::write(&csv_path, csv).map_err(|e| err(io_cause(&csv_path, e)))?;
    } else {
        out.push_str(&csv);
    }
    Ok(0)
}

// ---------------------------------------------------------------------------
// `run` command
// ---------------------------------------------------------------------------

fn run_run_command(cmd: &Command, _out: &mut String, lang: Lang) -> Result<i32, CliError> {
    let err = |cause: String| CliError::with_cause(lang.get("cli_errorRunningCircuit"), cause);
    let path = PathBuf::from(cmd.str_arg("dig"));
    let loaded = load_circuit(&path).map_err(err)?;
    let mut model = create_model_with_library(&loaded.data, &loaded.library)
        .map_err(|e| err(format!("{} ({})", path.display(), e.message)))?;

    let clocks = model.clocks.clone();
    if clocks.is_empty() {
        return Err(err(lang.get("cli_run_noClock").into()));
    }
    let mut active: Vec<(usize, u32, bool)> = Vec::new();
    let mut thread_runner_count = 0usize;
    for c in &clocks {
        if c.frequency > 0 {
            let freq = c.frequency.max(1);
            let delay = 500_000 / freq;
            let fast = delay < 1;
            if fast {
                thread_runner_count += 1;
            }
            active.push((c.id, freq, fast));
        }
    }
    if thread_runner_count > 1 {
        return Err(err(lang.get("err_moreThanOneFastClock").into()));
    }
    if active.is_empty() {
        return Err(err(lang.get("cli_run_noClock").into()));
    }

    if loaded.data.attributes.bool_or("preloadProgram", false) {
        let file = loaded.data.attributes.string("preloadProgramFile");
        let big_endian = loaded.data.attributes.bool_or("bigEndianSetting", false);
        preload_program_memory(&mut model, Some(&path), &file, big_endian)
            .map_err(|e| err(e.message))?;
    }

    model.init();
    if !model.is_running() {
        // Closed during init (e.g. a burn error): Java never fires STARTED, so
        // no runner starts and the process exits cleanly.
        return Ok(0);
    }

    let period_us = |freq: u32| 500_000u64 / freq.max(1) as u64;
    let start = std::time::Instant::now();
    let mut next: Vec<std::time::Instant> = active
        .iter()
        .map(|(_, freq, fast)| {
            if *fast {
                start
            } else {
                start + std::time::Duration::from_micros(period_us(*freq))
            }
        })
        .collect();

    while model.is_running() {
        let mut did_tick = false;
        for (i, (id, freq, fast)) in active.iter().enumerate() {
            let now = std::time::Instant::now();
            if *fast || now >= next[i] {
                let cur = model.signal(*id).value & 1;
                if let Err(e) = model.drive(*id, 1 - cur, 0) {
                    return Err(err(e.message));
                }
                model.do_step();
                did_tick = true;
                if !*fast {
                    next[i] += std::time::Duration::from_micros(period_us(*freq));
                }
                if !model.is_running() {
                    break;
                }
            }
        }
        if !did_tick {
            let now = std::time::Instant::now();
            let wake = next.iter().min().copied().unwrap_or(now);
            if wake > now {
                std::thread::sleep(wake - now);
            }
        }
    }
    Ok(0)
}

// ---------------------------------------------------------------------------
// `test` command
// ---------------------------------------------------------------------------

fn io_cause(path: &Path, e: std::io::Error) -> String {
    if e.kind() == std::io::ErrorKind::NotFound {
        format!(
            "{} (The system cannot find the file specified)",
            path.display()
        )
    } else {
        format!("{} ({e})", path.display())
    }
}

#[derive(Clone)]
pub(crate) struct LoadedCircuit {
    pub(crate) data: digital_formats::CircuitData,
    pub(crate) library: Library,
}

pub(crate) fn load_circuit(path: &Path) -> Result<LoadedCircuit, String> {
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
    Ok(LoadedCircuit { data, library })
}

/// Bundled element library locations: `DIGITAL_RS_LIB` (path list) and a
/// `lib/` directory next to the executable (PLAT-05).
fn bundled_library_roots() -> Vec<PathBuf> {
    let mut roots = Vec::new();
    if let Some(v) = std::env::var_os("DIGITAL_RS_LIB") {
        roots.extend(std::env::split_paths(&v));
    }
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        roots.push(dir.join("lib"));
    }
    roots
}

fn err_text(e: &TestError, label: &str) -> String {
    match e {
        TestError::Parser(m) => m.clone(),
        TestError::Runtime(_) => {
            format!("During the execution of the tests \"{label}\" an error has occurred!")
        }
    }
}

fn run_test_command(
    cmd: &Command,
    out: &mut String,
    ext: &Extensions,
    lang: Lang,
    diagnostics: Option<DiagnosticsFormat>,
) -> Result<i32, CliError> {
    let circ_path = PathBuf::from(cmd.str_arg("circ"));
    let allow_missing = cmd.bool_arg("allowMissingInputs");
    let verbose = cmd.bool_arg("verbose");
    let jobs = match &ext.jobs {
        Some(s) => match s.parse::<usize>() {
            Ok(n) if n >= 1 => n,
            _ => return Err(CliError::new(lang.format("cli_invalidJobs", &[s]), 200)),
        },
        None => std::thread::available_parallelism()
            .map(|n| n.get())
            .unwrap_or(1),
    };
    let timeout = match &ext.timeout {
        Some(s) => match s.parse::<f64>() {
            Ok(v) if v.is_finite() && v > 0.0 => Some(Duration::from_secs_f64(v)),
            _ => return Err(CliError::new(lang.format("cli_invalidTimeout", &[s]), 200)),
        },
        None => None,
    };
    let report = match &ext.report {
        Some(s) => match parse_report_spec(s) {
            Ok(r) => Some(r),
            Err(_) => return Err(CliError::new(lang.format("cli_invalidReport", &[s]), 200)),
        },
        None => None,
    };
    let start = Instant::now();
    let tests_path = if cmd.args[1].set {
        Some(PathBuf::from(cmd.str_arg("tests")))
    } else {
        None
    };

    // Directory mode (SUP-14 extension): only when an extension flag was
    // explicitly given, so the original behavior for directory arguments is
    // preserved by default.
    if circ_path.is_dir()
        && (ext.jobs.is_some() || ext.timeout.is_some() || ext.report.is_some() || ext.fail_fast)
    {
        let files = run_folder_tests(&circ_path, jobs, timeout);
        let exit_code = files
            .iter()
            .filter(|f| matches!(f.status, FolderStatus::Failed | FolderStatus::Error))
            .count() as i32;
        if let Some(spec) = &report {
            let text = match spec.format {
                ReportFormat::Json => {
                    format_folder_json_report(&circ_path, &files, start.elapsed(), exit_code)
                }
                ReportFormat::JUnit => {
                    format_folder_junit_report(&circ_path, &files, start.elapsed())
                }
            };
            match &spec.dest {
                ReportDest::Stdout => {
                    out.push_str(&text);
                    return Ok(exit_code);
                }
                ReportDest::File(p) => {
                    std::fs::write(p, text).map_err(|e| {
                        CliError::with_cause(lang.get("cli_errorExecutingTests"), io_cause(p, e))
                    })?;
                }
            }
        }
        for f in &files {
            out.push_str(&format!("{}: {}\n", f.name, f.message));
        }
        if exit_code > 0 {
            return Err(CliError::new(lang.get("cli_thereAreTestFailures"), exit_code).hide());
        }
        return Ok(0);
    }

    let loaded = load_circuit(&circ_path)
        .map_err(|cause| CliError::with_cause(lang.get("cli_errorExecutingTests"), cause))?;
    let test_cases = if let Some(tests_path) = &tests_path {
        let tests_loaded = load_circuit(tests_path)
            .map_err(|cause| CliError::with_cause(lang.get("cli_errorExecutingTests"), cause))?;
        tests_loaded.data.test_cases()
    } else {
        loaded.data.test_cases()
    };

    let no_test_cases = test_cases.is_empty();
    let outcomes = if no_test_cases {
        Vec::new()
    } else {
        run_test_cases(
            &loaded,
            &test_cases,
            allow_missing,
            verbose,
            jobs,
            timeout,
            ext.fail_fast,
        )
    };
    let error_count: i32 = if no_test_cases {
        1
    } else {
        outcomes.iter().map(|o| o.error_count).sum()
    };
    let duration = start.elapsed();
    let tests_file_str = tests_path.as_ref().map(|p| p.to_string_lossy().to_string());

    if diagnostics == Some(DiagnosticsFormat::Json) {
        // `--diagnostics=json` replaces the human-readable test output with a
        // JSON diagnostic array (exit code stays the failure count). A
        // `--report` targeting a file is still written; stdout reports are
        // superseded by the JSON diagnostics.
        if let Some(spec) = &report
            && let ReportDest::File(p) = &spec.dest
        {
            let text = match spec.format {
                ReportFormat::Json => format_json_report(
                    &circ_path.to_string_lossy(),
                    tests_file_str.as_deref(),
                    &outcomes,
                    duration,
                    error_count,
                    no_test_cases,
                ),
                ReportFormat::JUnit => format_junit_report(
                    &circ_path.to_string_lossy(),
                    &outcomes,
                    duration,
                    no_test_cases,
                ),
            };
            std::fs::write(p, text).map_err(|e| {
                CliError::with_cause(lang.get("cli_errorExecutingTests"), io_cause(p, e))
            })?;
        }
        let diags = test_outcome_diagnostics(&outcomes, no_test_cases);
        out.push_str(&diagnostics_json(&diags));
        out.push('\n');
        return Ok(error_count);
    }

    if let Some(spec) = &report {
        let text = match spec.format {
            ReportFormat::Json => format_json_report(
                &circ_path.to_string_lossy(),
                tests_file_str.as_deref(),
                &outcomes,
                duration,
                error_count,
                no_test_cases,
            ),
            ReportFormat::JUnit => format_junit_report(
                &circ_path.to_string_lossy(),
                &outcomes,
                duration,
                no_test_cases,
            ),
        };
        match &spec.dest {
            ReportDest::Stdout => {
                out.push_str(&text);
                return Ok(error_count);
            }
            ReportDest::File(p) => {
                std::fs::write(p, text).map_err(|e| {
                    CliError::with_cause(lang.get("cli_errorExecutingTests"), io_cause(p, e))
                })?;
            }
        }
    }

    if no_test_cases {
        out.push_str("no test cases given\n");
    } else {
        for o in &outcomes {
            out.push_str(&o.text);
        }
    }
    if error_count > 0 {
        Err(CliError::new(lang.get("cli_thereAreTestFailures"), error_count).hide())
    } else {
        Ok(0)
    }
}

/// Runs one test case and returns its outcome (text, status, error count).
pub(crate) fn run_one_test(
    label: &str,
    tc: &digital_formats::TestCaseElement,
    loaded: &LoadedCircuit,
    allow_missing: bool,
    verbose: bool,
) -> TestOutcome {
    let start = Instant::now();
    let parsed = match parse_test(&tc.test_data) {
        Ok(p) => p,
        Err(_) => {
            let msg = "Error parsing the test data.".to_string();
            return TestOutcome::error(
                label,
                format!("{label}: {msg}\n"),
                1,
                msg,
                None,
                None,
                0,
                start.elapsed(),
            );
        }
    };
    // Java `Testcase.hasGenericCode()`: non-empty `generic` attribute (no trim).
    let tc_generic = tc.generic.as_deref().filter(|s| !s.is_empty());
    let model = match create_model_with_testcase_generic(&loaded.data, &loaded.library, tc_generic)
    {
        Ok(m) => m,
        Err(CoreError { message }) => {
            return TestOutcome::error(
                label,
                format!("{label}: {message}\n"),
                1,
                message,
                None,
                None,
                0,
                start.elapsed(),
            );
        }
    };
    let tr = match run_test(label, &parsed, model, allow_missing, None) {
        Ok(tr) => tr,
        Err(e) => {
            let msg = err_text(&e, label);
            return TestOutcome::error(
                label,
                format!("{label}: {msg}\n"),
                1,
                msg,
                None,
                None,
                0,
                start.elapsed(),
            );
        }
    };
    let rows_tested = tr.passed_count() + tr.failed_count();
    if tr.all_passed() {
        return TestOutcome::passed(label, tr.passed_count(), start.elapsed());
    }
    let mut msg = format!("{label}: failed");
    if tr.error_occurred {
        msg.push_str(" due to an error");
    } else {
        msg.push_str(&format!(" ({}%)", tr.failed_percent()));
    }
    let mut text = format!("{msg}\n");
    let mut value_table = None;
    if verbose {
        // println(table): ValueTable Display already ends with '\n'
        let vt = format!("{}\n", tr.value_table());
        text.push_str(&vt);
        value_table = Some(vt);
    }
    let failed_percent = if tr.error_occurred {
        None
    } else {
        Some(tr.failed_percent())
    };
    // ErrorDetector.check(): throws the recorded model error
    if let Some(err) = &tr.error {
        text.push_str(&format!("{label}: {}\n", err.message));
        return TestOutcome::error(
            label,
            text,
            2,
            err.message.clone(),
            failed_percent,
            value_table,
            rows_tested,
            start.elapsed(),
        );
    }
    if tr.error_occurred {
        TestOutcome::error(
            label,
            text,
            1,
            "failed due to an error".to_string(),
            None,
            value_table,
            rows_tested,
            start.elapsed(),
        )
    } else {
        TestOutcome::failed(
            label,
            text,
            msg,
            failed_percent,
            value_table,
            rows_tested,
            start.elapsed(),
        )
    }
}

// ---------------------------------------------------------------------------
// Public export helpers (FILE-08/09/11)
// ---------------------------------------------------------------------------

/// Writes the SVG rendering of `data` to `out_path` (same pipeline as `CLI svg`).
pub fn export_svg_file(
    data: &digital_formats::CircuitData,
    library: &Library,
    opts: &SvgOptions,
    out_path: &Path,
) -> Result<(), String> {
    let svg = svg::export_svg(data, library, opts, None)?;
    std::fs::write(out_path, svg).map_err(|_| format!("Error writing file {}.", out_path.display()))
}

/// Renders `data` to PNG bytes at `scale` (1.0 = small, 2.0 = large).
pub fn export_png(
    data: &digital_formats::CircuitData,
    library: &Library,
    opts: &SvgOptions,
    scale: f32,
) -> Result<Vec<u8>, String> {
    let (svg, _, _) = svg::export_svg_png(data, library, opts, None)?;
    digital_formats::render_svg_to_png(&svg, scale).map_err(|e| e.message)
}

/// Writes the PNG rendering of `data` to `out_path`.
pub fn export_png_file(
    data: &digital_formats::CircuitData,
    library: &Library,
    opts: &SvgOptions,
    scale: f32,
    out_path: &Path,
) -> Result<(), String> {
    let bytes = export_png(data, library, opts, scale)?;
    std::fs::write(out_path, bytes)
        .map_err(|_| format!("Error writing file {}.", out_path.display()))
}

/// Renders `data` to a GIF at `scale` (one frame for a static circuit).
pub fn export_gif_file(
    data: &digital_formats::CircuitData,
    library: &Library,
    opts: &SvgOptions,
    scale: f32,
    out_path: &Path,
) -> Result<(), String> {
    let svg = svg::export_svg(data, library, opts, None)?;
    digital_formats::write_svg_frames_gif(
        out_path,
        &[svg],
        scale,
        digital_formats::DEFAULT_GIF_DELAY_MS,
        true,
    )
    .map_err(|e| e.message)
}

/// Packs `circuit_path`, its subcircuits and external files into a ZIP file.
pub fn export_zip_file(
    circuit_path: &Path,
    library: &Library,
    out_path: &Path,
) -> Result<(), String> {
    digital_formats::export_zip_to_file(circuit_path, library, out_path).map_err(|e| e.message)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(args: &[&str]) -> (i32, String) {
        let v: Vec<String> = args.iter().map(|s| s.to_string()).collect();
        run_cli_with_env(&v, None)
    }

    #[test]
    fn no_args_is_100_with_help() {
        let (code, out) = run(&[]);
        assert_eq!(code, 100);
        assert!(out.starts_with("There are not enough arguments.\n\n"));
        assert!(out.contains("digital-rs CLI\n"));
        assert!(out.contains(
            "  test -circ [String] [-tests [String]] [-allowMissingInputs] [-verbose]:\n"
        ));
    }

    #[test]
    fn unknown_command_is_101() {
        let (code, out) = run(&["bogus"]);
        assert_eq!(code, 101);
        assert!(out.starts_with("The command digital-rs CLI has no sub-command bogus.\n"));
    }

    #[test]
    fn unknown_option_is_104_and_help_shows_current_values() {
        let (code, out) = run(&["test", "-circ", "a.dig", "-verbose", "-bogus"]);
        assert_eq!(code, 104);
        assert!(out.starts_with("The argument bogus is not defined.\n"));
        // help reflects the already-parsed values
        assert!(out.contains("-circ [String(def: a.dig)]"), "{out}");
        assert!(out.contains("[-verbose(def: true)]"), "{out}");
    }

    #[test]
    fn missing_value_is_100() {
        let (code, _) = run(&["test", "-circ"]);
        assert_eq!(code, 100);
    }

    #[test]
    fn missing_required_is_105() {
        let (code, out) = run(&["test", "-verbose"]);
        assert_eq!(code, 105);
        assert!(out.starts_with("The non-optional argument -circ [String] is missing.\n"));
    }

    #[test]
    fn positional_overwrite_quirk() {
        // test -circ a.dig -verbose maybe -> circ becomes "maybe"
        let (code, out) = run(&[
            "test",
            "-circ",
            "does_not_exist_a.dig",
            "-verbose",
            "maybe.dig",
        ]);
        assert_eq!(code, 200);
        assert!(out.starts_with("An error has occurred during the execution of the tests.\nmaybe.dig (The system cannot find the file specified)\n\n"), "{out}");
    }

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "digital_rs_cli_diag_{tag}_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn diagnostics_json_missing_file_schema() {
        let (code, out) = run(&[
            "test",
            "-circ",
            "does_not_exist_diag.dig",
            "--diagnostics=json",
        ]);
        assert_eq!(code, 200, "{out}");
        assert_eq!(
            out,
            "[{\"severity\":\"error\",\"code\":\"CLI200\",\"message\":\"does_not_exist_diag.dig (The system cannot find the file specified)\",\"span\":{\"line\":1,\"column\":1,\"length\":1},\"notes\":[\"An error has occurred during the execution of the tests.\"],\"fixes\":[]}]\n"
        );
        // The default output is unchanged without the switch.
        let (code2, out2) = run(&["test", "-circ", "does_not_exist_diag.dig"]);
        assert_eq!(code2, 200);
        assert!(out2.starts_with(
            "An error has occurred during the execution of the tests.\ndoes_not_exist_diag.dig (The system cannot find the file specified)\n\n"
        ));
    }

    #[test]
    fn diagnostics_json_no_test_cases() {
        let dir = temp_dir("notests");
        let path = dir.join("empty.dig");
        std::fs::write(
            &path,
            "<circuit><version>1</version><attributes/><visualElements/><wires/></circuit>",
        )
        .unwrap();
        let p = path.to_string_lossy().to_string();
        let (code, out) = run(&["test", "-circ", &p, "--diagnostics=json"]);
        assert_eq!(code, 1, "{out}");
        assert_eq!(
            out,
            "[{\"severity\":\"error\",\"code\":\"CLI-TEST-NO-CASES\",\"message\":\"no test cases given\",\"span\":{\"line\":1,\"column\":1,\"length\":1},\"notes\":[],\"fixes\":[]}]\n"
        );
        let (code2, out2) = run(&["test", "-circ", &p]);
        assert_eq!(code2, 1);
        assert_eq!(out2, "no test cases given\nTests have failed.\n");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn diagnostics_json_invalid_value() {
        let (code, out) = run(&["test", "-circ", "x.dig", "--diagnostics=xml"]);
        assert_eq!(code, 200);
        assert!(
            out.starts_with("Invalid value for --diagnostics: xml\n\n"),
            "{out}"
        );
        let (code, out) = run(&["test", "-circ", "x.dig", "--diagnostics"]);
        assert_eq!(code, 200);
        assert!(
            out.starts_with("Invalid value for --diagnostics: (missing)\n\n"),
            "{out}"
        );
    }

    #[test]
    fn diagnostics_json_extracts_hgs_line_from_generic_error() {
        let dir = temp_dir("hgs");
        let path = dir.join("bad_generic.dig");
        let xml = r#"<?xml version="1.0" encoding="utf-8"?>
<circuit>
  <version>1</version>
  <attributes>
    <entry><string>isGeneric</string><bool>true</bool></entry>
  </attributes>
  <visualElements>
    <visualElement>
      <elementName>Testcase</elementName>
      <elementAttributes>
        <entry><string>Label</string><string>BadGeneric</string></entry>
        <entry><string>generic</string><string>a := 1;
b := ;</string></entry>
        <entry><string>Testdata</string><testData><dataString>A Y
0 0
</dataString></testData></entry>
      </elementAttributes>
      <pos x="0" y="0"/>
    </visualElement>
  </visualElements>
  <wires/>
</circuit>"#;
        std::fs::write(&path, xml).unwrap();
        let p = path.to_string_lossy().to_string();
        let (code, out) = run(&["test", "-circ", &p, "--diagnostics=json"]);
        assert_eq!(code, 1, "{out}");
        assert!(out.starts_with('['), "{out}");
        assert!(out.contains("\"code\":\"CLI-TEST-ERROR\""), "{out}");
        assert!(out.contains("\"line\":2"), "{out}");
        assert!(out.contains("unexpected Token: SEMICOLON"), "{out}");
        assert!(out.contains("\"notes\":[\"test: BadGeneric\"]"), "{out}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn extract_line_number_handles_both_suffixes() {
        assert_eq!(extract_line_number("foo (line 7)"), Some(7));
        assert_eq!(
            extract_line_number("Variable not found: z; line 12"),
            Some(12)
        );
        assert_eq!(extract_line_number("no line here"), None);
        let err = CliError::with_cause("outer", "bad code (line 9)");
        let diags = cli_error_diagnostics(&err);
        assert_eq!(diags.len(), 1);
        assert_eq!(diags[0].line, 9);
        assert_eq!(diags[0].notes, vec!["outer".to_string()]);
    }
}
