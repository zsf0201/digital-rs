//! Toolchain configuration (port of `de.neemann.digital.toolchain.*`).

use crate::HdlError;
use crate::model::{ClockIntegrator, Direction, HDLModel, Renaming};
use digital_core::attrs::Attrs;
use digital_formats::xml::{XmlElement, parse_xml};
use digital_formats::{CircuitData, Library};
use digital_hgs::{Env, EvalError, Host, ObjRef, Value, Vm};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Command as ProcessCommand;

#[derive(Clone, Debug, Default)]
pub struct Command {
    pub name: String,
    pub requires: Option<String>,
    pub filter: bool,
    pub timeout: i32,
    pub args: Vec<String>,
}

impl Command {
    pub fn needs_hdl(&self) -> bool {
        self.hdl().map(|h| !h.is_empty()).unwrap_or(false)
    }

    pub fn hdl(&self) -> Option<String> {
        self.requires
            .as_ref()
            .map(|r| r.trim().to_lowercase())
            .filter(|r| !r.is_empty())
    }
}

#[derive(Clone, Debug, Default)]
pub struct FileToCreate {
    pub name: Option<String>,
    pub content: Option<String>,
    pub overwrite: bool,
    pub filter: bool,
    pub id: Option<String>,
    pub look_at: Option<String>,
    pub ref_id: Option<String>,
}

impl FileToCreate {
    pub fn has_content(&self) -> bool {
        self.content.is_some()
    }

    pub fn get_content(&self) -> Result<&str, HdlError> {
        self.content
            .as_deref()
            .ok_or_else(|| HdlError::new("no file content given!"))
    }
}

#[derive(Clone, Debug, Default)]
pub struct Configuration {
    pub name: String,
    pub frequency: i32,
    pub clock_generator: Option<String>,
    pub commands: Vec<Command>,
    pub files: Vec<FileToCreate>,
    pub params: Vec<(String, String)>,
    pub origin: Option<PathBuf>,
}

fn attr_bool(el: &XmlElement, name: &str, default: bool) -> bool {
    el.attr(name)
        .map(|v| v.eq_ignore_ascii_case("true"))
        .unwrap_or(default)
}

impl Configuration {
    pub fn load(path: &Path) -> Result<Self, HdlError> {
        let text = std::fs::read_to_string(path).map_err(|e| {
            HdlError::new(format!(
                "error reading toolchain config {}: {e}",
                path.display()
            ))
        })?;
        let mut c = Self::load_str(&text).map_err(|e| {
            HdlError::new(format!(
                "error reading toolchain config {}: {}",
                path.display(),
                e.0
            ))
        })?;
        c.origin = Some(path.to_path_buf());
        Ok(c)
    }

    pub fn load_str(xml: &str) -> Result<Self, HdlError> {
        let root = parse_xml(xml).map_err(|e| HdlError::new(format!("error reading XML: {e}")))?;
        if root.name != "toolchain" {
            return Err(HdlError::new("error reading XML: root is not toolchain"));
        }
        let mut c = Configuration {
            name: root.attr("name").unwrap_or("").to_string(),
            frequency: root
                .attr("frequency")
                .and_then(|v| v.trim().parse::<i32>().ok())
                .unwrap_or(0),
            clock_generator: root
                .attr("clockGenerator")
                .filter(|s| !s.is_empty())
                .map(|s| s.to_string()),
            ..Default::default()
        };
        if let Some(cmds) = root.child("commands") {
            for cmd in cmds.element_children().filter(|e| e.name == "command") {
                let mut args = Vec::new();
                for a in cmd.element_children().filter(|e| e.name == "arg") {
                    args.push(a.text());
                }
                c.commands.push(Command {
                    name: cmd.attr("name").unwrap_or("").to_string(),
                    requires: cmd.attr("requires").map(|s| s.to_string()),
                    filter: attr_bool(cmd, "filter", false),
                    timeout: cmd
                        .attr("timeout")
                        .and_then(|v| v.trim().parse::<i32>().ok())
                        .unwrap_or(0),
                    args,
                });
            }
        }
        if let Some(files) = root.child("files") {
            for f in files.element_children().filter(|e| e.name == "file") {
                let content = f.child("content").map(|c| c.text());
                c.files.push(FileToCreate {
                    name: f.attr("name").map(|s| s.to_string()),
                    content,
                    overwrite: attr_bool(f, "overwrite", false),
                    filter: attr_bool(f, "filter", false),
                    id: f.attr("id").map(|s| s.to_string()),
                    look_at: f.attr("lookAt").map(|s| s.to_string()),
                    ref_id: f.attr("ref").map(|s| s.to_string()),
                });
            }
        }
        if let Some(params) = root.child("params") {
            for p in params.element_children().filter(|e| e.name == "param") {
                if let Some(name) = p.attr("name") {
                    c.params.push((name.to_string(), p.text()));
                }
            }
        }
        Ok(c)
    }

