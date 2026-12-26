//! Data editor view controller (EDIT-19).
//!
//! Wraps the stateless [`digital_ui::views::data_editor`] hex grid with
//! selection, keyboard navigation, in-place hex editing, word-size switching
//! and hex-file import/export.

use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use digital_ui::views::data_editor::{
    CellClicked, DataEditorHandlers, DataEditorLabels, DataEditorProps, EditBuffer, HexError,
    NavDirection, WordSize, WordSizeChanged, apply_hex, cell_text, format_hex, navigate, parse_hex,
    render_with_handlers, selection_range, word_count,
};
use digital_ui::widgets::{self, ButtonSize, ButtonVariant, ControlState, SegmentSelected, space};
use digital_ui::{Language, Theme, t};
use gpui::{
    App, ClickEvent, Context, Div, EventEmitter, FocusHandle, Focusable, KeyDownEvent, MouseButton,
    MouseDownEvent, Render, Window, div, prelude::*, px,
};

use crate::skin;

/// Overlay width as a multiple of `layout.palette_width`.
const DATA_WIDTH_SCALE: f32 = 1.8;
/// Overlay maximum height in `layout.row` units.
const DATA_HEIGHT_ROWS: f32 = 24.0;
/// Number of words per grid row.
const BYTES_PER_ROW: usize = 16;
/// Base address shown in the address column.
const BASE_ADDRESS: u64 = 0;
/// Number of bytes per line in exported hex text.
const HEX_BYTES_PER_LINE: usize = 16;
/// Maximum number of undo snapshots kept for the byte buffer.
const UNDO_LIMIT: usize = 64;
/// Background alpha of the inline error bar.
const ERROR_BAR_ALPHA: f32 = 0.08;

/// Events emitted by [`DataView`].
pub enum DataViewEvent {
    Close,
    Apply(Vec<u8>),
    Toast(String),
}

/// Hex data editor view.
pub struct DataView {
    title: String,
    bytes: Vec<u8>,
    word_size: WordSize,
    editable: bool,
    lang: Language,
    selected: Option<usize>,
    selection: Option<(usize, usize)>,
    anchor: Option<usize>,
    editing: Option<EditBuffer>,
    undo_stack: Vec<Vec<u8>>,
    redo_stack: Vec<Vec<u8>>,
    error: Option<String>,
    focus_handle: Option<FocusHandle>,
}

impl EventEmitter<DataViewEvent> for DataView {}

impl Focusable for DataView {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.focus_handle
            .clone()
            .unwrap_or_else(|| cx.focus_handle())
    }
}

impl DataView {
    /// Creates a data editor for `bytes`.
    pub fn new(
        title: String,
        bytes: Vec<u8>,
        word_size: WordSize,
        editable: bool,
        lang: Language,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut view = Self::new_inner(title, bytes, word_size, editable, lang);
        view.focus_handle = Some(cx.focus_handle());
        view
    }

