//! Measurement value table view (SIM-07 / F6).
//!
//! Displays the [`Simulation`](crate::simulation::Simulation) measurement
//! table (Java `ValueTableDialog` / `ProbeDialog`): one row per recorded
//! STEP / MICROSTEP event, one column per selected signal. Column headers can
//! be dragged to reorder the columns (Java `ModifyMeasurementOrdering`), and
//! the table can be exported as CSV or copied to the clipboard.

use digital_core::ValueTable;
use digital_core::data::ColumnInfo;
use digital_ui::widgets::{self, ButtonSize, ButtonVariant, ControlState, SegmentSelected, space};
use digital_ui::{Language, Theme, t};
use gpui::{
    App, ClickEvent, Context, Div, ElementId, EventEmitter, FocusHandle, Focusable, KeyDownEvent,
    MouseButton, MouseDownEvent, Render, SharedString, Window, div, prelude::*, px,
};

use crate::data_view::atomic_write;
use crate::simulation::{MeasurementMode, merge_ordering};
use crate::skin;

/// Overlay width as a multiple of `layout.palette_width`.
const TABLE_WIDTH_SCALE: f32 = 2.2;
/// Overlay maximum height in `layout.row` units.
const TABLE_HEIGHT_ROWS: f32 = 26.0;
/// Width of the step column in `layout.control` multiples.
const STEP_COLUMN_CONTROLS: f32 = 4.0;
/// Width of one signal column in `layout.control` multiples.
const SIGNAL_COLUMN_CONTROLS: f32 = 6.0;
/// Maximum number of rows rendered at once (the most recent rows are shown).
const MAX_VISIBLE_ROWS: usize = 300;
/// Background alpha of the inline error bar.
const ERROR_BAR_ALPHA: f32 = 0.08;

/// Events emitted by [`DataTableView`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DataTableViewEvent {
    /// The view was closed.
    Close,
    /// Localized message for the shell toast.
    Toast(String),
    /// The user switched between STEP and MICROSTEP recording.
    ModeChanged(MeasurementMode),
    /// The user reordered the columns; the payload is the new column order.
    OrderChanged(Vec<String>),
    /// The user asked to clear the recorded rows.
    Clear,
}

/// Dragged column header payload.
#[derive(Clone, Debug)]
struct ColumnDrag {
    index: usize,
    label: String,
}

/// Small floating preview rendered while dragging a column header.
struct ColumnDragPreview {
    label: String,
}

impl Render for ColumnDragPreview {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = Theme::of(cx).clone();
        div()
            .px(px(space::S2))
            .py(px(space::S1))
            .rounded(px(theme.radii.sm))
            .bg(theme.tokens.raised)
            .border_1()
            .border_color(theme.tokens.accent)
            .text_size(px(theme.sizes.xs))
            .text_color(theme.tokens.ink)
            .child(self.label.clone())
    }
}

/// Measurement value table overlay view.
pub struct DataTableView {
    lang: Language,
    title: String,
    table: ValueTable,
    column_info: Vec<ColumnInfo>,
    columns: Vec<String>,
    mode: MeasurementMode,
    selected_row: Option<usize>,
    error: Option<String>,
    focus_handle: Option<FocusHandle>,
}

impl EventEmitter<DataTableViewEvent> for DataTableView {}

impl Focusable for DataTableView {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.focus_handle
            .clone()
            .unwrap_or_else(|| cx.focus_handle())
    }
}

impl DataTableView {
    /// Creates an empty measurement table view.
    pub fn new(lang: Language, cx: &mut Context<Self>) -> Self {
        let mut view = Self::new_inner(lang);
        view.focus_handle = Some(cx.focus_handle());
        view
    }

    fn new_inner(lang: Language) -> Self {
        Self {
            lang,
            title: String::new(),
            table: ValueTable::new(Vec::new()),
            column_info: Vec::new(),
            columns: Vec::new(),
            mode: MeasurementMode::Step,
            selected_row: None,
            error: None,
            focus_handle: None,
        }
    }

    /// Updates the UI language.
    pub fn set_language(&mut self, lang: Language, cx: &mut Context<Self>) {
        self.lang = lang;
        cx.notify();
    }

