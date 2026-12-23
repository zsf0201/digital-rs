//! Headless CLI: port of `de.neemann.digital.cli.*` argument handling.
//!
//! `run_cli` mirrors the Java `Muxer`/`BasicCommand` behaviour, including
//! the documented quirks (all messages on stdout, boolean switches toggle,
//! positional args overwrite earlier named values, help shows current
//! default values). The returned `String` is the complete stdout text.

use digital_components::create_model_with_testcase_generic;
use digital_core::model::CoreError;
use digital_core::testing_executor::run_test;
use digital_core::testing_parser::{TestError, parse_test};
use digital_formats::Library;
use digital_formats::dig::DigFile;
use std::path::{Path, PathBuf};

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
}

fn arg_description(cmd: &str, arg: &str) -> String {
    let s = match (cmd, arg) {
        ("test", "circ") => "Name of the file to be tested.",
        ("test", "tests") => "Name of a file with test cases.",
        ("test", "allowMissingInputs") => {
            "Allows the lack of inputs in the circuit which are\n        defined in the test case. This can be useful if there are several possible solutions which may\n        depend on different inputs.\n    "
        }
        ("test", "verbose") => "If set, the value table is output in case of an error.",
        ("svg", "dig") => "The file name of the circuit.",
        ("svg", "svg") => "The name of the SVG file to be written.",
        ("svg", "ieee") => "Use the IEEE symbols.",
        ("svg", "LaTeX") => {
            "Text is inserted in LaTeX notation. Inkscape is required for further processing."
        }
        ("svg", "pinsInMathMode") => {
            "For pin labels, use math mode even if no indexes are contained."
        }
        ("svg", "hideTest") => "The test cases are not exported.",
        ("svg", "noShapeFilling") => "Polygons are not filled.",
        ("svg", "smallIO") => "Inputs and outputs are represented as small circles.",
        ("svg", "noPinMarker") => "The blue and red pin markers on the symbols are omitted.",
        ("svg", "thinnerLines") => "If set, the lines are drawn slightly thinner.",
        ("svg", "highContrast") => "The wires and the text of the pins are displayed in black.",
        ("svg", "monochrome") => "Only gray colors are used.",
        ("stats", "dig") => "File name of the circuit.",
        ("stats", "csv") => {
            "Name of the CSV file to be created.\n        If this option is missing, the table is written to stdout.\n    "
        }
        ("run", "dig") => "File name of the circuit.",
        _ => "",
    };
    s.to_string()
}

