//! Truth table editor view with a companion Karnaugh-map grid (2–6 inputs).

use gpui::{
    Div, ElementId, FontWeight, ParentElement, ScrollHandle, SharedString,
    StatefulInteractiveElement, Styled, UniformListScrollHandle, div, prelude::*, px, uniform_list,
};

use super::Handler;
use crate::i18n::{Language, t};
use crate::theme::Theme;
use crate::tokens::ThemeTokens;
use crate::widgets::{self, space, transparent};

/// A single cell value in a truth table or Karnaugh map.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BitValue {
    Zero,
    One,
    DontCare,
}

impl BitValue {
    pub fn label(self) -> &'static str {
        match self {
            BitValue::Zero => "0",
            BitValue::One => "1",
            BitValue::DontCare => "X",
        }
    }

    pub fn from_bool(value: bool) -> Self {
        if value { BitValue::One } else { BitValue::Zero }
    }

    pub fn as_bool(self) -> Option<bool> {
        match self {
            BitValue::Zero => Some(false),
            BitValue::One => Some(true),
            BitValue::DontCare => None,
        }
    }

    /// Cycles `0 → 1 → X → 0` (the `0`/`1`/`X` editing keys of the original
    /// table dialog).
    pub fn next(self) -> Self {
        match self {
            BitValue::Zero => BitValue::One,
            BitValue::One => BitValue::DontCare,
            BitValue::DontCare => BitValue::Zero,
        }
    }

    pub fn color(self, tokens: &ThemeTokens) -> gpui::Rgba {
        match self {
            BitValue::Zero => tokens.ink3,
            BitValue::One => tokens.accent,
            BitValue::DontCare => tokens.ink2,
        }
    }
}

/// One row of the truth table.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TruthRow {
    pub inputs: Vec<BitValue>,
    pub outputs: Vec<BitValue>,
}

impl TruthRow {
    pub fn new(inputs: Vec<BitValue>, outputs: Vec<BitValue>) -> Self {
        Self { inputs, outputs }
    }

    /// Binary input index when all inputs are `0`/`1`.
    pub fn input_index(&self) -> Option<usize> {
        bits_to_index(&self.inputs)
    }
}

/// Labels for the truth table view. `from_lang` fills the shared i18n keys;
/// callers override the remaining strings.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TruthTableLabels {
    pub title: String,
    pub empty: String,
    pub truth_table: String,
    pub karnaugh: String,
    pub inputs: String,
    pub outputs: String,
    pub output: String,
    pub fixed: String,
}

impl TruthTableLabels {
    pub fn from_lang(lang: Language) -> Self {
        Self {
            empty: t(lang, "palette.empty").to_owned(),
            ..Self::default()
        }
    }
}

/// Props accepted by [`render`] / [`render_with_handlers`].
#[derive(Clone, Debug)]
pub struct TruthTableProps {
    pub id: String,
    pub inputs: Vec<String>,
    pub outputs: Vec<String>,
    pub rows: Vec<TruthRow>,
    pub selected_row: Option<usize>,
    pub selected_input: Option<usize>,
    pub selected_cell: Option<(usize, usize)>,
    pub selected_output: usize,
    pub show_karnaugh: bool,
    pub labels: TruthTableLabels,
}

impl Default for TruthTableProps {
    fn default() -> Self {
        Self {
            id: "truth-table".to_owned(),
            inputs: Vec::new(),
            outputs: Vec::new(),
            rows: Vec::new(),
            selected_row: None,
            selected_input: None,
            selected_cell: None,
            selected_output: 0,
            show_karnaugh: true,
            labels: TruthTableLabels::default(),
        }
    }
}

/// Emitted when an input-variable header is clicked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InputClicked {
    pub index: usize,
}

/// Emitted when a truth-table row is clicked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RowClicked {
    pub index: usize,
}

/// Emitted when an output cell (truth table or K-map) is clicked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CellClicked {
    pub row: usize,
    pub output: usize,
}

/// Emitted when the K-map output selector changes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OutputSelected {
    pub index: usize,
}

/// Optional callbacks for the truth table view.
#[derive(Clone, Default)]
pub struct TruthTableHandlers {
    pub on_input: Option<Handler<InputClicked>>,
    pub on_row: Option<Handler<RowClicked>>,
    pub on_cell: Option<Handler<CellClicked>>,
    pub on_output: Option<Handler<OutputSelected>>,
}

