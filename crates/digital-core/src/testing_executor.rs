//! Test vector executor: binds header names to model signals and runs the
//! emitted rows, comparing outputs (port of `testing/TestExecutor.java`,
//! `TestResult.java`, `MatchedValue.java`, `data/ValueTable.java`).

use crate::bits::to_short_hex;
use crate::data::{ColumnInfo, DataValue};
use crate::model::{CoreError, Model, SignalId};
use crate::testing_parser::{
    CellValue, Expr, InitAction, PResult, ParsedTest, Runtime, Stmt, TestError, perr,
};

#[derive(Clone, Debug)]
pub struct TestInput {
    pub index: usize,
    pub signal: Option<SignalId>,
}

#[derive(Clone, Debug)]
pub enum OutputTarget {
    Signal(SignalId),
    Virtual(Expr),
}

#[derive(Clone, Debug)]
pub struct TestOutput {
    pub index: usize,
    pub target: OutputTarget,
}

/// One row of the value table (pre-formatted cell strings).
#[derive(Clone, Debug)]
pub struct TableRow {
    pub values: Vec<String>,
    pub description: String,
}

/// Port of `de.neemann.digital.data.ValueTable`.
///
/// Rows keep their pre-formatted cell strings (so `Display` stays
/// byte-compatible with the CLI `-verbose` output) and, in parallel, the
/// typed [`DataValue`] cells used by CSV export, column formatting and
/// `get_max`.
#[derive(Clone, Debug, Default)]
pub struct ValueTable {
    pub names: Vec<String>,
    pub values: Vec<TableRow>,
    row_index: Option<Vec<usize>>,
    max_size: usize,
    raw: Vec<Vec<Option<DataValue>>>,
}

impl ValueTable {
    pub fn new(names: Vec<String>) -> Self {
        ValueTable {
            names,
            values: Vec::new(),
            row_index: None,
            max_size: 0,
            raw: Vec::new(),
        }
    }

    /// Java `ValueTable.setMaxSize`: `0` means unlimited. When the table is
    /// full, adding a row drops the oldest one (the legacy table path; use
    /// [`crate::recorder::Recorder`] for O(1) long recordings).
    pub fn set_max_size(&mut self, max_size: usize) -> &mut Self {
        self.max_size = max_size;
        self
    }

    /// Builder variant of [`Self::set_max_size`].
    pub fn with_max_size(mut self, max_size: usize) -> Self {
        self.max_size = max_size;
        self
    }

    pub fn max_size(&self) -> usize {
        self.max_size
    }

    pub fn add(&mut self, row: TableRow) -> &mut Self {
        self.push_row(row, None);
        self
    }

    /// Adds a typed row (Java `ValueTable.add(TestRow)` with `data.Value`
    /// cells). Cell strings are formatted like `Value.toString()`.
    pub fn add_values(
        &mut self,
        values: &[DataValue],
        description: impl Into<String>,
    ) -> &mut Self {
        let strings = values.iter().map(|v| v.format()).collect();
        let row = TableRow {
            values: strings,
            description: description.into(),
        };
        self.push_row(row, Some(values.to_vec()));
        self
    }

    fn push_row(&mut self, row: TableRow, typed: Option<Vec<DataValue>>) {
        if self.max_size > 0 && self.values.len() >= self.max_size {
            if self.row_index.is_some() {
                panic!("delete not allowed if table index is present");
            }
            let excess = self.values.len() + 1 - self.max_size;
            self.values.drain(..excess);
            self.raw.drain(..excess);
        }
        if let Some(idx) = &mut self.row_index {
            idx.push(self.values.len());
        }
        let parsed: Vec<Option<DataValue>> = match typed {
            Some(values) => values.into_iter().map(Some).collect(),
            None => row.values.iter().map(|s| DataValue::parse(s)).collect(),
        };
        self.values.push(row);
        self.raw.push(parsed);
    }

    /// Java `ValueTable.omitInTable`.
    pub fn omit_last(&mut self) {
        if self.row_index.is_none() {
            self.row_index = Some((0..self.values.len()).collect());
        }
        if let Some(idx) = &mut self.row_index {
            idx.pop();
        }
    }