    /// Current byte buffer.
    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }

    /// Current word size.
    pub fn word_size(&self) -> WordSize {
        self.word_size
    }

    /// Whether the buffer may be edited.
    pub fn editable(&self) -> bool {
        self.editable
    }

    /// Currently selected word index.
    pub fn selected(&self) -> Option<usize> {
        self.selected
    }

    /// Current selection range (inclusive word indices), if any.
    pub fn selection(&self) -> Option<(usize, usize)> {
        self.selection
    }

    /// Last inline error message, if any.
    pub fn error_message(&self) -> Option<&str> {
        self.error.as_deref()
    }

    /// Whether an undo snapshot is available.
    pub fn can_undo(&self) -> bool {
        !self.undo_stack.is_empty()
    }

    /// Whether a redo snapshot is available.
    pub fn can_redo(&self) -> bool {
        !self.redo_stack.is_empty()
    }

    /// Replaces the byte buffer and resets transient selection/editing state.
    pub fn set_bytes(&mut self, bytes: Vec<u8>, cx: &mut Context<Self>) {
        self.bytes = bytes;
        self.editing = None;
        self.selection = None;
        self.anchor = None;
        self.undo_stack.clear();
        self.redo_stack.clear();
        self.error = None;
        self.clamp_selection();
        cx.notify();
    }

    /// Updates the UI language.
    pub fn set_language(&mut self, lang: Language, cx: &mut Context<Self>) {
        self.lang = lang;
        cx.notify();
    }

    fn new_inner(
        title: String,
        bytes: Vec<u8>,
        word_size: WordSize,
        editable: bool,
        lang: Language,
    ) -> Self {
        Self {
            title,
            bytes,
            word_size,
            editable,
            lang,
            selected: None,
            selection: None,
            anchor: None,
            editing: None,
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            error: None,
            focus_handle: None,
        }
    }

    fn clamp_selection(&mut self) {
        let total = word_count(self.bytes.len(), self.word_size);
        if total == 0 {
            self.selected = None;
            self.selection = None;
            self.anchor = None;
            return;
        }
        if let Some(index) = self.selected {
            self.selected = Some(index.min(total - 1));
        }
        if let Some((start, end)) = self.selection {
            self.selection = Some((start.min(total - 1), end.min(total - 1)));
        }
        if let Some(anchor) = self.anchor {
            self.anchor = Some(anchor.min(total - 1));
        }
    }

    fn on_cell_inner(&mut self, index: usize, double_click: bool) -> bool {
        let total = word_count(self.bytes.len(), self.word_size);
        if index >= total {
            return false;
        }
        self.selected = Some(index);
        self.selection = None;
        self.anchor = None;
        self.error = None;
        if double_click && self.editable {
            self.editing = Some(EditBuffer::new(index));
            true
        } else {
            self.editing = None;
            false
        }
    }

    fn push_undo(&mut self) {
        self.undo_stack.push(self.bytes.clone());
        if self.undo_stack.len() > UNDO_LIMIT {
            self.undo_stack.remove(0);
        }
        self.redo_stack.clear();
    }

    fn undo_inner(&mut self) -> bool {
        let Some(previous) = self.undo_stack.pop() else {
            return false;
        };
        let current = std::mem::replace(&mut self.bytes, previous);
        self.redo_stack.push(current);
        self.editing = None;
        self.error = None;
        self.clamp_selection();
        true
    }

    fn redo_inner(&mut self) -> bool {
        let Some(next) = self.redo_stack.pop() else {
            return false;
        };
        let current = std::mem::replace(&mut self.bytes, next);
        self.undo_stack.push(current);
        self.editing = None;
        self.error = None;
        self.clamp_selection();
        true
    }

    fn selected_range(&self) -> Option<(usize, usize)> {
        let total = word_count(self.bytes.len(), self.word_size);
        if total == 0 {
            return None;
        }
        if let Some((start, end)) = self.selection {
            return Some(selection_range(start.min(total - 1), end.min(total - 1)));
        }
        self.selected
            .map(|index| (index.min(total - 1), index.min(total - 1)))
    }

    fn selection_hex(&self) -> Option<String> {
        let (start, end) = self.selected_range()?;
        let mut out = String::new();
        for index in start..=end {
            if !out.is_empty() {
                out.push(' ');
            }
            out.push_str(&cell_text(&self.bytes, index, self.word_size));
        }
        Some(out)
    }

    fn copy_text(&self) -> Option<String> {
        if let Some(buffer) = &self.editing {
            return (!buffer.text.is_empty()).then(|| buffer.text.clone());
        }
        self.selection_hex()
    }

    fn select_all_inner(&mut self) -> bool {
        let total = word_count(self.bytes.len(), self.word_size);
        if total == 0 {
            return false;
        }
        self.selected = Some(0);
        self.anchor = Some(0);
        self.selection = Some((0, total - 1));
        self.editing = None;
        self.error = None;
        true
    }

    fn clear_selection_inner(&mut self) -> bool {
        if !self.editable {
            return false;
        }
        let Some((start, end)) = self.selected_range() else {
            return false;
        };
        self.push_undo();
        let width = self.word_size.bytes();
        for index in start..=end {
            let byte_start = index.saturating_mul(width);
            if byte_start >= self.bytes.len() {
                break;
            }
            let byte_end = (byte_start + width).min(self.bytes.len());
            self.bytes[byte_start..byte_end].fill(0);
        }
        self.editing = None;
        self.error = None;
        true
    }

    fn paste_text_inner(&mut self, text: &str) -> Result<usize, String> {
        let words = parse_paste_words(text, self.word_size)?;
        let total = word_count(self.bytes.len(), self.word_size);
        let start = self.selected.unwrap_or(0).min(total.saturating_sub(1));
        self.push_undo();
        for (offset, value) in words.iter().enumerate() {
            let hex = format_hex(*value, self.word_size);
            apply_hex(&mut self.bytes, start + offset, self.word_size, &hex)
                .map_err(hex_error_message)?;
        }
        let end = start + words.len() - 1;
        self.selected = Some(start);
        self.anchor = Some(start);
        self.selection = Some((start, end));
        self.editing = None;
        self.error = None;
        Ok(words.len())
    }

    fn start_edit_with_digit(&mut self, ch: char) -> bool {
        if !self.editable {
            return false;
        }
        let Some(index) = self.selected else {
            return false;
        };
        let total = word_count(self.bytes.len(), self.word_size);
        if index >= total {
            return false;
        }
        let mut buffer = EditBuffer::new(index);
        if !buffer.push_hex(ch, self.word_size) {
            return false;
        }
        self.editing = Some(buffer);
        self.error = None;
        true
    }

    fn on_cell_click(
        &mut self,
        index: usize,
        double_click: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.commit_pending(cx) {
            return;
        }
        let editing = self.on_cell_inner(index, double_click);
        if editing && let Some(handle) = &self.focus_handle {
            window.focus(handle, cx);
        }
        cx.notify();
    }

    fn on_word_size_inner(&mut self, size: WordSize) {
        if self.word_size == size {
            return;
        }
        self.word_size = size;
        self.editing = None;
        self.selection = None;
        self.anchor = None;
        self.error = None;
        self.clamp_selection();
    }

    fn on_word_size_changed(&mut self, size: WordSize, cx: &mut Context<Self>) {
        if !self.commit_pending(cx) {
            return;
        }
        self.on_word_size_inner(size);
        cx.notify();
    }

    fn commit_pending(&mut self, cx: &mut Context<Self>) -> bool {
        if self.editing.is_none() {
            return true;
        }
        match self.commit_edit_inner() {
            Ok(_) => true,
            Err(err) => {
                let message = format!("{}: {err}", t(self.lang, "data.error"));
                self.error = Some(message.clone());
                cx.emit(DataViewEvent::Toast(message));
                false
            }
        }
    }

    fn commit_edit_inner(&mut self) -> Result<bool, String> {
        let Some(buffer) = self.editing.take() else {
            return Ok(false);
        };
        if buffer.text.trim().is_empty() {
            self.error = None;
            return Ok(false);
        }
        let mut next = self.bytes.clone();
        match apply_hex(&mut next, buffer.word_index, self.word_size, &buffer.text) {
            Ok(()) => {
                self.push_undo();
                self.bytes = next;
                self.error = None;
                Ok(true)
            }
            Err(err) => {
                let message = hex_error_message(err);
                self.editing = Some(buffer);
                Err(message)
            }
        }
    }

    fn cancel_edit_inner(&mut self) {
        self.editing = None;
    }

    fn navigate_inner(&mut self, direction: NavDirection, extend_selection: bool) -> bool {
        let total = word_count(self.bytes.len(), self.word_size);
        if total == 0 {
            return false;
        }
        self.error = None;
        let Some(current) = self.selected else {
            let index = match direction {
                NavDirection::End => total - 1,
                _ => 0,
            };
            self.selected = Some(index);
            return true;
        };
        let Some(next) = navigate(current, total, direction, BYTES_PER_ROW) else {
            return false;
        };
        if extend_selection {
            let anchor = self.anchor.unwrap_or(current);
            self.anchor = Some(anchor);
            self.selection = Some(selection_range(anchor, next));
        } else {
            self.anchor = None;
            self.selection = None;
        }
        self.selected = Some(next);
        self.editing = None;
        true
    }

    fn copy_action(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(text) = self.copy_text() else {
            return false;
        };
        cx.write_to_clipboard(gpui::ClipboardItem::new_string(text));
        cx.emit(DataViewEvent::Toast(
            t(self.lang, "toast.copied").to_string(),
        ));
        true
    }

    fn cut_action(&mut self, cx: &mut Context<Self>) -> bool {
        if !self.editable {
            cx.emit(DataViewEvent::Toast(
                t(self.lang, "data.readonly").to_string(),
            ));
            return false;
        }
        let Some(text) = self.copy_text() else {
            return false;
        };
        cx.write_to_clipboard(gpui::ClipboardItem::new_string(text));
        if !self.clear_selection_inner() {
            return false;
        }
        cx.emit(DataViewEvent::Toast(t(self.lang, "toast.cut").to_string()));
        cx.notify();
        true
    }

    fn paste_action(&mut self, cx: &mut Context<Self>) -> bool {
        if !self.editable {
            cx.emit(DataViewEvent::Toast(
                t(self.lang, "data.readonly").to_string(),
            ));
            return false;
        }
        let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) else {
            cx.emit(DataViewEvent::Toast(
                t(self.lang, "toast.clipboard_empty").to_string(),
            ));
            return false;
        };
        if self.editing.is_some() {
            let digits: Vec<char> = text.chars().filter(|ch| ch.is_ascii_hexdigit()).collect();
            if let Some(buffer) = self.editing.as_mut() {
                for ch in digits {
                    if !buffer.push_hex(ch, self.word_size) {
                        break;
                    }
                }
            }
            self.error = None;
            cx.emit(DataViewEvent::Toast(
                t(self.lang, "toast.pasted").to_string(),
            ));
            cx.notify();
            return true;
        }
        match self.paste_text_inner(&text) {
            Ok(_) => {
                cx.emit(DataViewEvent::Toast(
                    t(self.lang, "toast.pasted").to_string(),
                ));
                cx.notify();
                true
            }
            Err(err) => {
                let message = format!("{}: {err}", t(self.lang, "data.error"));
                self.error = Some(message.clone());
                cx.emit(DataViewEvent::Toast(message));
                cx.notify();
                false
            }
        }
    }

    fn undo_action(&mut self, cx: &mut Context<Self>) {
        if self.undo_inner() {
            cx.emit(DataViewEvent::Toast(t(self.lang, "toast.undo").to_string()));
            cx.notify();
        }
    }

    fn redo_action(&mut self, cx: &mut Context<Self>) {
        if self.redo_inner() {
            cx.emit(DataViewEvent::Toast(t(self.lang, "toast.redo").to_string()));
            cx.notify();
        }
    }

    fn on_key_down(&mut self, ev: &KeyDownEvent, _window: &mut Window, cx: &mut Context<Self>) {
        let key = ev.keystroke.key.as_str();
        let modifiers = ev.keystroke.modifiers;
        let ctrl = modifiers.control || modifiers.platform;
        let alt = modifiers.alt;
        if self.editing.is_some() {
            if ctrl {
                match key {
                    "c" => {
                        self.copy_action(cx);
                        cx.stop_propagation();
                    }
                    "x" => {
                        self.cut_action(cx);
                        cx.stop_propagation();
                    }
                    "v" => {
                        self.paste_action(cx);
                        cx.stop_propagation();
                    }
                    _ => {}
                }
                return;
            }
            if alt {
                return;
            }
            match key {
                "escape" => {
                    self.cancel_edit_inner();
                    cx.stop_propagation();
                    cx.notify();
                }
                "enter" | "return" => {
                    let _ = self.commit_pending(cx);
                    cx.stop_propagation();
                    cx.notify();
                }
                "tab" => {
                    if self.commit_pending(cx) {
                        self.navigate_inner(NavDirection::Right, false);
                    }
                    cx.stop_propagation();
                    cx.notify();
                }
                "left" | "right" | "up" | "down" => {
                    if self.commit_pending(cx) {
                        let direction = match key {
                            "left" => NavDirection::Left,
                            "right" => NavDirection::Right,
                            "up" => NavDirection::Up,
                            _ => NavDirection::Down,
                        };
                        self.navigate_inner(direction, false);
                    }
                    cx.stop_propagation();
                    cx.notify();
                }
                "backspace" => {
                    if let Some(buffer) = self.editing.as_mut() {
                        buffer.backspace();
                    }
                    cx.stop_propagation();
                    cx.notify();
                }
                _ => {
                    if let Some(ch) = ev
                        .keystroke
                        .key_char
                        .as_deref()
                        .and_then(|s| s.chars().next())
                        && ch.is_ascii_hexdigit()
                    {
                        if let Some(buffer) = self.editing.as_mut() {
                            buffer.push_hex(ch, self.word_size);
                        }
                        cx.stop_propagation();
                        cx.notify();
                    }
                }
            }
            return;
        }
        if ctrl {
            match key {
                "a" => {
                    if self.select_all_inner() {
                        cx.stop_propagation();
                        cx.notify();
                    }
                }
                "c" => {
                    if self.copy_action(cx) {
                        cx.stop_propagation();
                    }
                }
                "x" => {
                    if self.cut_action(cx) {
                        cx.stop_propagation();
                    }
                }
                "v" => {
                    self.paste_action(cx);
                    cx.stop_propagation();
                }
                "z" => {
                    if modifiers.shift {
                        self.redo_action(cx);
                    } else {
                        self.undo_action(cx);
                    }
                    cx.stop_propagation();
                }
                "y" => {
                    self.redo_action(cx);
                    cx.stop_propagation();
                }
                "enter" | "return" => {
                    self.apply_action(cx);
                    cx.stop_propagation();
                }
                _ => {}
            }
            return;
        }
        if alt {
            return;
        }
        let direction = match key {
            "left" => Some(NavDirection::Left),
            "right" => Some(NavDirection::Right),
            "up" => Some(NavDirection::Up),
            "down" => Some(NavDirection::Down),
            "home" => Some(NavDirection::Home),
            "end" => Some(NavDirection::End),
            "pageup" => Some(NavDirection::PageUp),
            "pagedown" => Some(NavDirection::PageDown),
            _ => None,
        };
        if let Some(direction) = direction {
            if self.navigate_inner(direction, modifiers.shift) {
                cx.stop_propagation();
                cx.notify();
            }
            return;
        }
        match key {
            "enter" | "return" => {
                if self.editable
                    && let Some(index) = self.selected
                {
                    self.editing = Some(EditBuffer::new(index));
                    self.error = None;
                    cx.stop_propagation();
                    cx.notify();
                }
            }
            "escape" => {
                cx.stop_propagation();
                cx.emit(DataViewEvent::Close);
            }
            "delete" | "backspace" => {
                if self.clear_selection_inner() {
                    cx.emit(DataViewEvent::Toast(
                        t(self.lang, "toast.deleted").to_string(),
                    ));
                    cx.stop_propagation();
                    cx.notify();
                }
            }
            _ => {
                if let Some(ch) = ev
                    .keystroke
                    .key_char
                    .as_deref()
                    .and_then(|s| s.chars().next())
                    && ch.is_ascii_hexdigit()
                    && self.start_edit_with_digit(ch)
                {
                    cx.stop_propagation();
                    cx.notify();
                }
            }
        }
    }

    fn import_dialog(&mut self, cx: &mut Context<Self>) {
        if !self.editable {
            cx.emit(DataViewEvent::Toast(
                t(self.lang, "data.readonly").to_string(),
            ));
            return;
        }
        let Some(path) = rfd::FileDialog::new()
            .add_filter("Hex", &["hex", "txt"])
            .pick_file()
        else {
            return;
        };
        let parsed = std::fs::read_to_string(&path)
            .map_err(|e| e.to_string())
            .and_then(|text| parse_hex_text(&text));
        match parsed {
            Ok(bytes) => {
                self.push_undo();
                self.bytes = bytes;
                self.selected = None;
                self.selection = None;
                self.anchor = None;
                self.editing = None;
                self.error = None;
                cx.emit(DataViewEvent::Toast(
                    t(self.lang, "data.imported").to_string(),
                ));
                cx.notify();
            }
            Err(err) => {
                let message = format!("{}: {err}", t(self.lang, "data.error"));
                self.error = Some(message.clone());
                cx.emit(DataViewEvent::Toast(message));
                cx.notify();
            }
        }
    }

    fn export_dialog(&mut self, cx: &mut Context<Self>) {
        if !self.commit_pending(cx) {
            return;
        }
        let Some(path) = rfd::FileDialog::new()
            .add_filter("Hex", &["hex"])
            .set_file_name("data.hex")
            .save_file()
        else {
            return;
        };
        let text = format_hex_text(&self.bytes);
        match atomic_write(&path, &text) {
            Ok(()) => {
                self.error = None;
                cx.emit(DataViewEvent::Toast(
                    t(self.lang, "data.exported").to_string(),
                ));
                cx.notify();
            }
            Err(err) => {
                let message = format!("{}: {err}", t(self.lang, "data.error"));
                self.error = Some(message.clone());
                cx.emit(DataViewEvent::Toast(message));
                cx.notify();
            }
        }
    }

    fn apply_action(&mut self, cx: &mut Context<Self>) {
        if !self.editable {
            cx.emit(DataViewEvent::Toast(
                t(self.lang, "data.readonly").to_string(),
            ));
            return;
        }
        if !self.commit_pending(cx) {
            return;
        }
        self.error = None;
        cx.emit(DataViewEvent::Apply(self.bytes.clone()));
        cx.emit(DataViewEvent::Toast(
            t(self.lang, "data.applied").to_string(),
        ));
        cx.notify();
    }

    fn cancel_action(&mut self, cx: &mut Context<Self>) {
        cx.emit(DataViewEvent::Close);
    }
}

