//! External HDL components (`External` / `ExternalFile`) and generic external
//! processes (port of `core.extern.*`).
//!
//! The element starts an external process when the model is built and
//! exchanges signal values over stdin/stdout using the original `Digital:`
//! stdio protocol: all bits of all inputs are sent LSB first as `0`/`1`/`Z`
//! followed by a newline; the process answers with a line starting with
//! `Digital:` containing the output bits in the same order.
//!
//! Three application types are supported:
//! * `Generic`: the `Code` attribute is the command line to execute;
//! * `GHDL`: the code is wrapped into a VHDL stdio test bench and run with
//!   `ghdl -a` / `ghdl -e` / `ghdl -r`;
//! * `IVERILOG`: the code is wrapped into a Verilog stdio test bench and run
//!   with `iverilog -tvvp` / `vvp`.

use crate::pins::external_ports;
use digital_core::attrs::Attrs;
use digital_core::model::{CoreError, CoreResult, Model, Node, Signal, SignalId, WriteCtx};
use digital_formats::DigElement;
use digital_hgs::{Env, EvalError, Host, ObjRef, Value, Vm};
use std::collections::VecDeque;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::Ordering;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::sync::{Arc, Mutex, OnceLock, RwLock};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

/// Prefix of the lines exchanged with an external process.
pub const STDIO_PREFIX: &str = "Digital:";
/// Default timeout for reading one response line (Java `StdIOInterface.TIMEOUT`).
pub const DEFAULT_TIMEOUT: Duration = Duration::from_secs(5);
/// Number of console lines kept for error messages (Java `MAX_CONSOLE_LINES`).
pub const MAX_CONSOLE_LINES: usize = 30;

const VHDL_STDIO_TEMPLATE: &str = include_str!("../resources/vhdl/VHDLStdIOTemplate.tem");
const VERILOG_STDIO_TEMPLATE: &str = include_str!("../resources/verilog/VerilogStdIOTemplate.vtpl");

const GHDL_MISSING: &str = "GHDL is not installed! Set DIGITAL_RS_GHDL or add ghdl to PATH.";
const IVERILOG_MISSING: &str =
    "Icarus Verilog is not installed! Set DIGITAL_RS_IVERILOG or add iverilog to PATH.";

// ---------------------------------------------------------------------------
// Tool path configuration (GUI settings / environment)
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, Default)]
struct ToolPaths {
    ghdl: Option<PathBuf>,
    iverilog: Option<PathBuf>,
}

fn tool_paths_cell() -> &'static RwLock<ToolPaths> {
    static PATHS: OnceLock<RwLock<ToolPaths>> = OnceLock::new();
    PATHS.get_or_init(|| RwLock::new(ToolPaths::default()))
}

/// Overrides the GHDL / Icarus Verilog executable paths (GUI settings).
/// Pass `None` for a tool to fall back to environment variables and `PATH`.
pub fn set_tool_paths(ghdl: Option<PathBuf>, iverilog: Option<PathBuf>) {
    let mut paths = tool_paths_cell().write().unwrap_or_else(|e| e.into_inner());
    paths.ghdl = ghdl;
    paths.iverilog = iverilog;
}

/// Returns the currently configured tool path overrides.
pub fn tool_paths() -> (Option<PathBuf>, Option<PathBuf>) {
    let paths = tool_paths_cell().read().unwrap_or_else(|e| e.into_inner());
    (paths.ghdl.clone(), paths.iverilog.clone())
}

fn find_in_path(name: &str) -> Option<PathBuf> {
    let path_var = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path_var) {
        let cand = dir.join(name);
        if cand.is_file() {
            return Some(cand);
        }
        #[cfg(windows)]
        if !name.to_ascii_lowercase().ends_with(".exe") {
            let exe = dir.join(format!("{name}.exe"));
            if exe.is_file() {
                return Some(exe);
            }
        }
    }
    None
}

fn find_tool(env_keys: &[&str], names: &[&str], extra: &[&str]) -> Option<PathBuf> {
    for key in env_keys {
        if let Some(p) = std::env::var_os(key) {
            let p = PathBuf::from(p);
            if p.is_file() {
                return Some(p);
            }
        }
    }
    for name in names {
        let p = Path::new(name);
        if p.is_absolute() {
            if p.is_file() {
                return Some(p.to_path_buf());
            }
        } else if let Some(found) = find_in_path(name) {
            return Some(found);
        }
    }
    for e in extra {
        let p = Path::new(e);
        if p.is_file() {
            return Some(p.to_path_buf());
        }
    }
    None
}

/// Scans the WinGet package directory for a GHDL installation.
fn find_winget_ghdl() -> Option<PathBuf> {
    let local = std::env::var_os("LOCALAPPDATA")?;
    let packages = PathBuf::from(local)
        .join("Microsoft")
        .join("WinGet")
        .join("Packages");
    let entries = std::fs::read_dir(packages).ok()?;
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().to_ascii_lowercase();
        if name.starts_with("ghdl.ghdl") {
            let bin = entry.path().join("bin");
            for exe in ["ghdl.exe", "ghdl"] {
                let cand = bin.join(exe);
                if cand.is_file() {
                    return Some(cand);
                }
            }
        }
    }
    None
}

/// Locates GHDL: configured override, `DIGITAL_RS_GHDL`, `GHDL`, `PATH`,
/// WinGet packages or common install locations.
pub fn find_ghdl() -> Option<PathBuf> {
    if let Some(p) = tool_paths_cell()
        .read()
        .unwrap_or_else(|e| e.into_inner())
        .ghdl
        .clone()
    {
        return Some(p);
    }
    find_tool(
        &["DIGITAL_RS_GHDL", "GHDL"],
        &["ghdl.exe", "ghdl"],
        &[
            r"C:\Program Files\ghdl\bin\ghdl.exe",
            r"C:\msys64\ucrt64\bin\ghdl.exe",
            r"C:\msys64\mingw64\bin\ghdl.exe",
        ],
    )
    .or_else(find_winget_ghdl)
}

