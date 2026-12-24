//! Truth table export formats (port of `analyse/format/TruthTableFormatter*`
//! and `ExpressionListenerCSVCondensed`).
//!
//! The functions are independent of the analysis crate: callers pass the
//! variable names, result names and the result columns (row-major or
//! column-major) directly.

use std::collections::{BTreeSet, HashMap};
use std::fmt;

type GeneratorState = (usize, Vec<usize>, Vec<(usize, u8)>);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TableExportError {
    pub message: String,
}

impl TableExportError {
    pub fn new(message: impl Into<String>) -> Self {
        TableExportError {
            message: message.into(),
        }
    }
}

impl fmt::Display for TableExportError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for TableExportError {}

/// Java `ThreeStateValue`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ThreeState {
    Zero,
    One,
    DontCare,
}

impl ThreeState {
    pub fn from_int(v: u8) -> Self {
        match v {
            0 => ThreeState::Zero,
            1 => ThreeState::One,
            _ => ThreeState::DontCare,
        }
    }

    pub fn as_int(self) -> u8 {
        match self {
            ThreeState::Zero => 0,
            ThreeState::One => 1,
            ThreeState::DontCare => 2,
        }
    }

    /// Java `ThreeStateValue.toString()` (used by CSV export).
    pub fn as_str(self) -> &'static str {
        match self {
            ThreeState::Zero => "0",
            ThreeState::One => "1",
            ThreeState::DontCare => "X",
        }
    }

    /// Java `TruthTableFormatterTestCase.formatValue()` (lowercase `x`).
    pub fn as_test_case_str(self) -> &'static str {
        match self {
            ThreeState::Zero => "0",
            ThreeState::One => "1",
            ThreeState::DontCare => "x",
        }
    }

    pub fn from_bool(b: bool) -> Self {
        if b { ThreeState::One } else { ThreeState::Zero }
    }
}

/// A truth table with named inputs and result columns.
///
/// `columns[result][row]` stores the result value for the row; input values
/// are derived from the row index (first variable is the most significant
/// bit, matching Java `ContextFiller` / `BitSetter`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TruthTableData {
    pub vars: Vec<String>,
    pub results: Vec<String>,
    pub columns: Vec<Vec<ThreeState>>,
}

impl TruthTableData {
    pub fn new(
        vars: Vec<String>,
        results: Vec<String>,
        columns: Vec<Vec<ThreeState>>,
    ) -> Result<Self, TableExportError> {
        let rows = row_count(vars.len())?;
        if columns.len() != results.len() {
            return Err(TableExportError::new(
                "The number of result columns does not match the result names.",
            ));
        }
        for (i, col) in columns.iter().enumerate() {
            if col.len() != rows {
                return Err(TableExportError::new(format!(
                    "Result column {} has {} rows, expected {rows}.",
                    results[i],
                    col.len()
                )));
            }
        }
        Ok(TruthTableData {
            vars,
            results,
            columns,
        })
    }

    /// Builds a table from row-major result rows (`rows[row][result]`).
    pub fn from_rows(
        vars: Vec<String>,
        results: Vec<String>,
        rows: &[Vec<ThreeState>],
    ) -> Result<Self, TableExportError> {
        let expected = row_count(vars.len())?;
        if rows.len() != expected {
            return Err(TableExportError::new(format!(
                "Expected {expected} rows, found {}.",
                rows.len()
            )));
        }
        let mut columns = vec![Vec::with_capacity(expected); results.len()];
        for row in rows {
            if row.len() != results.len() {
                return Err(TableExportError::new(
                    "The number of row values does not match the result names.",
                ));
            }
            for (c, v) in row.iter().enumerate() {
                columns[c].push(*v);
            }
        }
        Ok(TruthTableData {
            vars,
            results,
            columns,
        })
    }

    pub fn rows(&self) -> usize {
        1usize << self.vars.len()
    }

    pub fn value(&self, row: usize, result: usize) -> ThreeState {
        self.columns[result][row]
    }

    /// Input value of `var` in `row` (first variable is the MSB).
    pub fn input_value(&self, row: usize, var: usize) -> bool {
        let shift = self.vars.len() - 1 - var;
        ((row >> shift) & 1) != 0
    }

