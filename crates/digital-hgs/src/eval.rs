//! Evaluator for HGS, ported from `de.neemann.digital.hdl.hgs.Context`,
//! `Parser` statement closures and the built-in functions.

use std::sync::Arc;

use crate::ast::{Closure, Expr, FuncDef, Ref, RefPart, Stmt};
use crate::ops::{self, class_name, text_of, to_bool, to_double, to_int, to_long};
use crate::{Env, EvalError, Host, Value, Vm};

/// First id of the interpreter's own built-in functions inside
/// [`Value::HostFn`]. Host supplied function ids should stay below this
/// range (all ids below `0x4000_0000` are passed to [`Host::call_host`]).
pub(crate) const BUILTIN_BASE: u32 = 0x4000_0000;
/// First id of HGS-defined first-class functions inside [`Value::HostFn`].
pub(crate) const VM_FN_BASE: u32 = 0x8000_0000;
const TAG_MASK: u32 = 0xC000_0000;
const INDEX_MASK: u32 = 0x3FFF_FFFF;

struct BuiltinDef {
    name: &'static str,
    /// Required argument count; `-1` means any number.
    arity: i32,
}

const BUILTINS: &[BuiltinDef] = &[
    BuiltinDef {
        name: "bitsNeededFor",
        arity: 1,
    },
    BuiltinDef {
        name: "ceil",
        arity: 1,
    },
    BuiltinDef {
        name: "floor",
        arity: 1,
    },
    BuiltinDef {
        name: "round",
        arity: 1,
    },
    BuiltinDef {
        name: "random",
        arity: 1,
    },
    BuiltinDef {
        name: "float",
        arity: 1,
    },
    BuiltinDef {
        name: "int",
        arity: 1,
    },
    BuiltinDef {
        name: "min",
        arity: -1,
    },
    BuiltinDef {
        name: "max",
        arity: -1,
    },
    BuiltinDef {
        name: "abs",
        arity: 1,
    },
    BuiltinDef {
        name: "log",
        arity: 1,
    },
    BuiltinDef {
        name: "isPresent",
        arity: 1,
    },
    BuiltinDef {
        name: "panic",
        arity: -1,
    },
    BuiltinDef {
        name: "sizeOf",
        arity: 1,
    },
    BuiltinDef {
        name: "startsWith",
        arity: 2,
    },
    BuiltinDef {
        name: "splitString",
        arity: 1,
    },
    BuiltinDef {
        name: "identifier",
        arity: 1,
    },
    BuiltinDef {
        name: "loadHex",
        arity: -1,
    },
    BuiltinDef {
        name: "loadFile",
        arity: 1,
    },
    BuiltinDef {
        name: "print",
        arity: -1,
    },
    BuiltinDef {
        name: "println",
        arity: -1,
    },
    BuiltinDef {
        name: "printf",
        arity: -1,
    },
    BuiltinDef {
        name: "format",
        arity: -1,
    },
    BuiltinDef {
        name: "output",
        arity: 0,
    },
];

/// Returns the callable id of a built-in function (if `name` is one).
pub(crate) fn builtin_id(name: &str) -> Option<u32> {
    BUILTINS
        .iter()
        .position(|b| b.name == name)
        .map(|i| BUILTIN_BASE | i as u32)
}

fn builtin_index(id: u32) -> Option<usize> {
    if id & TAG_MASK != BUILTIN_BASE {
        return None;
    }
    let idx = (id & INDEX_MASK) as usize;
    if idx < BUILTINS.len() {
        Some(idx)
    } else {
        None
    }
}

fn is_vm_fn(id: u32) -> bool {
    id & TAG_MASK == VM_FN_BASE
}

impl Vm {
    pub(crate) fn alloc_closure(
        &mut self,
        func: Arc<FuncDef>,
        captured: Vec<Vec<(String, Value)>>,
        name: Option<String>,
    ) -> u32 {
        let id = VM_FN_BASE | (self.next_fn & INDEX_MASK);
        self.next_fn = self.next_fn.wrapping_add(1);
        self.funcs.insert(
            id,
            Arc::new(Closure {
                func,
                captured,
                name,
            }),
        );
        id
    }

    /// Simple xorshift64 generator used by the `random` built-in.
    pub(crate) fn next_rand(&mut self) -> u64 {
        let mut x = self.rng;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.rng = x;
        x
    }
}

