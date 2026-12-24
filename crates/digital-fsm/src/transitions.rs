//! Test vector transition generator (port of `testing/Transitions.java`).
//!
//! Given a test vector text and the circuit's input names, all unique input
//! combinations are collected and a sequence of rows is appended that covers
//! every ordered transition between two different input combinations.

use digital_core::testing_parser::{
    CellValue, Expr as TestExpr, ParsedTest, RowItem, Runtime, Stmt, parse_test,
};

use crate::error::FsmError;

pub struct Transitions {
    text: String,
    unique_lines: Vec<Vec<CellValue>>,
    in_var_num: Vec<usize>,
}

impl Transitions {
    /// Java `new Transitions(text, inputs)`.
    pub fn new<S: AsRef<str>>(text: &str, inputs: &[S]) -> Result<Self, FsmError> {
        let parsed = parse_test(text)?;
        let input_names: Vec<&str> = inputs.iter().map(|s| s.as_ref()).collect();
        let mut in_var_num = Vec::new();
        for (i, name) in parsed.names.iter().enumerate() {
            if input_names.contains(&name.as_str()) {
                in_var_num.push(i);
            }
        }

        let mut unique_lines: Vec<Vec<CellValue>> = Vec::new();
        emit_lines(&parsed, &mut |vals| {
            if is_normal(&vals)
                && !unique_lines
                    .iter()
                    .any(|u| is_input_equal(&vals, u, &in_var_num))
            {
                unique_lines.push(vals);
            }
            Ok(())
        })?;

        Ok(Transitions {
            text: text.to_string(),
            unique_lines,
            in_var_num,
        })
    }

    /// Java `Transitions.isNew`.
    pub fn is_new(&self) -> bool {
        self.unique_lines.len() > 1
    }

    /// Java `Transitions.getCompletedText`.
    pub fn completed_text(&self) -> String {
        format!(
            "{}\n\n\n# transitions\n{}",
            self.text,
            self.transition_tests()
        )
    }

    /// The generated transition rows (without the header comment).
    pub fn transition_tests(&self) -> String {
        let n = self.unique_lines.len();
        let mut trans: Vec<(usize, usize)> = Vec::new();
        for a in 0..n {
            for b in 0..n {
                if !self.is_input_equal_idx(a, b) {
                    trans.push((a, b));
                }
            }
        }

        let mut sb = String::new();
        let mut last: Option<usize> = None;
        while !trans.is_empty() {
            let mut found: Option<usize> = None;
            if let Some(last_idx) = last {
                for (ti, &(a, _)) in trans.iter().enumerate() {
                    if self.is_input_equal_idx(a, last_idx) {
                        found = Some(ti);
                        break;
                    }
                }
            }
            if let Some(ti) = found {
                let (_, b) = trans.remove(ti);
                write_values(&mut sb, &self.unique_lines[b]);
                sb.push('\n');
                last = Some(b);
            } else {
                let (a, b) = trans.remove(0);
                write_values(&mut sb, &self.unique_lines[a]);
                sb.push('\n');
                write_values(&mut sb, &self.unique_lines[b]);
                sb.push('\n');
                last = Some(b);
            }
        }
        sb
    }

    /// The unique normal rows collected from the test vector.
    pub fn unique_lines(&self) -> &[Vec<CellValue>] {
        &self.unique_lines
    }

    fn is_input_equal_idx(&self, a: usize, b: usize) -> bool {
        is_input_equal(
            &self.unique_lines[a],
            &self.unique_lines[b],
            &self.in_var_num,
        )
    }
}

fn write_values(sb: &mut String, values: &[CellValue]) {
    for (i, v) in values.iter().enumerate() {
        if i > 0 {
            sb.push(' ');
        }
        sb.push_str(&v.display());
    }
}

fn is_normal(values: &[CellValue]) -> bool {
    !values
        .iter()
        .any(|v| matches!(v, CellValue::Clock | CellValue::DontCare))
}

fn value_equal(a: &CellValue, b: &CellValue) -> bool {
    match (a, b) {
        (CellValue::DontCare, _) | (_, CellValue::DontCare) => true,
        (CellValue::HighZ, CellValue::HighZ) => true,
        (CellValue::Clock, CellValue::Clock) => true,
        (CellValue::Normal(x), CellValue::Normal(y)) => x == y,
        _ => false,
    }
}

fn is_input_equal(a: &[CellValue], b: &[CellValue], in_var_num: &[usize]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    for &i in in_var_num {
        if !value_equal(&a[i], &b[i]) {
            return false;
        }
    }
    true
}

