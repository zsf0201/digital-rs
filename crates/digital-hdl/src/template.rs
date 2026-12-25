//! HGS template host for HDL entity/module templates and stdio wrappers.

use crate::HdlError;
use crate::templates_gen;
use digital_core::attrs::{AttrValue, Attrs};
use digital_core::bits::{decode as bits_decode, mask};
use digital_hgs::{Env, EvalError, Host, ObjRef, Value, Vm};
use std::path::{Path, PathBuf};

const HOST_LOAD_HEX: u32 = 3;
const HOST_LOAD_FILE: u32 = 4;
const HOST_VHDL_REGISTER_GENERIC: u32 = 100;
const HOST_VHDL_GENERIC_TYPE: u32 = 101;
const HOST_VHDL_TYPE: u32 = 102;
const HOST_VHDL_VALUE: u32 = 103;
const HOST_VHDL_ZERO: u32 = 104;

enum ObjKind {
    Elem(Attrs),
    Vhdl,
    Port { name: String, bits: u32 },
}

pub struct TemplateHost {
    objects: Vec<ObjKind>,
    root: Option<PathBuf>,
    vhdl_generics: Vec<(String, String)>,
}

impl TemplateHost {
    pub fn new(root: Option<&Path>) -> Self {
        TemplateHost {
            objects: Vec::new(),
            root: root.map(|p| p.to_path_buf()),
            vhdl_generics: Vec::new(),
        }
    }

    pub fn push_elem(&mut self, attrs: &Attrs) -> ObjRef {
        let id = self.objects.len() as u32;
        self.objects.push(ObjKind::Elem(attrs.clone()));
        ObjRef(id)
    }

    pub fn push_vhdl(&mut self) -> ObjRef {
        let id = self.objects.len() as u32;
        self.objects.push(ObjKind::Vhdl);
        ObjRef(id)
    }

    pub fn push_port(&mut self, name: &str, bits: u32) -> ObjRef {
        let id = self.objects.len() as u32;
        self.objects.push(ObjKind::Port {
            name: name.to_string(),
            bits,
        });
        ObjRef(id)
    }

    pub fn generics(&self) -> &[(String, String)] {
        &self.vhdl_generics
    }

    fn resolve_file(&self, name: &str) -> PathBuf {
        let p = Path::new(name);
        if p.is_absolute() {
            return p.to_path_buf();
        }
        if let Some(root) = &self.root {
            let joined = root.join(p);
            if joined.exists() {
                return joined;
            }
        }
        p.to_path_buf()
    }
}

