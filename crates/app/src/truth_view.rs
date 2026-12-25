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
use digital_analysis::{BoolTable, QuineMcCluskey, TruthTable};
use digital_ui::views::truth_table::{
    BitValue, CellClicked, OutputSelected, RowClicked, TruthRow, TruthTableHandlers,
    TruthTableLabels, TruthTableProps, column_width, render_with_handlers, row_height,
};
use digital_ui::widgets::{self, ButtonSize, ButtonVariant, ControlState, space};
use digital_ui::{Language, Theme, t};
use gpui::{
    Bounds, ClickEvent, Context, Div, EventEmitter, FontWeight, MouseButton, MouseDownEvent,
    Pixels, Point, Render, Window, canvas, div, prelude::*, px,
};

use crate::skin;

/// Overlay width as a multiple of `layout.palette_width`.
const TRUTH_WIDTH_SCALE: f32 = 1.9;
/// Overlay maximum height in `layout.row` units.
const TRUTH_HEIGHT_ROWS: f32 = 24.0;
/// Maximum number of input variables (4 inputs = 16 rows fit the overlay).
const MAX_INPUTS: usize = 4;
/// Maximum number of output columns.
const MAX_OUTPUTS: usize = 8;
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
    selected_cell: Option<(usize, usize)>,
    selected_output: usize,
    show_karnaugh: bool,
    lang: Language,
    expression: String,
    path: Option<PathBuf>,
    dirty: bool,
}

impl EventEmitter<TruthViewEvent> for TruthView {}

impl TruthView {
    /// Creates the default 2-input / 1-output truth table (A, B → Y).
    pub fn new(lang: Language, _cx: &mut Context<Self>) -> Self {
        Self::new_inner(lang)
    }

