//! Truth-table editor view controller (ANALYSE-02/03/04/05/06).
//!
//! Drives the stateless [`digital_ui::views::truth_table`] table + Karnaugh
//! map renderer: cell editing (left click toggles 0/1, right click cycles
//! 0 → X → 1 → 0), output selection, Quine–McCluskey minimisation, `.tru`
//! open/save and circuit creation.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use digital_analysis::expression::format::FormatToExpression;
use digital_analysis::karnaugh::{KarnaughMap, MapLayout, VarState};
use digital_analysis::{BoolTable, Expression, QuineMcCluskey, TruthTable};
use digital_ui::views::truth_table::{
    BitValue, CellClicked, DeleteInputRequested, DeleteOutputRequested, InputClicked,
    KarnaughCover, KarnaughLayout, KarnaughProps, KmapCellClicked, KmapVarClicked,
    KmapVarDragCancel, KmapVarDragStart, KmapVarSwap, NewTableRequested, OutputSelected,
    ReorderInputsRequested, ReorderOutputsRequested, RowClicked, TruthRow,
    TruthTableActionHandlers, TruthTableActions, TruthTableHandlers, TruthTableKind,
    TruthTableLabels, TruthTableProps, TruthTableScroll, column_width, render_with_actions,
    row_height,
};
use digital_ui::widgets::{self, ButtonSize, ButtonVariant, ControlState, space};
use digital_ui::{Language, Theme, t};
use gpui::{
    App, Bounds, ClickEvent, ClipboardItem, Context, Div, EventEmitter, FocusHandle, Focusable,
    FontWeight, KeyDownEvent, MouseButton, MouseDownEvent, Pixels, Point, Render, ScrollHandle,
    UniformListScrollHandle, Window, canvas, div, prelude::*, px,
};

use crate::skin;

/// Overlay width as a multiple of `layout.palette_width`.
const TRUTH_WIDTH_SCALE: f32 = 1.9;
/// Overlay maximum height in `layout.row` units.
const TRUTH_HEIGHT_ROWS: f32 = 24.0;
/// Maximum number of input variables (10 inputs = 1024 rows, virtualised).
const MAX_INPUTS: usize = 10;
/// Maximum number of output columns.
const MAX_OUTPUTS: usize = 8;
/// Maximum number of undo snapshots kept in memory.
const MAX_UNDO: usize = 100;
/// Maximum height of the all-solutions panel in `layout.row` units.
const SOLUTIONS_HEIGHT_ROWS: f32 = 5.0;
/// Maximum height of the transitions panel in `layout.row` units.
const TRANSITIONS_HEIGHT_ROWS: f32 = 8.0;
/// Maximum number of input variables for which the transition generator runs
/// (all ordered pairs of input rows grow quadratically).
const MAX_TRANSITION_INPUTS: usize = 4;
/// Default input variable names.
const DEFAULT_INPUTS: [&str; 2] = ["A", "B"];
/// Default output variable name.
const DEFAULT_OUTPUT: &str = "Y";

/// Events emitted by [`TruthView`].
pub enum TruthViewEvent {
    Close,
    Toast(String),
    CreateCircuit(Box<TruthTable>),
}

/// Snapshot of the editable table state used for undo/redo and dirty tracking.
#[derive(Clone, Debug, PartialEq, Eq)]
struct TruthSnapshot {
    inputs: Vec<String>,
    outputs: Vec<String>,
    rows: Vec<TruthRow>,
    expression: String,
}

impl TruthSnapshot {
    fn table_eq(&self, other: &Self) -> bool {
        self.inputs == other.inputs && self.outputs == other.outputs && self.rows == other.rows
    }
}

/// Export formats offered by the truth-table editor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ExportKind {
    PlainText,
    Latex,
    Hex,
    Csv,
    CsvCondensed,
    TestCase,
}

impl ExportKind {
    fn dialog_info(self) -> (&'static str, &'static str, &'static str) {
        match self {
            ExportKind::PlainText => ("Plain text", "txt", "table.txt"),
            ExportKind::Latex => ("LaTeX", "tex", "table.tex"),
            ExportKind::Hex => ("HEX", "hex", "table.hex"),
            ExportKind::Csv => ("CSV", "csv", "table.csv"),
            ExportKind::CsvCondensed => ("CSV", "csv", "table-condensed.csv"),
            ExportKind::TestCase => ("Test case", "txt", "table-testcase.txt"),
        }
    }
}

/// Bounds of the truth-table view wrapper, captured by a probe canvas.
#[derive(Clone, Copy, Debug, Default)]
struct TableBounds {
    origin_x: f32,
    origin_y: f32,
    width: f32,
    height: f32,
}

/// Layout metrics used to map a right-click position to a table cell.
#[derive(Clone, Copy, Debug)]
struct TableMetrics {
    toolbar: f32,
    panel_header: f32,
    row: f32,
    col_w: f32,
    pad: f32,
    row_pad: f32,
    border: f32,
}

impl TableMetrics {
    fn from_theme(theme: &Theme) -> Self {
        Self {
            toolbar: theme.layout.toolbar,
            panel_header: theme.layout.panel_header,
            row: row_height(theme),
            col_w: column_width(theme),
            pad: space::S3,
            row_pad: space::S2,
            border: widgets::HAIRLINE,
        }
    }
}

/// Truth-table editor view.
pub struct TruthView {
    inputs: Vec<String>,
    outputs: Vec<String>,
    rows: Vec<TruthRow>,
    selected_row: Option<usize>,
    selected_input: Option<usize>,
    selected_cell: Option<(usize, usize)>,
    selected_output: usize,
    show_karnaugh: bool,
    kmap_layout: MapLayout,
    selected_kmap_var: Option<usize>,
    drag_kmap_var: Option<(usize, bool)>,
    suppress_kmap_click: bool,
    lang: Language,
    expression: String,
    path: Option<PathBuf>,
    saved: TruthSnapshot,
    undo_stack: Vec<TruthSnapshot>,
    redo_stack: Vec<TruthSnapshot>,
    solutions: Vec<String>,
    show_solutions: bool,
    show_transitions: bool,
    transitions: Option<Result<Vec<Vec<String>>, String>>,
    transitions_text: String,
    scroll: TruthTableScroll,
    focus_handle: Option<FocusHandle>,
}

impl EventEmitter<TruthViewEvent> for TruthView {}

impl Focusable for TruthView {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.focus_handle
            .clone()
            .unwrap_or_else(|| cx.focus_handle())
    }
}

impl TruthView {
    /// Creates the default 2-input / 1-output truth table (A, B → Y).
    pub fn new(lang: Language, cx: &mut Context<Self>) -> Self {
        let mut view = Self::new_inner(lang);
        view.focus_handle = Some(cx.focus_handle());
        view
    }

    /// Builds a view from an existing analysis truth table.
    pub fn from_table(table: &TruthTable, lang: Language, cx: &mut Context<Self>) -> Self {
        let mut view = Self::from_table_inner(table, lang);
        view.focus_handle = Some(cx.focus_handle());
        view
    }

    /// Updates the UI language.
    pub fn set_language(&mut self, lang: Language, cx: &mut Context<Self>) {
        self.lang = lang;
        cx.notify();
    }

    /// Input variable names.
    pub fn inputs(&self) -> Vec<String> {
        self.inputs.clone()
    }

    /// Output variable names.
    pub fn outputs(&self) -> Vec<String> {
        self.outputs.clone()
    }

    /// Current table rows.
    pub fn rows(&self) -> Vec<TruthRow> {
        self.rows.clone()
    }

    /// Current file path, if opened or saved.
    pub fn path(&self) -> Option<&Path> {
        self.path.as_deref()
    }

    /// True when there are unsaved edits.
    pub fn is_dirty(&self) -> bool {
        !self.snapshot().table_eq(&self.saved)
    }

    /// Converts the editor state into an analysis [`TruthTable`].
    pub fn to_truth_table(&self) -> TruthTable {
        let mut table = TruthTable::with_vars(self.inputs.clone());
        for output in &self.outputs {
            table.add_result(output.clone());
        }
        for (row_index, row) in self.rows.iter().enumerate() {
            for (output_index, bit) in row.outputs.iter().enumerate() {
                table.set_value(row_index, self.inputs.len() + output_index, bit_to_u8(*bit));
            }
        }
        table
    }

    fn apply_table(&mut self, table: &TruthTable, cx: &mut Context<Self>) {
        let lang = self.lang;
        let focus = self.focus_handle.clone();
        *self = Self::from_table_inner(table, lang);
        self.focus_handle = focus;
        cx.notify();
    }

    fn on_new_table(&mut self, kind: TruthTableKind, cx: &mut Context<Self>) {
        let n = self.inputs.len().clamp(2, 8);
        let table = match kind {
            TruthTableKind::Combinatorial => TruthTable::new_combinatorial(n),
            TruthTableKind::Sequential => TruthTable::new_sequential(n),
            TruthTableKind::Bidirectional => TruthTable::new_sequential_bidirectional(n),
        };
        self.apply_table(&table, cx);
    }

    fn on_reorder_inputs(&mut self, order: &[usize], cx: &mut Context<Self>) {
        let mut table = self.to_truth_table();
        let names: Vec<String> = order
            .iter()
            .filter_map(|&i| self.inputs.get(i).cloned())
            .collect();
        if table.reorder_inputs(&names).is_ok() {
            self.apply_table(&table, cx);
        }
    }

    fn on_reorder_outputs(&mut self, order: &[usize], cx: &mut Context<Self>) {
        let mut table = self.to_truth_table();
        let names: Vec<String> = order
            .iter()
            .filter_map(|&i| self.outputs.get(i).cloned())
            .collect();
        if table.reorder_outputs(&names).is_ok() {
            self.apply_table(&table, cx);
        }
    }

    fn on_delete_input(&mut self, index: usize, cx: &mut Context<Self>) {
        if index >= self.inputs.len() {
            return;
        }
        let mut table = self.to_truth_table();
        let mut names = self.inputs.clone();
        names.remove(index);
        if table.reorder_inputs(&names).is_ok() {
            self.apply_table(&table, cx);
        }
    }

    fn on_delete_output(&mut self, index: usize, cx: &mut Context<Self>) {
        if index >= self.outputs.len() {
            return;
        }
        let mut table = self.to_truth_table();
        let mut names = self.outputs.clone();
        names.remove(index);
        if table.reorder_outputs(&names).is_ok() {
            self.apply_table(&table, cx);
        }
    }

    /// Replaces the expression shown in the bottom result area.
    pub fn set_expression_result(&mut self, text: String, cx: &mut Context<Self>) {
        self.expression = text;
        cx.notify();
    }

    /// True while the Karnaugh map is shown next to the truth table.
    pub fn show_karnaugh(&self) -> bool {
        self.show_karnaugh
    }

    /// Shows or hides the Karnaugh map (F1 toggles it).
    pub fn set_show_karnaugh(&mut self, show: bool, cx: &mut Context<Self>) {
        if self.show_karnaugh != show {
            self.show_karnaugh = show;
            cx.notify();
        }
    }

    /// Toggles the Karnaugh map visibility (F1).
    pub fn toggle_karnaugh(&mut self, cx: &mut Context<Self>) {
        self.toggle_karnaugh_inner();
        cx.notify();
    }

    /// Current Karnaugh-map layout (variable order and inversions).
    pub fn kmap_layout(&self) -> &MapLayout {
        &self.kmap_layout
    }

    /// Replaces the Karnaugh-map layout.
    pub fn set_kmap_layout(&mut self, layout: MapLayout, cx: &mut Context<Self>) {
        self.kmap_layout = layout;
        self.kmap_layout.check_size(self.inputs.len());
        self.selected_kmap_var = None;
        self.drag_kmap_var = None;
        self.suppress_kmap_click = false;
        cx.notify();
    }

    /// Variable selected for click-to-swap in the Karnaugh map.
    pub fn selected_kmap_var(&self) -> Option<usize> {
        self.selected_kmap_var
    }

    /// Covers for the current output, grouped per Karnaugh-map grid.
    pub fn kmap_covers(&self) -> Vec<Vec<KarnaughCover>> {
        self.kmap_covers_for()
    }

    /// Handles a click on a Karnaugh-map cell: cycles the corresponding truth
    /// table output bit `0 → 1 → X → 0` (Java `TruthTableTableModel.incValue`)
    /// and records an undo snapshot.
    pub fn on_kmap_cell_click(&mut self, row: usize, output: usize, cx: &mut Context<Self>) {
        if self.kmap_cell_click_inner(row, output) {
            cx.notify();
        }
    }

    /// Handles a click on a Karnaugh-map variable header.
    pub fn on_kmap_var_click(
        &mut self,
        var: usize,
        invert: bool,
        double: bool,
        cx: &mut Context<Self>,
    ) {
        if self.kmap_var_click_inner(var, invert, double) {
            cx.notify();
        }
    }

    /// Handles the start of a Karnaugh-map variable drag.
    pub fn on_kmap_var_drag_start(&mut self, var: usize, invert: bool, cx: &mut Context<Self>) {
        if self.kmap_var_drag_start_inner(var, invert) {
            cx.notify();
        }
    }

