//! Truth table editor view with a companion Karnaugh-map grid (2–6 inputs).

use gpui::{
    App, Bounds, ClickEvent, Div, ElementId, FontWeight, MouseButton, ParentElement, Pixels, Rgba,
    ScrollHandle, SharedString, StatefulInteractiveElement, Styled, UniformListScrollHandle,
    Window, canvas, div, point, prelude::*, px, size, uniform_list,
};

use super::Handler;
use super::paint;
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
    pub kmap_hint: String,
    pub new_combinatorial: String,
    pub new_sequential: String,
    pub new_bidirectional: String,
    pub reorder_inputs: String,
    pub reorder_outputs: String,
    pub move_left: String,
    pub move_right: String,
    pub delete_input: String,
    pub delete_output: String,
}

impl TruthTableLabels {
    pub fn from_lang(lang: Language) -> Self {
        Self {
            empty: t(lang, "palette.empty").to_owned(),
            new_combinatorial: t(lang, "truth.new_combinatorial").to_owned(),
            new_sequential: t(lang, "truth.new_sequential").to_owned(),
            new_bidirectional: t(lang, "truth.new_bidirectional").to_owned(),
            reorder_inputs: t(lang, "truth.reorder_inputs").to_owned(),
            reorder_outputs: t(lang, "truth.reorder_outputs").to_owned(),
            move_left: t(lang, "truth.move_left").to_owned(),
            move_right: t(lang, "truth.move_right").to_owned(),
            delete_input: t(lang, "truth.remove_input").to_owned(),
            delete_output: t(lang, "truth.remove_output").to_owned(),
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

/// Emitted when a Karnaugh-map cell is clicked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KmapCellClicked {
    /// Truth-table row index of the clicked cell.
    pub row: usize,
    /// Selected output column.
    pub output: usize,
    /// Grid index (0 for 2–4 variables; 0..3 for 5–6 variables).
    pub grid: usize,
    /// Row inside the grid.
    pub cell_row: usize,
    /// Column inside the grid.
    pub cell_col: usize,
}

/// Emitted when a Karnaugh-map variable header is clicked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KmapVarClicked {
    /// Original variable index.
    pub var: usize,
    /// Current inversion flag of the header.
    pub invert: bool,
    /// Layout position of the header.
    pub position: usize,
    /// True on a double click.
    pub double: bool,
}

/// Emitted when a Karnaugh-map variable header drag starts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KmapVarDragStart {
    pub var: usize,
    pub invert: bool,
    pub position: usize,
}

/// Emitted when a dragged Karnaugh-map variable is dropped on another header.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KmapVarSwap {
    pub from_var: usize,
    pub from_invert: bool,
    pub to_var: usize,
    pub to_invert: bool,
}

/// Emitted when a Karnaugh-map variable drag is cancelled.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KmapVarDragCancel;

/// Optional callbacks for the truth table view.
#[derive(Clone, Default)]
pub struct TruthTableHandlers {
    pub on_input: Option<Handler<InputClicked>>,
    pub on_row: Option<Handler<RowClicked>>,
    pub on_cell: Option<Handler<CellClicked>>,
    pub on_output: Option<Handler<OutputSelected>>,
    pub on_kmap_cell: Option<Handler<KmapCellClicked>>,
    pub on_kmap_var_click: Option<Handler<KmapVarClicked>>,
    pub on_kmap_var_drag_start: Option<Handler<KmapVarDragStart>>,
    pub on_kmap_var_swap: Option<Handler<KmapVarSwap>>,
    pub on_kmap_var_cancel: Option<Handler<KmapVarDragCancel>>,
}

/// Kind of table created by the "new table" actions.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TruthTableKind {
    Combinatorial,
    Sequential,
    Bidirectional,
}

impl TruthTableKind {
    fn key(self) -> &'static str {
        match self {
            TruthTableKind::Combinatorial => "combinatorial",
            TruthTableKind::Sequential => "sequential",
            TruthTableKind::Bidirectional => "bidirectional",
        }
    }
}

/// Emitted when a new-table button is clicked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NewTableRequested {
    pub kind: TruthTableKind,
}

/// Emitted when an input column is moved left or right.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReorderInputsRequested {
    /// New order as original input indices.
    pub order: Vec<usize>,
}

/// Emitted when an output column is moved left or right.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReorderOutputsRequested {
    /// New order as original output indices.
    pub order: Vec<usize>,
}

/// Emitted when an input column is deleted from the reorder bar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DeleteInputRequested {
    pub index: usize,
}

/// Emitted when an output column is deleted from the reorder bar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DeleteOutputRequested {
    pub index: usize,
}

/// Optional UI affordances for the truth table view. All flags default to
/// `false`, so existing callers keep the plain table layout.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TruthTableActions {
    /// Show the "new combinatorial / sequential / bidirectional" buttons in
    /// the header.
    pub show_new_buttons: bool,
    /// Show the input reorder bar above the table.
    pub reorder_inputs: bool,
    /// Show the output reorder bar above the table.
    pub reorder_outputs: bool,
}

/// Optional callbacks for the actions in [`TruthTableActions`].
#[derive(Clone, Default)]
pub struct TruthTableActionHandlers {
    pub on_new_table: Option<Handler<NewTableRequested>>,
    pub on_reorder_inputs: Option<Handler<ReorderInputsRequested>>,
    pub on_reorder_outputs: Option<Handler<ReorderOutputsRequested>>,
    pub on_delete_input: Option<Handler<DeleteInputRequested>>,
    pub on_delete_output: Option<Handler<DeleteOutputRequested>>,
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

/// Layout of a Karnaugh map: variable order and inversion per layout position.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct KarnaughLayout {
    pub order: Vec<usize>,
    pub invert: Vec<bool>,
}

