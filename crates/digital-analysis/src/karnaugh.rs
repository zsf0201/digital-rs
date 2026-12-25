//! Karnaugh map layout and cover grouping
//! (`gui/components/karnaugh/KarnaughMap.java`, `MapLayout.java`).
//!
//! [`KarnaughMap::new`] mirrors the original 2–4 variable single-grid map
//! (including `MapLayout` variable order/inversion, header inversion patterns,
//! cell-to-truth-table-row mapping and cover grouping from an expression).
//! [`KarnaughMap::new_multi`] extends the same rules to 5–6 variables by
//! producing multiple 4×4 grids whose remaining variables are fixed.

use crate::expression::Expression;

/// Maximum number of variables supported by the multi-grid builder.
pub const MAX_VARS: usize = 6;
/// Maximum number of variables in a single-grid map (Java parity).
pub const MAX_SINGLE_GRID_VARS: usize = 4;
/// Number of distinct cover insets/colors used by the original renderer.
pub const COVER_INSET_COUNT: usize = 8;

/// Error raised while building a Karnaugh map (`KarnaughException`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KarnaughError {
    pub message: String,
}

impl KarnaughError {
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
        }
    }

    pub fn too_many_vars() -> Self {
        Self::new("Too many variables!")
    }

    pub fn invalid_expression() -> Self {
        Self::new("Invalid expression!")
    }
}

impl std::fmt::Display for KarnaughError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for KarnaughError {}

/// Splits `n` variables into `(row_bits, col_bits)` for the K-map layout.
///
/// 2–4 variables follow the original layout; 5–6 variables use a 4×4 grid
/// with the remaining variables fixed per grid.
pub fn grid_split(n: usize) -> (usize, usize) {
    match n {
        0 => (0, 0),
        1 => (0, 1),
        2 => (1, 1),
        3 => (1, 2),
        _ => (2, 2),
    }
}

/// One variable state inside a cell minterm or cover (`KarnaughMap.VarState`).
///
/// `invert == false` means the variable is true (1); `invert == true` means
/// the variable is false (0).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct VarState {
    pub num: usize,
    pub invert: bool,
}

impl VarState {
    pub fn new(num: usize, invert: bool) -> Self {
        Self { num, invert }
    }

    pub fn negated(self) -> Self {
        Self {
            num: self.num,
            invert: !self.invert,
        }
    }

    /// Value of the variable represented by this state.
    pub fn value(self) -> bool {
        !self.invert
    }
}

/// User-defined layout of a K-map (`MapLayout`): variable order and inversion
/// per layout position.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MapLayout {
    mode: u32,
    swap: Vec<usize>,
}

impl Default for MapLayout {
    fn default() -> Self {
        Self::new(0)
    }
}

impl MapLayout {
    pub fn new(size: usize) -> Self {
        let mut layout = Self {
            mode: 0,
            swap: Vec::new(),
        };
        layout.check_size(size);
        layout
    }

    /// Keeps the current order when `size` matches; otherwise resets to the
    /// identity order with no inversions (Java `checkSize`).
    pub fn check_size(&mut self, size: usize) {
        if self.swap.len() == size {
            return;
        }
        self.swap = (0..size).collect();
        self.mode = 0;
    }

    pub fn size(&self) -> usize {
        self.swap.len()
    }

    /// Layout position of `var`, if present.
    pub fn index_of(&self, var: usize) -> Option<usize> {
        self.swap.iter().position(|&v| v == var)
    }

    pub fn swap_vars(&mut self, start: usize, end: usize) {
        if start < self.swap.len() && end < self.swap.len() {
            self.swap.swap(start, end);
        }
    }

    pub fn toggle_invert(&mut self, n: usize) {
        if n < 32 {
            self.mode ^= 1 << n;
        }
    }

    pub fn set_invert(&mut self, n: usize, invert: bool) {
        if n < 32 {
            if invert {
                self.mode |= 1 << n;
            } else {
                self.mode &= !(1 << n);
            }
        }
    }

