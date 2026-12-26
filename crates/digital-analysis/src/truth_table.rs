//! Truth tables (`analyse/TruthTable`, `BoolTable*`, `CSVImporter`).

use crate::error::AnalysisError;
use crate::expression::format::FormatToExpression;
use crate::expression::text::format_latex_expression;
use crate::expression::{ComplexityVisitor, ContextFiller, Expression};
use crate::info::{Bus, ModelAnalyserInfo};
use crate::quinemc::primeselector::{PrimeSelector, PrimeSelectorDefault};
use crate::quinemc::{QuineMcCluskey, QuineMcCluskeyExam};
use digital_core::bits::remove_bit_from_value;
use digital_formats::table_export::{self, Bus as ExportBus, BusInfo, ThreeState, TruthTableData};
use digital_formats::xml::{XmlElement, XmlNode, parse_xml, write_xml};

/// Java `ThreeStateValue`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ThreeStateValue {
    Zero,
    One,
    DontCare,
}

impl ThreeStateValue {
    pub fn from_bool(b: bool) -> Self {
        if b {
            ThreeStateValue::One
        } else {
            ThreeStateValue::Zero
        }
    }

    pub fn from_int(v: u8) -> Self {
        match v {
            0 => ThreeStateValue::Zero,
            1 => ThreeStateValue::One,
            _ => ThreeStateValue::DontCare,
        }
    }

    pub fn as_int(self) -> u8 {
        match self {
            ThreeStateValue::Zero => 0,
            ThreeStateValue::One => 1,
            ThreeStateValue::DontCare => 2,
        }
    }

    pub fn invert(self) -> Self {
        match self {
            ThreeStateValue::Zero => ThreeStateValue::One,
            ThreeStateValue::One => ThreeStateValue::Zero,
            ThreeStateValue::DontCare => ThreeStateValue::DontCare,
        }
    }

    pub fn as_bool(self) -> bool {
        match self {
            ThreeStateValue::Zero => false,
            ThreeStateValue::One => true,
            ThreeStateValue::DontCare => panic!("don't care not allowed"),
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            ThreeStateValue::Zero => "0",
            ThreeStateValue::One => "1",
            ThreeStateValue::DontCare => "X",
        }
    }

    pub fn as_test_case_str(self) -> &'static str {
        match self {
            ThreeStateValue::Zero => "0",
            ThreeStateValue::One => "1",
            ThreeStateValue::DontCare => "x",
        }
    }
}

impl From<ThreeState> for ThreeStateValue {
    fn from(v: ThreeState) -> Self {
        match v {
            ThreeState::Zero => ThreeStateValue::Zero,
            ThreeState::One => ThreeStateValue::One,
            ThreeState::DontCare => ThreeStateValue::DontCare,
        }
    }
}

impl From<ThreeStateValue> for ThreeState {
    fn from(v: ThreeStateValue) -> Self {
        match v {
            ThreeStateValue::Zero => ThreeState::Zero,
            ThreeStateValue::One => ThreeState::One,
            ThreeStateValue::DontCare => ThreeState::DontCare,
        }
    }
}

/// Java `BoolTable`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BoolTable {
    ByteArray(Vec<u8>),
    Expanded {
        table: Vec<u8>,
        vars: Vec<String>,
        bits_to_remove: Vec<u32>,
    },
}

impl BoolTable {
    pub fn byte_array(rows: usize) -> Self {
        BoolTable::ByteArray(vec![0; rows])
    }

    pub fn from_string(values: &str) -> Self {
        let table = values
            .chars()
            .map(|c| match c {
                '0' => 0,
                '1' => 1,
                _ => 2,
            })
            .collect();
        BoolTable::ByteArray(table)
    }

    pub fn from_three_state(values: &[ThreeStateValue]) -> Self {
        BoolTable::ByteArray(values.iter().map(|v| v.as_int()).collect())
    }

    pub fn size(&self) -> usize {
        match self {
            BoolTable::ByteArray(t) => t.len(),
            BoolTable::Expanded {
                vars,
                bits_to_remove,
                ..
            } => 1usize << (vars.len() + bits_to_remove.len()),
        }
    }

    pub fn real_size(&self) -> usize {
        match self {
            BoolTable::ByteArray(t) => t.len(),
            BoolTable::Expanded { table, .. } => table.len(),
        }
    }

    pub fn get(&self, i: usize) -> ThreeStateValue {
        match self {
            BoolTable::ByteArray(t) => ThreeStateValue::from_int(t.get(i).copied().unwrap_or(0)),
            BoolTable::Expanded {
                table,
                bits_to_remove,
                ..
            } => {
                let mut idx = i as i32;
                for &b in bits_to_remove.iter().rev() {
                    idx = remove_bit_from_value(idx, b);
                }
                ThreeStateValue::from_int(table.get(idx as usize).copied().unwrap_or(0))
            }
        }
    }

    pub fn set(&mut self, row: usize, value: u8) {
        if let BoolTable::ByteArray(t) = self {
            if row < t.len() {
                t[row] = value;
            }
        }
    }

    pub fn set_bool(&mut self, row: usize, value: bool) {
        self.set(row, if value { 1 } else { 0 });
    }