    /// Handles a Karnaugh-map variable drag-and-drop swap.
    pub fn on_kmap_var_swap(
        &mut self,
        from_var: usize,
        from_invert: bool,
        to_var: usize,
        to_invert: bool,
        cx: &mut Context<Self>,
    ) {
        if self.kmap_var_swap_inner(from_var, from_invert, to_var, to_invert) {
            cx.notify();
        }
    }

    /// Cancels an in-progress Karnaugh-map variable drag.
    pub fn on_kmap_var_cancel(&mut self, cx: &mut Context<Self>) {
        if self.kmap_var_cancel_inner() {
            cx.notify();
        }
    }

    /// Loads a `.tru` (or `.csv`) truth table from disk.
    pub fn open_path(&mut self, path: &Path, cx: &mut Context<Self>) -> Result<(), String> {
        let result = self.open_path_inner(path);
        cx.notify();
        result
    }

    /// Saves the truth table as `.tru` XML (or CSV when the path ends in
    /// `.csv`) using an atomic tmp+rename write.
    pub fn save_to(&mut self, path: &Path, cx: &mut Context<Self>) -> Result<(), String> {
        let result = self.save_to_inner(path);
        cx.notify();
        result
    }

    /// True when there is a snapshot to undo.
    pub fn can_undo(&self) -> bool {
        !self.undo_stack.is_empty()
    }

    /// True when there is a snapshot to redo.
    pub fn can_redo(&self) -> bool {
        !self.redo_stack.is_empty()
    }

    /// Restores the previous table state (Ctrl+Z).
    pub fn undo(&mut self, cx: &mut Context<Self>) {
        if self.undo_inner() {
            cx.notify();
        }
    }

    /// Re-applies the last undone table state (Ctrl+Y / Ctrl+Shift+Z).
    pub fn redo(&mut self, cx: &mut Context<Self>) {
        if self.redo_inner() {
            cx.notify();
        }
    }

    fn undo_inner(&mut self) -> bool {
        let Some(previous) = self.undo_stack.pop() else {
            return false;
        };
        let current = self.snapshot();
        self.redo_stack.push(current);
        self.restore_snapshot(previous);
        true
    }

    fn redo_inner(&mut self) -> bool {
        let Some(next) = self.redo_stack.pop() else {
            return false;
        };
        let current = self.snapshot();
        self.undo_stack.push(current);
        self.restore_snapshot(next);
        true
    }

    /// Adds an input variable (up to [`MAX_INPUTS`]).
    pub fn add_input(&mut self, cx: &mut Context<Self>) {
        if let Err(err) = self.add_input_inner() {
            cx.emit(TruthViewEvent::Toast(format!(
                "{}: {err}",
                t(self.lang, "truth.error")
            )));
        }
        cx.notify();
    }

    /// Removes the input variable at `index`.
    pub fn remove_input(&mut self, index: usize, cx: &mut Context<Self>) {
        if let Err(err) = self.remove_input_inner(index) {
            cx.emit(TruthViewEvent::Toast(format!(
                "{}: {err}",
                t(self.lang, "truth.error")
            )));
        }
        cx.notify();
    }

    /// Adds an output column (up to [`MAX_OUTPUTS`]).
    pub fn add_output(&mut self, cx: &mut Context<Self>) {
        if let Err(err) = self.add_output_inner() {
            cx.emit(TruthViewEvent::Toast(format!(
                "{}: {err}",
                t(self.lang, "truth.error")
            )));
        }
        cx.notify();
    }

    /// Removes the output column at `index`.
    pub fn remove_output(&mut self, index: usize, cx: &mut Context<Self>) {
        if let Err(err) = self.remove_output_inner(index) {
            cx.emit(TruthViewEvent::Toast(format!(
                "{}: {err}",
                t(self.lang, "truth.error")
            )));
        }
        cx.notify();
    }

    /// Sets every output cell to `value`.
    pub fn set_all_outputs(&mut self, value: BitValue, cx: &mut Context<Self>) {
        self.set_all_outputs_inner(value);
        cx.notify();
    }

    /// Replaces all don't-care cells with `to` (0 or 1).
    pub fn set_dont_cares(&mut self, to: BitValue, cx: &mut Context<Self>) {
        self.set_dont_cares_inner(to);
        cx.notify();
    }

    /// Inverts every 0/1 output cell; don't-cares stay unchanged.
    pub fn invert_outputs(&mut self, cx: &mut Context<Self>) {
        self.invert_outputs_inner();
        cx.notify();
    }

    /// Exports the minimised expressions as plain text.
    pub fn export_plain_text(&self) -> Result<String, String> {
        self.to_truth_table()
            .format_plain_text()
            .map_err(|e| e.to_string())
    }

    /// Exports the LaTeX table and minimised expressions.
    pub fn export_latex(&self) -> Result<String, String> {
        self.to_truth_table()
            .format_latex_export()
            .map_err(|e| e.to_string())
    }

    /// Exports the truth table as a HEX file.
    pub fn export_hex(&self) -> Result<String, String> {
        self.to_truth_table()
            .format_hex()
            .map_err(|e| e.to_string())
    }

    /// Exports the complete truth table as CSV.
    pub fn export_csv(&self) -> String {
        self.to_truth_table().format_csv()
    }

    /// Exports the prime implicants as condensed CSV.
    pub fn export_csv_condensed(&self) -> Result<String, String> {
        self.to_truth_table()
            .format_csv_condensed()
            .map_err(|e| e.to_string())
    }

    /// Exports a test case (behaviour test) for the table.
    pub fn export_test_case(&self) -> String {
        self.to_truth_table().format_test_case_auto()
    }

    /// Returns every minimal solution for every output column, formatted as
    /// `name = expression` lines.
    pub fn all_solutions(&self) -> Result<Vec<String>, String> {
        if self.outputs.is_empty() {
            return Err(t(self.lang, "truth.no_outputs").to_string());
        }
        let table = self.to_truth_table();
        let mut lines = Vec::new();
        for result in 0..table.result_count() {
            let name = table.get_result_name(result).to_string();
            let solutions = table.all_solutions(result).map_err(|e| e.to_string())?;
            for expression in solutions {
                let named = Expression::named(name.clone(), expression);
                lines.push(FormatToExpression::Unicode.format(&named));
            }
        }
        Ok(lines)
    }

    /// Solutions shown in the all-solutions panel.
    pub fn solutions(&self) -> &[String] {
        &self.solutions
    }

    /// True while the all-solutions panel is visible.
    pub fn show_solutions(&self) -> bool {
        self.show_solutions
    }

    /// True while the transitions panel is visible.
    pub fn show_transitions(&self) -> bool {
        self.show_transitions
    }

    /// Shows or hides the transitions panel, generating the transition rows
    /// when shown (Java `Transitions` / `btn_addTransitions`).
    pub fn set_show_transitions(&mut self, show: bool, cx: &mut Context<Self>) {
        if show {
            self.refresh_transitions_inner();
        }
        self.show_transitions = show;
        cx.notify();
    }

    /// Toggles the transitions panel.
    pub fn toggle_transitions(&mut self, cx: &mut Context<Self>) {
        self.set_show_transitions(!self.show_transitions, cx);
    }

    /// Recomputes the transition rows from the current table.
    pub fn refresh_transitions(&mut self, cx: &mut Context<Self>) {
        self.refresh_transitions_inner();
        cx.notify();
    }

    /// Cached transition rows (or the generation error).
    pub fn transitions(&self) -> Option<&Result<Vec<Vec<String>>, String>> {
        self.transitions.as_ref()
    }

    /// The completed test vector text with the appended `# transitions`
    /// section (Java `Transitions.getCompletedText`).
    pub fn transitions_text(&self) -> &str {
        &self.transitions_text
    }

    /// Column headers of the transition rows (inputs followed by outputs).
    pub fn transition_headers(&self) -> Vec<String> {
        let mut headers = self.inputs.clone();
        headers.extend(self.outputs.iter().cloned());
        headers
    }

    fn refresh_transitions_inner(&mut self) {
        match self.compute_transitions() {
            Ok((rows, text)) => {
                self.transitions = Some(Ok(rows));
                self.transitions_text = text;
            }
            Err(err) => {
                self.transitions = Some(Err(err));
                self.transitions_text.clear();
            }
        }
    }

