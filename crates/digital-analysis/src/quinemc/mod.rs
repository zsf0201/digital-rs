//! Quine-McCluskey minimization (`analyse/quinemc`).

pub mod primeselector;

use crate::error::ExpressionError;
use crate::expression::{ComplexityInclNotVisitor, ContextFiller, Expression, VariableVisitor};
use crate::truth_table::{BoolTable, ThreeStateValue};
use primeselector::{PrimeSelector, PrimeSelectorDefault};
use std::collections::{BTreeMap, BTreeSet};

/// Java `TableRow`.
#[derive(Clone, Debug)]
pub struct TableRow {
    pub source: BTreeSet<usize>,
    pub used: bool,
    pub optimized_flags: u64,
    pub state: u64,
    pub cols: usize,
}

impl PartialEq for TableRow {
    fn eq(&self, other: &Self) -> bool {
        self.optimized_flags == other.optimized_flags && self.state == other.state
    }
}

impl Eq for TableRow {}

impl TableRow {
    pub fn new(cols: usize) -> Self {
        TableRow {
            source: BTreeSet::new(),
            used: false,
            optimized_flags: 0,
            state: 0,
            cols,
        }
    }

    pub fn copy_of(tr: &TableRow) -> Self {
        TableRow {
            source: BTreeSet::new(),
            used: false,
            optimized_flags: tr.optimized_flags,
            state: tr.state,
            cols: tr.cols,
        }
    }

    pub fn from_bits(cols: usize, bit_value: u32) -> Self {
        let state = if cols == 0 {
            0
        } else if cols <= 32 {
            (bit_value.reverse_bits() >> (32 - cols)) as u64
        } else {
            bit_value as u64
        };
        TableRow {
            source: BTreeSet::new(),
            used: false,
            optimized_flags: 0,
            state,
            cols,
        }
    }

    pub fn new_with_source(cols: usize, bit_value: u32, index: usize, dont_care: bool) -> Self {
        let mut r = Self::from_bits(cols, bit_value);
        if !dont_care {
            r.source.insert(index);
        }
        r
    }

    pub fn set_to_optimized(&mut self, index: u32) {
        self.state &= !(1u64 << index);
        self.optimized_flags |= 1u64 << index;
    }

    pub fn set_used(&mut self) {
        self.used = true;
    }

    pub fn is_used(&self) -> bool {
        self.used
    }

    pub fn size(&self) -> usize {
        self.cols
    }

    pub fn add_source(&mut self, other: &BTreeSet<usize>) {
        self.source.extend(other.iter().copied());
    }

    pub fn get_expression(&self, vars: &[String]) -> Expression {
        let mut e: Option<Expression> = None;
        for i in 0..self.size() {
            let mask = 1u64 << i;
            if (self.optimized_flags & mask) == 0 {
                let term = if (self.state & mask) == 0 {
                    Expression::not(Expression::Variable(vars[i].clone()))
                } else {
                    Expression::Variable(vars[i].clone())
                };
                e = match e {
                    None => Some(term),
                    Some(prev) => Expression::and([prev, term]),
                };
            }
        }
        e.unwrap_or(Expression::Constant(true))
    }

    pub fn check_compatible(&self, r2: &TableRow) -> Option<u32> {
        if self.optimized_flags != r2.optimized_flags {
            return None;
        }
        let v = self.state ^ r2.state;
        if v.count_ones() != 1 {
            return None;
        }
        Some(v.trailing_zeros())
    }

    pub fn to_java_string(&self) -> String {
        let mut sb = String::new();
        for c in 0..self.cols {
            let mask = 1u64 << c;
            if (self.optimized_flags & mask) != 0 {
                sb.push('-');
            } else if (self.state & mask) != 0 {
                sb.push('1');
            } else {
                sb.push('0');
            }
        }
        for i in &self.source {
            sb.push(',');
            sb.push_str(&i.to_string());
        }
        sb
    }
}

impl PartialOrd for TableRow {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for TableRow {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.optimized_flags
            .cmp(&other.optimized_flags)
            .then(self.state.cmp(&other.state))
    }
}

/// Java `TableRows`.
#[derive(Clone, Debug, Default)]
pub struct TableRows {
    rows: BTreeMap<u64, Vec<TableRow>>,
    size: usize,
}

impl TableRows {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn size(&self) -> usize {
        self.size
    }

    pub fn is_empty(&self) -> bool {
        self.size == 0
    }

