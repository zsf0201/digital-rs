//! Hexadecimal data grid editor for ROM / RAM / register initial contents
//! (8 / 16 / 32-bit words, address column, ASCII column, selection and
//! in-place hex editing buffer).

use gpui::{
    ClickEvent, Div, ElementId, FontWeight, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, div, prelude::*, px,
};

use super::Handler;
use crate::i18n::{Language, t};
use crate::theme::Theme;
use crate::widgets::{self, Tone, space, with_alpha};

/// Number of rows moved by PageUp / PageDown.
const PAGE_ROWS: usize = 8;
/// Minimum number of hex digits in an address label.
const MIN_ADDRESS_DIGITS: usize = 4;
/// Width of one hex cell in `layout.control` multiples.
const CELL_WIDTH_CONTROLS: f32 = 1.5;
/// Width of the address column in `layout.control` multiples.
const ADDRESS_WIDTH_CONTROLS: f32 = 2.0;

/// Word width of the data grid.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum WordSize {
    #[default]
    Bits8,
    Bits16,
    Bits32,
}

impl WordSize {
    pub const ALL: [WordSize; 3] = [WordSize::Bits8, WordSize::Bits16, WordSize::Bits32];

    pub fn bits(self) -> u8 {
        match self {
            WordSize::Bits8 => 8,
            WordSize::Bits16 => 16,
            WordSize::Bits32 => 32,
        }
    }

    pub fn bytes(self) -> usize {
        match self {
            WordSize::Bits8 => 1,
            WordSize::Bits16 => 2,
            WordSize::Bits32 => 4,
        }
    }

    pub fn hex_digits(self) -> usize {
        self.bytes() * 2
    }

    pub fn max_value(self) -> u32 {
        match self {
            WordSize::Bits8 => 0xFF,
            WordSize::Bits16 => 0xFFFF,
            WordSize::Bits32 => 0xFFFF_FFFF,
        }
    }

    pub fn from_bits(bits: u8) -> Option<Self> {
        match bits {
            8 => Some(WordSize::Bits8),
            16 => Some(WordSize::Bits16),
            32 => Some(WordSize::Bits32),
            _ => None,
        }
    }

    pub fn index(self) -> usize {
        match self {
            WordSize::Bits8 => 0,
            WordSize::Bits16 => 1,
            WordSize::Bits32 => 2,
        }
    }
}

/// Errors produced while parsing a hex cell.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HexError {
    Empty,
    InvalidChar(char),
    TooLong,
}

/// Parses a hex string (optional `0x` prefix) into a word value.
pub fn parse_hex(text: &str, word_size: WordSize) -> Result<u32, HexError> {
    let trimmed = text.trim();
    let body = trimmed
        .strip_prefix("0x")
        .or_else(|| trimmed.strip_prefix("0X"))
        .unwrap_or(trimmed);
    if body.is_empty() {
        return Err(HexError::Empty);
    }
    if body.len() > word_size.hex_digits() {
        return Err(HexError::TooLong);
    }
    let mut value = 0u32;
    for ch in body.chars() {
        let digit = ch.to_digit(16).ok_or(HexError::InvalidChar(ch))?;
        value = (value << 4) | digit;
    }
    Ok(value)
}

/// Formats a word value as uppercase hex, zero-padded to the word width.
pub fn format_hex(value: u32, word_size: WordSize) -> String {
    format!(
        "{:0width$X}",
        value & word_size.max_value(),
        width = word_size.hex_digits()
    )
}

/// Number of words needed to store `byte_len` bytes.
pub fn word_count(byte_len: usize, word_size: WordSize) -> usize {
    let bytes = word_size.bytes();
    byte_len.div_ceil(bytes)
}

/// Reads a big-endian word at `word_index`; missing bytes read as zero.
pub fn word_at(bytes: &[u8], word_index: usize, word_size: WordSize) -> u32 {
    let width = word_size.bytes();
    let start = word_index.saturating_mul(width);
    let mut value = 0u32;
    for offset in 0..width {
        let byte = bytes.get(start + offset).copied().unwrap_or(0);
        value = (value << 8) | u32::from(byte);
    }
    value
}