/// Optional scroll handles for the truth table list. Passing handles lets the
/// caller read the scroll offsets (for example to map mouse positions to
/// cells) while the list itself stays virtualised.
#[derive(Clone, Default)]
pub struct TruthTableScroll {
    pub vertical: Option<UniformListScrollHandle>,
    pub horizontal: Option<ScrollHandle>,
}

/// One cell of a Karnaugh map.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KarnaughCell {
    pub row: usize,
    pub col: usize,
    pub input_index: Option<usize>,
    pub value: BitValue,
}

/// One Karnaugh-map grid (2–4 variables; 5–6 variables produce multiple grids
/// with the remaining variables fixed).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KarnaughGrid {
    pub fixed: Vec<(String, bool)>,
    pub row_vars: Vec<String>,
    pub col_vars: Vec<String>,
    pub row_codes: Vec<u32>,
    pub col_codes: Vec<u32>,
    pub cells: Vec<Vec<KarnaughCell>>,
}

// ---------------------------------------------------------------------------
// Pure helpers
// ---------------------------------------------------------------------------

/// Reflected binary Gray code sequence for `bits` variables.
pub fn gray_code(bits: usize) -> Vec<u32> {
    if bits > 16 {
        return Vec::new();
    }
    (0..(1u32 << bits)).map(|i| i ^ (i >> 1)).collect()
}

/// Binary label of a Gray-code value, MSB first, zero-padded to `bits`.
pub fn gray_label(code: u32, bits: usize) -> String {
    if bits == 0 {
        return String::new();
    }
    let mut out = String::with_capacity(bits);
    for shift in (0..bits).rev() {
        out.push(if (code >> shift) & 1 == 1 { '1' } else { '0' });
    }
    out
}

/// Splits `n` inputs into `(row_vars, col_vars)` for the K-map layout.
pub fn karnaugh_split(n: usize) -> (usize, usize) {
    match n {
        0 => (0, 0),
        1 => (0, 1),
        2 => (1, 1),
        3 => (1, 2),
        _ => (2, 2),
    }
}

/// Converts a bit vector (MSB first) into a binary index; `None` if any bit
/// is `X`.
pub fn bits_to_index(bits: &[BitValue]) -> Option<usize> {
    let mut index = 0usize;
    for bit in bits {
        let value = bit.as_bool()?;
        index = (index << 1) | usize::from(value);
    }
    Some(index)
}

/// Finds the row whose inputs equal `bits`.
pub fn find_row(rows: &[TruthRow], bits: &[BitValue]) -> Option<usize> {
    rows.iter().position(|row| row.inputs.as_slice() == bits)
}

/// Value of `output` for the row matching `bits` (`X` when absent).
pub fn cell_value(rows: &[TruthRow], bits: &[BitValue], output: usize) -> BitValue {
    find_row(rows, bits)
        .and_then(|index| rows[index].outputs.get(output).copied())
        .unwrap_or(BitValue::DontCare)
}

/// Builds the Karnaugh-map grids for `output`.
pub fn karnaugh_grids(inputs: &[String], rows: &[TruthRow], output: usize) -> Vec<KarnaughGrid> {
    let n = inputs.len();
    if n > 6 {
        return Vec::new();
    }
    let (row_bits, col_bits) = karnaugh_split(n);
    let extra_bits = n.saturating_sub(row_bits + col_bits);
    let row_vars = inputs[..row_bits].to_vec();
    let col_vars = inputs[row_bits..row_bits + col_bits].to_vec();
    let extra_vars = inputs[row_bits + col_bits..].to_vec();
    let row_codes = gray_code(row_bits);
    let col_codes = gray_code(col_bits);
    let mut grids = Vec::new();
    for combo in 0..(1u32 << extra_bits) {
        let mut fixed = Vec::with_capacity(extra_bits);
        for (index, var) in extra_vars.iter().enumerate() {
            let shift = extra_bits - 1 - index;
            fixed.push((var.clone(), (combo >> shift) & 1 == 1));
        }
        let mut cells = Vec::with_capacity(row_codes.len());
        for &row_code in &row_codes {
            let mut row_cells = Vec::with_capacity(col_codes.len());
            for (col_index, &col_code) in col_codes.iter().enumerate() {
                let mut bits = Vec::with_capacity(n);
                for shift in (0..row_bits).rev() {
                    bits.push(BitValue::from_bool((row_code >> shift) & 1 == 1));
                }
                for shift in (0..col_bits).rev() {
                    bits.push(BitValue::from_bool((col_code >> shift) & 1 == 1));
                }
                for (_, value) in &fixed {
                    bits.push(BitValue::from_bool(*value));
                }
                let input_index = find_row(rows, &bits);
                let value = input_index
                    .and_then(|index| rows[index].outputs.get(output).copied())
                    .unwrap_or(BitValue::DontCare);
                row_cells.push(KarnaughCell {
                    row: row_cells.len(),
                    col: col_index,
                    input_index,
                    value,
                });
            }
            cells.push(row_cells);
        }
        grids.push(KarnaughGrid {
            fixed,
            row_vars: row_vars.clone(),
            col_vars: col_vars.clone(),
            row_codes: row_codes.clone(),
            col_codes: col_codes.clone(),
            cells,
        });
    }
    grids
}