fn command_help(cmd: &str) -> &'static str {
    match cmd {
        "test" => {
            "The first file name specifies the circuit to be tested.\n        If a second file name is specified, the test cases are executed from this file.\n        If no second file name is specified, the tests are executed from the first file.\n    "
        }
        "svg" => "Can be used to create an SVG file from a circuit.",
        "stats" => {
            "Creates a CSV file which contains the circuit statistics.\n        All components used are listed in the CSV file.\n    "
        }
        "run" => "Runs a circuit headless.",
        _ => "",
    }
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
        }
    }

    fn print_command_description(out: &mut String, cmd: &Command, prefix: &str) {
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
        write_wrapped(out, &help_prefix, command_help(cmd.name));
        out.push_str(&prefix2);
        out.push_str("Options:\n");
        for a in &cmd.args {
            out.push_str(&prefix2);
            out.push_str("  ");
            out.push_str(&a.to_def_string());
            out.push('\n');
            let desc_prefix = format!("{prefix2}    ");
            out.push_str(&desc_prefix);
            write_wrapped(out, &desc_prefix, &arg_description(cmd.name, a.name));
        }
    }

    fn print_root_description(&self, out: &mut String) {
        out.push_str(ROOT_NAME);
        out.push('\n');
        for cmd in &self.commands {
            Self::print_command_description(out, cmd, "  ");
        }
    }

    fn parse_command_args(cmd: &mut Command, args: &[String]) -> Result<(), CliError> {
        let mut non_optional = 0usize;
        let mut i = 0usize;
        while i < args.len() {
            let n = args[i].clone();
            i += 1;
            if let Some(arg_name) = n.strip_prefix('-') {
                match cmd.index_of(arg_name) {
                    None => {
                        return Err(CliError::new(
                            format!("The argument {arg_name} is not defined."),
                            104,
                        ));
                    }
                    Some(ai) => {
                        if cmd.args[ai].is_bool() {
                            cmd.args[ai].bval = !cmd.args[ai].bval;
                            cmd.args[ai].set = true;
                        } else {
                            if i >= args.len() {
                                return Err(CliError::new("There are not enough arguments.", 100));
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
                    return Err(CliError::new("There are too many arguments.", 105));
                }
                cmd.args[non_optional].set_string(&n);
                non_optional += 1;
            }
        }
        for a in &cmd.args {
            if !a.optional && !a.set {
                return Err(CliError::new(
                    format!("The non-optional argument {} is missing.", a.placeholder()),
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
    let mut cli = Cli::new();
    let mut out = String::new();
    match run_inner(&mut cli, args, &mut out) {
        Ok(code) => (code, out),
        Err(e) => {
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
            (e.code, out)
        }
    }
}

fn run_inner(cli: &mut Cli, args: &[String], out: &mut String) -> Result<i32, CliError> {
    if args.is_empty() {
        return Err(CliError::new("There are not enough arguments.", 100));
    }
    let sub = &args[0];
    let Some(idx) = cli.commands.iter().position(|c| c.name == sub.as_str()) else {
        return Err(CliError::new(
            format!("The command {ROOT_NAME} has no sub-command {sub}."),
            101,
        ));
    };
    Cli::parse_command_args(&mut cli.commands[idx], &args[1..])?;
    let cmd = std::mem::replace(
        &mut cli.commands[idx],
        Command::new("__placeholder", Vec::new()),
    );
    let res = match cmd.name {
        "test" => run_test_command(&cmd, out),
        name => Err(CliError::with_cause(
            format!("The sub-command \"{name}\" is not implemented yet."),
            "This Digital-RS build only implements `CLI test` so far.",
        )),
    };
    cli.commands[idx] = cmd;
    res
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

struct LoadedCircuit {
    data: digital_formats::CircuitData,
    library: Library,
}

fn load_circuit(path: &Path) -> Result<LoadedCircuit, String> {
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

fn run_test_command(cmd: &Command, out: &mut String) -> Result<i32, CliError> {
    let circ_path = PathBuf::from(cmd.str_arg("circ"));
    let allow_missing = cmd.bool_arg("allowMissingInputs");
    let verbose = cmd.bool_arg("verbose");

    let loaded = load_circuit(&circ_path).map_err(|cause| {
        CliError::with_cause(
            "An error has occurred during the execution of the tests.",
            cause,
        )
    })?;

    let test_cases = if cmd.args[1].set {
        let tests_path = PathBuf::from(cmd.str_arg("tests"));
        let tests_loaded = load_circuit(&tests_path).map_err(|cause| {
            CliError::with_cause(
                "An error has occurred during the execution of the tests.",
                cause,
            )
        })?;
        tests_loaded.data.test_cases()
    } else {
        loaded.data.test_cases()
    };

    let mut error_count: i32 = 0;
    if test_cases.is_empty() {
        out.push_str("no test cases given\n");
        error_count += 1;
    } else {
        for tc in &test_cases {
            let label = if tc.label.is_empty() {
                "unnamed".to_string()
            } else {
                tc.label.clone()
            };
            match run_one_test(&label, tc, &loaded, allow_missing, verbose, out) {
                Ok(extra_error) => error_count += extra_error,
                Err((msg, extra)) => {
                    out.push_str(&format!("{label}: {msg}\n"));
                    error_count += 1 + extra;
                }
            }
        }
    }
    if error_count > 0 {
        Err(CliError::new("Tests have failed.", error_count).hide())
    } else {
        Ok(0)
    }
}

/// Runs one test case. Outer Err carries the message printed as `<label>: msg`
/// (per-test catch block); the inner `i32` is an additional error count from
/// `errorDetector.check()` (the double-count seen in the oracle).
fn run_one_test(
    label: &str,
    tc: &digital_formats::TestCaseElement,
    loaded: &LoadedCircuit,
    allow_missing: bool,
    verbose: bool,
    out: &mut String,
) -> Result<i32, (String, i32)> {
    let parsed = match parse_test(&tc.test_data) {
        Ok(p) => p,
        Err(_) => return Err(("Error parsing the test data.".to_string(), 0)),
    };
    // Java `Testcase.hasGenericCode()`: non-empty `generic` attribute (no trim).
    let tc_generic = tc.generic.as_deref().filter(|s| !s.is_empty());
    let model = match create_model_with_testcase_generic(&loaded.data, &loaded.library, tc_generic)
    {
        Ok(m) => m,
        Err(CoreError { message }) => return Err((message, 0)),
    };
    let tr = match run_test(label, &parsed, model, allow_missing, None) {
        Ok(tr) => tr,
        Err(e) => return Err((err_text(&e, label), 0)),
    };
    if tr.all_passed() {
        out.push_str(&format!("{label}: passed\n"));
        Ok(0)
    } else {
        let mut msg = format!("{label}: failed");
        if tr.error_occurred {
            msg.push_str(" due to an error");
        } else {
            msg.push_str(&format!(" ({}%)", tr.failed_percent()));
        }
        out.push_str(&msg);
        out.push('\n');
        if verbose {
            // println(table): ValueTable Display already ends with '\n'
            out.push_str(&format!("{}\n", tr.value_table()));
        }
        // ErrorDetector.check(): throws the recorded model error
        if let Some(err) = &tr.error {
            return Err((err.message.clone(), 1));
        }
        Ok(1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(args: &[&str]) -> (i32, String) {
        let v: Vec<String> = args.iter().map(|s| s.to_string()).collect();
        run_cli(&v)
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
}