/// Locates Icarus Verilog: configured override, `DIGITAL_RS_IVERILOG`,
/// `IVERILOG`, `PATH` or common install locations.
pub fn find_iverilog() -> Option<PathBuf> {
    if let Some(p) = tool_paths_cell()
        .read()
        .unwrap_or_else(|e| e.into_inner())
        .iverilog
        .clone()
    {
        return Some(p);
    }
    find_tool(
        &["DIGITAL_RS_IVERILOG", "IVERILOG"],
        &["iverilog.exe", "iverilog"],
        &[
            r"E:\tools\iverilog\bin\iverilog.exe",
            r"C:\iverilog\bin\iverilog.exe",
            r"C:\Program Files\iverilog\bin\iverilog.exe",
        ],
    )
}

/// Locates `vvp`, preferring the sibling of the given `iverilog` executable.
pub fn find_vvp_for(iverilog: Option<&Path>) -> Option<PathBuf> {
    if let Some(p) = std::env::var_os("DIGITAL_RS_VVP") {
        let p = PathBuf::from(p);
        if p.is_file() {
            return Some(p);
        }
    }
    if let Some(iv) = iverilog
        && let Some(dir) = iv.parent()
    {
        for name in ["vvp.exe", "vvp"] {
            let cand = dir.join(name);
            if cand.is_file() {
                return Some(cand);
            }
        }
    }
    find_tool(
        &["DIGITAL_RS_VVP"],
        &["vvp.exe", "vvp"],
        &[
            r"E:\tools\iverilog\bin\vvp.exe",
            r"C:\iverilog\bin\vvp.exe",
            r"C:\Program Files\iverilog\bin\vvp.exe",
        ],
    )
}

/// Locates `vvp` using the detected `iverilog` installation.
pub fn find_vvp() -> Option<PathBuf> {
    find_vvp_for(find_iverilog().as_deref())
}

// ---------------------------------------------------------------------------
// StdIO protocol
// ---------------------------------------------------------------------------

/// Formats values as the bit stream sent to the external process:
/// LSB first, `0`/`1`/`Z`, terminated by a newline.
pub fn format_values(values: &[(u64, u64, u32)]) -> String {
    let mut s = String::new();
    for &(value, high_z, bits) in values {
        for i in 0..bits {
            let mask = 1u64 << i;
            if high_z & mask != 0 {
                s.push('Z');
            } else if value & mask != 0 {
                s.push('1');
            } else {
                s.push('0');
            }
        }
    }
    s.push('\n');
    s
}

/// Parses a `Digital:` line into `(value, high_z)` pairs.
pub fn parse_values(line: &str, bits: &[u32]) -> Result<Vec<(u64, u64)>, String> {
    let Some(rest) = line.strip_prefix(STDIO_PREFIX) else {
        return Err("missing Digital: prefix".to_string());
    };
    let chars: Vec<char> = rest.chars().collect();
    let mut pos = 0usize;
    let mut out = Vec::new();
    for &b in bits {
        if pos + b as usize > chars.len() {
            return Err("Not enough data received!".to_string());
        }
        let mut value = 0u64;
        let mut high_z = 0u64;
        let mut mask = 1u64;
        for _ in 0..b {
            let c = chars[pos];
            match c {
                'Z' | 'z' => high_z |= mask,
                'H' | '1' => value |= mask,
                'W' | 'X' | 'x' | 'U' | 'L' | '0' => {}
                other => {
                    return Err(format!(
                        "The received text contains an invalid character: {other}!"
                    ));
                }
            }
            mask <<= 1;
            pos += 1;
        }
        out.push((value, high_z));
    }
    Ok(out)
}

/// Console line filter applied to `console_out_no_warn` (Java
/// `GHDLProcessInterface` / `IVerilogProcessInterface`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ConsoleFilter {
    #[default]
    None,
    Ghdl,
    IVerilog,
}

impl ConsoleFilter {
    fn keep(self, line: &str) -> bool {
        match self {
            ConsoleFilter::None => true,
            ConsoleFilter::Ghdl => !line.contains("(assertion warning)"),
            ConsoleFilter::IVerilog => !line.contains(": warning:") && !line.contains(":        :"),
        }
    }
}

/// Running external process communicating through the `Digital:` stdio
/// protocol (Java `StdIOInterface`).
pub struct StdIoProcess {
    child: Child,
    stdin: ChildStdin,
    rx: Receiver<String>,
    console: Arc<Mutex<VecDeque<String>>>,
    timeout: Duration,
    filter: ConsoleFilter,
    reader: Option<JoinHandle<()>>,
    stderr_reader: Option<JoinHandle<()>>,
}

impl StdIoProcess {
    pub fn new(child: Child) -> Result<Self, String> {
        Self::with_timeout(child, DEFAULT_TIMEOUT)
    }