    /// Java `ValueTable.getRows`.
    pub fn get_rows(&self) -> usize {
        self.values.len()
    }

    /// Java `ValueTable.getTableRows`.
    pub fn get_table_rows(&self) -> usize {
        match &self.row_index {
            Some(idx) => idx.len(),
            None => self.values.len(),
        }
    }

    /// Java `ValueTable.getColumns`.
    pub fn get_columns(&self) -> usize {
        self.names.len()
    }

    /// Java `ValueTable.getColumnName`.
    pub fn get_column_name(&self, col: usize) -> Option<&str> {
        self.names.get(col).map(|s| s.as_str())
    }

    /// Java `ValueTable.getValue` (raw row, pre-formatted cell string).
    pub fn get_value(&self, row: usize, col: usize) -> Option<&str> {
        self.values
            .get(row)
            .and_then(|r| r.values.get(col))
            .map(|s| s.as_str())
    }

    /// Java `ValueTable.getTableValue` (respects `omit_last`).
    pub fn get_table_value(&self, row: usize, col: usize) -> Option<&str> {
        self.get_table_row(row)
            .and_then(|r| r.values.get(col))
            .map(|s| s.as_str())
    }

    /// Java `ValueTable.getTableRow`.
    pub fn get_table_row(&self, row: usize) -> Option<&TableRow> {
        let index = match &self.row_index {
            Some(idx) => *idx.get(row)?,
            None => row,
        };
        self.values.get(index)
    }

    /// Java `ValueTable.getDescription` (respects `omit_last`).
    pub fn get_description(&self, row: usize) -> Option<&str> {
        self.get_table_row(row).map(|r| r.description.as_str())
    }

    /// Typed cell value (from [`Self::add_values`] or parsed from the
    /// pre-formatted string).
    pub fn get_data_value(&self, row: usize, col: usize) -> Option<DataValue> {
        self.raw
            .get(row)
            .and_then(|r| r.get(col))
            .copied()
            .flatten()
    }

    /// Java `ValueTable.getMax`: unsigned maximum of a column.
    pub fn get_max(&self, col: usize) -> u64 {
        let mut max = 0u64;
        for row in &self.raw {
            if let Some(Some(value)) = row.get(col)
                && value.kind() == crate::data::DataValueKind::Normal
                && value.value() > max
            {
                max = value.value();
            }
        }
        max
    }

    /// Java `ValueTable.clear`.
    pub fn clear(&mut self) {
        self.values.clear();
        self.raw.clear();
        self.row_index = None;
    }

    /// Iterates over all raw rows (Java `ValueTable.iterator`).
    pub fn iter(&self) -> impl Iterator<Item = &TableRow> {
        self.values.iter()
    }

    /// Iterates over the rows visible in the table representation
    /// (`omit_last` aware).
    pub fn table_iter(&self) -> impl Iterator<Item = &TableRow> {
        let indices: Vec<usize> = match &self.row_index {
            Some(idx) => idx.clone(),
            None => (0..self.values.len()).collect(),
        };
        indices.into_iter().filter_map(|i| self.values.get(i))
    }

    /// Java `ValueTable.saveCSV` into a string. Every field is quoted and
    /// rows are separated by `\n`; `column_info` optionally reformats each
    /// cell with its [`ColumnInfo`].
    pub fn save_csv(&self, column_info: Option<&[ColumnInfo]>) -> String {
        let mut out = String::new();
        out.push_str("\"step\"");
        for name in &self.names {
            out.push_str(",\"");
            out.push_str(name);
            out.push('"');
        }
        out.push('\n');
        for (row_index, row) in self.values.iter().enumerate() {
            out.push('"');
            out.push_str(&row_index.to_string());
            out.push('"');
            for (col, cell) in row.values.iter().enumerate() {
                out.push_str(",\"");
                let formatted = match column_info.and_then(|info| info.get(col)) {
                    Some(info) => match self.get_data_value(row_index, col) {
                        Some(value) => info.format_value(value),
                        None => cell.clone(),
                    },
                    None => cell.clone(),
                };
                out.push_str(&formatted);
                out.push('"');
            }
            out.push('\n');
        }
        out
    }