    pub fn command(&self, name: &str) -> Option<&Command> {
        self.commands.iter().find(|c| c.name == name)
    }

    fn resolve_file_content(
        &self,
        f: &FileToCreate,
        cache: &mut ConfigCache,
    ) -> Result<FileToCreate, HdlError> {
        if f.has_content() {
            return Ok(f.clone());
        }
        let look_at = f
            .look_at
            .as_deref()
            .ok_or_else(|| HdlError::new("no file given to look at (lookAt=\"...\")"))?;
        let ref_id = f
            .ref_id
            .as_deref()
            .ok_or_else(|| HdlError::new("no reference id given (ref=\"...\")"))?;
        let cfg = cache.get_config(look_at)?;
        let target = cfg
            .files
            .iter()
            .find(|x| x.id.as_deref() == Some(ref_id))
            .ok_or_else(|| HdlError::new(format!("no file with id {ref_id} given")))?;
        cfg.resolve_file_content(target, cache)
    }

    fn make_context(
        &self,
        dig_file: &Path,
        model: Option<&HDLModel>,
        command: Option<&Command>,
    ) -> Result<(Env, ToolchainHost), HdlError> {
        let mut host = ToolchainHost::new();
        let mut env = Env::new();
        env.set("path", Value::Str(dig_file.display().to_string()));
        let dir = dig_file
            .parent()
            .map(|p| p.display().to_string())
            .unwrap_or_default();
        env.set("dir", Value::Str(dir));
        let name = dig_file
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_string();
        env.set("name", Value::Str(name.clone()));
        let shortname = match name.rfind('.') {
            Some(p) => name[..p].to_string(),
            None => name.clone(),
        };
        env.set("shortname", Value::Str(shortname));
        for (k, v) in &self.params {
            env.set(k, parse_hgs_value(v));
        }
        if let Some(cmd) = command
            && cmd.needs_hdl()
        {
            let hdl = cmd.hdl().unwrap_or_default();
            env.set("hdl", Value::Str(hdl.clone()));
            env.set(
                "extension",
                Value::Str(if hdl == "vhdl" {
                    ".vhdl".to_string()
                } else {
                    ".v".to_string()
                }),
            );
        }
        if let Some(cg) = &self.clock_generator {
            env.set("clockGenerator", Value::Str(cg.clone()));
        }
        if let Some(m) = model {
            let main = m.get_main();
            let mut ports = Vec::new();
            for &p in &main.get_ports() {
                let port = &main.ports[p];
                let dir = match port.direction {
                    Direction::In => "IN",
                    Direction::Out => "OUT",
                    Direction::InOut => "INOUT",
                };
                ports.push(PortInfo {
                    dir: dir.to_string(),
                    name: port.name.clone(),
                    bits: port.bits,
                    pin: port.pin_number.clone().unwrap_or_default(),
                    clock: port.is_clock,
                });
            }
            let frequency = main
                .inputs
                .iter()
                .find(|&&p| main.ports[p].is_clock)
                .map(|_| self.frequency)
                .unwrap_or(0);
            let obj = host.push_model(ports, frequency);
            env.set("model", Value::Obj(obj));
        }
        Ok((env, host))
    }