    pub fn with_timeout(mut child: Child, timeout: Duration) -> Result<Self, String> {
        let stdin = child
            .stdin
            .take()
            .ok_or_else(|| "could not open stdin".to_string())?;
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| "could not open stdout".to_string())?;
        let console: Arc<Mutex<VecDeque<String>>> = Arc::new(Mutex::new(VecDeque::new()));
        let (tx, rx) = mpsc::channel();
        let console_thread = console.clone();
        let reader = std::thread::spawn(move || {
            let reader = BufReader::new(stdout);
            for line in reader.lines() {
                let Ok(line) = line else { break };
                push_console(&console_thread, &line);
                if line.starts_with(STDIO_PREFIX) {
                    let _ = tx.send(line);
                }
            }
        });
        let stderr_reader = child.stderr.take().map(|stderr| {
            let console_thread = console.clone();
            std::thread::spawn(move || {
                let reader = BufReader::new(stderr);
                for line in reader.lines() {
                    let Ok(line) = line else { break };
                    push_console(&console_thread, &line);
                }
            })
        });
        Ok(Self {
            child,
            stdin,
            rx,
            console,
            timeout,
            filter: ConsoleFilter::None,
            reader: Some(reader),
            stderr_reader,
        })
    }

    pub fn set_filter(&mut self, filter: ConsoleFilter) {
        self.filter = filter;
    }

    pub fn console_out(&self) -> String {
        let c = self.console.lock().unwrap_or_else(|e| e.into_inner());
        let mut s = String::new();
        for line in c.iter() {
            s.push_str(line);
            s.push('\n');
        }
        s
    }

    pub fn console_out_no_warn(&self) -> String {
        let c = self.console.lock().unwrap_or_else(|e| e.into_inner());
        let mut s = String::new();
        for line in c.iter() {
            if self.filter.keep(line) {
                s.push_str(line);
                s.push('\n');
            }
        }
        s
    }

    pub fn write_values(&mut self, values: &[(u64, u64, u32)]) -> Result<(), String> {
        let text = format_values(values);
        self.stdin
            .write_all(text.as_bytes())
            .and_then(|_| self.stdin.flush())
            .map_err(|e| format!("Could not write to stdOut:\n{}\n{e}", self.console_out()))
    }

    pub fn read_values(&mut self, bits: &[u32]) -> Result<Vec<(u64, u64)>, String> {
        let line = match self.rx.recv_timeout(self.timeout) {
            Ok(l) => l,
            Err(RecvTimeoutError::Timeout) => {
                return Err(format!(
                    "Timeout reading data from external process!\n{}",
                    self.console_out()
                ));
            }
            Err(RecvTimeoutError::Disconnected) => {
                return Err(format!(
                    "The process has terminated unexpected!\n{}",
                    self.console_out_no_warn()
                ));
            }
        };
        parse_values(&line, bits).map_err(|e| format!("{e}\n{}", self.console_out()))
    }

    pub fn close(&mut self) -> Result<(), String> {
        let _ = self.child.kill();
        let _ = self.child.wait();
        Ok(())
    }
}

impl Drop for StdIoProcess {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        if let Some(reader) = self.reader.take() {
            let _ = reader.join();
        }
        if let Some(reader) = self.stderr_reader.take() {
            let _ = reader.join();
        }
    }
}

fn push_console(console: &Arc<Mutex<VecDeque<String>>>, line: &str) {
    let mut c = console.lock().unwrap_or_else(|e| e.into_inner());
    c.push_back(line.to_string());
    while c.len() > MAX_CONSOLE_LINES {
        c.pop_front();
    }
}

// ---------------------------------------------------------------------------
// Wrapper generation (VHDL / Verilog stdio test benches)
// ---------------------------------------------------------------------------

enum StdioObj {
    Port { name: String, bits: u32 },
}

struct StdioTemplateHost {
    objects: Vec<StdioObj>,
}

impl StdioTemplateHost {
    fn new() -> Self {
        Self {
            objects: Vec::new(),
        }
    }

    fn push_port(&mut self, name: &str, bits: u32) -> ObjRef {
        let id = self.objects.len() as u32;
        self.objects.push(StdioObj::Port {
            name: name.to_string(),
            bits,
        });
        ObjRef(id)
    }
}

impl Host for StdioTemplateHost {
    fn obj_get(&mut self, obj: ObjRef, key: &str) -> Result<Value, EvalError> {
        let kind = self
            .objects
            .get(obj.0 as usize)
            .ok_or_else(|| EvalError("invalid object reference".to_string()))?;
        match kind {
            StdioObj::Port { name, bits } => match key {
                "name" => Ok(Value::Str(name.clone())),
                "bits" => Ok(Value::Int(*bits as i64)),
                _ => Err(EvalError(format!(
                    "Value '{key}' is not available in the struct!"
                ))),
            },
        }
    }

    fn obj_set(&mut self, _obj: ObjRef, _key: &str, _value: Value) -> Result<(), EvalError> {
        Err(EvalError(
            "It's not allowed to set a value to this map!".to_string(),
        ))
    }

    fn obj_declare(&mut self, _obj: ObjRef, _key: &str, _value: Value) -> Result<(), EvalError> {
        Err(EvalError(
            "It's not allowed to set a value to this map!".to_string(),
        ))
    }

    fn call_host(&mut self, id: u32, _args: &[Value]) -> Result<Value, EvalError> {
        Err(EvalError(format!("unknown host function {id}")))
    }
}

fn eval_stdio_template(
    template: &str,
    name_var: &str,
    label: &str,
    code: &str,
    inputs: &[(String, u32)],
    outputs: &[(String, u32)],
) -> Result<String, String> {
    let mut host = StdioTemplateHost::new();
    let inp: Vec<Value> = inputs
        .iter()
        .map(|(n, b)| Value::Obj(host.push_port(n, *b)))
        .collect();
    let outp: Vec<Value> = outputs
        .iter()
        .map(|(n, b)| Value::Obj(host.push_port(n, *b)))
        .collect();
    let mut env = Env::new();
    env.set(name_var, Value::Str(label.to_string()));
    env.set("code", Value::Str(code.to_string()));
    env.set("inputs", Value::List(inp));
    env.set("outputs", Value::List(outp));
    let mut vm = Vm::new();
    vm.run_template(template, &mut env, &mut host)
        .map_err(|e| e.0)
}