    /// Sets the overlay title (empty uses the default `data_table.title`).
    pub fn set_title(&mut self, title: impl Into<String>, cx: &mut Context<Self>) {
        self.title = title.into();
        cx.notify();
    }

    /// Replaces the displayed table. Existing column order is preserved for
    /// columns that still exist; new columns are appended in table order
    /// (Java `OrderMerger`).
    pub fn set_table(
        &mut self,
        table: ValueTable,
        column_info: Vec<ColumnInfo>,
        mode: MeasurementMode,
        cx: &mut Context<Self>,
    ) {
        self.apply_table(table, column_info, mode);
        cx.notify();
    }

    fn apply_table(
        &mut self,
        table: ValueTable,
        column_info: Vec<ColumnInfo>,
        mode: MeasurementMode,
    ) {
        if self.mode != mode {
            self.mode = mode;
            self.selected_row = None;
        }
        self.columns = merge_ordering(&self.columns, &table.names);
        self.table = table;
        self.column_info = column_info;
        self.clamp_selection();
    }

    /// Current display column order.
    pub fn column_order(&self) -> Vec<String> {
        self.columns.clone()
    }

    /// Current measurement mode.
    pub fn mode(&self) -> MeasurementMode {
        self.mode
    }

    /// Currently selected row, if any.
    pub fn selected_row(&self) -> Option<usize> {
        self.selected_row
    }

    /// Number of rows in the table.
    pub fn row_count(&self) -> usize {
        self.table.get_table_rows()
    }

    /// Number of columns in the table.
    pub fn column_count(&self) -> usize {
        self.table.get_columns()
    }

    /// Last inline error message, if any.
    pub fn error_message(&self) -> Option<&str> {
        self.error.as_deref()
    }

    /// Selects a row (clamped to the table bounds).
    pub fn select_row(&mut self, row: Option<usize>, cx: &mut Context<Self>) {
        self.selected_row = row.map(|r| r.min(self.table.get_table_rows().saturating_sub(1)));
        if self.table.get_table_rows() == 0 {
            self.selected_row = None;
        }
        cx.notify();
    }

    fn clamp_selection(&mut self) {
        let rows = self.table.get_table_rows();
        if rows == 0 {
            self.selected_row = None;
        } else if let Some(row) = self.selected_row {
            self.selected_row = Some(row.min(rows - 1));
        }
    }

    fn table_column(&self, display_col: usize) -> Option<usize> {
        let name = self.columns.get(display_col)?;
        self.table.names.iter().position(|n| n == name)
    }

    /// Text of one cell in display order.
    pub fn cell_text(&self, row: usize, display_col: usize) -> String {
        let Some(table_col) = self.table_column(display_col) else {
            return String::new();
        };
        self.table
            .get_table_value(row, table_col)
            .unwrap_or("")
            .to_string()
    }

    /// CSV text in display column order (Java `ValueTable.saveCSV` quoting).
    pub fn csv_text(&self) -> String {
        let mut out = String::from("\"step\"");
        for name in &self.columns {
            out.push_str(",\"");
            out.push_str(name);
            out.push('"');
        }
        out.push('\n');
        for row in 0..self.table.get_table_rows() {
            out.push('"');
            out.push_str(&row.to_string());
            out.push('"');
            for display_col in 0..self.columns.len() {
                out.push_str(",\"");
                let text = match self.table_column(display_col) {
                    Some(table_col) => match (
                        self.table.get_data_value(row, table_col),
                        self.column_info.get(table_col),
                    ) {
                        (Some(value), Some(info)) => info.format_value(value),
                        _ => self
                            .table
                            .get_table_value(row, table_col)
                            .unwrap_or("")
                            .to_string(),
                    },
                    None => String::new(),
                };
                out.push_str(&text);
                out.push('"');
            }
            out.push('\n');
        }
        out
    }

    /// Tab-separated text of one row (display order).
    pub fn row_text(&self, row: usize) -> String {
        let mut out = String::new();
        for display_col in 0..self.columns.len() {
            if display_col > 0 {
                out.push('\t');
            }
            out.push_str(&self.cell_text(row, display_col));
        }
        out
    }

    /// Text copied by the Copy action: the selected row when one is selected,
    /// otherwise the whole table as CSV.
    pub fn copy_text(&self) -> String {
        match self.selected_row {
            Some(row) if row < self.table.get_table_rows() => self.row_text(row),
            _ => self.csv_text(),
        }
    }

