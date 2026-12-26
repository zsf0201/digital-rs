//! Boolean expressions (`analyse/expression`).
//!
//! Mirrors the Java AST: variables, constants, `Not` (with the `protect`
//! flag used by NAnd/NOr), n-ary `And`/`Or`/`XOr` and named expressions.
//! Constructors simplify and sort operands exactly like the original.

pub mod format;
pub mod jk;
pub mod modify;
pub mod parser;
pub mod text;
pub mod truth;

use crate::error::ExpressionError;
use std::collections::BTreeSet;

/// A boolean expression.
#[derive(Clone, Debug)]
pub enum Expression {
    Variable(String),
    Constant(bool),
    Not {
        expr: Box<Expression>,
        protect: bool,
    },
    And(Vec<Expression>),
    Or(Vec<Expression>),
    XOr(Vec<Expression>),
    Named {
        name: String,
        expr: Box<Expression>,
    },
}

impl PartialEq for Expression {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Expression::Variable(a), Expression::Variable(b)) => a == b,
            (Expression::Constant(a), Expression::Constant(b)) => a == b,
            (Expression::Not { expr: a, .. }, Expression::Not { expr: b, .. }) => a == b,
            (Expression::And(a), Expression::And(b))
            | (Expression::Or(a), Expression::Or(b))
            | (Expression::XOr(a), Expression::XOr(b)) => a == b,
            (
                Expression::Named { name: an, expr: ae },
                Expression::Named { name: bn, expr: be },
            ) => an == bn && ae == be,
            _ => false,
        }
    }
}

impl Expression {
    pub fn variable(name: impl Into<String>) -> Self {
        Expression::Variable(name.into())
    }

    pub fn constant(value: bool) -> Self {
        Expression::Constant(value)
    }

    pub fn one() -> Self {
        Expression::Constant(true)
    }

    pub fn zero() -> Self {
        Expression::Constant(false)
    }

    pub fn is_constant(&self) -> bool {
        matches!(self, Expression::Constant(_))
    }

    pub fn constant_value(&self) -> Option<bool> {
        match self {
            Expression::Constant(v) => Some(*v),
            _ => None,
        }
    }

    pub fn is_variable(&self) -> bool {
        matches!(self, Expression::Variable(_))
    }

    pub fn is_var_or_not_var(&self) -> bool {
        match self {
            Expression::Variable(_) => true,
            Expression::Not { expr, .. } => matches!(**expr, Expression::Variable(_)),
            _ => false,
        }
    }

    /// Java `Not.not`: constant folding and double negation (unless the inner
    /// `Not` is protected).
    pub fn not(a: Expression) -> Expression {
        match a {
            Expression::Constant(true) => Expression::Constant(false),
            Expression::Constant(false) => Expression::Constant(true),
            Expression::Not { expr, protect } if !protect => *expr,
            other => Expression::Not {
                expr: Box::new(other),
                protect: false,
            },
        }
    }

    /// Creates a protected `Not` (used by NAnd/NOr).
    pub fn not_protected(a: Expression) -> Expression {
        Expression::Not {
            expr: Box::new(a),
            protect: true,
        }
    }

    pub fn is_protected(&self) -> bool {
        matches!(self, Expression::Not { protect: true, .. })
    }

    pub fn not_child(&self) -> Option<&Expression> {
        match self {
            Expression::Not { expr, .. } => Some(expr),
            _ => None,
        }
    }

    /// Java `Operation.and(Iterable)` (merges nested `And`s, sorts by order
    /// string). Returns `None` for an empty operand list.
    pub fn and(exprs: impl IntoIterator<Item = Expression>) -> Option<Expression> {
        simplify_op(OperationKind::And, exprs, true)
    }

    pub fn or(exprs: impl IntoIterator<Item = Expression>) -> Option<Expression> {
        simplify_op(OperationKind::Or, exprs, true)
    }

    pub fn and_no_merge(exprs: impl IntoIterator<Item = Expression>) -> Option<Expression> {
        simplify_op(OperationKind::And, exprs, false)
    }

    pub fn or_no_merge(exprs: impl IntoIterator<Item = Expression>) -> Option<Expression> {
        simplify_op(OperationKind::Or, exprs, false)
    }

    pub fn and2(a: Expression, b: Expression) -> Option<Expression> {
        Expression::and([a, b])
    }

    pub fn or2(a: Expression, b: Expression) -> Option<Expression> {
        Expression::or([a, b])
    }