/// Generates the VHDL stdio wrapper for `code` (Java
/// `ApplicationVHDLStdIO.createVHDL`).
pub fn create_vhdl_wrapper(
    label: &str,
    code: &str,
    inputs: &[(String, u32)],
    outputs: &[(String, u32)],
) -> Result<String, String> {
    eval_stdio_template(
        VHDL_STDIO_TEMPLATE,
        "entityName",
        label,
        code,
        inputs,
        outputs,
    )
}

/// Generates the Verilog stdio wrapper for `code` (Java
/// `ApplicationVerilogStdIO.createVerilog`).
pub fn create_verilog_wrapper(
    label: &str,
    code: &str,
    inputs: &[(String, u32)],
    outputs: &[(String, u32)],
) -> Result<String, String> {
    eval_stdio_template(
        VERILOG_STDIO_TEMPLATE,
        "moduleName",
        label,
        code,
        inputs,
        outputs,
    )
}

fn temp_dir(prefix: &str) -> PathBuf {
    use std::sync::atomic::AtomicU64;
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let n = COUNTER.fetch_add(1, Ordering::Relaxed);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let dir = std::env::temp_dir().join(format!("{prefix}{}_{}_{}", std::process::id(), nanos, n));
    let _ = std::fs::create_dir_all(&dir);
    dir
}

fn remove_folder(dir: &Path) {
    let _ = std::fs::remove_dir_all(dir);
}

/// Writes the VHDL stdio wrapper to a temporary directory and returns the
/// file path (Java `ApplicationVHDLStdIO.createVHDLFile`).
pub fn create_vhdl_file(
    label: &str,
    code: &str,
    inputs: &[(String, u32)],
    outputs: &[(String, u32)],
) -> Result<PathBuf, String> {
    let dir = temp_dir("digital_vhdl_");
    let file = dir.join(format!("{label}.vhdl"));
    let text = match create_vhdl_wrapper(label, code, inputs, outputs) {
        Ok(t) => t,
        Err(e) => {
            remove_folder(&dir);
            return Err(e);
        }
    };
    if let Err(e) = std::fs::write(&file, text) {
        remove_folder(&dir);
        return Err(format!("error writing {}: {e}", file.display()));
    }
    Ok(file)
}

/// Writes the Verilog stdio wrapper to a temporary directory and returns the
/// file path (Java `ApplicationVerilogStdIO.createVerilogFile`).
pub fn create_verilog_file(
    label: &str,
    code: &str,
    inputs: &[(String, u32)],
    outputs: &[(String, u32)],
) -> Result<PathBuf, String> {
    let dir = temp_dir("digital_verilog_");
    let file = dir.join(format!("{label}.v"));
    let text = match create_verilog_wrapper(label, code, inputs, outputs) {
        Ok(t) => t,
        Err(e) => {
            remove_folder(&dir);
            return Err(e);
        }
    };
    if let Err(e) = std::fs::write(&file, text) {
        remove_folder(&dir);
        return Err(format!("error writing {}: {e}", file.display()));
    }
    Ok(file)
}

// ---------------------------------------------------------------------------
// Options and process helpers
// ---------------------------------------------------------------------------

/// Splits an option string like Java `Options.addString`: whitespace separates
/// options, double quotes group them and `\t`/`\n`/`\r` escapes are decoded.
pub fn split_options(options: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut opt = String::new();
    let mut in_quote = false;
    let mut quote_count = 0;
    let chars: Vec<char> = options.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c == '"' {
            in_quote = !in_quote;
            quote_count += 1;
        }
        if c == '\\' && i + 1 < chars.len() && !in_quote {
            i += 1;
            opt.push(match chars[i] {
                't' => '\t',
                'n' => '\n',
                'r' => '\r',
                other => other,
            });
        } else if c.is_whitespace() && !in_quote {
            if !opt.is_empty() {
                push_option(&mut out, &opt, quote_count);
                quote_count = 0;
            }
            opt.clear();
        } else {
            opt.push(c);
        }
        i += 1;
    }
    if !opt.is_empty() {
        push_option(&mut out, &opt, quote_count);
    }
    out
}

fn push_option(out: &mut Vec<String>, opt: &str, quote_count: usize) {
    if quote_count == 2 && opt.starts_with('"') && opt.ends_with('"') && opt.len() >= 2 {
        out.push(opt[1..opt.len() - 1].to_string());
    } else {
        out.push(opt.to_string());
    }
}