impl KarnaughLayout {
    pub fn identity(n: usize) -> Self {
        Self {
            order: (0..n).collect(),
            invert: vec![false; n],
        }
    }

    pub fn new(order: Vec<usize>, invert: Vec<bool>) -> Self {
        Self { order, invert }
    }

    /// Returns a valid layout for `n` variables, falling back to the identity
    /// order when the stored order is missing or not a permutation.
    pub fn normalized(&self, n: usize) -> Self {
        let valid_order = self.order.len() == n && {
            let mut seen = vec![false; n];
            self.order
                .iter()
                .all(|&var| var < n && !std::mem::replace(&mut seen[var], true))
        };
        if !valid_order {
            return Self::identity(n);
        }
        let invert = if self.invert.len() == n {
            self.invert.clone()
        } else {
            vec![false; n]
        };
        Self {
            order: self.order.clone(),
            invert,
        }
    }

    pub fn position_of(&self, var: usize) -> Option<usize> {
        self.order.iter().position(|&v| v == var)
    }

    pub fn var_at(&self, pos: usize) -> Option<usize> {
        self.order.get(pos).copied()
    }

    pub fn invert_at(&self, pos: usize) -> bool {
        self.invert.get(pos).copied().unwrap_or(false)
    }

    pub fn swap_positions(&mut self, a: usize, b: usize) -> bool {
        if a == b || a >= self.order.len() || b >= self.order.len() {
            return false;
        }
        self.order.swap(a, b);
        true
    }

    pub fn toggle_invert(&mut self, pos: usize) -> bool {
        if let Some(flag) = self.invert.get_mut(pos) {
            *flag = !*flag;
            true
        } else {
            false
        }
    }

    /// Java `MapLayout.swapByDragAndDrop` semantics: swaps the two variables
    /// and toggles the destination inversion when the flags differ.
    pub fn swap_by_drag(
        &mut self,
        start_var: usize,
        start_invert: bool,
        end_var: usize,
        end_invert: bool,
    ) -> bool {
        if start_var == end_var && start_invert == end_invert {
            return false;
        }
        let (Some(start_pos), Some(end_pos)) =
            (self.position_of(start_var), self.position_of(end_var))
        else {
            return false;
        };
        if start_pos != end_pos {
            self.order.swap(start_pos, end_pos);
        }
        if start_invert != end_invert && end_pos < self.invert.len() {
            self.invert[end_pos] = !self.invert[end_pos];
        }
        true
    }
}

/// One cover (group) of a Karnaugh map, ready for rendering.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct KarnaughCover {
    pub cells: Vec<(usize, usize)>,
    /// Bounding box `(row, col, width, height)`.
    pub pos: (usize, usize, usize, usize),
    pub inset: usize,
    pub color_index: usize,
    pub disconnected: bool,
    pub only_edges: bool,
    pub vertical_divided: bool,
}

impl KarnaughCover {
    pub fn row(&self) -> usize {
        self.pos.0
    }

    pub fn col(&self) -> usize {
        self.pos.1
    }

    pub fn width(&self) -> usize {
        self.pos.2
    }

    pub fn height(&self) -> usize {
        self.pos.3
    }
}

/// Karnaugh-map rendering options passed to [`render_with_kmap`].
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct KarnaughProps {
    pub layout: KarnaughLayout,
    /// Covers per grid (indexed like the grids returned by
    /// [`karnaugh_grids_with_layout`]).
    pub covers: Vec<Vec<KarnaughCover>>,
    /// Selected variable (original variable index) for click-to-swap.
    pub selected_var: Option<usize>,
    /// Variable currently being dragged as `(variable index, invert)`.
    pub drag_var: Option<(usize, bool)>,
}

/// Number of distinct cover colors cycled by [`kmap_cover_color`].
pub const KMAP_COVER_COLOR_COUNT: usize = 8;
/// Cell offset used when drawing the two halves of a disconnected cover.
const KMAP_COVER_SPLIT_OFFSET_CELLS: f32 = 3.0;
/// Size in cells of each corner rectangle of an `onlyEdges` cover.
const KMAP_COVER_EDGE_SIZE_CELLS: f32 = 2.0;
/// Frame thickness is applied on both sides of a cover outline.
const KMAP_COVER_FRAME_SIDES: f32 = 2.0;
/// Maximum corner radius as a fraction of the shorter side.
const KMAP_COVER_RADIUS_RATIO: f32 = 0.5;