    /// Writes [`Self::save_csv`] to an [`std::io::Write`] sink.
    pub fn write_csv<W: std::io::Write>(
        &self,
        writer: &mut W,
        column_info: Option<&[ColumnInfo]>,
    ) -> std::io::Result<()> {
        writer.write_all(self.save_csv(column_info).as_bytes())
    }
}

impl std::fmt::Display for ValueTable {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.names.join(" "))?;
        f.write_str("\n")?;
        let rows: Vec<usize> = match &self.row_index {
            Some(idx) => idx.clone(),
            None => (0..self.values.len()).collect(),
        };
        for i in rows {
            f.write_str(&self.values[i].values.join(" "))?;
            f.write_str("\n")?;
        }
        Ok(())
    }
}

/// Port of `testing.TestResult` (counts + visible value table).
#[derive(Clone, Debug, Default)]
pub struct TestResult {
    pub table: ValueTable,
    passed_count: usize,
    failed_count: usize,
    visible_rows: usize,
    to_many_results: bool,
    pub error_occurred: bool,
    pub error: Option<CoreError>,
    row_results: Vec<bool>,
}

impl TestResult {
    pub fn new(names: Vec<String>) -> Self {
        TestResult {
            table: ValueTable::new(names),
            ..Default::default()
        }
    }

    fn add(&mut self, row: TableRow, ok: bool) {
        if ok {
            self.passed_count += 1;
        } else {
            self.failed_count += 1;
        }
        self.row_results.push(ok);
        let limit = if ok { 1024 } else { 2048 };
        if self.visible_rows < limit {
            self.visible_rows += 1;
            self.table.add(row);
        } else {
            self.to_many_results = true;
        }
    }

    /// Per-row pass/fail flags in the order rows were added (aligned with
    /// the full result sequence, including rows beyond the visible table).
    pub fn row_results(&self) -> &[bool] {
        &self.row_results
    }

    /// Pass/fail flag of the `row`-th added row, or `None` when out of range.
    pub fn row_passed(&self, row: usize) -> Option<bool> {
        self.row_results.get(row).copied()
    }

    /// Index of the first failing row, if any.
    pub fn first_failed_row(&self) -> Option<usize> {
        self.row_results.iter().position(|ok| !ok)
    }

    pub fn passed_count(&self) -> usize {
        self.passed_count
    }

    pub fn failed_count(&self) -> usize {
        self.failed_count
    }

    pub fn to_many_results(&self) -> bool {
        self.to_many_results
    }

    pub fn all_passed(&self) -> bool {
        !self.error_occurred && self.failed_count == 0 && self.passed_count > 0
    }

    pub fn failed_percent(&self) -> usize {
        if self.passed_count == 0 {
            return 100;
        }
        let p = (100 * self.failed_count) / (self.failed_count + self.passed_count);
        if p == 0 && self.failed_count > 0 {
            1
        } else {
            p
        }
    }

    pub fn value_table(&self) -> &ValueTable {
        &self.table
    }
}

struct Matched {
    passed: bool,
    display: String,
}

fn actual_string(value: u64, is_high_z: bool) -> String {
    if is_high_z {
        "Z".to_string()
    } else {
        to_short_hex(value)
    }
}

/// `testing.MatchedValue` comparison.
fn matched_value(
    expected: &CellValue,
    actual_value: u64,
    actual_high_z: bool,
    bits: u32,
) -> Matched {
    // Java: mask = (1L << found.getBits()) - 1, with shift count modulo 64.
    let mask = 1u64.wrapping_shl(bits).wrapping_sub(1);
    let actual_str = actual_string(actual_value, actual_high_z);
    let passed = match expected {
        CellValue::DontCare => true,
        CellValue::Clock => false, // CLOCK never equals NORMAL/HIGHZ actual
        CellValue::HighZ => actual_high_z,
        CellValue::Normal(exp) => {
            if actual_high_z {
                false
            } else if mask == 0 {
                actual_value == *exp
            } else {
                (actual_value & mask) == (*exp & mask)
            }
        }
    };
    let display = if passed {
        actual_str
    } else {
        format!("E: {} / F: {}", expected.display(), actual_str)
    };
    Matched { passed, display }
}