fn emit_lines(
    parsed: &ParsedTest,
    listener: &mut dyn FnMut(Vec<CellValue>) -> Result<(), FsmError>,
) -> Result<(), FsmError> {
    let mut rt = Runtime::new(0);
    emit_stmts(&parsed.stmts, parsed.names.len(), &mut rt, listener)
}

fn emit_stmts(
    stmts: &[Stmt],
    names_len: usize,
    rt: &mut Runtime,
    listener: &mut dyn FnMut(Vec<CellValue>) -> Result<(), FsmError>,
) -> Result<(), FsmError> {
    for st in stmts {
        match st {
            Stmt::Row(row) => {
                let mut vals: Vec<CellValue> = Vec::new();
                for item in &row.items {
                    match item {
                        RowItem::Value(v) => vals.push(v.clone()),
                        RowItem::Bits { count, expr } => {
                            let value = expr.eval(rt, None)?;
                            let mut m: i64 = 1i64.wrapping_shl(count.wrapping_sub(1) as u32);
                            for _ in 0..*count {
                                let bit = (value & m) != 0;
                                vals.push(CellValue::Normal(if bit { 1 } else { 0 }));
                                m = ((m as u64) >> 1) as i64;
                            }
                        }
                        RowItem::Expr(expr) => {
                            let v = expr.eval(rt, None)?;
                            vals.push(CellValue::Normal(v as u64));
                        }
                    }
                }
                if vals.len() != names_len {
                    return Err(FsmError::Test(format!(
                        "Expected {names_len} but found {} values in line {}!",
                        vals.len(),
                        row.line
                    )));
                }
                listener(vals)?;
            }
            Stmt::Let { name, expr } => {
                let v = expr.eval(rt, None)?;
                rt.set_var(name, v);
            }
            Stmt::ResetRandom => rt.reset_random(),
            Stmt::Repeat { var, count, inner } => {
                rt.push_scope();
                let mut i: i64 = 0;
                while i < *count {
                    rt.set_var(var, i);
                    emit_stmts(inner, names_len, rt, listener)?;
                    i += 1;
                }
                rt.pop_scope();
            }
            Stmt::While { cond, inner } => loop {
                let c = cond.eval(rt, None)?;
                if c == 0 {
                    break;
                }
                emit_stmts(inner, names_len, rt, listener)?;
            },
        }
    }
    Ok(())
}

// Keep the TestExpr import used for type inference documentation.
#[allow(dead_code)]
fn _expr_type_hint(_: &TestExpr) {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generates_all_transitions_for_two_inputs() {
        let text = "A B Y\n0 0 0\n0 1 1\n1 0 1\n1 1 0\n";
        let tr = Transitions::new(text, &["A", "B"]).unwrap();
        assert!(tr.is_new());
        assert_eq!(tr.unique_lines().len(), 4);
        let completed = tr.completed_text();
        assert!(completed.starts_with(text));
        assert!(completed.contains("\n\n\n# transitions\n"));
        let tail = completed.split("# transitions\n").nth(1).unwrap();
        let rows: Vec<Vec<&str>> = tail
            .lines()
            .filter(|l| !l.trim().is_empty())
            .map(|l| l.split_whitespace().collect())
            .collect();
        // Every ordered pair of distinct input rows must appear consecutively.
        let inputs: Vec<(&str, &str)> = rows.iter().map(|r| (r[0], r[1])).collect();
        let unique: Vec<(&str, &str)> = vec![("0", "0"), ("0", "1"), ("1", "0"), ("1", "1")];
        for a in &unique {
            for b in &unique {
                if a == b {
                    continue;
                }
                let found = inputs.windows(2).any(|w| w[0] == *a && w[1] == *b);
                assert!(found, "missing transition {a:?} -> {b:?}");
            }
        }
        // The completed text must remain a valid test vector.
        digital_core::testing_parser::parse_test(&completed).unwrap();
    }

    #[test]
    fn filters_clock_and_dontcare_and_dedups_inputs() {
        let text = "A B Y\n0 0 0\n0 0 1\nC 0 0\nX 1 0\n1 1 0\n";
        let tr = Transitions::new(text, &["A", "B"]).unwrap();
        assert_eq!(tr.unique_lines().len(), 2);
        assert!(tr.is_new());
        let tail = tr.transition_tests();
        assert_eq!(tail, "0 0 0\n1 1 0\n0 0 0\n");
    }

    #[test]
    fn single_row_is_not_new() {
        let text = "A B Y\n0 0 0\n";
        let tr = Transitions::new(text, &["A", "B"]).unwrap();
        assert!(!tr.is_new());
        assert_eq!(tr.transition_tests(), "");
    }
}