/// Row height of the truth table.
pub fn row_height(theme: &Theme) -> f32 {
    theme.layout.row
}

/// Width of one input / output column in the truth table.
pub fn column_width(theme: &Theme) -> f32 {
    theme.layout.control * 2.0
}

/// Total width of the table header and rows for `columns` columns.
pub fn table_content_width(theme: &Theme, columns: usize) -> f32 {
    space::S2 * 2.0 + columns as f32 * column_width(theme)
}

/// Size of one Karnaugh-map cell.
pub fn kmap_cell_size(theme: &Theme) -> f32 {
    theme.layout.control + space::S3
}

/// Width of a K-map grid (row header + columns).
pub fn kmap_grid_width(theme: &Theme, grid: &KarnaughGrid) -> f32 {
    (grid.col_codes.len() as f32 + 1.0) * kmap_cell_size(theme)
}

/// Height of a K-map grid (column header + rows).
pub fn kmap_grid_height(theme: &Theme, grid: &KarnaughGrid) -> f32 {
    (grid.row_codes.len() as f32 + 1.0) * kmap_cell_size(theme)
}

/// Renders the truth table + Karnaugh map without callbacks.
pub fn render(theme: &Theme, props: &TruthTableProps) -> Div {
    render_with_handlers(theme, props, TruthTableHandlers::default())
}

/// Renders the truth table + Karnaugh map with optional callbacks.
pub fn render_with_handlers(
    theme: &Theme,
    props: &TruthTableProps,
    handlers: TruthTableHandlers,
) -> Div {
    render_with_handlers_and_scroll(theme, props, handlers, &TruthTableScroll::default())
}

/// Renders the truth table + Karnaugh map with callbacks and scroll handles.
pub fn render_with_handlers_and_scroll(
    theme: &Theme,
    props: &TruthTableProps,
    handlers: TruthTableHandlers,
    scroll: &TruthTableScroll,
) -> Div {
    let tokens = &theme.tokens;
    let root = div()
        .flex()
        .flex_col()
        .size_full()
        .bg(tokens.bg)
        .text_color(tokens.ink)
        .child(render_header(theme, props, &handlers));
    if props.rows.is_empty() {
        return root.child(div().flex_1().flex().items_center().justify_center().child(
            widgets::empty_state(theme, props.labels.empty.clone(), None),
        ));
    }
    let grids = if props.show_karnaugh {
        karnaugh_grids(&props.inputs, &props.rows, props.selected_output)
    } else {
        Vec::new()
    };
    let mut body = div()
        .flex()
        .flex_row()
        .items_start()
        .gap(px(space::S3))
        .flex_1()
        .min_h(px(0.))
        .p(px(space::S3))
        .child(render_table(theme, props, &handlers, scroll));
    if !grids.is_empty() {
        body = body.child(render_karnaugh(theme, props, &grids, &handlers));
    }
    root.child(body)
}

fn render_header(theme: &Theme, props: &TruthTableProps, handlers: &TruthTableHandlers) -> Div {
    let tokens = &theme.tokens;
    let labels = &props.labels;
    let mut left = div().flex().flex_row().items_center().gap(px(space::S2));
    if !labels.title.is_empty() {
        left = left.child(
            div()
                .text_size(px(theme.sizes.sm))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(tokens.ink)
                .whitespace_nowrap()
                .child(labels.title.clone()),
        );
    }
    left = left.child(
        div()
            .font_family(theme.fonts.mono.clone())
            .text_size(px(theme.sizes.xs))
            .text_color(tokens.ink3)
            .whitespace_nowrap()
            .child(format!(
                "{} \u{00d7} {}",
                props.inputs.len(),
                props.outputs.len()
            )),
    );
    let mut right = div().flex().flex_row().items_center().gap(px(space::S2));
    if props.outputs.len() > 1 {
        if !labels.output.is_empty() {
            right = right.child(
                div()
                    .text_size(px(theme.sizes.xs))
                    .text_color(tokens.ink2)
                    .child(labels.output.clone()),
            );
        }
        let names: Vec<SharedString> = props
            .outputs
            .iter()
            .map(|name| SharedString::from(name.clone()))
            .collect();
        let callback = handlers.on_output.clone();
        let selected = props.selected_output.min(props.outputs.len() - 1);
        right = right.child(widgets::segmented_control(
            theme,
            ElementId::Name(SharedString::from(format!("{}-outputs", props.id))),
            &names,
            selected,
            widgets::ControlState::new(),
            None,
            move |event, window, cx| {
                if let Some(callback) = &callback {
                    callback(&OutputSelected { index: event.0 }, window, cx);
                }
            },
        ));
    }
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
        .child(left)
        .child(right)
}