    fn reorder_inner(&mut self, from: usize, to: usize) -> bool {
        if from >= self.columns.len() || to >= self.columns.len() || from == to {
            return false;
        }
        let name = self.columns.remove(from);
        self.columns.insert(to, name);
        true
    }

    fn on_column_drop(&mut self, from: usize, to: usize, cx: &mut Context<Self>) {
        if self.reorder_inner(from, to) {
            cx.emit(DataTableViewEvent::OrderChanged(self.columns.clone()));
            cx.notify();
        }
    }

    fn on_mode_selected(&mut self, index: usize, cx: &mut Context<Self>) {
        let mode = match index {
            1 => MeasurementMode::MicroStep,
            _ => MeasurementMode::Step,
        };
        if self.mode != mode {
            self.mode = mode;
            self.selected_row = None;
            cx.emit(DataTableViewEvent::ModeChanged(mode));
            cx.notify();
        }
    }

    fn copy_action(&mut self, cx: &mut Context<Self>) {
        let text = self.copy_text();
        if text.is_empty() {
            return;
        }
        cx.write_to_clipboard(gpui::ClipboardItem::new_string(text));
        cx.emit(DataTableViewEvent::Toast(
            t(self.lang, "toast.copied").to_string(),
        ));
    }

    fn export_dialog(&mut self, cx: &mut Context<Self>) {
        let Some(path) = rfd::FileDialog::new()
            .add_filter("CSV", &["csv"])
            .set_file_name("measurement.csv")
            .save_file()
        else {
            return;
        };
        let text = self.csv_text();
        match atomic_write(&path, &text) {
            Ok(()) => {
                self.error = None;
                cx.emit(DataTableViewEvent::Toast(
                    t(self.lang, "data_table.exported").to_string(),
                ));
                cx.notify();
            }
            Err(err) => {
                let message = format!("{}: {err}", t(self.lang, "data_table.error"));
                self.error = Some(message.clone());
                cx.emit(DataTableViewEvent::Toast(message));
                cx.notify();
            }
        }
    }

    fn on_key_down(&mut self, ev: &KeyDownEvent, _window: &mut Window, cx: &mut Context<Self>) {
        let key = ev.keystroke.key.as_str();
        let modifiers = ev.keystroke.modifiers;
        let ctrl = modifiers.control || modifiers.platform;
        if ctrl && key == "c" {
            self.copy_action(cx);
            cx.stop_propagation();
            return;
        }
        if key == "escape" {
            cx.stop_propagation();
            cx.emit(DataTableViewEvent::Close);
        }
    }