enum Flow {
    Normal,
    Return(Value),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum AssignKind {
    Declare,
    Set,
}

/// Entry point used by [`Vm::run`]: executes a parsed program with `root` as
/// the root scope.
pub(crate) fn run<H: Host>(
    vm: &mut Vm,
    program: &[Stmt],
    root: &mut Env,
    host: &mut H,
) -> Result<String, EvalError> {
    let root_vars = std::mem::take(&mut root.vars);
    let mut rt = Runtime {
        vm,
        host,
        frames: vec![root_vars],
        output: String::new(),
    };
    let res = rt.exec_stmts(program);
    let mut frames = std::mem::take(&mut rt.frames);
    root.vars = frames.drain(..).next().unwrap_or_default();
    match res? {
        Flow::Normal => Ok(rt.output),
        Flow::Return(_) => Err(EvalError(
            "The return statement is allowed only in a function!".to_string(),
        )),
    }
}

struct Runtime<'a, H: Host> {
    vm: &'a mut Vm,
    host: &'a mut H,
    /// Scope chain; `frames[0]` is the root scope (the caller's [`Env`]) and
    /// `frames.last()` is the current scope.
    frames: Vec<Vec<(String, Value)>>,
    /// Template / `print` output buffer.
    output: String,
}

fn has_line_suffix(s: &str) -> bool {
    if let Some(pos) = s.rfind("; line ") {
        let rest = &s[pos + 7..];
        !rest.is_empty() && rest.chars().all(|c| c.is_ascii_digit())
    } else {
        false
    }
}

fn with_line(err: EvalError, line: u32) -> EvalError {
    if has_line_suffix(&err.0) {
        err
    } else {
        EvalError(format!("{}; line {line}", err.0))
    }
}