    /// Java `CSVImporter.readCSV(String)`.
    pub fn from_csv(csv: &str) -> Result<Self, TableExportError> {
        let mut lines = csv.lines();
        let header = loop {
            match lines.next() {
                Some(l) if !l.is_empty() => break l,
                Some(_) => continue,
                None => return Err(TableExportError::new("No header found!")),
            }
        };
        let mut vars = Vec::new();
        let mut results = Vec::new();
        let mut in_results = false;
        for cell in header.split(',') {
            let h = cell.trim();
            if h.is_empty() {
                in_results = true;
            } else if in_results {
                results.push(h.to_string());
            } else {
                vars.push(h.to_string());
            }
        }
        if results.is_empty() {
            return Err(TableExportError::new("No output values found!"));
        }
        let rows = row_count(vars.len())?;
        let mut columns = vec![vec![ThreeState::Zero; rows]; results.len()];
        let var_count = vars.len();
        let result_count = results.len();
        for line in lines {
            let line = line.trim();
            if line.is_empty() {
                continue;
            }
            let mut mask: usize = if var_count == 0 {
                0
            } else {
                1usize << (var_count - 1)
            };
            let mut row = 0usize;
            let mut dc: Vec<usize> = Vec::new();
            let mut r_col = 0usize;
            let mut generator: Option<GeneratorState> = None;
            for cell in line.split(',') {
                let e = cell.trim().to_lowercase();
                if e.is_empty() {
                    if generator.is_none() {
                        generator = Some((row, dc.clone(), Vec::new()));
                    }
                } else if let Some((_, _, cols)) = generator.as_mut() {
                    if r_col >= result_count {
                        return Err(TableExportError::new("Too many values in one line!"));
                    }
                    if e == "1" {
                        cols.push((r_col, 1));
                    } else if e == "x" {
                        cols.push((r_col, 2));
                    }
                    r_col += 1;
                } else {
                    if mask == 0 {
                        return Err(TableExportError::new("Too many values in one line!"));
                    }
                    if e == "1" {
                        row |= mask;
                    } else if e == "x" {
                        dc.push(mask);
                    }
                    mask >>= 1;
                }
            }
            if mask != 0 {
                return Err(TableExportError::new("Not enough values in one line!"));
            }
            if let Some((base_row, dc, cols)) = generator {
                if cols.is_empty() {
                    continue;
                }
                if dc.is_empty() {
                    for (c, v) in cols {
                        columns[c][base_row] = ThreeState::from_int(v);
                    }
                } else {
                    let dc_rows = 1usize << dc.len();
                    for i in 0..dc_rows {
                        let mut r = base_row;
                        let mut bit_mask = 1usize;
                        for or_mask in &dc {
                            if (i & bit_mask) != 0 {
                                r |= *or_mask;
                            }
                            bit_mask <<= 1;
                        }
                        for (c, v) in &cols {
                            columns[*c][r] = ThreeState::from_int(*v);
                        }
                    }
                }
            }
        }
        Ok(TruthTableData {
            vars,
            results,
            columns,
        })
    }
}

fn row_count(vars: usize) -> Result<usize, TableExportError> {
    if vars > 20 {
        return Err(TableExportError::new("Too many variables!"));
    }
    Ok(1usize << vars)
}