/// Theme-token color for a cover color index (no raw palette values).
pub fn kmap_cover_color(tokens: &ThemeTokens, index: usize) -> Rgba {
    match index % KMAP_COVER_COLOR_COUNT {
        0 => tokens.accent,
        1 => tokens.ok,
        2 => tokens.warn,
        3 => tokens.info,
        4 => tokens.err,
        5 => tokens.bus,
        6 => tokens.wire_hi,
        _ => tokens.wire_lo,
    }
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

/// Returns the identity order `0..len` with positions `from` and `to` swapped.
pub fn reorder_order(len: usize, from: usize, to: usize) -> Vec<usize> {
    let mut order: Vec<usize> = (0..len).collect();
    if from < len && to < len && from != to {
        order.swap(from, to);
    }
    order
}

/// Returns the new column order after moving `index` by `delta` positions, or
/// `None` when the move would leave the table or is a no-op.
pub fn move_order(len: usize, index: usize, delta: isize) -> Option<Vec<usize>> {
    if index >= len {
        return None;
    }
    let target = index.checked_add_signed(delta)?;
    if target >= len || target == index {
        return None;
    }
    Some(reorder_order(len, index, target))
}

/// Builds the Karnaugh-map grids for `output` using the identity layout.
pub fn karnaugh_grids(inputs: &[String], rows: &[TruthRow], output: usize) -> Vec<KarnaughGrid> {
    karnaugh_grids_with_layout(
        inputs,
        rows,
        output,
        &KarnaughLayout::identity(inputs.len()),
    )
}

/// Builds the Karnaugh-map grids for `output` honoring `layout` (variable
/// order and per-position inversion).
pub fn karnaugh_grids_with_layout(
    inputs: &[String],
    rows: &[TruthRow],
    output: usize,
    layout: &KarnaughLayout,
) -> Vec<KarnaughGrid> {
    let n = inputs.len();
    if n > 6 {
        return Vec::new();
    }
    let layout = layout.normalized(n);
    let (row_bits, col_bits) = karnaugh_split(n);
    let extra_bits = n.saturating_sub(row_bits + col_bits);
    let row_vars: Vec<String> = (0..row_bits)
        .map(|pos| {
            let var = layout.var_at(pos).unwrap_or(pos);
            inputs.get(var).cloned().unwrap_or_default()
        })
        .collect();
    let col_vars: Vec<String> = (row_bits..row_bits + col_bits)
        .map(|pos| {
            let var = layout.var_at(pos).unwrap_or(pos);
            inputs.get(var).cloned().unwrap_or_default()
        })
        .collect();
    let row_codes = gray_code(row_bits);
    let col_codes = gray_code(col_bits);
    let mut grids = Vec::new();
    for combo in 0..(1u32 << extra_bits) {
        let mut fixed = Vec::with_capacity(extra_bits);
        for index in 0..extra_bits {
            let pos = row_bits + col_bits + index;
            let var = layout.var_at(pos).unwrap_or(pos);
            let shift = extra_bits - 1 - index;
            let base = (combo >> shift) & 1 == 1;
            let actual = base ^ layout.invert_at(pos);
            fixed.push((inputs.get(var).cloned().unwrap_or_default(), actual));
        }
        let mut cells = Vec::with_capacity(row_codes.len());
        for (row_index, &row_code) in row_codes.iter().enumerate() {
            let mut row_cells = Vec::with_capacity(col_codes.len());
            for (col_index, &col_code) in col_codes.iter().enumerate() {
                let mut bits = vec![BitValue::Zero; n];
                for pos in 0..n {
                    let var = layout.var_at(pos).unwrap_or(pos);
                    let base = if pos < row_bits {
                        (row_code >> (row_bits - 1 - pos)) & 1 == 1
                    } else if pos < row_bits + col_bits {
                        let col_pos = pos - row_bits;
                        (col_code >> (col_bits - 1 - col_pos)) & 1 == 1
                    } else {
                        let extra_pos = pos - row_bits - col_bits;
                        let shift = extra_bits - 1 - extra_pos;
                        (combo >> shift) & 1 == 1
                    };
                    let actual = base ^ layout.invert_at(pos);
                    if var < n {
                        bits[var] = BitValue::from_bool(actual);
                    }
                }
                let input_index = find_row(rows, &bits);
                let value = input_index
                    .and_then(|index| rows[index].outputs.get(output).copied())
                    .unwrap_or(BitValue::DontCare);
                row_cells.push(KarnaughCell {
                    row: row_index,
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

/// Width of the K-map corner / row-header column: wide enough for the
/// `row_vars\col_vars` label without overlapping the column headers.
pub fn kmap_corner_width(theme: &Theme, corner: &str, cell: f32) -> f32 {
    let chars = corner.chars().count() as f32;
    (chars * theme.sizes.xs * 0.6 + space::S2).max(cell)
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
    render_with_kmap(theme, props, handlers, scroll, &KarnaughProps::default())
}

/// Renders the truth table + Karnaugh map with callbacks, scroll handles and
/// Karnaugh-map layout/cover options.
pub fn render_with_kmap(
    theme: &Theme,
    props: &TruthTableProps,
    handlers: TruthTableHandlers,
    scroll: &TruthTableScroll,
    kmap: &KarnaughProps,
) -> Div {
    render_with_actions(
        theme,
        props,
        handlers,
        scroll,
        kmap,
        TruthTableActions::default(),
        TruthTableActionHandlers::default(),
    )
}

/// Renders the truth table + Karnaugh map with callbacks, scroll handles,
/// Karnaugh-map options and optional table actions (new-table buttons and
/// input/output reorder bars).
pub fn render_with_actions(
    theme: &Theme,
    props: &TruthTableProps,
    handlers: TruthTableHandlers,
    scroll: &TruthTableScroll,
    kmap: &KarnaughProps,
    actions: TruthTableActions,
    action_handlers: TruthTableActionHandlers,
) -> Div {
    let tokens = &theme.tokens;
    let root = div()
        .flex()
        .flex_col()
        .size_full()
        .bg(tokens.bg)
        .text_color(tokens.ink)
        .child(render_header(
            theme,
            props,
            &handlers,
            actions,
            &action_handlers,
        ));
    if props.rows.is_empty() {
        return root.child(div().flex_1().flex().items_center().justify_center().child(
            widgets::empty_state(theme, props.labels.empty.clone(), None),
        ));
    }
    let grids = if props.show_karnaugh {
        karnaugh_grids_with_layout(
            &props.inputs,
            &props.rows,
            props.selected_output,
            &kmap.layout,
        )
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
        .child(render_table(
            theme,
            props,
            &handlers,
            scroll,
            actions,
            &action_handlers,
        ));
    if !grids.is_empty() {
        body = body.child(render_karnaugh(theme, props, &grids, &handlers, kmap));
    }
    root.child(body)
}

fn render_header(
    theme: &Theme,
    props: &TruthTableProps,
    handlers: &TruthTableHandlers,
    actions: TruthTableActions,
    action_handlers: &TruthTableActionHandlers,
) -> Div {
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
    if actions.show_new_buttons {
        for (kind, label) in [
            (TruthTableKind::Combinatorial, &labels.new_combinatorial),
            (TruthTableKind::Sequential, &labels.new_sequential),
            (TruthTableKind::Bidirectional, &labels.new_bidirectional),
        ] {
            if label.is_empty() {
                continue;
            }
            let id = ElementId::Name(SharedString::from(format!(
                "{}-new-{}",
                props.id,
                kind.key()
            )));
            let mut button = widgets::button(
                theme,
                id,
                label.clone(),
                widgets::ButtonVariant::Secondary,
                widgets::ButtonSize::Sm,
                widgets::ControlState::new(),
                None,
            );
            if let Some(callback) = action_handlers.on_new_table.clone() {
                button = button.on_click(move |_, window, cx| {
                    cx.stop_propagation();
                    callback(&NewTableRequested { kind }, window, cx);
                });
            }
            left = left.child(button);
        }
    }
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
    actions: TruthTableActions,
    action_handlers: &TruthTableActionHandlers,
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

    let mut panel = div()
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
        ));
    if actions.reorder_inputs || actions.reorder_outputs {
        panel = panel.child(render_reorder_bar(theme, props, actions, action_handlers));
    }
    panel.child(hscroll)
}

#[derive(Clone, Copy)]
enum ReorderTarget {
    Inputs,
    Outputs,
}

impl ReorderTarget {
    fn key(self) -> &'static str {
        match self {
            ReorderTarget::Inputs => "in",
            ReorderTarget::Outputs => "out",
        }
    }
}

fn render_reorder_bar(
    theme: &Theme,
    props: &TruthTableProps,
    actions: TruthTableActions,
    action_handlers: &TruthTableActionHandlers,
) -> Div {
    let tokens = &theme.tokens;
    let mut bar = div()
        .flex()
        .flex_row()
        .flex_wrap()
        .items_center()
        .gap(px(space::S2))
        .px(px(space::S3))
        .py(px(space::S2))
        .bg(tokens.raised)
        .border_b_1()
        .border_color(tokens.line)
        .text_size(px(theme.sizes.xs))
        .text_color(tokens.ink2);
    if actions.reorder_inputs {
        bar = bar.child(render_reorder_group(
            theme,
            props,
            ReorderTarget::Inputs,
            action_handlers,
        ));
    }
    if actions.reorder_outputs {
        bar = bar.child(render_reorder_group(
            theme,
            props,
            ReorderTarget::Outputs,
            action_handlers,
        ));
    }
    bar
}

fn render_reorder_group(
    theme: &Theme,
    props: &TruthTableProps,
    target: ReorderTarget,
    action_handlers: &TruthTableActionHandlers,
) -> Div {
    let tokens = &theme.tokens;
    let labels = &props.labels;
    let (names, title, min_count) = match target {
        ReorderTarget::Inputs => (&props.inputs, &labels.reorder_inputs, 2usize),
        ReorderTarget::Outputs => (&props.outputs, &labels.reorder_outputs, 1usize),
    };
    let mut group = div().flex().flex_row().items_center().gap(px(space::S1));
    if !title.is_empty() {
        group = group.child(
            div()
                .text_color(tokens.ink3)
                .whitespace_nowrap()
                .child(title.clone()),
        );
    }
    for (index, name) in names.iter().enumerate() {
        let mut chip = div()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(space::S0))
            .px(px(space::S1))
            .rounded(px(theme.radii.xs))
            .bg(tokens.surface)
            .border_1()
            .border_color(tokens.line)
            .child(
                div()
                    .font_family(theme.fonts.mono.clone())
                    .text_color(tokens.ink)
                    .whitespace_nowrap()
                    .child(name.clone()),
            );

        let left_state = if index == 0 {
            widgets::ControlState::disabled()
        } else {
            widgets::ControlState::new()
        };
        let left_id = ElementId::Name(SharedString::from(format!(
            "{}-{}-left-{}",
            props.id,
            target.key(),
            index
        )));
        let mut left = widgets::icon_button_glyph(
            theme,
            left_id,
            "\u{2190}",
            widgets::ButtonVariant::Ghost,
            widgets::ButtonSize::Sm,
            left_state,
            None,
        );
        if let Some(order) = move_order(names.len(), index, -1) {
            left = attach_reorder_click(left, target, order, action_handlers);
        }
        chip = chip.child(left);

        let right_state = if index + 1 >= names.len() {
            widgets::ControlState::disabled()
        } else {
            widgets::ControlState::new()
        };
        let right_id = ElementId::Name(SharedString::from(format!(
            "{}-{}-right-{}",
            props.id,
            target.key(),
            index
        )));
        let mut right = widgets::icon_button_glyph(
            theme,
            right_id,
            "\u{2192}",
            widgets::ButtonVariant::Ghost,
            widgets::ButtonSize::Sm,
            right_state,
            None,
        );
        if let Some(order) = move_order(names.len(), index, 1) {
            right = attach_reorder_click(right, target, order, action_handlers);
        }
        chip = chip.child(right);

        let delete_state = if names.len() <= min_count {
            widgets::ControlState::disabled()
        } else {
            widgets::ControlState::new()
        };
        let delete_id = ElementId::Name(SharedString::from(format!(
            "{}-{}-delete-{}",
            props.id,
            target.key(),
            index
        )));
        let mut delete = widgets::icon_button_glyph(
            theme,
            delete_id,
            "\u{00d7}",
            widgets::ButtonVariant::Ghost,
            widgets::ButtonSize::Sm,
            delete_state,
            None,
        );
        if names.len() > min_count {
            delete = attach_delete_click(delete, target, index, action_handlers);
        }
        chip = chip.child(delete);
        group = group.child(chip);
    }
    group
}

fn attach_reorder_click(
    button: gpui::Stateful<Div>,
    target: ReorderTarget,
    order: Vec<usize>,
    action_handlers: &TruthTableActionHandlers,
) -> gpui::Stateful<Div> {
    match target {
        ReorderTarget::Inputs => {
            if let Some(callback) = action_handlers.on_reorder_inputs.clone() {
                return button.on_click(move |_, window, cx| {
                    cx.stop_propagation();
                    callback(
                        &ReorderInputsRequested {
                            order: order.clone(),
                        },
                        window,
                        cx,
                    );
                });
            }
        }
        ReorderTarget::Outputs => {
            if let Some(callback) = action_handlers.on_reorder_outputs.clone() {
                return button.on_click(move |_, window, cx| {
                    cx.stop_propagation();
                    callback(
                        &ReorderOutputsRequested {
                            order: order.clone(),
                        },
                        window,
                        cx,
                    );
                });
            }
        }
    }
    button
}

fn attach_delete_click(
    button: gpui::Stateful<Div>,
    target: ReorderTarget,
    index: usize,
    action_handlers: &TruthTableActionHandlers,
) -> gpui::Stateful<Div> {
    match target {
        ReorderTarget::Inputs => {
            if let Some(callback) = action_handlers.on_delete_input.clone() {
                return button.on_click(move |_, window, cx| {
                    cx.stop_propagation();
                    callback(&DeleteInputRequested { index }, window, cx);
                });
            }
        }
        ReorderTarget::Outputs => {
            if let Some(callback) = action_handlers.on_delete_output.clone() {
                return button.on_click(move |_, window, cx| {
                    cx.stop_propagation();
                    callback(&DeleteOutputRequested { index }, window, cx);
                });
            }
        }
    }
    button
}

fn render_karnaugh(
    theme: &Theme,
    props: &TruthTableProps,
    grids: &[KarnaughGrid],
    handlers: &TruthTableHandlers,
    kmap: &KarnaughProps,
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
    if !labels.kmap_hint.is_empty() {
        pane = pane.child(
            div()
                .px(px(space::S3))
                .pt(px(space::S2))
                .text_size(px(theme.sizes.xs))
                .text_color(tokens.ink3)
                .child(labels.kmap_hint.clone()),
        );
    }
    let mut grids_row = div()
        .flex()
        .flex_row()
        .flex_wrap()
        .items_start()
        .gap(px(space::S3))
        .p(px(space::S3));
    for (grid_index, grid) in grids.iter().enumerate() {
        grids_row = grids_row.child(render_grid(theme, props, grid, grid_index, handlers, kmap));
    }
    pane = pane.child(grids_row);
    pane
}

fn render_grid(
    theme: &Theme,
    props: &TruthTableProps,
    grid: &KarnaughGrid,
    grid_index: usize,
    handlers: &TruthTableHandlers,
    kmap: &KarnaughProps,
) -> impl IntoElement {
    let tokens = &theme.tokens;
    let labels = &props.labels;
    let cell = kmap_cell_size(theme);
    let layout = kmap.layout.normalized(props.inputs.len());
    let row_bits = grid.row_vars.len();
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
    let corner_w = kmap_corner_width(theme, &corner, cell);
    let mut top_chips = div()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(space::S1))
        .pl(px(corner_w));
    for (col_pos, name) in grid.col_vars.iter().enumerate() {
        let position = row_bits + col_pos;
        let var = layout.var_at(position).unwrap_or(position);
        let invert = layout.invert_at(position);
        top_chips = top_chips.child(render_var_chip(
            theme, props, kmap, handlers, grid_index, var, invert, position, name, cell,
        ));
    }
    let mut row_chips = div()
        .flex()
        .flex_col()
        .items_center()
        .gap(px(space::S1))
        .pt(px(cell));
    for (row_pos, name) in grid.row_vars.iter().enumerate() {
        let position = row_pos;
        let var = layout.var_at(position).unwrap_or(position);
        let invert = layout.invert_at(position);
        row_chips = row_chips.child(render_var_chip(
            theme, props, kmap, handlers, grid_index, var, invert, position, name, cell,
        ));
    }
    let mut header_row = div().flex().flex_row().child(
        div()
            .flex()
            .flex_row()
            .items_center()
            .justify_center()
            .w(px(corner_w))
            .h(px(cell))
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
    let mut table_inner = div()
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
                .w(px(corner_w))
                .h(px(cell))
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
                .id(ElementId::Name(SharedString::from(format!(
                    "{}-kmap-{}-{}-{}",
                    props.id, grid_index, row_index, col_index
                ))))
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
            if let Some(input_index) = kcell.input_index {
                let selected_output = props.selected_output;
                if let Some(callback) = handlers.on_kmap_cell.clone() {
                    let cell_row = row_index;
                    let cell_col = col_index;
                    cell_el = cell_el.cursor_pointer().on_click(move |_, window, cx| {
                        callback(
                            &KmapCellClicked {
                                row: input_index,
                                output: selected_output,
                                grid: grid_index,
                                cell_row,
                                cell_col,
                            },
                            window,
                            cx,
                        );
                    });
                } else if let Some(callback) = handlers.on_cell.clone() {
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
            }
            row = row.child(cell_el);
        }
        table_inner = table_inner.child(row);
    }
    let covers = kmap
        .covers
        .get(grid_index)
        .map(Vec::as_slice)
        .unwrap_or(&[]);
    let mut table = div().relative().child(table_inner);
    if !covers.is_empty() {
        table = table.child(render_cover_overlay(
            theme,
            covers,
            grid.col_codes.len(),
            grid.row_codes.len(),
            cell,
        ));
    }
    let mut body = div().flex().flex_row().items_start().gap(px(space::S1));
    if !grid.row_vars.is_empty() {
        body = body.child(row_chips);
    }
    body = body.child(table);
    if !grid.col_vars.is_empty() {
        column = column.child(top_chips);
    }
    column = column.child(body);
    let mut container = div()
        .id(ElementId::Name(SharedString::from(format!(
            "{}-kmap-grid-{}",
            props.id, grid_index
        ))))
        .flex()
        .flex_col()
        .gap(px(space::S1));
    if let Some(callback) = handlers.on_kmap_var_cancel.clone() {
        container = container.on_mouse_up_out(MouseButton::Left, move |_, window, cx| {
            callback(&KmapVarDragCancel, window, cx);
        });
    }
    container.child(column)
}

#[allow(clippy::too_many_arguments)]
fn render_var_chip(
    theme: &Theme,
    props: &TruthTableProps,
    kmap: &KarnaughProps,
    handlers: &TruthTableHandlers,
    grid_index: usize,
    var: usize,
    invert: bool,
    position: usize,
    name: &str,
    cell: f32,
) -> impl IntoElement {
    let tokens = &theme.tokens;
    let selected = kmap.selected_var == Some(var);
    let dragging = kmap.drag_var.map(|(v, _)| v) == Some(var);
    let chip_h = (theme.layout.control - space::S1).max(space::S3);
    let label = if invert {
        format!("!{name}")
    } else {
        name.to_string()
    };
    let mut chip = div()
        .id(ElementId::Name(SharedString::from(format!(
            "{}-kmap-var-{}-{}",
            props.id, grid_index, var
        ))))
        .flex()
        .flex_row()
        .items_center()
        .justify_center()
        .w(px(cell))
        .h(px(chip_h))
        .flex_shrink_0()
        .rounded(px(theme.radii.xs))
        .border_1()
        .border_color(if selected {
            tokens.accent
        } else if dragging {
            tokens.focus
        } else {
            tokens.line
        })
        .bg(if selected {
            tokens.accent_soft
        } else if dragging {
            tokens.active
        } else {
            tokens.raised
        })
        .font_family(theme.fonts.mono.clone())
        .text_size(px(theme.sizes.xs))
        .font_weight(if selected || dragging {
            FontWeight::SEMIBOLD
        } else {
            FontWeight::MEDIUM
        })
        .text_color(if selected { tokens.accent } else { tokens.ink })
        .cursor_pointer()
        .hover(|style| style.bg(tokens.hover))
        .child(label);
    if let Some(callback) = handlers.on_kmap_var_drag_start.clone() {
        chip = chip.on_mouse_down(MouseButton::Left, move |_, window, cx| {
            callback(
                &KmapVarDragStart {
                    var,
                    invert,
                    position,
                },
                window,
                cx,
            );
        });
    }
    if let Some(callback) = handlers.on_kmap_var_swap.clone() {
        let drag_var = kmap.drag_var;
        chip = chip.on_mouse_up(MouseButton::Left, move |_, window, cx| {
            if let Some((from_var, from_invert)) = drag_var
                && from_var != var
            {
                callback(
                    &KmapVarSwap {
                        from_var,
                        from_invert,
                        to_var: var,
                        to_invert: invert,
                    },
                    window,
                    cx,
                );
            }
        });
    }
    if let Some(callback) = handlers.on_kmap_var_click.clone() {
        chip = chip.on_click(move |event: &ClickEvent, window, cx| {
            callback(
                &KmapVarClicked {
                    var,
                    invert,
                    position,
                    double: event.click_count() >= 2,
                },
                window,
                cx,
            );
        });
    }
    chip
}

fn render_cover_overlay(
    theme: &Theme,
    covers: &[KarnaughCover],
    cols: usize,
    rows: usize,
    cell: f32,
) -> Div {
    let tokens = &theme.tokens;
    let colors: Vec<Rgba> = (0..KMAP_COVER_COLOR_COUNT)
        .map(|index| kmap_cover_color(tokens, index))
        .collect();
    let covers = covers.to_vec();
    let stroke = widgets::ACCENT_STROKE;
    let prepaint = move |_bounds: Bounds<Pixels>, _window: &mut Window, _cx: &mut App| {};
    let paint = move |_bounds: Bounds<Pixels>, _data: (), window: &mut Window, _cx: &mut App| {
        for cover in &covers {
            if cover.cells.is_empty() {
                continue;
            }
            let color = colors[cover.color_index % colors.len()];
            let frame = (cover.inset + 1) as f32 * stroke;
            let (row, col, width, height) = cover.pos;
            let frame_total = frame * KMAP_COVER_FRAME_SIDES;
            let radius = (cell - frame_total).max(0.0);
            let mut draw = |x: f32, y: f32, w: f32, h: f32| {
                if w <= 0.0 || h <= 0.0 {
                    return;
                }
                let bounds = Bounds::new(point(px(x), px(y)), size(px(w), px(h)));
                let r = radius
                    .min(w * KMAP_COVER_RADIUS_RATIO)
                    .min(h * KMAP_COVER_RADIUS_RATIO);
                paint::rect(window, bounds, None, Some((stroke, color)), r);
            };
            if cover.disconnected {
                if cover.only_edges {
                    let x0 = frame - cell;
                    let y0 = frame - cell;
                    let x1 = KMAP_COVER_SPLIT_OFFSET_CELLS * cell + frame;
                    let y1 = KMAP_COVER_SPLIT_OFFSET_CELLS * cell + frame;
                    let w = KMAP_COVER_EDGE_SIZE_CELLS * cell - frame_total;
                    draw(x0, y0, w, w);
                    draw(x1, y0, w, w);
                    draw(x0, y1, w, w);
                    draw(x1, y1, w, w);
                } else {
                    let (xofs, yofs) = if cover.vertical_divided {
                        (KMAP_COVER_SPLIT_OFFSET_CELLS * cell, 0.0)
                    } else {
                        (0.0, KMAP_COVER_SPLIT_OFFSET_CELLS * cell)
                    };
                    let base_x = col as f32 * cell + frame;
                    let base_y = row as f32 * cell + frame;
                    let w = width as f32 * cell - frame_total;
                    let h = height as f32 * cell - frame_total;
                    draw(base_x + xofs, base_y + yofs, w, h);
                    draw(base_x - xofs, base_y - yofs, w, h);
                }
            } else {
                let x = col as f32 * cell + frame;
                let y = row as f32 * cell + frame;
                let w = width as f32 * cell - frame_total;
                let h = height as f32 * cell - frame_total;
                draw(x, y, w, h);
            }
        }
    };
    div()
        .absolute()
        .left(px(cell + widgets::HAIRLINE))
        .top(px(cell + widgets::HAIRLINE))
        .w(px(cols as f32 * cell))
        .h(px(rows as f32 * cell))
        .overflow_hidden()
        .child(
            canvas(prepaint, paint)
                .absolute()
                .top_0()
                .left_0()
                .size_full(),
        )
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
        assert_eq!(
            zh.new_combinatorial,
            t(Language::Zh, "truth.new_combinatorial")
        );
        assert_eq!(zh.new_sequential, t(Language::Zh, "truth.new_sequential"));
        assert_eq!(
            zh.new_bidirectional,
            t(Language::Zh, "truth.new_bidirectional")
        );
        assert_eq!(zh.reorder_inputs, t(Language::Zh, "truth.reorder_inputs"));
        assert_eq!(zh.reorder_outputs, t(Language::Zh, "truth.reorder_outputs"));
        assert_eq!(zh.move_left, t(Language::Zh, "truth.move_left"));
        assert_eq!(zh.move_right, t(Language::Zh, "truth.move_right"));
        assert_eq!(zh.delete_input, t(Language::Zh, "truth.remove_input"));
        assert_eq!(zh.delete_output, t(Language::Zh, "truth.remove_output"));
        let en = TruthTableLabels::from_lang(Language::En);
        assert_eq!(en.empty, t(Language::En, "palette.empty"));
        assert_eq!(
            en.new_combinatorial,
            t(Language::En, "truth.new_combinatorial")
        );
        assert_eq!(en.delete_input, t(Language::En, "truth.remove_input"));
    }

    #[test]
    fn reorder_helpers_swap_and_move_columns() {
        assert_eq!(reorder_order(4, 1, 3), vec![0, 3, 2, 1]);
        assert_eq!(reorder_order(3, 0, 0), vec![0, 1, 2]);
        assert_eq!(reorder_order(3, 0, 9), vec![0, 1, 2]);
        assert_eq!(move_order(4, 1, -1), Some(vec![1, 0, 2, 3]));
        assert_eq!(move_order(4, 1, 1), Some(vec![0, 2, 1, 3]));
        assert_eq!(move_order(4, 0, -1), None);
        assert_eq!(move_order(4, 3, 1), None);
        assert_eq!(move_order(4, 9, 1), None);
        assert_eq!(move_order(4, 1, 0), None);
        let actions = TruthTableActions::default();
        assert!(!actions.show_new_buttons);
        assert!(!actions.reorder_inputs);
        assert!(!actions.reorder_outputs);
        let handlers = TruthTableActionHandlers::default();
        assert!(handlers.on_new_table.is_none());
        assert!(handlers.on_reorder_inputs.is_none());
        assert!(handlers.on_reorder_outputs.is_none());
        assert!(handlers.on_delete_input.is_none());
        assert!(handlers.on_delete_output.is_none());
    }

    #[test]
    fn karnaugh_layout_normalization_and_swaps() {
        let layout = KarnaughLayout::identity(3);
        assert_eq!(layout.order, vec![0, 1, 2]);
        assert_eq!(layout.invert, vec![false, false, false]);
        assert_eq!(layout.position_of(2), Some(2));
        assert_eq!(layout.var_at(1), Some(1));
        assert!(!layout.invert_at(1));

        // Invalid orders fall back to the identity layout.
        let bad = KarnaughLayout::new(vec![0, 0, 2], vec![true, false, true]);
        assert_eq!(bad.normalized(3), KarnaughLayout::identity(3));
        let short = KarnaughLayout::new(vec![0, 1], vec![true, true]);
        assert_eq!(short.normalized(3), KarnaughLayout::identity(3));
        // Valid order with missing invert flags keeps the order, clears invert.
        let partial = KarnaughLayout::new(vec![2, 0, 1], vec![true]);
        let normalized = partial.normalized(3);
        assert_eq!(normalized.order, vec![2, 0, 1]);
        assert_eq!(normalized.invert, vec![false, false, false]);

        let mut layout = KarnaughLayout::identity(3);
        assert!(layout.swap_positions(0, 2));
        assert_eq!(layout.order, vec![2, 1, 0]);
        assert!(!layout.swap_positions(0, 0));
        assert!(!layout.swap_positions(0, 9));
        assert!(layout.toggle_invert(1));
        assert!(layout.invert_at(1));
        assert!(!layout.toggle_invert(9));

        // Java MapLayout.swapByDragAndDrop semantics.
        let mut layout = KarnaughLayout::identity(2);
        assert!(!layout.swap_by_drag(0, false, 0, false));
        assert!(layout.swap_by_drag(0, false, 1, false));
        assert_eq!(layout.order, vec![1, 0]);
        assert_eq!(layout.invert, vec![false, false]);
        assert!(layout.swap_by_drag(1, false, 1, true));
        assert_eq!(layout.order, vec![1, 0]);
        assert_eq!(layout.invert, vec![true, false]);

        let mut layout = KarnaughLayout::identity(2);
        layout.invert[1] = true;
        assert!(layout.swap_by_drag(0, false, 1, true));
        assert_eq!(layout.order, vec![1, 0]);
        assert_eq!(layout.invert, vec![false, false]);
        assert!(!layout.swap_by_drag(0, false, 9, false));
    }

    #[test]
    fn karnaugh_grids_with_layout_reorders_and_inverts() {
        let inputs = vec!["A".to_owned(), "B".to_owned()];
        let rows = and_rows();
        // Order [B, A]: B is the row variable, A is the column variable.
        let layout = KarnaughLayout::new(vec![1, 0], vec![false, false]);
        let grids = karnaugh_grids_with_layout(&inputs, &rows, 0, &layout);
        assert_eq!(grids.len(), 1);
        let grid = &grids[0];
        assert_eq!(grid.row_vars, vec!["B".to_owned()]);
        assert_eq!(grid.col_vars, vec!["A".to_owned()]);
        // cell(0,0): B=0,A=0 -> row 0; cell(0,1): B=0,A=1 -> row 2;
        // cell(1,0): B=1,A=0 -> row 1; cell(1,1): B=1,A=1 -> row 3.
        assert_eq!(grid.cells[0][0].input_index, Some(0));
        assert_eq!(grid.cells[0][1].input_index, Some(2));
        assert_eq!(grid.cells[1][0].input_index, Some(1));
        assert_eq!(grid.cells[1][1].input_index, Some(3));
        assert_eq!(grid.cells[1][1].value, BitValue::One);

        // Invert the row position (B): row 0 is B=1, row 1 is B=0.
        let layout = KarnaughLayout::new(vec![1, 0], vec![true, false]);
        let grids = karnaugh_grids_with_layout(&inputs, &rows, 0, &layout);
        let grid = &grids[0];
        assert_eq!(grid.cells[0][0].input_index, Some(1));
        assert_eq!(grid.cells[1][0].input_index, Some(0));
        assert_eq!(grid.cells[0][1].input_index, Some(3));
        assert_eq!(grid.cells[1][1].input_index, Some(2));
    }

    #[test]
    fn karnaugh_grids_with_layout_five_variables_fixed_invert() {
        let inputs: Vec<String> = ["A", "B", "C", "D", "E"]
            .iter()
            .map(|s| (*s).to_owned())
            .collect();
        let rows: Vec<TruthRow> = (0..32)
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
        let mut layout = KarnaughLayout::identity(5);
        layout.invert[4] = true;
        let grids = karnaugh_grids_with_layout(&inputs, &rows, 0, &layout);
        assert_eq!(grids.len(), 2);
        assert_eq!(grids[0].fixed, vec![("E".to_owned(), true)]);
        assert_eq!(grids[1].fixed, vec![("E".to_owned(), false)]);
        // E=1 grid: A=B=C=D=1 is at row 2, col 2 -> truth table row 31.
        assert_eq!(grids[0].cells[2][2].input_index, Some(31));
        assert_eq!(grids[0].cells[2][2].value, BitValue::One);
        // E=0 grid: A=B=C=D=1 -> truth table row 30.
        assert_eq!(grids[1].cells[2][2].input_index, Some(30));
        assert_eq!(grids[1].cells[2][2].value, BitValue::Zero);
    }

    #[test]
    fn kmap_cover_colors_use_theme_tokens() {
        let t = theme();
        let tokens = &t.tokens;
        assert_eq!(kmap_cover_color(tokens, 0), tokens.accent);
        assert_eq!(kmap_cover_color(tokens, 1), tokens.ok);
        assert_eq!(kmap_cover_color(tokens, 2), tokens.warn);
        assert_eq!(kmap_cover_color(tokens, 3), tokens.info);
        assert_eq!(kmap_cover_color(tokens, 4), tokens.err);
        assert_eq!(kmap_cover_color(tokens, 5), tokens.bus);
        assert_eq!(kmap_cover_color(tokens, 6), tokens.wire_hi);
        assert_eq!(kmap_cover_color(tokens, 7), tokens.wire_lo);
        // Colors cycle every KMAP_COVER_COLOR_COUNT covers.
        assert_eq!(
            kmap_cover_color(tokens, KMAP_COVER_COLOR_COUNT),
            tokens.accent
        );
        assert_eq!(
            kmap_cover_color(tokens, KMAP_COVER_COLOR_COUNT + 3),
            tokens.info
        );
    }

    #[test]
    fn kmap_props_default_and_cover_helpers() {
        let props = KarnaughProps::default();
        assert!(props.covers.is_empty());
        assert_eq!(props.selected_var, None);
        assert_eq!(props.drag_var, None);
        let cover = KarnaughCover {
            cells: vec![(0, 0), (0, 3), (3, 0), (3, 3)],
            pos: (0, 0, 4, 4),
            inset: 1,
            color_index: 2,
            disconnected: true,
            only_edges: true,
            vertical_divided: false,
        };
        assert_eq!(cover.row(), 0);
        assert_eq!(cover.col(), 0);
        assert_eq!(cover.width(), 4);
        assert_eq!(cover.height(), 4);
    }

    #[test]
    fn kmap_corner_width_grows_for_long_variable_names() {
        let t = theme();
        let cell = kmap_cell_size(&t);
        assert_eq!(kmap_corner_width(&t, "", cell), cell);
        assert_eq!(kmap_corner_width(&t, "A\\B", cell), cell);
        let wide = kmap_corner_width(&t, "B_i\\C_{i-1}", cell);
        assert!(wide > cell);
        assert!(wide >= 11.0 * t.sizes.xs * 0.6);
    }
}