/// Formats the word at `word_index` as hex.
pub fn cell_text(bytes: &[u8], word_index: usize, word_size: WordSize) -> String {
    format_hex(word_at(bytes, word_index, word_size), word_size)
}

/// Writes a hex string into the word at `word_index` (big-endian), extending
/// `bytes` with zeros when needed.
pub fn apply_hex(
    bytes: &mut Vec<u8>,
    word_index: usize,
    word_size: WordSize,
    text: &str,
) -> Result<(), HexError> {
    let value = parse_hex(text, word_size)?;
    let width = word_size.bytes();
    let end = (word_index + 1).saturating_mul(width);
    if bytes.len() < end {
        bytes.resize(end, 0);
    }
    let start = word_index * width;
    for offset in 0..width {
        let shift = 8 * (width - 1 - offset);
        bytes[start + offset] = ((value >> shift) & 0xFF) as u8;
    }
    Ok(())
}

/// Number of grid rows for `words` words.
pub fn row_count(words: usize, bytes_per_row: usize) -> usize {
    if bytes_per_row == 0 {
        return 0;
    }
    words.div_ceil(bytes_per_row)
}

/// Grid position of a word index.
pub fn cell_position(word_index: usize, bytes_per_row: usize) -> (usize, usize) {
    if bytes_per_row == 0 {
        return (0, 0);
    }
    (word_index / bytes_per_row, word_index % bytes_per_row)
}

/// Word index at a grid position.
pub fn cell_index(row: usize, col: usize, bytes_per_row: usize) -> usize {
    row.saturating_mul(bytes_per_row).saturating_add(col)
}

/// Byte address of a grid row.
pub fn address_for_row(
    row: usize,
    base_address: u64,
    bytes_per_row: usize,
    word_size: WordSize,
) -> u64 {
    base_address + (row as u64) * (bytes_per_row as u64) * (word_size.bytes() as u64)
}

/// Number of hex digits used for addresses.
pub fn address_digits(base_address: u64, total_bytes: usize) -> usize {
    let max_address = base_address.saturating_add(total_bytes as u64);
    format!("{max_address:X}").len().max(MIN_ADDRESS_DIGITS)
}

/// Formats an address as uppercase hex, zero-padded to `digits`.
pub fn format_address(address: u64, digits: usize) -> String {
    format!("{:0width$X}", address, width = digits.max(1))
}

/// Printable ASCII representation of one byte (`.` for non-printable).
pub fn ascii_for_byte(byte: u8) -> char {
    if (0x20..=0x7E).contains(&byte) {
        byte as char
    } else {
        '.'
    }
}

/// Printable ASCII representation of one word (big-endian byte order).
pub fn ascii_for_word(bytes: &[u8], word_index: usize, word_size: WordSize) -> String {
    let width = word_size.bytes();
    let start = word_index.saturating_mul(width);
    let mut out = String::with_capacity(width);
    for offset in 0..width {
        let byte = bytes.get(start + offset).copied().unwrap_or(0);
        out.push(ascii_for_byte(byte));
    }
    out
}

/// Printable ASCII representation of one grid row.
pub fn ascii_for_row(
    bytes: &[u8],
    row: usize,
    bytes_per_row: usize,
    word_size: WordSize,
) -> String {
    let mut out = String::new();
    for col in 0..bytes_per_row {
        let word_index = cell_index(row, col, bytes_per_row);
        if word_index >= word_count(bytes.len(), word_size) {
            break;
        }
        out.push_str(&ascii_for_word(bytes, word_index, word_size));
    }
    out
}

/// Keyboard navigation direction in the data grid.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NavDirection {
    Left,
    Right,
    Up,
    Down,
    Home,
    End,
    PageUp,
    PageDown,
}