impl<H: Host> Runtime<'_, H> {
    // ---- scope handling -------------------------------------------------

    fn lookup_frames(&self, name: &str) -> Option<Value> {
        for frame in self.frames.iter().rev() {
            if let Some((_, v)) = frame.iter().find(|(k, _)| k == name) {
                return Some(v.clone());
            }
        }
        None
    }

    fn get_var(&self, name: &str) -> Result<Value, EvalError> {
        if let Some(v) = self.lookup_frames(name) {
            Ok(v)
        } else if let Some(id) = builtin_id(name) {
            Ok(Value::HostFn(id))
        } else {
            Err(EvalError(format!("Variable not found: {name}")))
        }
    }

    fn declare_var(&mut self, name: &str, val: Value, root: bool) -> Result<(), EvalError> {
        let idx = if root {
            0
        } else {
            self.frames.len().saturating_sub(1)
        };
        let frame = &mut self.frames[idx];
        if frame.iter().any(|(k, _)| k == name) {
            return Err(EvalError(format!("Variable '{name}' already declared!")));
        }
        frame.push((name.to_string(), val));
        Ok(())
    }

    fn set_var(&mut self, name: &str, val: Value) -> Result<(), EvalError> {
        for frame in self.frames.iter_mut().rev() {
            if let Some((_, slot)) = frame.iter_mut().find(|(k, _)| k == name) {
                let old_class = class_name(slot);
                let new_class = class_name(&val);
                if old_class != new_class {
                    return Err(EvalError(format!(
                        "Variable '{name}' has wrong type. Needs to be {old_class}, is {new_class}"
                    )));
                }
                *slot = val;
                return Ok(());
            }
        }
        Err(EvalError(format!("Variable '{name}' not declared!")))
    }

    // ---- statement execution -------------------------------------------

    fn exec_stmts(&mut self, stmts: &[Stmt]) -> Result<Flow, EvalError> {
        for s in stmts {
            match self.exec_stmt(s)? {
                Flow::Normal => {}
                Flow::Return(v) => return Ok(Flow::Return(v)),
            }
        }
        Ok(Flow::Normal)
    }

    fn exec_stmt(&mut self, s: &Stmt) -> Result<Flow, EvalError> {
        match s {
            Stmt::Empty => Ok(Flow::Normal),
            Stmt::Decl { export, r, expr } => {
                let val = self.eval(expr)?;
                if *export {
                    if !r.parts.is_empty() {
                        return Err(EvalError("export not allowed here!".to_string()));
                    }
                    self.declare_var(&r.base, val, true)?;
                } else if r.parts.is_empty() {
                    self.declare_var(&r.base, val, false)?;
                } else {
                    self.assign_ref(r, AssignKind::Declare, val)?;
                }
                Ok(Flow::Normal)
            }
            Stmt::Assign { r, expr } => {
                let val = self.eval(expr)?;
                if matches!(val, Value::Null) {
                    return Err(EvalError("There is no value to assign!".to_string()));
                }
                self.assign_ref(r, AssignKind::Set, val)?;
                Ok(Flow::Normal)
            }
            Stmt::Inc(r) => {
                self.inc_dec(r, 1)?;
                Ok(Flow::Normal)
            }
            Stmt::Dec(r) => {
                self.inc_dec(r, -1)?;
                Ok(Flow::Normal)
            }
            Stmt::ExprRef(r) => {
                self.eval_ref(r)?;
                Ok(Flow::Normal)
            }
            Stmt::Block(stmts) => self.exec_stmts(stmts),
            Stmt::If { cond, then, els } => {
                // Java evaluates the condition and executes the branch in the
                // same fresh child context.
                self.frames.push(Vec::new());
                let res = self.exec_if(cond, then, els.as_deref());
                self.frames.pop();
                res
            }
            Stmt::For {
                init,
                cond,
                inc,
                body,
            } => {
                self.frames.push(Vec::new());
                let res = self.exec_for(init, cond, inc, body);
                self.frames.pop();
                res
            }
            Stmt::While { cond, body } => self.exec_while(cond, body),
            Stmt::Repeat { body, cond } => self.exec_repeat(body, cond),
            Stmt::FuncDecl { name, func } => {
                let id =
                    self.vm
                        .alloc_closure(func.clone(), self.frames.clone(), Some(name.clone()));
                self.declare_var(name, Value::HostFn(id), false)?;
                Ok(Flow::Normal)
            }
            Stmt::Return(expr) => {
                let v = self.eval(expr)?;
                Ok(Flow::Return(v))
            }
            Stmt::PrintText(text) => {
                self.output.push_str(text);
                Ok(Flow::Normal)
            }
            Stmt::PrintExpr(expr) => {
                let v = self.eval(expr)?;
                if matches!(v, Value::Null) {
                    return Err(EvalError("null value used as a string".to_string()));
                }
                self.output.push_str(&v.display_string());
                Ok(Flow::Normal)
            }
            Stmt::Line(line, inner) => match self.exec_stmt(inner) {
                Ok(flow) => Ok(flow),
                Err(e) => Err(with_line(e, *line)),
            },
        }
    }

    fn exec_if(&mut self, cond: &Expr, then: &Stmt, els: Option<&Stmt>) -> Result<Flow, EvalError> {
        let c = self.eval(cond)?;
        if to_bool(&c)? {
            self.exec_stmt(then)
        } else if let Some(e) = els {
            self.exec_stmt(e)
        } else {
            Ok(Flow::Normal)
        }
    }

    fn exec_for(
        &mut self,
        init: &Stmt,
        cond: &Expr,
        inc: &Stmt,
        body: &Stmt,
    ) -> Result<Flow, EvalError> {
        if let Flow::Return(v) = self.exec_stmt(init)? {
            return Ok(Flow::Return(v));
        }
        loop {
            let c = self.eval(cond)?;
            if !to_bool(&c)? {
                break;
            }
            self.frames.push(Vec::new());
            let res = self.exec_stmt(body);
            self.frames.pop();
            if let Flow::Return(v) = res? {
                return Ok(Flow::Return(v));
            }
            if let Flow::Return(v) = self.exec_stmt(inc)? {
                return Ok(Flow::Return(v));
            }
        }
        Ok(Flow::Normal)
    }

    fn exec_while(&mut self, cond: &Expr, body: &Stmt) -> Result<Flow, EvalError> {
        loop {
            let c = self.eval(cond)?;
            if !to_bool(&c)? {
                break;
            }
            self.frames.push(Vec::new());
            let res = self.exec_stmt(body);
            self.frames.pop();
            if let Flow::Return(v) = res? {
                return Ok(Flow::Return(v));
            }
        }
        Ok(Flow::Normal)
    }

    fn exec_repeat(&mut self, body: &Stmt, cond: &Expr) -> Result<Flow, EvalError> {
        loop {
            self.frames.push(Vec::new());
            let res = self.exec_stmt(body);
            self.frames.pop();
            if let Flow::Return(v) = res? {
                return Ok(Flow::Return(v));
            }
            let c = self.eval(cond)?;
            if to_bool(&c)? {
                break;
            }
        }
        Ok(Flow::Normal)
    }

    fn inc_dec(&mut self, r: &Ref, delta: i64) -> Result<(), EvalError> {
        let old = self.eval_ref(r)?;
        let n = to_long(&old)?;
        let new = if delta > 0 {
            n.wrapping_add(1)
        } else {
            n.wrapping_sub(1)
        };
        self.assign_ref(r, AssignKind::Set, Value::Int(new))
    }

    // ---- references ------------------------------------------------------

    fn eval_ref(&mut self, r: &Ref) -> Result<Value, EvalError> {
        let mut cur = self.get_var(&r.base)?;
        for part in &r.parts {
            cur = match part {
                RefPart::Field(name) => self.field_get(&cur, name)?,
                RefPart::Index(idx_expr) => {
                    let iv = self.eval(idx_expr)?;
                    let i = to_int(&iv)?;
                    list_get(&cur, i)?
                }
                RefPart::Call(args) => self.call_value(cur, args)?,
            };
        }
        Ok(cur)
    }

    fn field_get(&mut self, container: &Value, name: &str) -> Result<Value, EvalError> {
        match container {
            Value::Map(m) => m
                .iter()
                .find(|(k, _)| k == name)
                .map(|(_, v)| v.clone())
                .ok_or_else(|| {
                    EvalError(format!("Value '{name}' is not available in the struct!"))
                }),
            Value::Obj(obj) => {
                let v = self.host.obj_get(*obj, name)?;
                if matches!(v, Value::Null) {
                    Err(EvalError(format!(
                        "Value '{name}' is not available in the struct!"
                    )))
                } else {
                    Ok(v)
                }
            }
            other => Err(EvalError(format!(
                "must be a map, is a {}",
                class_name(other)
            ))),
        }
    }

    fn assign_ref(&mut self, r: &Ref, kind: AssignKind, val: Value) -> Result<(), EvalError> {
        if r.parts.is_empty() {
            return match kind {
                AssignKind::Declare => self.declare_var(&r.base, val, false),
                AssignKind::Set => self.set_var(&r.base, val),
            };
        }
        let Some(frame_idx) = self
            .frames
            .iter()
            .rposition(|f| f.iter().any(|(k, _)| k == &r.base))
        else {
            // Built-ins are only consulted when reading; writing through a
            // function value fails like Java's `Value.toMap(function)`.
            if builtin_id(&r.base).is_some() {
                return Err(EvalError("must be a map, is a InnerFunction".to_string()));
            }
            return Err(EvalError(format!("Variable not found: {}", r.base)));
        };
        let root_val = match self.frames[frame_idx].iter().find(|(k, _)| k == &r.base) {
            Some((_, v)) => v.clone(),
            None => return Err(EvalError(format!("Variable not found: {}", r.base))),
        };
        let new_root = self.apply_assign(root_val, &r.parts, kind, val)?;
        if let Some((_, slot)) = self.frames[frame_idx]
            .iter_mut()
            .find(|(k, _)| k == &r.base)
        {
            *slot = new_root;
        }
        Ok(())
    }

    /// Applies an assignment (`=` / `:=`) at the end of `parts` to `root` and
    /// returns the (possibly modified) root value.
    fn apply_assign(
        &mut self,
        root: Value,
        parts: &[RefPart],
        kind: AssignKind,
        val: Value,
    ) -> Result<Value, EvalError> {
        let Some((first, rest)) = parts.split_first() else {
            return Ok(val);
        };
        match first {
            RefPart::Field(name) => match root {
                Value::Map(mut m) => {
                    if rest.is_empty() {
                        match kind {
                            AssignKind::Declare => {
                                if m.iter().any(|(k, _)| k == name) {
                                    return Err(EvalError(format!(
                                        "Value '{name}' redeclared in struct!"
                                    )));
                                }
                                m.push((name.clone(), val));
                            }
                            AssignKind::Set => {
                                let Some(slot) = m.iter_mut().find(|(k, _)| k == name) else {
                                    return Err(EvalError(format!(
                                        "Value '{name}' not declared in struct!"
                                    )));
                                };
                                slot.1 = val;
                            }
                        }
                    } else {
                        let Some((_, child)) = m.iter().find(|(k, _)| k == name) else {
                            return Err(EvalError(format!(
                                "Value '{name}' is not available in the struct!"
                            )));
                        };
                        let child = child.clone();
                        let new_child = self.apply_assign(child, rest, kind, val)?;
                        if let Some((_, slot)) = m.iter_mut().find(|(k, _)| k == name) {
                            *slot = new_child;
                        }
                    }
                    Ok(Value::Map(m))
                }
                Value::Obj(obj) => {
                    if rest.is_empty() {
                        let existing = self.host.obj_get(obj, name)?;
                        match kind {
                            AssignKind::Declare => {
                                if !matches!(existing, Value::Null) {
                                    return Err(EvalError(format!(
                                        "Value '{name}' redeclared in struct!"
                                    )));
                                }
                                self.host.obj_declare(obj, name, val)?;
                            }
                            AssignKind::Set => {
                                if matches!(existing, Value::Null) {
                                    return Err(EvalError(format!(
                                        "Value '{name}' not declared in struct!"
                                    )));
                                }
                                self.host.obj_set(obj, name, val)?;
                            }
                        }
                    } else {
                        let child = self.host.obj_get(obj, name)?;
                        if matches!(child, Value::Null) {
                            return Err(EvalError(format!(
                                "Value '{name}' is not available in the struct!"
                            )));
                        }
                        let new_child = self.apply_assign(child, rest, kind, val)?;
                        self.host.obj_set(obj, name, new_child)?;
                    }
                    Ok(Value::Obj(obj))
                }
                other => Err(EvalError(format!(
                    "must be a map, is a {}",
                    class_name(&other)
                ))),
            },
            RefPart::Index(idx_expr) => {
                let iv = self.eval(idx_expr)?;
                let i = to_int(&iv)?;
                match root {
                    Value::List(mut l) => {
                        if rest.is_empty() {
                            match kind {
                                AssignKind::Declare => {
                                    if i < 0 || i as usize > l.len() {
                                        return Err(EvalError(format!("Index out of bounds: {i}")));
                                    }
                                    l.push(val);
                                }
                                AssignKind::Set => {
                                    if i < 0 || i as usize >= l.len() {
                                        return Err(EvalError(format!("Index out of bounds: {i}")));
                                    }
                                    l[i as usize] = val;
                                }
                            }
                        } else {
                            if i < 0 || i as usize >= l.len() {
                                return Err(EvalError(format!("Index out of bounds: {i}")));
                            }
                            let child = l[i as usize].clone();
                            let new_child = self.apply_assign(child, rest, kind, val)?;
                            l[i as usize] = new_child;
                        }
                        Ok(Value::List(l))
                    }
                    other => Err(EvalError(format!(
                        "must be an array, is a {}",
                        class_name(&other)
                    ))),
                }
            }
            RefPart::Call(_) => Err(EvalError(
                "It's not possible to write to a function!".to_string(),
            )),
        }
    }

    // ---- expressions -----------------------------------------------------

    fn eval(&mut self, e: &Expr) -> Result<Value, EvalError> {
        match e {
            Expr::Int(v) => Ok(Value::Int(*v)),
            Expr::Double(d) => Ok(Value::Double(*d)),
            Expr::Str(s) => Ok(Value::Str(s.clone())),
            Expr::Bool(b) => Ok(Value::Bool(*b)),
            Expr::Ref(r) => self.eval_ref(r),
            Expr::Unary { op, expr } => {
                let v = self.eval(expr)?;
                ops::apply_unop(*op, &v)
            }
            Expr::Binary { op, lhs, rhs } => {
                // Both operands are always evaluated (no short circuit).
                let a = self.eval(lhs)?;
                let b = self.eval(rhs)?;
                ops::apply_binop(*op, &a, &b)
            }
            Expr::List(items) => {
                let mut l = Vec::with_capacity(items.len());
                for item in items {
                    l.push(self.eval(item)?);
                }
                Ok(Value::List(l))
            }
            Expr::Map(entries) => {
                let mut m: Vec<(String, Value)> = Vec::with_capacity(entries.len());
                for (k, expr) in entries {
                    let v = self.eval(expr)?;
                    if let Some((_, slot)) = m.iter_mut().find(|(key, _)| key == k) {
                        *slot = v;
                    } else {
                        m.push((k.clone(), v));
                    }
                }
                Ok(Value::Map(m))
            }
            Expr::Func(f) => {
                let id = self.vm.alloc_closure(f.clone(), self.frames.clone(), None);
                Ok(Value::HostFn(id))
            }
            Expr::Line(line, inner) => match self.eval(inner) {
                Ok(v) => Ok(v),
                Err(e) => Err(with_line(e, *line)),
            },
        }
    }

    fn call_value(&mut self, callee: Value, arg_exprs: &[Expr]) -> Result<Value, EvalError> {
        let Value::HostFn(id) = callee else {
            return Err(EvalError(format!(
                "Value '{}' is not a function!",
                callee.display_string()
            )));
        };
        if let Some(bidx) = builtin_index(id) {
            return self.call_builtin(bidx, arg_exprs);
        }
        if is_vm_fn(id) {
            let Some(closure) = self.vm.funcs.get(&id).cloned() else {
                return Err(EvalError("Value is not a function!".to_string()));
            };
            let expected = closure.func.params.len();
            if arg_exprs.len() != expected {
                return Err(EvalError(format!(
                    "wrong number of arguments! found: {}, expected: {expected}",
                    arg_exprs.len()
                )));
            }
            let mut args = Vec::with_capacity(arg_exprs.len());
            for e in arg_exprs {
                args.push(self.eval(e)?);
            }
            return self.invoke_vm_fn(id, &closure, &args);
        }
        let mut args = Vec::with_capacity(arg_exprs.len());
        for e in arg_exprs {
            args.push(self.eval(e)?);
        }
        self.host.call_host(id, &args)
    }

    fn invoke_vm_fn(
        &mut self,
        id: u32,
        closure: &Closure,
        args: &[Value],
    ) -> Result<Value, EvalError> {
        let mut new_frames = closure.captured.clone();
        let mut frame: Vec<(String, Value)> = Vec::with_capacity(args.len() + 1);
        for (p, a) in closure.func.params.iter().zip(args.iter()) {
            if frame.iter().any(|(k, _)| k == p) {
                return Err(EvalError(format!("Variable '{p}' already declared!")));
            }
            frame.push((p.clone(), a.clone()));
        }
        if let Some(name) = &closure.name {
            new_frames.push(vec![(name.clone(), Value::HostFn(id))]);
        }
        new_frames.push(frame);
        let saved = std::mem::replace(&mut self.frames, new_frames);
        let res = self.exec_stmt(&closure.func.body);
        self.frames = saved;
        match res? {
            Flow::Normal => Ok(Value::Null),
            Flow::Return(v) => Ok(v),
        }
    }

    // ---- built-in functions ----------------------------------------------

    fn call_builtin(&mut self, idx: usize, arg_exprs: &[Expr]) -> Result<Value, EvalError> {
        let def = &BUILTINS[idx];
        if def.arity >= 0 && arg_exprs.len() != def.arity as usize {
            return Err(EvalError(format!(
                "wrong number of arguments! found: {}, expected: {}",
                arg_exprs.len(),
                def.arity
            )));
        }
        if def.name == "isPresent" {
            // Lazy: reports whether evaluating the argument fails.
            return match self.eval(&arg_exprs[0]) {
                Ok(_) => Ok(Value::Bool(true)),
                Err(_) => Ok(Value::Bool(false)),
            };
        }
        let mut args = Vec::with_capacity(arg_exprs.len());
        for e in arg_exprs {
            args.push(self.eval(e)?);
        }
        match def.name {
            "bitsNeededFor" => {
                let b = to_long(&args[0])?;
                let mut out: i64 = 1;
                while out < 63 && (1i128 << out) <= i128::from(b) {
                    out += 1;
                }
                Ok(Value::Int(out))
            }
            "ceil" => match &args[0] {
                Value::Double(d) => Ok(Value::Int(d.ceil() as i64)),
                other => Ok(Value::Int(to_long(other)?)),
            },
            "floor" => match &args[0] {
                Value::Double(d) => Ok(Value::Int(d.floor() as i64)),
                other => Ok(Value::Int(to_long(other)?)),
            },
            "round" => match &args[0] {
                Value::Double(d) => Ok(Value::Int((d + 0.5).floor() as i64)),
                other => Ok(Value::Int(to_long(other)?)),
            },
            "random" => {
                let bound = to_int(&args[0])?;
                if bound <= 0 {
                    return Err(EvalError(format!(
                        "random: bound must be positive, is {bound}"
                    )));
                }
                let r = self.vm.next_rand();
                Ok(Value::Int((r % bound as u64) as i64))
            }
            "float" => Ok(Value::Double(to_double(&args[0])?)),
            "int" => Ok(Value::Int(i64::from(to_int(&args[0])?))),
            "min" => builtin_min(&args),
            "max" => builtin_max(&args),
            "abs" => match &args[0] {
                Value::Double(d) => Ok(Value::Double(d.abs())),
                other => Ok(Value::Int(to_long(other)?.wrapping_abs())),
            },
            "log" => Ok(args[0].clone()),
            "panic" => {
                let Some(first) = args.first() else {
                    return Err(EvalError("panic".to_string()));
                };
                let message = first.display_string();
                // `err_*` keys are translated by the caller / host layer.
                Err(EvalError(message))
            }
            "sizeOf" => match &args[0] {
                Value::List(l) => Ok(Value::Int(l.len() as i64)),
                other => Err(EvalError(format!(
                    "must be an array, is a {}",
                    class_name(other)
                ))),
            },
            "startsWith" => {
                let a = text_of(&args[0])?;
                let b = text_of(&args[1])?;
                Ok(Value::Bool(a.starts_with(&b)))
            }
            "splitString" => {
                let s = text_of(&args[0])?;
                let parts = s
                    .split([' ', '\r', '\t', '\n', ',', ':', ';'])
                    .filter(|p| !p.is_empty())
                    .map(|p| Value::Str(p.to_string()))
                    .collect();
                Ok(Value::List(parts))
            }
            "identifier" => {
                let s = text_of(&args[0])?;
                let mut out = String::new();
                for c in s.chars() {
                    if c.is_ascii_digit() {
                        if out.is_empty() {
                            out.push('n');
                        }
                        out.push(c);
                    } else if c.is_ascii_alphabetic() || c == '_' {
                        out.push(c);
                    }
                }
                Ok(Value::Str(out))
            }
            "loadHex" => {
                if args.len() < 2 {
                    return Err(EvalError("loadHex needs at least 2 arguments".to_string()));
                }
                // Host function id 3: read a hex file relative to the circuit.
                self.host.call_host(3, &args)
            }
            "loadFile" => {
                // Host function id 4: read a text file relative to the circuit.
                self.host.call_host(4, &args)
            }
            "print" => {
                for a in &args {
                    self.output.push_str(&a.display_string());
                }
                Ok(Value::Null)
            }
            "println" => {
                for a in &args {
                    self.output.push_str(&a.display_string());
                }
                self.output.push('\n');
                Ok(Value::Null)
            }
            "printf" => {
                let text = java_format(&args)?;
                self.output.push_str(&text);
                Ok(Value::Null)
            }
            "format" => Ok(Value::Str(java_format(&args)?)),
            "output" => Ok(Value::Str(self.output.clone())),
            _ => Err(EvalError(format!(
                "builtin '{}' is not implemented",
                def.name
            ))),
        }
    }
}