    /// Materialises the table as a flat byte array (expanding `Expanded`).
    pub fn to_byte_array(&self) -> Vec<u8> {
        match self {
            BoolTable::ByteArray(t) => t.clone(),
            BoolTable::Expanded { .. } => (0..self.size()).map(|i| self.get(i).as_int()).collect(),
        }
    }

    pub fn is_expanded(&self) -> bool {
        matches!(self, BoolTable::Expanded { .. })
    }

    pub fn expanded_vars(&self) -> Option<&[String]> {
        match self {
            BoolTable::Expanded { vars, .. } => Some(vars),
            _ => None,
        }
    }

    pub fn expanded_inner(&self) -> Option<&[u8]> {
        match self {
            BoolTable::Expanded { table, .. } => Some(table),
            _ => None,
        }
    }

    pub fn create_doubled_values(&self) -> BoolTable {
        let src = self.to_byte_array();
        let mut out = vec![0u8; src.len() * 2];
        for (i, v) in src.iter().enumerate() {
            out[i * 2] = *v;
            out[i * 2 + 1] = *v;
        }
        BoolTable::ByteArray(out)
    }

    pub fn modify(&mut self, f: impl Fn(u8) -> u8) {
        if let BoolTable::ByteArray(t) = self {
            for v in t.iter_mut() {
                *v = f(*v);
            }
        }
    }

    pub fn to_string_upper(&self) -> String {
        match self {
            BoolTable::ByteArray(t) => t
                .iter()
                .map(|v| match v {
                    0 => '0',
                    1 => '1',
                    _ => 'X',
                })
                .collect(),
            BoolTable::Expanded { .. } => (0..self.size())
                .map(|i| match self.get(i) {
                    ThreeStateValue::Zero => '0',
                    ThreeStateValue::One => '1',
                    ThreeStateValue::DontCare => 'X',
                })
                .collect(),
        }
    }
}

/// One result column of a truth table.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResultColumn {
    pub name: String,
    pub values: BoolTable,
}

/// Java `TruthTable`.
#[derive(Clone, Debug, Default)]
pub struct TruthTable {
    variables: Vec<String>,
    results: Vec<ResultColumn>,
    model_analyzer_info: Option<ModelAnalyserInfo>,
}

impl TruthTable {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with_vars(vars: Vec<String>) -> Self {
        TruthTable {
            variables: vars,
            results: Vec::new(),
            model_analyzer_info: None,
        }
    }

    pub fn with_var_count(n: usize) -> Self {
        Self::with_vars(crate::expression::vars(n))
    }

    /// Java `new TruthTable(n).addResult()`: a combinatorial table with `n`
    /// inputs (`A`, `B`, …) and one auto-named result column (`Y`).
    pub fn new_combinatorial(n: usize) -> Self {
        let mut table = Self::with_var_count(n);
        table.add_result_auto();
        table
    }

    /// Java `TableDialog.SizeSequentialAction`: an `n`-bit sequential table
    /// with state inputs `Q_{n-1}^n … Q_0^n` and next-state results
    /// `Q_{n-1}{n+1} … Q_0{n+1}` encoding an incrementing counter.
    pub fn new_sequential(n: usize) -> Self {
        let vars: Vec<String> = (0..n).rev().map(|i| format!("Q_{i}^n")).collect();
        let mut table = Self::with_vars(vars.clone());
        let rows = 1usize << n;
        let mut bit = n as i32 - 1;
        for var in &vars {
            let mut values = vec![0u8; rows];
            for (row, value) in values.iter_mut().enumerate() {
                *value = (((row + 1) >> bit) & 1) as u8;
            }
            table.add_result_with_values(
                crate::analyser::add_one(var),
                BoolTable::ByteArray(values),
            );
            bit -= 1;
        }
        table
    }

    /// Java `TableDialog.SizeSequentialBidirectionalAction`: an `n`-bit
    /// bidirectional counter table with inputs `D, Q_{n-1}^n … Q_0^n` and
    /// next-state results `Q_{n-1}{n+1} … Q_0{n+1}` (`D = 0` increments,
    /// `D = 1` decrements).
    pub fn new_sequential_bidirectional(n: usize) -> Self {
        let mut vars = vec!["D".to_string()];
        vars.extend((0..n).rev().map(|i| format!("Q_{i}^n")));
        let mut table = Self::with_vars(vars.clone());
        let rows = 1usize << (n + 1);
        let mut bit = n as i32 - 1;
        for var in vars.iter().skip(1) {
            let mut values = vec![0u8; rows];
            for (row, value) in values.iter_mut().enumerate() {
                *value = if row >= rows / 2 {
                    (((row - 1) >> bit) & 1) as u8
                } else {
                    (((row + 1) >> bit) & 1) as u8
                };
            }
            table.add_result_with_values(
                crate::analyser::add_one(var),
                BoolTable::ByteArray(values),
            );
            bit -= 1;
        }
        table
    }

    pub fn rows(&self) -> usize {
        1usize << self.variables.len()
    }

    pub fn get_rows(&self) -> usize {
        self.rows()
    }

    pub fn get_cols(&self) -> usize {
        self.variables.len() + self.results.len()
    }

    pub fn vars(&self) -> &[String] {
        &self.variables
    }

    pub fn get_vars(&self) -> &[String] {
        &self.variables
    }

