//! Generic circuit resolution (`ResolveGenerics.java` / HGS generic code).
//!
//! A `.dig` circuit with `<isGeneric>true</isGeneric>` is a template: every
//! element may carry a `generic` HGS script that rewrites the copied circuit
//! (attributes, renamed subcircuits, new wires and new components). The
//! resolver executes those scripts and returns the concrete [`CircuitData`]
//! plus, per element, the argument snapshot handed to nested generic
//! subcircuits.

use crate::keys::{attr_get, attr_set};
use digital_core::attrs::Attrs;
use digital_core::model::CoreError;
use digital_formats::{CircuitData, DigElement, DigWire, Library};
use digital_hgs::{Env, EvalError, Host, ObjRef, Value, Vm};
use std::collections::{BTreeMap, HashMap, HashSet};

/// Java `GenericShape.SIZE` / `ResolveGenerics.SIZE`: coordinate grid unit.
const GRID: i64 = 20;

const ERR_NO_INIT_CODE: &str = "No initialization code for the generic components.";
const ERR_MULTIPLE_INIT_CODES: &str = "Multiple initialization codes for the generic elements.";
const ERR_IN_INIT_CODE: &str = "Error in the analysis of the generic initialization code.";
const ERR_WRITE_GLOBAL: &str = "Global variables can only be written in code components.";

/// A generic circuit resolved into a concrete copy.
#[derive(Clone, Debug)]
pub struct ResolvedCircuit {
    pub circuit: CircuitData,
    /// Parallel to `circuit.elements`: args object cached on the element by
    /// the parent resolution (`GEN_ARGS_KEY`); `None` when the element had no
    /// generic code.
    pub elem_args: Vec<Option<ObjRef>>,
}

#[derive(Clone, Debug, Default)]
struct ArgsData {
    vars: Vec<(String, Value)>,
}

#[derive(Clone, Copy, Debug)]
enum ObjKind {
    /// `Args`: reads fall back through the `args` variable chain.
    Args(u32),
    /// `addComponent` result for a generic subcircuit: plain map with
    /// `:=` declaration allowed, no fallback.
    Ctx(u32),
    /// `AllowSetAttributes` of an element in the circuit being resolved.
    ElemAttrs(usize),
    /// `settings`: `AllowSetAttributes` of the circuit attributes.
    CircuitAttrs,
    /// `Globals`: write-locked after the first `GenericCode` element.
    Global,
}

/// Java `WireConsistencyChecker` + `WireMerger`: merges collinear wires and
/// splits them at endpoints of perpendicular/diagonal wires so T-junctions
/// share endpoints (needed after `addWire` creates bus-like rails).
fn normalize_wires(wires: &[DigWire]) -> Vec<DigWire> {
    let mut hori: BTreeMap<i64, Vec<(i64, i64)>> = BTreeMap::new();
    let mut vert: BTreeMap<i64, Vec<(i64, i64)>> = BTreeMap::new();
    let mut diag: Vec<DigWire> = Vec::new();
    let mut diag_seen: HashSet<((i64, i64), (i64, i64))> = HashSet::new();
    let mut hori_pts: HashSet<(i64, i64)> = HashSet::new();
    let mut vert_pts: HashSet<(i64, i64)> = HashSet::new();
    let mut diag_pts: HashSet<(i64, i64)> = HashSet::new();

    for w in wires {
        if w.p1 == w.p2 {
            continue;
        }
        if w.p1.1 == w.p2.1 {
            hori_pts.insert(w.p1);
            hori_pts.insert(w.p2);
            let (a, b) = (w.p1.0.min(w.p2.0), w.p1.0.max(w.p2.0));
            hori.entry(w.p1.1).or_default().push((a, b));
        } else if w.p1.0 == w.p2.0 {
            vert_pts.insert(w.p1);
            vert_pts.insert(w.p2);
            let (a, b) = (w.p1.1.min(w.p2.1), w.p1.1.max(w.p2.1));
            vert.entry(w.p1.0).or_default().push((a, b));
        } else {
            let key = if w.p1 <= w.p2 {
                (w.p1, w.p2)
            } else {
                (w.p2, w.p1)
            };
            if diag_seen.insert(key) {
                diag.push(*w);
            }
            diag_pts.insert(w.p1);
            diag_pts.insert(w.p2);
        }
    }

    fn merge_intervals(iv: &mut Vec<(i64, i64)>) {
        iv.sort_unstable();
        let mut out: Vec<(i64, i64)> = Vec::with_capacity(iv.len());
        for &(a, b) in iv.iter() {
            if let Some(last) = out.last_mut()
                && a <= last.1
            {
                last.1 = last.1.max(b);
                continue;
            }
            out.push((a, b));
        }
        *iv = out;
    }

    fn split_at(intervals: Vec<(i64, i64)>, cuts: &mut [i64]) -> Vec<(i64, i64)> {
        cuts.sort_unstable();
        let mut out = Vec::new();
        for (a, b) in intervals {
            let mut start = a;
            for &c in cuts.iter() {
                if c > start && c < b {
                    out.push((start, c));
                    start = c;
                }
            }
            out.push((start, b));
        }
        out
    }

    let mut out: Vec<DigWire> = diag;
    for (y, mut iv) in hori {
        merge_intervals(&mut iv);
        let mut cuts: Vec<i64> = vert_pts
            .iter()
            .chain(diag_pts.iter())
            .filter(|(_, py)| *py == y)
            .map(|(px, _)| *px)
            .collect();
        for (a, b) in split_at(iv, &mut cuts) {
            out.push(DigWire {
                p1: (a, y),
                p2: (b, y),
            });
        }
    }
    for (x, mut iv) in vert {
        merge_intervals(&mut iv);
        let mut cuts: Vec<i64> = hori_pts
            .iter()
            .chain(diag_pts.iter())
            .filter(|(px, _)| *px == x)
            .map(|(_, py)| *py)
            .collect();
        for (a, b) in split_at(iv, &mut cuts) {
            out.push(DigWire {
                p1: (x, a),
                p2: (x, b),
            });
        }
    }
    out
}