fn hex_error_message(err: HexError) -> String {
    match err {
        HexError::Empty => "empty value".to_string(),
        HexError::InvalidChar(ch) => format!("invalid hex digit '{ch}'"),
        HexError::TooLong => "value too long".to_string(),
    }
}

/// Parses clipboard text into words for the current word size. Accepts
/// whitespace/comma/semicolon separated hex words, optional `0x` prefixes and
/// contiguous hex strings that are a multiple of the word width.
fn parse_paste_words(text: &str, word_size: WordSize) -> Result<Vec<u32>, String> {
    let digits = word_size.hex_digits();
    let mut words = Vec::new();
    for raw in text.split(|c: char| c.is_whitespace() || c == ',' || c == ';') {
        let token = raw.trim();
        if token.is_empty() {
            continue;
        }
        let body = strip_hex_prefix(token);
        if body.is_empty() {
            return Err(hex_error_message(HexError::Empty));
        }
        if body.len() <= digits {
            let value = parse_hex(body, word_size).map_err(hex_error_message)?;
            words.push(value);
        } else if body.len().is_multiple_of(digits) {
            for chunk in body.as_bytes().chunks(digits) {
                let chunk = std::str::from_utf8(chunk)
                    .map_err(|_| hex_error_message(HexError::InvalidChar('?')))?;
                let value = parse_hex(chunk, word_size).map_err(hex_error_message)?;
                words.push(value);
            }
        } else {
            return Err(hex_error_message(HexError::TooLong));
        }
    }
    if words.is_empty() {
        return Err(hex_error_message(HexError::Empty));
    }
    Ok(words)
}