    pub fn get_var_names(&self) -> Vec<String> {
        self.variables.clone()
    }

    pub fn result_count(&self) -> usize {
        self.results.len()
    }

    pub fn get_result_count(&self) -> usize {
        self.results.len()
    }

    pub fn results(&self) -> &[ResultColumn] {
        &self.results
    }

    pub fn get_result_names(&self) -> Vec<String> {
        self.results.iter().map(|r| r.name.clone()).collect()
    }

    pub fn get_result_name(&self, result: usize) -> &str {
        &self.results[result].name
    }

    pub fn get_result(&self, result: usize) -> &BoolTable {
        &self.results[result].values
    }

    pub fn get_result_mut(&mut self, result: usize) -> &mut BoolTable {
        &mut self.results[result].values
    }

    pub fn get_result_by_name(&self, name: &str) -> Option<&BoolTable> {
        self.results
            .iter()
            .find(|r| r.name == name)
            .map(|r| &r.values)
    }

    pub fn get_result_mut_by_name(&mut self, name: &str) -> Option<&mut BoolTable> {
        self.results
            .iter_mut()
            .find(|r| r.name == name)
            .map(|r| &mut r.values)
    }

    pub fn add_result(&mut self, name: impl Into<String>) -> &mut Self {
        let rows = self.rows();
        self.results.push(ResultColumn {
            name: name.into(),
            values: BoolTable::byte_array(rows),
        });
        self
    }

    pub fn add_result_with_values(
        &mut self,
        name: impl Into<String>,
        values: BoolTable,
    ) -> &mut Self {
        self.results.push(ResultColumn {
            name: name.into(),
            values,
        });
        self
    }

    pub fn add_result_auto(&mut self) -> &mut Self {
        let mut v = b'Y';
        let name = loop {
            let var = (v as char).to_string();
            if v > b'Q' {
                v -= 1;
            }
            if !self.results.iter().any(|r| r.name == var) || v < b'Q' {
                break var;
            }
        };
        self.add_result(name)
    }

    pub fn add_variable(&mut self, name: impl Into<String>) -> &mut Self {
        self.variables.push(name.into());
        for r in self.results.iter_mut() {
            r.values = r.values.create_doubled_values();
        }
        self
    }

    pub fn add_variable_auto(&mut self) -> &mut Self {
        let mut v = b'A';
        let name = loop {
            let var = (v as char).to_string();
            if v < b'Z' {
                v += 1;
            }
            if !self.variables.iter().any(|x| x == &var) || v > b'Z' {
                break var;
            }
        };
        self.add_variable(name)
    }

    pub fn clear(&mut self, vars: Vec<String>) {
        self.variables = vars;
        self.results.clear();
    }

    pub fn remove_result(&mut self, i: usize) {
        self.results.remove(i);
    }

    /// Removes the result column at `i`, returning `false` when out of range.
    pub fn remove_result_checked(&mut self, i: usize) -> bool {
        if i >= self.results.len() {
            return false;
        }
        self.results.remove(i);
        true
    }

    /// Removes the input variable at `index` by fixing it to `0` and dropping
    /// the rows where it was `1` (the same reduction as deleting a variable in
    /// the original table dialog). Returns `false` when out of range.
    pub fn remove_variable(&mut self, index: usize) -> bool {
        if index >= self.variables.len() {
            return false;
        }
        let n = self.variables.len();
        let bit = n - 1 - index;
        let new_rows = 1usize << (n - 1);
        for result in self.results.iter_mut() {
            let old = result.values.to_byte_array();
            let mut values = Vec::with_capacity(new_rows);
            for row in 0..new_rows {
                let lower = row & ((1usize << bit) - 1);
                let upper = row >> bit;
                let old_index = (upper << (bit + 1)) | lower;
                values.push(old.get(old_index).copied().unwrap_or(0));
            }
            result.values = BoolTable::ByteArray(values);
        }
        self.variables.remove(index);
        true
    }

    /// Java `ReorderInputs.reorder`: reorders (and optionally deletes) the
    /// input variables. Variables not listed in `names` are removed by fixing
    /// them to `0`; at least two inputs must remain.
    pub fn reorder_inputs(&mut self, names: &[String]) -> Result<(), AnalysisError> {
        let mut new_vars: Vec<String> = Vec::new();
        let mut deleted_vars: Vec<String> = self.variables.clone();
        for name in names {
            if let Some(pos) = deleted_vars.iter().position(|v| v == name) {
                new_vars.push(deleted_vars.remove(pos));
            }
        }
        if new_vars.len() < 2 {
            return Err(AnalysisError::new("Two inputs are required!"));
        }
        let old_table = self.create_deep_copy();
        self.clear(new_vars.clone());
        for name in old_table.get_result_names() {
            self.add_result(name);
        }
        let mut filler = ContextFiller::from_vars(new_vars);
        for v in &deleted_vars {
            filler.set(v.clone(), false);
        }
        for row in 0..self.rows() {
            filler.set_context_to(row);
            for t in 0..self.results.len() {
                let value = old_table.get_by_context(t, &filler)?;
                self.set_by_context(t, &filler, value)?;
            }
        }
        Ok(())
    }