struct WorkState {
    circuit: CircuitData,
    elem_args: Vec<Option<ObjRef>>,
    globals: Vec<(String, Value)>,
    global_writable: bool,
    cur: usize,
}

/// Generic circuit resolver; owns the host-object / args arenas shared by all
/// resolutions of one model build.
pub struct GenericResolver<'a> {
    library: &'a Library,
    loaded: HashMap<String, CircuitData>,
    objects: Vec<ObjKind>,
    args: Vec<ArgsData>,
    vm: Vm,
}

fn args_err(msg: impl Into<String>) -> CoreError {
    CoreError::new(msg.into())
}

impl<'a> GenericResolver<'a> {
    pub fn new(library: &'a Library) -> Self {
        GenericResolver {
            library,
            loaded: HashMap::new(),
            objects: Vec::new(),
            args: Vec::new(),
            vm: Vm::new(),
        }
    }

    fn push_args(&mut self, kind: fn(u32) -> ObjKind, vars: Vec<(String, Value)>) -> ObjRef {
        let id = self.args.len() as u32;
        self.args.push(ArgsData { vars });
        let oid = self.objects.len() as u32;
        self.objects.push(kind(id));
        ObjRef(oid)
    }

    /// Resolves the top-level circuit. `testcase_generic` is the `generic`
    /// attribute of the `Testcase` (when non-empty); otherwise the enabled
    /// `GenericInitCode` element provides the arguments.
    pub fn resolve_top(
        &mut self,
        circuit: &CircuitData,
        testcase_generic: Option<&str>,
    ) -> Result<ResolvedCircuit, CoreError> {
        let args_obj = match testcase_generic {
            Some(code) => self.eval_args_code(circuit, code)?,
            None => self.eval_init_code(circuit)?,
        };
        self.resolve_with_args(circuit, args_obj)
    }

    /// Resolves a generic child circuit. When `parent_args` is `None` the
    /// child's own element `generic` code is evaluated (empty code yields
    /// empty args), mirroring `createArgsFromParentCircuitEmbedding`.
    pub fn resolve_child(
        &mut self,
        child: &CircuitData,
        parent_args: Option<ObjRef>,
        element_generic: &str,
    ) -> Result<ResolvedCircuit, CoreError> {
        let args_obj = match parent_args {
            Some(o) => o,
            None => self.eval_args_code(child, element_generic)?,
        };
        self.resolve_with_args(child, args_obj)
    }

