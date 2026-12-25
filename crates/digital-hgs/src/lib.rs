//! HGS (Helmut's Generic Script) interpreter used by the `.dig` Generic
//! circuit resolver (`ResolveGenerics`).
//!
//! This crate is a faithful port of `de.neemann.digital.hdl.hgs`:
//! lexer, parser and evaluator for the small scripting language embedded in
//! `generic` attributes of `.dig` elements.
//!
//! The interpreter is host agnostic: host objects (`ObjRef`) and host
//! functions (`HostFn` ids) are resolved through the [`Host`] trait.

mod ast;
mod eval;
mod lexer;
mod ops;
mod parser;

use std::collections::HashMap;
use std::fmt;
use std::sync::Arc;

/// Opaque handle to a host object (`Args`, element `AllowSetAttributes`,
/// circuit settings, `Globals`, ...).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ObjRef(pub u32);

/// Runtime value. Java's `Value` helpers collapse all integral numbers to
/// `long`, so `Int` is an `i64` and all arithmetic wraps like Java.
#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Int(i64),
    Double(f64),
    Bool(bool),
    Str(String),
    List(Vec<Value>),
    Map(Vec<(String, Value)>),
    Obj(ObjRef),
    /// Host function callable via `name(args…)` or `(expr)(args…)`.
    ///
    /// Ids below `0x4000_0000` are passed to [`Host::call_host`]. The
    /// interpreter reserves the higher ranges for its built-in functions and
    /// for HGS `func` values; a host should not use ids in those ranges.
    HostFn(u32),
    Null,
}

impl Value {
    pub fn as_int(&self) -> Option<i64> {
        match self {
            Value::Int(v) => Some(*v),
            Value::Double(d) => Some(*d as i64),
            Value::Bool(b) => Some(i64::from(*b)),
            _ => None,
        }
    }

    pub fn as_bool(&self) -> Option<bool> {
        match self {
            Value::Bool(b) => Some(*b),
            Value::Int(v) => Some(*v != 0),
            _ => None,
        }
    }

    pub fn as_str(&self) -> Option<&str> {
        match self {
            Value::Str(s) => Some(s),
            _ => None,
        }
    }

    /// Java `Value.toString`: numbers/bools as text, strings verbatim.
    pub fn display_string(&self) -> String {
        match self {
            Value::Int(v) => v.to_string(),
            Value::Double(d) => ops::format_double(*d),
            Value::Bool(b) => b.to_string(),
            Value::Str(s) => s.clone(),
            Value::Null => "null".to_string(),
            Value::List(l) => format!(
                "[{}]",
                l.iter()
                    .map(|v| v.display_string())
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
            Value::Map(m) => format!(
                "{{{}}}",
                m.iter()
                    .map(|(k, v)| format!("{k}: {}", v.display_string()))
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
            Value::Obj(o) => format!("Obj({})", o.0),
            Value::HostFn(f) => format!("HostFn({f})"),
        }
    }
}

/// Evaluation / parse error.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EvalError(pub String);

impl fmt::Display for EvalError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for EvalError {}

/// Severity of a structured diagnostic (SUP-11).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Severity {
    Error,
    Warning,
    Info,
    Hint,
}

impl Severity {
    pub fn as_str(self) -> &'static str {
        match self {
            Severity::Error => "error",
            Severity::Warning => "warning",
            Severity::Info => "info",
            Severity::Hint => "hint",
        }
    }
}

/// Source span of a diagnostic. `line` and `column` are **1-based**; `length`
/// is measured in Unicode scalar values on the same line and is at least 1.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Span {
    pub line: u32,
    pub column: u32,
    pub length: u32,
}

impl Span {
    pub const fn new(line: u32, column: u32, length: u32) -> Self {
        Self {
            line,
            column,
            length: if length == 0 { 1 } else { length },
        }
    }

    pub const fn point(line: u32, column: u32) -> Self {
        Self::new(line, column, 1)
    }
}

/// Suggested quick fix attached to a diagnostic.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fix {
    pub title: String,
    pub replacement: String,
}

/// Structured parser diagnostic (SUP-11).
///
/// JSON schema (`diagnostics_to_json`): an array of objects with fields
/// `severity` (`"error"`/`"warning"`/`"info"`/`"hint"`), `code` (e.g.
/// `"HGS001"`), `message`, `span` (`{"line":1,"column":1,"length":1}`,
/// 1-based), `notes` (string array) and `fixes` (array of
/// `{"title":...,"replacement":...}`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Diagnostic {
    pub severity: Severity,
    pub code: String,
    pub message: String,
    pub span: Span,
    pub notes: Vec<String>,
    pub fixes: Vec<Fix>,
}

impl Diagnostic {
    pub fn error(code: impl Into<String>, message: impl Into<String>, span: Span) -> Self {
        Self {
            severity: Severity::Error,
            code: code.into(),
            message: message.into(),
            span,
            notes: Vec::new(),
            fixes: Vec::new(),
        }
    }
}

fn push_json_string(out: &mut String, s: &str) {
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
            c if (c as u32) < 0x20 => {
                out.push_str(&format!("\\u{:04x}", c as u32));
            }
            c => out.push(c),
        }
    }
    out.push('"');
}