    /// Java `ReorderOutputs.reorder`: reorders (and optionally deletes) the
    /// result columns. At least one result must remain.
    pub fn reorder_outputs(&mut self, names: &[String]) -> Result<(), AnalysisError> {
        let old_table = self.create_deep_copy();
        let vars = old_table.variables.clone();
        self.clear(vars);
        for name in names {
            if let Some(i) = old_table.results.iter().position(|r| &r.name == name) {
                self.add_result_with_values(
                    old_table.results[i].name.clone(),
                    old_table.results[i].values.clone(),
                );
            }
        }
        if self.results.is_empty() {
            return Err(AnalysisError::new(
                "Table too small: One result is required!",
            ));
        }
        Ok(())
    }

    pub fn get_column_name(&self, column_index: usize) -> &str {
        if column_index < self.variables.len() {
            &self.variables[column_index]
        } else {
            &self.results[column_index - self.variables.len()].name
        }
    }

    pub fn set_column_name(&mut self, column_index: usize, name: impl Into<String>) {
        if column_index < self.variables.len() {
            self.variables[column_index] = name.into();
        } else {
            self.results[column_index - self.variables.len()].name = name.into();
        }
    }

    pub fn input_value(&self, row: usize, col: usize) -> bool {
        let bit_count = self.variables.len();
        if bit_count == 0 || col >= bit_count {
            return false;
        }
        let mask = 1usize << (bit_count - 1 - col);
        (row & mask) != 0
    }

    pub fn get_value(&self, row_index: usize, column_index: usize) -> u8 {
        if column_index < self.variables.len() {
            if self.input_value(row_index, column_index) {
                1
            } else {
                0
            }
        } else {
            self.results[column_index - self.variables.len()]
                .values
                .get(row_index)
                .as_int()
        }
    }

    pub fn is_editable(&self, column_index: usize) -> bool {
        if column_index < self.variables.len() {
            false
        } else {
            matches!(
                self.results[column_index - self.variables.len()].values,
                BoolTable::ByteArray(_)
            )
        }
    }

    pub fn set_value(&mut self, row_index: usize, column_index: usize, value: u8) {
        if column_index >= self.variables.len() {
            self.results[column_index - self.variables.len()]
                .values
                .set(row_index, value);
        }
    }

    pub fn get_index_by_context(
        &self,
        ctx: &dyn crate::expression::Context,
    ) -> Result<usize, AnalysisError> {
        let mut mask = if self.variables.is_empty() {
            0
        } else {
            1usize << (self.variables.len() - 1)
        };
        let mut index = 0usize;
        for v in &self.variables {
            if ctx.get(v).map_err(|e| AnalysisError::new(e.message))? {
                index |= mask;
            }
            mask >>= 1;
        }
        Ok(index)
    }

    pub fn get_by_context(
        &self,
        result: usize,
        ctx: &dyn crate::expression::Context,
    ) -> Result<u8, AnalysisError> {
        let idx = self.get_index_by_context(ctx)?;
        Ok(self.results[result].values.get(idx).as_int())
    }

    pub fn set_by_context(
        &mut self,
        result: usize,
        ctx: &dyn crate::expression::Context,
        value: u8,
    ) -> Result<(), AnalysisError> {
        let idx = self.get_index_by_context(ctx)?;
        self.results[result].values.set(idx, value);
        Ok(())
    }

    pub fn modify_values(&mut self, f: impl Fn(u8) -> u8 + Copy) {
        for r in self.results.iter_mut() {
            r.values.modify(f);
        }
    }

    pub fn create_deep_copy(&self) -> TruthTable {
        TruthTable {
            variables: self.variables.clone(),
            results: self
                .results
                .iter()
                .map(|r| ResultColumn {
                    name: r.name.clone(),
                    values: BoolTable::ByteArray(r.values.to_byte_array()),
                })
                .collect(),
            model_analyzer_info: self.model_analyzer_info.clone(),
        }
    }

    pub fn set_model_analyzer_info(&mut self, info: ModelAnalyserInfo) {
        self.model_analyzer_info = Some(info);
    }

    pub fn model_analyzer_info(&self) -> Option<&ModelAnalyserInfo> {
        self.model_analyzer_info.as_ref()
    }

    pub fn model_analyzer_info_mut(&mut self) -> Option<&mut ModelAnalyserInfo> {
        self.model_analyzer_info.as_mut()
    }

    /// Java `TruthTable.toString()`.
    pub fn to_java_string(&self) -> String {
        let mut sb = String::new();
        for v in &self.variables {
            sb.push_str(v);
            sb.push('\t');
        }
        for r in &self.results {
            sb.push_str(&r.name);
            sb.push('\t');
        }
        if self.rows() <= 256 {
            sb.push('\n');
            for row in 0..self.rows() {
                for col in 0..self.variables.len() {
                    sb.push_str(if self.input_value(row, col) {
                        "1\t"
                    } else {
                        "0\t"
                    });
                }
                for col in 0..self.results.len() {
                    sb.push_str(match self.results[col].values.get(row) {
                        ThreeStateValue::One => "1\t",
                        ThreeStateValue::Zero => "0\t",
                        ThreeStateValue::DontCare => "x\t",
                    });
                }
                sb.push('\n');
            }
        }
        sb
    }