/// Computes the next selected word index for a navigation key.
pub fn navigate(
    index: usize,
    total: usize,
    direction: NavDirection,
    bytes_per_row: usize,
) -> Option<usize> {
    if total == 0 {
        return None;
    }
    let index = index.min(total - 1);
    let stride = bytes_per_row.max(1);
    match direction {
        NavDirection::Left => index.checked_sub(1),
        NavDirection::Right => (index + 1 < total).then_some(index + 1),
        NavDirection::Up => index.checked_sub(stride),
        NavDirection::Down => {
            let candidate = index + stride;
            (candidate < total).then_some(candidate)
        }
        NavDirection::Home => Some(0),
        NavDirection::End => Some(total - 1),
        NavDirection::PageUp => Some(index.saturating_sub(stride * PAGE_ROWS)),
        NavDirection::PageDown => Some((index + stride * PAGE_ROWS).min(total - 1)),
    }
}

/// Normalized inclusive selection range.
pub fn selection_range(anchor: usize, focus: usize) -> (usize, usize) {
    if anchor <= focus {
        (anchor, focus)
    } else {
        (focus, anchor)
    }
}

/// In-place hex edit buffer for one cell.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EditBuffer {
    pub word_index: usize,
    pub text: String,
}

impl EditBuffer {
    pub fn new(word_index: usize) -> Self {
        Self {
            word_index,
            text: String::new(),
        }
    }

    pub fn from_value(word_index: usize, value: u32, word_size: WordSize) -> Self {
        Self {
            word_index,
            text: format_hex(value, word_size),
        }
    }

    /// Appends a hex digit if there is room; returns `true` when accepted.
    pub fn push_hex(&mut self, ch: char, word_size: WordSize) -> bool {
        if !ch.is_ascii_hexdigit() || self.text.len() >= word_size.hex_digits() {
            return false;
        }
        self.text.push(ch.to_ascii_uppercase());
        true
    }

    /// Removes the last digit; returns `true` when something was removed.
    pub fn backspace(&mut self) -> bool {
        self.text.pop().is_some()
    }

    pub fn parsed(&self, word_size: WordSize) -> Result<u32, HexError> {
        parse_hex(&self.text, word_size)
    }
}

/// Labels for the data editor. `from_lang` fills the shared i18n keys;
/// callers override the remaining strings.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DataEditorLabels {
    pub title: String,
    pub empty: String,
    pub address: String,
    pub hex: String,
    pub ascii: String,
    pub word_size: String,
    pub editable: String,
    pub read_only: String,
}

impl DataEditorLabels {
    pub fn from_lang(lang: Language) -> Self {
        Self {
            empty: t(lang, "palette.empty").to_owned(),
            ..Self::default()
        }
    }
}

/// Props accepted by [`render`] / [`render_with_handlers`].
#[derive(Clone, Debug)]
pub struct DataEditorProps {
    pub id: String,
    pub bytes: Vec<u8>,
    pub word_size: WordSize,
    pub bytes_per_row: usize,
    pub base_address: u64,
    pub selected: Option<usize>,
    pub selection: Option<(usize, usize)>,
    pub editing: Option<EditBuffer>,
    pub editable: bool,
    pub labels: DataEditorLabels,
}

impl Default for DataEditorProps {
    fn default() -> Self {
        Self {
            id: "data-editor".to_owned(),
            bytes: Vec::new(),
            word_size: WordSize::Bits8,
            bytes_per_row: 16,
            base_address: 0,
            selected: None,
            selection: None,
            editing: None,
            editable: true,
            labels: DataEditorLabels::default(),
        }
    }
}

/// Emitted when a data cell is clicked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CellClicked {
    pub index: usize,
    pub double_click: bool,
}

/// Emitted when the word-size selector changes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WordSizeChanged {
    pub size: WordSize,
}

/// Optional callbacks for the data editor.
#[derive(Clone, Default)]
pub struct DataEditorHandlers {
    pub on_cell: Option<Handler<CellClicked>>,
    pub on_word_size: Option<Handler<WordSizeChanged>>,
}

/// Width of one hex cell.
pub fn cell_width(theme: &Theme) -> f32 {
    theme.layout.control * CELL_WIDTH_CONTROLS
}

/// Width of the address column.
pub fn address_width(theme: &Theme) -> f32 {
    theme.layout.control * ADDRESS_WIDTH_CONTROLS
}

/// Row height of the data grid.
pub fn row_height(theme: &Theme) -> f32 {
    theme.layout.row
}