    fn compute_transitions(&self) -> Result<(Vec<Vec<String>>, String), String> {
        if self.inputs.len() > MAX_TRANSITION_INPUTS {
            return Err(t(self.lang, "truth.transitions_too_many").to_string());
        }
        let text = self.export_test_case();
        let transitions =
            digital_fsm::Transitions::new(&text, &self.inputs).map_err(|e| e.to_string())?;
        if !transitions.is_new() {
            return Ok((Vec::new(), text));
        }
        let completed = transitions.completed_text();
        let tail = completed
            .split_once("# transitions\n")
            .map(|(_, tail)| tail)
            .unwrap_or("");
        let rows = tail
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty())
            .map(|line| line.split_whitespace().map(str::to_string).collect())
            .collect();
        Ok((rows, completed))
    }

    fn transitions_action(&mut self, cx: &mut Context<Self>) {
        if self.show_transitions {
            self.show_transitions = false;
            cx.notify();
            return;
        }
        self.refresh_transitions_inner();
        self.show_transitions = true;
        if let Some(Err(err)) = &self.transitions {
            cx.emit(TruthViewEvent::Toast(format!(
                "{}: {err}",
                t(self.lang, "truth.error")
            )));
        }
        cx.notify();
    }

    fn copy_transitions_action(&mut self, cx: &mut Context<Self>) {
        if self.transitions_text.is_empty() {
            self.refresh_transitions_inner();
        }
        if let Some(Err(err)) = &self.transitions {
            cx.emit(TruthViewEvent::Toast(format!(
                "{}: {err}",
                t(self.lang, "truth.error")
            )));
            cx.notify();
            return;
        }
        let text = self.transitions_text.clone();
        cx.write_to_clipboard(ClipboardItem::new_string(text));
        cx.emit(TruthViewEvent::Toast(
            t(self.lang, "truth.transitions_copied").to_string(),
        ));
        cx.notify();
    }

    fn snapshot(&self) -> TruthSnapshot {
        TruthSnapshot {
            inputs: self.inputs.clone(),
            outputs: self.outputs.clone(),
            rows: self.rows.clone(),
            expression: self.expression.clone(),
        }
    }

    fn record_before(&mut self, before: TruthSnapshot) {
        if before.table_eq(&self.snapshot()) {
            return;
        }
        self.undo_stack.push(before);
        if self.undo_stack.len() > MAX_UNDO {
            self.undo_stack.remove(0);
        }
        self.redo_stack.clear();
    }

    fn restore_snapshot(&mut self, snapshot: TruthSnapshot) {
        self.inputs = snapshot.inputs;
        self.outputs = snapshot.outputs;
        self.rows = snapshot.rows;
        self.expression = snapshot.expression;
        self.selected_row = None;
        self.selected_input = None;
        self.selected_cell = None;
        self.selected_output = if self.outputs.is_empty() {
            0
        } else {
            self.selected_output.min(self.outputs.len() - 1)
        };
        self.solutions.clear();
        self.show_solutions = false;
        self.show_transitions = false;
        self.transitions = None;
        self.transitions_text.clear();
        self.kmap_layout.check_size(self.inputs.len());
        self.selected_kmap_var = None;
        self.drag_kmap_var = None;
        self.suppress_kmap_click = false;
    }

    fn new_inner(lang: Language) -> Self {
        let inputs: Vec<String> = DEFAULT_INPUTS.iter().map(|s| (*s).to_string()).collect();
        let outputs = vec![DEFAULT_OUTPUT.to_string()];
        let rows = default_rows(inputs.len(), outputs.len());
        let kmap_layout = MapLayout::new(inputs.len());
        let saved = TruthSnapshot {
            inputs: inputs.clone(),
            outputs: outputs.clone(),
            rows: rows.clone(),
            expression: String::new(),
        };
        Self {
            inputs,
            outputs,
            rows,
            selected_row: None,
            selected_input: None,
            selected_cell: None,
            selected_output: 0,
            show_karnaugh: true,
            kmap_layout,
            selected_kmap_var: None,
            drag_kmap_var: None,
            suppress_kmap_click: false,
            lang,
            expression: String::new(),
            path: None,
            saved,
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            solutions: Vec::new(),
            show_solutions: false,
            show_transitions: false,
            transitions: None,
            transitions_text: String::new(),
            scroll: TruthTableScroll {
                vertical: Some(UniformListScrollHandle::new()),
                horizontal: Some(ScrollHandle::new()),
            },
            focus_handle: None,
        }
    }

    fn from_table_inner(table: &TruthTable, lang: Language) -> Self {
        let inputs = table.vars().to_vec();
        let outputs = table.get_result_names();
        let row_count = table.rows();
        let mut rows = Vec::with_capacity(row_count);
        for row in 0..row_count {
            let input_bits = (0..inputs.len())
                .map(|col| BitValue::from_bool(table.input_value(row, col)))
                .collect();
            let output_bits = (0..outputs.len())
                .map(|output| u8_to_bit(table.get_value(row, inputs.len() + output)))
                .collect();
            rows.push(TruthRow::new(input_bits, output_bits));
        }
        let kmap_layout = MapLayout::new(inputs.len());
        let saved = TruthSnapshot {
            inputs: inputs.clone(),
            outputs: outputs.clone(),
            rows: rows.clone(),
            expression: String::new(),
        };
        Self {
            inputs,
            outputs,
            rows,
            selected_row: None,
            selected_input: None,
            selected_cell: None,
            selected_output: 0,
            show_karnaugh: true,
            kmap_layout,
            selected_kmap_var: None,
            drag_kmap_var: None,
            suppress_kmap_click: false,
            lang,
            expression: String::new(),
            path: None,
            saved,
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            solutions: Vec::new(),
            show_solutions: false,
            show_transitions: false,
            transitions: None,
            transitions_text: String::new(),
            scroll: TruthTableScroll {
                vertical: Some(UniformListScrollHandle::new()),
                horizontal: Some(ScrollHandle::new()),
            },
            focus_handle: None,
        }
    }

    fn open_path_inner(&mut self, path: &Path) -> Result<(), String> {
        let table = TruthTable::read_from_file(path).map_err(|e| e.to_string())?;
        let lang = self.lang;
        let focus = self.focus_handle.clone();
        *self = Self::from_table_inner(&table, lang);
        self.focus_handle = focus;
        self.path = Some(path.to_path_buf());
        Ok(())
    }

    fn save_to_inner(&mut self, path: &Path) -> Result<(), String> {
        let table = self.to_truth_table();
        let is_csv = path
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.eq_ignore_ascii_case("csv"))
            .unwrap_or(false);
        let text = if is_csv {
            table.format_csv()
        } else {
            table.to_xml()
        };
        atomic_write(path, &text)?;
        self.path = Some(path.to_path_buf());
        self.saved = self.snapshot();
        Ok(())
    }

    fn next_input_name(&self) -> String {
        for ch in b'A'..=b'Z' {
            let name = (ch as char).to_string();
            if !self.inputs.iter().any(|n| n == &name) {
                return name;
            }
        }
        let mut index = self.inputs.len() + 1;
        loop {
            let name = format!("I{index}");
            if !self.inputs.iter().any(|n| n == &name) {
                return name;
            }
            index += 1;
        }
    }

    fn next_output_name(&self) -> String {
        for ch in (b'A'..=b'Y').rev() {
            let name = (ch as char).to_string();
            if !self.outputs.iter().any(|n| n == &name) {
                return name;
            }
        }
        let mut index = 2;
        loop {
            let name = format!("Y{index}");
            if !self.outputs.iter().any(|n| n == &name) {
                return name;
            }
            index += 1;
        }
    }

    fn add_input_inner(&mut self) -> Result<(), String> {
        if self.inputs.len() >= MAX_INPUTS {
            return Err("too many inputs".to_string());
        }
        let before = self.snapshot();
        let name = self.next_input_name();
        self.inputs.push(name);
        let mut rows = Vec::with_capacity(self.rows.len() * 2);
        for row in &self.rows {
            let mut low = row.clone();
            low.inputs.push(BitValue::Zero);
            let mut high = row.clone();
            high.inputs.push(BitValue::One);
            rows.push(low);
            rows.push(high);
        }
        self.rows = rows;
        self.selected_row = None;
        self.selected_input = Some(self.inputs.len() - 1);
        self.selected_cell = None;
        self.kmap_layout.check_size(self.inputs.len());
        self.selected_kmap_var = None;
        self.drag_kmap_var = None;
        self.suppress_kmap_click = false;
        self.record_before(before);
        Ok(())
    }

    fn add_output_inner(&mut self) -> Result<(), String> {
        if self.outputs.len() >= MAX_OUTPUTS {
            return Err("too many outputs".to_string());
        }
        let before = self.snapshot();
        let name = self.next_output_name();
        self.outputs.push(name);
        for row in &mut self.rows {
            row.outputs.push(BitValue::Zero);
        }
        self.record_before(before);
        Ok(())
    }

    fn remove_input_inner(&mut self, index: usize) -> Result<(), String> {
        if index >= self.inputs.len() {
            return Err("invalid input".to_string());
        }
        let before = self.snapshot();
        self.inputs.remove(index);
        let mut rows = Vec::with_capacity(self.rows.len() / 2);
        for row in self.rows.drain(..) {
            if row.inputs.get(index).copied() != Some(BitValue::One) {
                let mut inputs = row.inputs;
                if index < inputs.len() {
                    inputs.remove(index);
                }
                rows.push(TruthRow::new(inputs, row.outputs));
            }
        }
        self.rows = rows;
        self.selected_row = None;
        self.selected_input = None;
        self.selected_cell = None;
        self.selected_output = if self.outputs.is_empty() {
            0
        } else {
            self.selected_output.min(self.outputs.len() - 1)
        };
        self.kmap_layout.check_size(self.inputs.len());
        self.selected_kmap_var = None;
        self.drag_kmap_var = None;
        self.suppress_kmap_click = false;
        self.record_before(before);
        Ok(())
    }

    fn remove_output_inner(&mut self, index: usize) -> Result<(), String> {
        if index >= self.outputs.len() {
            return Err("invalid output".to_string());
        }
        let before = self.snapshot();
        self.outputs.remove(index);
        for row in &mut self.rows {
            if index < row.outputs.len() {
                row.outputs.remove(index);
            }
        }
        if self.outputs.is_empty() {
            self.selected_output = 0;
            self.selected_cell = None;
        } else {
            let output = self.selected_output.min(self.outputs.len() - 1);
            self.selected_output = output;
            if let Some((row, _)) = self.selected_cell {
                self.selected_cell = Some((row, output));
            }
        }
        self.record_before(before);
        Ok(())
    }

    fn select_row_inner(&mut self, row: usize) -> bool {
        if row >= self.rows.len() {
            return false;
        }
        self.selected_row = Some(row);
        if self.outputs.is_empty() {
            self.selected_cell = None;
        } else {
            let output = self.selected_output.min(self.outputs.len() - 1);
            self.selected_output = output;
            self.selected_cell = Some((row, output));
        }
        true
    }

    fn select_cell_inner(&mut self, row: usize, output: usize) -> bool {
        if row >= self.rows.len() || output >= self.outputs.len() {
            return false;
        }
        self.selected_row = Some(row);
        self.selected_cell = Some((row, output));
        self.selected_output = output;
        true
    }

    fn toggle_cell_left_inner(&mut self, row: usize, output: usize) -> bool {
        if row >= self.rows.len() || output >= self.outputs.len() {
            return false;
        }
        let before = self.snapshot();
        let bit = &mut self.rows[row].outputs[output];
        *bit = toggle_left(*bit);
        self.record_before(before);
        true
    }

    fn cycle_cell_right_inner(&mut self, row: usize, output: usize) -> bool {
        if row >= self.rows.len() || output >= self.outputs.len() {
            return false;
        }
        let before = self.snapshot();
        let bit = &mut self.rows[row].outputs[output];
        *bit = cycle_right(*bit);
        self.record_before(before);
        true
    }

    fn set_cell_and_advance_inner(&mut self, value: BitValue) -> bool {
        if self.outputs.is_empty() || self.rows.is_empty() {
            return false;
        }
        let (row, output) = self.selected_cell.unwrap_or((0, 0));
        let row = row.min(self.rows.len() - 1);
        let output = output.min(self.outputs.len() - 1);
        let before = self.snapshot();
        self.rows[row].outputs[output] = value;
        let mut next_row = row;
        let mut next_output = output + 1;
        if next_output >= self.outputs.len() {
            next_output = 0;
            next_row += 1;
            if next_row >= self.rows.len() {
                next_row = 0;
            }
        }
        self.selected_row = Some(next_row);
        self.selected_cell = Some((next_row, next_output));
        self.selected_output = next_output;
        self.record_before(before);
        true
    }

    fn set_all_outputs_inner(&mut self, value: BitValue) -> bool {
        if self.outputs.is_empty() || self.rows.is_empty() {
            return false;
        }
        let before = self.snapshot();
        for row in &mut self.rows {
            row.outputs.fill(value);
        }
        self.record_before(before);
        true
    }

    fn set_dont_cares_inner(&mut self, to: BitValue) -> bool {
        let before = self.snapshot();
        for row in &mut self.rows {
            for bit in &mut row.outputs {
                if *bit == BitValue::DontCare {
                    *bit = to;
                }
            }
        }
        self.record_before(before);
        true
    }

    fn invert_outputs_inner(&mut self) -> bool {
        let before = self.snapshot();
        for row in &mut self.rows {
            for bit in &mut row.outputs {
                *bit = match *bit {
                    BitValue::Zero => BitValue::One,
                    BitValue::One => BitValue::Zero,
                    BitValue::DontCare => BitValue::DontCare,
                };
            }
        }
        self.record_before(before);
        true
    }

    fn minimize_inner(&mut self) -> Result<String, String> {
        if self.outputs.is_empty() {
            return Err("no outputs".to_string());
        }
        let output = self.selected_output.min(self.outputs.len() - 1);
        let name = self.outputs[output].clone();
        let text = if self.inputs.is_empty() {
            let bit = self
                .rows
                .first()
                .and_then(|row| row.outputs.get(output))
                .copied()
                .unwrap_or(BitValue::Zero);
            if bit == BitValue::One {
                "1".to_string()
            } else {
                "0".to_string()
            }
        } else {
            let values: Vec<u8> = self
                .rows
                .iter()
                .map(|row| {
                    row.outputs
                        .get(output)
                        .map(|bit| bit_to_u8(*bit))
                        .unwrap_or(0)
                })
                .collect();
            let mut q = QuineMcCluskey::new(self.inputs.clone());
            q.fill_table_with(&BoolTable::ByteArray(values))
                .map_err(|e| e.to_string())?;
            let expression = q.simplify_default().get_expression();
            FormatToExpression::Java.format(&expression)
        };
        let line = format!("{name} = {text}");
        self.expression = line.clone();
        Ok(line)
    }

    #[cfg(test)]
    fn cell_at(
        &self,
        pos: Point<Pixels>,
        bounds: TableBounds,
        metrics: TableMetrics,
    ) -> Option<(usize, usize)> {
        self.cell_at_scrolled(pos, bounds, metrics, 0.0, 0.0)
    }

    fn cell_at_scrolled(
        &self,
        pos: Point<Pixels>,
        bounds: TableBounds,
        metrics: TableMetrics,
        scroll_y: f32,
        scroll_x: f32,
    ) -> Option<(usize, usize)> {
        if bounds.width <= 0.0 || bounds.height <= 0.0 {
            return None;
        }
        let table_left = bounds.origin_x + metrics.pad + metrics.border;
        let rows_top = bounds.origin_y
            + metrics.toolbar
            + metrics.pad
            + metrics.border
            + metrics.panel_header
            + metrics.row;
        let local_y = pos.y.as_f32() - rows_top - scroll_y;
        if local_y < 0.0 {
            return None;
        }
        let row = (local_y / metrics.row.max(1.0)) as usize;
        if row >= self.rows.len() {
            return None;
        }
        let local_x = pos.x.as_f32() - (table_left + metrics.row_pad) - scroll_x;
        if local_x < 0.0 {
            return None;
        }
        let column = (local_x / metrics.col_w.max(1.0)) as usize;
        if column < self.inputs.len() {
            return None;
        }
        let output = column - self.inputs.len();
        if output >= self.outputs.len() {
            return None;
        }
        Some((row, output))
    }

    fn on_row_click(&mut self, row: usize, cx: &mut Context<Self>) {
        if !self.select_row_inner(row) {
            return;
        }
        if let Some((selected_row, output)) = self.selected_cell {
            self.toggle_cell_left_inner(selected_row, output);
        }
        cx.notify();
    }

    fn on_cell_click(&mut self, row: usize, output: usize, cx: &mut Context<Self>) {
        if !self.select_cell_inner(row, output) {
            return;
        }
        self.toggle_cell_left_inner(row, output);
        cx.notify();
    }

    fn on_output_selected(&mut self, index: usize, cx: &mut Context<Self>) {
        if index >= self.outputs.len() {
            return;
        }
        self.selected_output = index;
        if let Some(row) = self.selected_row {
            self.selected_cell = Some((row, index));
        }
        cx.notify();
    }

    fn on_input_click(&mut self, index: usize, cx: &mut Context<Self>) {
        if index >= self.inputs.len() {
            return;
        }
        self.selected_input = Some(index);
        cx.notify();
    }

    fn on_right_click(
        &mut self,
        pos: Point<Pixels>,
        bounds: TableBounds,
        metrics: TableMetrics,
        cx: &mut Context<Self>,
    ) {
        let scroll_y = self
            .scroll
            .vertical
            .as_ref()
            .map(|handle| handle.0.borrow().base_handle.offset().y.as_f32())
            .unwrap_or(0.0);
        let scroll_x = self
            .scroll
            .horizontal
            .as_ref()
            .map(|handle| handle.offset().x.as_f32())
            .unwrap_or(0.0);
        let Some((row, output)) = self.cell_at_scrolled(pos, bounds, metrics, scroll_y, scroll_x)
        else {
            return;
        };
        self.select_cell_inner(row, output);
        self.cycle_cell_right_inner(row, output);
        cx.notify();
    }

    fn on_key_down(&mut self, ev: &KeyDownEvent, _window: &mut Window, cx: &mut Context<Self>) {
        let ks = &ev.keystroke;
        let key = ks.key.as_str();
        let modifiers = ks.modifiers;
        if key == "f1"
            && !modifiers.control
            && !modifiers.platform
            && !modifiers.alt
            && !modifiers.shift
        {
            self.toggle_karnaugh_inner();
            cx.stop_propagation();
            cx.notify();
            return;
        }
        let ctrl = modifiers.control || modifiers.platform;
        if ctrl {
            match key {
                "z" if modifiers.shift => {
                    self.redo(cx);
                    cx.stop_propagation();
                }
                "z" => {
                    self.undo(cx);
                    cx.stop_propagation();
                }
                "y" => {
                    self.redo(cx);
                    cx.stop_propagation();
                }
                _ => {}
            }
            return;
        }
        if modifiers.alt {
            return;
        }
        let ch = ks.key_char.as_deref().and_then(|s| s.chars().next());
        if key == "0" || ch == Some('0') {
            if self.set_cell_and_advance_inner(BitValue::Zero) {
                cx.stop_propagation();
                cx.notify();
            }
            return;
        }
        if key == "1" || ch == Some('1') {
            if self.set_cell_and_advance_inner(BitValue::One) {
                cx.stop_propagation();
                cx.notify();
            }
            return;
        }
        if key.eq_ignore_ascii_case("x") || ch.is_some_and(|c| c.eq_ignore_ascii_case(&'x')) {
            if self.set_cell_and_advance_inner(BitValue::DontCare) {
                cx.stop_propagation();
                cx.notify();
            }
            return;
        }
        let (drow, dout) = match key {
            "left" => (0isize, -1isize),
            "right" => (0, 1),
            "up" => (-1, 0),
            "down" => (1, 0),
            _ => return,
        };
        if self.move_selection_inner(drow, dout) {
            cx.stop_propagation();
            cx.notify();
        }
    }

    fn move_selection_inner(&mut self, drow: isize, dout: isize) -> bool {
        if self.rows.is_empty() || self.outputs.is_empty() {
            return false;
        }
        let (row, output) = self.selected_cell.unwrap_or((0, 0));
        let row = (row as isize + drow).clamp(0, self.rows.len() as isize - 1) as usize;
        let output = (output as isize + dout).clamp(0, self.outputs.len() as isize - 1) as usize;
        self.selected_row = Some(row);
        self.selected_cell = Some((row, output));
        self.selected_output = output;
        true
    }

    fn new_document(&mut self, cx: &mut Context<Self>) {
        let lang = self.lang;
        let focus = self.focus_handle.clone();
        *self = Self::new_inner(lang);
        self.focus_handle = focus;
        cx.notify();
    }

    fn open_dialog(&mut self, cx: &mut Context<Self>) {
        let Some(path) = rfd::FileDialog::new()
            .add_filter("Truth table", &["tru"])
            .add_filter("CSV", &["csv"])
            .pick_file()
        else {
            return;
        };
        match self.open_path_inner(&path) {
            Ok(()) => cx.notify(),
            Err(err) => cx.emit(TruthViewEvent::Toast(format!(
                "{}: {err}",
                t(self.lang, "truth.error")
            ))),
        }
    }

    fn save_dialog(&mut self, cx: &mut Context<Self>) {
        let path = if let Some(path) = self.path.clone() {
            Some(path)
        } else {
            rfd::FileDialog::new()
                .add_filter("Truth table", &["tru"])
                .set_file_name("table.tru")
                .save_file()
        };
        let Some(path) = path else {
            return;
        };
        match self.save_to_inner(&path) {
            Ok(()) => cx.emit(TruthViewEvent::Toast(
                t(self.lang, "truth.saved").to_string(),
            )),
            Err(err) => cx.emit(TruthViewEvent::Toast(format!(
                "{}: {err}",
                t(self.lang, "truth.error")
            ))),
        }
        cx.notify();
    }

    fn save_csv_dialog(&mut self, cx: &mut Context<Self>) {
        let current_is_csv = self
            .path
            .as_ref()
            .and_then(|p| p.extension())
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("csv"));
        let path = if current_is_csv {
            self.path.clone()
        } else {
            rfd::FileDialog::new()
                .add_filter("CSV", &["csv"])
                .set_file_name("table.csv")
                .save_file()
        };
        let Some(path) = path else {
            return;
        };
        match self.save_to_inner(&path) {
            Ok(()) => cx.emit(TruthViewEvent::Toast(
                t(self.lang, "truth.saved").to_string(),
            )),
            Err(err) => cx.emit(TruthViewEvent::Toast(format!(
                "{}: {err}",
                t(self.lang, "truth.error")
            ))),
        }
        cx.notify();
    }

    fn export_text(&self, kind: ExportKind) -> Result<String, String> {
        match kind {
            ExportKind::PlainText => self.export_plain_text(),
            ExportKind::Latex => self.export_latex(),
            ExportKind::Hex => self.export_hex(),
            ExportKind::Csv => Ok(self.export_csv()),
            ExportKind::CsvCondensed => self.export_csv_condensed(),
            ExportKind::TestCase => Ok(self.export_test_case()),
        }
    }

    fn export_dialog(&mut self, kind: ExportKind, cx: &mut Context<Self>) {
        let text = match self.export_text(kind) {
            Ok(text) => text,
            Err(err) => {
                cx.emit(TruthViewEvent::Toast(format!(
                    "{}: {err}",
                    t(self.lang, "truth.error")
                )));
                return;
            }
        };
        let (filter, ext, default_name) = kind.dialog_info();
        let Some(path) = rfd::FileDialog::new()
            .add_filter(filter, &[ext])
            .set_file_name(default_name)
            .save_file()
        else {
            return;
        };
        match atomic_write(&path, &text) {
            Ok(()) => cx.emit(TruthViewEvent::Toast(
                t(self.lang, "truth.exported").to_string(),
            )),
            Err(err) => cx.emit(TruthViewEvent::Toast(format!(
                "{}: {err}",
                t(self.lang, "truth.error")
            ))),
        }
        cx.notify();
    }

    fn generate_behavior_test_action(&mut self, cx: &mut Context<Self>) {
        let text = self.export_test_case();
        cx.write_to_clipboard(gpui::ClipboardItem::new_string(text));
        cx.emit(TruthViewEvent::Toast(
            t(self.lang, "truth.testcase_copied").to_string(),
        ));
        cx.notify();
    }

    fn all_solutions_action(&mut self, cx: &mut Context<Self>) {
        if self.show_solutions {
            self.show_solutions = false;
            cx.notify();
            return;
        }
        match self.all_solutions() {
            Ok(lines) => {
                self.solutions = lines;
                self.show_solutions = true;
            }
            Err(err) => cx.emit(TruthViewEvent::Toast(format!(
                "{}: {err}",
                t(self.lang, "truth.error")
            ))),
        }
        cx.notify();
    }

    fn minimize_action(&mut self, cx: &mut Context<Self>) {
        match self.minimize_inner() {
            Ok(_) => cx.emit(TruthViewEvent::Toast(
                t(self.lang, "truth.minimized").to_string(),
            )),
            Err(err) => cx.emit(TruthViewEvent::Toast(format!(
                "{}: {err}",
                t(self.lang, "truth.error")
            ))),
        }
        cx.notify();
    }

    fn generate_circuit_action(&mut self, cx: &mut Context<Self>) {
        let table = self.to_truth_table();
        cx.emit(TruthViewEvent::CreateCircuit(Box::new(table)));
    }

    fn add_input_action(&mut self, cx: &mut Context<Self>) {
        self.add_input(cx);
    }

    fn remove_input_action(&mut self, cx: &mut Context<Self>) {
        if self.inputs.is_empty() {
            return;
        }
        let index = self
            .selected_input
            .unwrap_or(self.inputs.len() - 1)
            .min(self.inputs.len() - 1);
        self.remove_input(index, cx);
    }

    fn add_output_action(&mut self, cx: &mut Context<Self>) {
        self.add_output(cx);
    }

    fn remove_output_action(&mut self, cx: &mut Context<Self>) {
        if self.outputs.is_empty() {
            return;
        }
        let index = self.selected_output.min(self.outputs.len() - 1);
        self.remove_output(index, cx);
    }

    fn set_dont_cares_action(&mut self, to: BitValue, cx: &mut Context<Self>) {
        self.set_dont_cares(to, cx);
    }

    fn set_all_outputs_action(&mut self, value: BitValue, cx: &mut Context<Self>) {
        self.set_all_outputs(value, cx);
    }

    fn invert_outputs_action(&mut self, cx: &mut Context<Self>) {
        self.invert_outputs(cx);
    }

    fn toggle_karnaugh_inner(&mut self) -> bool {
        self.show_karnaugh = !self.show_karnaugh;
        self.show_karnaugh
    }

    fn toggle_karnaugh_action(&mut self, cx: &mut Context<Self>) {
        self.toggle_karnaugh_inner();
        cx.notify();
    }

    fn kmap_layout_ui(&self) -> KarnaughLayout {
        let mut layout = self.kmap_layout.clone();
        layout.check_size(self.inputs.len());
        KarnaughLayout::new(layout.order().to_vec(), layout.invert_flags())
    }

    fn kmap_invert_of(&self, var: usize) -> bool {
        let mut layout = self.kmap_layout.clone();
        layout.check_size(self.inputs.len());
        layout
            .index_of(var)
            .map(|pos| layout.get_invert(pos))
            .unwrap_or(false)
    }

    fn toggle_kmap_invert_inner(&mut self, var: usize) -> bool {
        let mut layout = self.kmap_layout.clone();
        layout.check_size(self.inputs.len());
        let Some(pos) = layout.index_of(var) else {
            return false;
        };
        layout.toggle_invert(pos);
        self.kmap_layout = layout;
        true
    }

    fn kmap_cell_click_inner(&mut self, row: usize, output: usize) -> bool {
        if row >= self.rows.len() || output >= self.outputs.len() {
            return false;
        }
        let before = self.snapshot();
        self.rows[row].outputs[output] = self.rows[row].outputs[output].next();
        self.selected_row = Some(row);
        self.selected_cell = Some((row, output));
        self.selected_output = output;
        self.record_before(before);
        true
    }

    fn kmap_var_click_inner(&mut self, var: usize, invert: bool, double: bool) -> bool {
        if var >= self.inputs.len() {
            return false;
        }
        if self.suppress_kmap_click {
            self.suppress_kmap_click = false;
            self.drag_kmap_var = None;
            return true;
        }
        self.drag_kmap_var = None;
        if double {
            return self.toggle_kmap_invert_inner(var);
        }
        match self.selected_kmap_var {
            Some(prev) if prev == var => self.toggle_kmap_invert_inner(var),
            Some(prev) => {
                let prev_invert = self.kmap_invert_of(prev);
                let mut layout = self.kmap_layout.clone();
                layout.check_size(self.inputs.len());
                let changed = layout.swap_by_drag_and_drop(
                    VarState::new(prev, prev_invert),
                    VarState::new(var, invert),
                );
                if changed {
                    self.kmap_layout = layout;
                }
                self.selected_kmap_var = None;
                changed
            }
            None => {
                self.selected_kmap_var = Some(var);
                true
            }
        }
    }

    fn kmap_var_drag_start_inner(&mut self, var: usize, invert: bool) -> bool {
        if var >= self.inputs.len() {
            return false;
        }
        self.drag_kmap_var = Some((var, invert));
        self.suppress_kmap_click = false;
        true
    }

    fn kmap_var_swap_inner(
        &mut self,
        from_var: usize,
        from_invert: bool,
        to_var: usize,
        to_invert: bool,
    ) -> bool {
        if from_var >= self.inputs.len() || to_var >= self.inputs.len() {
            return false;
        }
        let mut layout = self.kmap_layout.clone();
        layout.check_size(self.inputs.len());
        let changed = layout.swap_by_drag_and_drop(
            VarState::new(from_var, from_invert),
            VarState::new(to_var, to_invert),
        );
        if changed {
            self.kmap_layout = layout;
        }
        self.drag_kmap_var = None;
        self.selected_kmap_var = None;
        self.suppress_kmap_click = true;
        changed
    }

    fn kmap_var_cancel_inner(&mut self) -> bool {
        self.drag_kmap_var.take().is_some()
    }

    fn kmap_covers_for(&self) -> Vec<Vec<KarnaughCover>> {
        if !self.show_karnaugh
            || self.inputs.len() < 2
            || self.inputs.len() > 6
            || self.outputs.is_empty()
        {
            return Vec::new();
        }
        let output = self.selected_output.min(self.outputs.len() - 1);
        let table = self.to_truth_table();
        let Ok(expr) = table.minimize_result(output) else {
            return Vec::new();
        };
        let mut layout = self.kmap_layout.clone();
        layout.check_size(self.inputs.len());
        let Ok(maps) = KarnaughMap::new_multi(&self.inputs, &expr, &layout) else {
            return Vec::new();
        };
        maps.iter()
            .map(|map| {
                map.covers()
                    .iter()
                    .filter(|cover| cover.cell_count() > 0)
                    .map(|cover| {
                        let pos = cover.pos();
                        KarnaughCover {
                            cells: cover.cells().to_vec(),
                            pos: (pos.row, pos.col, pos.width, pos.height),
                            inset: cover.inset(),
                            color_index: cover.color_index(),
                            disconnected: cover.is_disconnected(),
                            only_edges: cover.only_edges(),
                            vertical_divided: cover.is_vertical_divided(),
                        }
                    })
                    .collect()
            })
            .collect()
    }

    fn cycle_selected_cell_action(&mut self, cx: &mut Context<Self>) {
        if let Some((row, output)) = self.selected_cell {
            self.cycle_cell_right_inner(row, output);
            cx.notify();
        }
    }
}