    pub fn add(&mut self, row: TableRow) {
        self.rows.entry(row.optimized_flags).or_default().push(row);
        self.size += 1;
    }

    pub fn contains(&self, r: &TableRow) -> bool {
        self.rows
            .get(&r.optimized_flags)
            .map(|l| l.iter().any(|x| x == r))
            .unwrap_or(false)
    }

    pub fn iter_rows(&self) -> impl Iterator<Item = &TableRow> {
        self.rows.values().flat_map(|v| v.iter())
    }

    pub fn list_iter(&self) -> impl Iterator<Item = &Vec<TableRow>> {
        self.rows.values()
    }

    pub fn take_rows(&mut self) -> BTreeMap<u64, Vec<TableRow>> {
        self.size = 0;
        std::mem::take(&mut self.rows)
    }
}

/// Java `QuineMcCluskey`.
pub struct QuineMcCluskey {
    pub variables: Vec<String>,
    pub rows: TableRows,
    pub primes: Vec<TableRow>,
}

impl QuineMcCluskey {
    pub fn new(variables: Vec<String>) -> Self {
        QuineMcCluskey {
            variables,
            rows: TableRows::new(),
            primes: Vec::new(),
        }
    }

    pub fn from_expression(expression: &Expression) -> Result<Self, ExpressionError> {
        let mut cf = ContextFiller::from_expression(expression);
        let vars = cf.vars().to_vec();
        let mut q = QuineMcCluskey::new(vars);
        let n = cf.row_count();
        let mut table = vec![0u8; n];
        for i in 0..n {
            cf.set_context_to(i);
            table[i] = if expression.calculate(&cf)? { 1 } else { 0 };
        }
        q.fill_table_with(&BoolTable::ByteArray(table))?;
        Ok(q)
    }

    pub fn fill_table_with(&mut self, values: &BoolTable) -> Result<&mut Self, ExpressionError> {
        let n = 1usize << self.variables.len();
        if n != values.size() {
            return Err(ExpressionError::new(format!(
                "Exact {n} values necessary, not {}",
                values.size()
            )));
        }
        for i in 0..n {
            let value = values.get(i);
            if value != ThreeStateValue::Zero {
                let dont_care = value == ThreeStateValue::DontCare;
                let index = self.rows.size() + 1;
                self.rows.add(TableRow::new_with_source(
                    self.variables.len(),
                    i as u32,
                    index,
                    dont_care,
                ));
            }
        }
        Ok(self)
    }

    pub fn simplify(expression: &Expression) -> Result<Expression, ExpressionError> {
        let mut v = ComplexityInclNotVisitor::new();
        expression.traverse(&mut v);
        let initial_cplx = v.complexity();
        let new_exp = QuineMcCluskey::from_expression(expression)?
            .simplify_default()
            .get_expression();
        let mut v2 = ComplexityInclNotVisitor::new();
        new_exp.traverse(&mut v2);
        if v2.complexity() < initial_cplx {
            Ok(new_exp)
        } else {
            Ok(expression.copy())
        }
    }

    pub fn simplify_default(&mut self) -> &mut Self {
        let mut ps = PrimeSelectorDefault::new();
        self.simplify_with(&mut ps)
    }

    pub fn simplify_with(&mut self, ps: &mut dyn PrimeSelector) -> &mut Self {
        while !self.is_finished() {
            self.simplify_step();
        }
        self.simplify_primes(ps);
        self
    }

    pub fn simplify_step(&mut self) {
        let mut new_rows = TableRows::new();
        let old = self.rows.take_rows();
        for list in old.values() {
            let mut used = vec![false; list.len()];
            for i in 0..list.len().saturating_sub(1) {
                for j in (i + 1)..list.len() {
                    let r1 = &list[i];
                    let r2 = &list[j];
                    if let Some(index) = r1.check_compatible(r2) {
                        let mut new_row = TableRow::copy_of(r1);
                        new_row.set_to_optimized(index);
                        if !new_rows.contains(&new_row) {
                            new_row.add_source(&r1.source);
                            new_row.add_source(&r2.source);
                            new_rows.add(new_row);
                        }
                        used[i] = true;
                        used[j] = true;
                    }
                }
            }
            for (i, row) in list.iter().enumerate() {
                if !used[i] && !row.source.is_empty() {
                    self.primes.push(row.clone());
                }
            }
        }
        self.rows = new_rows;
    }