    /// Creates the files configured for the given circuit (Java
    /// `checkFilesToCreate`). Returns the written paths.
    pub fn create_files(
        &self,
        dig_file: &Path,
        model: Option<&HDLModel>,
        command: Option<&Command>,
        out_dir: Option<&Path>,
    ) -> Result<Vec<PathBuf>, HdlError> {
        let (mut env, mut host) = self.make_context(dig_file, model, command)?;
        let mut vm = Vm::new();
        let model_has_clock = model
            .map(|m| {
                let main = m.get_main();
                main.inputs.iter().any(|&p| main.ports[p].is_clock)
            })
            .unwrap_or(false);
        let base_dir = out_dir
            .map(|p| p.to_path_buf())
            .or_else(|| dig_file.parent().map(|p| p.to_path_buf()))
            .unwrap_or_else(|| PathBuf::from("."));
        let mut cache = ConfigCache::new(self.origin.clone());
        let mut written = Vec::new();
        for f in &self.files {
            let name_tmpl = f
                .name
                .as_deref()
                .ok_or_else(|| HdlError::new("no file name given!"))?;
            let name = vm
                .run_template(name_tmpl, &mut env, &mut host)
                .map_err(|e| HdlError::new(e.0))?;
            let filename = base_dir.join(&name);
            let skip = !model_has_clock
                && self.clock_generator.is_some()
                && remove_suffix(&name) == self.clock_generator.clone().unwrap_or_default();
            if skip {
                continue;
            }
            if f.overwrite || !filename.exists() {
                let resolved = self.resolve_file_content(f, &mut cache)?;
                let mut content = resolved.get_content()?.to_string();
                if resolved.filter {
                    content = vm
                        .run_template(&content, &mut env, &mut host)
                        .map_err(|e| HdlError::new(e.0))?;
                }
                if let Some(parent) = filename.parent() {
                    std::fs::create_dir_all(parent).map_err(|e| {
                        HdlError::new(format!("could not create folder {}: {e}", parent.display()))
                    })?;
                }
                std::fs::write(&filename, content).map_err(|e| {
                    HdlError::new(format!("could not write {}: {e}", filename.display()))
                })?;
                written.push(filename);
            }
        }
        Ok(written)
    }

    /// Evaluates the command arguments (Java `Command.filter` handling).
    pub fn command_args(
        &self,
        command: &Command,
        dig_file: &Path,
        model: Option<&HDLModel>,
    ) -> Result<Vec<String>, HdlError> {
        let (mut env, mut host) = self.make_context(dig_file, model, Some(command))?;
        let mut vm = Vm::new();
        let mut args = Vec::new();
        for a in &command.args {
            if command.filter {
                let s = vm
                    .run_template(a, &mut env, &mut host)
                    .map_err(|e| HdlError::new(e.0))?;
                args.push(s);
            } else {
                args.push(a.clone());
            }
        }
        Ok(args)
    }

    /// Creates files and runs the command's process (Java `executeCommand`).
    pub fn run_command(
        &self,
        command: &Command,
        dig_file: &Path,
        model: Option<&HDLModel>,
        out_dir: Option<&Path>,
    ) -> Result<String, HdlError> {
        self.create_files(dig_file, model, Some(command), out_dir)?;
        let args = self.command_args(command, dig_file, model)?;
        if args.is_empty() {
            return Ok(String::new());
        }
        let dir = out_dir
            .map(|p| p.to_path_buf())
            .or_else(|| dig_file.parent().map(|p| p.to_path_buf()));
        crate::external::start_process(dir.as_deref(), &args)
    }
}

fn remove_suffix(name: &str) -> String {
    match name.rfind('.') {
        Some(p) => name[..p].to_string(),
        None => name.to_string(),
    }
}

fn parse_hgs_value(s: &str) -> Value {
    if let Ok(i) = s.trim().parse::<i64>() {
        Value::Int(i)
    } else if let Ok(d) = s.trim().parse::<f64>() {
        Value::Double(d)
    } else {
        Value::Str(s.to_string())
    }
}

struct ConfigCache {
    initial_file: Option<PathBuf>,
    cache: HashMap<String, Configuration>,
}