    fn eval_args_code(&mut self, circuit: &CircuitData, code: &str) -> Result<ObjRef, CoreError> {
        let mut root = Env::new();
        if !code.trim().is_empty() {
            let mut host = DummyHost;
            let GenericResolver { vm, .. } = self;
            vm.run(code, &mut root, &mut host).map_err(|e| {
                args_err(format!(
                    "Error in the evaluation of the generic code of the circuit: {}",
                    e.0
                ))
            })?;
        }
        let _ = circuit;
        Ok(self.push_args(ObjKind::Args, root.vars))
    }

    fn eval_init_code(&mut self, circuit: &CircuitData) -> Result<ObjRef, CoreError> {
        let mut found: Vec<&DigElement> = Vec::new();
        for el in &circuit.elements {
            if el.element_name == "GenericInitCode" && el.attributes.bool_or("enabled", true) {
                found.push(el);
            }
        }
        match found.len() {
            0 => return Err(args_err(ERR_NO_INIT_CODE)),
            1 => {}
            _ => return Err(args_err(ERR_MULTIPLE_INIT_CODES)),
        }
        let code = found[0].attributes.string("generic");
        let mut root = Env::new();
        {
            let mut host = DummyHost;
            let GenericResolver { vm, .. } = self;
            vm.run(&code, &mut root, &mut host)
                .map_err(|_| args_err(ERR_IN_INIT_CODE))?;
        }
        if let Some(origin) = &circuit.origin {
            root.set("baseFile", Value::Str(origin.display().to_string()));
        }
        Ok(self.push_args(ObjKind::Args, root.vars))
    }

    fn resolve_with_args(
        &mut self,
        circuit: &CircuitData,
        args_obj: ObjRef,
    ) -> Result<ResolvedCircuit, CoreError> {
        let base_len = circuit.elements.len();
        let mut work = WorkState {
            circuit: circuit.clone(),
            elem_args: vec![None; base_len],
            globals: Vec::new(),
            global_writable: true,
            cur: 0,
        };

        // Phase A: only `GenericCode` elements.
        for i in 0..base_len {
            if work.circuit.elements[i].element_name != "GenericCode" {
                continue;
            }
            self.handle_element(&mut work, i, args_obj)?;
            // The first code component locks the global map.
            work.global_writable = false;
        }
        work.global_writable = false;
        // Phase B: all remaining elements.
        for i in 0..base_len {
            if work.circuit.elements[i].element_name == "GenericCode" {
                continue;
            }
            self.handle_element(&mut work, i, args_obj)?;
        }

        work.elem_args.resize(work.circuit.elements.len(), None);
        // Java `Circuit.add(newWires)` runs `WireConsistencyChecker` over the
        // whole wire list: collinear wires are merged and split at endpoints of
        // perpendicular / diagonal wires (T-junctions become shared endpoints).
        work.circuit.wires = normalize_wires(&work.circuit.wires);
        Ok(ResolvedCircuit {
            circuit: work.circuit,
            elem_args: work.elem_args,
        })
    }

    fn handle_element(
        &mut self,
        work: &mut WorkState,
        i: usize,
        args_obj: ObjRef,
    ) -> Result<(), CoreError> {
        let name = work.circuit.elements[i].element_name.clone();
        let code_raw = work.circuit.elements[i].attributes.string("generic");
        let code_src = code_raw.trim();
        if code_src.is_empty() {
            return Ok(());
        }
        work.cur = i;

        let is_custom = name.ends_with(".dig");

        // Create the element's root context objects in the arena.
        let mut root = Env::new();
        if let Some(origin) = &work.circuit.origin {
            root.set("baseFile", Value::Str(origin.display().to_string()));
        }
        let settings_obj = {
            let oid = self.objects.len() as u32;
            self.objects.push(ObjKind::CircuitAttrs);
            ObjRef(oid)
        };
        let global_obj = {
            let oid = self.objects.len() as u32;
            self.objects.push(ObjKind::Global);
            ObjRef(oid)
        };
        root.set("settings", Value::Obj(settings_obj));
        root.set("addWire", Value::HostFn(0));
        root.set("addComponent", Value::HostFn(1));
        root.set("global", Value::Obj(global_obj));
        root.set("args", Value::Obj(args_obj));
        if is_custom {
            root.set("setCircuit", Value::HostFn(2));
        } else {
            let this_obj = {
                let oid = self.objects.len() as u32;
                self.objects.push(ObjKind::ElemAttrs(i));
                ObjRef(oid)
            };
            root.set("this", Value::Obj(this_obj));
        }

        let run_result = {
            let GenericResolver {
                library,
                loaded,
                objects,
                args,
                vm,
            } = self;
            let mut host = ResolveHost {
                library,
                loaded,
                objects,
                args,
                work,
                args_obj,
            };
            vm.run(code_src, &mut root, &mut host)
        };
        if let Err(e) = run_result {
            return Err(args_err(format!(
                "Error in the evaluation of the generic code of the circuit. Code\n{code_src}\nat Component: {name} ({})",
                e.0
            )));
        }

        // Cache the root context as the args for nested generic subcircuits.
        let args_ref = self.push_args(ObjKind::Args, root.vars);
        if work.elem_args.len() <= i {
            work.elem_args.resize(i + 1, None);
        }
        work.elem_args[i] = Some(args_ref);
        Ok(())
    }
}