    /// Java `MapLayout.swapByDragAndDrop`: swaps the two variables and, when
    /// their inversion flags differ, toggles the destination position's
    /// inversion so the dragged variable keeps its displayed inversion.
    pub fn swap_by_drag_and_drop(&mut self, start: VarState, end: VarState) -> bool {
        if start == end {
            return false;
        }
        let (Some(start_pos), Some(end_pos)) = (self.index_of(start.num), self.index_of(end.num))
        else {
            return false;
        };
        if start_pos != end_pos {
            self.swap_vars(start_pos, end_pos);
        }
        if start.invert != end.invert {
            self.toggle_invert(end_pos);
        }
        true
    }

    /// Swaps the variables at two layout positions without touching inversion.
    pub fn swap_positions(&mut self, a: usize, b: usize) -> bool {
        if a == b || a >= self.swap.len() || b >= self.swap.len() {
            return false;
        }
        self.swap.swap(a, b);
        true
    }

    pub fn get_invert(&self, n: usize) -> bool {
        n < 32 && (self.mode & (1 << n)) != 0
    }

    /// Variable index at layout position `i`.
    pub fn get(&self, i: usize) -> usize {
        self.swap.get(i).copied().unwrap_or(i)
    }

    /// Layout position -> variable index.
    pub fn order(&self) -> &[usize] {
        &self.swap
    }

    /// Layout position -> inversion flag.
    pub fn invert_flags(&self) -> Vec<bool> {
        (0..self.swap.len()).map(|i| self.get_invert(i)).collect()
    }
}

/// One header of a K-map (`KarnaughMap.Header`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KarnaughHeader {
    var: usize,
    invert: Vec<bool>,
}

impl KarnaughHeader {
    pub fn new(var: usize, invert: Vec<bool>) -> Self {
        Self { var, invert }
    }

    pub fn var(&self) -> usize {
        self.var
    }

    pub fn size(&self) -> usize {
        self.invert.len()
    }

    pub fn get_invert(&self, i: usize) -> bool {
        self.invert.get(i).copied().unwrap_or(false)
    }

    pub fn invert(&self) -> &[bool] {
        &self.invert
    }

    /// Java `isNoHeaderLine`: true when positions `i` and `i + 1` share the
    /// same inversion and are therefore drawn as one merged header cell.
    pub fn is_no_header_line(&self, i: isize) -> bool {
        if i < 0 || self.invert.len() < 2 {
            return false;
        }
        let i = i as usize;
        if i >= self.invert.len() - 1 {
            return false;
        }
        self.invert[i] == self.invert[i + 1]
    }

    /// Groups header cells the same way the original renderer does (pairs
    /// with equal adjacent inversion flags are merged).
    pub fn segments(&self) -> Vec<HeaderSegment> {
        let mut out = Vec::new();
        let mut i = 0;
        while i < self.invert.len() {
            if self.is_no_header_line(i as isize) {
                out.push(HeaderSegment {
                    start: i,
                    len: 2,
                    invert: self.invert[i],
                });
                i += 2;
            } else {
                out.push(HeaderSegment {
                    start: i,
                    len: 1,
                    invert: self.invert[i],
                });
                i += 1;
            }
        }
        out
    }

    fn to_rows(&self, cols: usize, cells: &mut [KarnaughCell]) {
        for (row, &invert) in self.invert.iter().enumerate() {
            for col in 0..cols {
                if let Some(cell) = cells.get_mut(row * cols + col) {
                    cell.min_term.push(VarState::new(self.var, invert));
                }
            }
        }
    }

    fn to_cols(&self, rows: usize, cells: &mut [KarnaughCell]) {
        let cols = self.invert.len();
        for (col, &invert) in self.invert.iter().enumerate() {
            for row in 0..rows {
                if let Some(cell) = cells.get_mut(row * cols + col) {
                    cell.min_term.push(VarState::new(self.var, invert));
                }
            }
        }
    }
}

/// One merged header segment (see [`KarnaughHeader::segments`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HeaderSegment {
    pub start: usize,
    pub len: usize,
    pub invert: bool,
}