    /// Converts to the export representation used by `digital-formats`.
    pub fn to_export_data(&self) -> TruthTableData {
        let vars = self.variables.clone();
        let results: Vec<String> = self.results.iter().map(|r| r.name.clone()).collect();
        let rows = self.rows();
        let mut columns = Vec::with_capacity(self.results.len());
        for r in &self.results {
            let mut col = Vec::with_capacity(rows);
            for i in 0..rows {
                col.push(ThreeState::from(r.values.get(i)));
            }
            columns.push(col);
        }
        TruthTableData::new(vars, results, columns).unwrap()
    }

    pub fn from_export_data(data: TruthTableData) -> TruthTable {
        let mut tt = TruthTable::with_vars(data.vars.clone());
        for (i, name) in data.results.iter().enumerate() {
            let values: Vec<u8> = data.columns[i].iter().map(|v| v.as_int()).collect();
            tt.add_result_with_values(name.clone(), BoolTable::ByteArray(values));
        }
        tt
    }

    pub fn format_csv(&self) -> String {
        table_export::format_csv(&self.to_export_data())
    }

    pub fn format_latex(&self) -> String {
        table_export::format_latex(&self.to_export_data())
    }

    pub fn format_hex(&self) -> Result<String, AnalysisError> {
        table_export::format_hex(&self.to_export_data()).map_err(AnalysisError::from)
    }

    pub fn format_test_case(&self) -> String {
        table_export::format_test_case(&self.to_export_data())
    }

    pub fn format_test_case_with_buses(&self, buses: &BusInfo) -> String {
        table_export::format_test_case_with_buses(&self.to_export_data(), buses)
    }

    /// Test case export using the model analyser bus information when present.
    pub fn format_test_case_auto(&self) -> String {
        self.format_test_case_with_buses(&self.bus_info())
    }

    /// Minimises one result column with Quine–McCluskey.
    pub fn minimize_result(&self, result: usize) -> Result<Expression, AnalysisError> {
        let column = self
            .results
            .get(result)
            .ok_or_else(|| AnalysisError::new("invalid result column"))?;
        let mut q = QuineMcCluskey::new(self.variables.clone());
        q.fill_table_with(&column.values)
            .map_err(|e| AnalysisError::new(e.message))?;
        q.simplify_default();
        Ok(q.get_expression())
    }

    /// Returns every minimal solution for one result column. When the prime
    /// selector cannot enumerate all solutions (too many primes) the single
    /// default solution is returned.
    ///
    /// For up to four variables the exam variant is used (like the original
    /// `MinimizerQuineMcCluskeyExam`) and the solutions are filtered to the
    /// minimal complexity.
    pub fn all_solutions(&self, result: usize) -> Result<Vec<Expression>, AnalysisError> {
        let column = self
            .results
            .get(result)
            .ok_or_else(|| AnalysisError::new("invalid result column"))?;
        let vars = &self.variables;
        let mut selector = PrimeSelectorDefault::new();
        let fallback = if vars.len() <= 4 {
            let mut q = QuineMcCluskeyExam::new(vars.clone());
            q.fill_table_with(&column.values)
                .map_err(|e| AnalysisError::new(e.message))?;
            q.simplify_with(&mut selector);
            q.get_expression()
        } else {
            let mut q = QuineMcCluskey::new(vars.clone());
            q.fill_table_with(&column.values)
                .map_err(|e| AnalysisError::new(e.message))?;
            q.simplify_with(&mut selector);
            q.get_expression()
        };
        if let Some(solutions) = selector.get_all_solutions() {
            let mut expressions: Vec<Expression> = solutions
                .into_iter()
                .map(|rows| {
                    QuineMcCluskey::add_and(None, rows.iter(), vars)
                        .unwrap_or(Expression::Constant(false))
                })
                .collect();
            if vars.len() <= 4 {
                let complexity = |expr: &Expression| {
                    let mut visitor = ComplexityVisitor::new();
                    expr.traverse(&mut visitor);
                    visitor.complexity()
                };
                if let Some(min) = expressions.iter().map(complexity).min() {
                    expressions.retain(|expr| complexity(expr) == min);
                }
            }
            if !expressions.is_empty() {
                return Ok(expressions);
            }
        }
        Ok(vec![fallback])
    }

    /// Java `PlainTextExpressionListener`: every result as `name = expression`
    /// using the default (Unicode) expression format.
    pub fn format_plain_text(&self) -> Result<String, AnalysisError> {
        let mut out = String::new();
        for result in 0..self.results.len() {
            let name = self.results[result].name.clone();
            for expression in self.all_solutions(result)? {
                out.push_str(&name);
                out.push_str(" = ");
                out.push_str(&FormatToExpression::Unicode.format(&expression));
                out.push('\n');
            }
        }
        Ok(out)
    }

    /// Java `LaTeXExpressionListener`: the LaTeX table (for up to 256 rows)
    /// followed by an `eqnarray*` of all minimal expressions.
    pub fn format_latex_export(&self) -> Result<String, AnalysisError> {
        let mut out = String::new();
        if self.rows() <= 256 {
            out.push_str(&self.format_latex());
        }
        out.push_str("\\begin{eqnarray*}\n");
        for result in 0..self.results.len() {
            let name = self.results[result].name.clone();
            for expression in self.all_solutions(result)? {
                let named = Expression::named(name.clone(), expression);
                out.push_str(&format_latex_expression(&named));
                out.push_str("\\\\\n");
            }
        }
        out.push_str("\\end{eqnarray*}\n");
        Ok(out)
    }