impl ConfigCache {
    fn new(initial_file: Option<PathBuf>) -> Self {
        ConfigCache {
            initial_file,
            cache: HashMap::new(),
        }
    }

    fn get_config(&mut self, filename: &str) -> Result<Configuration, HdlError> {
        if let Some(c) = self.cache.get(filename) {
            return Ok(c.clone());
        }
        let initial = self
            .initial_file
            .as_ref()
            .ok_or_else(|| HdlError::new("No initial config file given!"))?;
        let dir = initial.parent().unwrap_or_else(|| Path::new("."));
        let path = dir.join(filename);
        let c = Configuration::load(&path)?;
        self.cache.insert(filename.to_string(), c.clone());
        Ok(c)
    }
}

// ---------------------------------------------------------------------------
// HGS host for toolchain templates
// ---------------------------------------------------------------------------

#[derive(Clone)]
struct PortInfo {
    dir: String,
    name: String,
    bits: u32,
    pin: String,
    clock: bool,
}

enum ObjKind {
    Model {
        ports: Vec<PortInfo>,
        frequency: i32,
    },
    Port(PortInfo),
}

struct ToolchainHost {
    objects: Vec<ObjKind>,
}

impl ToolchainHost {
    fn new() -> Self {
        ToolchainHost {
            objects: Vec::new(),
        }
    }

    fn push_model(&mut self, ports: Vec<PortInfo>, frequency: i32) -> ObjRef {
        let id = self.objects.len() as u32;
        self.objects.push(ObjKind::Model { ports, frequency });
        ObjRef(id)
    }
}