/// Bounding box of a cover (`KarnaughMap.Pos`). For covers wrapping around
/// the border this is the bounding box, not the exact cell set.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct KarnaughPos {
    pub row: usize,
    pub col: usize,
    pub width: usize,
    pub height: usize,
}

impl KarnaughPos {
    pub fn new(row: usize, col: usize, width: usize, height: usize) -> Self {
        Self {
            row,
            col,
            width,
            height,
        }
    }

    pub fn area(&self) -> usize {
        self.width * self.height
    }
}

/// One cell of a K-map (`KarnaughMap.Cell`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KarnaughCell {
    row: usize,
    col: usize,
    min_term: Vec<VarState>,
    covers: Vec<usize>,
    bool_table_row: usize,
}

impl KarnaughCell {
    pub fn row(&self) -> usize {
        self.row
    }

    pub fn col(&self) -> usize {
        self.col
    }

    /// Row index in the truth table this cell belongs to.
    pub fn bool_table_row(&self) -> usize {
        self.bool_table_row
    }

    pub fn min_term(&self) -> &[VarState] {
        &self.min_term
    }

    /// Indices into [`KarnaughMap::covers`] covering this cell.
    pub fn covers(&self) -> &[usize] {
        &self.covers
    }

    pub fn is_var_in_min_term(&self, var: usize, invert: bool) -> bool {
        self.min_term.contains(&VarState::new(var, invert))
    }

    pub fn contains_cover(&self, cover: usize) -> bool {
        self.covers.contains(&cover)
    }
}

/// One cover (group) of a K-map (`KarnaughMap.Cover`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KarnaughCover {
    var_states: Vec<VarState>,
    pos: KarnaughPos,
    cell_count: usize,
    inset: usize,
    color_index: usize,
    cells: Vec<(usize, usize)>,
    vertical_divided: bool,
}

impl KarnaughCover {
    pub fn var_states(&self) -> &[VarState] {
        &self.var_states
    }

    pub fn contains(&self, state: VarState) -> bool {
        self.var_states.contains(&state)
    }

    pub fn pos(&self) -> KarnaughPos {
        self.pos
    }

    /// Number of cells covered by this cover.
    pub fn size(&self) -> usize {
        self.cell_count
    }

    pub fn cell_count(&self) -> usize {
        self.cell_count
    }

    pub fn inset(&self) -> usize {
        self.inset
    }

    /// Index of this cover in the map's cover list (used for color cycling).
    pub fn color_index(&self) -> usize {
        self.color_index
    }

    /// Covered cells as `(row, col)` in row-major order.
    pub fn cells(&self) -> &[(usize, usize)] {
        &self.cells
    }

    /// Literals of this cover as `(variable name, value)`.
    pub fn literals(&self, vars: &[String]) -> Vec<(String, bool)> {
        self.var_states
            .iter()
            .map(|state| {
                (
                    vars.get(state.num).cloned().unwrap_or_default(),
                    state.value(),
                )
            })
            .collect()
    }

    /// True when the cover wraps around the border.
    pub fn is_disconnected(&self) -> bool {
        self.pos.area() > self.cell_count
    }

    /// True when the cover covers only the four corners of a 4×4 grid.
    pub fn only_edges(&self) -> bool {
        self.pos.area() == 16 && self.cell_count == 4
    }

    /// True when a disconnected cover is split vertically (Java
    /// `isVerticalDivided`).
    pub fn is_vertical_divided(&self) -> bool {
        self.vertical_divided
    }
}

/// A Karnaugh map grid (`KarnaughMap`).
#[derive(Clone, Debug)]
pub struct KarnaughMap {
    vars: Vec<String>,
    cells: Vec<KarnaughCell>,
    covers: Vec<KarnaughCover>,
    header_left: KarnaughHeader,
    header_right: Option<KarnaughHeader>,
    header_top: KarnaughHeader,
    header_bottom: Option<KarnaughHeader>,
    rows: usize,
    cols: usize,
    fixed: Vec<(String, bool)>,
    layout: MapLayout,
    grid_index: usize,
    grid_count: usize,
}