    pub fn format_csv_condensed(&self) -> Result<String, AnalysisError> {
        table_export::format_csv_condensed(&self.to_export_data()).map_err(AnalysisError::from)
    }

    /// Builds `BusInfo` from the model analyser info (used by test case export).
    pub fn bus_info(&self) -> BusInfo {
        let Some(info) = &self.model_analyzer_info else {
            return BusInfo::default();
        };
        let conv = |b: &Bus| ExportBus {
            name: b.name.clone(),
            signals: b.signals.clone(),
        };
        BusInfo {
            inputs: info.input_bus_list().iter().map(conv).collect(),
            outputs: info.output_bus_list().iter().map(conv).collect(),
        }
    }

    /// Java `CSVImporter.readCSV(String)`.
    pub fn from_csv(csv: &str) -> Result<TruthTable, AnalysisError> {
        let data = TruthTableData::from_csv(csv).map_err(AnalysisError::from)?;
        Ok(TruthTable::from_export_data(data))
    }

    /// Java `TruthTable.save(File)` (`.tru` XStream XML).
    pub fn to_xml(&self) -> String {
        let mut root = XmlElement::new("truthTable");
        let mut vars = XmlElement::new("variables");
        for v in &self.variables {
            let mut ve = XmlElement::new("variable");
            ve.attrs.push(("name".to_string(), v.clone()));
            vars.children.push(XmlNode::Element(ve));
        }
        root.children.push(XmlNode::Element(vars));
        let mut results = XmlElement::new("results");
        for r in &self.results {
            let mut re = XmlElement::new("result");
            let mut name = XmlElement::new("name");
            name.children.push(XmlNode::Text(r.name.clone()));
            re.children.push(XmlNode::Element(name));
            let mut values = XmlElement::new("values");
            match &r.values {
                BoolTable::ByteArray(_) => {
                    values
                        .attrs
                        .push(("class".to_string(), "BoolTable".to_string()));
                    values
                        .children
                        .push(XmlNode::Text(r.values.to_string_upper()));
                }
                BoolTable::Expanded {
                    table,
                    vars,
                    bits_to_remove,
                } => {
                    values
                        .attrs
                        .push(("class".to_string(), "BoolTableEx".to_string()));
                    let mut e = XmlElement::new("e");
                    e.attrs.push(("class".to_string(), "BoolTable".to_string()));
                    e.children.push(XmlNode::Text(
                        BoolTable::ByteArray(table.clone()).to_string_upper(),
                    ));
                    values.children.push(XmlNode::Element(e));
                    let mut vs = XmlElement::new("vars");
                    for v in vars {
                        let mut ve = XmlElement::new("variable");
                        ve.attrs.push(("name".to_string(), v.clone()));
                        vs.children.push(XmlNode::Element(ve));
                    }
                    values.children.push(XmlNode::Element(vs));
                    let mut btr = XmlElement::new("bitsToRemove");
                    for b in bits_to_remove {
                        let mut ie = XmlElement::new("int");
                        ie.children.push(XmlNode::Text(b.to_string()));
                        btr.children.push(XmlNode::Element(ie));
                    }
                    values.children.push(XmlNode::Element(btr));
                    let mut brc = XmlElement::new("bitRemoveCount");
                    brc.children
                        .push(XmlNode::Text(bits_to_remove.len().to_string()));
                    values.children.push(XmlNode::Element(brc));
                    let mut size = XmlElement::new("size");
                    size.children.push(XmlNode::Text(
                        (1usize << (vars.len() + bits_to_remove.len())).to_string(),
                    ));
                    values.children.push(XmlNode::Element(size));
                }
            }
            re.children.push(XmlNode::Element(values));
            results.children.push(XmlNode::Element(re));
        }
        root.children.push(XmlNode::Element(results));
        write_xml(&root)
    }

    /// Parses a `.tru` XML document.
    pub fn from_xml(xml: &str) -> Result<TruthTable, AnalysisError> {
        let root = parse_xml(xml)?;
        let mut tt = TruthTable::new();
        if let Some(vars) = root.child("variables") {
            for v in vars.element_children() {
                if v.name == "variable" {
                    if let Some(name) = v.attr("name") {
                        tt.variables.push(name.to_string());
                    }
                }
            }
        }
        if let Some(results) = root.child("results") {
            for r in results.element_children() {
                if r.name != "result" {
                    continue;
                }
                let name = r.child_text("name").unwrap_or_default();
                let values = r.child("values");
                let table = if let Some(v) = values {
                    let class = v.attr("class").unwrap_or("BoolTable");
                    if class == "BoolTableEx" {
                        let inner = v
                            .child("e")
                            .map(|e| BoolTable::from_string(&e.text()))
                            .and_then(|b| match b {
                                BoolTable::ByteArray(t) => Some(t),
                                _ => None,
                            })
                            .unwrap_or_default();
                        let vars: Vec<String> = v
                            .child("vars")
                            .map(|vs| {
                                vs.element_children()
                                    .filter(|e| e.name == "variable")
                                    .filter_map(|e| e.attr("name").map(|s| s.to_string()))
                                    .collect()
                            })
                            .unwrap_or_default();
                        let bits_to_remove: Vec<u32> = v
                            .child("bitsToRemove")
                            .map(|b| {
                                b.element_children()
                                    .filter_map(|e| e.text().trim().parse::<u32>().ok())
                                    .collect()
                            })
                            .unwrap_or_default();
                        BoolTable::Expanded {
                            table: inner,
                            vars,
                            bits_to_remove,
                        }
                    } else {
                        BoolTable::from_string(&v.text())
                    }
                } else {
                    BoolTable::byte_array(tt.rows())
                };
                tt.results.push(ResultColumn {
                    name,
                    values: table,
                });
            }
        }
        Ok(tt)
    }