/// Runs a process to completion and returns its combined stdout/stderr text.
/// `timeout` of `None` waits indefinitely; a timeout kills the process and
/// reports `The process "..." does not return!`.
pub fn run_process(
    dir: Option<&Path>,
    args: &[String],
    timeout: Option<Duration>,
) -> Result<String, String> {
    if args.is_empty() {
        return Err("Could not start process: no arguments".to_string());
    }
    let mut cmd = Command::new(&args[0]);
    cmd.args(&args[1..]);
    if let Some(d) = dir {
        cmd.current_dir(d);
    }
    cmd.stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = cmd
        .spawn()
        .map_err(|e| format!("Could not start process: {}: {e}", args.join(" ")))?;
    let stdout = child.stdout.take();
    let stderr = child.stderr.take();
    let out_buf = Arc::new(Mutex::new(Vec::<u8>::new()));
    let err_buf = Arc::new(Mutex::new(Vec::<u8>::new()));
    let out_thread = stdout.map(|mut s| {
        let buf = out_buf.clone();
        std::thread::spawn(move || {
            let mut data = Vec::new();
            let _ = s.read_to_end(&mut data);
            *buf.lock().unwrap_or_else(|e| e.into_inner()) = data;
        })
    });
    let err_thread = stderr.map(|mut s| {
        let buf = err_buf.clone();
        std::thread::spawn(move || {
            let mut data = Vec::new();
            let _ = s.read_to_end(&mut data);
            *buf.lock().unwrap_or_else(|e| e.into_inner()) = data;
        })
    });
    let status = match timeout {
        None => child
            .wait()
            .map_err(|e| format!("Could not wait for process: {e}"))?,
        Some(limit) => {
            let start = Instant::now();
            loop {
                match child.try_wait() {
                    Ok(Some(status)) => break status,
                    Ok(None) => {
                        if start.elapsed() >= limit {
                            let _ = child.kill();
                            let _ = child.wait();
                            if let Some(t) = out_thread {
                                let _ = t.join();
                            }
                            if let Some(t) = err_thread {
                                let _ = t.join();
                            }
                            return Err(format!(
                                "The process \"{}\" does not return!",
                                args.join(" ")
                            ));
                        }
                        std::thread::sleep(Duration::from_millis(10));
                    }
                    Err(e) => return Err(format!("Could not wait for process: {e}")),
                }
            }
        }
    };
    if let Some(t) = out_thread {
        let _ = t.join();
    }
    if let Some(t) = err_thread {
        let _ = t.join();
    }
    let mut text =
        String::from_utf8_lossy(&out_buf.lock().unwrap_or_else(|e| e.into_inner())).into_owned();
    text.push_str(&String::from_utf8_lossy(
        &err_buf.lock().unwrap_or_else(|e| e.into_inner()),
    ));
    if !status.success() {
        let code = status.code().unwrap_or(-1);
        return Err(format!(
            "The process returns the non zero value {code}: \n{text}"
        ));
    }
    Ok(text)
}

// ---------------------------------------------------------------------------
// External application configuration and process startup
// ---------------------------------------------------------------------------

/// Application type of an `External` / `ExternalFile` element (Java
/// `Application.Type`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ApplicationType {
    #[default]
    Generic,
    Ghdl,
    IVerilog,
}

impl ApplicationType {
    pub fn parse(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "ghdl" => ApplicationType::Ghdl,
            "iverilog" => ApplicationType::IVerilog,
            _ => ApplicationType::Generic,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            ApplicationType::Generic => "Generic",
            ApplicationType::Ghdl => "GHDL",
            ApplicationType::IVerilog => "IVERILOG",
        }
    }
}

fn resolve_file(root: Option<&Path>, name: &str) -> PathBuf {
    let p = Path::new(name);
    if p.is_absolute() {
        return p.to_path_buf();
    }
    if let Some(root) = root {
        let joined = root.join(p);
        if joined.exists() {
            return joined;
        }
    }
    p.to_path_buf()
}

/// Reads the HDL/application code from `Code` or `CodeFile` (Java
/// `Application.getCode`).
pub fn get_code(attrs: &Attrs, root: Option<&Path>) -> Result<String, String> {
    if let Some(v) = attrs.get("Code") {
        return Ok(v.as_text().to_string());
    }
    if let Some(v) = attrs.get("CodeFile") {
        let name = v.as_text().trim();
        if !name.is_empty() {
            let path = resolve_file(root, name);
            return std::fs::read_to_string(&path)
                .map_err(|e| format!("Error loading the HDL file {}: {e}", path.display()));
        }
    }
    Ok(String::new())
}

/// Parsed configuration of one `External` / `ExternalFile` element.
#[derive(Clone, Debug)]
pub struct ExternalConfig {
    pub label: String,
    pub code: String,
    pub inputs: Vec<(String, u32)>,
    pub outputs: Vec<(String, u32)>,
    pub app_type: ApplicationType,
    pub ghdl_options: String,
    pub iverilog_options: String,
    pub ghdl_path: Option<PathBuf>,
    pub iverilog_path: Option<PathBuf>,
    pub vvp_path: Option<PathBuf>,
}

impl ExternalConfig {
    pub fn from_attrs(attrs: &Attrs, root: Option<&Path>) -> Result<Self, String> {
        let label = attrs.label();
        let code = get_code(attrs, root)?;
        let inputs = external_ports(attrs, "externalInputs", "in");
        let outputs = external_ports(attrs, "externalOutputs", "out");
        let app_type = ApplicationType::parse(&attrs.string_or("applicationType", "Generic"));
        let ghdl_options = attrs.string_or("ghdlOptions", "--std=08 --ieee=synopsys");
        let iverilog_options = attrs.string_or("iverilogOptions", "");
        let ghdl_path = find_ghdl();
        let iverilog_path = find_iverilog();
        let vvp_path = find_vvp_for(iverilog_path.as_deref());
        Ok(Self {
            label,
            code,
            inputs,
            outputs,
            app_type,
            ghdl_options,
            iverilog_options,
            ghdl_path,
            iverilog_path,
            vvp_path,
        })
    }
}

/// A running external process plus its temporary directory and console filter.
pub struct ExternalProcess {
    process: StdIoProcess,
    temp_dir: Option<PathBuf>,
}

impl ExternalProcess {
    pub fn console_out(&self) -> String {
        self.process.console_out()
    }

    pub fn console_out_no_warn(&self) -> String {
        self.process.console_out_no_warn()
    }

    pub fn write_values(&mut self, values: &[(u64, u64, u32)]) -> Result<(), String> {
        self.process.write_values(values)
    }

    pub fn read_values(&mut self, bits: &[u32]) -> Result<Vec<(u64, u64)>, String> {
        self.process.read_values(bits)
    }