    fn render_header(&self, theme: &Theme, cx: &mut Context<Self>) -> Div {
        let tokens = &theme.tokens;
        let lang = self.lang;
        let title = if self.title.is_empty() {
            t(lang, "data_table.title").to_owned()
        } else {
            self.title.clone()
        };
        let subtitle = format!(
            "{} {} \u{00b7} {} {}",
            self.table.get_table_rows(),
            t(lang, "data_table.rows"),
            self.table.get_columns(),
            t(lang, "data_table.columns")
        );
        let mode_labels = [
            SharedString::from(t(lang, "data_table.mode_step")),
            SharedString::from(t(lang, "data_table.mode_microstep")),
        ];
        let selected = match self.mode {
            MeasurementMode::Step => 0,
            MeasurementMode::MicroStep => 1,
        };
        let this_mode = cx.entity();
        let mode_control = widgets::segmented_control(
            theme,
            "data-table-mode",
            &mode_labels,
            selected,
            ControlState::new(),
            None,
            move |event: &SegmentSelected, _window, cx| {
                let index = event.0;
                this_mode.update(cx, |view, cx| view.on_mode_selected(index, cx));
            },
        );
        let close = widgets::button(
            theme,
            "data-table-close",
            t(lang, "view.close"),
            ButtonVariant::Ghost,
            ButtonSize::Sm,
            ControlState::new(),
            None,
        )
        .on_click(cx.listener(|_, _: &ClickEvent, _window, cx| {
            cx.emit(DataTableViewEvent::Close);
        }));
        div()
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
                    .min_w(px(0.))
                    .child(
                        div()
                            .text_size(px(theme.sizes.sm))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(tokens.ink)
                            .whitespace_nowrap()
                            .child(title),
                    )
                    .child(
                        div()
                            .font_family(theme.fonts.mono.clone())
                            .text_size(px(theme.sizes.xs))
                            .text_color(tokens.ink3)
                            .whitespace_nowrap()
                            .child(subtitle),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(space::S2))
                    .child(mode_control)
                    .child(close),
            )
    }

    fn render_toolbar(&self, theme: &Theme, cx: &mut Context<Self>) -> Div {
        let tokens = &theme.tokens;
        let lang = self.lang;
        let has_rows = self.table.get_table_rows() > 0;
        let state = if has_rows {
            ControlState::new()
        } else {
            ControlState::disabled()
        };
        let clear = widgets::button(
            theme,
            "data-table-clear",
            t(lang, "data_table.clear"),
            ButtonVariant::Ghost,
            ButtonSize::Sm,
            state,
            None,
        );
        let clear = if has_rows {
            clear.on_click(cx.listener(|_, _: &ClickEvent, _window, cx| {
                cx.emit(DataTableViewEvent::Clear);
            }))
        } else {
            clear
        };
        let copy = widgets::button(
            theme,
            "data-table-copy",
            t(lang, "data_table.copy"),
            ButtonVariant::Ghost,
            ButtonSize::Sm,
            state,
            None,
        );
        let copy = if has_rows {
            copy.on_click(cx.listener(|this, _: &ClickEvent, _window, cx| this.copy_action(cx)))
        } else {
            copy
        };
        let export = widgets::button(
            theme,
            "data-table-export",
            t(lang, "data_table.export"),
            ButtonVariant::Secondary,
            ButtonSize::Sm,
            state,
            None,
        );
        let export = if has_rows {
            export.on_click(cx.listener(|this, _: &ClickEvent, _window, cx| this.export_dialog(cx)))
        } else {
            export
        };
        div()
            .flex()
            .flex_row()
            .flex_wrap()
            .items_center()
            .gap(px(space::S2))
            .px(px(space::S3))
            .py(px(space::S2))
            .bg(tokens.surface)
            .border_b_1()
            .border_color(tokens.line)
            .child(clear)
            .child(copy)
            .child(export)
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.))
                    .text_size(px(theme.sizes.xs))
                    .text_color(tokens.ink3)
                    .text_right()
                    .child(t(lang, "data_table.hint")),
            )
    }

    fn render_table(&self, theme: &Theme, cx: &mut Context<Self>) -> Div {
        let tokens = &theme.tokens;
        let lang = self.lang;
        let row_h = theme.layout.row;
        let step_w = theme.layout.control * STEP_COLUMN_CONTROLS;
        let col_w = theme.layout.control * SIGNAL_COLUMN_CONTROLS;
        let mono = theme.fonts.mono.clone();

        let mut header = div()
            .flex()
            .flex_row()
            .items_center()
            .h(px(row_h))
            .px(px(space::S2))
            .bg(tokens.surface)
            .border_b_1()
            .border_color(tokens.line)
            .text_size(px(theme.sizes.xs))
            .text_color(tokens.ink2)
            .child(
                div()
                    .w(px(step_w))
                    .flex_shrink_0()
                    .pr(px(space::S2))
                    .text_right()
                    .child(t(lang, "data_table.step")),
            );
        for (col, name) in self.columns.iter().enumerate() {
            let drag = ColumnDrag {
                index: col,
                label: name.clone(),
            };
            let cell = div()
                .id(ElementId::named_usize(
                    SharedString::from("data-table-col"),
                    col,
                ))
                .flex()
                .flex_row()
                .items_center()
                .w(px(col_w))
                .flex_shrink_0()
                .h(px(row_h))
                .px(px(space::S2))
                .cursor_pointer()
                .hover(|style| style.bg(tokens.hover))
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.))
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .child(name.clone()),
                )
                .on_drag(drag, |value, _offset, _window, cx| {
                    let label = value.label.clone();
                    cx.new(|_| ColumnDragPreview { label })
                })
                .on_drop::<ColumnDrag>(cx.listener(move |this, drag: &ColumnDrag, _window, cx| {
                    this.on_column_drop(drag.index, col, cx);
                }));
            header = header.child(cell);
        }

        let total_rows = self.table.get_table_rows();
        let start_row = total_rows.saturating_sub(MAX_VISIBLE_ROWS);
        let mut list = div()
            .id("data-table-rows")
            .flex()
            .flex_col()
            .flex_1()
            .min_h(px(0.))
            .overflow_y_scroll();
        for row in start_row..total_rows {
            let selected = self.selected_row == Some(row);
            let bg = if selected {
                tokens.accent_soft
            } else {
                tokens.bg
            };
            let mut row_el = div()
                .id(ElementId::named_usize(
                    SharedString::from("data-table-row"),
                    row,
                ))
                .flex()
                .flex_row()
                .items_center()
                .h(px(row_h))
                .px(px(space::S2))
                .bg(bg)
                .border_b_1()
                .border_color(tokens.line)
                .hover(|style| style.bg(tokens.hover))
                .cursor_pointer()
                .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                    this.selected_row = Some(row);
                    cx.notify();
                }))
                .child(
                    div()
                        .w(px(step_w))
                        .flex_shrink_0()
                        .pr(px(space::S2))
                        .text_right()
                        .font_family(mono.clone())
                        .text_size(px(theme.sizes.xs))
                        .text_color(tokens.ink3)
                        .child(row.to_string()),
                );
            for col in 0..self.columns.len() {
                row_el = row_el.child(
                    div()
                        .w(px(col_w))
                        .flex_shrink_0()
                        .px(px(space::S2))
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .font_family(mono.clone())
                        .text_size(px(theme.sizes.xs))
                        .text_color(tokens.ink)
                        .child(self.cell_text(row, col)),
                );
            }
            list = list.child(row_el);
        }

        let mut table = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h(px(0.))
            .rounded(px(theme.radii.md))
            .border_1()
            .border_color(tokens.line)
            .overflow_hidden()
            .child(header);
        if total_rows == 0 {
            table = table.child(div().flex_1().flex().items_center().justify_center().child(
                widgets::empty_state(theme, t(lang, "data_table.empty"), None),
            ));
        } else {
            table = table.child(
                div()
                    .id("data-table-scroll")
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h(px(0.))
                    .overflow_x_scroll()
                    .child(list),
            );
        }
        table
    }
}