/// Bus description used by `TruthTableFormatterTestCase` (Java
/// `ModelAnalyserInfo.Bus`). `signals` are in LSB-first order, matching the
/// original model analyser.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Bus {
    pub name: String,
    pub signals: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BusInfo {
    pub inputs: Vec<Bus>,
    pub outputs: Vec<Bus>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum OutType {
    Normal,
    FirstBin,
    Bin,
}

/// Java `TruthTableFormatterCSV`.
pub fn format_csv(table: &TruthTableData) -> String {
    let mut out = String::new();
    for v in &table.vars {
        out.push_str(v);
        out.push(',');
    }
    for r in &table.results {
        out.push(',');
        out.push_str(r);
    }
    out.push('\n');
    for row in 0..table.rows() {
        for c in 0..table.vars.len() {
            out.push(if table.input_value(row, c) { '1' } else { '0' });
            out.push(',');
        }
        for col in table.columns.iter().take(table.results.len()) {
            out.push(',');
            out.push_str(col[row].as_str());
        }
        out.push('\n');
    }
    out
}

/// Java `TruthTableFormatterHex`.
pub fn format_hex(table: &TruthTableData) -> Result<String, TableExportError> {
    if table.results.len() > 63 {
        return Err(TableExportError::new("The table has too many columns!"));
    }
    if table.results.is_empty() {
        return Err(TableExportError::new("The table has no result columns!"));
    }
    let mut out = String::from("v2.0 raw\n");
    for row in 0..table.rows() {
        let mut val = 0u64;
        let mut mask = 1u64;
        for col in table.columns.iter().take(table.results.len()) {
            if col[row] == ThreeState::One {
                val |= mask;
            }
            mask = mask.wrapping_mul(2);
        }
        out.push_str(&format!("{val:x}\n"));
    }
    Ok(out)
}

/// Java `TruthTableFormatterLaTeX`.
pub fn format_latex(table: &TruthTableData) -> String {
    let mut out = String::new();
    out.push_str("\\begin{center}\n\\begin{tabular}{");
    for _ in &table.vars {
        out.push('c');
    }
    out.push('|');
    for _ in &table.results {
        out.push('c');
    }
    out.push_str("}\n");
    for v in &table.vars {
        out.push('$');
        out.push_str(&latex_ident(v));
        out.push_str("$&");
    }
    for (i, r) in table.results.iter().enumerate() {
        out.push('$');
        out.push_str(&latex_ident(r));
        out.push('$');
        if i + 1 < table.results.len() {
            out.push('&');
        }
    }
    out.push_str("\\\\\n");
    out.push_str("\\hline\n");
    for row in 0..table.rows() {
        for c in 0..table.vars.len() {
            out.push_str(if table.input_value(row, c) {
                "$1$"
            } else {
                "$0$"
            });
            out.push('&');
        }
        for col in 0..table.results.len() {
            out.push_str(match table.columns[col][row] {
                ThreeState::One => "$1$",
                ThreeState::Zero => "$0$",
                ThreeState::DontCare => "-",
            });
            if col + 1 < table.results.len() {
                out.push('&');
            }
        }
        out.push_str("\\\\\n");
    }
    out.push_str("\\end{tabular}\n\\end{center}\n");
    out
}

/// Java `TruthTableFormatterTestCase` without bus information.
pub fn format_test_case(table: &TruthTableData) -> String {
    format_test_case_with_buses(table, &BusInfo::default())
}

/// Java `TruthTableFormatterTestCase` with optional input/output buses.
pub fn format_test_case_with_buses(table: &TruthTableData, buses: &BusInfo) -> String {
    let mut out = String::new();
    let input_types = out_vars(&mut out, &table.vars, &buses.inputs);
    let output_types = out_vars(&mut out, &table.results, &buses.outputs);
    out.push_str("\n\n");
    for row in 0..table.rows() {
        for (idx, ty) in input_types.iter().enumerate() {
            let v = ThreeState::from_bool(table.input_value(row, idx));
            out_value(&mut out, *ty, v);
        }
        for (idx, ty) in output_types.iter().enumerate() {
            out_value(&mut out, *ty, table.columns[idx][row]);
        }
        out.push('\n');
    }
    out
}

fn out_vars(out: &mut String, vars: &[String], buses: &[Bus]) -> Vec<OutType> {
    let mut map: HashMap<&str, &str> = HashMap::new();
    for b in buses {
        let mut last = None;
        for s in &b.signals {
            map.insert(s.as_str(), "");
            last = Some(s.as_str());
        }
        if let Some(last) = last {
            map.insert(last, b.name.as_str());
        }
    }
    let mut types = Vec::with_capacity(vars.len());
    for n in vars {
        match map.get(n.as_str()) {
            None => {
                out.push_str(n);
                out.push(' ');
                types.push(OutType::Normal);
            }
            Some(r) if !r.is_empty() => {
                out.push_str(r);
                out.push(' ');
                types.push(OutType::FirstBin);
            }
            Some(_) => types.push(OutType::Bin),
        }
    }
    types
}

fn out_value(out: &mut String, ty: OutType, v: ThreeState) {
    match ty {
        OutType::Normal => {
            out.push(' ');
            out.push_str(v.as_test_case_str());
        }
        OutType::FirstBin => {
            out.push_str(" 0b");
            out.push_str(v.as_test_case_str());
        }
        OutType::Bin => out.push_str(v.as_test_case_str()),
    }
}

/// Java `ExpressionListenerCSVCondensed`: one row per prime implicant.
pub fn format_csv_condensed(table: &TruthTableData) -> Result<String, TableExportError> {
    if table.vars.len() > 20 {
        return Err(TableExportError::new("Too many variables!"));
    }
    let mut out = String::new();
    for v in &table.vars {
        out.push_str(v);
        out.push(',');
    }
    for r in &table.results {
        out.push(',');
        out.push_str(r);
    }
    out.push('\n');
    let n = table.vars.len();
    for col in 0..table.results.len() {
        let primes = prime_implicants(&table.columns[col], n)?;
        for p in primes {
            for var in 0..n {
                let bit = 1u32 << (n - 1 - var);
                if p.mask & bit != 0 {
                    out.push_str("X,");
                } else if p.value & bit != 0 {
                    out.push_str("1,");
                } else {
                    out.push_str("0,");
                }
            }
            for j in 0..table.results.len() {
                if j == col {
                    out.push_str(",1");
                } else {
                    out.push_str(",0");
                }
            }
            out.push('\n');
        }
    }
    Ok(out)
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Implicant {
    value: u32,
    mask: u32,
    covered: BTreeSet<usize>,
}

fn prime_implicants(
    column: &[ThreeState],
    vars: usize,
) -> Result<Vec<Implicant>, TableExportError> {
    let rows = 1usize << vars;
    let mut minterms = BTreeSet::new();
    let mut current: Vec<Implicant> = Vec::new();
    for (row, state) in column.iter().enumerate().take(rows) {
        match *state {
            ThreeState::One => {
                minterms.insert(row);
                current.push(Implicant {
                    value: row as u32,
                    mask: 0,
                    covered: BTreeSet::from([row]),
                });
            }
            ThreeState::DontCare => {
                current.push(Implicant {
                    value: row as u32,
                    mask: 0,
                    covered: BTreeSet::new(),
                });
            }
            ThreeState::Zero => {}
        }
    }
    if minterms.is_empty() {
        return Ok(Vec::new());
    }
    if current.len() == rows {
        return Ok(vec![Implicant {
            value: 0,
            mask: if vars == 0 { 0 } else { (1u32 << vars) - 1 },
            covered: minterms,
        }]);
    }
    let mut primes: Vec<Implicant> = Vec::new();
    while !current.is_empty() {
        let mut used = vec![false; current.len()];
        let mut next: Vec<Implicant> = Vec::new();
        for i in 0..current.len() {
            for j in (i + 1)..current.len() {
                if current[i].mask != current[j].mask {
                    continue;
                }
                let diff = current[i].value ^ current[j].value;
                if diff.count_ones() != 1 {
                    continue;
                }
                let new_value = current[i].value & current[j].value;
                let new_mask = current[i].mask | diff;
                let mut covered = current[i].covered.clone();
                covered.extend(current[j].covered.iter().copied());
                if let Some(existing) = next
                    .iter_mut()
                    .find(|p| p.value == new_value && p.mask == new_mask)
                {
                    existing.covered.extend(covered);
                } else {
                    next.push(Implicant {
                        value: new_value,
                        mask: new_mask,
                        covered,
                    });
                }
                used[i] = true;
                used[j] = true;
            }
        }
        for (i, row) in current.iter().enumerate() {
            if !used[i]
                && !row.covered.is_empty()
                && !primes
                    .iter()
                    .any(|p| p.value == row.value && p.mask == row.mask)
            {
                primes.push(row.clone());
            }
        }
        current = next;
    }
    // Remove primes whose covered minterms are a subset of another prime.
    let mut reduced: Vec<Implicant> = Vec::new();
    for (i, p) in primes.iter().enumerate() {
        let dominated = primes
            .iter()
            .enumerate()
            .any(|(j, q)| i != j && p.covered.is_subset(&q.covered) && p.covered != q.covered);
        if !dominated {
            reduced.push(p.clone());
        }
    }
    // Essential primes first, then greedy cover.
    let mut selected: Vec<Implicant> = Vec::new();
    let mut uncovered = minterms.clone();
    for m in &minterms {
        let covering: Vec<&Implicant> = reduced.iter().filter(|p| p.covered.contains(m)).collect();
        if covering.len() == 1 {
            let p = covering[0];
            if !selected
                .iter()
                .any(|s| s.value == p.value && s.mask == p.mask)
            {
                selected.push(p.clone());
                for c in &p.covered {
                    uncovered.remove(c);
                }
            }
        }
    }
    while !uncovered.is_empty() {
        let best = reduced
            .iter()
            .filter(|p| {
                !selected
                    .iter()
                    .any(|s| s.value == p.value && s.mask == p.mask)
            })
            .max_by_key(|p| {
                let count = p.covered.intersection(&uncovered).count();
                (count, std::cmp::Reverse((p.mask, p.value)))
            });
        let Some(p) = best else {
            break;
        };
        if p.covered.intersection(&uncovered).count() == 0 {
            break;
        }
        selected.push(p.clone());
        for c in &p.covered {
            uncovered.remove(c);
        }
    }
    selected.sort_by_key(|p| (p.mask, p.value));
    Ok(selected)
}

/// Formats a variable/result identifier like Java `LaTeXFormatter.format(Variable)`
/// (text markup `~`, `_`, `^`, `$`, `\` in math mode).
fn latex_ident(name: &str) -> String {
    if !name
        .chars()
        .any(|c| matches!(c, '~' | '_' | '^' | '$' | '\\'))
    {
        return name.to_string();
    }
    let chars: Vec<char> = name.trim().chars().collect();
    let mut pos = 0usize;
    parse_latex_seq(&chars, &mut pos, '\0')
}

fn parse_latex_seq(chars: &[char], pos: &mut usize, end: char) -> String {
    let mut out = String::new();
    while *pos < chars.len() {
        let c = chars[*pos];
        if end != '\0' && c == end {
            *pos += 1;
            break;
        }
        match c {
            ' ' | '\n' | '\r' | '\t' => {
                *pos += 1;
                if !out.ends_with(' ') {
                    out.push(' ');
                }
            }
            '~' => {
                *pos += 1;
                let inner = parse_latex_atom(chars, pos);
                out.push_str("\\overline{");
                out.push_str(&inner);
                out.push('}');
            }
            '$' => {
                *pos += 1;
                out.push_str(&parse_latex_seq(chars, pos, '$'));
            }
            '_' | '^' => {
                *pos += 1;
                let inner = parse_latex_atom(chars, pos);
                out.push(c);
                if inner.chars().count() == 1 {
                    out.push_str(&inner);
                } else {
                    out.push('{');
                    out.push_str(&inner);
                    out.push('}');
                }
            }
            '\\' => {
                *pos += 1;
                if *pos < chars.len() {
                    let e = chars[*pos];
                    *pos += 1;
                    match e {
                        '_' => out.push_str("\\_"),
                        '\\' => out.push_str("\\\\"),
                        '^' => out.push('^'),
                        other => out.push(other),
                    }
                }
            }
            '{' => {
                *pos += 1;
                out.push_str(&parse_latex_seq(chars, pos, '}'));
            }
            other => {
                *pos += 1;
                out.push(other);
            }
        }
    }
    out
}

fn parse_latex_atom(chars: &[char], pos: &mut usize) -> String {
    if *pos >= chars.len() {
        return String::new();
    }
    if chars[*pos] == '{' {
        *pos += 1;
        return parse_latex_seq(chars, pos, '}');
    }
    let mut s = String::new();
    while *pos < chars.len() && chars[*pos].is_ascii_alphanumeric() {
        s.push(chars[*pos]);
        *pos += 1;
    }
    if s.is_empty() {
        s.push(chars[*pos]);
        *pos += 1;
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    fn and_table() -> TruthTableData {
        TruthTableData::new(
            vec!["A".into(), "B".into()],
            vec!["Y".into()],
            vec![vec![
                ThreeState::Zero,
                ThreeState::Zero,
                ThreeState::Zero,
                ThreeState::One,
            ]],
        )
        .unwrap()
    }

    #[test]
    fn csv_matches_java_format() {
        let t = and_table();
        assert_eq!(format_csv(&t), "A,B,,Y\n0,0,,0\n0,1,,0\n1,0,,0\n1,1,,1\n");
    }

    #[test]
    fn csv_roundtrip_through_importer() {
        let t = and_table();
        let csv = format_csv(&t);
        let back = TruthTableData::from_csv(&csv).unwrap();
        assert_eq!(back, t);
        // Don't-care expansion in inputs and outputs.
        let csv = "A,B,,Y\n0,x,,x\n1,1,,1\n";
        let t = TruthTableData::from_csv(csv).unwrap();
        assert_eq!(t.value(0, 0), ThreeState::DontCare);
        assert_eq!(t.value(1, 0), ThreeState::DontCare);
        assert_eq!(t.value(2, 0), ThreeState::Zero);
        assert_eq!(t.value(3, 0), ThreeState::One);
    }

    #[test]
    fn hex_matches_java_format() {
        let t = and_table();
        assert_eq!(format_hex(&t).unwrap(), "v2.0 raw\n0\n0\n0\n1\n");
        let two = TruthTableData::new(
            vec!["A".into()],
            vec!["Y".into(), "Z".into()],
            vec![
                vec![ThreeState::Zero, ThreeState::One],
                vec![ThreeState::One, ThreeState::One],
            ],
        )
        .unwrap();
        assert_eq!(format_hex(&two).unwrap(), "v2.0 raw\n2\n3\n");
        let too_many = TruthTableData::new(
            vec![],
            (0..64).map(|i| format!("Y{i}")).collect(),
            vec![vec![ThreeState::Zero]; 64],
        )
        .unwrap();
        assert_eq!(
            format_hex(&too_many).unwrap_err().message,
            "The table has too many columns!"
        );
    }

    #[test]
    fn latex_matches_java_format() {
        let t = and_table();
        let expected = "\\begin{center}\n\\begin{tabular}{cc|c}\n\
$A$&$B$&$Y$\\\\\n\\hline\n\
$0$&$0$&$0$\\\\\n\
$0$&$1$&$0$\\\\\n\
$1$&$0$&$0$\\\\\n\
$1$&$1$&$1$\\\\\n\
\\end{tabular}\n\\end{center}\n";
        assert_eq!(format_latex(&t), expected);
        assert_eq!(latex_ident("A_0"), "A_0");
        assert_eq!(latex_ident("A_{10}"), "A_{10}");
        assert_eq!(latex_ident("~Q"), "\\overline{Q}");
    }

    #[test]
    fn test_case_matches_java_format_and_parses() {
        let t = and_table();
        let text = format_test_case(&t);
        assert_eq!(text, "A B Y \n\n 0 0 0\n 0 1 0\n 1 0 0\n 1 1 1\n");
        let parsed = digital_core::testing_parser::parse_test(&text).unwrap();
        assert_eq!(parsed.names, vec!["A", "B", "Y"]);
    }

    #[test]
    fn test_case_with_buses() {
        let t = TruthTableData::new(
            vec!["A1".into(), "A0".into()],
            vec!["Y".into()],
            vec![vec![
                ThreeState::Zero,
                ThreeState::Zero,
                ThreeState::Zero,
                ThreeState::One,
            ]],
        )
        .unwrap();
        let buses = BusInfo {
            inputs: vec![Bus {
                name: "A".into(),
                signals: vec!["A0".into(), "A1".into()],
            }],
            outputs: vec![],
        };
        let text = format_test_case_with_buses(&t, &buses);
        assert_eq!(text, "A Y \n\n 0b00 0\n 0b01 0\n 0b10 0\n 0b11 1\n");
    }

    #[test]
    fn condensed_csv_prime_implicants() {
        let t = and_table();
        assert_eq!(format_csv_condensed(&t).unwrap(), "A,B,,Y\n1,1,,1\n");
        let or = TruthTableData::new(
            vec!["A".into(), "B".into()],
            vec!["Y".into()],
            vec![vec![
                ThreeState::Zero,
                ThreeState::One,
                ThreeState::One,
                ThreeState::One,
            ]],
        )
        .unwrap();
        assert_eq!(
            format_csv_condensed(&or).unwrap(),
            "A,B,,Y\n1,X,,1\nX,1,,1\n"
        );
        let xor = TruthTableData::new(
            vec!["A".into(), "B".into()],
            vec!["Y".into()],
            vec![vec![
                ThreeState::Zero,
                ThreeState::One,
                ThreeState::One,
                ThreeState::Zero,
            ]],
        )
        .unwrap();
        assert_eq!(
            format_csv_condensed(&xor).unwrap(),
            "A,B,,Y\n0,1,,1\n1,0,,1\n"
        );
        let constant_one = TruthTableData::new(
            vec!["A".into()],
            vec!["Y".into()],
            vec![vec![ThreeState::One, ThreeState::One]],
        )
        .unwrap();
        assert_eq!(format_csv_condensed(&constant_one).unwrap(), "A,,Y\nX,,1\n");
    }
}