    pub fn is_finished(&self) -> bool {
        self.rows.is_empty()
    }

    pub fn get_expression(&self) -> Expression {
        if self.primes.is_empty() && self.rows.is_empty() {
            return Expression::Constant(false);
        }
        let mut e = Self::add_and(None, &self.primes, &self.variables);
        e = Self::add_and(e, self.rows.iter_rows(), &self.variables);
        e.unwrap_or(Expression::Constant(false))
    }

    pub fn add_and<'a>(
        mut e: Option<Expression>,
        rows: impl IntoIterator<Item = &'a TableRow>,
        variables: &[String],
    ) -> Option<Expression> {
        for r in rows {
            let n = r.get_expression(variables);
            e = match e {
                None => Some(n),
                Some(prev) => Expression::or([prev, n]),
            };
        }
        e
    }

    pub fn simplify_primes(&mut self, prime_selector: &mut dyn PrimeSelector) {
        let mut columns: BTreeSet<usize> = BTreeSet::new();
        for r in &self.primes {
            columns.extend(r.source.iter().copied());
        }
        loop {
            let mut rows_to_delete: Vec<TableRow> = Vec::new();
            for (i, r1) in self.primes.iter().enumerate() {
                for (j, r2) in self.primes.iter().enumerate() {
                    if i != j
                        && !rows_to_delete.iter().any(|x| x == r1)
                        && r1.source.is_superset(&r2.source)
                    {
                        rows_to_delete.push(r2.clone());
                    }
                }
            }
            let mut cols_to_delete: BTreeSet<usize> = BTreeSet::new();
            for &c1 in &columns {
                for &c2 in &columns {
                    if c1 != c2
                        && !cols_to_delete.contains(&c1)
                        && Self::smaller(c1, c2, &self.primes)
                    {
                        cols_to_delete.insert(c2);
                    }
                }
            }
            if cols_to_delete.is_empty() && rows_to_delete.is_empty() {
                break;
            }
            if !rows_to_delete.is_empty() {
                self.primes
                    .retain(|p| !rows_to_delete.iter().any(|x| x == p));
            }
            for p in self.primes.iter_mut() {
                p.source.retain(|c| !cols_to_delete.contains(c));
            }
            columns.retain(|c| !cols_to_delete.contains(c));
        }
        if !columns.is_empty() {
            let mut avail = self.primes.clone();
            self.primes.clear();
            prime_selector.select(&mut self.primes, &mut avail, &mut columns);
        }
    }

    fn smaller(c1: usize, c2: usize, primes: &[TableRow]) -> bool {
        for r in primes {
            if r.source.contains(&c1) && !r.source.contains(&c2) {
                return false;
            }
        }
        true
    }
}

/// Java `QuineMcCluskeyExam`.
pub struct QuineMcCluskeyExam {
    inner: QuineMcCluskey,
}

impl QuineMcCluskeyExam {
    pub fn new(variables: Vec<String>) -> Self {
        QuineMcCluskeyExam {
            inner: QuineMcCluskey::new(variables),
        }
    }

    pub fn fill_table_with(&mut self, values: &BoolTable) -> Result<&mut Self, ExpressionError> {
        self.inner.fill_table_with(values)?;
        Ok(self)
    }

    pub fn simplify_with(&mut self, ps: &mut dyn PrimeSelector) -> &mut Self {
        while !self.inner.is_finished() {
            self.inner.simplify_step();
        }
        self.simplify_primes(ps);
        self
    }

    pub fn get_expression(&self) -> Expression {
        self.inner.get_expression()
    }

    pub fn primes(&self) -> &[TableRow] {
        &self.inner.primes
    }

    pub fn simplify_primes(&mut self, prime_selector: &mut dyn PrimeSelector) {
        let mut primes = std::mem::take(&mut self.inner.primes);
        let mut primes_avail = primes.clone();
        primes.clear();
        let mut term_indices: BTreeSet<usize> = BTreeSet::new();
        for r in &primes_avail {
            term_indices.extend(r.source.iter().copied());
        }
        for pr in term_indices.clone() {
            let mut found: Option<TableRow> = None;
            for tr in &primes_avail {
                if tr.source.contains(&pr) {
                    if found.is_none() {
                        found = Some(tr.clone());
                    } else {
                        found = None;
                        break;
                    }
                }
            }
            if let Some(f) = found {
                if !primes.iter().any(|p| p == &f) {
                    primes.push(f);
                }
            }
        }
        primes_avail.retain(|p| !primes.iter().any(|x| x == p));
        for pr in &primes {
            for i in &pr.source {
                term_indices.remove(i);
            }
        }
        if !term_indices.is_empty() {
            primes_avail.retain(|tr| tr.source.iter().any(|i| term_indices.contains(i)));
            prime_selector.select(&mut primes, &mut primes_avail, &mut term_indices);
        }
        self.inner.primes = primes;
    }
}