/// Host used only for argument scripts (Testcase / element `generic` code):
/// no host objects or functions are reachable there.
struct DummyHost;

impl Host for DummyHost {
    fn obj_get(&mut self, _obj: ObjRef, _key: &str) -> Result<Value, EvalError> {
        Err(EvalError("object not available".to_string()))
    }
    fn obj_set(&mut self, _obj: ObjRef, _key: &str, _v: Value) -> Result<(), EvalError> {
        Err(EvalError("object not available".to_string()))
    }
    fn obj_declare(&mut self, _obj: ObjRef, _key: &str, _v: Value) -> Result<(), EvalError> {
        Err(EvalError("object not available".to_string()))
    }
    fn call_host(&mut self, _id: u32, _args: &[Value]) -> Result<Value, EvalError> {
        Err(EvalError("function not available".to_string()))
    }
}

struct ResolveHost<'a, 'b> {
    library: &'a Library,
    loaded: &'a mut HashMap<String, CircuitData>,
    objects: &'a mut Vec<ObjKind>,
    args: &'a mut Vec<ArgsData>,
    work: &'b mut WorkState,
    args_obj: ObjRef,
}

impl ResolveHost<'_, '_> {
    fn attrs_mut(&mut self, obj: ObjRef) -> Option<&mut Attrs> {
        match self.objects.get(obj.0 as usize).copied() {
            Some(ObjKind::ElemAttrs(i)) => self
                .work
                .circuit
                .elements
                .get_mut(i)
                .map(|e| &mut e.attributes),
            Some(ObjKind::CircuitAttrs) => Some(&mut self.work.circuit.attributes),
            _ => None,
        }
    }

    fn new_object(&mut self, kind: ObjKind) -> ObjRef {
        let oid = self.objects.len() as u32;
        self.objects.push(kind);
        ObjRef(oid)
    }

    fn is_generic_child(&mut self, name: &str) -> bool {
        if !name.ends_with(".dig") {
            return false;
        }
        if !self.loaded.contains_key(name)
            && let Ok(c) = self.library.load(name)
        {
            self.loaded.insert(name.to_string(), c);
        }
        self.loaded
            .get(name)
            .is_some_and(|c| c.attributes.bool_or("isGeneric", false))
    }
}

impl Host for ResolveHost<'_, '_> {
    fn obj_get(&mut self, obj: ObjRef, key: &str) -> Result<Value, EvalError> {
        let kind = self.objects.get(obj.0 as usize).copied();
        match kind {
            Some(ObjKind::Args(id)) => {
                // Java `Args.hgsMapGet`: look in this context, then walk the
                // `args` chain when the key is not present.
                let mut cur = id;
                for _ in 0..64 {
                    let data = &self.args[cur as usize];
                    if let Some((_, v)) = data.vars.iter().find(|(k, _)| k == key) {
                        return Ok(v.clone());
                    }
                    let parent = data
                        .vars
                        .iter()
                        .find(|(k, _)| k == "args")
                        .map(|(_, v)| v.clone());
                    match parent {
                        Some(Value::Obj(o)) => match self.objects.get(o.0 as usize).copied() {
                            Some(ObjKind::Args(pid)) => cur = pid,
                            _ => return Ok(Value::Null),
                        },
                        _ => return Ok(Value::Null),
                    }
                }
                Ok(Value::Null)
            }
            Some(ObjKind::Ctx(id)) => {
                let data = &self.args[id as usize];
                Ok(data
                    .vars
                    .iter()
                    .find(|(k, _)| k == key)
                    .map(|(_, v)| v.clone())
                    .unwrap_or(Value::Null))
            }
            Some(ObjKind::ElemAttrs(_)) | Some(ObjKind::CircuitAttrs) => {
                let v = match kind {
                    Some(ObjKind::ElemAttrs(i)) => self
                        .work
                        .circuit
                        .elements
                        .get(i)
                        .map(|e| attr_get(&e.attributes, key)),
                    _ => Some(attr_get(&self.work.circuit.attributes, key)),
                };
                Ok(v.unwrap_or(Value::Null))
            }
            Some(ObjKind::Global) => Ok(self
                .work
                .globals
                .iter()
                .find(|(k, _)| k == key)
                .map(|(_, v)| v.clone())
                .unwrap_or(Value::Null)),
            None => Err(EvalError(format!("unknown object {}", obj.0))),
        }
    }