    pub fn close(&mut self) -> Result<(), String> {
        let res = self.process.close();
        if let Some(dir) = self.temp_dir.take() {
            remove_folder(&dir);
        }
        res
    }
}

impl Drop for ExternalProcess {
    fn drop(&mut self) {
        let _ = self.close();
    }
}

fn spawn_piped(
    program: &Path,
    args: &[String],
    dir: Option<&Path>,
) -> Result<Child, std::io::Error> {
    let mut cmd = Command::new(program);
    cmd.args(args);
    if let Some(d) = dir {
        cmd.current_dir(d);
    }
    cmd.stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    cmd.spawn()
}

fn start_generic(code: &str) -> Result<ExternalProcess, String> {
    let mut args: Vec<&str> = code.split(' ').collect();
    while args.last() == Some(&"") {
        args.pop();
    }
    if args.is_empty() || args[0].is_empty() {
        return Err("Could not start process: empty command line".to_string());
    }
    let child = Command::new(args[0])
        .args(&args[1..])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("Could not start process: {}: {e}", args.join(" ")))?;
    let process = StdIoProcess::new(child)?;
    Ok(ExternalProcess {
        process,
        temp_dir: None,
    })
}

fn start_ghdl(config: &ExternalConfig) -> Result<ExternalProcess, String> {
    let ghdl = config
        .ghdl_path
        .clone()
        .or_else(find_ghdl)
        .ok_or_else(|| GHDL_MISSING.to_string())?;
    let file = create_vhdl_file(&config.label, &config.code, &config.inputs, &config.outputs)?;
    let dir = file
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_else(|| PathBuf::from("."));
    let file_name = file
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_default();
    let opts = split_options(&config.ghdl_options);
    let ghdl_str = ghdl.display().to_string();

    let mut analyze = vec![ghdl_str.clone(), "-a".to_string()];
    analyze.extend(opts.iter().cloned());
    analyze.push(file_name);
    if let Err(e) = run_process(Some(&dir), &analyze, None) {
        remove_folder(&dir);
        if e.contains("Could not start process") {
            return Err(GHDL_MISSING.to_string());
        }
        return Err(e);
    }

    let mut elaborate = vec![ghdl_str.clone(), "-e".to_string()];
    elaborate.extend(opts.iter().cloned());
    elaborate.push("stdIOInterface".to_string());
    if let Err(e) = run_process(Some(&dir), &elaborate, None) {
        remove_folder(&dir);
        if e.contains("Could not start process") {
            return Err(GHDL_MISSING.to_string());
        }
        return Err(e);
    }

    let mut run_args: Vec<String> = vec!["-r".to_string()];
    run_args.extend(opts.iter().cloned());
    run_args.push("stdIOInterface".to_string());
    run_args.push("--unbuffered".to_string());
    let child = match spawn_piped(&ghdl, &run_args, Some(&dir)) {
        Ok(c) => c,
        Err(e) => {
            remove_folder(&dir);
            return Err(format!("{GHDL_MISSING} {e}"));
        }
    };
    let mut process = StdIoProcess::new(child)?;
    process.set_filter(ConsoleFilter::Ghdl);
    Ok(ExternalProcess {
        process,
        temp_dir: Some(dir),
    })
}

fn start_iverilog(config: &ExternalConfig) -> Result<ExternalProcess, String> {
    let iverilog = config
        .iverilog_path
        .clone()
        .or_else(find_iverilog)
        .ok_or_else(|| IVERILOG_MISSING.to_string())?;
    let vvp = config
        .vvp_path
        .clone()
        .or_else(|| find_vvp_for(Some(&iverilog)))
        .ok_or_else(|| IVERILOG_MISSING.to_string())?;
    let file = create_verilog_file(&config.label, &config.code, &config.inputs, &config.outputs)?;
    let dir = file
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_else(|| PathBuf::from("."));
    let file_name = file
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_default();
    let out_name = format!("{}.out", config.label);
    let opts = split_options(&config.iverilog_options);

    let mut compile = vec![
        iverilog.display().to_string(),
        "-tvvp".to_string(),
        "-o".to_string(),
        out_name.clone(),
    ];
    compile.extend(opts.iter().cloned());
    compile.push(file_name);
    if let Err(e) = run_process(Some(&dir), &compile, None) {
        remove_folder(&dir);
        if e.contains("Could not start process") {
            return Err(IVERILOG_MISSING.to_string());
        }
        return Err(e);
    }

    let ivl_module_dir = iverilog
        .parent()
        .and_then(|p| p.parent())
        .map(|p| p.join("lib").join("ivl"))
        .unwrap_or_else(|| PathBuf::from("lib/ivl"));
    let run_args = vec![
        "-M".to_string(),
        ivl_module_dir.display().to_string(),
        out_name,
    ];
    let child = match spawn_piped(&vvp, &run_args, Some(&dir)) {
        Ok(c) => c,
        Err(e) => {
            remove_folder(&dir);
            return Err(format!("{IVERILOG_MISSING} {e}"));
        }
    };
    let mut process = StdIoProcess::new(child)?;
    process.set_filter(ConsoleFilter::IVerilog);
    Ok(ExternalProcess {
        process,
        temp_dir: Some(dir),
    })
}

/// Starts the external application described by `config` (Java
/// `Application.start`).  The returned process is killed and its temporary
/// directory removed on drop.
pub fn start_external(config: &ExternalConfig) -> Result<ExternalProcess, String> {
    if config.label.trim().is_empty() {
        return Err("A empty label is not allowed!".to_string());
    }
    match config.app_type {
        ApplicationType::Generic => start_generic(&config.code),
        ApplicationType::Ghdl => start_ghdl(config),
        ApplicationType::IVerilog => start_iverilog(config),
    }
}