fn error_bar(theme: &Theme, message: &str) -> Div {
    let tokens = &theme.tokens;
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
        .child(widgets::field_error(theme, message.to_owned()))
}

fn strip_hex_prefix(token: &str) -> &str {
    token
        .strip_prefix("0x")
        .or_else(|| token.strip_prefix("0X"))
        .unwrap_or(token)
}

/// Parses a simple hex text file: whitespace/comma separated hex bytes, or
/// contiguous even-length hex strings, with `#` / `//` comments.
fn parse_hex_text(text: &str) -> Result<Vec<u8>, String> {
    let mut bytes = Vec::new();
    for (line_index, raw_line) in text.lines().enumerate() {
        let line_number = line_index + 1;
        let line = raw_line.split('#').next().unwrap_or("");
        let line = line.split("//").next().unwrap_or("");
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let tokens: Vec<&str> = line
            .split(|c: char| c.is_whitespace() || c == ',' || c == ';')
            .filter(|token| !token.is_empty())
            .collect();
        if tokens.len() == 1 {
            let body = strip_hex_prefix(tokens[0]);
            if body.is_empty() {
                return Err(format!("line {line_number}: empty value"));
            }
            if !body.len().is_multiple_of(2) {
                return Err(format!(
                    "line {line_number}: odd number of hex digits in '{}'",
                    tokens[0]
                ));
            }
            for pair in body.as_bytes().chunks(2) {
                let pair = std::str::from_utf8(pair)
                    .map_err(|_| format!("line {line_number}: invalid hex"))?;
                let value = u8::from_str_radix(pair, 16)
                    .map_err(|_| format!("line {line_number}: invalid hex byte '{pair}'"))?;
                bytes.push(value);
            }
        } else {
            for token in tokens {
                let body = strip_hex_prefix(token);
                if body.len() != 2 {
                    return Err(format!(
                        "line {line_number}: expected two hex digits, got '{token}'"
                    ));
                }
                let value = u8::from_str_radix(body, 16)
                    .map_err(|_| format!("line {line_number}: invalid hex byte '{token}'"))?;
                bytes.push(value);
            }
        }
    }
    Ok(bytes)
}