    /// Builds a view from an existing analysis truth table.
    pub fn from_table(table: &TruthTable, lang: Language, _cx: &mut Context<Self>) -> Self {
        Self::from_table_inner(table, lang)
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
        self.dirty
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

    /// Replaces the expression shown in the bottom result area.
    pub fn set_expression_result(&mut self, text: String, cx: &mut Context<Self>) {
        self.expression = text;
        cx.notify();
    }

    /// Loads a `.tru` (or `.csv`) truth table from disk.
    pub fn open_path(&mut self, path: &Path, cx: &mut Context<Self>) -> Result<(), String> {
        let result = self.open_path_inner(path);
        cx.notify();
        result
    }

    /// Saves the truth table as `.tru` XML using an atomic tmp+rename write.
    pub fn save_to(&mut self, path: &Path, cx: &mut Context<Self>) -> Result<(), String> {
        let result = self.save_to_inner(path);
        cx.notify();
        result
    }

    fn new_inner(lang: Language) -> Self {
        let inputs: Vec<String> = DEFAULT_INPUTS.iter().map(|s| (*s).to_string()).collect();
        let outputs = vec![DEFAULT_OUTPUT.to_string()];
        let rows = default_rows(inputs.len(), outputs.len());
        Self {
            inputs,
            outputs,
            rows,
            selected_row: None,
            selected_cell: None,
            selected_output: 0,
            show_karnaugh: true,
            lang,
            expression: String::new(),
            path: None,
            dirty: false,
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
        Self {
            inputs,
            outputs,
            rows,
            selected_row: None,
            selected_cell: None,
            selected_output: 0,
            show_karnaugh: true,
            lang,
            expression: String::new(),
            path: None,
            dirty: false,
        }
    }

    fn open_path_inner(&mut self, path: &Path) -> Result<(), String> {
        let table = TruthTable::read_from_file(path).map_err(|e| e.to_string())?;
        let lang = self.lang;
        *self = Self::from_table_inner(&table, lang);
        self.path = Some(path.to_path_buf());
        self.dirty = false;
        Ok(())
    }

    fn save_to_inner(&mut self, path: &Path) -> Result<(), String> {
        let xml = self.to_truth_table().to_xml();
        atomic_write(path, &xml)?;
        self.path = Some(path.to_path_buf());
        self.dirty = false;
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
        self.selected_cell = None;
        self.dirty = true;
        Ok(())
    }

    fn add_output_inner(&mut self) -> Result<(), String> {
        if self.outputs.len() >= MAX_OUTPUTS {
            return Err("too many outputs".to_string());
        }
        let name = self.next_output_name();
        self.outputs.push(name);
        for row in &mut self.rows {
            row.outputs.push(BitValue::Zero);
        }
        self.dirty = true;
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
        let Some(truth_row) = self.rows.get_mut(row) else {
            return false;
        };
        let Some(bit) = truth_row.outputs.get_mut(output) else {
            return false;
        };
        *bit = toggle_left(*bit);
        self.dirty = true;
        true
    }

    fn cycle_cell_right_inner(&mut self, row: usize, output: usize) -> bool {
        let Some(truth_row) = self.rows.get_mut(row) else {
            return false;
        };
        let Some(bit) = truth_row.outputs.get_mut(output) else {
            return false;
        };
        *bit = cycle_right(*bit);
        self.dirty = true;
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

    fn cell_at(
        &self,
        pos: Point<Pixels>,
        bounds: TableBounds,
        metrics: TableMetrics,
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
        let local_y = pos.y.as_f32() - rows_top;
        if local_y < 0.0 {
            return None;
        }
        let row = (local_y / metrics.row.max(1.0)) as usize;
        if row >= self.rows.len() {
            return None;
        }
        let local_x = pos.x.as_f32() - (table_left + metrics.row_pad);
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

    fn on_right_click(
        &mut self,
        pos: Point<Pixels>,
        bounds: TableBounds,
        metrics: TableMetrics,
        cx: &mut Context<Self>,
    ) {
        let Some((row, output)) = self.cell_at(pos, bounds, metrics) else {
            return;
        };
        self.select_cell_inner(row, output);
        self.cycle_cell_right_inner(row, output);
        cx.notify();
    }

    fn new_document(&mut self, cx: &mut Context<Self>) {
        let lang = self.lang;
        *self = Self::new_inner(lang);
        cx.notify();
    }

    fn open_dialog(&mut self, cx: &mut Context<Self>) {
        let Some(path) = rfd::FileDialog::new()
            .add_filter("Truth table", &["tru", "csv"])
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
        if let Err(err) = self.add_input_inner() {
            cx.emit(TruthViewEvent::Toast(format!(
                "{}: {err}",
                t(self.lang, "truth.error")
            )));
        }
        cx.notify();
    }

    fn add_output_action(&mut self, cx: &mut Context<Self>) {
        if let Err(err) = self.add_output_inner() {
            cx.emit(TruthViewEvent::Toast(format!(
                "{}: {err}",
                t(self.lang, "truth.error")
            )));
        }
        cx.notify();
    }

    fn toggle_karnaugh_action(&mut self, cx: &mut Context<Self>) {
        self.show_karnaugh = !self.show_karnaugh;
        cx.notify();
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
    widgets::button(
        theme,
        id,
        label,
        variant,
        ButtonSize::Sm,
        ControlState::new(),
        None,
    )
    .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| action(this, cx)))
}

impl Render for TruthView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = Theme::of(cx).clone();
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
                "truth-minimize",
                t(lang, "truth.minimize"),
                ButtonVariant::Secondary,
                cx,
                |view, cx| view.minimize_action(cx),
            ))
            .child(action_button(
                &theme,
                "truth-generate",
                t(lang, "truth.generate"),
                ButtonVariant::Secondary,
                cx,
                |view, cx| view.generate_circuit_action(cx),
            ))
            .child(action_button(
                &theme,
                "truth-add-input",
                t(lang, "truth.add_input"),
                ButtonVariant::Secondary,
                cx,
                |view, cx| view.add_input_action(cx),
            ))
            .child(action_button(
                &theme,
                "truth-add-output",
                t(lang, "truth.add_output"),
                ButtonVariant::Secondary,
                cx,
                |view, cx| view.add_output_action(cx),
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

        let mut labels = TruthTableLabels::from_lang(lang);
        labels.empty = t(lang, "view.empty").to_owned();
        labels.truth_table = t(lang, "truth.title").to_owned();
        labels.karnaugh = t(lang, "truth.kmap").to_owned();
        labels.inputs = t(lang, "truth.inputs").to_owned();
        labels.outputs = t(lang, "truth.outputs").to_owned();
        labels.output = t(lang, "truth.outputs").to_owned();
        let props = TruthTableProps {
            id: "truth-view".to_owned(),
            inputs: self.inputs.clone(),
            outputs: self.outputs.clone(),
            rows: self.rows.clone(),
            selected_row: self.selected_row,
            selected_cell: self.selected_cell,
            selected_output: self.selected_output,
            show_karnaugh: self.show_karnaugh,
            labels,
        };
        let this_row = cx.entity();
        let this_cell = cx.entity();
        let this_output = cx.entity();
        let handlers = TruthTableHandlers {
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
                    .child(render_with_handlers(&theme, &props, handlers)),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, event: &MouseDownEvent, _window, cx| {
                    let b = *bounds_click.borrow();
                    this.on_right_click(event.position, b, metrics, cx);
                }),
            );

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

        skin::glass_overlay(&theme)
            .flex()
            .flex_col()
            .w(px(theme.layout.palette_width * TRUTH_WIDTH_SCALE))
            .h(px(theme.layout.row * TRUTH_HEIGHT_ROWS))
            .overflow_hidden()
            .child(header)
            .child(toolbar)
            .child(table)
            .child(expression_bar)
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
        assert!(view.is_dirty());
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
        assert!(view.add_input_inner().is_err());
        assert_eq!(view.inputs.len(), 4);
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
}
