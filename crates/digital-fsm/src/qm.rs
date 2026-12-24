//! Quine-McCluskey minimiser used by the FSM optimizer.
//!
//! Port of `de.neemann.digital.analyse.quinemc.*` and
//! `MinimizerQuineMcCluskey`. The complexity metric used by `Optimizer`
//! (`ComplexityListener`) sums the complexity of *all* minimal solutions
//! returned by `PrimeSelectorDefault` (brute force for <= 22 primes), so the
//! prime selectors are ported as well.

use std::collections::{BTreeMap, BTreeSet};

use crate::error::FsmError;
use crate::expr::Expr;

#[derive(Clone, Debug)]
struct TableRow {
    source: BTreeSet<usize>,
    used: bool,
    optimized_flags: u64,
    state: u64,
    cols: usize,
}

impl TableRow {
    fn new(cols: usize, bit_value: u32, index: usize, dont_care: bool) -> Self {
        let shift = 32u32.saturating_sub(cols as u32);
        let state = (bit_value.reverse_bits() as u64) >> shift;
        let mut source = BTreeSet::new();
        if !dont_care {
            source.insert(index);
        }
        TableRow {
            source,
            used: false,
            optimized_flags: 0,
            state,
            cols,
        }
    }

    fn copy_of(other: &TableRow) -> Self {
        TableRow {
            source: BTreeSet::new(),
            used: false,
            optimized_flags: other.optimized_flags,
            state: other.state,
            cols: other.cols,
        }
    }

    fn set_to_optimized(&mut self, index: usize) {
        self.state &= !(1u64 << index);
        self.optimized_flags |= 1u64 << index;
    }

    fn set_used(&mut self) {
        self.used = true;
    }

    fn add_source(&mut self, source: &BTreeSet<usize>) {
        self.source.extend(source.iter().copied());
    }

    fn check_compatible(&self, other: &TableRow) -> Option<usize> {
        if self.optimized_flags != other.optimized_flags {
            return None;
        }
        let v = self.state ^ other.state;
        if v.count_ones() != 1 {
            return None;
        }
        Some(v.trailing_zeros() as usize)
    }

    fn get_expression(&self, vars: &[String]) -> Expr {
        let mut e: Option<Expr> = None;
        for (i, var_name) in vars.iter().enumerate().take(self.cols) {
            let mask = 1u64 << i;
            if self.optimized_flags & mask == 0 {
                let var = Expr::Variable(var_name.clone());
                let term = if self.state & mask == 0 {
                    Expr::not(var)
                } else {
                    var
                };
                e = Some(match e {
                    None => term,
                    Some(e) => Expr::and(vec![e, term]),
                });
            }
        }
        e.unwrap_or(Expr::Constant(true))
    }
}

impl PartialEq for TableRow {
    fn eq(&self, other: &Self) -> bool {
        self.optimized_flags == other.optimized_flags && self.state == other.state
    }
}

impl Eq for TableRow {}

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

#[derive(Clone, Debug, Default)]
struct TableRows {
    rows: BTreeMap<u64, Vec<TableRow>>,
    size: usize,
}

impl TableRows {
    fn new() -> Self {
        Self::default()
    }

    fn add(&mut self, row: TableRow) {
        self.rows.entry(row.optimized_flags).or_default().push(row);
        self.size += 1;
    }

    fn contains(&self, row: &TableRow) -> bool {
        self.rows
            .get(&row.optimized_flags)
            .map(|list| list.iter().any(|r| r == row))
            .unwrap_or(false)
    }

    fn is_empty(&self) -> bool {
        self.size == 0
    }

    fn iter(&self) -> impl Iterator<Item = &TableRow> {
        self.rows.values().flat_map(|v| v.iter())
    }

    fn lists_mut(&mut self) -> impl Iterator<Item = &mut Vec<TableRow>> {
        self.rows.values_mut()
    }
}

struct QuineMcCluskey {
    variables: Vec<String>,
    rows: TableRows,
    primes: Vec<TableRow>,
}