    pub fn save_to_file(&self, path: &std::path::Path) -> Result<(), AnalysisError> {
        std::fs::write(path, self.to_xml())
            .map_err(|e| AnalysisError::new(format!("Error writing file {}: {e}", path.display())))
    }

    pub fn read_from_file(path: &std::path::Path) -> Result<TruthTable, AnalysisError> {
        let text = std::fs::read_to_string(path).map_err(|e| {
            AnalysisError::new(format!("Error reading file {}: {e}", path.display()))
        })?;
        if path
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.eq_ignore_ascii_case("csv"))
            .unwrap_or(false)
        {
            TruthTable::from_csv(&text)
        } else {
            TruthTable::from_xml(&text)
        }
    }
}

impl std::fmt::Display for TruthTable {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.to_java_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn xor_table() -> TruthTable {
        let mut tt = TruthTable::with_vars(vec!["A".to_string(), "B".to_string()]);
        tt.add_result_with_values("Y", BoolTable::ByteArray(vec![0, 1, 1, 0]));
        tt
    }

    #[test]
    fn remove_variable_fixes_it_to_zero() {
        let mut tt = xor_table();
        assert!(tt.remove_variable(0));
        assert_eq!(tt.vars(), &["B".to_string()]);
        assert_eq!(tt.rows(), 2);
        assert_eq!(tt.get_result(0).to_byte_array(), vec![0, 1]);

        let mut tt = xor_table();
        assert!(tt.remove_variable(1));
        assert_eq!(tt.vars(), &["A".to_string()]);
        assert_eq!(tt.get_result(0).to_byte_array(), vec![0, 1]);

        assert!(!tt.remove_variable(5));
        let mut empty = TruthTable::with_vars(vec!["A".to_string()]);
        empty.add_result_with_values("Y", BoolTable::ByteArray(vec![1, 0]));
        assert!(empty.remove_variable(0));
        assert!(empty.vars().is_empty());
        assert_eq!(empty.rows(), 1);
        assert_eq!(empty.get_result(0).to_byte_array(), vec![1]);
    }

    #[test]
    fn remove_result_checked_reports_bounds() {
        let mut tt = xor_table();
        assert!(tt.remove_result_checked(0));
        assert_eq!(tt.result_count(), 0);
        assert!(!tt.remove_result_checked(0));
    }

    #[test]
    fn all_solutions_enumerates_minimal_forms() {
        let mut tt = TruthTable::with_vars(vec!["A".to_string(), "B".to_string(), "C".to_string()]);
        tt.add_result_with_values("Y", BoolTable::ByteArray(vec![0, 1, 1, 0, 0, 1, 1, 1]));
        let solutions = tt.all_solutions(0).unwrap();
        assert_eq!(solutions.len(), 2);
        let expected = tt.get_result(0).to_byte_array();
        for solution in &solutions {
            let mut filler = crate::expression::ContextFiller::from_vars(tt.vars().to_vec());
            let mut values = Vec::new();
            for row in 0..filler.row_count() {
                filler.set_context_to(row);
                values.push(if solution.calculate(&filler).unwrap() {
                    1
                } else {
                    0
                });
            }
            assert_eq!(values, expected, "{solution}");
        }
        assert!(tt.all_solutions(3).is_err());
    }

    #[test]
    fn plain_text_and_latex_exports_use_minimised_expressions() {
        let tt = xor_table();
        let plain = tt.format_plain_text().unwrap();
        assert!(plain.starts_with("Y = "), "{plain}");
        assert!(plain.contains('\u{00ac}'), "{plain}");
        assert!(plain.contains('\u{2228}'), "{plain}");
        assert!(plain.ends_with('\n'));

        let latex = tt.format_latex_export().unwrap();
        assert!(latex.starts_with("\\begin{center}\n"), "{latex}");
        assert!(latex.contains("\\begin{eqnarray*}\n"), "{latex}");
        assert!(latex.contains("Y &=& "), "{latex}");
        assert!(latex.ends_with("\\end{eqnarray*}\n"), "{latex}");
    }

    #[test]
    fn test_case_auto_matches_plain_export_without_bus_info() {
        let tt = xor_table();
        assert_eq!(tt.format_test_case_auto(), tt.format_test_case());
    }

    #[test]
    fn minimize_result_matches_quine_mccluskey() {
        let tt = xor_table();
        let expr = tt.minimize_result(0).unwrap();
        let text = FormatToExpression::Java.format(&expr);
        assert!(text.contains('A') && text.contains('B'), "{text}");
        assert!(tt.minimize_result(1).is_err());
    }