/// Formats bytes as uppercase hex, 16 bytes per line.
fn format_hex_text(bytes: &[u8]) -> String {
    let mut out = String::new();
    for (line_index, chunk) in bytes.chunks(HEX_BYTES_PER_LINE).enumerate() {
        if line_index > 0 {
            out.push('\n');
        }
        for (index, byte) in chunk.iter().enumerate() {
            if index > 0 {
                out.push(' ');
            }
            out.push_str(&format!("{byte:02X}"));
        }
    }
    if !out.is_empty() {
        out.push('\n');
    }
    out
}

impl Render for DataView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = Theme::of(cx).clone();
        let (overlay_w, overlay_h) = skin::fit_overlay_size(
            window,
            theme.layout.palette_width * DATA_WIDTH_SCALE,
            theme.layout.row * DATA_HEIGHT_ROWS,
        );
        let tokens = &theme.tokens;
        let lang = self.lang;

        let title = if self.title.is_empty() {
            t(lang, "data.title").to_owned()
        } else {
            self.title.clone()
        };
        let subtitle = format!(
            "{} {} \u{00b7} {} {}",
            self.bytes.len(),
            t(lang, "data.bytes"),
            t(lang, "data.word_size"),
            self.word_size.bits()
        );
        let (status_label, status_tone) = if self.editable {
            (t(lang, "data.editable"), widgets::Tone::Info)
        } else {
            (t(lang, "data.readonly"), widgets::Tone::Neutral)
        };
        let close = widgets::button(
            &theme,
            "data-close",
            t(lang, "view.close"),
            ButtonVariant::Ghost,
            ButtonSize::Sm,
            ControlState::new(),
            None,
        )
        .on_click(cx.listener(|_, _: &ClickEvent, _window, cx| {
            cx.emit(DataViewEvent::Close);
        }));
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
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(tokens.ink)
                            .child(title),
                    )
                    .child(
                        div()
                            .font_family(theme.fonts.mono.clone())
                            .text_size(px(theme.sizes.xs))
                            .text_color(tokens.ink3)
                            .child(subtitle),
                    )
                    .child(widgets::status_badge(&theme, status_label, status_tone)),
            )
            .child(close);

        let size_labels = [
            gpui::SharedString::from("8"),
            gpui::SharedString::from("16"),
            gpui::SharedString::from("32"),
        ];
        let this_size = cx.entity();
        let size_control = widgets::segmented_control(
            &theme,
            "data-word-size",
            &size_labels,
            self.word_size.index(),
            ControlState::new(),
            None,
            move |event: &SegmentSelected, _window, cx| {
                if let Some(size) = WordSize::ALL.get(event.0) {
                    let size = *size;
                    this_size.update(cx, |view, cx| view.on_word_size_changed(size, cx));
                }
            },
        );
        let import_state = if self.editable {
            ControlState::new()
        } else {
            ControlState::disabled()
        };
        let undo_state = if self.can_undo() {
            ControlState::new()
        } else {
            ControlState::disabled()
        };
        let redo_state = if self.can_redo() {
            ControlState::new()
        } else {
            ControlState::disabled()
        };
        let undo = widgets::button(
            &theme,
            "data-undo",
            t(lang, "menu.undo"),
            ButtonVariant::Ghost,
            ButtonSize::Sm,
            undo_state,
            None,
        )
        .on_click(cx.listener(|this, _: &ClickEvent, _window, cx| this.undo_action(cx)));
        let redo = widgets::button(
            &theme,
            "data-redo",
            t(lang, "menu.redo"),
            ButtonVariant::Ghost,
            ButtonSize::Sm,
            redo_state,
            None,
        )
        .on_click(cx.listener(|this, _: &ClickEvent, _window, cx| this.redo_action(cx)));
        let import = widgets::button(
            &theme,
            "data-import",
            t(lang, "data.import"),
            ButtonVariant::Secondary,
            ButtonSize::Sm,
            import_state,
            None,
        )
        .on_click(cx.listener(|this, _: &ClickEvent, _window, cx| this.import_dialog(cx)));
        let export = widgets::button(
            &theme,
            "data-export",
            t(lang, "data.export"),
            ButtonVariant::Secondary,
            ButtonSize::Sm,
            ControlState::new(),
            None,
        )
        .on_click(cx.listener(|this, _: &ClickEvent, _window, cx| this.export_dialog(cx)));
        let apply = widgets::button(
            &theme,
            "data-apply",
            t(lang, "data.apply"),
            ButtonVariant::Primary,
            ButtonSize::Sm,
            import_state,
            None,
        )
        .on_click(cx.listener(|this, _: &ClickEvent, _window, cx| this.apply_action(cx)));
        let cancel = widgets::button(
            &theme,
            "data-cancel",
            t(lang, "data.cancel"),
            ButtonVariant::Secondary,
            ButtonSize::Sm,
            ControlState::new(),
            None,
        )
        .on_click(cx.listener(|this, _: &ClickEvent, _window, cx| this.cancel_action(cx)));
        let toolbar = div()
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
            .child(
                div()
                    .text_size(px(theme.sizes.xs))
                    .text_color(tokens.ink2)
                    .child(t(lang, "data.word_size")),
            )
            .child(size_control)
            .child(undo)
            .child(redo)
            .child(import)
            .child(export)
            .child(apply)
            .child(cancel);

        let mut labels = DataEditorLabels::from_lang(lang);
        labels.empty = t(lang, "data.no_selection").to_owned();
        labels.address = t(lang, "data.address").to_owned();
        labels.hex = t(lang, "key_intFormat_hex").to_owned();
        labels.ascii = t(lang, "key_intFormat_ascii").to_owned();
        labels.word_size = t(lang, "data.word_size").to_owned();
        labels.editable = t(lang, "data.editable").to_owned();
        labels.read_only = t(lang, "data.readonly").to_owned();
        let props = DataEditorProps {
            id: "data-view".to_owned(),
            bytes: self.bytes.clone(),
            word_size: self.word_size,
            bytes_per_row: BYTES_PER_ROW,
            base_address: BASE_ADDRESS,
            selected: self.selected,
            selection: self.selection,
            editing: self.editing.clone(),
            editable: self.editable,
            labels,
        };
        let this_cell = cx.entity();
        let this_size = cx.entity();
        let handlers = DataEditorHandlers {
            on_cell: Some(Rc::new(move |event: &CellClicked, window, cx| {
                let index = event.index;
                let double_click = event.double_click;
                this_cell.update(cx, |view, cx| {
                    view.on_cell_click(index, double_click, window, cx);
                });
            })),
            on_word_size: Some(Rc::new(move |event: &WordSizeChanged, _window, cx| {
                let size = event.size;
                this_size.update(cx, |view, cx| view.on_word_size_changed(size, cx));
            })),
        };
        let grid = div()
            .flex_1()
            .min_h(px(0.))
            .rounded(px(theme.radii.md))
            .border_1()
            .border_color(tokens.line)
            .overflow_hidden()
            .child(render_with_handlers(&theme, &props, handlers));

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
            .child(header)
            .child(toolbar);
        if let Some(error) = &self.error {
            root = root.child(error_bar(&theme, error));
        }
        root.child(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_h(px(0.))
                .p(px(space::S3))
                .child(grid),
        )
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