/// Java `String.format(Locale.US, fmt, args)` subset used by HDL templates
/// and toolchain configuration files.
fn java_format(args: &[Value]) -> Result<String, EvalError> {
    if args.len() < 2 {
        return Err(EvalError(
            "format/printf needs at least two arguments!".to_string(),
        ));
    }
    let fmt = match &args[0] {
        Value::Str(s) => s.clone(),
        other => {
            return Err(EvalError(format!(
                "must be a string, is a {}",
                class_name(other)
            )));
        }
    };
    let vals = &args[1..];
    let mut out = String::new();
    let chars: Vec<char> = fmt.chars().collect();
    let mut i = 0usize;
    let mut arg_idx = 0usize;
    while i < chars.len() {
        let c = chars[i];
        if c != '%' {
            out.push(c);
            i += 1;
            continue;
        }
        i += 1;
        if i >= chars.len() {
            out.push('%');
            break;
        }
        if chars[i] == '%' {
            out.push('%');
            i += 1;
            continue;
        }
        if chars[i] == 'n' {
            out.push('\n');
            i += 1;
            continue;
        }
        let mut left = false;
        let mut plus = false;
        let mut space = false;
        let mut zero = false;
        let mut alt = false;
        while i < chars.len() {
            match chars[i] {
                '-' => left = true,
                '+' => plus = true,
                ' ' => space = true,
                '0' => zero = true,
                '#' => alt = true,
                _ => break,
            }
            i += 1;
        }
        let mut width: usize = 0;
        while i < chars.len() && chars[i].is_ascii_digit() {
            width = width * 10 + (chars[i] as u8 - b'0') as usize;
            i += 1;
        }
        let mut precision: Option<usize> = None;
        if i < chars.len() && chars[i] == '.' {
            i += 1;
            let mut p = 0usize;
            while i < chars.len() && chars[i].is_ascii_digit() {
                p = p * 10 + (chars[i] as u8 - b'0') as usize;
                i += 1;
            }
            precision = Some(p);
        }
        if i >= chars.len() {
            return Err(EvalError("incomplete format specifier".to_string()));
        }
        let conv = chars[i];
        i += 1;
        if arg_idx >= vals.len() {
            return Err(EvalError(
                "missing argument for format specifier".to_string(),
            ));
        }
        let v = &vals[arg_idx];
        arg_idx += 1;
        let mut body = match conv {
            'd' => {
                let n = to_long(v)?;
                if n < 0 {
                    format!("{}", n.unsigned_abs())
                } else {
                    format!("{n}")
                }
            }
            'x' | 'X' => {
                let n = to_long(v)? as u64;
                let s = if conv == 'x' {
                    format!("{n:x}")
                } else {
                    format!("{n:X}")
                };
                if alt && n != 0 {
                    format!("0{}{s}", if conv == 'x' { "x" } else { "X" })
                } else {
                    s
                }
            }
            'o' => {
                let n = to_long(v)? as u64;
                format!("{n:o}")
            }
            's' | 'S' => {
                let mut s = if matches!(v, Value::Null) {
                    "null".to_string()
                } else {
                    v.display_string()
                };
                if let Some(p) = precision {
                    s = s.chars().take(p).collect();
                }
                if conv == 'S' {
                    s = s.to_uppercase();
                }
                s
            }
            'f' | 'F' => {
                let d = to_double(v)?;
                let p = precision.unwrap_or(6);
                if d.is_nan() {
                    "NaN".to_string()
                } else if d.is_infinite() {
                    if d > 0.0 {
                        "Infinity".to_string()
                    } else {
                        "-Infinity".to_string()
                    }
                } else {
                    let abs = format!("{:.*}", p, d.abs());
                    if d.is_sign_negative() {
                        format!("-{abs}")
                    } else {
                        abs
                    }
                }
            }
            'e' | 'E' => {
                let d = to_double(v)?;
                let p = precision.unwrap_or(6);
                let s = format!("{:.*e}", p, d);
                let (mant, exp) = s.split_once('e').unwrap_or((&s, "0"));
                let e: i32 = exp.parse().unwrap_or(0);
                let sign = if e < 0 { '-' } else { '+' };
                let body = format!("{mant}e{sign}{:02}", e.abs());
                if conv == 'E' {
                    body.to_uppercase()
                } else {
                    body
                }
            }
            'b' | 'B' => {
                let s = match v {
                    Value::Bool(b) => b.to_string(),
                    Value::Null => "false".to_string(),
                    _ => "true".to_string(),
                };
                if conv == 'B' { s.to_uppercase() } else { s }
            }
            'c' => match v {
                Value::Int(n) => char::from_u32(*n as u32)
                    .map(|c| c.to_string())
                    .unwrap_or_default(),
                Value::Str(s) => s.chars().next().map(|c| c.to_string()).unwrap_or_default(),
                other => other.display_string(),
            },
            other => {
                return Err(EvalError(format!("unknown format conversion: '{other}'")));
            }
        };
        let is_negative = body.starts_with('-');
        let sign = if is_negative {
            body.remove(0);
            "-".to_string()
        } else if plus && matches!(conv, 'd' | 'f' | 'F' | 'e' | 'E') {
            "+".to_string()
        } else if space && matches!(conv, 'd' | 'f' | 'F' | 'e' | 'E') {
            " ".to_string()
        } else {
            String::new()
        };
        let total = sign.len() + body.chars().count();
        if total < width {
            let pad = width - total;
            if left {
                out.push_str(&sign);
                out.push_str(&body);
                for _ in 0..pad {
                    out.push(' ');
                }
            } else if zero && !matches!(conv, 's' | 'S' | 'b' | 'B' | 'c') {
                out.push_str(&sign);
                for _ in 0..pad {
                    out.push('0');
                }
                out.push_str(&body);
            } else {
                for _ in 0..pad {
                    out.push(' ');
                }
                out.push_str(&sign);
                out.push_str(&body);
            }
        } else {
            out.push_str(&sign);
            out.push_str(&body);
        }
    }
    Ok(out)
}