impl Host for TemplateHost {
    fn obj_get(&mut self, obj: ObjRef, key: &str) -> Result<Value, EvalError> {
        let kind = self
            .objects
            .get(obj.0 as usize)
            .ok_or_else(|| EvalError("invalid object reference".to_string()))?;
        match kind {
            ObjKind::Elem(attrs) => elem_get(attrs, key),
            ObjKind::Vhdl => {
                let id = match key {
                    "registerGeneric" => HOST_VHDL_REGISTER_GENERIC,
                    "genericType" => HOST_VHDL_GENERIC_TYPE,
                    "type" => HOST_VHDL_TYPE,
                    "value" => HOST_VHDL_VALUE,
                    "zero" => HOST_VHDL_ZERO,
                    _ => {
                        return Err(EvalError(format!(
                            "Value '{key}' is not available in the struct!"
                        )));
                    }
                };
                Ok(Value::HostFn(id))
            }
            ObjKind::Port { name, bits } => match key {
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

    fn call_host(&mut self, id: u32, args: &[Value]) -> Result<Value, EvalError> {
        match id {
            HOST_LOAD_FILE => {
                let name = arg_str(args, 0)?;
                let path = self.resolve_file(&name);
                let text = std::fs::read_to_string(&path)
                    .map_err(|_| EvalError(format!("File {} not found!", path.display())))?;
                Ok(Value::Str(text))
            }
            HOST_LOAD_HEX => {
                let name = arg_str(args, 0)?;
                let data_bits = args.get(1).and_then(|v| v.as_int()).unwrap_or(8) as u32;
                let path = self.resolve_file(&name);
                let text = std::fs::read_to_string(&path)
                    .map_err(|_| EvalError(format!("File {} not found!", path.display())))?;
                let vals = parse_hex_file(&text, data_bits);
                Ok(Value::List(vals.into_iter().map(Value::Int).collect()))
            }
            HOST_VHDL_REGISTER_GENERIC => {
                let name = arg_str(args, 0)?;
                let ty = if args.len() == 1 {
                    "integer".to_string()
                } else if args.len() == 2 {
                    arg_str(args, 1)?.to_lowercase()
                } else {
                    return Err(EvalError("wrong number of arguments".to_string()));
                };
                self.vhdl_generics.push((name, ty));
                Ok(Value::Null)
            }
            HOST_VHDL_GENERIC_TYPE => {
                let n = arg_int(args, 0)?;
                if n == 1 {
                    Ok(Value::Str("std_logic".to_string()))
                } else {
                    Ok(Value::Str(
                        "std_logic_vector ((Bits-1) downto 0)".to_string(),
                    ))
                }
            }
            HOST_VHDL_TYPE => {
                let n = arg_int(args, 0)?;
                if n == 1 {
                    Ok(Value::Str("std_logic".to_string()))
                } else {
                    Ok(Value::Str(format!("std_logic_vector ({} downto 0)", n - 1)))
                }
            }
            HOST_VHDL_VALUE => {
                let val = arg_int(args, 0)? as u64;
                let bits = arg_int(args, 1)? as u32;
                Ok(Value::Str(vhdl_value(val, bits)))
            }
            HOST_VHDL_ZERO => {
                let bits = arg_int(args, 0)?;
                if bits == 1 {
                    Ok(Value::Str("'0'".to_string()))
                } else {
                    Ok(Value::Str("(others => '0')".to_string()))
                }
            }
            _ => Err(EvalError(format!("unknown host function {id}"))),
        }
    }
}

fn arg_str(args: &[Value], i: usize) -> Result<String, EvalError> {
    args.get(i)
        .map(|v| v.display_string())
        .ok_or_else(|| EvalError("missing argument".to_string()))
}

fn arg_int(args: &[Value], i: usize) -> Result<i64, EvalError> {
    args.get(i)
        .and_then(|v| v.as_int())
        .ok_or_else(|| EvalError("not a number".to_string()))
}

pub fn vhdl_value(val: u64, bits: u32) -> String {
    let masked = if bits >= 64 { val } else { val & mask(bits) };
    let mut s = format!("{masked:b}");
    if s.len() < bits as usize {
        s = format!("{}{}", "0".repeat(bits as usize - s.len()), s);
    }
    if bits > 1 {
        format!("\"{s}\"")
    } else {
        format!("'{s}'")
    }
}

fn parse_hex_file(text: &str, data_bits: u32) -> Vec<i64> {
    let mut out = Vec::new();
    let mut header = true;
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if header {
            header = false;
            if line.eq_ignore_ascii_case("v2.0 raw") || line.eq_ignore_ascii_case("v2.0") {
                continue;
            }
        }
        for tok in line.split_whitespace() {
            let (count, val) = if let Some(p) = tok.find('*') {
                let c = tok[..p].parse::<usize>().unwrap_or(1);
                (c, &tok[p + 1..])
            } else {
                (1, tok)
            };
            let v = u64::from_str_radix(val.trim_start_matches("0x"), 16).unwrap_or(0);
            let v = if data_bits > 0 && data_bits < 64 {
                v & mask(data_bits)
            } else {
                v
            };
            for _ in 0..count {
                out.push(v as i64);
            }
        }
    }
    // Java `FunctionLoadHex` calls `DataField.trim()`: drop trailing zeros.
    while out.last() == Some(&0) {
        out.pop();
    }
    out
}

fn parse_data_list(attrs: &Attrs) -> Vec<i64> {
    let text = match attrs.get("Data") {
        Some(AttrValue::Tagged { text, .. }) => text.clone(),
        Some(v) => v.as_text().to_string(),
        None => String::new(),
    };
    let mut out = Vec::new();
    for tok in text.split([',', ' ', '\t', '\r', '\n']) {
        let t = tok.trim();
        if t.is_empty() {
            continue;
        }
        let v = bits_decode(t).map(|v| v as i64).unwrap_or(0);
        out.push(v);
    }
    out
}

fn parse_int_text(s: &str) -> Option<i64> {
    let t = s.trim();
    if let Some(h) = t.strip_prefix("0x").or_else(|| t.strip_prefix("0X")) {
        i64::from_str_radix(h, 16).ok()
    } else {
        t.parse::<i64>().ok()
    }
}

fn attr_bool(attrs: &Attrs, key: &str, default: bool) -> bool {
    attrs.bool_or(key, default)
}

fn attr_int(attrs: &Attrs, key: &str, default: i64) -> i64 {
    attrs
        .get_str(key)
        .and_then(parse_int_text)
        .unwrap_or(default)
}

fn attr_str(attrs: &Attrs, key: &str, default: &str) -> String {
    attrs
        .get_str(key)
        .map(|s| s.to_string())
        .unwrap_or_else(|| default.to_string())
}

/// Java `ElementAttributes.hgsMapGet` for the keys used by HDL templates.
pub fn elem_get(attrs: &Attrs, key: &str) -> Result<Value, EvalError> {
    let v = match key {
        "Bits" => Value::Int(attr_int(attrs, key, 1)),
        "Selector Bits" => Value::Int(attr_int(attrs, key, 1)),
        "Signed" => Value::Bool(attr_bool(attrs, key, false)),
        "Default" => Value::Int(attr_int(attrs, key, 0)),
        "Inputs" => Value::Int(attr_int(attrs, key, 2)),
        "inputBits" => Value::Int(attr_int(attrs, key, 8)),
        "outputBits" => Value::Int(attr_int(attrs, key, 16)),
        "AddrBits" => Value::Int(attr_int(attrs, key, 2)),
        "Label" => Value::Str(attr_str(attrs, key, "")),
        "Width" => Value::Int(attr_int(attrs, key, 3)),
        "Data" => Value::List(parse_data_list(attrs).into_iter().map(Value::Int).collect()),
        "invertDriverOutput" => Value::Bool(attr_bool(attrs, key, false)),
        "autoReload" => Value::Bool(attr_bool(attrs, key, false)),
        "lastDataFile" => Value::Str(attr_str(attrs, key, "")),
        "maxValue" => Value::Int(attr_int(attrs, key, 0)),
        "maxCounter" => Value::Int(attr_int(attrs, key, 0)),
        "cascading" => Value::Bool(attr_bool(attrs, key, false)),
        "applicationType" => Value::Str(attr_str(attrs, key, "Generic")),
        "Code" => Value::Str(attr_str(attrs, key, "")),
        "CodeFile" => Value::Str(attr_str(attrs, key, "")),
        "externalInputs" => Value::Str(attr_str(attrs, key, "in")),
        "externalOutputs" => Value::Str(attr_str(attrs, key, "out")),
        "ghdlOptions" => Value::Str(attr_str(attrs, key, "--std=08 --ieee=synopsys")),
        "iverilogOptions" => Value::Str(attr_str(attrs, key, "")),
        "Description" => Value::Str(attr_str(attrs, key, "")),
        "pinNumber" => Value::Str(attr_str(attrs, key, "")),
        "Frequency" => Value::Int(attr_int(attrs, key, 1)),
        "Value" => Value::Int(attr_int(attrs, key, 1)),
        "dipDefault" => Value::Bool(attr_bool(attrs, key, false)),
        "isHighZ" => Value::Bool(attr_bool(attrs, key, false)),
        "invertOutput" => Value::Bool(attr_bool(attrs, key, true)),
        "flipSelPos" => Value::Bool(attr_bool(attrs, key, false)),
        "remainderPositive" => Value::Bool(attr_bool(attrs, key, true)),
        "splitterSpreading" => Value::Int(attr_int(attrs, key, 1)),
        "Input Splitting" => Value::Str(attr_str(attrs, key, "4,4")),
        "Output Splitting" => Value::Str(attr_str(attrs, key, "8")),
        "NetName" => Value::Str(attr_str(attrs, key, "")),
        "rotation" => Value::Int(attrs.rotation()),
        "mirror" => Value::Bool(attrs.mirror()),
        "inverterConfig" => Value::List(
            attrs
                .inverter_config()
                .into_iter()
                .map(Value::Str)
                .collect(),
        ),
        "generic" => Value::Str(attr_str(attrs, key, "")),
        "clockGenerator" => {
            let s = attrs.get_str(key).ok_or_else(|| {
                EvalError(format!("Value '{key}' is not available in the struct!"))
            })?;
            Value::Str(s.to_string())
        }
        _ => match attrs.get(key) {
            Some(v) => {
                let s = v.as_text().trim();
                if s.eq_ignore_ascii_case("true") {
                    Value::Bool(true)
                } else if s.eq_ignore_ascii_case("false") {
                    Value::Bool(false)
                } else if let Some(n) = parse_int_text(s) {
                    Value::Int(n)
                } else {
                    Value::Str(v.as_text().to_string())
                }
            }
            None => {
                return Err(EvalError(format!(
                    "Value '{key}' is not available in the struct!"
                )));
            }
        },
    };
    Ok(v)
}

pub fn translate_hgs_error(e: EvalError) -> HdlError {
    let msg = e.0;
    let (base, suffix) = match msg.find("; line ") {
        Some(i) => (&msg[..i], &msg[i..]),
        None => (msg.as_str(), ""),
    };
    let translated = match base {
        "err_counterNeedsMoreBits" => "Counter needs at least 2 bits!",
        "err_romNeedsALabelToBeExported" => "A ROM needs a label to be exported!",
        "err_lutNeedsALabelToBeExported" => "A LUT needs a label to be exported!",
        "err_canOnlyExportExternalVHDL" => "Only GHDL external components can be exported as VHDL!",
        "err_canOnlyExportExternalVerilog" => {
            "Only Icarus Verilog external components can be exported as Verilog!"
        }
        _ => return HdlError::new(msg),
    };
    HdlError::new(format!("{translated}{suffix}"))
}

#[derive(Debug)]
pub struct VhdlTemplateResult {
    pub code: String,
    pub entity_name: String,
    pub generics: Vec<(String, String)>,
}

pub fn eval_vhdl_template(
    element_name: &str,
    attrs: &Attrs,
    root: Option<&Path>,
    vm: &mut Vm,
) -> Result<VhdlTemplateResult, HdlError> {
    let source = templates_gen::vhdl_template(element_name)
        .ok_or_else(|| HdlError::new(format!("No VHDL entity for element {element_name}!")))?;
    let mut host = TemplateHost::new(root);
    let elem = host.push_elem(attrs);
    let vhdl = host.push_vhdl();
    let mut env = Env::new();
    env.set("elem", Value::Obj(elem));
    env.set("vhdl", Value::Obj(vhdl));
    let code = vm
        .run_template(source, &mut env, &mut host)
        .map_err(translate_hgs_error)?;
    let entity_name = match env.get("entityName") {
        Some(Value::Str(s)) => s.clone(),
        Some(v) => v.display_string(),
        None => format!("DIG_{element_name}"),
    };
    Ok(VhdlTemplateResult {
        code,
        entity_name,
        generics: host.generics().to_vec(),
    })
}

#[derive(Debug)]
pub struct VerilogTemplateResult {
    pub code: String,
    pub module_name: String,
    pub generics: Vec<String>,
}

pub fn eval_verilog_template(
    element_name: &str,
    attrs: &Attrs,
    root: Option<&Path>,
    vm: &mut Vm,
    inputs: &[(String, u32)],
    outputs: &[(String, u32)],
) -> Result<VerilogTemplateResult, HdlError> {
    let source = templates_gen::verilog_template(element_name)
        .ok_or_else(|| HdlError::new(format!("No Verilog module for element {element_name}!")))?;
    let mut host = TemplateHost::new(root);
    let elem = host.push_elem(attrs);
    let inp: Vec<Value> = inputs
        .iter()
        .map(|(n, b)| Value::Obj(host.push_port(n, *b)))
        .collect();
    let outp: Vec<Value> = outputs
        .iter()
        .map(|(n, b)| Value::Obj(host.push_port(n, *b)))
        .collect();
    let mut env = Env::new();
    env.set("moduleName", Value::Str(format!("DIG_{element_name}")));
    env.set("generics", Value::List(Vec::new()));
    env.set("elem", Value::Obj(elem));
    env.set("inp", Value::List(inp));
    env.set("outp", Value::List(outp));
    let code = vm
        .run_template(source, &mut env, &mut host)
        .map_err(translate_hgs_error)?;
    let module_name = match env.get("moduleName") {
        Some(Value::Str(s)) => s.clone(),
        Some(v) => v.display_string(),
        None => format!("DIG_{element_name}"),
    };
    let generics = match env.get("generics") {
        Some(Value::List(l)) => l.iter().map(|v| v.display_string()).collect(),
        _ => Vec::new(),
    };
    Ok(VerilogTemplateResult {
        code,
        module_name,
        generics,
    })
}

pub fn eval_vhdl_stdio_template(
    entity_name: &str,
    code: &str,
    inputs: &[(String, u32)],
    outputs: &[(String, u32)],
    root: Option<&Path>,
    vm: &mut Vm,
) -> Result<String, HdlError> {
    let mut host = TemplateHost::new(root);
    let inp: Vec<Value> = inputs
        .iter()
        .map(|(n, b)| Value::Obj(host.push_port(n, *b)))
        .collect();
    let outp: Vec<Value> = outputs
        .iter()
        .map(|(n, b)| Value::Obj(host.push_port(n, *b)))
        .collect();
    let mut env = Env::new();
    env.set("entityName", Value::Str(entity_name.to_string()));
    env.set("code", Value::Str(code.to_string()));
    env.set("inputs", Value::List(inp));
    env.set("outputs", Value::List(outp));
    vm.run_template(templates_gen::VHDL_STDIO_TEMPLATE, &mut env, &mut host)
        .map_err(translate_hgs_error)
}

pub fn eval_verilog_stdio_template(
    module_name: &str,
    code: &str,
    inputs: &[(String, u32)],
    outputs: &[(String, u32)],
    root: Option<&Path>,
    vm: &mut Vm,
) -> Result<String, HdlError> {
    let mut host = TemplateHost::new(root);
    let inp: Vec<Value> = inputs
        .iter()
        .map(|(n, b)| Value::Obj(host.push_port(n, *b)))
        .collect();
    let outp: Vec<Value> = outputs
        .iter()
        .map(|(n, b)| Value::Obj(host.push_port(n, *b)))
        .collect();
    let mut env = Env::new();
    env.set("moduleName", Value::Str(module_name.to_string()));
    env.set("code", Value::Str(code.to_string()));
    env.set("inputs", Value::List(inp));
    env.set("outputs", Value::List(outp));
    vm.run_template(templates_gen::VERILOG_STDIO_TEMPLATE, &mut env, &mut host)
        .map_err(translate_hgs_error)
}

/// Formats a generic value for VHDL (`VHDLTemplateFunctions.Generic.format`).
pub fn format_vhdl_generic(attrs: &Attrs, name: &str, ty: &str) -> Result<String, HdlError> {
    let v = elem_get(attrs, name).map_err(translate_hgs_error)?;
    match ty {
        "integer" => {
            let n = v
                .as_int()
                .ok_or_else(|| HdlError::new(format!("generic {name} is not an integer")))?;
            Ok(n.to_string())
        }
        "real" => match v {
            Value::Double(d) => Ok(format!("{d}")),
            Value::Int(i) => Ok(format!("{i}")),
            _ => Err(HdlError::new(format!("generic {name} is not a real"))),
        },
        "std_logic" => {
            let b = match v {
                Value::Bool(b) => b,
                Value::Int(i) => i != 0,
                _ => return Err(HdlError::new(format!("generic {name} is not a boolean"))),
            };
            Ok(format!("'{}'", if b { 1 } else { 0 }))
        }
        other => Err(HdlError::new(format!(
            "type {other} not allowed as generic"
        ))),
    }
}

/// Formats a generic value for Verilog (`VerilogTemplate.writeGenericMap`).
pub fn format_verilog_generic(attrs: &Attrs, name: &str) -> Result<String, HdlError> {
    let v = elem_get(attrs, name).map_err(translate_hgs_error)?;
    Ok(match v {
        Value::Bool(b) => {
            if b {
                "1".to_string()
            } else {
                "0".to_string()
            }
        }
        other => other.display_string(),
    })
}