fn write_cell(model: &mut Model, id: SignalId, cell: &CellValue) -> PResult<()> {
    let r = match cell {
        CellValue::HighZ => model.drive(id, 0, u64::MAX),
        CellValue::Normal(v) => model.drive(id, *v, 0),
        CellValue::Clock => model.drive(id, 1, 0),
        CellValue::DontCare => model.drive(id, 0, 0),
    };
    r.map_err(|e| TestError::Runtime(e.message))
}

struct TestRun<'a> {
    model: &'a mut Model,
    rt: Runtime,
    result: TestResult,
    inputs: Vec<TestInput>,
    outputs: Vec<TestOutput>,
    names: Vec<String>,
}

impl<'a> TestRun<'a> {
    fn signal_actual(&self, id: SignalId) -> (u64, bool, u32) {
        let s = &self.model.signals[id];
        (s.get_value(), s.high_z() != 0, s.bits)
    }

    fn eval_virtual(&mut self, expr: &Expr) -> PResult<u64> {
        let v = expr
            .eval(&mut self.rt, Some(self.model))
            .map_err(|e| match e {
                TestError::Parser(m) => TestError::Runtime(m),
                other => other,
            })?;
        Ok(v as u64)
    }

    fn emit_stmts(&mut self, stmts: &[Stmt]) -> PResult<()> {
        for st in stmts {
            match st {
                Stmt::Row(row) => self.emit_row(row)?,
                Stmt::Let { name, expr } => {
                    let v = expr.eval(&mut self.rt, Some(self.model))?;
                    self.rt.set_var(name, v);
                }
                Stmt::ResetRandom => self.rt.reset_random(),
                Stmt::Repeat { var, count, inner } => {
                    self.rt.push_scope();
                    let mut i: i64 = 0;
                    while i < *count {
                        self.rt.set_var(var, i);
                        self.emit_stmts(inner)?;
                        i += 1;
                    }
                    self.rt.pop_scope();
                }
                Stmt::While { cond, inner } => loop {
                    let c = cond.eval(&mut self.rt, Some(self.model))?;
                    if c == 0 {
                        break;
                    }
                    self.emit_stmts(inner)?;
                },
            }
        }
        Ok(())
    }

    fn emit_row(&mut self, row: &crate::testing_parser::RowDef) -> PResult<()> {
        let mut vals: Vec<CellValue> = Vec::new();
        for item in &row.items {
            match item {
                crate::testing_parser::RowItem::Value(v) => vals.push(v.clone()),
                crate::testing_parser::RowItem::Bits { count, expr } => {
                    let value = expr.eval(&mut self.rt, Some(self.model))?;
                    let mut m: i64 = 1i64.wrapping_shl(count.wrapping_sub(1) as u32);
                    for _ in 0..*count {
                        let bit = (value & m) != 0;
                        vals.push(CellValue::Normal(if bit { 1 } else { 0 }));
                        m = ((m as u64) >> 1) as i64;
                    }
                }
                crate::testing_parser::RowItem::Expr(expr) => {
                    let v = expr.eval(&mut self.rt, Some(self.model))?;
                    vals.push(CellValue::Normal(v as u64));
                }
            }
        }
        if vals.len() != self.names.len() {
            return perr(format!(
                "Expected {} but found {} values in line {}!",
                self.names.len(),
                vals.len(),
                row.line
            ));
        }
        let mut desc = format!("L{}", row.line);
        let cs = self.rt.context_string();
        if !cs.is_empty() {
            desc.push(';');
            desc.push_str(&cs);
        }
        self.add_row_resolve_dont_care(vals, desc)
    }