fn list_get(container: &Value, i: i32) -> Result<Value, EvalError> {
    match container {
        Value::List(l) => {
            if i < 0 || i as usize >= l.len() {
                return Err(EvalError(format!("Index out of bounds: {i}")));
            }
            Ok(l[i as usize].clone())
        }
        other => Err(EvalError(format!(
            "must be an array, is a {}",
            class_name(other)
        ))),
    }
}

fn builtin_min(args: &[Value]) -> Result<Value, EvalError> {
    let mut min_l = i64::MAX;
    let mut min_d = f64::MAX;
    for v in args {
        if let Value::Double(d) = v {
            if min_d > *d {
                min_d = *d;
            }
        } else {
            let l = to_long(v)?;
            if min_l > l {
                min_l = l;
            }
        }
    }
    if min_d < f64::MAX && min_l < i64::MAX {
        Ok(Value::Double(min_d.min(min_l as f64)))
    } else if min_d < f64::MAX {
        Ok(Value::Double(min_d))
    } else {
        Ok(Value::Int(min_l))
    }
}

fn builtin_max(args: &[Value]) -> Result<Value, EvalError> {
    let mut max_l = i64::MIN;
    let mut max_d = -f64::MAX;
    for v in args {
        if let Value::Double(d) = v {
            if max_d < *d {
                max_d = *d;
            }
        } else {
            let l = to_long(v)?;
            if max_l < l {
                max_l = l;
            }
        }
    }
    if max_d > -f64::MAX && max_l > i64::MIN {
        Ok(Value::Double(max_d.max(max_l as f64)))
    } else if max_d > -f64::MAX {
        Ok(Value::Double(max_d))
    } else {
        Ok(Value::Int(max_l))
    }
}