fn bit_to_u8(bit: BitValue) -> u8 {
    match bit {
        BitValue::Zero => 0,
        BitValue::One => 1,
        BitValue::DontCare => 2,
    }
}

fn u8_to_bit(value: u8) -> BitValue {
    match value {
        0 => BitValue::Zero,
        1 => BitValue::One,
        _ => BitValue::DontCare,
    }
}

fn toggle_left(bit: BitValue) -> BitValue {
    match bit {
        BitValue::Zero => BitValue::One,
        BitValue::One => BitValue::Zero,
        BitValue::DontCare => BitValue::Zero,
    }
}

fn cycle_right(bit: BitValue) -> BitValue {
    match bit {
        BitValue::Zero => BitValue::DontCare,
        BitValue::DontCare => BitValue::One,
        BitValue::One => BitValue::Zero,
    }
}

fn default_rows(inputs: usize, outputs: usize) -> Vec<TruthRow> {
    let row_count = 1usize << inputs;
    (0..row_count)
        .map(|row| {
            let input_bits = (0..inputs)
                .map(|column| {
                    let shift = inputs - 1 - column;
                    BitValue::from_bool((row >> shift) & 1 == 1)
                })
                .collect();
            TruthRow::new(input_bits, vec![BitValue::Zero; outputs])
        })
        .collect()
}