    /// Java `Operation.xor(a, b)` with the constant special cases.
    pub fn xor(a: Expression, b: Expression) -> Expression {
        match (&a, &b) {
            (_, Expression::Constant(true)) => Expression::not(a),
            (_, Expression::Constant(false)) => a,
            (Expression::Constant(true), _) => Expression::not(b),
            (Expression::Constant(false), _) => b,
            _ => simplify_op(OperationKind::XOr, [a, b], false).unwrap(),
        }
    }

    pub fn named(name: impl Into<String>, expr: Expression) -> Expression {
        Expression::Named {
            name: name.into(),
            expr: Box::new(expr),
        }
    }

    pub fn name(&self) -> Option<&str> {
        match self {
            Expression::Named { name, .. } => Some(name),
            _ => None,
        }
    }

    pub fn named_child(&self) -> Option<&Expression> {
        match self {
            Expression::Named { expr, .. } => Some(expr),
            _ => None,
        }
    }

    pub fn variable_name(&self) -> Option<&str> {
        match self {
            Expression::Variable(n) => Some(n),
            _ => None,
        }
    }

    pub fn operands(&self) -> Option<&[Expression]> {
        match self {
            Expression::And(v) | Expression::Or(v) | Expression::XOr(v) => Some(v),
            _ => None,
        }
    }

    pub fn operands_mut(&mut self) -> Option<&mut Vec<Expression>> {
        match self {
            Expression::And(v) | Expression::Or(v) | Expression::XOr(v) => Some(v),
            _ => None,
        }
    }

    pub fn is_and(&self) -> bool {
        matches!(self, Expression::And(_))
    }

    pub fn is_or(&self) -> bool {
        matches!(self, Expression::Or(_))
    }

    pub fn is_xor(&self) -> bool {
        matches!(self, Expression::XOr(_))
    }

    pub fn is_not(&self) -> bool {
        matches!(self, Expression::Not { .. })
    }

    pub fn calculate(&self, ctx: &dyn Context) -> Result<bool, ExpressionError> {
        match self {
            Expression::Variable(name) => ctx.get(name),
            Expression::Constant(v) => Ok(*v),
            Expression::Not { expr, .. } => Ok(!expr.calculate(ctx)?),
            Expression::And(v) => {
                let mut r = true;
                for e in v {
                    r = r && e.calculate(ctx)?;
                }
                Ok(r)
            }
            Expression::Or(v) => {
                let mut r = false;
                for e in v {
                    r = r || e.calculate(ctx)?;
                }
                Ok(r)
            }
            Expression::XOr(v) => {
                let mut r = false;
                for e in v {
                    let b = e.calculate(ctx)?;
                    r = (r || b) && (!r || !b);
                }
                Ok(r)
            }
            Expression::Named { expr, .. } => expr.calculate(ctx),
        }
    }

    pub fn traverse<V: ExpressionVisitor>(&self, v: &mut V) {
        if !v.visit(self) {
            return;
        }
        match self {
            Expression::Not { expr, .. } => expr.traverse(v),
            Expression::And(es) | Expression::Or(es) | Expression::XOr(es) => {
                for e in es {
                    e.traverse(v);
                }
            }
            Expression::Named { expr, .. } => expr.traverse(v),
            _ => {}
        }
    }

    /// Java `Expression.getOrderString`.
    pub fn order_string(&self) -> String {
        match self {
            Expression::Variable(n) => n.clone(),
            Expression::Constant(v) => v.to_string(),
            Expression::Not { expr, .. } => expr.order_string(),
            Expression::And(es) | Expression::Or(es) | Expression::XOr(es) => {
                es.first().map(|e| e.order_string()).unwrap_or_default()
            }
            Expression::Named { expr, .. } => expr.order_string(),
        }
    }

    /// Java `Expression.copy` (note: `Not.copy` drops the protect flag).
    pub fn copy(&self) -> Expression {
        match self {
            Expression::Variable(n) => Expression::Variable(n.clone()),
            Expression::Constant(v) => Expression::Constant(*v),
            Expression::Not { expr, .. } => Expression::Not {
                expr: Box::new(expr.copy()),
                protect: false,
            },
            Expression::And(es) => Expression::And(es.iter().map(|e| e.copy()).collect()),
            Expression::Or(es) => Expression::Or(es.iter().map(|e| e.copy()).collect()),
            Expression::XOr(es) => Expression::XOr(es.iter().map(|e| e.copy()).collect()),
            Expression::Named { name, expr } => Expression::Named {
                name: name.clone(),
                expr: Box::new(expr.copy()),
            },
        }
    }