impl KarnaughMap {
    /// Builds a single-grid map for 2–4 variables (Java `KarnaughMap` parity).
    pub fn new(
        vars: &[String],
        expr: &Expression,
        layout: &MapLayout,
    ) -> Result<Self, KarnaughError> {
        let n = vars.len();
        if !(2..=MAX_SINGLE_GRID_VARS).contains(&n) {
            return Err(KarnaughError::too_many_vars());
        }
        let mut layout = layout.clone();
        layout.check_size(n);
        Self::build_grid(vars, expr, &layout, 0, 1, &[], false)
    }

    /// Builds one grid for 2–4 variables or multiple grids for 5–6 variables.
    pub fn new_multi(
        vars: &[String],
        expr: &Expression,
        layout: &MapLayout,
    ) -> Result<Vec<Self>, KarnaughError> {
        let n = vars.len();
        if !(2..=MAX_VARS).contains(&n) {
            return Err(KarnaughError::too_many_vars());
        }
        if n <= MAX_SINGLE_GRID_VARS {
            return Ok(vec![Self::new(vars, expr, layout)?]);
        }
        let mut layout = layout.clone();
        layout.check_size(n);
        let (row_bits, col_bits) = grid_split(n);
        let extra_bits = n - row_bits - col_bits;
        let grid_count = 1usize << extra_bits;
        let mut grids = Vec::with_capacity(grid_count);
        for combo in 0..grid_count {
            let mut fixed = Vec::with_capacity(extra_bits);
            for index in 0..extra_bits {
                let pos = row_bits + col_bits + index;
                let var = layout.get(pos);
                let shift = extra_bits - 1 - index;
                let base = (combo >> shift) & 1 == 1;
                let actual = base ^ layout.get_invert(pos);
                fixed.push((vars.get(var).cloned().unwrap_or_default(), actual));
            }
            grids.push(Self::build_grid(
                vars, expr, &layout, combo, grid_count, &fixed, true,
            )?);
        }
        Ok(grids)
    }

    fn build_grid(
        vars: &[String],
        expr: &Expression,
        layout: &MapLayout,
        grid_index: usize,
        grid_count: usize,
        fixed: &[(String, bool)],
        skip_empty_covers: bool,
    ) -> Result<Self, KarnaughError> {
        let n = vars.len();
        let (row_bits, col_bits) = grid_split(n);
        let rows = 1usize << row_bits;
        let cols = 1usize << col_bits;
        let mut cells = Vec::with_capacity(rows * cols);
        for row in 0..rows {
            for col in 0..cols {
                cells.push(KarnaughCell {
                    row,
                    col,
                    min_term: Vec::with_capacity(n),
                    covers: Vec::new(),
                    bool_table_row: 0,
                });
            }
        }
        let (header_left, header_right, header_top, header_bottom) =
            build_headers(layout, row_bits, col_bits);
        header_left.to_rows(cols, &mut cells);
        if let Some(header) = &header_right {
            header.to_rows(cols, &mut cells);
        }
        header_top.to_cols(rows, &mut cells);
        if let Some(header) = &header_bottom {
            header.to_cols(rows, &mut cells);
        }
        for (index, (_, actual)) in fixed.iter().enumerate() {
            let pos = row_bits + col_bits + index;
            let var = layout.get(pos);
            let state = VarState::new(var, !*actual);
            for cell in &mut cells {
                cell.min_term.push(state);
            }
        }
        for cell in &mut cells {
            let mut row = 0usize;
            for state in &cell.min_term {
                if !state.invert {
                    let shift = n.saturating_sub(state.num + 1);
                    row += 1usize << shift;
                }
            }
            cell.bool_table_row = row;
        }
        let mut map = KarnaughMap {
            vars: vars.to_vec(),
            cells,
            covers: Vec::new(),
            header_left,
            header_right,
            header_top,
            header_bottom,
            rows,
            cols,
            fixed: fixed.to_vec(),
            layout: layout.clone(),
            grid_index,
            grid_count,
        };
        map.add_expression(expr, skip_empty_covers)?;
        Ok(map)
    }