impl Render for DataTableView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = Theme::of(cx).clone();
        let (overlay_w, overlay_h) = skin::fit_overlay_size(
            window,
            theme.layout.palette_width * TABLE_WIDTH_SCALE,
            theme.layout.row * TABLE_HEIGHT_ROWS,
        );
        let tokens = &theme.tokens;
        let mut root = skin::glass_overlay(&theme)
            .flex()
            .flex_col()
            .w(px(overlay_w))
            .h(px(overlay_h))
            .overflow_hidden();
        if let Some(handle) = &self.focus_handle {
            root = root.track_focus(handle);
        }
        let mut root = root
            .on_key_down(cx.listener(Self::on_key_down))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _: &MouseDownEvent, window, cx| {
                    if let Some(handle) = &this.focus_handle {
                        window.focus(handle, cx);
                    }
                }),
            )
            .child(self.render_header(&theme, cx))
            .child(self.render_toolbar(&theme, cx));
        if let Some(error) = &self.error {
            root = root.child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(space::S2))
                    .px(px(space::S3))
                    .py(px(space::S1))
                    .bg(widgets::with_alpha(tokens.err, ERROR_BAR_ALPHA))
                    .border_b_1()
                    .border_color(tokens.line)
                    .child(widgets::field_error(&theme, error.clone())),
            );
        }
        root.child(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_h(px(0.))
                .p(px(space::S3))
                .child(self.render_table(&theme, cx)),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use digital_core::data::{DataValue, ValueFormat};

    fn sample_table() -> ValueTable {
        let mut table = ValueTable::new(vec!["A".into(), "B".into(), "Sum".into()]);
        table.add_values(
            &[
                DataValue::normal(1),
                DataValue::normal(0),
                DataValue::normal(1),
            ],
            "",
        );
        table.add_values(
            &[
                DataValue::normal(1),
                DataValue::normal(1),
                DataValue::normal(0),
            ],
            "",
        );
        table
    }

    fn info() -> Vec<ColumnInfo> {
        vec![
            ColumnInfo::new(Some(ValueFormat::Default), 1),
            ColumnInfo::new(Some(ValueFormat::Default), 1),
            ColumnInfo::new(Some(ValueFormat::Default), 1),
        ]
    }

    #[test]
    fn set_table_preserves_existing_column_order() {
        let mut view = DataTableView::new_inner(Language::En);
        view.apply_table(sample_table(), info(), MeasurementMode::Step);
        assert_eq!(view.column_order(), vec!["A", "B", "Sum"]);
        assert_eq!(view.row_count(), 2);
        assert_eq!(view.column_count(), 3);
        assert_eq!(view.cell_text(0, 2), "1");
        assert_eq!(view.cell_text(1, 2), "0");

        // Reorder, then feed a table with an extra column: old order is kept
        // and the new column is appended.
        assert!(view.reorder_inner(2, 0));
        assert_eq!(view.column_order(), vec!["Sum", "A", "B"]);
        let mut next = ValueTable::new(vec!["A".into(), "B".into(), "Sum".into(), "C".into()]);
        next.add_values(
            &[
                DataValue::normal(0),
                DataValue::normal(1),
                DataValue::normal(1),
                DataValue::normal(1),
            ],
            "",
        );
        let mut next_info = info();
        next_info.push(ColumnInfo::new(Some(ValueFormat::Default), 1));
        view.apply_table(next, next_info, MeasurementMode::Step);
        assert_eq!(view.column_order(), vec!["Sum", "A", "B", "C"]);
        assert_eq!(view.cell_text(0, 0), "1");
        assert_eq!(view.cell_text(0, 3), "1");
    }

    #[test]
    fn csv_and_row_text_follow_display_order() {
        let mut view = DataTableView::new_inner(Language::En);
        view.apply_table(sample_table(), info(), MeasurementMode::Step);
        assert_eq!(
            view.csv_text(),
            "\"step\",\"A\",\"B\",\"Sum\"\n\"0\",\"1\",\"0\",\"1\"\n\"1\",\"1\",\"1\",\"0\"\n"
        );
        assert_eq!(view.row_text(0), "1\t0\t1");
        assert_eq!(view.copy_text(), view.csv_text());
        view.selected_row = Some(1);
        assert_eq!(view.copy_text(), "1\t1\t0");

        assert!(view.reorder_inner(0, 2));
        assert_eq!(view.column_order(), vec!["B", "Sum", "A"]);
        assert_eq!(
            view.csv_text(),
            "\"step\",\"B\",\"Sum\",\"A\"\n\"0\",\"0\",\"1\",\"1\"\n\"1\",\"1\",\"0\",\"1\"\n"
        );
        assert_eq!(view.row_text(0), "0\t1\t1");
        assert!(!view.reorder_inner(9, 0));
        assert!(!view.reorder_inner(0, 0));
    }

    #[test]
    fn csv_uses_column_info_formatting() {
        let mut view = DataTableView::new_inner(Language::En);
        let mut table = ValueTable::new(vec!["bus".into()]);
        table.add_values(&[DataValue::normal(0x1F)], "");
        view.apply_table(
            table,
            vec![ColumnInfo::new(Some(ValueFormat::Hex), 8)],
            MeasurementMode::Step,
        );
        assert_eq!(view.cell_text(0, 0), "1F");
        assert_eq!(view.csv_text(), "\"step\",\"bus\"\n\"0\",\"0x1F\"\n");
    }

    #[test]
    fn mode_change_clears_selection_and_clamps_rows() {
        let mut view = DataTableView::new_inner(Language::En);
        view.apply_table(sample_table(), info(), MeasurementMode::Step);
        view.selected_row = Some(1);
        view.apply_table(sample_table(), info(), MeasurementMode::MicroStep);
        assert_eq!(view.mode(), MeasurementMode::MicroStep);
        assert_eq!(view.selected_row(), None);

        view.selected_row = Some(99);
        view.clamp_selection();
        assert_eq!(view.selected_row(), Some(1));
        view.apply_table(
            ValueTable::new(vec!["A".into()]),
            vec![],
            MeasurementMode::MicroStep,
        );
        assert_eq!(view.selected_row(), None);
        assert_eq!(view.row_count(), 0);
    }
}