// ---------------------------------------------------------------------------
// Model node
// ---------------------------------------------------------------------------

/// `digital-core` node backed by an external process (Java `External`).
pub struct ExternalNode {
    process: ExternalProcess,
    inputs: Vec<SignalId>,
    outputs: Vec<SignalId>,
    output_bits: Vec<u32>,
    cached: Vec<(u64, u64, u32)>,
}

impl ExternalNode {
    pub fn new(
        process: ExternalProcess,
        inputs: Vec<SignalId>,
        outputs: Vec<SignalId>,
        input_bits: &[u32],
        output_bits: &[u32],
    ) -> Self {
        Self {
            process,
            inputs,
            outputs,
            output_bits: output_bits.to_vec(),
            cached: input_bits.iter().map(|&b| (0, 0, b)).collect(),
        }
    }

    pub fn console_out(&self) -> String {
        self.process.console_out()
    }

    pub fn close(&mut self) -> Result<(), String> {
        self.process.close()
    }
}

impl Node for ExternalNode {
    fn read(&mut self, signals: &[Signal]) -> CoreResult<()> {
        for (i, &id) in self.inputs.iter().enumerate() {
            let s = &signals[id];
            if i < self.cached.len() {
                self.cached[i] = (s.value, s.high_z, s.bits);
            }
        }
        self.process.write_values(&self.cached).map_err(|e| {
            CoreError::new(format!(
                "Could not write values to the external process! {e}"
            ))
        })
    }

    fn write(&mut self, signals: &mut [Signal], ctx: &mut WriteCtx) -> CoreResult<()> {
        let values = self.process.read_values(&self.output_bits).map_err(|e| {
            CoreError::new(format!(
                "Could not read values from the external process! {e}"
            ))
        })?;
        for (&id, &(value, high_z)) in self.outputs.iter().zip(values.iter()) {
            ctx.set_raw(signals, id, value, high_z)?;
        }
        Ok(())
    }

    fn has_state(&self) -> bool {
        true
    }
}

fn check_bits(sig: &Signal, expected: u32) -> CoreResult<()> {
    if sig.bits != expected {
        return Err(CoreError::new(format!(
            "There are {expected} bits needed, but {} bits found",
            sig.bits
        )));
    }
    Ok(())
}

