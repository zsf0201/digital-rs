//! Shared mock host and helpers for the integration tests.
#![allow(dead_code)]

use std::collections::HashMap;

use digital_hgs::{Env, EvalError, Host, ObjRef, Value, Vm};

pub const FN_ADD_WIRE: u32 = 1;
pub const FN_ADD_COMPONENT: u32 = 2;
pub const FN_SET_CIRCUIT: u32 = 3;
pub const FN_RECORD: u32 = 4;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ObjKind {
    /// Behaves like Java's `AllowSetAttributes`: known keys always exist.
    Attrs,
    /// Generic sub-circuit arguments (`Context` returned by `addComponent`):
    /// only what was explicitly declared is present.
    CompArgs,
    /// `Args`: reads fall back to the parent `Args` object, like
    /// `ResolveGenerics.Args.hgsMapGet`.
    Args {
        parent: Option<ObjRef>,
    },
    Global,
}

#[derive(Debug)]
pub struct MockHost {
    kinds: Vec<ObjKind>,
    maps: Vec<HashMap<String, Value>>,
    pub components: Vec<(ObjRef, String, i64, i64)>,
    pub wires: Vec<(i64, i64, i64, i64)>,
    pub set_circuit: Vec<String>,
    pub gets: Vec<(ObjRef, String)>,
    pub sets: Vec<(ObjRef, String, Value)>,
    pub declares: Vec<(ObjRef, String, Value)>,
    pub recorded: Vec<Vec<Value>>,
}

fn attrs_defaults() -> Vec<(&'static str, Value)> {
    vec![
        ("Label", Value::Str(String::new())),
        ("Bits", Value::Int(1)),
        ("Inputs", Value::Int(2)),
        ("Value", Value::Int(0)),
        ("Default", Value::Int(0)),
        ("Size", Value::Int(1)),
        ("rotation", Value::Int(0)),
        ("Color", Value::Int(0)),
        ("Width", Value::Int(3)),
        ("NetName", Value::Str(String::new())),
        ("Input Splitting", Value::Str("4,4".to_string())),
        ("Output Splitting", Value::Str("8".to_string())),
        ("enabled", Value::Bool(true)),
    ]
}

impl MockHost {
    pub fn new() -> Self {
        MockHost {
            kinds: Vec::new(),
            maps: Vec::new(),
            components: Vec::new(),
            wires: Vec::new(),
            set_circuit: Vec::new(),
            gets: Vec::new(),
            sets: Vec::new(),
            declares: Vec::new(),
            recorded: Vec::new(),
        }
    }

    fn alloc(&mut self, kind: ObjKind, defaults: Vec<(&str, Value)>) -> ObjRef {
        let id = self.kinds.len() as u32;
        self.kinds.push(kind);
        let map = defaults
            .into_iter()
            .map(|(k, v)| (k.to_string(), v))
            .collect();
        self.maps.push(map);
        ObjRef(id)
    }

    /// A fresh object behaving like an element's `AllowSetAttributes`.
    pub fn attrs(&mut self) -> ObjRef {
        self.alloc(ObjKind::Attrs, attrs_defaults())
    }

    /// A fresh generic sub-circuit argument context.
    pub fn comp_args(&mut self) -> ObjRef {
        self.alloc(ObjKind::CompArgs, Vec::new())
    }

    /// A root `Args` object.
    pub fn args(&mut self, values: &[(&str, Value)]) -> ObjRef {
        let defaults: Vec<(&str, Value)> = values.to_vec();
        self.alloc(ObjKind::Args { parent: None }, defaults)
    }

    /// An `Args` object whose lookups fall back to `parent`.
    pub fn child_args(&mut self, parent: ObjRef, values: &[(&str, Value)]) -> ObjRef {
        let defaults: Vec<(&str, Value)> = values.to_vec();
        self.alloc(
            ObjKind::Args {
                parent: Some(parent),
            },
            defaults,
        )
    }