    fn obj_set(&mut self, obj: ObjRef, key: &str, value: Value) -> Result<(), EvalError> {
        let kind = self.objects.get(obj.0 as usize).copied();
        match kind {
            Some(ObjKind::ElemAttrs(_)) | Some(ObjKind::CircuitAttrs) => {
                let cur = self.obj_get(obj, key)?;
                if matches!(cur, Value::Null) {
                    return Err(EvalError(format!("Value '{key}' not declared in struct!")));
                }
                let attrs = self.attrs_mut(obj).expect("attrs object");
                attr_set(attrs, key, &value)
            }
            Some(ObjKind::Global) => {
                let cur = self.obj_get(obj, key)?;
                if matches!(cur, Value::Null) {
                    return Err(EvalError(format!("Value '{key}' not declared in struct!")));
                }
                if !self.work.global_writable {
                    return Err(EvalError(ERR_WRITE_GLOBAL.to_string()));
                }
                if let Some((_, v)) = self.work.globals.iter_mut().find(|(k, _)| k == key) {
                    *v = value;
                    Ok(())
                } else {
                    self.work.globals.push((key.to_string(), value));
                    Ok(())
                }
            }
            Some(ObjKind::Ctx(id)) => {
                let data = &mut self.args[id as usize];
                if let Some((_, v)) = data.vars.iter_mut().find(|(k, _)| k == key) {
                    *v = value;
                    Ok(())
                } else {
                    Err(EvalError(format!("Value '{key}' not declared in struct!")))
                }
            }
            Some(ObjKind::Args(_)) => Err(EvalError(format!(
                "Value '{key}' cannot be written in args!"
            ))),
            None => Err(EvalError(format!("unknown object {}", obj.0))),
        }
    }

    fn obj_declare(&mut self, obj: ObjRef, key: &str, value: Value) -> Result<(), EvalError> {
        let kind = self.objects.get(obj.0 as usize).copied();
        match kind {
            Some(ObjKind::ElemAttrs(_)) | Some(ObjKind::CircuitAttrs) => {
                let cur = self.obj_get(obj, key)?;
                if !matches!(cur, Value::Null) {
                    return Err(EvalError(format!("Value '{key}' redeclared in struct!")));
                }
                let attrs = self.attrs_mut(obj).expect("attrs object");
                attr_set(attrs, key, &value)
            }
            Some(ObjKind::Global) => {
                let cur = self.obj_get(obj, key)?;
                if !matches!(cur, Value::Null) {
                    return Err(EvalError(format!("Value '{key}' redeclared in struct!")));
                }
                if !self.work.global_writable {
                    return Err(EvalError(ERR_WRITE_GLOBAL.to_string()));
                }
                self.work.globals.push((key.to_string(), value));
                Ok(())
            }
            Some(ObjKind::Ctx(id)) => {
                let data = &mut self.args[id as usize];
                if data.vars.iter().any(|(k, _)| k == key) {
                    return Err(EvalError(format!("Value '{key}' redeclared in struct!")));
                }
                data.vars.push((key.to_string(), value));
                Ok(())
            }
            Some(ObjKind::Args(_)) => Err(EvalError(format!(
                "Value '{key}' cannot be declared in args!"
            ))),
            None => Err(EvalError(format!("unknown object {}", obj.0))),
        }
    }