    /// Java `LineListenerResolveDontCare`.
    fn add_row_resolve_dont_care(&mut self, mut vals: Vec<CellValue>, desc: String) -> PResult<()> {
        let mut dc: Vec<usize> = Vec::new();
        for inp in &self.inputs {
            if matches!(vals[inp.index], CellValue::DontCare) {
                dc.push(inp.index);
            }
        }
        if dc.is_empty() {
            return self.advance_model(&vals, &desc);
        }
        let count = 1usize << dc.len();
        for n in 0..count {
            let mut mask = 1usize;
            for &col in &dc {
                let v = (n & mask) != 0;
                vals[col] = CellValue::Normal(if v { 1 } else { 0 });
                mask *= 2;
            }
            let d = format!("{desc};X={n}");
            self.advance_model(&vals, &d)?;
        }
        Ok(())
    }

    fn add_clock_row(&mut self, desc: &str) -> PResult<()> {
        if self.result.visible_rows < 2048 {
            let n = self.names.len();
            let mut r: Vec<Option<String>> = vec![None; n];
            let outputs = self.outputs.clone();
            for out in &outputs {
                let disp = match &out.target {
                    OutputTarget::Signal(id) => {
                        let (v, hz, _) = self.signal_actual(*id);
                        actual_string(v, hz)
                    }
                    OutputTarget::Virtual(expr) => {
                        let v = self.eval_virtual(expr)?;
                        actual_string(v, false)
                    }
                };
                r[out.index] = Some(disp);
            }
            let inputs = self.inputs.clone();
            for inp in &inputs {
                let disp = match inp.signal {
                    Some(id) => {
                        let (v, hz, _) = self.signal_actual(id);
                        actual_string(v, hz)
                    }
                    None => "X".to_string(),
                };
                r[inp.index] = Some(disp);
            }
            self.result.table.add(TableRow {
                values: r.into_iter().map(|x| x.unwrap_or_default()).collect(),
                description: desc.to_string(),
            });
            self.result.table.omit_last();
        } else {
            self.result.to_many_results = true;
        }
        Ok(())
    }

    /// Java `TestExecutor.advanceModel`.
    fn advance_model(&mut self, vals: &[CellValue], desc: &str) -> PResult<()> {
        let n = self.names.len();
        let mut res: Vec<String> = vec![String::new(); n];
        let mut clock_used = false;
        let inputs = self.inputs.clone();
        let outputs = self.outputs.clone();

        // set all values except the clocks
        for inp in &inputs {
            let cell = &vals[inp.index];
            if !matches!(cell, CellValue::Clock) {
                if let Some(id) = inp.signal {
                    write_cell(self.model, id, cell)?;
                }
            } else {
                clock_used = true;
            }
            res[inp.index] = cell.display();
        }

        if clock_used {
            self.model.do_step();
            self.add_clock_row(desc)?;
            // set clock
            for inp in &inputs {
                if matches!(vals[inp.index], CellValue::Clock) {
                    if let Some(id) = inp.signal {
                        write_cell(self.model, id, &vals[inp.index])?;
                    }
                    res[inp.index] = vals[inp.index].display();
                }
            }
            self.model.do_step();
            self.add_clock_row(desc)?;
            // restore clock (invert current value)
            for inp in &inputs {
                if matches!(vals[inp.index], CellValue::Clock)
                    && let Some(id) = inp.signal
                {
                    {
                        let cur = self.model.signals[id].get_bool();
                        self.model
                            .drive(id, if cur { 0 } else { 1 }, 0)
                            .map_err(|e| TestError::Runtime(e.message))?;
                        let s = &self.model.signals[id];
                        res[inp.index] = actual_string(s.get_value(), s.high_z() != 0);
                    }
                }
            }
        }

        self.model.do_step();

        // compare outputs
        let mut ok = true;
        for out in &outputs {
            let expected = &vals[out.index];
            let (av, ahz, bits) = match &out.target {
                OutputTarget::Signal(id) => self.signal_actual(*id),
                OutputTarget::Virtual(expr) => (self.eval_virtual(expr)?, false, 64),
            };
            let m = matched_value(expected, av, ahz, bits);
            if !m.passed {
                ok = false;
            }
            res[out.index] = m.display;
        }

        self.result.add(
            TableRow {
                values: res,
                description: desc.to_string(),
            },
            ok,
        );
        Ok(())
    }
}