/// Serializes diagnostics as a compact JSON array (schema documented on
/// [`Diagnostic`]). Line/column are 1-based.
pub fn diagnostics_to_json(diagnostics: &[Diagnostic]) -> String {
    let mut out = String::from("[");
    for (i, d) in diagnostics.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        out.push_str("{\"severity\":");
        push_json_string(&mut out, d.severity.as_str());
        out.push_str(",\"code\":");
        push_json_string(&mut out, &d.code);
        out.push_str(",\"message\":");
        push_json_string(&mut out, &d.message);
        out.push_str(",\"span\":{\"line\":");
        out.push_str(&d.span.line.to_string());
        out.push_str(",\"column\":");
        out.push_str(&d.span.column.to_string());
        out.push_str(",\"length\":");
        out.push_str(&d.span.length.to_string());
        out.push_str("},\"notes\":[");
        for (j, note) in d.notes.iter().enumerate() {
            if j > 0 {
                out.push(',');
            }
            push_json_string(&mut out, note);
        }
        out.push_str("],\"fixes\":[");
        for (j, fix) in d.fixes.iter().enumerate() {
            if j > 0 {
                out.push(',');
            }
            out.push_str("{\"title\":");
            push_json_string(&mut out, &fix.title);
            out.push_str(",\"replacement\":");
            push_json_string(&mut out, &fix.replacement);
            out.push('}');
        }
        out.push_str("]}");
    }
    out.push(']');
    out
}

/// Parses `src` as an HGS program and returns every syntax diagnostic found
/// by error recovery (empty when the program is valid).
///
/// Unlike [`Vm::run`] / the internal single-error parser, this never stops at
/// the first error: statements are recovered at `;`, `}` or the start of the
/// next line so a single pass reports multiple independent syntax errors.
pub fn parse_program_diagnostics(src: &str) -> Vec<Diagnostic> {
    parser::parse_program_diagnostics(src)
}

/// Template variant of [`parse_program_diagnostics`] (`<? ... ?>` blocks).
pub fn parse_template_diagnostics(src: &str) -> Vec<Diagnostic> {
    parser::parse_template_diagnostics(src)
}

/// Root scope of one `generic` code evaluation. After [`Vm::run`] returns,
/// `vars` holds the root-scope variables (including `export`ed ones).
#[derive(Clone, Debug, Default)]
pub struct Env {
    pub vars: Vec<(String, Value)>,
}

impl Env {
    pub fn new() -> Self {
        Env { vars: Vec::new() }
    }

    /// Sets or replaces a root variable (used to pre-populate `args`, `this`,
    /// `global`, `settings` and host functions before running code).
    pub fn set(&mut self, name: &str, value: Value) {
        if let Some((_, v)) = self.vars.iter_mut().find(|(k, _)| k == name) {
            *v = value;
        } else {
            self.vars.push((name.to_string(), value));
        }
    }

    pub fn get(&self, name: &str) -> Option<&Value> {
        self.vars.iter().find(|(k, _)| k == name).map(|(_, v)| v)
    }
}

/// Host callbacks.
///
/// * `obj_get` / `obj_set` / `obj_declare` implement `HGSMap.hgsMapGet` and
///   the `=` / `:=` semantics of host objects.
/// * `call_host` invokes a value created with [`Value::HostFn`].
pub trait Host {
    fn obj_get(&mut self, obj: ObjRef, key: &str) -> Result<Value, EvalError>;
    fn obj_set(&mut self, obj: ObjRef, key: &str, value: Value) -> Result<(), EvalError>;
    fn obj_declare(&mut self, obj: ObjRef, key: &str, value: Value) -> Result<(), EvalError>;
    fn call_host(&mut self, id: u32, args: &[Value]) -> Result<Value, EvalError>;
}

/// HGS virtual machine (keeps the parsed-statement cache, closures created
/// by first-class functions and the RNG state).
pub struct Vm {
    /// Parsed program cache keyed by the original source string.
    cache: HashMap<String, Arc<Vec<ast::Stmt>>>,
    /// Closures created by `func` statements / literals.
    funcs: HashMap<u32, Arc<ast::Closure>>,
    next_fn: u32,
    rng: u64,
}

impl Default for Vm {
    fn default() -> Self {
        Vm {
            cache: HashMap::new(),
            funcs: HashMap::new(),
            next_fn: 0,
            // Fixed non-zero seed so `random` is reproducible.
            rng: 0x9E37_79B9_7F4A_7C15,
        }
    }
}

impl Vm {
    pub fn new() -> Self {
        Vm::default()
    }

    /// Parses (caching by source string) and executes `code` with `root` as
    /// the root scope.
    ///
    /// After a successful run, `root.vars` holds the root-scope variables
    /// (including variables declared with `export` from inner scopes). Child
    /// scopes created by `if`/`for`/`while`/`repeat` never leak.
    pub fn run<H: Host>(
        &mut self,
        code: &str,
        root: &mut Env,
        host: &mut H,
    ) -> Result<(), EvalError> {
        self.run_output(code, root, host, false).map(|_| ())
    }

    /// Parses and executes a template source (`<? ... ?>` code blocks,
    /// `<?= expr ?>` output expressions, `<?-` / `-?>` whitespace trimming)
    /// and returns the generated text.
    pub fn run_template<H: Host>(
        &mut self,
        source: &str,
        root: &mut Env,
        host: &mut H,
    ) -> Result<String, EvalError> {
        self.run_output(source, root, host, true)
    }

    fn run_output<H: Host>(
        &mut self,
        code: &str,
        root: &mut Env,
        host: &mut H,
        template: bool,
    ) -> Result<String, EvalError> {
        let key = if template {
            format!("\0template\0{code}")
        } else {
            code.to_string()
        };
        let program = match self.cache.get(&key) {
            Some(p) => p.clone(),
            None => {
                let p = Arc::new(if template {
                    parser::parse_template(code)?
                } else {
                    parser::parse_program(code)?
                });
                self.cache.insert(key, p.clone());
                p
            }
        };
        eval::run(self, &program, root, host)
    }
}