    fn call_host(&mut self, id: u32, args: &[Value]) -> Result<Value, EvalError> {
        match id {
            0 => {
                // addWire(x1, y1, x2, y2)
                if args.len() != 4 {
                    return Err(EvalError("addWire needs 4 arguments".to_string()));
                }
                let mut n = [0i64; 4];
                for (i, a) in args.iter().enumerate() {
                    n[i] = a
                        .as_int()
                        .ok_or_else(|| EvalError("addWire needs numeric arguments".to_string()))?;
                }
                self.work.circuit.wires.push(DigWire {
                    p1: (n[0] * GRID, n[1] * GRID),
                    p2: (n[2] * GRID, n[3] * GRID),
                });
                Ok(Value::Null)
            }
            1 => {
                // addComponent(name, x, y)
                if args.len() != 3 {
                    return Err(EvalError("addComponent needs 3 arguments".to_string()));
                }
                let name = args[0].display_string();
                let x = args[1]
                    .as_int()
                    .ok_or_else(|| EvalError("addComponent needs a numeric x".to_string()))?;
                let y = args[2]
                    .as_int()
                    .ok_or_else(|| EvalError("addComponent needs a numeric y".to_string()))?;
                let idx = self.work.circuit.elements.len();
                self.work.circuit.elements.push(DigElement {
                    element_name: name.clone(),
                    attributes: Attrs::new(),
                    pos: (x * GRID, y * GRID),
                });
                self.work.elem_args.push(None);
                let this_obj = self.new_object(ObjKind::ElemAttrs(idx));
                if self.is_generic_child(&name) {
                    let id = self.args.len() as u32;
                    self.args.push(ArgsData {
                        vars: vec![
                            ("args".to_string(), Value::Obj(self.args_obj)),
                            ("this".to_string(), Value::Obj(this_obj)),
                        ],
                    });
                    let ctx_obj = self.new_object(ObjKind::Ctx(id));
                    let args_obj = self.new_object(ObjKind::Args(id));
                    if self.work.elem_args.len() <= idx {
                        self.work.elem_args.resize(idx + 1, None);
                    }
                    self.work.elem_args[idx] = Some(args_obj);
                    Ok(Value::Obj(ctx_obj))
                } else {
                    Ok(Value::Obj(this_obj))
                }
            }
            2 => {
                // setCircuit(name): renames the current custom element
                if args.len() != 1 {
                    return Err(EvalError("setCircuit needs 1 argument".to_string()));
                }
                let name = args[0].display_string();
                if let Some(el) = self.work.circuit.elements.get_mut(self.work.cur) {
                    el.element_name = name;
                }
                Ok(Value::Null)
            }
            3 => {
                // HGS `loadHex(name, dataBits[, bigEndian])`
                if args.len() < 2 {
                    return Err(EvalError("loadHex needs at least 2 arguments".to_string()));
                }
                let name = args[0].display_string();
                let _data_bits = args[1].as_int().unwrap_or(1);
                let _big_endian = args.get(2).and_then(|v| v.as_bool()).unwrap_or(false);
                let full = resolve_relative(self.work.circuit.origin.as_deref(), &name);
                match crate::builder::read_hex_data_file(&full) {
                    Ok(text) => Ok(Value::Str(text)),
                    Err(e) => Err(EvalError(e.message)),
                }
            }
            4 => {
                // HGS `loadFile(name)`: returns the file text.
                let name = args.first().map(|v| v.display_string()).unwrap_or_default();
                let full = resolve_relative(self.work.circuit.origin.as_deref(), &name);
                match std::fs::read_to_string(&full) {
                    Ok(text) => Ok(Value::Str(text)),
                    Err(e) => Err(EvalError(format!(
                        "error reading the file {}: {e}",
                        full.display()
                    ))),
                }
            }
            other => Err(EvalError(format!("unknown host function {other}"))),
        }
    }
}

/// Resolves `name` relative to the directory of `origin` (the circuit file).
fn resolve_relative(origin: Option<&std::path::Path>, name: &str) -> std::path::PathBuf {
    let p = std::path::Path::new(name);
    if p.is_absolute() {
        return p.to_path_buf();
    }
    match origin.and_then(|o| o.parent()) {
        Some(dir) => dir.join(p),
        None => p.to_path_buf(),
    }
}

/// Parses/serializes values as needed by tests.
#[cfg(test)]
mod tests {
    use super::*;
    use digital_core::attrs::AttrValue;

    fn elem(name: &str, attrs: Attrs) -> DigElement {
        DigElement {
            element_name: name.to_string(),
            attributes: attrs,
            pos: (0, 0),
        }
    }