    /// Java `Expression.modify` (recursive, in place).
    pub fn modify(&mut self, modifier: &mut dyn ExpressionModifier) {
        match self {
            Expression::Not { expr, .. } => {
                expr.modify(modifier);
                let child = std::mem::replace(expr.as_mut(), Expression::Constant(false));
                **expr = modifier.modify(child);
            }
            Expression::And(es) | Expression::Or(es) | Expression::XOr(es) => {
                for e in es.iter_mut() {
                    e.modify(modifier);
                    let old = std::mem::replace(e, Expression::Constant(false));
                    *e = modifier.modify(old);
                }
            }
            _ => {}
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum OperationKind {
    And,
    Or,
    XOr,
}

fn simplify_op(
    kind: OperationKind,
    exprs: impl IntoIterator<Item = Expression>,
    merge: bool,
) -> Option<Expression> {
    let mut out: Vec<Expression> = Vec::new();
    for e in exprs {
        if merge {
            match (&e, kind) {
                (Expression::And(inner), OperationKind::And) => out.extend(inner.iter().cloned()),
                (Expression::Or(inner), OperationKind::Or) => out.extend(inner.iter().cloned()),
                _ => out.push(e),
            }
        } else {
            out.push(e);
        }
    }
    match out.len() {
        0 => None,
        1 => Some(out.pop().unwrap()),
        _ => {
            out.sort_by_key(|e| e.order_string());
            Some(match kind {
                OperationKind::And => Expression::And(out),
                OperationKind::Or => Expression::Or(out),
                OperationKind::XOr => Expression::XOr(out),
            })
        }
    }
}

impl std::fmt::Display for Expression {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Expression::Variable(n) => f.write_str(n),
            Expression::Constant(v) => write!(f, "{v}"),
            Expression::Not { expr, .. } => write!(f, "not({expr})"),
            Expression::And(es) => {
                f.write_str("and(")?;
                for (i, e) in es.iter().enumerate() {
                    if i > 0 {
                        f.write_str(",")?;
                    }
                    write!(f, "{e}")?;
                }
                f.write_str(")")
            }
            Expression::Or(es) => {
                f.write_str("or(")?;
                for (i, e) in es.iter().enumerate() {
                    if i > 0 {
                        f.write_str(",")?;
                    }
                    write!(f, "{e}")?;
                }
                f.write_str(")")
            }
            Expression::XOr(es) => {
                f.write_str("xor(")?;
                for (i, e) in es.iter().enumerate() {
                    if i > 0 {
                        f.write_str(",")?;
                    }
                    write!(f, "{e}")?;
                }
                f.write_str(")")
            }
            Expression::Named { name, expr } => write!(f, "{name}={expr}"),
        }
    }
}

/// Visitor (`ExpressionVisitor`).
pub trait ExpressionVisitor {
    fn visit(&mut self, expression: &Expression) -> bool;
}

/// Collects all variables in a sorted set (`VariableVisitor`).
#[derive(Clone, Debug, Default)]
pub struct VariableVisitor {
    variables: BTreeSet<String>,
}

impl VariableVisitor {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn variables(&self) -> &BTreeSet<String> {
        &self.variables
    }

    pub fn into_variables(self) -> BTreeSet<String> {
        self.variables
    }
}

impl ExpressionVisitor for VariableVisitor {
    fn visit(&mut self, expression: &Expression) -> bool {
        if let Expression::Variable(n) = expression {
            self.variables.insert(n.clone());
        }
        true
    }
}

/// Complexity without counting `Not` nodes (`ComplexityVisitor`).
#[derive(Default)]
pub struct ComplexityVisitor {
    counter: usize,
}

impl ComplexityVisitor {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn complexity(&self) -> usize {
        self.counter
    }
}

impl ExpressionVisitor for ComplexityVisitor {
    fn visit(&mut self, expression: &Expression) -> bool {
        if !matches!(expression, Expression::Not { .. }) {
            self.counter += 1;
        }
        true
    }
}

/// Complexity including `Not` nodes (`ComplexityInclNotVisitor`).
#[derive(Default)]
pub struct ComplexityInclNotVisitor {
    counter: usize,
}

impl ComplexityInclNotVisitor {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn complexity(&self) -> usize {
        self.counter
    }
}

impl ExpressionVisitor for ComplexityInclNotVisitor {
    fn visit(&mut self, _expression: &Expression) -> bool {
        self.counter += 1;
        true
    }
}

/// Evaluation context (`Context`).
pub trait Context {
    fn get(&self, variable: &str) -> Result<bool, ExpressionError>;
}

/// HashMap-backed context (`ContextMap`).
#[derive(Clone, Debug, Default)]
pub struct ContextMap {
    map: std::collections::HashMap<String, bool>,
}

impl ContextMap {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn set(&mut self, variable: impl Into<String>, value: bool) -> &mut Self {
        self.map.insert(variable.into(), value);
        self
    }
}

impl Context for ContextMap {
    fn get(&self, variable: &str) -> Result<bool, ExpressionError> {
        self.map
            .get(variable)
            .copied()
            .ok_or_else(|| ExpressionError::new(format!("Variable {variable} not defined")))
    }
}

/// `BitSetter`: fills a row's bits MSB-first.
#[derive(Clone, Debug)]
pub struct BitSetter {
    bit_count: usize,
}

impl BitSetter {
    pub fn new(bit_count: usize) -> Self {
        BitSetter { bit_count }
    }