fn render_table(
    theme: &Theme,
    props: &TruthTableProps,
    handlers: &TruthTableHandlers,
    scroll: &TruthTableScroll,
) -> Div {
    let tokens = &theme.tokens;
    let labels = &props.labels;
    let row_h = row_height(theme);
    let col_w = column_width(theme);
    let content_w = table_content_width(theme, props.inputs.len() + props.outputs.len());
    let mut header = div()
        .flex()
        .flex_row()
        .items_center()
        .flex_shrink_0()
        .w(px(content_w))
        .h(px(row_h))
        .px(px(space::S2))
        .bg(tokens.raised)
        .border_b_1()
        .border_color(tokens.line)
        .text_size(px(theme.sizes.xs))
        .text_color(tokens.ink2);
    for (input_index, input) in props.inputs.iter().enumerate() {
        let selected = props.selected_input == Some(input_index);
        let mut cell = div()
            .id(ElementId::named_usize(
                SharedString::from(format!("{}-input", props.id)),
                input_index,
            ))
            .w(px(col_w))
            .flex_shrink_0()
            .text_center()
            .rounded(px(theme.radii.xs))
            .font_family(theme.fonts.mono.clone())
            .truncate()
            .text_color(if selected { tokens.accent } else { tokens.ink2 })
            .bg(if selected {
                tokens.accent_soft
            } else {
                transparent(tokens.raised)
            })
            .child(input.clone());
        if let Some(callback) = &handlers.on_input {
            let callback = callback.clone();
            cell = cell.cursor_pointer().on_click(move |_, window, cx| {
                cx.stop_propagation();
                callback(&InputClicked { index: input_index }, window, cx);
            });
        }
        header = header.child(cell);
    }
    for output in &props.outputs {
        header = header.child(
            div()
                .w(px(col_w))
                .flex_shrink_0()
                .text_center()
                .font_family(theme.fonts.mono.clone())
                .truncate()
                .child(output.clone()),
        );
    }

    let theme_rows = theme.clone();
    let props_rows = props.clone();
    let handlers_rows = handlers.clone();
    let list = uniform_list(
        ElementId::Name(SharedString::from(format!("{}-rows", props.id))),
        props.rows.len(),
        move |range, _window, _cx| {
            let theme = &theme_rows;
            let tokens = &theme.tokens;
            let row_h = row_height(theme);
            let col_w = column_width(theme);
            let mut rows = Vec::with_capacity(range.len());
            for row_index in range {
                let row = &props_rows.rows[row_index];
                let selected = props_rows.selected_row == Some(row_index);
                let clear = transparent(tokens.surface);
                let mut row_el = div()
                    .id(ElementId::named_usize(
                        SharedString::from(format!("{}-row", props_rows.id)),
                        row_index,
                    ))
                    .flex()
                    .flex_row()
                    .items_center()
                    .h(px(row_h))
                    .px(px(space::S2))
                    .bg(if selected { tokens.accent_soft } else { clear })
                    .border_l_2()
                    .border_color(if selected { tokens.accent } else { clear })
                    .cursor_pointer()
                    .hover(|style| style.bg(tokens.hover));
                for bit in &row.inputs {
                    row_el = row_el.child(
                        div()
                            .w(px(col_w))
                            .flex_shrink_0()
                            .text_center()
                            .font_family(theme.fonts.mono.clone())
                            .text_size(px(theme.sizes.xs))
                            .font_weight(if *bit == BitValue::One {
                                FontWeight::SEMIBOLD
                            } else {
                                FontWeight::MEDIUM
                            })
                            .text_color(bit.color(tokens))
                            .child(bit.label().to_owned()),
                    );
                }
                for (output_index, bit) in row.outputs.iter().enumerate() {
                    let cell_selected = props_rows.selected_cell == Some((row_index, output_index));
                    let mut cell = div()
                        .id(ElementId::named_usize(
                            SharedString::from(format!("{}-cell", props_rows.id)),
                            row_index * props_rows.outputs.len().max(1) + output_index,
                        ))
                        .w(px(col_w))
                        .flex_shrink_0()
                        .flex()
                        .flex_row()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .child(
                            div()
                                .px(px(space::S1))
                                .rounded(px(theme.radii.xs))
                                .border_1()
                                .border_color(if cell_selected {
                                    tokens.accent
                                } else {
                                    transparent(tokens.surface)
                                })
                                .bg(if cell_selected {
                                    tokens.accent_soft
                                } else {
                                    transparent(tokens.surface)
                                })
                                .font_family(theme.fonts.mono.clone())
                                .text_size(px(theme.sizes.xs))
                                .font_weight(if *bit == BitValue::One {
                                    FontWeight::SEMIBOLD
                                } else {
                                    FontWeight::MEDIUM
                                })
                                .text_color(bit.color(tokens))
                                .child(bit.label().to_owned()),
                        );
                    if let Some(callback) = &handlers_rows.on_cell {
                        let callback = callback.clone();
                        cell = cell.on_click(move |_, window, cx| {
                            cx.stop_propagation();
                            callback(
                                &CellClicked {
                                    row: row_index,
                                    output: output_index,
                                },
                                window,
                                cx,
                            );
                        });
                    }
                    row_el = row_el.child(cell);
                }
                if let Some(callback) = &handlers_rows.on_row {
                    let callback = callback.clone();
                    row_el = row_el.on_click(move |_, window, cx| {
                        callback(&RowClicked { index: row_index }, window, cx);
                    });
                }
                rows.push(div().border_b_1().border_color(tokens.line).child(row_el));
            }
            rows
        },
    )
    .w(px(content_w))
    .flex_1()
    .min_h(px(0.));
    let list = if let Some(handle) = &scroll.vertical {
        list.track_scroll(handle)
    } else {
        list
    };

    let mut hscroll = div()
        .id(ElementId::Name(SharedString::from(format!(
            "{}-hscroll",
            props.id
        ))))
        .flex()
        .flex_col()
        .flex_1()
        .min_h(px(0.))
        .min_w(px(0.))
        .overflow_x_scroll()
        .restrict_scroll_to_axis();
    if let Some(handle) = &scroll.horizontal {
        hscroll = hscroll.track_scroll(handle);
    }
    hscroll = hscroll.child(header).child(list);

    div()
        .flex()
        .flex_col()
        .flex_1()
        .min_w(px(0.))
        .self_stretch()
        .bg(tokens.surface)
        .border_1()
        .border_color(tokens.line)
        .rounded(px(theme.radii.md))
        .overflow_hidden()
        .child(widgets::section_header(
            theme,
            if labels.truth_table.is_empty() {
                labels.title.clone()
            } else {
                labels.truth_table.clone()
            },
            None,
        ))
        .child(hscroll)
}