/// Renders the data editor without callbacks.
pub fn render(theme: &Theme, props: &DataEditorProps) -> Div {
    render_with_handlers(theme, props, DataEditorHandlers::default())
}

/// Renders the data editor with optional callbacks.
pub fn render_with_handlers(
    theme: &Theme,
    props: &DataEditorProps,
    handlers: DataEditorHandlers,
) -> Div {
    let tokens = &theme.tokens;
    let root = div()
        .flex()
        .flex_col()
        .size_full()
        .bg(tokens.bg)
        .text_color(tokens.ink)
        .child(render_header(theme, props, &handlers));
    if props.bytes.is_empty() {
        return root.child(div().flex_1().flex().items_center().justify_center().child(
            widgets::empty_state(theme, props.labels.empty.clone(), None),
        ));
    }
    root.child(render_grid(theme, props, &handlers))
}

fn render_header(theme: &Theme, props: &DataEditorProps, handlers: &DataEditorHandlers) -> Div {
    let tokens = &theme.tokens;
    let labels = &props.labels;
    let digits = address_digits(props.base_address, props.bytes.len());
    let end_address = props
        .base_address
        .saturating_add(props.bytes.len().saturating_sub(1) as u64);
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
                "{} \u{2013} {}",
                format_address(props.base_address, digits),
                format_address(end_address, digits)
            )),
    );

    let mut right = div().flex().flex_row().items_center().gap(px(space::S2));
    if !labels.word_size.is_empty() {
        right = right.child(
            div()
                .text_size(px(theme.sizes.xs))
                .text_color(tokens.ink2)
                .child(labels.word_size.clone()),
        );
    }
    let size_labels: Vec<SharedString> = WordSize::ALL
        .iter()
        .map(|size| SharedString::from(size.bits().to_string()))
        .collect();
    let callback = handlers.on_word_size.clone();
    right = right.child(widgets::segmented_control(
        theme,
        ElementId::Name(SharedString::from(format!("{}-word-size", props.id))),
        &size_labels,
        props.word_size.index(),
        widgets::ControlState::new(),
        None,
        move |event, window, cx| {
            if let Some(callback) = &callback
                && let Some(size) = WordSize::ALL.get(event.0)
            {
                callback(&WordSizeChanged { size: *size }, window, cx);
            }
        },
    ));
    let status_label = if props.editable {
        labels.editable.clone()
    } else {
        labels.read_only.clone()
    };
    if !status_label.is_empty() {
        right = right.child(widgets::status_badge(
            theme,
            status_label,
            if props.editable {
                Tone::Info
            } else {
                Tone::Neutral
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

fn render_grid(theme: &Theme, props: &DataEditorProps, handlers: &DataEditorHandlers) -> Div {
    let tokens = &theme.tokens;
    let labels = &props.labels;
    let words = word_count(props.bytes.len(), props.word_size);
    let rows = row_count(words, props.bytes_per_row);
    let digits = address_digits(props.base_address, props.bytes.len());
    let addr_w = address_width(theme);
    let cell_w = cell_width(theme);
    let row_h = row_height(theme);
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
                .w(px(addr_w))
                .flex_shrink_0()
                .pr(px(space::S2))
                .text_right()
                .child(labels.address.clone()),
        );
    for col in 0..props.bytes_per_row {
        header = header.child(
            div()
                .w(px(cell_w))
                .flex_shrink_0()
                .text_center()
                .font_family(mono.clone())
                .child(format!("{col:X}")),
        );
    }
    header = header.child(
        div()
            .flex_1()
            .min_w(px(0.))
            .pl(px(space::S2))
            .child(labels.ascii.clone()),
    );

    let mut list = div()
        .id(ElementId::Name(SharedString::from(format!(
            "{}-rows",
            props.id
        ))))
        .flex()
        .flex_col()
        .flex_1()
        .min_h(px(0.))
        .overflow_y_scroll();
    for row in 0..rows {
        let address = address_for_row(
            row,
            props.base_address,
            props.bytes_per_row,
            props.word_size,
        );
        let mut row_el = div()
            .flex()
            .flex_row()
            .items_center()
            .h(px(row_h))
            .px(px(space::S2))
            .border_b_1()
            .border_color(tokens.line)
            .hover(|style| style.bg(tokens.hover))
            .child(
                div()
                    .w(px(addr_w))
                    .flex_shrink_0()
                    .pr(px(space::S2))
                    .text_right()
                    .font_family(mono.clone())
                    .text_size(px(theme.sizes.xs))
                    .text_color(tokens.ink3)
                    .child(format_address(address, digits)),
            );
        for col in 0..props.bytes_per_row {
            let word_index = cell_index(row, col, props.bytes_per_row);
            if word_index >= words {
                row_el = row_el.child(div().w(px(cell_w)).flex_shrink_0());
                continue;
            }
            let is_selected = props.selected == Some(word_index)
                || props
                    .selection
                    .is_some_and(|(start, end)| word_index >= start && word_index <= end);
            let editing = props
                .editing
                .as_ref()
                .filter(|buffer| buffer.word_index == word_index);
            let border = if editing.is_some() {
                tokens.focus
            } else if is_selected {
                tokens.accent
            } else {
                tokens.line
            };
            let bg = if editing.is_some() {
                tokens.overlay
            } else if is_selected {
                tokens.accent_soft
            } else {
                tokens.raised
            };
            let mut cell = div()
                .id(ElementId::named_usize(
                    SharedString::from(format!("{}-cell", props.id)),
                    word_index,
                ))
                .flex()
                .flex_row()
                .items_center()
                .justify_center()
                .w(px(cell_w))
                .flex_shrink_0()
                .px(px(space::S1))
                .cursor_pointer()
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .justify_center()
                        .w_full()
                        .h(px(row_h - space::S1))
                        .rounded(px(theme.radii.xs))
                        .border_1()
                        .border_color(border)
                        .bg(bg)
                        .font_family(mono.clone())
                        .text_size(px(theme.sizes.xs))
                        .font_weight(if is_selected || editing.is_some() {
                            FontWeight::SEMIBOLD
                        } else {
                            FontWeight::MEDIUM
                        })
                        .text_color(if editing.is_some() {
                            tokens.ink
                        } else if is_selected {
                            tokens.accent
                        } else {
                            tokens.ink
                        })
                        .child(if let Some(buffer) = editing {
                            let mut content = div()
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap(px(space::PX))
                                .child(buffer.text.clone());
                            content = content.child(
                                div()
                                    .w(px(space::S0))
                                    .h(px(theme.sizes.sm))
                                    .bg(tokens.accent),
                            );
                            content
                        } else {
                            div().child(cell_text(&props.bytes, word_index, props.word_size))
                        }),
                );
            if let Some(callback) = &handlers.on_cell {
                let callback = callback.clone();
                cell = cell.on_click(move |event: &ClickEvent, window, cx| {
                    let double_click = match event {
                        ClickEvent::Mouse(mouse) => mouse.down.click_count >= 2,
                        ClickEvent::Touch(touch) => touch.tap_count >= 2,
                        ClickEvent::Keyboard(_) => false,
                    };
                    callback(
                        &CellClicked {
                            index: word_index,
                            double_click,
                        },
                        window,
                        cx,
                    );
                });
            }
            row_el = row_el.child(cell);
        }
        let ascii = ascii_for_row(&props.bytes, row, props.bytes_per_row, props.word_size);
        row_el = row_el.child(
            div()
                .flex_1()
                .min_w(px(0.))
                .pl(px(space::S2))
                .font_family(mono.clone())
                .text_size(px(theme.sizes.xs))
                .text_color(tokens.ink2)
                .whitespace_nowrap()
                .child(ascii),
        );
        list = list.child(row_el);
    }

    div()
        .flex()
        .flex_col()
        .flex_1()
        .min_h(px(0.))
        .child(header)
        .child(list)
}

/// Background colour of a selected cell (helper for callers drawing custom
/// grids).
pub fn selection_bg(theme: &Theme) -> gpui::Rgba {
    with_alpha(theme.tokens.accent, 0.11)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tokens::ThemeId;

    fn theme() -> Theme {
        Theme::from_id(ThemeId::ClearLight)
    }

    #[test]
    fn word_size_metadata() {
        assert_eq!(WordSize::Bits8.bits(), 8);
        assert_eq!(WordSize::Bits16.bytes(), 2);
        assert_eq!(WordSize::Bits32.hex_digits(), 8);
        assert_eq!(WordSize::Bits8.max_value(), 0xFF);
        assert_eq!(WordSize::Bits16.max_value(), 0xFFFF);
        assert_eq!(WordSize::Bits32.max_value(), 0xFFFF_FFFF);
        assert_eq!(WordSize::from_bits(16), Some(WordSize::Bits16));
        assert_eq!(WordSize::from_bits(12), None);
        assert_eq!(WordSize::Bits8.index(), 0);
        assert_eq!(WordSize::Bits32.index(), 2);
    }

    #[test]
    fn hex_parsing_and_formatting() {
        assert_eq!(parse_hex("A5", WordSize::Bits8), Ok(0xA5));
        assert_eq!(parse_hex("0x1f", WordSize::Bits8), Ok(0x1F));
        assert_eq!(parse_hex(" 00ff ", WordSize::Bits16), Ok(0xFF));
        assert_eq!(parse_hex("", WordSize::Bits8), Err(HexError::Empty));
        assert_eq!(parse_hex("0x", WordSize::Bits8), Err(HexError::Empty));
        assert_eq!(
            parse_hex("GG", WordSize::Bits8),
            Err(HexError::InvalidChar('G'))
        );
        assert_eq!(parse_hex("123", WordSize::Bits8), Err(HexError::TooLong));
        assert_eq!(format_hex(0xA5, WordSize::Bits8), "A5");
        assert_eq!(format_hex(0x1F, WordSize::Bits16), "001F");
        assert_eq!(format_hex(0xDEAD_BEEF, WordSize::Bits32), "DEADBEEF");
    }

    #[test]
    fn word_read_write_is_big_endian() {
        let mut bytes = vec![0x12, 0x34, 0x56, 0x78];
        assert_eq!(word_at(&bytes, 0, WordSize::Bits16), 0x1234);
        assert_eq!(word_at(&bytes, 1, WordSize::Bits16), 0x5678);
        assert_eq!(word_at(&bytes, 0, WordSize::Bits32), 0x1234_5678);
        assert_eq!(cell_text(&bytes, 0, WordSize::Bits8), "12");
        assert_eq!(cell_text(&bytes, 1, WordSize::Bits16), "5678");
        apply_hex(&mut bytes, 1, WordSize::Bits16, "ABCD").unwrap();
        assert_eq!(bytes, vec![0x12, 0x34, 0xAB, 0xCD]);
        apply_hex(&mut bytes, 0, WordSize::Bits8, "FF").unwrap();
        assert_eq!(bytes[0], 0xFF);
        // Writing past the end extends with zeros.
        let mut short = vec![0x01];
        apply_hex(&mut short, 1, WordSize::Bits16, "BEEF").unwrap();
        assert_eq!(short, vec![0x01, 0x00, 0xBE, 0xEF]);
        assert_eq!(
            apply_hex(&mut short, 0, WordSize::Bits8, "X"),
            Err(HexError::InvalidChar('X'))
        );
        assert_eq!(
            apply_hex(&mut short, 0, WordSize::Bits8, "XYZ"),
            Err(HexError::TooLong)
        );
    }

    #[test]
    fn grid_geometry_and_addresses() {
        assert_eq!(word_count(0, WordSize::Bits8), 0);
        assert_eq!(word_count(17, WordSize::Bits8), 17);
        assert_eq!(word_count(17, WordSize::Bits16), 9);
        assert_eq!(word_count(17, WordSize::Bits32), 5);
        assert_eq!(row_count(17, 16), 2);
        assert_eq!(row_count(16, 16), 1);
        assert_eq!(row_count(0, 16), 0);
        assert_eq!(row_count(10, 0), 0);
        assert_eq!(cell_position(17, 16), (1, 1));
        assert_eq!(cell_index(1, 1, 16), 17);
        assert_eq!(cell_position(5, 0), (0, 0));
        assert_eq!(address_for_row(2, 0x1000, 16, WordSize::Bits8), 0x1020);
        assert_eq!(address_for_row(2, 0x1000, 8, WordSize::Bits16), 0x1020);
        assert_eq!(address_digits(0, 16), 4);
        assert_eq!(address_digits(0, 0x10000), 5);
        assert_eq!(format_address(0x1A, 4), "001A");
        assert_eq!(format_address(0x12345, 4), "12345");
    }

    #[test]
    fn ascii_rendering() {
        assert_eq!(ascii_for_byte(b'A'), 'A');
        assert_eq!(ascii_for_byte(0x00), '.');
        assert_eq!(ascii_for_byte(0x7F), '.');
        assert_eq!(ascii_for_byte(b' '), ' ');
        let bytes = b"Hi\x00!";
        assert_eq!(ascii_for_word(bytes, 0, WordSize::Bits8), "H");
        assert_eq!(ascii_for_word(bytes, 0, WordSize::Bits16), "Hi");
        assert_eq!(ascii_for_row(bytes, 0, 4, WordSize::Bits8), "Hi.!");
        assert_eq!(ascii_for_row(bytes, 0, 2, WordSize::Bits16), "Hi.!");
    }

    #[test]
    fn navigation_clamps_at_edges() {
        let total = 20;
        let stride = 8;
        assert_eq!(navigate(0, total, NavDirection::Left, stride), None);
        assert_eq!(navigate(0, total, NavDirection::Right, stride), Some(1));
        assert_eq!(navigate(19, total, NavDirection::Right, stride), None);
        assert_eq!(navigate(3, total, NavDirection::Up, stride), None);
        assert_eq!(navigate(10, total, NavDirection::Up, stride), Some(2));
        assert_eq!(navigate(10, total, NavDirection::Down, stride), Some(18));
        assert_eq!(navigate(18, total, NavDirection::Down, stride), None);
        assert_eq!(navigate(10, total, NavDirection::Home, stride), Some(0));
        assert_eq!(navigate(10, total, NavDirection::End, stride), Some(19));
        assert_eq!(navigate(10, total, NavDirection::PageUp, stride), Some(0));
        assert_eq!(navigate(0, total, NavDirection::PageDown, stride), Some(19));
        assert_eq!(navigate(0, 0, NavDirection::Right, stride), None);
        assert_eq!(selection_range(5, 2), (2, 5));
        assert_eq!(selection_range(2, 5), (2, 5));
    }

    #[test]
    fn edit_buffer_accepts_hex_digits_only() {
        let mut buffer = EditBuffer::new(3);
        assert!(buffer.push_hex('a', WordSize::Bits8));
        assert!(buffer.push_hex('5', WordSize::Bits8));
        assert!(!buffer.push_hex('F', WordSize::Bits8));
        assert!(!buffer.push_hex('G', WordSize::Bits8));
        assert_eq!(buffer.text, "A5");
        assert_eq!(buffer.parsed(WordSize::Bits8), Ok(0xA5));
        assert!(buffer.backspace());
        assert_eq!(buffer.text, "A");
        assert!(buffer.backspace());
        assert!(!buffer.backspace());
        assert_eq!(buffer.parsed(WordSize::Bits8), Err(HexError::Empty));
        let from_value = EditBuffer::from_value(0, 0x1F, WordSize::Bits16);
        assert_eq!(from_value.text, "001F");
        assert_eq!(from_value.parsed(WordSize::Bits16), Ok(0x1F));
    }

    #[test]
    fn layout_metrics_derive_from_theme() {
        let t = theme();
        assert_eq!(cell_width(&t), t.layout.control * 1.5);
        assert_eq!(address_width(&t), t.layout.control * 2.0);
        assert_eq!(row_height(&t), t.layout.row);
        assert_eq!(selection_bg(&t), with_alpha(t.tokens.accent, 0.11));
    }

    #[test]
    fn labels_use_i18n_defaults() {
        let zh = DataEditorLabels::from_lang(Language::Zh);
        assert_eq!(zh.empty, t(Language::Zh, "palette.empty"));
        let en = DataEditorLabels::from_lang(Language::En);
        assert_eq!(en.empty, t(Language::En, "palette.empty"));
    }
}