    #[test]
    fn new_combinatorial_table_has_auto_result() {
        let tt = TruthTable::new_combinatorial(2);
        assert_eq!(tt.vars(), &["A".to_string(), "B".to_string()]);
        assert_eq!(tt.get_result_names(), vec!["Y".to_string()]);
        assert_eq!(tt.rows(), 4);
        assert_eq!(tt.get_result(0).to_byte_array(), vec![0, 0, 0, 0]);
    }

    #[test]
    fn new_sequential_table_matches_table_dialog() {
        let tt = TruthTable::new_sequential(2);
        assert_eq!(tt.vars(), &["Q_1^n".to_string(), "Q_0^n".to_string()]);
        assert_eq!(
            tt.get_result_names(),
            vec!["Q_1^{n+1}".to_string(), "Q_0^{n+1}".to_string()]
        );
        assert_eq!(tt.rows(), 4);
        assert_eq!(tt.get_result(0).to_byte_array(), vec![0, 1, 1, 0]);
        assert_eq!(tt.get_result(1).to_byte_array(), vec![1, 0, 1, 0]);

        let tt = TruthTable::new_sequential(3);
        assert_eq!(tt.rows(), 8);
        assert_eq!(
            tt.get_result(0).to_byte_array(),
            vec![0, 0, 0, 1, 1, 1, 1, 0]
        );
        assert_eq!(
            tt.get_result(1).to_byte_array(),
            vec![0, 1, 1, 0, 0, 1, 1, 0]
        );
        assert_eq!(
            tt.get_result(2).to_byte_array(),
            vec![1, 0, 1, 0, 1, 0, 1, 0]
        );
    }

    #[test]
    fn new_sequential_bidirectional_table_matches_table_dialog() {
        let tt = TruthTable::new_sequential_bidirectional(2);
        assert_eq!(
            tt.vars(),
            &["D".to_string(), "Q_1^n".to_string(), "Q_0^n".to_string()]
        );
        assert_eq!(
            tt.get_result_names(),
            vec!["Q_1^{n+1}".to_string(), "Q_0^{n+1}".to_string()]
        );
        assert_eq!(tt.rows(), 8);
        assert_eq!(
            tt.get_result(0).to_byte_array(),
            vec![0, 1, 1, 0, 1, 0, 0, 1]
        );
        assert_eq!(
            tt.get_result(1).to_byte_array(),
            vec![1, 0, 1, 0, 1, 0, 1, 0]
        );
    }

    #[test]
    fn reorder_inputs_swaps_and_deletes_variables() {
        let mut tt = TruthTable::with_vars(vec!["A".to_string(), "B".to_string(), "C".to_string()]);
        tt.add_result_with_values("Y", BoolTable::ByteArray(vec![0, 1, 1, 1, 1, 1, 1, 1]));

        // Swap A and B, delete C (fixed to 0): Y = A | B.
        tt.reorder_inputs(&["B".to_string(), "A".to_string()])
            .unwrap();
        assert_eq!(tt.vars(), &["B".to_string(), "A".to_string()]);
        assert_eq!(tt.rows(), 4);
        assert_eq!(tt.get_result(0).to_byte_array(), vec![0, 1, 1, 1]);

        // Reorder C first and delete B (fixed to 0): Y = A | C.
        let mut tt = TruthTable::with_vars(vec!["A".to_string(), "B".to_string(), "C".to_string()]);
        tt.add_result_with_values("Y", BoolTable::ByteArray(vec![0, 1, 1, 1, 1, 1, 1, 1]));
        tt.reorder_inputs(&["C".to_string(), "A".to_string()])
            .unwrap();
        assert_eq!(tt.vars(), &["C".to_string(), "A".to_string()]);
        assert_eq!(tt.get_result(0).to_byte_array(), vec![0, 1, 1, 1]);

        let err = tt.reorder_inputs(&["A".to_string()]).unwrap_err();
        assert_eq!(err.message, "Two inputs are required!");
    }

    #[test]
    fn reorder_outputs_swaps_and_deletes_results() {
        let mut tt = TruthTable::with_vars(vec!["A".to_string(), "B".to_string()]);
        tt.add_result_with_values("Y1", BoolTable::ByteArray(vec![0, 1, 1, 0]));
        tt.add_result_with_values("Y2", BoolTable::ByteArray(vec![0, 0, 0, 1]));

        tt.reorder_outputs(&["Y2".to_string(), "Y1".to_string()])
            .unwrap();
        assert_eq!(
            tt.get_result_names(),
            vec!["Y2".to_string(), "Y1".to_string()]
        );
        assert_eq!(tt.get_result(0).to_byte_array(), vec![0, 0, 0, 1]);
        assert_eq!(tt.get_result(1).to_byte_array(), vec![0, 1, 1, 0]);

        tt.reorder_outputs(&["Y1".to_string()]).unwrap();
        assert_eq!(tt.get_result_names(), vec!["Y1".to_string()]);
        assert_eq!(tt.get_result(0).to_byte_array(), vec![0, 1, 1, 0]);

        let err = tt.reorder_outputs(&[]).unwrap_err();
        assert_eq!(err.message, "Table too small: One result is required!");
    }
}