    #[test]
    fn elem_args_are_none_without_generic_code() {
        let lib = Library::empty();
        let mut r = GenericResolver::new(&lib);
        let circuit = CircuitData {
            version: "1".into(),
            attributes: Attrs::new(),
            elements: vec![elem("Out", Attrs::new())],
            wires: Vec::new(),
            origin: None,
        };
        let a = r.push_args(ObjKind::Args, Vec::new());
        let res = r.resolve_with_args(&circuit, a).unwrap();
        assert_eq!(res.circuit.elements.len(), 1);
        assert!(res.elem_args[0].is_none());
    }

    #[test]
    fn generic_code_sets_attribute_from_init_or_testcase_args() {
        let lib = Library::empty();
        let mut r = GenericResolver::new(&lib);
        let mut init = Attrs::new();
        init.insert("generic", AttrValue::text("addr:=2;"));
        let mut c_attrs = Attrs::new();
        c_attrs.insert("generic", AttrValue::text("this.Value=args.addr;"));
        let circuit = CircuitData {
            version: "1".into(),
            attributes: Attrs::new(),
            elements: vec![elem("GenericInitCode", init), elem("Const", c_attrs)],
            wires: Vec::new(),
            origin: None,
        };
        // Default: enabled GenericInitCode supplies the arguments.
        let res = r.resolve_top(&circuit, None).unwrap();
        assert_eq!(res.circuit.elements[1].attributes.int_or("Value", -1), 2);
        assert!(res.elem_args[1].is_some());
        // Testcase generic code overrides the init code.
        let res = r.resolve_top(&circuit, Some("addr := 3;")).unwrap();
        assert_eq!(res.circuit.elements[1].attributes.int_or("Value", -1), 3);
    }

    #[test]
    fn wire_normalization_merges_and_splits_at_t_junctions() {
        // genReg-style rails: a long vertical wire crossing horizontal stubs.
        let wires = vec![
            DigWire {
                p1: (0, 20),
                p2: (-20, 20),
            },
            DigWire {
                p1: (0, 100),
                p2: (-20, 100),
            },
            DigWire {
                p1: (-20, -80),
                p2: (-20, 260),
            },
        ];
        let out = normalize_wires(&wires);
        // The vertical rail is split at both stub endpoints, so the stubs and
        // the rail segments share endpoints and connect in the netlist.
        let has = |a: (i64, i64), b: (i64, i64)| {
            out.iter()
                .any(|w| (w.p1 == a && w.p2 == b) || (w.p1 == b && w.p2 == a))
        };
        assert!(has((-20, -80), (-20, 20)));
        assert!(has((-20, 20), (-20, 100)));
        assert!(has((-20, 100), (-20, 260)));
        assert!(has((0, 20), (-20, 20)));
        // Collinear touching segments merge into one.
        let merged = normalize_wires(&[
            DigWire {
                p1: (0, 0),
                p2: (20, 0),
            },
            DigWire {
                p1: (20, 0),
                p2: (60, 0),
            },
        ]);
        assert_eq!(merged.len(), 1);
    }

    #[test]
    fn generic_code_adds_components_and_wires() {
        let lib = Library::empty();
        let mut r = GenericResolver::new(&lib);
        let mut code = Attrs::new();
        code.insert(
            "generic",
            AttrValue::text("o:=addComponent(\"Out\",4,2); o.Label=\"Y\"; addWire(0,0,4,2);"),
        );
        let circuit = CircuitData {
            version: "1".into(),
            attributes: Attrs::new(),
            elements: vec![elem("GenericCode", code), elem("Const", Attrs::new())],
            wires: Vec::new(),
            origin: None,
        };
        let res = r.resolve_top(&circuit, Some("")).unwrap();
        assert_eq!(res.circuit.elements.len(), 3);
        assert_eq!(res.circuit.elements[2].element_name, "Out");
        assert_eq!(res.circuit.elements[2].attributes.label(), "Y");
        assert_eq!(res.circuit.elements[2].pos, (80, 40));
        assert_eq!(res.circuit.wires.len(), 1);
        assert_eq!(res.circuit.wires[0].p1, (0, 0));
        assert_eq!(res.circuit.wires[0].p2, (80, 40));
        assert_eq!(res.circuit.elements[1].attributes.int_or("Value", -1), -1);
    }
}