impl QuineMcCluskey {
    fn new(variables: &[String]) -> Self {
        QuineMcCluskey {
            variables: variables.to_vec(),
            rows: TableRows::new(),
            primes: Vec::new(),
        }
    }

    fn fill_table_with(&mut self, values: &[u8]) -> Result<(), FsmError> {
        let n = 1usize << self.variables.len();
        if n != values.len() {
            return Err(FsmError::Expression(format!(
                "Exact {n} values necessary, not {}",
                values.len()
            )));
        }
        for (i, value) in values.iter().enumerate() {
            if *value != 0 {
                let row = TableRow::new(
                    self.variables.len(),
                    i as u32,
                    self.rows.size + 1,
                    *value == 2,
                );
                self.rows.add(row);
            }
        }
        Ok(())
    }

    fn simplify(&mut self, prime_selector: Option<&mut dyn PrimeSelector>) -> Result<(), FsmError> {
        while !self.rows.is_empty() {
            self.simplify_step();
        }
        self.simplify_primes(prime_selector)
    }

    fn simplify_step(&mut self) {
        let mut new_rows = TableRows::new();
        for list in self.rows.lists_mut() {
            let len = list.len();
            for i in 0..len.saturating_sub(1) {
                for j in (i + 1)..len {
                    if let Some(index) = list[i].check_compatible(&list[j]) {
                        let mut new_row = TableRow::copy_of(&list[i]);
                        new_row.set_to_optimized(index);
                        if !new_rows.contains(&new_row) {
                            new_row.add_source(&list[i].source);
                            new_row.add_source(&list[j].source);
                            new_rows.add(new_row);
                        }
                        list[i].set_used();
                        list[j].set_used();
                    }
                }
            }
        }
        for row in self.rows.iter() {
            if !row.used && !row.source.is_empty() {
                self.primes.push(row.clone());
            }
        }
        self.rows = new_rows;
    }

    fn simplify_primes(
        &mut self,
        prime_selector: Option<&mut dyn PrimeSelector>,
    ) -> Result<(), FsmError> {
        let mut columns: BTreeSet<usize> = BTreeSet::new();
        for r in &self.primes {
            columns.extend(r.source.iter().copied());
        }

        loop {
            let mut rows_to_delete: BTreeSet<usize> = BTreeSet::new();
            for i in 0..self.primes.len() {
                if rows_to_delete.contains(&i) {
                    continue;
                }
                for j in 0..self.primes.len() {
                    if i != j
                        && !rows_to_delete.contains(&i)
                        && self.primes[i].source.is_superset(&self.primes[j].source)
                    {
                        rows_to_delete.insert(j);
                    }
                }
            }

            let mut cols_to_delete: BTreeSet<usize> = BTreeSet::new();
            for &c1 in &columns {
                if cols_to_delete.contains(&c1) {
                    continue;
                }
                for &c2 in &columns {
                    if c1 != c2 && !cols_to_delete.contains(&c1) && smaller(c1, c2, &self.primes) {
                        cols_to_delete.insert(c2);
                    }
                }
            }

            if cols_to_delete.is_empty() && rows_to_delete.is_empty() {
                break;
            }

            let mut idx = 0usize;
            self.primes.retain(|_| {
                let keep = !rows_to_delete.contains(&idx);
                idx += 1;
                keep
            });
            for p in &mut self.primes {
                p.source.retain(|c| !cols_to_delete.contains(c));
            }
            columns.retain(|c| !cols_to_delete.contains(c));
        }

        if let Some(ps) = prime_selector
            && !columns.is_empty()
        {
            let avail = self.primes.clone();
            self.primes.clear();
            ps.select(&mut self.primes, avail, &mut columns)?;
        }
        Ok(())
    }

    fn get_expression(&self) -> Expr {
        if self.primes.is_empty() && self.rows.is_empty() {
            return Expr::Constant(false);
        }
        let e = Self::add_and(None, self.primes.iter(), &self.variables);
        let e = Self::add_and(e, self.rows.iter(), &self.variables);
        e.unwrap_or(Expr::Constant(false))
    }