fn render_karnaugh(
    theme: &Theme,
    props: &TruthTableProps,
    grids: &[KarnaughGrid],
    handlers: &TruthTableHandlers,
) -> Div {
    let tokens = &theme.tokens;
    let labels = &props.labels;
    let output_name = props
        .outputs
        .get(props.selected_output)
        .cloned()
        .unwrap_or_default();
    let mut pane = div()
        .flex()
        .flex_col()
        .flex_shrink_0()
        .bg(tokens.surface)
        .border_1()
        .border_color(tokens.line)
        .rounded(px(theme.radii.md))
        .overflow_hidden()
        .child(widgets::section_header(
            theme,
            if labels.karnaugh.is_empty() {
                labels.title.clone()
            } else {
                labels.karnaugh.clone()
            },
            if output_name.is_empty() {
                None
            } else {
                Some(output_name.as_str())
            },
        ));
    let mut grids_row = div()
        .flex()
        .flex_row()
        .flex_wrap()
        .items_start()
        .gap(px(space::S3))
        .p(px(space::S3));
    for grid in grids {
        grids_row = grids_row.child(render_grid(theme, props, grid, handlers));
    }
    pane = pane.child(grids_row);
    pane
}

fn render_grid(
    theme: &Theme,
    props: &TruthTableProps,
    grid: &KarnaughGrid,
    handlers: &TruthTableHandlers,
) -> Div {
    let tokens = &theme.tokens;
    let labels = &props.labels;
    let cell = kmap_cell_size(theme);
    let mut column = div().flex().flex_col().gap(px(space::S1));
    if !grid.fixed.is_empty() {
        let fixed_text = grid
            .fixed
            .iter()
            .map(|(name, value)| format!("{name}={}", if *value { "1" } else { "0" }))
            .collect::<Vec<_>>()
            .join(", ");
        let prefix = if labels.fixed.is_empty() {
            String::new()
        } else {
            format!("{} ", labels.fixed)
        };
        column = column.child(
            div()
                .font_family(theme.fonts.mono.clone())
                .text_size(px(theme.sizes.xs))
                .text_color(tokens.ink2)
                .child(format!("{prefix}{fixed_text}")),
        );
    }
    let row_header = grid.row_vars.join("");
    let col_header = grid.col_vars.join("");
    let corner = if row_header.is_empty() && col_header.is_empty() {
        String::new()
    } else if row_header.is_empty() {
        col_header.clone()
    } else if col_header.is_empty() {
        row_header.clone()
    } else {
        format!("{row_header}\\{col_header}")
    };
    let mut header_row = div().flex().flex_row().child(
        div()
            .flex()
            .flex_row()
            .items_center()
            .justify_center()
            .size(px(cell))
            .font_family(theme.fonts.mono.clone())
            .text_size(px(theme.sizes.xs))
            .text_color(tokens.ink3)
            .child(corner),
    );
    for &code in &grid.col_codes {
        header_row = header_row.child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .justify_center()
                .size(px(cell))
                .font_family(theme.fonts.mono.clone())
                .text_size(px(theme.sizes.xs))
                .text_color(tokens.ink2)
                .child(gray_label(code, grid.col_vars.len())),
        );
    }
    let mut table = div()
        .flex()
        .flex_col()
        .border_1()
        .border_color(tokens.line)
        .rounded(px(theme.radii.sm))
        .overflow_hidden()
        .child(header_row);
    for (row_index, &row_code) in grid.row_codes.iter().enumerate() {
        let mut row = div().flex().flex_row().child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .justify_center()
                .size(px(cell))
                .bg(tokens.raised)
                .border_t_1()
                .border_r_1()
                .border_color(tokens.line)
                .font_family(theme.fonts.mono.clone())
                .text_size(px(theme.sizes.xs))
                .text_color(tokens.ink2)
                .child(gray_label(row_code, grid.row_vars.len())),
        );
        for (col_index, kcell) in grid.cells[row_index].iter().enumerate() {
            let selected = kcell.input_index.is_some()
                && props.selected_cell
                    == Some((kcell.input_index.unwrap_or(0), props.selected_output));
            let mut cell_el = div()
                .id(ElementId::named_usize(
                    SharedString::from(format!("{}-kmap", props.id)),
                    row_index * grid.col_codes.len().max(1) + col_index,
                ))
                .flex()
                .flex_row()
                .items_center()
                .justify_center()
                .size(px(cell))
                .bg(if selected {
                    tokens.accent_soft
                } else if (row_index + col_index) % 2 == 0 {
                    tokens.surface
                } else {
                    tokens.raised
                })
                .border_t_1()
                .border_l_1()
                .border_color(if selected { tokens.accent } else { tokens.line })
                .font_family(theme.fonts.mono.clone())
                .text_size(px(theme.sizes.sm))
                .font_weight(if kcell.value == BitValue::One {
                    FontWeight::SEMIBOLD
                } else {
                    FontWeight::MEDIUM
                })
                .text_color(kcell.value.color(tokens))
                .hover(|style| style.bg(tokens.hover))
                .child(kcell.value.label().to_owned());
            if let (Some(input_index), Some(callback)) =
                (kcell.input_index, handlers.on_cell.clone())
            {
                let selected_output = props.selected_output;
                cell_el = cell_el.cursor_pointer().on_click(move |_, window, cx| {
                    callback(
                        &CellClicked {
                            row: input_index,
                            output: selected_output,
                        },
                        window,
                        cx,
                    );
                });
            }
            row = row.child(cell_el);
        }
        table = table.child(row);
    }
    column = column.child(table);
    column
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tokens::ThemeId;

    fn theme() -> Theme {
        Theme::from_id(ThemeId::ClearLight)
    }

    fn and_rows() -> Vec<TruthRow> {
        vec![
            TruthRow::new(vec![BitValue::Zero, BitValue::Zero], vec![BitValue::Zero]),
            TruthRow::new(vec![BitValue::Zero, BitValue::One], vec![BitValue::Zero]),
            TruthRow::new(vec![BitValue::One, BitValue::Zero], vec![BitValue::Zero]),
            TruthRow::new(vec![BitValue::One, BitValue::One], vec![BitValue::One]),
        ]
    }

    #[test]
    fn gray_code_sequences() {
        assert_eq!(gray_code(0), vec![0]);
        assert_eq!(gray_code(1), vec![0, 1]);
        assert_eq!(gray_code(2), vec![0, 1, 3, 2]);
        assert_eq!(gray_code(3), vec![0, 1, 3, 2, 6, 7, 5, 4]);
        assert_eq!(gray_code(4).len(), 16);
        // Adjacent codes differ in exactly one bit.
        for pair in gray_code(4).windows(2) {
            assert_eq!((pair[0] ^ pair[1]).count_ones(), 1);
        }
        assert!(gray_code(17).is_empty());
    }

    #[test]
    fn gray_labels_are_zero_padded_msb_first() {
        assert_eq!(gray_label(0, 2), "00");
        assert_eq!(gray_label(1, 2), "01");
        assert_eq!(gray_label(3, 2), "11");
        assert_eq!(gray_label(2, 2), "10");
        assert_eq!(gray_label(0, 0), "");
        assert_eq!(gray_label(5, 3), "101");
    }

    #[test]
    fn karnaugh_split_covers_0_to_6_variables() {
        assert_eq!(karnaugh_split(0), (0, 0));
        assert_eq!(karnaugh_split(1), (0, 1));
        assert_eq!(karnaugh_split(2), (1, 1));
        assert_eq!(karnaugh_split(3), (1, 2));
        assert_eq!(karnaugh_split(4), (2, 2));
        assert_eq!(karnaugh_split(5), (2, 2));
        assert_eq!(karnaugh_split(6), (2, 2));
    }

    #[test]
    fn bit_values_cycle_and_convert() {
        assert_eq!(BitValue::Zero.next(), BitValue::One);
        assert_eq!(BitValue::One.next(), BitValue::DontCare);
        assert_eq!(BitValue::DontCare.next(), BitValue::Zero);
        assert_eq!(BitValue::from_bool(true), BitValue::One);
        assert_eq!(BitValue::from_bool(false), BitValue::Zero);
        assert_eq!(BitValue::One.as_bool(), Some(true));
        assert_eq!(BitValue::DontCare.as_bool(), None);
        assert_eq!(BitValue::Zero.label(), "0");
        assert_eq!(BitValue::One.label(), "1");
        assert_eq!(BitValue::DontCare.label(), "X");
    }

    #[test]
    fn bits_to_index_and_row_lookup() {
        assert_eq!(
            bits_to_index(&[BitValue::Zero, BitValue::One, BitValue::One]),
            Some(3)
        );
        assert_eq!(bits_to_index(&[BitValue::One, BitValue::DontCare]), None);
        assert_eq!(bits_to_index(&[]), Some(0));
        let rows = and_rows();
        assert_eq!(find_row(&rows, &[BitValue::One, BitValue::One]), Some(3));
        assert_eq!(
            cell_value(&rows, &[BitValue::One, BitValue::One], 0),
            BitValue::One
        );
        assert_eq!(
            cell_value(&rows, &[BitValue::One, BitValue::Zero], 0),
            BitValue::Zero
        );
        assert_eq!(
            cell_value(&rows, &[BitValue::One, BitValue::DontCare], 0),
            BitValue::DontCare
        );
    }

    #[test]
    fn karnaugh_grid_for_two_inputs() {
        let inputs = vec!["A".to_owned(), "B".to_owned()];
        let rows = and_rows();
        let grids = karnaugh_grids(&inputs, &rows, 0);
        assert_eq!(grids.len(), 1);
        let grid = &grids[0];
        assert_eq!(grid.row_vars, vec!["A".to_owned()]);
        assert_eq!(grid.col_vars, vec!["B".to_owned()]);
        assert_eq!(grid.row_codes, vec![0, 1]);
        assert_eq!(grid.col_codes, vec![0, 1]);
        assert_eq!(grid.cells.len(), 2);
        assert_eq!(grid.cells[0].len(), 2);
        // Rows are A = 0, 1; columns are B = 0, 1.
        assert_eq!(grid.cells[0][0].value, BitValue::Zero);
        assert_eq!(grid.cells[0][1].value, BitValue::Zero);
        assert_eq!(grid.cells[1][0].value, BitValue::Zero);
        assert_eq!(grid.cells[1][1].value, BitValue::One);
        assert_eq!(grid.cells[1][0].input_index, Some(2));
        assert_eq!(grid.cells[1][1].input_index, Some(3));
    }

    #[test]
    fn karnaugh_grids_for_five_and_six_inputs() {
        let inputs5: Vec<String> = ["A", "B", "C", "D", "E"]
            .iter()
            .map(|s| (*s).to_owned())
            .collect();
        let rows5: Vec<TruthRow> = (0..32)
            .map(|index| {
                let bits: Vec<BitValue> = (0..5)
                    .rev()
                    .map(|shift| BitValue::from_bool((index >> shift) & 1 == 1))
                    .collect();
                let out = if index == 31 {
                    BitValue::One
                } else {
                    BitValue::Zero
                };
                TruthRow::new(bits, vec![out])
            })
            .collect();
        let grids = karnaugh_grids(&inputs5, &rows5, 0);
        assert_eq!(grids.len(), 2);
        assert_eq!(grids[0].fixed, vec![("E".to_owned(), false)]);
        assert_eq!(grids[1].fixed, vec![("E".to_owned(), true)]);
        assert_eq!(grids[0].cells.len(), 4);
        assert_eq!(grids[0].cells[0].len(), 4);
        // E=1, A=B=C=D=1 sits at Gray index 2 (code 3) in both axes.
        assert_eq!(grids[1].cells[2][2].value, BitValue::One);

        let inputs6: Vec<String> = ["A", "B", "C", "D", "E", "F"]
            .iter()
            .map(|s| (*s).to_owned())
            .collect();
        let rows6: Vec<TruthRow> = (0..64)
            .map(|index| {
                let bits: Vec<BitValue> = (0..6)
                    .rev()
                    .map(|shift| BitValue::from_bool((index >> shift) & 1 == 1))
                    .collect();
                TruthRow::new(bits, vec![BitValue::Zero])
            })
            .collect();
        let grids = karnaugh_grids(&inputs6, &rows6, 0);
        assert_eq!(grids.len(), 4);
        assert_eq!(grids[0].fixed.len(), 2);
        assert_eq!(
            grids[3].fixed,
            vec![("E".to_owned(), true), ("F".to_owned(), true)]
        );

        let inputs7: Vec<String> = ["A", "B", "C", "D", "E", "F", "G"]
            .iter()
            .map(|s| (*s).to_owned())
            .collect();
        assert!(karnaugh_grids(&inputs7, &rows6, 0).is_empty());
    }

    #[test]
    fn karnaugh_handles_missing_rows_and_dont_care_inputs() {
        let inputs = vec!["A".to_owned(), "B".to_owned()];
        let rows = vec![
            TruthRow::new(vec![BitValue::Zero, BitValue::Zero], vec![BitValue::One]),
            TruthRow::new(
                vec![BitValue::DontCare, BitValue::Zero],
                vec![BitValue::One],
            ),
        ];
        let grids = karnaugh_grids(&inputs, &rows, 0);
        assert_eq!(grids[0].cells[0][0].value, BitValue::One);
        assert_eq!(grids[0].cells[0][1].value, BitValue::DontCare);
        assert_eq!(grids[0].cells[1][0].value, BitValue::DontCare);
        assert_eq!(grids[0].cells[1][1].value, BitValue::DontCare);
    }

    #[test]
    fn layout_metrics_derive_from_theme() {
        let t = theme();
        assert_eq!(row_height(&t), t.layout.row);
        assert_eq!(column_width(&t), t.layout.control * 2.0);
        assert_eq!(kmap_cell_size(&t), t.layout.control + space::S3);
        assert_eq!(
            table_content_width(&t, 3),
            space::S2 * 2.0 + 3.0 * column_width(&t)
        );
        let inputs = vec!["A".to_owned(), "B".to_owned()];
        let grids = karnaugh_grids(&inputs, &and_rows(), 0);
        assert_eq!(kmap_grid_width(&t, &grids[0]), 3.0 * kmap_cell_size(&t));
        assert_eq!(kmap_grid_height(&t, &grids[0]), 3.0 * kmap_cell_size(&t));
    }

    #[test]
    fn bit_colors_follow_theme_tokens() {
        let t = theme();
        assert_eq!(BitValue::Zero.color(&t.tokens), t.tokens.ink3);
        assert_eq!(BitValue::One.color(&t.tokens), t.tokens.accent);
        assert_eq!(BitValue::DontCare.color(&t.tokens), t.tokens.ink2);
    }

    #[test]
    fn labels_use_i18n_defaults() {
        let zh = TruthTableLabels::from_lang(Language::Zh);
        assert_eq!(zh.empty, t(Language::Zh, "palette.empty"));
        let en = TruthTableLabels::from_lang(Language::En);
        assert_eq!(en.empty, t(Language::En, "palette.empty"));
    }
}