    fn add_expression(
        &mut self,
        expr: &Expression,
        skip_empty_covers: bool,
    ) -> Result<(), KarnaughError> {
        match expr {
            Expression::Variable(_) | Expression::Not { .. } => {
                let state = self.var_of(expr)?;
                self.add_cover(vec![state], skip_empty_covers);
            }
            Expression::And(ops) => {
                let mut states = Vec::with_capacity(ops.len());
                for op in ops {
                    states.push(self.var_of(op)?);
                }
                self.add_cover(states, skip_empty_covers);
            }
            Expression::Or(ops) => {
                for op in ops {
                    match op {
                        Expression::And(inner) => {
                            let mut states = Vec::with_capacity(inner.len());
                            for expr in inner {
                                states.push(self.var_of(expr)?);
                            }
                            self.add_cover(states, skip_empty_covers);
                        }
                        Expression::Not { .. } | Expression::Variable(_) => {
                            let state = self.var_of(op)?;
                            self.add_cover(vec![state], skip_empty_covers);
                        }
                        _ => return Err(KarnaughError::invalid_expression()),
                    }
                }
            }
            Expression::Constant(_) => {}
            _ => return Err(KarnaughError::invalid_expression()),
        }
        Ok(())
    }

    fn var_of(&self, expr: &Expression) -> Result<VarState, KarnaughError> {
        let (name, invert) = match expr {
            Expression::Variable(name) => (name.as_str(), false),
            Expression::Not { expr, .. } => match &**expr {
                Expression::Variable(name) => (name.as_str(), true),
                _ => return Err(KarnaughError::invalid_expression()),
            },
            _ => return Err(KarnaughError::invalid_expression()),
        };
        let num = self
            .vars
            .iter()
            .position(|var| var == name)
            .ok_or_else(KarnaughError::invalid_expression)?;
        Ok(VarState::new(num, invert))
    }

    fn add_cover(&mut self, var_states: Vec<VarState>, skip_empty: bool) {
        let accepted: Vec<usize> = self
            .cells
            .iter()
            .enumerate()
            .filter(|(_, cell)| {
                !cell
                    .min_term
                    .iter()
                    .any(|state| var_states.contains(&state.negated()))
            })
            .map(|(index, _)| index)
            .collect();
        if accepted.is_empty() && skip_empty {
            return;
        }
        let color_index = self.covers.len();
        let mut insets_used = [false; COVER_INSET_COUNT];
        for &cell_index in &accepted {
            for &existing in &self.cells[cell_index].covers {
                if let Some(cover) = self.covers.get(existing)
                    && cover.inset < COVER_INSET_COUNT
                {
                    insets_used[cover.inset] = true;
                }
            }
        }
        let inset = (0..COVER_INSET_COUNT)
            .find(|&index| !insets_used[index])
            .unwrap_or(0);
        let mut row_min = usize::MAX;
        let mut row_max = 0usize;
        let mut col_min = usize::MAX;
        let mut col_max = 0usize;
        let mut cells = Vec::with_capacity(accepted.len());
        for &cell_index in &accepted {
            let cell = &self.cells[cell_index];
            row_min = row_min.min(cell.row);
            row_max = row_max.max(cell.row);
            col_min = col_min.min(cell.col);
            col_max = col_max.max(cell.col);
            cells.push((cell.row, cell.col));
        }
        let pos = if accepted.is_empty() {
            KarnaughPos::default()
        } else {
            KarnaughPos::new(
                row_min,
                col_min,
                col_max - col_min + 1,
                row_max - row_min + 1,
            )
        };
        let cell_count = accepted.len();
        let vertical_divided = if pos.area() == 16 && cell_count == 8 {
            accepted.contains(&self.cols)
        } else {
            pos.width > pos.height
        };
        let cover = KarnaughCover {
            var_states,
            pos,
            cell_count,
            inset,
            color_index,
            cells,
            vertical_divided,
        };
        self.covers.push(cover);
        for &cell_index in &accepted {
            self.cells[cell_index].covers.push(color_index);
        }
    }

    pub fn vars(&self) -> &[String] {
        &self.vars
    }

    pub fn cells(&self) -> &[KarnaughCell] {
        &self.cells
    }