    pub fn global(&mut self) -> ObjRef {
        self.alloc(ObjKind::Global, Vec::new())
    }

    /// Value stored for `key` in object `obj` (ignoring parent fallback).
    pub fn value(&self, obj: ObjRef, key: &str) -> Option<&Value> {
        self.maps[obj.0 as usize].get(key)
    }

    pub fn values(&self, obj: ObjRef) -> &HashMap<String, Value> {
        &self.maps[obj.0 as usize]
    }

    pub fn kind(&self, obj: ObjRef) -> ObjKind {
        self.kinds[obj.0 as usize]
    }

    /// Directly stores a value in object `obj` (e.g. parent `Args` updated
    /// after a child `Args` was created).
    pub fn put(&mut self, obj: ObjRef, key: &str, value: Value) {
        self.maps[obj.0 as usize].insert(key.to_string(), value);
    }
}

fn arg_int(v: &Value) -> i64 {
    v.as_int()
        .unwrap_or_else(|| panic!("expected int arg, got {v:?}"))
}

fn arg_str(v: &Value) -> String {
    v.as_str()
        .unwrap_or_else(|| panic!("expected string arg, got {v:?}"))
        .to_string()
}

impl Host for MockHost {
    fn obj_get(&mut self, obj: ObjRef, key: &str) -> Result<Value, EvalError> {
        self.gets.push((obj, key.to_string()));
        let mut cur = obj;
        loop {
            if let Some(v) = self.maps[cur.0 as usize].get(key) {
                return Ok(v.clone());
            }
            match self.kinds[cur.0 as usize] {
                ObjKind::Args { parent: Some(p) } => cur = p,
                _ => return Ok(Value::Null),
            }
        }
    }

    fn obj_set(&mut self, obj: ObjRef, key: &str, value: Value) -> Result<(), EvalError> {
        self.sets.push((obj, key.to_string(), value.clone()));
        self.maps[obj.0 as usize].insert(key.to_string(), value);
        Ok(())
    }

    fn obj_declare(&mut self, obj: ObjRef, key: &str, value: Value) -> Result<(), EvalError> {
        self.declares.push((obj, key.to_string(), value.clone()));
        self.maps[obj.0 as usize].insert(key.to_string(), value);
        Ok(())
    }

    fn call_host(&mut self, id: u32, args: &[Value]) -> Result<Value, EvalError> {
        match id {
            FN_ADD_WIRE => {
                // addWire(x1, y1, x2, y2)
                assert_eq!(args.len(), 4, "addWire expects 4 arguments");
                let (x1, y1, x2, y2) = (
                    arg_int(&args[0]),
                    arg_int(&args[1]),
                    arg_int(&args[2]),
                    arg_int(&args[3]),
                );
                self.wires.push((x1, y1, x2, y2));
                Ok(Value::Null)
            }
            FN_ADD_COMPONENT => {
                // addComponent(name, x, y) -> new element object
                assert_eq!(args.len(), 3, "addComponent expects 3 arguments");
                let name = arg_str(&args[0]);
                let x = arg_int(&args[1]);
                let y = arg_int(&args[2]);
                let obj = if name.ends_with(".dig") {
                    self.comp_args()
                } else {
                    self.attrs()
                };
                self.components.push((obj, name, x, y));
                Ok(Value::Obj(obj))
            }
            FN_SET_CIRCUIT => {
                assert_eq!(args.len(), 1, "setCircuit expects 1 argument");
                self.set_circuit.push(arg_str(&args[0]));
                Ok(Value::Null)
            }
            FN_RECORD => {
                self.recorded.push(args.to_vec());
                Ok(Value::Int(args.len() as i64))
            }
            other => Err(EvalError(format!("unknown host function {other}"))),
        }
    }
}