pub(crate) fn atomic_write(path: &Path, text: &str) -> Result<(), String> {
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
    use digital_ui::views::data_editor::{format_hex, parse_hex, word_at};

    #[test]
    fn parse_and_format_roundtrip() {
        let bytes: Vec<u8> = (0..40).map(|i| (i * 7) as u8).collect();
        let text = format_hex_text(&bytes);
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines.len(), 3);
        assert_eq!(lines[0].split_whitespace().count(), 16);
        assert_eq!(lines[2].split_whitespace().count(), 8);
        assert_eq!(parse_hex_text(&text).unwrap(), bytes);
        assert_eq!(format_hex_text(&[]), "");
        assert_eq!(parse_hex_text("").unwrap(), Vec::<u8>::new());
    }

    #[test]
    fn parse_hex_text_accepts_common_formats() {
        assert_eq!(
            parse_hex_text("00 01 FF\n0x0A, 0x0B\n0001FE\n").unwrap(),
            vec![0x00, 0x01, 0xFF, 0x0A, 0x0B, 0x00, 0x01, 0xFE]
        );
        assert_eq!(
            parse_hex_text("# comment\n\nAB // trailing\n").unwrap(),
            vec![0xAB]
        );
        assert!(parse_hex_text("0").is_err());
        assert!(parse_hex_text("GG").is_err());
        assert!(parse_hex_text("00 1").is_err());
    }

    #[test]
    fn edit_buffer_commit_and_cancel() {
        let mut view = DataView::new_inner(
            "ROM".to_string(),
            vec![0x00, 0x11, 0x22, 0x33],
            WordSize::Bits8,
            true,
            Language::En,
        );
        assert!(view.on_cell_inner(1, true));
        let buffer = view.editing.as_mut().unwrap();
        assert!(buffer.push_hex('A', WordSize::Bits8));
        assert!(buffer.push_hex('b', WordSize::Bits8));
        assert!(!buffer.push_hex('C', WordSize::Bits8));
        assert_eq!(buffer.text, "AB");
        assert!(view.commit_edit_inner().unwrap());
        assert!(view.editing.is_none());
        assert_eq!(view.bytes(), &[0x00, 0xAB, 0x22, 0x33]);

        assert!(view.on_cell_inner(2, true));
        view.editing
            .as_mut()
            .unwrap()
            .push_hex('F', WordSize::Bits8);
        view.cancel_edit_inner();
        assert!(view.editing.is_none());
        assert_eq!(view.bytes()[2], 0x22);

        // Empty buffer commits as a no-op.
        assert!(view.on_cell_inner(3, true));
        assert!(!view.commit_edit_inner().unwrap());
        assert_eq!(view.bytes()[3], 0x33);
    }

    #[test]
    fn edit_buffer_uses_word_size() {
        let mut view = DataView::new_inner(
            "RAM".to_string(),
            vec![0; 8],
            WordSize::Bits16,
            true,
            Language::En,
        );
        assert!(view.on_cell_inner(1, true));
        let buffer = view.editing.as_mut().unwrap();
        for ch in "1234".chars() {
            assert!(buffer.push_hex(ch, WordSize::Bits16));
        }
        assert!(!buffer.push_hex('5', WordSize::Bits16));
        assert!(view.commit_edit_inner().unwrap());
        assert_eq!(view.bytes(), &[0, 0, 0x12, 0x34, 0, 0, 0, 0]);
        assert_eq!(word_at(view.bytes(), 1, WordSize::Bits16), 0x1234);
        assert_eq!(format_hex(0x1234, WordSize::Bits16), "1234");
        assert_eq!(parse_hex("0x12", WordSize::Bits8).unwrap(), 0x12);
    }

    #[test]
    fn navigation_moves_and_selects() {
        let mut view = DataView::new_inner(
            "ROM".to_string(),
            vec![0; 64],
            WordSize::Bits8,
            true,
            Language::En,
        );
        assert!(view.navigate_inner(NavDirection::Right, false));
        assert_eq!(view.selected(), Some(0));
        assert!(view.navigate_inner(NavDirection::Right, false));
        assert_eq!(view.selected(), Some(1));
        assert!(view.navigate_inner(NavDirection::Down, false));
        assert_eq!(view.selected(), Some(17));
        assert!(view.navigate_inner(NavDirection::Up, false));
        assert_eq!(view.selected(), Some(1));
        assert!(view.navigate_inner(NavDirection::Left, false));
        assert_eq!(view.selected(), Some(0));
        assert!(!view.navigate_inner(NavDirection::Left, false));
        assert!(view.navigate_inner(NavDirection::End, false));
        assert_eq!(view.selected(), Some(63));
        assert!(view.navigate_inner(NavDirection::Home, false));
        assert_eq!(view.selected(), Some(0));
        assert!(view.navigate_inner(NavDirection::PageDown, false));
        assert_eq!(view.selected(), Some(63));
        assert!(view.navigate_inner(NavDirection::PageUp, false));
        assert_eq!(view.selected(), Some(0));

        // Shift+Right extends the selection range.
        assert!(view.navigate_inner(NavDirection::Right, true));
        assert_eq!(view.selected(), Some(1));
        assert_eq!(view.selection, Some((0, 1)));
        assert!(view.navigate_inner(NavDirection::Right, true));
        assert_eq!(view.selection, Some((0, 2)));
        assert!(view.navigate_inner(NavDirection::Left, false));
        assert_eq!(view.selection, None);
        assert_eq!(view.selected(), Some(1));
    }

    #[test]
    fn word_size_switch_clamps_selection() {
        let mut view = DataView::new_inner(
            "ROM".to_string(),
            vec![0; 8],
            WordSize::Bits8,
            true,
            Language::En,
        );
        view.selected = Some(7);
        view.on_word_size_inner(WordSize::Bits16);
        assert_eq!(view.word_size(), WordSize::Bits16);
        assert_eq!(view.selected(), Some(3));
        view.on_word_size_inner(WordSize::Bits32);
        assert_eq!(view.selected(), Some(1));
        view.on_word_size_inner(WordSize::Bits8);
        assert_eq!(view.selected(), Some(1));
        assert_eq!(word_count(view.bytes().len(), view.word_size()), 8);
    }

    #[test]
    fn cell_click_selects_and_double_click_edits() {
        let mut view = DataView::new_inner(
            "ROM".to_string(),
            vec![0; 4],
            WordSize::Bits8,
            true,
            Language::En,
        );
        assert!(!view.on_cell_inner(2, false));
        assert_eq!(view.selected(), Some(2));
        assert!(view.editing.is_none());
        assert!(view.on_cell_inner(2, true));
        assert_eq!(view.editing.as_ref().unwrap().word_index, 2);
        assert!(!view.on_cell_inner(99, true));
        assert_eq!(view.selected(), Some(2));

        let mut readonly = DataView::new_inner(
            "ROM".to_string(),
            vec![0; 4],
            WordSize::Bits8,
            false,
            Language::En,
        );
        assert!(!readonly.on_cell_inner(1, true));
        assert!(readonly.editing.is_none());
        assert_eq!(readonly.selected(), Some(1));
    }

    #[test]
    fn set_bytes_resets_and_clamps() {
        let mut view = DataView::new_inner(
            "ROM".to_string(),
            vec![0; 16],
            WordSize::Bits8,
            true,
            Language::En,
        );
        view.selected = Some(15);
        view.editing = Some(EditBuffer::new(15));
        view.bytes = vec![0; 4];
        view.editing = None;
        view.clamp_selection();
        assert_eq!(view.selected(), Some(3));
    }

    #[test]
    fn hex_error_messages_are_non_empty() {
        assert!(!hex_error_message(HexError::Empty).is_empty());
        assert!(!hex_error_message(HexError::TooLong).is_empty());
        assert!(hex_error_message(HexError::InvalidChar('Z')).contains('Z'));
    }

    #[test]
    fn undo_redo_restores_buffer_snapshots() {
        let mut view = DataView::new_inner(
            "ROM".to_string(),
            vec![0x00, 0x11, 0x22, 0x33],
            WordSize::Bits8,
            true,
            Language::En,
        );
        assert!(!view.can_undo());
        assert!(!view.undo_inner());
        assert!(view.on_cell_inner(1, true));
        view.editing
            .as_mut()
            .unwrap()
            .push_hex('A', WordSize::Bits8);
        view.editing
            .as_mut()
            .unwrap()
            .push_hex('B', WordSize::Bits8);
        assert!(view.commit_edit_inner().unwrap());
        assert_eq!(view.bytes(), &[0x00, 0xAB, 0x22, 0x33]);
        assert!(view.can_undo());
        assert!(!view.can_redo());

        assert!(view.undo_inner());
        assert_eq!(view.bytes(), &[0x00, 0x11, 0x22, 0x33]);
        assert!(view.can_redo());
        assert!(view.redo_inner());
        assert_eq!(view.bytes(), &[0x00, 0xAB, 0x22, 0x33]);
        assert!(!view.can_redo());

        // A new edit clears the redo stack.
        assert!(view.undo_inner());
        assert!(view.on_cell_inner(0, true));
        view.editing
            .as_mut()
            .unwrap()
            .push_hex('F', WordSize::Bits8);
        view.editing
            .as_mut()
            .unwrap()
            .push_hex('F', WordSize::Bits8);
        assert!(view.commit_edit_inner().unwrap());
        assert!(!view.can_redo());
        assert_eq!(view.bytes()[0], 0xFF);
    }

    #[test]
    fn paste_parses_words_and_contiguous_hex() {
        assert_eq!(
            parse_paste_words("00 11 22", WordSize::Bits8).unwrap(),
            vec![0x00, 0x11, 0x22]
        );
        assert_eq!(
            parse_paste_words("0x12, 0x34; 56", WordSize::Bits8).unwrap(),
            vec![0x12, 0x34, 0x56]
        );
        assert_eq!(
            parse_paste_words("00112233", WordSize::Bits16).unwrap(),
            vec![0x0011, 0x2233]
        );
        assert_eq!(
            parse_paste_words("00112233", WordSize::Bits8).unwrap(),
            vec![0x00, 0x11, 0x22, 0x33]
        );
        assert!(parse_paste_words("", WordSize::Bits8).is_err());
        assert!(parse_paste_words("GG", WordSize::Bits8).is_err());
        assert!(parse_paste_words("123", WordSize::Bits8).is_err());
        assert!(parse_paste_words("001122", WordSize::Bits16).is_err());

        let mut view = DataView::new_inner(
            "RAM".to_string(),
            vec![0; 8],
            WordSize::Bits16,
            true,
            Language::En,
        );
        view.selected = Some(1);
        assert_eq!(view.paste_text_inner("ABCD 1234").unwrap(), 2);
        assert_eq!(view.bytes(), &[0, 0, 0xAB, 0xCD, 0x12, 0x34, 0, 0]);
        assert_eq!(view.selected(), Some(1));
        assert_eq!(view.selection(), Some((1, 2)));
        assert!(view.can_undo());
        assert!(view.undo_inner());
        assert_eq!(view.bytes(), &[0; 8]);
    }

    #[test]
    fn selection_copy_clear_and_select_all() {
        let mut view = DataView::new_inner(
            "ROM".to_string(),
            vec![0x00, 0x11, 0x22, 0x33],
            WordSize::Bits8,
            true,
            Language::En,
        );
        assert_eq!(view.copy_text(), None);
        assert!(view.select_all_inner());
        assert_eq!(view.selection(), Some((0, 3)));
        assert_eq!(view.copy_text().as_deref(), Some("00 11 22 33"));
        assert!(view.clear_selection_inner());
        assert_eq!(view.bytes(), &[0, 0, 0, 0]);
        assert!(view.undo_inner());
        assert_eq!(view.bytes(), &[0x00, 0x11, 0x22, 0x33]);

        view.selected = Some(1);
        view.selection = Some((1, 2));
        assert_eq!(view.copy_text().as_deref(), Some("11 22"));
        assert!(view.clear_selection_inner());
        assert_eq!(view.bytes(), &[0x00, 0x00, 0x00, 0x33]);

        let mut readonly = DataView::new_inner(
            "ROM".to_string(),
            vec![0xAA],
            WordSize::Bits8,
            false,
            Language::En,
        );
        readonly.selected = Some(0);
        assert!(!readonly.clear_selection_inner());
        assert!(!readonly.start_edit_with_digit('1'));
        assert_eq!(readonly.bytes(), &[0xAA]);
    }

    #[test]
    fn invalid_edit_buffer_is_rejected_without_mutation() {
        let mut view = DataView::new_inner(
            "ROM".to_string(),
            vec![0x12, 0x34],
            WordSize::Bits8,
            true,
            Language::En,
        );
        view.editing = Some(EditBuffer {
            word_index: 0,
            text: "XYZ".to_owned(),
        });
        assert!(view.commit_edit_inner().is_err());
        assert!(view.editing.is_some());
        assert_eq!(view.bytes(), &[0x12, 0x34]);
        assert!(!view.can_undo());
        view.editing = Some(EditBuffer {
            word_index: 0,
            text: "123".to_owned(),
        });
        assert!(view.commit_edit_inner().is_err());
        assert_eq!(view.bytes(), &[0x12, 0x34]);
        assert!(!view.can_undo());
    }

    #[test]
    fn typing_hex_digit_starts_editing() {
        let mut view = DataView::new_inner(
            "ROM".to_string(),
            vec![0x00, 0x11],
            WordSize::Bits8,
            true,
            Language::En,
        );
        assert!(!view.start_edit_with_digit('A'));
        view.selected = Some(1);
        assert!(view.start_edit_with_digit('a'));
        let buffer = view.editing.as_ref().unwrap();
        assert_eq!(buffer.word_index, 1);
        assert_eq!(buffer.text, "A");
        assert!(view.commit_edit_inner().unwrap());
        assert_eq!(view.bytes(), &[0x00, 0x0A]);
        assert_eq!(view.copy_text().as_deref(), Some("0A"));
    }
}