fn action_button(
    theme: &Theme,
    id: &'static str,
    label: impl Into<gpui::SharedString>,
    variant: ButtonVariant,
    cx: &mut Context<TruthView>,
    action: impl Fn(&mut TruthView, &mut Context<TruthView>) + 'static,
) -> gpui::Stateful<Div> {
    action_button_state(theme, id, label, variant, ControlState::new(), cx, action)
}

fn action_button_state(
    theme: &Theme,
    id: &'static str,
    label: impl Into<gpui::SharedString>,
    variant: ButtonVariant,
    state: ControlState,
    cx: &mut Context<TruthView>,
    action: impl Fn(&mut TruthView, &mut Context<TruthView>) + 'static,
) -> gpui::Stateful<Div> {
    let button = widgets::button(theme, id, label, variant, ButtonSize::Sm, state, None);
    if state.disabled {
        button
    } else {
        button.on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| action(this, cx)))
    }
}

impl Render for TruthView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = Theme::of(cx).clone();
        let (overlay_w, overlay_h) = skin::fit_overlay_size(
            window,
            theme.layout.palette_width * TRUTH_WIDTH_SCALE,
            theme.layout.row * TRUTH_HEIGHT_ROWS,
        );
        let tokens = &theme.tokens;
        let lang = self.lang;

        let close = widgets::button(
            &theme,
            "truth-close",
            t(lang, "view.close"),
            ButtonVariant::Ghost,
            ButtonSize::Sm,
            ControlState::new(),
            None,
        )
        .on_click(cx.listener(|_, _: &ClickEvent, _window, cx| {
            cx.emit(TruthViewEvent::Close);
        }));
        let subtitle = format!(
            "{} \u{00d7} {} \u{00b7} {} {}",
            self.inputs.len(),
            self.outputs.len(),
            self.rows.len(),
            t(lang, "truth.rows")
        );
        let header = div()
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .gap(px(space::S3))
            .h(px(theme.layout.toolbar))
            .px(px(space::S3))
            .bg(tokens.surface)
            .border_b_1()
            .border_color(tokens.line)
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(space::S2))
                    .child(
                        div()
                            .text_size(px(theme.sizes.sm))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(tokens.ink)
                            .child(t(lang, "truth.title")),
                    )
                    .child(
                        div()
                            .font_family(theme.fonts.mono.clone())
                            .text_size(px(theme.sizes.xs))
                            .text_color(tokens.ink3)
                            .child(subtitle),
                    ),
            )
            .child(close);

        let karnaugh_variant = if self.show_karnaugh {
            ButtonVariant::Primary
        } else {
            ButtonVariant::Secondary
        };
        let no_outputs = self.outputs.is_empty();
        let no_rows = self.rows.is_empty();
        let toolbar = div()
            .flex()
            .flex_row()
            .flex_wrap()
            .items_center()
            .gap(px(space::S1))
            .px(px(space::S3))
            .py(px(space::S1))
            .bg(tokens.surface)
            .border_b_1()
            .border_color(tokens.line)
            .child(action_button(
                &theme,
                "truth-new",
                t(lang, "truth.new"),
                ButtonVariant::Secondary,
                cx,
                |view, cx| view.new_document(cx),
            ))
            .child(action_button(
                &theme,
                "truth-open",
                t(lang, "truth.open"),
                ButtonVariant::Secondary,
                cx,
                |view, cx| view.open_dialog(cx),
            ))
            .child(action_button(
                &theme,
                "truth-save",
                t(lang, "truth.save"),
                ButtonVariant::Primary,
                cx,
                |view, cx| view.save_dialog(cx),
            ))
            .child(action_button(
                &theme,
                "truth-save-csv",
                t(lang, "truth.save_csv"),
                ButtonVariant::Secondary,
                cx,
                |view, cx| view.save_csv_dialog(cx),
            ))
            .child(action_button_state(
                &theme,
                "truth-undo",
                t(lang, "menu.undo"),
                ButtonVariant::Secondary,
                ControlState::new().with_disabled(!self.can_undo()),
                cx,
                |view, cx| view.undo(cx),
            ))
            .child(action_button_state(
                &theme,
                "truth-redo",
                t(lang, "menu.redo"),
                ButtonVariant::Secondary,
                ControlState::new().with_disabled(!self.can_redo()),
                cx,
                |view, cx| view.redo(cx),
            ))
            .child(action_button(
                &theme,
                "truth-add-input",
                t(lang, "truth.add_input"),
                ButtonVariant::Secondary,
                cx,
                |view, cx| view.add_input_action(cx),
            ))
            .child(action_button_state(
                &theme,
                "truth-remove-input",
                t(lang, "truth.remove_input"),
                ButtonVariant::Secondary,
                ControlState::new().with_disabled(self.inputs.is_empty()),
                cx,
                |view, cx| view.remove_input_action(cx),
            ))
            .child(action_button(
                &theme,
                "truth-add-output",
                t(lang, "truth.add_output"),
                ButtonVariant::Secondary,
                cx,
                |view, cx| view.add_output_action(cx),
            ))
            .child(action_button_state(
                &theme,
                "truth-remove-output",
                t(lang, "truth.remove_output"),
                ButtonVariant::Secondary,
                ControlState::new().with_disabled(no_outputs),
                cx,
                |view, cx| view.remove_output_action(cx),
            ))
            .child(action_button_state(
                &theme,
                "truth-minimize",
                t(lang, "truth.minimize"),
                ButtonVariant::Secondary,
                ControlState::new().with_disabled(no_outputs),
                cx,
                |view, cx| view.minimize_action(cx),
            ))
            .child(action_button_state(
                &theme,
                "truth-generate",
                t(lang, "truth.generate"),
                ButtonVariant::Secondary,
                ControlState::new().with_disabled(no_outputs),
                cx,
                |view, cx| view.generate_circuit_action(cx),
            ))
            .child(action_button(
                &theme,
                "truth-kmap",
                t(lang, "truth.kmap"),
                karnaugh_variant,
                cx,
                |view, cx| view.toggle_karnaugh_action(cx),
            ))
            .child(action_button(
                &theme,
                "truth-cycle",
                "0\u{2192}X\u{2192}1",
                ButtonVariant::Secondary,
                cx,
                |view, cx| view.cycle_selected_cell_action(cx),
            ));

        let export_disabled = ControlState::new().with_disabled(no_outputs);
        let batch_disabled = ControlState::new().with_disabled(no_outputs || no_rows);
        let toolbar2 = div()
            .flex()
            .flex_row()
            .flex_wrap()
            .items_center()
            .gap(px(space::S1))
            .px(px(space::S3))
            .py(px(space::S1))
            .bg(tokens.surface)
            .border_b_1()
            .border_color(tokens.line)
            .child(
                div()
                    .text_size(px(theme.sizes.xs))
                    .text_color(tokens.ink3)
                    .child(t(lang, "view.export")),
            )
            .child(action_button_state(
                &theme,
                "truth-export-plain",
                t(lang, "truth.export_plain"),
                ButtonVariant::Secondary,
                export_disabled,
                cx,
                |view, cx| view.export_dialog(ExportKind::PlainText, cx),
            ))
            .child(action_button_state(
                &theme,
                "truth-export-latex",
                t(lang, "truth.export_latex"),
                ButtonVariant::Secondary,
                export_disabled,
                cx,
                |view, cx| view.export_dialog(ExportKind::Latex, cx),
            ))
            .child(action_button_state(
                &theme,
                "truth-export-hex",
                t(lang, "truth.export_hex"),
                ButtonVariant::Secondary,
                export_disabled,
                cx,
                |view, cx| view.export_dialog(ExportKind::Hex, cx),
            ))
            .child(action_button(
                &theme,
                "truth-export-csv",
                t(lang, "truth.export_csv"),
                ButtonVariant::Secondary,
                cx,
                |view, cx| view.export_dialog(ExportKind::Csv, cx),
            ))
            .child(action_button_state(
                &theme,
                "truth-export-condensed",
                t(lang, "truth.export_csv_condensed"),
                ButtonVariant::Secondary,
                export_disabled,
                cx,
                |view, cx| view.export_dialog(ExportKind::CsvCondensed, cx),
            ))
            .child(action_button(
                &theme,
                "truth-export-testcase",
                t(lang, "truth.export_test_case"),
                ButtonVariant::Secondary,
                cx,
                |view, cx| view.export_dialog(ExportKind::TestCase, cx),
            ))
            .child(action_button(
                &theme,
                "truth-behavior-test",
                t(lang, "truth.test_case"),
                ButtonVariant::Secondary,
                cx,
                |view, cx| view.generate_behavior_test_action(cx),
            ))
            .child(action_button_state(
                &theme,
                "truth-all-solutions",
                t(lang, "truth.all_solutions"),
                if self.show_solutions {
                    ButtonVariant::Primary
                } else {
                    ButtonVariant::Secondary
                },
                export_disabled,
                cx,
                |view, cx| view.all_solutions_action(cx),
            ))
            .child(action_button_state(
                &theme,
                "truth-transitions",
                t(lang, "truth.transitions"),
                if self.show_transitions {
                    ButtonVariant::Primary
                } else {
                    ButtonVariant::Secondary
                },
                export_disabled,
                cx,
                |view, cx| view.transitions_action(cx),
            ))
            .child(action_button_state(
                &theme,
                "truth-x-to-0",
                t(lang, "truth.set_x0"),
                ButtonVariant::Secondary,
                batch_disabled,
                cx,
                |view, cx| view.set_dont_cares_action(BitValue::Zero, cx),
            ))
            .child(action_button_state(
                &theme,
                "truth-x-to-1",
                t(lang, "truth.set_x1"),
                ButtonVariant::Secondary,
                batch_disabled,
                cx,
                |view, cx| view.set_dont_cares_action(BitValue::One, cx),
            ))
            .child(action_button_state(
                &theme,
                "truth-all-0",
                t(lang, "truth.all_0"),
                ButtonVariant::Secondary,
                batch_disabled,
                cx,
                |view, cx| view.set_all_outputs_action(BitValue::Zero, cx),
            ))
            .child(action_button_state(
                &theme,
                "truth-all-1",
                t(lang, "truth.all_1"),
                ButtonVariant::Secondary,
                batch_disabled,
                cx,
                |view, cx| view.set_all_outputs_action(BitValue::One, cx),
            ))
            .child(action_button_state(
                &theme,
                "truth-all-x",
                t(lang, "truth.all_x"),
                ButtonVariant::Secondary,
                batch_disabled,
                cx,
                |view, cx| view.set_all_outputs_action(BitValue::DontCare, cx),
            ))
            .child(action_button_state(
                &theme,
                "truth-invert",
                t(lang, "truth.invert"),
                ButtonVariant::Secondary,
                batch_disabled,
                cx,
                |view, cx| view.invert_outputs_action(cx),
            ));

        let mut labels = TruthTableLabels::from_lang(lang);
        labels.empty = t(lang, "view.empty").to_owned();
        labels.truth_table = t(lang, "truth.title").to_owned();
        labels.karnaugh = t(lang, "truth.kmap").to_owned();
        labels.inputs = t(lang, "truth.inputs").to_owned();
        labels.outputs = t(lang, "truth.outputs").to_owned();
        labels.output = t(lang, "truth.outputs").to_owned();
        labels.fixed = t(lang, "kmap.fixed").to_owned();
        labels.kmap_hint = t(lang, "kmap.hint").to_owned();
        let props = TruthTableProps {
            id: "truth-view".to_owned(),
            inputs: self.inputs.clone(),
            outputs: self.outputs.clone(),
            rows: self.rows.clone(),
            selected_row: self.selected_row,
            selected_input: self.selected_input,
            selected_cell: self.selected_cell,
            selected_output: self.selected_output,
            show_karnaugh: self.show_karnaugh,
            labels,
        };
        let kmap = KarnaughProps {
            layout: self.kmap_layout_ui(),
            covers: self.kmap_covers_for(),
            selected_var: self.selected_kmap_var,
            drag_var: self.drag_kmap_var,
        };
        let this_input = cx.entity();
        let this_row = cx.entity();
        let this_cell = cx.entity();
        let this_output = cx.entity();
        let this_kmap_cell = cx.entity();
        let this_kmap_var_click = cx.entity();
        let this_kmap_var_drag = cx.entity();
        let this_kmap_var_swap = cx.entity();
        let this_kmap_var_cancel = cx.entity();
        let handlers = TruthTableHandlers {
            on_input: Some(Rc::new(move |event: &InputClicked, _window, cx| {
                let index = event.index;
                this_input.update(cx, |view, cx| view.on_input_click(index, cx));
            })),
            on_row: Some(Rc::new(move |event: &RowClicked, _window, cx| {
                let index = event.index;
                this_row.update(cx, |view, cx| view.on_row_click(index, cx));
            })),
            on_cell: Some(Rc::new(move |event: &CellClicked, _window, cx| {
                let row = event.row;
                let output = event.output;
                this_cell.update(cx, |view, cx| view.on_cell_click(row, output, cx));
            })),
            on_output: Some(Rc::new(move |event: &OutputSelected, _window, cx| {
                let index = event.index;
                this_output.update(cx, |view, cx| view.on_output_selected(index, cx));
            })),
            on_kmap_cell: Some(Rc::new(move |event: &KmapCellClicked, _window, cx| {
                let row = event.row;
                let output = event.output;
                this_kmap_cell.update(cx, |view, cx| view.on_kmap_cell_click(row, output, cx));
            })),
            on_kmap_var_click: Some(Rc::new(move |event: &KmapVarClicked, _window, cx| {
                let var = event.var;
                let invert = event.invert;
                let double = event.double;
                this_kmap_var_click.update(cx, |view, cx| {
                    view.on_kmap_var_click(var, invert, double, cx);
                });
            })),
            on_kmap_var_drag_start: Some(Rc::new(move |event: &KmapVarDragStart, _window, cx| {
                let var = event.var;
                let invert = event.invert;
                this_kmap_var_drag.update(cx, |view, cx| {
                    view.on_kmap_var_drag_start(var, invert, cx);
                });
            })),
            on_kmap_var_swap: Some(Rc::new(move |event: &KmapVarSwap, _window, cx| {
                let from_var = event.from_var;
                let from_invert = event.from_invert;
                let to_var = event.to_var;
                let to_invert = event.to_invert;
                this_kmap_var_swap.update(cx, |view, cx| {
                    view.on_kmap_var_swap(from_var, from_invert, to_var, to_invert, cx);
                });
            })),
            on_kmap_var_cancel: Some(Rc::new(move |_event: &KmapVarDragCancel, _window, cx| {
                this_kmap_var_cancel.update(cx, |view, cx| view.on_kmap_var_cancel(cx));
            })),
        };

        let this_new = cx.entity();
        let this_reorder_in = cx.entity();
        let this_reorder_out = cx.entity();
        let this_delete_in = cx.entity();
        let this_delete_out = cx.entity();
        let action_handlers = TruthTableActionHandlers {
            on_new_table: Some(Rc::new(move |event: &NewTableRequested, _window, cx| {
                let kind = event.kind;
                this_new.update(cx, |view, cx| view.on_new_table(kind, cx));
            })),
            on_reorder_inputs: Some(Rc::new(
                move |event: &ReorderInputsRequested, _window, cx| {
                    let order = event.order.clone();
                    this_reorder_in.update(cx, |view, cx| view.on_reorder_inputs(&order, cx));
                },
            )),
            on_reorder_outputs: Some(Rc::new(
                move |event: &ReorderOutputsRequested, _window, cx| {
                    let order = event.order.clone();
                    this_reorder_out.update(cx, |view, cx| view.on_reorder_outputs(&order, cx));
                },
            )),
            on_delete_input: Some(Rc::new(move |event: &DeleteInputRequested, _window, cx| {
                let index = event.index;
                this_delete_in.update(cx, |view, cx| view.on_delete_input(index, cx));
            })),
            on_delete_output: Some(Rc::new(
                move |event: &DeleteOutputRequested, _window, cx| {
                    let index = event.index;
                    this_delete_out.update(cx, |view, cx| view.on_delete_output(index, cx));
                },
            )),
        };
        let actions = TruthTableActions {
            show_new_buttons: true,
            reorder_inputs: true,
            reorder_outputs: true,
        };

        let bounds = Rc::new(RefCell::new(TableBounds::default()));
        let bounds_pre = bounds.clone();
        let probe = canvas(
            move |b: Bounds<Pixels>, _window, _cx| {
                *bounds_pre.borrow_mut() = TableBounds {
                    origin_x: b.origin.x.as_f32(),
                    origin_y: b.origin.y.as_f32(),
                    width: b.size.width.as_f32(),
                    height: b.size.height.as_f32(),
                };
            },
            |_bounds, _data, _window, _cx| {},
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full();
        let metrics = TableMetrics::from_theme(&theme);
        let bounds_click = bounds.clone();
        let table = div()
            .relative()
            .flex_1()
            .min_h(px(0.))
            .child(probe)
            .child(
                div()
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full()
                    .child(render_with_actions(
                        &theme,
                        &props,
                        handlers,
                        &self.scroll,
                        &kmap,
                        actions,
                        action_handlers,
                    )),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, event: &MouseDownEvent, _window, cx| {
                    let b = *bounds_click.borrow();
                    this.on_right_click(event.position, b, metrics, cx);
                }),
            );

        let solutions_panel = if self.show_solutions && !self.solutions.is_empty() {
            let mut list = div()
                .id("truth-solutions-list")
                .flex()
                .flex_col()
                .flex_1()
                .min_h(px(0.))
                .overflow_y_scroll()
                .px(px(space::S3))
                .pb(px(space::S1));
            for line in &self.solutions {
                list = list.child(
                    div()
                        .font_family(theme.fonts.mono.clone())
                        .text_size(px(theme.sizes.xs))
                        .text_color(tokens.ink)
                        .child(line.clone()),
                );
            }
            let close_solutions = widgets::button(
                &theme,
                "truth-solutions-close",
                t(lang, "view.close"),
                ButtonVariant::Ghost,
                ButtonSize::Sm,
                ControlState::new(),
                None,
            )
            .on_click(cx.listener(|this, _: &ClickEvent, _window, cx| {
                this.show_solutions = false;
                cx.notify();
            }));
            Some(
                div()
                    .flex()
                    .flex_col()
                    .max_h(px(theme.layout.row * SOLUTIONS_HEIGHT_ROWS))
                    .bg(tokens.surface)
                    .border_t_1()
                    .border_color(tokens.line)
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .justify_between()
                            .px(px(space::S3))
                            .py(px(space::S1))
                            .child(
                                div()
                                    .text_size(px(theme.sizes.xs))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(tokens.ink)
                                    .child(t(lang, "truth.solutions")),
                            )
                            .child(close_solutions),
                    )
                    .child(list),
            )
        } else {
            None
        };

        let transitions_panel = if self.show_transitions {
            let close_transitions = widgets::button(
                &theme,
                "truth-transitions-close",
                t(lang, "view.close"),
                ButtonVariant::Ghost,
                ButtonSize::Sm,
                ControlState::new(),
                None,
            )
            .on_click(cx.listener(|this, _: &ClickEvent, _window, cx| {
                this.show_transitions = false;
                cx.notify();
            }));
            let copy_transitions = widgets::button(
                &theme,
                "truth-transitions-copy",
                t(lang, "view.copy"),
                ButtonVariant::Secondary,
                ButtonSize::Sm,
                ControlState::new(),
                None,
            )
            .on_click(cx.listener(|this, _: &ClickEvent, _window, cx| {
                this.copy_transitions_action(cx);
            }));
            let mut body = div()
                .id("truth-transitions-list")
                .flex()
                .flex_col()
                .flex_1()
                .min_h(px(0.))
                .overflow_y_scroll()
                .px(px(space::S3))
                .pb(px(space::S1));
            match &self.transitions {
                Some(Ok(rows)) if rows.is_empty() => {
                    body = body.child(
                        div()
                            .text_size(px(theme.sizes.xs))
                            .text_color(tokens.ink3)
                            .child(t(lang, "truth.transitions_none")),
                    );
                }
                Some(Ok(rows)) => {
                    let headers = self.transition_headers();
                    let mut header = div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(space::S2))
                        .py(px(space::S1))
                        .border_b_1()
                        .border_color(tokens.line);
                    for name in &headers {
                        header = header.child(
                            div()
                                .w(px(theme.layout.row * 2.0))
                                .text_size(px(theme.sizes.xs))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(tokens.ink2)
                                .child(name.clone()),
                        );
                    }
                    body = body.child(header);
                    for (index, row) in rows.iter().enumerate() {
                        let mut line = div()
                            .id(format!("truth-transition-row-{index}"))
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(space::S2))
                            .py(px(space::S0))
                            .border_b_1()
                            .border_color(tokens.line);
                        for cell in row {
                            line = line.child(
                                div()
                                    .w(px(theme.layout.row * 2.0))
                                    .font_family(theme.fonts.mono.clone())
                                    .text_size(px(theme.sizes.xs))
                                    .text_color(tokens.ink)
                                    .child(cell.clone()),
                            );
                        }
                        body = body.child(line);
                    }
                }
                Some(Err(err)) => {
                    body = body.child(
                        div()
                            .py(px(space::S1))
                            .text_size(px(theme.sizes.xs))
                            .text_color(tokens.err)
                            .child(err.clone()),
                    );
                }
                None => {}
            }
            Some(
                div()
                    .flex()
                    .flex_col()
                    .max_h(px(theme.layout.row * TRANSITIONS_HEIGHT_ROWS))
                    .bg(tokens.surface)
                    .border_t_1()
                    .border_color(tokens.line)
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .justify_between()
                            .px(px(space::S3))
                            .py(px(space::S1))
                            .child(
                                div()
                                    .text_size(px(theme.sizes.xs))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(tokens.ink)
                                    .child(t(lang, "truth.transitions")),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_row()
                                    .items_center()
                                    .gap(px(space::S1))
                                    .child(copy_transitions)
                                    .child(close_transitions),
                            ),
                    )
                    .child(body),
            )
        } else {
            None
        };

        let expression_text = if self.expression.is_empty() {
            t(lang, "view.empty").to_owned()
        } else {
            self.expression.clone()
        };
        let expression_color = if self.expression.is_empty() {
            tokens.ink3
        } else {
            tokens.ink
        };
        let expression_bar = div()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(space::S2))
            .px(px(space::S3))
            .py(px(space::S1))
            .bg(tokens.surface)
            .border_t_1()
            .border_color(tokens.line)
            .child(
                div()
                    .text_size(px(theme.sizes.xs))
                    .text_color(tokens.ink3)
                    .child(t(lang, "truth.expression")),
            )
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.))
                    .font_family(theme.fonts.mono.clone())
                    .text_size(px(theme.sizes.sm))
                    .text_color(expression_color)
                    .truncate()
                    .child(expression_text),
            );

        let mut root = skin::glass_overlay(&theme)
            .flex()
            .flex_col()
            .w(px(overlay_w))
            .h(px(overlay_h))
            .overflow_hidden();
        if let Some(handle) = &self.focus_handle {
            root = root.track_focus(handle);
        }
        root = root
            .on_key_down(cx.listener(Self::on_key_down))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _: &MouseDownEvent, window, cx| {
                    if let Some(handle) = &this.focus_handle {
                        window.focus(handle, cx);
                    }
                }),
            )
            .child(header)
            .child(toolbar)
            .child(toolbar2)
            .child(table);
        if let Some(panel) = solutions_panel {
            root = root.child(panel);
        }
        if let Some(panel) = transitions_panel {
            root = root.child(panel);
        }
        root.child(expression_bar)
    }
}