/// Environment as `ResolveGenerics.createContext` sets it up, for non-custom
/// elements (`this` instead of `setCircuit`): `args`, `addWire`,
/// `addComponent`, `global`, `this`.
pub fn env_with_this(host: &mut MockHost, args: ObjRef) -> (Env, ObjRef) {
    let this = host.attrs();
    let global = host.global();
    let mut env = Env::new();
    env.set("args", Value::Obj(args));
    env.set("addWire", Value::HostFn(FN_ADD_WIRE));
    env.set("addComponent", Value::HostFn(FN_ADD_COMPONENT));
    env.set("global", Value::Obj(global));
    env.set("this", Value::Obj(this));
    (env, this)
}

/// Environment for custom `.dig` elements: `args`, `addWire`,
/// `addComponent`, `global`, `setCircuit` (no `this`).
pub fn env_for_custom(host: &mut MockHost, args: ObjRef) -> (Env, ObjRef) {
    let global = host.global();
    let mut env = Env::new();
    env.set("args", Value::Obj(args));
    env.set("addWire", Value::HostFn(FN_ADD_WIRE));
    env.set("addComponent", Value::HostFn(FN_ADD_COMPONENT));
    env.set("global", Value::Obj(global));
    env.set("setCircuit", Value::HostFn(FN_SET_CIRCUIT));
    (env, global)
}

/// Minimal environment: `args` + host functions.
pub fn env_with_args(args: ObjRef) -> Env {
    let mut env = Env::new();
    env.set("args", Value::Obj(args));
    env.set("addWire", Value::HostFn(FN_ADD_WIRE));
    env.set("addComponent", Value::HostFn(FN_ADD_COMPONENT));
    env.set("setCircuit", Value::HostFn(FN_SET_CIRCUIT));
    env
}

/// Runs `code` on a fresh VM with a fresh [`Env`] (no args).
pub fn run_fresh(code: &str) -> Result<(Env, MockHost), EvalError> {
    let mut host = MockHost::new();
    let mut env = Env::new();
    let mut vm = Vm::new();
    vm.run(code, &mut env, &mut host)?;
    Ok((env, host))
}

/// Runs `code` with `args` bound in the root scope.
pub fn run_with_args(code: &str, args: &[(&str, Value)]) -> Result<(Env, MockHost), EvalError> {
    let mut host = MockHost::new();
    let args_obj = host.args(args);
    let mut env = env_with_args(args_obj);
    let mut vm = Vm::new();
    vm.run(code, &mut env, &mut host)?;
    Ok((env, host))
}

/// Expects `code` to evaluate without error and returns the root env.
pub fn must_run(code: &str) -> Env {
    match run_fresh(code) {
        Ok((env, _)) => env,
        Err(e) => panic!("code failed: {e}\n--- code ---\n{code}"),
    }
}

/// Expects `code` to fail and returns the error.
pub fn must_err(code: &str) -> EvalError {
    match run_fresh(code) {
        Ok((env, _)) => panic!("expected error, got env {env:?}\n--- code ---\n{code}"),
        Err(e) => e,
    }
}

/// Expects `code` (with `args`) to fail and returns the error.
pub fn must_err_with_args(code: &str, args: &[(&str, Value)]) -> EvalError {
    match run_with_args(code, args) {
        Ok((env, _)) => panic!("expected error, got env {env:?}\n--- code ---\n{code}"),
        Err(e) => e,
    }
}

pub fn int_var(env: &Env, name: &str) -> i64 {
    match env.get(name) {
        Some(Value::Int(v)) => *v,
        other => panic!("expected Int variable '{name}', got {other:?}"),
    }
}

pub fn text_var(env: &Env, name: &str) -> String {
    match env.get(name) {
        Some(Value::Str(s)) => s.clone(),
        other => panic!("expected Str variable '{name}', got {other:?}"),
    }
}

pub fn bool_var(env: &Env, name: &str) -> bool {
    match env.get(name) {
        Some(Value::Bool(b)) => *b,
        other => panic!("expected Bool variable '{name}', got {other:?}"),
    }
}