    pub fn covers(&self) -> &[KarnaughCover] {
        &self.covers
    }

    /// Number of covers (Java `size()`).
    pub fn size(&self) -> usize {
        self.covers.len()
    }

    pub fn rows(&self) -> usize {
        self.rows
    }

    pub fn columns(&self) -> usize {
        self.cols
    }

    pub fn cols(&self) -> usize {
        self.cols
    }

    pub fn header_left(&self) -> &KarnaughHeader {
        &self.header_left
    }

    pub fn header_right(&self) -> Option<&KarnaughHeader> {
        self.header_right.as_ref()
    }

    pub fn header_top(&self) -> &KarnaughHeader {
        &self.header_top
    }

    pub fn header_bottom(&self) -> Option<&KarnaughHeader> {
        self.header_bottom.as_ref()
    }

    /// Fixed variables of a 5–6 variable grid as `(name, value)`.
    pub fn fixed(&self) -> &[(String, bool)] {
        &self.fixed
    }

    pub fn layout(&self) -> &MapLayout {
        &self.layout
    }

    pub fn grid_index(&self) -> usize {
        self.grid_index
    }

    pub fn grid_count(&self) -> usize {
        self.grid_count
    }

    pub fn cell(&self, row: usize, col: usize) -> Option<&KarnaughCell> {
        if row < self.rows && col < self.cols {
            self.cells.get(row * self.cols + col)
        } else {
            None
        }
    }

    pub fn get_cell(&self, row: usize, col: usize) -> Option<&KarnaughCell> {
        self.cell(row, col)
    }

    /// Truth table row index of the cell at `(row, col)`.
    pub fn bool_table_row(&self, row: usize, col: usize) -> Option<usize> {
        self.cell(row, col).map(|cell| cell.bool_table_row)
    }

    /// Finds the cell belonging to a truth table row.
    pub fn find_cell_by_row(&self, bool_table_row: usize) -> Option<(usize, usize)> {
        self.cells
            .iter()
            .find(|cell| cell.bool_table_row == bool_table_row)
            .map(|cell| (cell.row, cell.col))
    }

    pub fn var_name(&self, var: usize) -> Option<&str> {
        self.vars.get(var).map(String::as_str)
    }

    pub fn header_var_name(&self, header: &KarnaughHeader) -> Option<&str> {
        self.var_name(header.var())
    }
}

fn build_headers(
    layout: &MapLayout,
    row_bits: usize,
    col_bits: usize,
) -> (
    KarnaughHeader,
    Option<KarnaughHeader>,
    KarnaughHeader,
    Option<KarnaughHeader>,
) {
    let (header_left, header_right) = match row_bits {
        1 => {
            let invert = layout.get_invert(0);
            (
                KarnaughHeader::new(layout.get(0), vec![!invert, invert]),
                None,
            )
        }
        _ => {
            let invert0 = layout.get_invert(0);
            let left =
                KarnaughHeader::new(layout.get(0), vec![!invert0, !invert0, invert0, invert0]);
            let invert1 = layout.get_invert(1);
            let right =
                KarnaughHeader::new(layout.get(1), vec![!invert1, invert1, invert1, !invert1]);
            (left, Some(right))
        }
    };
    let (header_top, header_bottom) = match col_bits {
        1 => {
            let pos = row_bits;
            let invert = layout.get_invert(pos);
            (
                KarnaughHeader::new(layout.get(pos), vec![!invert, invert]),
                None,
            )
        }
        _ => {
            let top_pos = row_bits;
            let invert_top = layout.get_invert(top_pos);
            let top = KarnaughHeader::new(
                layout.get(top_pos),
                vec![!invert_top, !invert_top, invert_top, invert_top],
            );
            let bottom_pos = row_bits + 1;
            let invert_bottom = layout.get_invert(bottom_pos);
            let bottom = KarnaughHeader::new(
                layout.get(bottom_pos),
                vec![!invert_bottom, invert_bottom, invert_bottom, !invert_bottom],
            );
            (top, Some(bottom))
        }
    };
    (header_left, header_right, header_top, header_bottom)
}