impl Host for ToolchainHost {
    fn obj_get(&mut self, obj: ObjRef, key: &str) -> Result<Value, EvalError> {
        let kind = self
            .objects
            .get(obj.0 as usize)
            .ok_or_else(|| EvalError("invalid object reference".to_string()))?;
        match kind {
            ObjKind::Model { ports, frequency } => {
                let ports = ports.clone();
                let frequency = *frequency;
                match key {
                    "ports" => {
                        let mut list = Vec::new();
                        for p in ports {
                            let id = self.objects.len() as u32;
                            self.objects.push(ObjKind::Port(p));
                            list.push(Value::Obj(ObjRef(id)));
                        }
                        Ok(Value::List(list))
                    }
                    "frequency" => Ok(Value::Int(frequency as i64)),
                    _ => Err(EvalError(format!("field {key} not found!"))),
                }
            }
            ObjKind::Port(p) => match key {
                "dir" => Ok(Value::Str(p.dir.clone())),
                "name" => Ok(Value::Str(p.name.clone())),
                "bits" => Ok(Value::Int(p.bits as i64)),
                "pin" => Ok(Value::Str(p.pin.clone())),
                "clock" => Ok(Value::Bool(p.clock)),
                _ => Err(EvalError(format!("field {key} not found!"))),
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

/// Writes the HDL file (and test benches) for a toolchain command.
pub fn write_hdl_file(
    hdl: &str,
    dig_file: &Path,
    circuit: &CircuitData,
    library: &Library,
    clock_integrator: Option<&mut dyn ClockIntegrator>,
) -> Result<(PathBuf, HDLModel), HdlError> {
    let stem = dig_file
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("main");
    match hdl {
        "verilog" => {
            let out_file = dig_file.with_extension("v");
            let top = crate::verilog::VerilogRenaming.check_name(stem);
            let (text, model) =
                crate::verilog::generate_verilog(circuit, library, clock_integrator, Some(&top))?;
            std::fs::write(&out_file, text).map_err(|e| {
                HdlError::new(format!("could not write {}: {e}", out_file.display()))
            })?;
            let benches = crate::verilog::generate_verilog_testbenches(
                circuit,
                &model,
                &top,
                &format!("{stem}.v"),
            )?;
            let dir = out_file.parent().unwrap_or_else(|| Path::new("."));
            for (name, content) in benches {
                let p = dir.join(name);
                std::fs::write(&p, content)
                    .map_err(|e| HdlError::new(format!("could not write {}: {e}", p.display())))?;
            }
            Ok((out_file, model))
        }
        "vhdl" => {
            let out_file = dig_file.with_extension("vhdl");
            let (text, model) = crate::vhdl::generate_vhdl(circuit, library, clock_integrator)?;
            std::fs::write(&out_file, text).map_err(|e| {
                HdlError::new(format!("could not write {}: {e}", out_file.display()))
            })?;
            let benches =
                crate::vhdl::generate_vhdl_testbenches(circuit, &model, &format!("{stem}.vhdl"))?;
            let dir = out_file.parent().unwrap_or_else(|| Path::new("."));
            for (name, content) in benches {
                let p = dir.join(name);
                std::fs::write(&p, content)
                    .map_err(|e| HdlError::new(format!("could not write {}: {e}", p.display())))?;
            }
            Ok((out_file, model))
        }
        other => Err(HdlError::new(format!("HDL not known: {other}"))),
    }
}

// ---------------------------------------------------------------------------
// External HDL toolchain helpers (GHDL / Icarus Verilog)
// ---------------------------------------------------------------------------

/// GHDL flags used for the generated VHDL (`--std=02 --ieee=synopsys`).
pub const GHDL_OPTIONS: &[&str] = &["--std=02", "--ieee=synopsys"];

/// Detected external HDL tools.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct HdlTools {
    pub ghdl: Option<PathBuf>,
    pub iverilog: Option<PathBuf>,
    pub vvp: Option<PathBuf>,
}

impl HdlTools {
    /// Probes environment variables, `PATH` and common install locations.
    pub fn detect() -> Self {
        let iverilog = find_iverilog();
        let vvp = find_vvp_for(iverilog.as_deref());
        HdlTools {
            ghdl: find_ghdl(),
            iverilog,
            vvp,
        }
    }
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

fn find_tool(env_key: &str, names: &[&str], extra: &[&str]) -> Option<PathBuf> {
    if let Some(p) = std::env::var_os(env_key) {
        let p = PathBuf::from(p);
        if p.is_file() {
            return Some(p);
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

/// Locates GHDL: `DIGITAL_RS_GHDL`, `ghdl` on `PATH`, WinGet packages, or
/// common install locations.
pub fn find_ghdl() -> Option<PathBuf> {
    find_tool(
        "DIGITAL_RS_GHDL",
        &["ghdl.exe", "ghdl"],
        &[
            r"C:\Program Files\ghdl\bin\ghdl.exe",
            r"C:\msys64\ucrt64\bin\ghdl.exe",
            r"C:\msys64\mingw64\bin\ghdl.exe",
        ],
    )
    .or_else(find_winget_ghdl)
}

/// Locates Icarus Verilog: `DIGITAL_RS_IVERILOG`, `iverilog` on `PATH`, or
/// common install locations.
pub fn find_iverilog() -> Option<PathBuf> {
    find_tool(
        "DIGITAL_RS_IVERILOG",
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
        "DIGITAL_RS_VVP",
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

/// Like [`find_ghdl`] but returns a readable error when GHDL is missing.
pub fn require_ghdl() -> Result<PathBuf, HdlError> {
    find_ghdl().ok_or_else(|| {
        HdlError::new("GHDL is not installed! Set DIGITAL_RS_GHDL or add ghdl to PATH.")
    })
}

/// Like [`find_iverilog`] but returns a readable error when Icarus Verilog is
/// missing.
pub fn require_iverilog() -> Result<PathBuf, HdlError> {
    find_iverilog().ok_or_else(|| {
        HdlError::new(
            "Icarus Verilog is not installed! Set DIGITAL_RS_IVERILOG or add iverilog to PATH.",
        )
    })
}

/// Runs an external tool with `args` in `cwd`, returning the combined
/// stdout/stderr text. A non-zero exit code is reported as an error that
/// includes the exit code and the captured output.
pub fn run_tool(tool: &Path, args: &[&str], cwd: &Path) -> Result<String, HdlError> {
    let mut cmd = ProcessCommand::new(tool);
    cmd.args(args);
    if !cwd.as_os_str().is_empty() {
        cmd.current_dir(cwd);
    }
    let output = cmd.output().map_err(|e| {
        HdlError::new(format!(
            "Could not start process {} {}: {e}",
            tool.display(),
            args.join(" ")
        ))
    })?;
    let mut text = String::from_utf8_lossy(&output.stdout).into_owned();
    text.push_str(&String::from_utf8_lossy(&output.stderr));
    if !output.status.success() {
        let code = output
            .status
            .code()
            .map(|c| c.to_string())
            .unwrap_or_else(|| "?".to_string());
        return Err(HdlError::new(format!(
            "{} exited with code {code}:\n{text}",
            tool.display()
        )));
    }
    Ok(text)
}

/// Runs GHDL with `args` in `cwd` (wrapper around [`run_tool`]).
pub fn run_ghdl(ghdl: &Path, args: &[&str], cwd: &Path) -> Result<String, HdlError> {
    run_tool(ghdl, args, cwd).map_err(|e| HdlError::new(format!("GHDL: {}", e.0)))
}

/// Runs Icarus Verilog with `args` in `cwd` (wrapper around [`run_tool`]).
pub fn run_iverilog(iverilog: &Path, args: &[&str], cwd: &Path) -> Result<String, HdlError> {
    run_tool(iverilog, args, cwd).map_err(|e| HdlError::new(format!("Icarus Verilog: {}", e.0)))
}

/// Runs `vvp` with `args` in `cwd` (wrapper around [`run_tool`]).
pub fn run_vvp(vvp: &Path, args: &[&str], cwd: &Path) -> Result<String, HdlError> {
    run_tool(vvp, args, cwd).map_err(|e| HdlError::new(format!("vvp: {}", e.0)))
}

/// Analyzes a VHDL file with GHDL (`ghdl -a --std=02 --ieee=synopsys`).
pub fn ghdl_analyze(ghdl: &Path, file: &str, cwd: &Path) -> Result<String, HdlError> {
    let mut args = vec!["-a"];
    args.extend_from_slice(GHDL_OPTIONS);
    args.push(file);
    run_ghdl(ghdl, &args, cwd)
}

/// Elaborates a VHDL top entity with GHDL (`ghdl -e`).
pub fn ghdl_elaborate(ghdl: &Path, top: &str, cwd: &Path) -> Result<String, HdlError> {
    let mut args = vec!["-e"];
    args.extend_from_slice(GHDL_OPTIONS);
    args.push(top);
    run_ghdl(ghdl, &args, cwd)
}

/// Runs a VHDL simulation with GHDL (`ghdl -r`).
pub fn ghdl_simulate(ghdl: &Path, top: &str, cwd: &Path) -> Result<String, HdlError> {
    let mut args = vec!["-r"];
    args.extend_from_slice(GHDL_OPTIONS);
    args.push(top);
    run_ghdl(ghdl, &args, cwd)
}

/// Compiles Verilog sources with Icarus Verilog (`iverilog -g2012 -o out`).
pub fn iverilog_compile(
    iverilog: &Path,
    sources: &[&str],
    out: &str,
    cwd: &Path,
) -> Result<String, HdlError> {
    let mut args = vec!["-g2012", "-o", out];
    args.extend_from_slice(sources);
    run_iverilog(iverilog, &args, cwd)
}

/// Runs a compiled Verilog simulation with `vvp`.
pub fn vvp_simulate(vvp: &Path, vvp_file: &str, cwd: &Path) -> Result<String, HdlError> {
    run_vvp(vvp, &[vvp_file], cwd)
}

/// Writes `vhdl` as `design.vhdl`, analyzes and elaborates `top`, then
/// compiles and runs every test bench with GHDL. Returns each test bench's
/// output; an assertion error is reported as an error.
pub fn compile_and_simulate_vhdl(
    ghdl: &Path,
    vhdl: &str,
    top: &str,
    testbenches: &[(String, String)],
    cwd: &Path,
) -> Result<Vec<(String, String)>, HdlError> {
    std::fs::write(cwd.join("design.vhdl"), vhdl)
        .map_err(|e| HdlError::new(format!("could not write design.vhdl: {e}")))?;
    ghdl_analyze(ghdl, "design.vhdl", cwd)?;
    ghdl_elaborate(ghdl, top, cwd)?;
    let mut results = Vec::new();
    for (name, content) in testbenches {
        std::fs::write(cwd.join(name), content)
            .map_err(|e| HdlError::new(format!("could not write {name}: {e}")))?;
        ghdl_analyze(ghdl, name, cwd)?;
        let module = name.strip_suffix(".vhdl").unwrap_or(name);
        ghdl_elaborate(ghdl, module, cwd)?;
        let out = ghdl_simulate(ghdl, module, cwd)?;
        if out.contains("(assertion error)") {
            return Err(HdlError::new(format!(
                "GHDL testbench {module} reported an assertion error:\n{out}"
            )));
        }
        results.push((module.to_string(), out));
    }
    Ok(results)
}

/// Writes `verilog` as `design.v`, compiles it together with `testbenches`
/// using Icarus Verilog and runs the simulation with `vvp`.
pub fn compile_and_simulate_verilog(
    iverilog: &Path,
    vvp: &Path,
    verilog: &str,
    testbenches: &[(String, String)],
    cwd: &Path,
) -> Result<String, HdlError> {
    std::fs::write(cwd.join("design.v"), verilog)
        .map_err(|e| HdlError::new(format!("could not write design.v: {e}")))?;
    let mut sources = vec!["design.v".to_string()];
    for (name, content) in testbenches {
        std::fs::write(cwd.join(name), content)
            .map_err(|e| HdlError::new(format!("could not write {name}: {e}")))?;
        sources.push(name.clone());
    }
    let source_refs: Vec<&str> = sources.iter().map(|s| s.as_str()).collect();
    iverilog_compile(iverilog, &source_refs, "sim.vvp", cwd)?;
    vvp_simulate(vvp, "sim.vvp", cwd)
}

/// Helper for tests: parse attributes from a simple key/value list.
pub fn attrs_from_pairs(pairs: &[(&str, &str)]) -> Attrs {
    let mut a = Attrs::new();
    for (k, v) in pairs {
        a.insert(*k, digital_core::attrs::AttrValue::text(*v));
    }
    a
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn run_tool_reports_missing_program() {
        let err = run_tool(
            Path::new("digital_rs_no_such_tool_xyz"),
            &[],
            Path::new("."),
        )
        .unwrap_err();
        assert!(
            err.0.contains("Could not start process"),
            "error: {}",
            err.0
        );
    }

    #[cfg(windows)]
    #[test]
    fn run_tool_returns_output_and_reports_exit_code() {
        let cmd = std::env::var_os("COMSPEC")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("cmd.exe"));
        let out = run_tool(&cmd, &["/C", "echo hello"], Path::new(".")).unwrap();
        assert!(out.contains("hello"), "output: {out}");
        let err = run_tool(&cmd, &["/C", "exit 3"], Path::new(".")).unwrap_err();
        assert!(err.0.contains("exited with code 3"), "error: {}", err.0);
    }

    #[cfg(not(windows))]
    #[test]
    fn run_tool_returns_output_and_reports_exit_code() {
        let out = run_tool(Path::new("sh"), &["-c", "echo hello"], Path::new(".")).unwrap();
        assert!(out.contains("hello"), "output: {out}");
        let err = run_tool(Path::new("sh"), &["-c", "exit 3"], Path::new(".")).unwrap_err();
        assert!(err.0.contains("exited with code 3"), "error: {}", err.0);
    }

    #[test]
    fn detected_tools_are_consistent() {
        let tools = HdlTools::detect();
        if let Some(iv) = &tools.iverilog {
            assert!(
                tools.vvp.is_some(),
                "iverilog at {} but vvp not found",
                iv.display()
            );
        }
        if let Some(g) = &tools.ghdl {
            assert!(g.is_file(), "ghdl path is not a file: {}", g.display());
        }
    }
}