fn now_millis() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

fn apply_initializer(model: &mut Model, inits: &[InitAction]) -> PResult<()> {
    for init in inits {
        match init {
            InitAction::Signal { name, value } => {
                // Java `ModelInitializer.InitSignal`: `getSignalSetter(name)`
                // returns null both for unknown names and read-only signals.
                let found = model
                    .set_signal_by_name(name, *value as u64, 0)
                    .map_err(|e| TestError::Runtime(e.message))?;
                if !found {
                    return perr(format!("Test signal {name} not found in the circuit!"));
                }
            }
            InitAction::Memory { name, addr, value } => {
                let nodes = model.ram_nodes(name);
                match nodes.len() {
                    0 => return perr(format!("No memory \"{name}\" found in the model!")),
                    1 => model.set_ram_word(nodes[0], *addr as usize, *value as u64),
                    _ => {
                        return perr(format!("Multiple memories \"{name}\" found in the model!"));
                    }
                }
            }
            InitAction::Program(words) => {
                let nodes = model.program_memory_nodes();
                match nodes.len() {
                    0 => {
                        return perr(
                            "No program memory found! The program memory needs to be flagged as such.",
                        );
                    }
                    1 => {
                        let data: Vec<u64> = words.iter().map(|v| *v as u64).collect();
                        model.set_program_memory(nodes[0], &data);
                    }
                    _ => {
                        return perr(
                            "Multiple program memories found! Only one program memory is allowed.",
                        );
                    }
                }
            }
        }
    }
    Ok(())
}

/// Java `TestExecutor.checkForPinNumbers`.
fn resolve_pin_names(names: &[String], model: &Model) -> Vec<String> {
    let mut out = Vec::with_capacity(names.len());
    for n in names {
        if let Some(rest) = n.strip_prefix('/') {
            let pin = rest.trim();
            let mut found: Option<String> = None;
            for s in &model.inputs {
                if s.pin_number.as_deref().map(|p| p.trim()) == Some(pin) {
                    found = Some(s.name.clone());
                }
            }
            for s in &model.outputs {
                if s.pin_number.as_deref().map(|p| p.trim()) == Some(pin) {
                    found = Some(s.name.clone());
                }
            }
            for s in &model.test_outputs {
                if s.pin_number.as_deref().map(|p| p.trim()) == Some(pin) {
                    found = Some(s.name.clone());
                }
            }
            if found.is_none() {
                for c in &model.clocks {
                    if c.pin_number.as_deref().map(|p| p.trim()) == Some(pin) {
                        found = Some(c.label.clone());
                    }
                }
            }
            match found {
                Some(f) => out.push(f),
                None => out.push(n.clone()),
            }
        } else {
            out.push(n.clone());
        }
    }
    out
}