    fn add_and<'a>(
        mut e: Option<Expr>,
        rows: impl IntoIterator<Item = &'a TableRow>,
        vars: &[String],
    ) -> Option<Expr> {
        for r in rows {
            let n = r.get_expression(vars);
            e = Some(match e {
                None => n,
                Some(e) => Expr::or(vec![e, n]),
            });
        }
        e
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

trait PrimeSelector {
    fn select(
        &mut self,
        primes: &mut Vec<TableRow>,
        primes_avail: Vec<TableRow>,
        term_indices: &mut BTreeSet<usize>,
    ) -> Result<(), FsmError>;

    fn get_all_solutions(&self) -> Option<&Vec<Vec<TableRow>>> {
        None
    }
}

struct BruteForceGetAll {
    found_solutions: Vec<Vec<TableRow>>,
}

impl BruteForceGetAll {
    fn new() -> Self {
        BruteForceGetAll {
            found_solutions: Vec::new(),
        }
    }
}

impl PrimeSelector for BruteForceGetAll {
    fn select(
        &mut self,
        primes: &mut Vec<TableRow>,
        primes_avail: Vec<TableRow>,
        term_indices: &mut BTreeSet<usize>,
    ) -> Result<(), FsmError> {
        if primes_avail.len() > 31 {
            return Err(FsmError::Expression("to many primes".into()));
        }
        let comb = 1usize << primes_avail.len();
        let mut list: Vec<usize> = (1..comb).collect();
        list.sort_by_key(|i| i.count_ones());

        let mut primes_used = 0u32;
        let mut found_solutions: Vec<Vec<TableRow>> = Vec::new();

        for mask in list {
            if primes_used != 0 && mask.count_ones() > primes_used {
                break;
            }
            let mut indices_open = term_indices.clone();
            let mut m = mask;
            for a_prime in &primes_avail {
                if m & 1 != 0 {
                    for s in &a_prime.source {
                        indices_open.remove(s);
                    }
                }
                m >>= 1;
            }
            if indices_open.is_empty() {
                primes_used = mask.count_ones();
                let mut single_solution = primes.clone();
                let mut m = mask;
                for a_prime in &primes_avail {
                    if m & 1 != 0 {
                        single_solution.push(a_prime.clone());
                    }
                    m >>= 1;
                }
                found_solutions.push(single_solution);
            }
        }
        let Some(first) = found_solutions.first() else {
            return Err(FsmError::Expression("no prime cover found".into()));
        };
        *primes = first.clone();
        self.found_solutions = found_solutions;
        Ok(())
    }

    fn get_all_solutions(&self) -> Option<&Vec<Vec<TableRow>>> {
        Some(&self.found_solutions)
    }
}

struct LargestFirst;

impl PrimeSelector for LargestFirst {
    fn select(
        &mut self,
        primes: &mut Vec<TableRow>,
        mut primes_avail: Vec<TableRow>,
        term_indices: &mut BTreeSet<usize>,
    ) -> Result<(), FsmError> {
        while !term_indices.is_empty() {
            let mut best_row: Option<usize> = None;
            let mut max_count = 0usize;
            for (idx, tr) in primes_avail.iter().enumerate() {
                let count = tr
                    .source
                    .iter()
                    .filter(|i| term_indices.contains(i))
                    .count();
                if count > max_count {
                    max_count = count;
                    best_row = Some(idx);
                }
            }
            let Some(idx) = best_row else {
                break;
            };
            let row = primes_avail.remove(idx);
            for s in &row.source {
                term_indices.remove(s);
            }
            primes.push(row);
        }
        Ok(())
    }
}

enum SelectedSelector {
    None,
    Brute(BruteForceGetAll),
    Largest(LargestFirst),
}

struct PrimeSelectorDefault {
    selected: SelectedSelector,
}

impl PrimeSelectorDefault {
    fn new() -> Self {
        PrimeSelectorDefault {
            selected: SelectedSelector::None,
        }
    }
}

impl PrimeSelector for PrimeSelectorDefault {
    fn select(
        &mut self,
        primes: &mut Vec<TableRow>,
        primes_avail: Vec<TableRow>,
        term_indices: &mut BTreeSet<usize>,
    ) -> Result<(), FsmError> {
        if primes_avail.len() <= 22 {
            let mut ps = BruteForceGetAll::new();
            ps.select(primes, primes_avail, term_indices)?;
            self.selected = SelectedSelector::Brute(ps);
        } else {
            let mut ps = LargestFirst;
            ps.select(primes, primes_avail, term_indices)?;
            self.selected = SelectedSelector::Largest(ps);
        }
        Ok(())
    }

    fn get_all_solutions(&self) -> Option<&Vec<Vec<TableRow>>> {
        match &self.selected {
            SelectedSelector::Brute(ps) => ps.get_all_solutions(),
            _ => None,
        }
    }
}

/// Java `MinimizerQuineMcCluskey`: returns all minimal solutions when the
/// brute-force selector was used, otherwise the single selected expression.
pub fn minimize_all(vars: &[String], values: &[u8]) -> Result<Vec<Expr>, FsmError> {
    let mut qmc = QuineMcCluskey::new(vars);
    qmc.fill_table_with(values)?;
    let mut ps = PrimeSelectorDefault::new();
    qmc.simplify(Some(&mut ps))?;
    let e = qmc.get_expression();
    if let Some(sols) = ps.get_all_solutions() {
        let mut out = Vec::with_capacity(sols.len());
        for s in sols {
            out.push(
                QuineMcCluskey::add_and(None, s.iter(), vars).unwrap_or(Expr::Constant(false)),
            );
        }
        Ok(out)
    } else {
        Ok(vec![e])
    }
}

/// Returns the first minimised expression (what `ExpressionListenerStore.getFirst()` sees).
pub fn minimize_first(vars: &[String], values: &[u8]) -> Result<Expr, FsmError> {
    let mut all = minimize_all(vars, values)?;
    if all.is_empty() {
        return Err(FsmError::Expression("no minimised expression".into()));
    }
    Ok(all.remove(0))
}

/// Java `Optimizer.ComplexityListener`: sums the complexity of every solution.
pub fn minimize_complexity(vars: &[String], values: &[u8]) -> Result<usize, FsmError> {
    let all = minimize_all(vars, values)?;
    Ok(all.iter().map(|e| e.complexity()).sum())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vars(names: &[&str]) -> Vec<String> {
        names.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn minimizes_simple_functions() {
        // Z_0^n -> not(Z_0^n)
        let v = vars(&["Z_0^n"]);
        assert_eq!(
            minimize_first(&v, &[1, 0]).unwrap().to_string(),
            "not(Z_0^n)"
        );
        // Run -> or(and(Run,not(Z_0^n)),and(not(Run),Z_0^n))
        let v = vars(&["Z_0^n", "Run"]);
        let values = [0, 1, 1, 0];
        assert_eq!(
            minimize_first(&v, &values).unwrap().to_string(),
            "or(and(Run,not(Z_0^n)),and(not(Run),Z_0^n))"
        );
    }

    #[test]
    fn minimizes_three_variable_majority() {
        let v = vars(&["A", "B", "C"]);
        let mut values = vec![0u8; 8];
        for row in [3usize, 5, 6, 7] {
            values[row] = 1;
        }
        let e = minimize_first(&v, &values).unwrap();
        assert_eq!(e.to_string(), "or(and(A,C),and(A,B),and(B,C))");
        // Java ComplexityVisitorL: sum of operand counts of all operations.
        assert_eq!(e.complexity(), 9);
    }

    #[test]
    fn handles_dont_care_and_constants() {
        let v = vars(&["A", "B"]);
        // Java QuineMcCluskey.getExpression returns Constant.ZERO without rows,
        // even if every row is a don't-care.
        let e = minimize_first(&v, &[2, 2, 2, 2]).unwrap();
        assert_eq!(e.to_string(), "false");
        let e = minimize_first(&v, &[0, 0, 0, 0]).unwrap();
        assert_eq!(e.to_string(), "false");
        let e = minimize_first(&v, &[1, 1, 1, 1]).unwrap();
        assert_eq!(e.to_string(), "true");
    }
}