    pub fn fill(&self, row: usize, mut set_bit: impl FnMut(usize, bool)) {
        let mut mask = if self.bit_count == 0 {
            0
        } else {
            1usize << (self.bit_count - 1)
        };
        for bit in 0..self.bit_count {
            set_bit(bit, (row & mask) != 0);
            mask >>= 1;
        }
    }

    pub fn get_bit(&self, row: usize, bit: usize) -> bool {
        if self.bit_count == 0 || bit >= self.bit_count {
            return false;
        }
        let mut mask = 1usize << (self.bit_count - 1);
        mask >>= bit;
        (row & mask) != 0
    }
}

/// `ContextFiller`: context over a fixed variable list.
#[derive(Clone, Debug)]
pub struct ContextFiller {
    vars: Vec<String>,
    map: ContextMap,
    bit_setter: BitSetter,
}

impl ContextFiller {
    pub fn from_expression(expr: &Expression) -> Self {
        let mut vv = VariableVisitor::new();
        expr.traverse(&mut vv);
        let vars: Vec<String> = vv.into_variables().into_iter().collect();
        Self::from_vars(vars)
    }

    pub fn from_vars(vars: Vec<String>) -> Self {
        let bit_setter = BitSetter::new(vars.len());
        ContextFiller {
            vars,
            map: ContextMap::new(),
            bit_setter,
        }
    }

    pub fn vars(&self) -> &[String] {
        &self.vars
    }

    pub fn var_count(&self) -> usize {
        self.vars.len()
    }

    pub fn row_count(&self) -> usize {
        1usize << self.vars.len()
    }

    pub fn set_context_to(&mut self, row: usize) -> &mut Self {
        let vars = self.vars.clone();
        let map = &mut self.map;
        self.bit_setter.fill(row, |bit, value| {
            map.set(vars[bit].clone(), value);
        });
        self
    }

    /// Sets one variable explicitly (Java `ContextFiller.set`).
    pub fn set(&mut self, variable: impl Into<String>, value: bool) -> &mut Self {
        self.map.set(variable, value);
        self
    }

    pub fn get(&self, variable: &str) -> Result<bool, ExpressionError> {
        Context::get(&self.map, variable)
    }
}

impl Context for ContextFiller {
    fn get(&self, variable: &str) -> Result<bool, ExpressionError> {
        Context::get(&self.map, variable)
    }
}

/// `Equals`: semantic equality by truth table.
pub struct Equals<'a> {
    a: &'a Expression,
    b: &'a Expression,
}

impl<'a> Equals<'a> {
    pub fn new(a: &'a Expression, b: &'a Expression) -> Self {
        Equals { a, b }
    }

    pub fn is_equal(&self) -> Result<bool, ExpressionError> {
        let mut va = VariableVisitor::new();
        self.a.traverse(&mut va);
        let mut vb = VariableVisitor::new();
        self.b.traverse(&mut vb);
        if va.variables() != vb.variables() {
            return Ok(false);
        }
        let vars: Vec<String> = va.into_variables().into_iter().collect();
        let mut cf = ContextFiller::from_vars(vars);
        for i in 0..cf.row_count() {
            cf.set_context_to(i);
            if self.a.calculate(&cf)? != self.b.calculate(&cf)? {
                return Ok(false);
            }
        }
        Ok(true)
    }
}

/// Helper: `Variable.vars(n)` -> A, B, C...
pub fn vars(n: usize) -> Vec<String> {
    (0..n)
        .map(|i| ((b'A' + i as u8) as char).to_string())
        .collect()
}

/// Helper: variables from names.
pub fn vars_from(names: &[&str]) -> Vec<String> {
    names.iter().map(|s| s.to_string()).collect()
}

pub use modify::ExpressionModifier;