/// Instantiates an `External` / `ExternalFile` element into `model`.
/// `root` is the directory of the top-level `.dig` file (used to resolve
/// `CodeFile`).
pub fn instantiate_external(
    el: &DigElement,
    inputs: &[SignalId],
    outputs: &[SignalId],
    model: &mut Model,
    root: Option<&Path>,
) -> CoreResult<()> {
    let config = ExternalConfig::from_attrs(&el.attributes, root).map_err(CoreError::new)?;
    if config.label.trim().is_empty() {
        return Err(CoreError::new("A empty label is not allowed!"));
    }
    if inputs.len() != config.inputs.len() {
        return Err(CoreError::new(format!(
            "External element `{}` expects {} inputs, got {}",
            config.label,
            config.inputs.len(),
            inputs.len()
        )));
    }
    if outputs.len() != config.outputs.len() {
        return Err(CoreError::new(format!(
            "External element `{}` expects {} outputs, got {}",
            config.label,
            config.outputs.len(),
            outputs.len()
        )));
    }
    for (i, &id) in inputs.iter().enumerate() {
        check_bits(&model.signals[id], config.inputs[i].1)?;
    }
    for (i, &id) in outputs.iter().enumerate() {
        check_bits(&model.signals[id], config.outputs[i].1)?;
    }
    let process = start_external(&config)
        .map_err(|e| CoreError::new(format!("Could not create the external process! {e}")))?;
    let input_bits: Vec<u32> = config.inputs.iter().map(|(_, b)| *b).collect();
    let output_bits: Vec<u32> = config.outputs.iter().map(|(_, b)| *b).collect();
    let node = ExternalNode::new(
        process,
        inputs.to_vec(),
        outputs.to_vec(),
        &input_bits,
        &output_bits,
    );
    model.add_node(inputs, Box::new(node));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn application_type_parses_case_insensitively() {
        assert_eq!(ApplicationType::parse("GHDL"), ApplicationType::Ghdl);
        assert_eq!(ApplicationType::parse(" ghdl "), ApplicationType::Ghdl);
        assert_eq!(
            ApplicationType::parse("iverilog"),
            ApplicationType::IVerilog
        );
        assert_eq!(
            ApplicationType::parse("IVerilog"),
            ApplicationType::IVerilog
        );
        assert_eq!(ApplicationType::parse("Generic"), ApplicationType::Generic);
        assert_eq!(ApplicationType::parse(""), ApplicationType::Generic);
        assert_eq!(ApplicationType::Ghdl.as_str(), "GHDL");
        assert_eq!(ApplicationType::IVerilog.as_str(), "IVERILOG");
        assert_eq!(ApplicationType::Generic.as_str(), "Generic");
    }

    #[test]
    fn split_options_handles_quotes_and_escapes() {
        assert_eq!(
            split_options("--std=08 --ieee=synopsys"),
            vec!["--std=08", "--ieee=synopsys"]
        );
        assert_eq!(split_options("-D \"a b\" -c"), vec!["-D", "a b", "-c"]);
        assert_eq!(split_options("a\\tb c"), vec!["a\tb", "c"]);
        assert_eq!(split_options("  "), Vec::<String>::new());
    }

    #[test]
    fn stdio_protocol_roundtrip() {
        let values = vec![(0b101u64, 0u64, 3u32), (0u64, 0b10u64, 2u32)];
        let line = format_values(&values);
        assert_eq!(line, "1010Z\n");
        let parsed = parse_values("Digital:1010Z", &[3, 2]).unwrap();
        assert_eq!(parsed, vec![(0b101, 0), (0, 0b10)]);
        assert!(parse_values("Digital:10", &[3]).is_err());
        assert!(parse_values("nope", &[1]).is_err());
        assert!(parse_values("Digital:1Q", &[2]).is_err());
        assert_eq!(parse_values("Digital:1X", &[2]).unwrap(), vec![(1, 0)]);
    }

    #[test]
    fn wrappers_contain_expected_ports() {
        let inputs = vec![("a".to_string(), 4), ("b".to_string(), 1)];
        let outputs = vec![("y".to_string(), 8)];
        let vhdl = create_vhdl_wrapper(
            "foo",
            "entity foo is port (a : in std_logic_vector(3 downto 0); b : in std_logic; y : out std_logic_vector(7 downto 0)); end foo;",
            &inputs,
            &outputs,
        )
        .unwrap();
        assert!(vhdl.contains("entity stdIOInterface is end;"));
        assert!(vhdl.contains("component foo"));
        assert!(vhdl.contains("a => in_a"));
        assert!(vhdl.contains("mainOut(7 downto 0) <= out_y;"));
        let verilog = create_verilog_wrapper(
            "foo",
            "module foo(input [3:0] a, input b, output [7:0] y); endmodule",
            &inputs,
            &outputs,
        )
        .unwrap();
        assert!(verilog.contains("module stdIOInterface;"));
        assert!(verilog.contains("foo foo_inst"));
        assert!(verilog.contains(".a(in_a)"));
        assert!(
            verilog.contains("assign {mainOut[7], mainOut[6]"),
            "{verilog}"
        );
    }

    #[test]
    fn config_from_attrs_reads_defaults_and_code_file() {
        let mut attrs = Attrs::new();
        attrs.insert("Label", digital_core::attrs::AttrValue::text("foo"));
        attrs.insert(
            "Code",
            digital_core::attrs::AttrValue::text("entity foo is end;"),
        );
        let cfg = ExternalConfig::from_attrs(&attrs, None).unwrap();
        assert_eq!(cfg.label, "foo");
        assert_eq!(cfg.code, "entity foo is end;");
        assert_eq!(cfg.inputs, vec![("in".to_string(), 1)]);
        assert_eq!(cfg.outputs, vec![("out".to_string(), 1)]);
        assert_eq!(cfg.app_type, ApplicationType::Generic);
        assert_eq!(cfg.ghdl_options, "--std=08 --ieee=synopsys");
        assert_eq!(cfg.iverilog_options, "");

        let dir = temp_dir("cfg");
        std::fs::write(dir.join("code.vhdl"), "entity bar is end;").unwrap();
        let mut attrs = Attrs::new();
        attrs.insert("Label", digital_core::attrs::AttrValue::text("bar"));
        attrs.insert(
            "CodeFile",
            digital_core::attrs::AttrValue::text("code.vhdl"),
        );
        attrs.insert(
            "applicationType",
            digital_core::attrs::AttrValue::text("GHDL"),
        );
        attrs.insert(
            "externalInputs",
            digital_core::attrs::AttrValue::text("a:4,b"),
        );
        attrs.insert(
            "externalOutputs",
            digital_core::attrs::AttrValue::text("y:8"),
        );
        let cfg = ExternalConfig::from_attrs(&attrs, Some(&dir)).unwrap();
        assert_eq!(cfg.code, "entity bar is end;");
        assert_eq!(cfg.app_type, ApplicationType::Ghdl);
        assert_eq!(cfg.inputs, vec![("a".to_string(), 4), ("b".to_string(), 1)]);
        assert_eq!(cfg.outputs, vec![("y".to_string(), 8)]);

        attrs.insert(
            "CodeFile",
            digital_core::attrs::AttrValue::text("missing.vhdl"),
        );
        let err = ExternalConfig::from_attrs(&attrs, Some(&dir)).unwrap_err();
        assert!(err.contains("Error loading the HDL file"), "{err}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn missing_tools_report_readable_errors() {
        let mut cfg = ExternalConfig {
            label: "x".to_string(),
            code: "entity x is end;".to_string(),
            inputs: vec![("a".to_string(), 1)],
            outputs: vec![("y".to_string(), 1)],
            app_type: ApplicationType::Ghdl,
            ghdl_options: "--std=08".to_string(),
            iverilog_options: String::new(),
            ghdl_path: Some(PathBuf::from("definitely_missing_ghdl_binary")),
            iverilog_path: None,
            vvp_path: None,
        };
        let err = start_external(&cfg).err().unwrap();
        assert!(err.contains("GHDL is not installed"), "{err}");
        cfg.app_type = ApplicationType::IVerilog;
        cfg.code = "module x; endmodule".to_string();
        cfg.iverilog_path = Some(PathBuf::from("definitely_missing_iverilog_binary"));
        let err = start_external(&cfg).err().unwrap();
        assert!(err.contains("Icarus Verilog is not installed"), "{err}");
    }

    #[test]
    fn empty_label_is_rejected() {
        let cfg = ExternalConfig {
            label: "  ".to_string(),
            code: "cmd".to_string(),
            inputs: Vec::new(),
            outputs: Vec::new(),
            app_type: ApplicationType::Generic,
            ghdl_options: String::new(),
            iverilog_options: String::new(),
            ghdl_path: None,
            iverilog_path: None,
            vvp_path: None,
        };
        assert_eq!(
            start_external(&cfg).err().unwrap(),
            "A empty label is not allowed!"
        );
    }
}