fn temp_sibling_path(target: &Path) -> PathBuf {
    static SEQ: AtomicU64 = AtomicU64::new(0);
    let mut name = target
        .file_name()
        .map(|n| n.to_os_string())
        .unwrap_or_default();
    let seq = SEQ.fetch_add(1, Ordering::Relaxed);
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    name.push(format!(".tmp.{}-{seq}-{stamp}", std::process::id()));
    match target.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent.join(&name),
        _ => PathBuf::from(&name),
    }
}

fn atomic_write(path: &Path, text: &str) -> Result<(), String> {
    if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("failed to create directory {}: {e}", parent.display()))?;
    }
    let tmp = temp_sibling_path(path);
    std::fs::write(&tmp, text.as_bytes())
        .map_err(|e| format!("failed to write {}: {e}", tmp.display()))?;
    if let Err(first_err) = std::fs::rename(&tmp, path) {
        let mut last_err = first_err;
        let mut moved = false;
        for _ in 0..8 {
            if path.exists() {
                let _ = std::fs::remove_file(path);
            }
            match std::fs::rename(&tmp, path) {
                Ok(()) => {
                    moved = true;
                    break;
                }
                Err(e) => {
                    last_err = e;
                    std::thread::yield_now();
                }
            }
        }
        if !moved {
            let _ = std::fs::remove_file(&tmp);
            return Err(format!(
                "failed to move {} to {}: {last_err}",
                tmp.display(),
                path.display()
            ));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    struct TempDirGuard(PathBuf);

    impl TempDirGuard {
        fn new(tag: &str) -> Self {
            let stamp = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0);
            let dir = std::env::temp_dir().join(format!(
                "digital-rs-truth-{tag}-{}-{stamp}",
                std::process::id()
            ));
            std::fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }
    }

    impl Drop for TempDirGuard {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn default_table_structure() {
        let view = TruthView::new_inner(Language::En);
        assert_eq!(view.inputs(), vec!["A".to_string(), "B".to_string()]);
        assert_eq!(view.outputs(), vec!["Y".to_string()]);
        let rows = view.rows();
        assert_eq!(rows.len(), 4);
        assert_eq!(rows[0].inputs, vec![BitValue::Zero, BitValue::Zero]);
        assert_eq!(rows[1].inputs, vec![BitValue::Zero, BitValue::One]);
        assert_eq!(rows[2].inputs, vec![BitValue::One, BitValue::Zero]);
        assert_eq!(rows[3].inputs, vec![BitValue::One, BitValue::One]);
        for row in &rows {
            assert_eq!(row.outputs, vec![BitValue::Zero]);
        }
        assert!(!view.is_dirty());
        assert!(view.path().is_none());
    }

    #[test]
    fn cell_toggle_left_and_cycle_right() {
        let mut view = TruthView::new_inner(Language::En);
        assert!(view.select_cell_inner(1, 0));
        assert_eq!(view.selected_row, Some(1));
        assert_eq!(view.selected_cell, Some((1, 0)));

        assert!(view.toggle_cell_left_inner(1, 0));
        assert_eq!(view.rows[1].outputs[0], BitValue::One);
        assert!(view.toggle_cell_left_inner(1, 0));
        assert_eq!(view.rows[1].outputs[0], BitValue::Zero);

        assert!(view.cycle_cell_right_inner(1, 0));
        assert_eq!(view.rows[1].outputs[0], BitValue::DontCare);
        assert!(view.cycle_cell_right_inner(1, 0));
        assert_eq!(view.rows[1].outputs[0], BitValue::One);
        assert!(view.cycle_cell_right_inner(1, 0));
        assert_eq!(view.rows[1].outputs[0], BitValue::Zero);

        assert!(view.toggle_cell_left_inner(1, 0));
        assert_eq!(view.rows[1].outputs[0], BitValue::One);
        view.rows[1].outputs[0] = BitValue::DontCare;
        assert!(view.toggle_cell_left_inner(1, 0));
        assert_eq!(view.rows[1].outputs[0], BitValue::Zero);

        assert!(!view.toggle_cell_left_inner(99, 0));
        assert!(!view.cycle_cell_right_inner(0, 99));
        assert!(!view.is_dirty());
    }

    #[test]
    fn minimize_produces_non_empty_expression() {
        let mut view = TruthView::new_inner(Language::En);
        // Y = A || B
        view.rows[0].outputs[0] = BitValue::Zero;
        view.rows[1].outputs[0] = BitValue::One;
        view.rows[2].outputs[0] = BitValue::One;
        view.rows[3].outputs[0] = BitValue::One;
        let line = view.minimize_inner().unwrap();
        assert!(!line.is_empty());
        assert!(line.starts_with("Y = "));
        assert!(line.contains('A'));
        assert!(line.contains('B'));
        assert_eq!(view.expression, line);

        // All zero -> constant false.
        for row in &mut view.rows {
            row.outputs[0] = BitValue::Zero;
        }
        let line = view.minimize_inner().unwrap();
        assert_eq!(line, "Y = false");

        // All one -> constant true.
        for row in &mut view.rows {
            row.outputs[0] = BitValue::One;
        }
        let line = view.minimize_inner().unwrap();
        assert_eq!(line, "Y = true");
    }

    #[test]
    fn add_input_and_output_update_shape() {
        let mut view = TruthView::new_inner(Language::En);
        view.add_input_inner().unwrap();
        assert_eq!(view.inputs(), vec!["A", "B", "C"]);
        assert_eq!(view.rows.len(), 8);
        assert_eq!(
            view.rows[0].inputs,
            vec![BitValue::Zero, BitValue::Zero, BitValue::Zero]
        );
        assert_eq!(
            view.rows[1].inputs,
            vec![BitValue::Zero, BitValue::Zero, BitValue::One]
        );
        assert_eq!(
            view.rows[7].inputs,
            vec![BitValue::One, BitValue::One, BitValue::One]
        );

        view.add_output_inner().unwrap();
        assert_eq!(view.outputs(), vec!["Y", "X"]);
        assert!(view.rows.iter().all(|row| row.outputs.len() == 2));

        view.add_input_inner().unwrap();
        assert_eq!(view.inputs.len(), 4);
        assert_eq!(view.rows.len(), 16);
        while view.inputs.len() < MAX_INPUTS {
            view.add_input_inner().unwrap();
        }
        assert_eq!(view.rows.len(), 1 << MAX_INPUTS);
        assert!(view.add_input_inner().is_err());
        assert_eq!(view.inputs.len(), MAX_INPUTS);
    }

    #[test]
    fn truth_table_roundtrip() {
        let mut view = TruthView::new_inner(Language::En);
        view.rows[1].outputs[0] = BitValue::One;
        view.rows[2].outputs[0] = BitValue::DontCare;
        view.rows[3].outputs[0] = BitValue::One;
        view.add_output_inner().unwrap();
        view.rows[0].outputs[1] = BitValue::One;

        let table = view.to_truth_table();
        assert_eq!(
            table.vars().to_vec(),
            vec!["A".to_string(), "B".to_string()]
        );
        assert_eq!(
            table.get_result_names(),
            vec!["Y".to_string(), "X".to_string()]
        );
        assert_eq!(table.get_value(1, 2), 1);
        assert_eq!(table.get_value(2, 2), 2);
        assert_eq!(table.get_value(0, 3), 1);

        let xml = table.to_xml();
        let parsed = TruthTable::from_xml(&xml).unwrap();
        let restored = TruthView::from_table_inner(&parsed, Language::En);
        assert_eq!(restored.inputs(), view.inputs());
        assert_eq!(restored.outputs(), view.outputs());
        assert_eq!(restored.rows(), view.rows());
    }

    #[test]
    fn save_and_open_tru_roundtrip() {
        let dir = TempDirGuard::new("tru");
        let path = dir.0.join("table.tru");
        let mut view = TruthView::new_inner(Language::En);
        view.rows[3].outputs[0] = BitValue::One;
        view.save_to_inner(&path).unwrap();
        assert!(!view.is_dirty());
        assert_eq!(view.path(), Some(path.as_path()));
        assert!(path.exists());

        let mut reopened = TruthView::new_inner(Language::En);
        reopened.open_path_inner(&path).unwrap();
        assert_eq!(reopened.path(), Some(path.as_path()));
        assert!(!reopened.is_dirty());
        assert_eq!(reopened.inputs(), view.inputs());
        assert_eq!(reopened.outputs(), view.outputs());
        assert_eq!(reopened.rows(), view.rows());
    }

    #[test]
    fn right_click_maps_to_output_cell() {
        let view = TruthView::new_inner(Language::En);
        let theme = Theme::from_id(digital_ui::ThemeId::ClearLight);
        let metrics = TableMetrics::from_theme(&theme);
        let bounds = TableBounds {
            origin_x: 100.0,
            origin_y: 50.0,
            width: 800.0,
            height: 600.0,
        };
        let rows_top = bounds.origin_y
            + metrics.toolbar
            + metrics.pad
            + metrics.border
            + metrics.panel_header
            + metrics.row;
        let table_left = bounds.origin_x + metrics.pad + metrics.border;
        // First output column (after two input columns), second row.
        let x = table_left + metrics.row_pad + 2.5 * metrics.col_w;
        let y = rows_top + 1.5 * metrics.row;
        let pos = Point::new(px(x), px(y));
        assert_eq!(view.cell_at(pos, bounds, metrics), Some((1, 0)));
        // Input columns are not editable cells.
        let input_x = table_left + metrics.row_pad + 0.5 * metrics.col_w;
        assert_eq!(
            view.cell_at(Point::new(px(input_x), px(y)), bounds, metrics),
            None
        );
        // Header area is not a cell.
        assert_eq!(
            view.cell_at(
                Point::new(px(x), px(bounds.origin_y + 5.0)),
                bounds,
                metrics
            ),
            None
        );
    }

    #[test]
    fn row_and_output_selection() {
        let mut view = TruthView::new_inner(Language::En);
        view.add_output_inner().unwrap();
        assert!(view.select_row_inner(2));
        assert_eq!(view.selected_row, Some(2));
        assert_eq!(view.selected_cell, Some((2, 0)));
        assert!(view.select_cell_inner(1, 1));
        assert_eq!(view.selected_output, 1);
        assert_eq!(view.selected_cell, Some((1, 1)));
        assert!(!view.select_cell_inner(99, 0));
        assert!(!view.select_row_inner(99));
    }

    #[test]
    fn undo_redo_restores_table_state() {
        let mut view = TruthView::new_inner(Language::En);
        assert!(!view.can_undo());
        assert!(!view.can_redo());
        assert!(!view.undo_inner());
        assert!(!view.redo_inner());

        view.toggle_cell_left_inner(1, 0);
        assert!(view.can_undo());
        assert_eq!(view.rows[1].outputs[0], BitValue::One);
        view.add_input_inner().unwrap();
        assert_eq!(view.inputs.len(), 3);
        assert_eq!(view.rows.len(), 8);

        assert!(view.undo_inner());
        assert_eq!(view.inputs.len(), 2);
        assert_eq!(view.rows.len(), 4);
        assert_eq!(view.rows[1].outputs[0], BitValue::One);
        assert!(view.can_redo());

        assert!(view.undo_inner());
        assert_eq!(view.rows[1].outputs[0], BitValue::Zero);
        assert!(!view.can_undo());

        assert!(view.redo_inner());
        assert_eq!(view.rows[1].outputs[0], BitValue::One);
        assert!(view.redo_inner());
        assert_eq!(view.inputs.len(), 3);
        assert_eq!(view.rows.len(), 8);
        assert!(!view.can_redo());
    }

    #[test]
    fn dirty_tracks_saved_snapshot() {
        let dir = TempDirGuard::new("dirty");
        let path = dir.0.join("table.tru");
        let mut view = TruthView::new_inner(Language::En);
        view.save_to_inner(&path).unwrap();
        assert!(!view.is_dirty());
        view.toggle_cell_left_inner(0, 0);
        assert!(view.is_dirty());
        assert!(view.undo_inner());
        assert!(!view.is_dirty());
    }

    #[test]
    fn remove_input_and_output_update_shape() {
        let mut view = TruthView::new_inner(Language::En);
        view.rows[1].outputs[0] = BitValue::One;
        view.rows[2].outputs[0] = BitValue::DontCare;
        view.rows[3].outputs[0] = BitValue::One;
        view.add_output_inner().unwrap();
        view.rows[0].outputs[1] = BitValue::One;

        view.remove_input_inner(0).unwrap();
        assert_eq!(view.inputs(), vec!["B"]);
        assert_eq!(view.rows.len(), 2);
        assert_eq!(view.rows[0].inputs, vec![BitValue::Zero]);
        assert_eq!(view.rows[1].inputs, vec![BitValue::One]);
        assert_eq!(view.rows[0].outputs, vec![BitValue::Zero, BitValue::One]);
        assert_eq!(view.rows[1].outputs, vec![BitValue::One, BitValue::Zero]);

        view.remove_output_inner(0).unwrap();
        assert_eq!(view.outputs(), vec!["X"]);
        assert_eq!(view.rows[0].outputs, vec![BitValue::One]);
        assert_eq!(view.rows[1].outputs, vec![BitValue::Zero]);

        assert!(view.remove_input_inner(9).is_err());
        assert!(view.remove_output_inner(9).is_err());
    }

    #[test]
    fn batch_operations_and_cell_advance() {
        let mut view = TruthView::new_inner(Language::En);
        view.add_output_inner().unwrap();
        view.set_all_outputs_inner(BitValue::One);
        assert!(
            view.rows
                .iter()
                .all(|r| r.outputs == vec![BitValue::One; 2])
        );
        view.invert_outputs_inner();
        assert!(
            view.rows
                .iter()
                .all(|r| r.outputs == vec![BitValue::Zero; 2])
        );
        view.set_all_outputs_inner(BitValue::DontCare);
        view.set_dont_cares_inner(BitValue::One);
        assert!(
            view.rows
                .iter()
                .all(|r| r.outputs == vec![BitValue::One; 2])
        );

        view.selected_cell = None;
        assert!(view.set_cell_and_advance_inner(BitValue::Zero));
        assert_eq!(view.rows[0].outputs[0], BitValue::Zero);
        assert_eq!(view.selected_cell, Some((0, 1)));
        assert!(view.set_cell_and_advance_inner(BitValue::Zero));
        assert_eq!(view.selected_cell, Some((1, 0)));
        view.selected_cell = Some((3, 1));
        assert!(view.set_cell_and_advance_inner(BitValue::Zero));
        assert_eq!(view.selected_cell, Some((0, 0)));
    }

    #[test]
    fn export_formats_cover_all_targets() {
        let mut view = TruthView::new_inner(Language::En);
        view.rows[0].outputs[0] = BitValue::Zero;
        view.rows[1].outputs[0] = BitValue::One;
        view.rows[2].outputs[0] = BitValue::One;
        view.rows[3].outputs[0] = BitValue::Zero;

        let plain = view.export_plain_text().unwrap();
        assert!(plain.starts_with("Y = "), "{plain}");
        assert!(plain.contains('\u{2228}'), "{plain}");

        let latex = view.export_latex().unwrap();
        assert!(latex.contains("\\begin{eqnarray*}"), "{latex}");
        assert!(latex.contains("Y &=& "), "{latex}");

        let hex = view.export_hex().unwrap();
        assert_eq!(hex, "v2.0 raw\n0\n1\n1\n0\n");

        let csv = view.export_csv();
        assert_eq!(csv, "A,B,,Y\n0,0,,0\n0,1,,1\n1,0,,1\n1,1,,0\n");

        let condensed = view.export_csv_condensed().unwrap();
        assert!(condensed.starts_with("A,B,,Y\n"), "{condensed}");
        assert!(condensed.contains("0,1,,1"), "{condensed}");
        assert!(condensed.contains("1,0,,1"), "{condensed}");

        let test_case = view.export_test_case();
        assert!(test_case.contains("A B Y "), "{test_case}");
        assert!(test_case.contains(" 0 0 0"), "{test_case}");
    }

    #[test]
    fn all_solutions_lists_minimal_forms() {
        let mut view = TruthView::new_inner(Language::En);
        view.add_input_inner().unwrap();
        view.rows[0].outputs[0] = BitValue::Zero;
        view.rows[1].outputs[0] = BitValue::One;
        view.rows[2].outputs[0] = BitValue::One;
        view.rows[3].outputs[0] = BitValue::Zero;
        view.rows[4].outputs[0] = BitValue::Zero;
        view.rows[5].outputs[0] = BitValue::One;
        view.rows[6].outputs[0] = BitValue::One;
        view.rows[7].outputs[0] = BitValue::One;
        let lines = view.all_solutions().unwrap();
        assert_eq!(lines.len(), 2, "{lines:?}");
        assert!(lines.iter().all(|line| line.starts_with("Y = ")));
    }

    #[test]
    fn save_and_open_csv_roundtrip() {
        let dir = TempDirGuard::new("csv");
        let path = dir.0.join("table.csv");
        let mut view = TruthView::new_inner(Language::En);
        view.rows[3].outputs[0] = BitValue::One;
        view.save_to_inner(&path).unwrap();
        assert!(!view.is_dirty());
        assert!(
            std::fs::read_to_string(&path)
                .unwrap()
                .starts_with("A,B,,Y\n")
        );

        let mut reopened = TruthView::new_inner(Language::En);
        reopened.open_path_inner(&path).unwrap();
        assert_eq!(reopened.inputs(), view.inputs());
        assert_eq!(reopened.outputs(), view.outputs());
        assert_eq!(reopened.rows(), view.rows());
        assert!(!reopened.is_dirty());
    }

    #[test]
    fn right_click_maps_with_scroll_offsets() {
        let mut view = TruthView::new_inner(Language::En);
        view.add_output_inner().unwrap();
        let theme = Theme::from_id(digital_ui::ThemeId::ClearLight);
        let metrics = TableMetrics::from_theme(&theme);
        let bounds = TableBounds {
            origin_x: 100.0,
            origin_y: 50.0,
            width: 800.0,
            height: 600.0,
        };
        let rows_top = bounds.origin_y
            + metrics.toolbar
            + metrics.pad
            + metrics.border
            + metrics.panel_header
            + metrics.row;
        let table_left = bounds.origin_x + metrics.pad + metrics.border;
        let x = table_left + metrics.row_pad + 2.5 * metrics.col_w;
        let y = rows_top + 1.5 * metrics.row;
        let pos = Point::new(px(x), px(y));
        assert_eq!(
            view.cell_at_scrolled(pos, bounds, metrics, 0.0, 0.0),
            Some((1, 0))
        );
        assert_eq!(
            view.cell_at_scrolled(pos, bounds, metrics, -metrics.row, 0.0),
            Some((2, 0))
        );
        assert_eq!(
            view.cell_at_scrolled(pos, bounds, metrics, 0.0, -metrics.col_w),
            Some((1, 1))
        );
    }

    #[test]
    fn kmap_cell_click_cycles_and_undo() {
        let mut view = TruthView::new_inner(Language::En);
        assert_eq!(view.rows[1].outputs[0], BitValue::Zero);
        assert!(view.kmap_cell_click_inner(1, 0));
        assert_eq!(view.rows[1].outputs[0], BitValue::One);
        assert_eq!(view.selected_row, Some(1));
        assert_eq!(view.selected_cell, Some((1, 0)));
        assert!(view.can_undo());
        assert!(view.kmap_cell_click_inner(1, 0));
        assert_eq!(view.rows[1].outputs[0], BitValue::DontCare);
        assert!(view.kmap_cell_click_inner(1, 0));
        assert_eq!(view.rows[1].outputs[0], BitValue::Zero);
        assert!(!view.kmap_cell_click_inner(99, 0));
        assert!(!view.kmap_cell_click_inner(0, 99));

        assert!(view.kmap_cell_click_inner(2, 0));
        assert_eq!(view.rows[2].outputs[0], BitValue::One);
        assert!(view.undo_inner());
        assert_eq!(view.rows[2].outputs[0], BitValue::Zero);
        assert!(view.redo_inner());
        assert_eq!(view.rows[2].outputs[0], BitValue::One);
    }

    #[test]
    fn kmap_var_click_swaps_and_inverts() {
        let mut view = TruthView::new_inner(Language::En);
        assert_eq!(view.kmap_layout.order(), &[0, 1]);
        assert!(view.kmap_var_click_inner(0, false, false));
        assert_eq!(view.selected_kmap_var(), Some(0));
        // Clicking another variable swaps them.
        assert!(view.kmap_var_click_inner(1, false, false));
        assert_eq!(view.kmap_layout.order(), &[1, 0]);
        assert_eq!(view.selected_kmap_var(), None);
        // Double click toggles the variable's inversion.
        assert!(view.kmap_var_click_inner(0, false, true));
        assert!(view.kmap_invert_of(0));
        // Clicking the same selected variable toggles its inversion.
        assert!(view.kmap_var_click_inner(1, false, false));
        assert_eq!(view.selected_kmap_var(), Some(1));
        assert!(view.kmap_var_click_inner(1, false, false));
        assert!(view.kmap_invert_of(1));
        assert!(!view.kmap_var_click_inner(9, false, false));
    }

    #[test]
    fn kmap_var_drag_swap_matches_java() {
        let mut view = TruthView::new_inner(Language::En);
        // Invert var 1 (position 1) so its header reports invert=true.
        assert!(view.kmap_var_click_inner(1, false, true));
        assert!(view.kmap_invert_of(1));
        assert!(view.kmap_var_drag_start_inner(0, false));
        assert_eq!(view.drag_kmap_var, Some((0, false)));
        // Drag var 0 (not inverted) onto var 1 (inverted): swap + toggle
        // destination inversion so both end up non-inverted.
        assert!(view.kmap_var_swap_inner(0, false, 1, true));
        assert_eq!(view.kmap_layout.order(), &[1, 0]);
        assert!(!view.kmap_invert_of(0));
        assert!(!view.kmap_invert_of(1));
        assert_eq!(view.drag_kmap_var, None);
        assert_eq!(view.selected_kmap_var(), None);
        // The click following the drop is suppressed once.
        assert!(view.kmap_var_click_inner(1, false, false));
        assert_eq!(view.selected_kmap_var(), None);
        assert!(view.kmap_var_click_inner(1, false, false));
        assert_eq!(view.selected_kmap_var(), Some(1));
        // Drag cancel clears the drag state.
        assert!(view.kmap_var_drag_start_inner(0, false));
        assert!(view.kmap_var_cancel_inner());
        assert_eq!(view.drag_kmap_var, None);
        assert!(!view.kmap_var_cancel_inner());
    }

    #[test]
    fn kmap_covers_for_two_and_five_variables() {
        let mut view = TruthView::new_inner(Language::En);
        // Y = A & B: only row 3 is 1.
        view.rows[3].outputs[0] = BitValue::One;
        let covers = view.kmap_covers_for();
        assert_eq!(covers.len(), 1);
        assert_eq!(covers[0].len(), 1);
        let cover = &covers[0][0];
        assert_eq!(cover.cells, vec![(1, 1)]);
        assert_eq!(cover.pos, (1, 1, 1, 1));
        assert_eq!(cover.inset, 0);
        assert_eq!(cover.color_index, 0);
        assert!(!cover.disconnected);
        assert!(!cover.only_edges);
        assert!(!cover.vertical_divided);

        // Y = A | B: two covers, the second gets inset 1.
        view.rows[1].outputs[0] = BitValue::One;
        view.rows[2].outputs[0] = BitValue::One;
        let covers = view.kmap_covers_for();
        assert_eq!(covers[0].len(), 2);
        assert_eq!(covers[0][0].cells, vec![(1, 0), (1, 1)]);
        assert_eq!(covers[0][1].cells, vec![(0, 1), (1, 1)]);
        assert_eq!(covers[0][1].inset, 1);

        // Hidden K-map produces no covers.
        view.show_karnaugh = false;
        assert!(view.kmap_covers_for().is_empty());
        view.show_karnaugh = true;

        // 5 variables: two grids; Y = A & B & C & D & E only covers E=1.
        let mut view5 = TruthView::new_inner(Language::En);
        for _ in 0..3 {
            view5.add_input_inner().unwrap();
        }
        assert_eq!(view5.inputs.len(), 5);
        view5.rows[31].outputs[0] = BitValue::One;
        let covers = view5.kmap_covers_for();
        assert_eq!(covers.len(), 2);
        assert!(covers[0].is_empty());
        assert_eq!(covers[1].len(), 1);
        assert_eq!(covers[1][0].cells, vec![(2, 2)]);
    }

    #[test]
    fn toggle_karnaugh_inner_flips_visibility() {
        let mut view = TruthView::new_inner(Language::En);
        assert!(view.show_karnaugh());
        assert!(!view.toggle_karnaugh_inner());
        assert!(!view.show_karnaugh());
        assert!(view.toggle_karnaugh_inner());
        assert!(view.show_karnaugh());
    }

    #[test]
    fn kmap_layout_resets_on_input_change() {
        let mut view = TruthView::new_inner(Language::En);
        view.kmap_layout.swap_positions(0, 1);
        assert_eq!(view.kmap_layout.order(), &[1, 0]);
        view.add_input_inner().unwrap();
        assert_eq!(view.kmap_layout.order(), &[0, 1, 2]);
        assert_eq!(view.selected_kmap_var(), None);
        view.kmap_layout.swap_positions(0, 2);
        view.remove_input_inner(2).unwrap();
        assert_eq!(view.kmap_layout.order(), &[0, 1]);
    }

    #[test]
    fn transitions_cover_all_input_pairs() {
        let mut view = TruthView::new_inner(Language::En);
        view.rows[1].outputs[0] = BitValue::One;
        view.rows[2].outputs[0] = BitValue::One;
        view.refresh_transitions_inner();
        let rows = view.transitions().unwrap().as_ref().unwrap();
        assert!(!rows.is_empty());
        assert!(rows.iter().all(|row| row.len() == 3));
        assert!(view.transitions_text().contains("# transitions"));
        let inputs: Vec<(&str, &str)> = rows
            .iter()
            .map(|row| (row[0].as_str(), row[1].as_str()))
            .collect();
        let unique = [("0", "0"), ("0", "1"), ("1", "0"), ("1", "1")];
        for a in unique {
            for b in unique {
                if a == b {
                    continue;
                }
                assert!(
                    inputs.windows(2).any(|w| w[0] == a && w[1] == b),
                    "missing transition {a:?} -> {b:?}"
                );
            }
        }
        assert_eq!(
            view.transition_headers(),
            vec!["A".to_string(), "B".to_string(), "Y".to_string()]
        );
    }

    #[test]
    fn transitions_reject_too_many_inputs() {
        let mut view = TruthView::new_inner(Language::En);
        for _ in 0..3 {
            view.add_input_inner().unwrap();
        }
        assert_eq!(view.inputs.len(), 5);
        assert!(view.compute_transitions().is_err());
        view.refresh_transitions_inner();
        assert!(matches!(view.transitions(), Some(Err(_))));
        assert!(view.transitions_text().is_empty());
    }
}