/// Runs one test vector against a freshly created model
/// (port of `TestExecutor` construction + `execute()`).
///
/// `seed_millis` seeds the test `random()` function; pass `None` to use the
/// wall clock (the original behaviour for `.dig` test cases).
pub fn run_test(
    label: &str,
    parsed: &ParsedTest,
    mut model: Model,
    allow_missing_inputs: bool,
    seed_millis: Option<i64>,
) -> PResult<TestResult> {
    let names = resolve_pin_names(&parsed.names, &model);
    let mut inputs: Vec<TestInput> = Vec::new();
    let mut outputs: Vec<TestOutput> = Vec::new();
    let mut used: Vec<String> = Vec::new();

    fn add_used(used: &mut Vec<String>, name: &str) -> PResult<()> {
        if used.iter().any(|u| u == name) {
            return perr(format!("Signal {name} is used twice!"));
        }
        used.push(name.to_string());
        Ok(())
    }
    let find = |name: &str| names.iter().position(|n| n == name);

    for inp in &model.inputs {
        if let Some(idx) = find(&inp.name) {
            inputs.push(TestInput {
                index: idx,
                signal: Some(inp.id),
            });
            add_used(&mut used, &inp.name)?;
        }
        if let Some(reader) = inp.reader {
            let out_name = format!("{}_out", inp.name);
            if let Some(idx) = find(&out_name) {
                outputs.push(TestOutput {
                    index: idx,
                    target: OutputTarget::Signal(reader),
                });
                add_used(&mut used, &out_name)?;
            }
        }
    }
    for c in &model.clocks {
        if let Some(idx) = find(&c.label) {
            inputs.push(TestInput {
                index: idx,
                signal: Some(c.id),
            });
            add_used(&mut used, &c.label)?;
        }
    }
    for out in &model.test_outputs {
        if let Some(idx) = find(&out.name) {
            outputs.push(TestOutput {
                index: idx,
                target: OutputTarget::Signal(out.id),
            });
            add_used(&mut used, &out.name)?;
        }
    }
    for vs in &parsed.virtual_signals {
        if let Some(idx) = find(&vs.name) {
            outputs.push(TestOutput {
                index: idx,
                target: OutputTarget::Virtual(vs.expr.clone()),
            });
            add_used(&mut used, &vs.name)?;
        }
    }
    for name in &names {
        if !used.iter().any(|u| u == name) {
            if allow_missing_inputs {
                let idx = find(name).unwrap();
                inputs.push(TestInput {
                    index: idx,
                    signal: None,
                });
            } else {
                return perr(format!("Test signal {name} not found in the circuit!"));
            }
        }
    }
    if inputs.is_empty() {
        return perr("No input signals defined in test vector!");
    }
    if outputs.is_empty() {
        return perr("No output signals defined in test vector!");
    }

    apply_initializer(&mut model, &parsed.initializer)?;
    model.init();
    // Java `TestExecutor` registers its `ERROR_OCCURRED` listener (and the CLI's
    // `ErrorDetector`) after `model.init()` returns: a burn during init closes
    // the model silently for the test listener, so rows still compare and report
    // `failed (N%)` rather than `failed due to an error`.
    model.clear_init_error_notification();

    let seed = seed_millis.unwrap_or_else(now_millis);
    let mut run = TestRun {
        model: &mut model,
        rt: Runtime::new(seed),
        result: TestResult::new(names.clone()),
        inputs,
        outputs,
        names,
    };
    let emit_result = run.emit_stmts(&parsed.stmts);
    run.result.error_occurred = run.model.is_error_occurred();
    run.result.error = run.model.error().cloned();
    run.model.close();
    let _ = label;
    emit_result?;
    Ok(run.result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing_parser::parse_test;

    #[test]
    fn value_table_to_string_matches_java() {
        let mut t = ValueTable::new(vec!["A".into(), "Y".into()]);
        t.add(TableRow {
            values: vec!["0".into(), "0".into()],
            description: "L3".into(),
        });
        t.add(TableRow {
            values: vec!["1".into(), "1".into()],
            description: "L4".into(),
        });
        assert_eq!(t.to_string(), "A Y\n0 0\n1 1\n");
    }

    #[test]
    fn mathed_value_quirks() {
        // 64-bit output: mask wraps to 0 -> exact 64-bit comparison
        let m = matched_value(&CellValue::Normal(5), 5, false, 64);
        assert!(m.passed);
        let m = matched_value(&CellValue::Normal(0x1_0000_0005), 5, false, 64);
        assert!(!m.passed);
        // smaller width: expected high bits are ignored
        let m = matched_value(&CellValue::Normal(0x1_0000_0005), 5, false, 32);
        assert!(m.passed);
        // expected X always passes
        let m = matched_value(&CellValue::DontCare, 123, false, 8);
        assert!(m.passed);
        // Z expected only matches high-Z actual
        assert!(matched_value(&CellValue::HighZ, 0, true, 8).passed);
        assert!(!matched_value(&CellValue::HighZ, 0, false, 8).passed);
        // failure display: E: expected / F: actual
        let m = matched_value(&CellValue::Normal(0), 1, false, 1);
        assert_eq!(m.display, "E: 0 / F: 1");
    }

    #[test]
    fn parse_errors_and_types() {
        let p = parse_test("A B\n0 z\n1 0\n").unwrap();
        assert!(matches!(p.stmts[0], Stmt::Row(_)));
    }
}