/// Java `IndependentChecker`.
pub struct IndependentChecker<'a> {
    bool_table: &'a BoolTable,
    vars: usize,
    check_size: usize,
}

impl<'a> IndependentChecker<'a> {
    pub fn new(bool_table: &'a BoolTable) -> Self {
        let mut v = 0usize;
        let mut s = bool_table.size();
        while s > 1 {
            s /= 2;
            v += 1;
        }
        IndependentChecker {
            bool_table,
            vars: v,
            check_size: bool_table.size() / 2,
        }
    }

    pub fn vars(&self) -> usize {
        self.vars
    }

    pub fn is_independent_from(&self, var_num: usize) -> bool {
        if var_num >= self.vars {
            return true;
        }
        let bit_mask = 1usize << (self.vars - var_num - 1);
        let low_mask = bit_mask - 1;
        let high_mask = !low_mask;
        for n in 0..self.check_size {
            let i1 = (n & low_mask) | ((n & high_mask) << 1);
            let i2 = i1 | bit_mask;
            let v1 = self.bool_table.get(i1);
            let v2 = self.bool_table.get(i2);
            if v1 == v2 {
                continue;
            }
            if v1 == ThreeStateValue::DontCare || v2 == ThreeStateValue::DontCare {
                continue;
            }
            return false;
        }
        true
    }

    pub fn remove_var(&self, var_num: usize) -> BoolTable {
        if var_num >= self.vars {
            panic!("variable does not exist");
        }
        let bit_mask = 1usize << (self.vars - var_num - 1);
        let low_mask = bit_mask - 1;
        let high_mask = !low_mask;
        let size = 1usize << (self.vars - 1);
        let mut out = vec![0u8; size];
        for n in 0..size {
            let i = (n & low_mask) | ((n & high_mask) << 1);
            let mut v = self.bool_table.get(i);
            if v == ThreeStateValue::DontCare {
                v = self.bool_table.get(i | bit_mask);
            }
            out[n] = v.as_int();
        }
        BoolTable::ByteArray(out)
    }
}

/// Java `TableReducer`.
pub struct TableReducer {
    vars: Vec<String>,
    table: BoolTable,
}

impl TableReducer {
    pub fn new(vars: Vec<String>, table: BoolTable) -> Self {
        TableReducer { vars, table }
    }

    pub fn can_reduce(&mut self) -> bool {
        if let BoolTable::Expanded { table, vars, .. } = &self.table {
            self.vars = vars.clone();
            self.table = BoolTable::ByteArray(table.clone());
            self.can_reduce_only_check_table();
            true
        } else {
            self.can_reduce_only_check_table()
        }
    }

    pub fn can_reduce_only_check_table(&mut self) -> bool {
        let mut is_reduced = false;
        let mut var = 0usize;
        while var < self.vars.len() {
            let ic = IndependentChecker::new(&self.table);
            if ic.is_independent_from(var) {
                self.vars.remove(var);
                self.table = ic.remove_var(var);
                is_reduced = true;
            } else {
                var += 1;
            }
        }
        is_reduced
    }

    pub fn vars(&self) -> &[String] {
        &self.vars
    }

    pub fn table(&self) -> &BoolTable {
        &self.table
    }
}

/// Helper: evaluate an expression into a `BoolTable` over its own variables.
pub fn bool_table_from_expression(expression: &Expression) -> Result<BoolTable, ExpressionError> {
    let mut cf = ContextFiller::from_expression(expression);
    let n = cf.row_count();
    let mut table = vec![0u8; n];
    for i in 0..n {
        cf.set_context_to(i);
        table[i] = if expression.calculate(&cf)? { 1 } else { 0 };
    }
    Ok(BoolTable::ByteArray(table))
}

/// Helper: variables of an expression in sorted order.
pub fn expression_variables(expression: &Expression) -> Vec<String> {
    let mut vv = VariableVisitor::new();
    expression.traverse(&mut vv);
    vv.into_variables().into_iter().collect()
}
