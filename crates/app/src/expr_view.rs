//! Boolean expression input dialog view controller (ANALYSE-06).
//!
//! Wraps a multi-line, IME-capable expression editor with live parsing and a
//! truth-table preview. Valid expressions can be opened in the truth-table
//! editor or turned directly into a `.dig` circuit.

use std::ops::Range;

use digital_analysis::TruthTable;
use digital_analysis::builder::{
    BuilderOptions, build_circuit_from_truth_table, circuit_to_dig_xml,
};
use digital_analysis::expression::Expression;
use digital_analysis::expression::parser::parse_expression_positioned;
use digital_analysis::expression::truth::{TableFromExpressionError, expressions_to_truth_table};
use digital_ui::views::truth_table::{
    BitValue, TruthRow, TruthTableLabels, TruthTableProps, render as render_truth_table,
};
use digital_ui::widgets::{self, ButtonSize, ButtonVariant, ControlState, space};
use digital_ui::{Language, Theme, t};
use gpui::{
    App, Bounds, ClickEvent, ClipboardItem, Context, CursorStyle, Element, ElementId,
    ElementInputHandler, Entity, EntityInputHandler, EventEmitter, FocusHandle, Focusable,
    FontWeight, GlobalElementId, IntoElement, KeyDownEvent, LayoutId, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, PaintQuad, Pixels, Point, Render, ShapedLine, SharedString,
    Style, Subscription, TextRun, UTF16Selection, UnderlineStyle, Window, div, fill, point,
    prelude::*, px, relative, size,
};
use unicode_segmentation::UnicodeSegmentation;

use crate::skin;

/// Overlay width as a multiple of `layout.palette_width`.
const EXPR_WIDTH_SCALE: f32 = 1.7;
/// Overlay height in `layout.row` units.
const EXPR_HEIGHT_ROWS: f32 = 24.0;
/// Height of the multi-line expression input in `layout.row` units.
const EXPR_INPUT_ROWS: f32 = 6.0;

/// Events emitted by [`ExprView`].
#[derive(Debug)]
pub enum ExprViewEvent {
    Close,
    Toast(String),
    /// The expressions parsed successfully; open the truth-table editor.
    OpenTruthTable(Box<TruthTable>),
    /// Build a circuit from the expressions; `xml` is a `.dig` document.
    CreateCircuit {
        xml: String,
        name: String,
    },
}

/// A parse or evaluation error shown below the expression input.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExprError {
    pub message: String,
    /// 1-based line of the offending token, when available.
    pub line: Option<usize>,
    /// 1-based column of the offending token, when available.
    pub column: Option<usize>,
    /// Source line plus a caret line pointing at the offending token.
    pub snippet: Option<String>,
}

/// Result of analysing the expression text.
struct ExprAnalysis {
    parsed: Option<Vec<Expression>>,
    table: Option<TruthTable>,
    error: Option<ExprError>,
}

fn analyze_text(text: &str, lang: Language) -> ExprAnalysis {
    if text.trim().is_empty() {
        return ExprAnalysis {
            parsed: None,
            table: None,
            error: None,
        };
    }
    match parse_expression_positioned(text) {
        Ok(expressions) => match expressions_to_truth_table(&expressions) {
            Ok(table) => ExprAnalysis {
                parsed: Some(expressions),
                table: Some(table),
                error: None,
            },
            Err(err) => ExprAnalysis {
                parsed: Some(expressions),
                table: None,
                error: Some(table_error(err, lang)),
            },
        },
        Err(err) => ExprAnalysis {
            parsed: None,
            table: None,
            error: Some(ExprError {
                message: err.message.clone(),
                line: Some(err.line),
                column: Some(err.column),
                snippet: Some(err.snippet(text)),
            }),
        },
    }
}

fn table_error(err: TableFromExpressionError, lang: Language) -> ExprError {
    let message = match err {
        TableFromExpressionError::TooManyVariables { count, max } => {
            format!("{} ({count}/{max})", t(lang, "expr.too_many_vars"))
        }
        other => other.to_string(),
    };
    ExprError {
        message,
        line: None,
        column: None,
        snippet: None,
    }
}

/// Builds the `.dig` XML and a suggested document name from a truth table.
fn build_circuit_xml(table: &TruthTable) -> Result<(String, String), String> {
    if table.result_count() == 0 {
        return Err("no outputs".to_string());
    }
    let options = BuilderOptions::default();
    let circuit = build_circuit_from_truth_table(table, &options).map_err(|e| e.message)?;
    let xml = circuit_to_dig_xml(&circuit);
    Ok((xml, circuit_name(table)))
}

fn circuit_name(table: &TruthTable) -> String {
    if table.result_count() == 1 {
        let name = table.get_result_name(0).trim();
        if !name.is_empty() {
            return name.to_string();
        }
    }
    "expression".to_string()
}

fn sanitize_ident(name: &str) -> String {
    let mut out = String::new();
    for ch in name.chars() {
        if ch.is_ascii_alphanumeric() || ch == '_' || ch == '\\' {
            out.push(ch);
        } else {
            out.push('_');
        }
    }
    if out.is_empty() {
        return "Y".to_string();
    }
    if out.chars().next().is_some_and(|c| c.is_ascii_digit()) {
        out.insert(0, 'Y');
    }
    out
}

/// Builds a starter expression from the current circuit's input/output names.
fn suggested_template(inputs: &[String], outputs: &[String]) -> String {
    let inputs: Vec<String> = inputs.iter().map(|n| sanitize_ident(n)).collect();
    let mut output = outputs
        .first()
        .map(|n| sanitize_ident(n))
        .unwrap_or_else(|| "Y".to_string());
    if inputs.iter().any(|n| n == &output) {
        output = format!("Y_{output}");
    }
    let body = match inputs.as_slice() {
        [] => "1".to_string(),
        [a] => a.clone(),
        [a, b, ..] => format!("{a} & {b}"),
    };
    if outputs.is_empty() {
        body
    } else {
        format!("let {output} = {body}")
    }
}

fn normalize_newlines(text: &str) -> String {
    text.replace("\r\n", "\n").replace('\r', "\n")
}

fn utf16_to_byte(text: &str, utf16_offset: usize) -> usize {
    let mut utf16 = 0usize;
    for (idx, ch) in text.char_indices() {
        if utf16 >= utf16_offset {
            return idx;
        }
        utf16 += ch.len_utf16();
    }
    text.len()
}

// ---------------------------------------------------------------------------
// Pure multi-line text buffer
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, Default)]
struct ExprBuffer {
    content: String,
    selected_range: Range<usize>,
    selection_reversed: bool,
    marked_range: Option<Range<usize>>,
}

impl ExprBuffer {
    fn content(&self) -> &str {
        &self.content
    }

    fn set_content(&mut self, text: &str) {
        self.content = normalize_newlines(text);
        self.selected_range = self.content.len()..self.content.len();
        self.selection_reversed = false;
        self.marked_range = None;
    }

    fn cursor_offset(&self) -> usize {
        if self.selection_reversed {
            self.selected_range.start
        } else {
            self.selected_range.end
        }
    }

    fn selected_text(&self) -> &str {
        &self.content[self.selected_range.clone()]
    }

    fn select_all(&mut self) {
        self.selected_range = 0..self.content.len();
        self.selection_reversed = false;
    }

    fn clamp_offset(&self, offset: usize) -> usize {
        let mut offset = offset.min(self.content.len());
        while offset > 0 && !self.content.is_char_boundary(offset) {
            offset -= 1;
        }
        offset
    }

    fn clamp_range(&self, mut range: Range<usize>) -> Range<usize> {
        let len = self.content.len();
        range.start = range.start.min(len);
        range.end = range.end.min(len);
        if range.start > range.end {
            std::mem::swap(&mut range.start, &mut range.end);
        }
        while range.start > 0 && !self.content.is_char_boundary(range.start) {
            range.start -= 1;
        }
        while range.end < len && !self.content.is_char_boundary(range.end) {
            range.end += 1;
        }
        range
    }

    fn move_to(&mut self, offset: usize) {
        let offset = self.clamp_offset(offset);
        self.selected_range = offset..offset;
        self.selection_reversed = false;
    }

    fn select_to(&mut self, offset: usize) {
        let offset = self.clamp_offset(offset);
        if self.selection_reversed {
            self.selected_range.start = offset;
        } else {
            self.selected_range.end = offset;
        }
        if self.selected_range.end < self.selected_range.start {
            self.selection_reversed = !self.selection_reversed;
            self.selected_range = self.selected_range.end..self.selected_range.start;
        }
    }

    fn previous_boundary(&self, offset: usize) -> usize {
        self.content
            .grapheme_indices(true)
            .rev()
            .find_map(|(idx, _)| (idx < offset).then_some(idx))
            .unwrap_or(0)
    }

    fn next_boundary(&self, offset: usize) -> usize {
        self.content
            .grapheme_indices(true)
            .find_map(|(idx, _)| (idx > offset).then_some(idx))
            .unwrap_or(self.content.len())
    }

    fn replace_range(&mut self, range: Range<usize>, text: &str) -> bool {
        let range = self.clamp_range(range);
        if range.is_empty() && text.is_empty() {
            return false;
        }
        let mut content = String::with_capacity(self.content.len() + text.len());
        content.push_str(&self.content[..range.start]);
        content.push_str(text);
        content.push_str(&self.content[range.end..]);
        self.content = content;
        let caret = range.start + text.len();
        self.selected_range = caret..caret;
        self.selection_reversed = false;
        self.marked_range = None;
        true
    }

    fn replace_selection(&mut self, text: &str) -> bool {
        self.replace_range(self.selected_range.clone(), text)
    }

    fn replace_and_mark(
        &mut self,
        range: Range<usize>,
        text: &str,
        selected: Option<Range<usize>>,
    ) {
        let range = self.clamp_range(range);
        let mut content = String::with_capacity(self.content.len() + text.len());
        content.push_str(&self.content[..range.start]);
        content.push_str(text);
        content.push_str(&self.content[range.end..]);
        self.content = content;
        self.marked_range = if text.is_empty() {
            None
        } else {
            Some(range.start..range.start + text.len())
        };
        let selected = selected.unwrap_or(text.len()..text.len());
        let start = range.start + selected.start.min(text.len());
        let end = range.start + selected.end.min(text.len());
        self.selected_range = start..end;
        self.selection_reversed = false;
    }

    fn backspace(&mut self) -> bool {
        if !self.selected_range.is_empty() {
            return self.replace_selection("");
        }
        let cursor = self.cursor_offset();
        let prev = self.previous_boundary(cursor);
        if prev == cursor {
            return false;
        }
        self.replace_range(prev..cursor, "")
    }

    fn delete(&mut self) -> bool {
        if !self.selected_range.is_empty() {
            return self.replace_selection("");
        }
        let cursor = self.cursor_offset();
        let next = self.next_boundary(cursor);
        if next == cursor {
            return false;
        }
        self.replace_range(cursor..next, "")
    }

    fn move_left(&mut self, shift: bool) -> bool {
        if !shift && !self.selected_range.is_empty() {
            self.move_to(self.selected_range.start);
            return true;
        }
        let cursor = self.cursor_offset();
        let target = if self.selected_range.is_empty() {
            self.previous_boundary(cursor)
        } else {
            self.selected_range.start
        };
        if shift {
            self.select_to(target);
        } else {
            self.move_to(target);
        }
        true
    }

    fn move_right(&mut self, shift: bool) -> bool {
        if !shift && !self.selected_range.is_empty() {
            self.move_to(self.selected_range.end);
            return true;
        }
        let cursor = self.cursor_offset();
        let target = if self.selected_range.is_empty() {
            self.next_boundary(cursor)
        } else {
            self.selected_range.end
        };
        if shift {
            self.select_to(target);
        } else {
            self.move_to(target);
        }
        true
    }

    fn line_count(&self) -> usize {
        self.content.split('\n').count()
    }

    fn line_bounds(&self, line_index: usize) -> (usize, usize) {
        let mut start = 0usize;
        let mut current = 0usize;
        for (idx, ch) in self.content.char_indices() {
            if ch == '\n' {
                if current == line_index {
                    return (start, idx);
                }
                current += 1;
                start = idx + 1;
            }
        }
        (start, self.content.len())
    }

    fn line_col(&self, offset: usize) -> (usize, usize) {
        let offset = offset.min(self.content.len());
        let mut line = 0usize;
        let mut line_start = 0usize;
        for (idx, ch) in self.content.char_indices() {
            if idx >= offset {
                break;
            }
            if ch == '\n' {
                line += 1;
                line_start = idx + 1;
            }
        }
        (line, offset.saturating_sub(line_start))
    }

    fn move_home(&mut self, shift: bool) -> bool {
        let cursor = self.cursor_offset();
        let (line, _) = self.line_col(cursor);
        let (start, _) = self.line_bounds(line);
        if shift {
            self.select_to(start);
        } else {
            self.move_to(start);
        }
        true
    }

    fn move_end(&mut self, shift: bool) -> bool {
        let cursor = self.cursor_offset();
        let (line, _) = self.line_col(cursor);
        let (_, end) = self.line_bounds(line);
        if shift {
            self.select_to(end);
        } else {
            self.move_to(end);
        }
        true
    }

    fn move_vertical(&mut self, delta: isize, shift: bool) -> bool {
        let cursor = self.cursor_offset();
        let (line, col) = self.line_col(cursor);
        let count = self.line_count();
        let target_line = (line as isize + delta).clamp(0, count as isize - 1) as usize;
        let (start, end) = self.line_bounds(target_line);
        let mut target = start + col.min(end - start);
        while target > start && !self.content.is_char_boundary(target) {
            target -= 1;
        }
        if shift {
            self.select_to(target);
        } else {
            self.move_to(target);
        }
        true
    }
}

// ---------------------------------------------------------------------------
// Multi-line IME-capable input entity
// ---------------------------------------------------------------------------

enum ExprInputEvent {
    Changed(String),
    Submitted(String),
}

struct ExprInput {
    focus_handle: FocusHandle,
    buffer: ExprBuffer,
    placeholder: SharedString,
    last_layout: Option<Vec<ShapedLine>>,
    last_bounds: Option<Bounds<Pixels>>,
    last_line_height: Pixels,
    is_selecting: bool,
}

impl EventEmitter<ExprInputEvent> for ExprInput {}

impl Focusable for ExprInput {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl ExprInput {
    fn new(placeholder: impl Into<SharedString>, cx: &mut Context<Self>) -> Self {
        Self {
            focus_handle: cx.focus_handle(),
            buffer: ExprBuffer::default(),
            placeholder: placeholder.into(),
            last_layout: None,
            last_bounds: None,
            last_line_height: px(0.),
            is_selecting: false,
        }
    }

    fn set_value(&mut self, text: &str, cx: &mut Context<Self>) {
        self.buffer.set_content(text);
        self.emit_changed(cx);
        cx.notify();
    }

    fn set_placeholder(&mut self, placeholder: impl Into<SharedString>, cx: &mut Context<Self>) {
        self.placeholder = placeholder.into();
        cx.notify();
    }

    fn emit_changed(&self, cx: &mut Context<Self>) {
        if self.buffer.marked_range.is_none() {
            cx.emit(ExprInputEvent::Changed(self.buffer.content().to_string()));
        }
    }

    fn notify_text_changed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        window.notify_text_input_changed(&self.focus_handle);
        self.emit_changed(cx);
        cx.notify();
    }

    fn replace_range(
        &mut self,
        range: Range<usize>,
        text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.buffer.replace_range(range, text) {
            self.notify_text_changed(window, cx);
        }
    }

    fn replace_selection(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        let range = self.buffer.selected_range.clone();
        self.replace_range(range, text, window, cx);
    }

    fn copy(&self, cx: &mut Context<Self>) {
        if !self.buffer.selected_range.is_empty() {
            cx.write_to_clipboard(ClipboardItem::new_string(
                self.buffer.selected_text().to_string(),
            ));
        }
    }

    fn cut(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.buffer.selected_range.is_empty() {
            cx.write_to_clipboard(ClipboardItem::new_string(
                self.buffer.selected_text().to_string(),
            ));
            self.replace_selection("", window, cx);
        }
    }

    fn paste(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
            let text = normalize_newlines(&text);
            self.replace_selection(&text, window, cx);
        }
    }

    fn on_key_down(&mut self, ev: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.buffer.marked_range.is_some() {
            return;
        }
        let ks = &ev.keystroke;
        let key = ks.key.as_str();
        let modifiers = ks.modifiers;
        let ctrl = modifiers.control || modifiers.platform;
        let shift = modifiers.shift;
        if ctrl {
            match key {
                "a" => {
                    self.buffer.select_all();
                    window.notify_text_selection_changed(&self.focus_handle);
                    cx.stop_propagation();
                    cx.notify();
                }
                "c" => {
                    self.copy(cx);
                    cx.stop_propagation();
                }
                "x" => {
                    self.cut(window, cx);
                    cx.stop_propagation();
                }
                "v" => {
                    self.paste(window, cx);
                    cx.stop_propagation();
                }
                "enter" | "return" => {
                    cx.emit(ExprInputEvent::Submitted(self.buffer.content().to_string()));
                    cx.stop_propagation();
                }
                _ => {}
            }
            return;
        }
        if modifiers.alt {
            return;
        }
        let changed = match key {
            "enter" | "return" => {
                self.replace_selection("\n", window, cx);
                true
            }
            "backspace" => {
                if self.buffer.backspace() {
                    self.notify_text_changed(window, cx);
                }
                true
            }
            "delete" => {
                if self.buffer.delete() {
                    self.notify_text_changed(window, cx);
                }
                true
            }
            "left" => {
                self.buffer.move_left(shift);
                window.notify_text_selection_changed(&self.focus_handle);
                cx.notify();
                true
            }
            "right" => {
                self.buffer.move_right(shift);
                window.notify_text_selection_changed(&self.focus_handle);
                cx.notify();
                true
            }
            "up" => {
                self.buffer.move_vertical(-1, shift);
                window.notify_text_selection_changed(&self.focus_handle);
                cx.notify();
                true
            }
            "down" => {
                self.buffer.move_vertical(1, shift);
                window.notify_text_selection_changed(&self.focus_handle);
                cx.notify();
                true
            }
            "home" => {
                self.buffer.move_home(shift);
                window.notify_text_selection_changed(&self.focus_handle);
                cx.notify();
                true
            }
            "end" => {
                self.buffer.move_end(shift);
                window.notify_text_selection_changed(&self.focus_handle);
                cx.notify();
                true
            }
            _ => false,
        };
        if changed {
            cx.stop_propagation();
        }
    }

    fn on_mouse_down(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.is_selecting = true;
        window.focus(&self.focus_handle, cx);
        window.request_virtual_keyboard();
        let offset = self.index_for_mouse_position(event.position);
        if event.modifiers.shift {
            self.buffer.select_to(offset);
        } else {
            self.buffer.move_to(offset);
        }
        window.notify_text_selection_changed(&self.focus_handle);
        cx.notify();
    }

    fn on_mouse_up(&mut self, _: &MouseUpEvent, _window: &mut Window, _cx: &mut Context<Self>) {
        self.is_selecting = false;
    }

    fn on_mouse_move(
        &mut self,
        event: &MouseMoveEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.is_selecting {
            let offset = self.index_for_mouse_position(event.position);
            self.buffer.select_to(offset);
            window.notify_text_selection_changed(&self.focus_handle);
            cx.notify();
        }
    }

    fn index_for_mouse_position(&self, position: Point<Pixels>) -> usize {
        if self.buffer.content().is_empty() {
            return 0;
        }
        let (Some(bounds), Some(lines)) = (self.last_bounds.as_ref(), self.last_layout.as_ref())
        else {
            return 0;
        };
        if position.y < bounds.top() {
            return 0;
        }
        if position.y > bounds.bottom() {
            return self.buffer.content().len();
        }
        let line_height = self.last_line_height.max(px(1.0));
        let line_index = (((position.y - bounds.top()) / line_height) as usize)
            .min(lines.len().saturating_sub(1));
        let (line_start, line_end) = self.buffer.line_bounds(line_index);
        let x = position.x - bounds.left();
        let col = lines
            .get(line_index)
            .map(|line| line.closest_index_for_x(x))
            .unwrap_or(0);
        line_start + col.min(line_end - line_start)
    }

    fn offset_from_utf16(&self, offset: usize) -> usize {
        let mut utf8_offset = 0;
        let mut utf16_count = 0;
        for ch in self.buffer.content().chars() {
            if utf16_count >= offset {
                break;
            }
            utf16_count += ch.len_utf16();
            utf8_offset += ch.len_utf8();
        }
        utf8_offset
    }

    fn offset_to_utf16(&self, offset: usize) -> usize {
        let mut utf16_offset = 0;
        let mut utf8_count = 0;
        for ch in self.buffer.content().chars() {
            if utf8_count >= offset {
                break;
            }
            utf8_count += ch.len_utf8();
            utf16_offset += ch.len_utf16();
        }
        utf16_offset
    }

    fn range_to_utf16(&self, range: &Range<usize>) -> Range<usize> {
        self.offset_to_utf16(range.start)..self.offset_to_utf16(range.end)
    }

    fn range_from_utf16(&self, range_utf16: &Range<usize>) -> Range<usize> {
        self.offset_from_utf16(range_utf16.start)..self.offset_from_utf16(range_utf16.end)
    }
}

impl EntityInputHandler for ExprInput {
    fn text_for_range(
        &mut self,
        range_utf16: Range<usize>,
        actual_range: &mut Option<Range<usize>>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<String> {
        let range = self.buffer.clamp_range(self.range_from_utf16(&range_utf16));
        actual_range.replace(self.range_to_utf16(&range));
        Some(self.buffer.content()[range].to_string())
    }

    fn selected_text_range(
        &mut self,
        _ignore_disabled_input: bool,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        Some(UTF16Selection {
            range: self.range_to_utf16(&self.buffer.selected_range),
            reversed: self.buffer.selection_reversed,
        })
    }

    fn marked_text_range(
        &self,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<Range<usize>> {
        self.buffer
            .marked_range
            .as_ref()
            .map(|range| self.range_to_utf16(range))
    }

    fn unmark_text(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.buffer.marked_range = None;
        window.notify_text_input_changed(&self.focus_handle);
        cx.notify();
    }

    fn replace_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let range = range_utf16
            .map(|range| self.range_from_utf16(&range))
            .or(self.buffer.marked_range.clone())
            .unwrap_or(self.buffer.selected_range.clone());
        let text = normalize_newlines(text);
        if self.buffer.replace_range(range, &text) {
            self.notify_text_changed(window, cx);
        }
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        new_selected_range_utf16: Option<Range<usize>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let range = range_utf16
            .map(|range| self.range_from_utf16(&range))
            .or(self.buffer.marked_range.clone())
            .unwrap_or(self.buffer.selected_range.clone());
        let new_text = normalize_newlines(new_text);
        let new_selected = new_selected_range_utf16.map(|selected| {
            let start = utf16_to_byte(&new_text, selected.start);
            let end = utf16_to_byte(&new_text, selected.end);
            start..end
        });
        self.buffer.replace_and_mark(range, &new_text, new_selected);
        window.notify_text_input_changed(&self.focus_handle);
        cx.notify();
    }

    fn bounds_for_range(
        &mut self,
        range_utf16: Range<usize>,
        element_bounds: Bounds<Pixels>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        let lines = self.last_layout.as_ref()?;
        let range = self.buffer.clamp_range(self.range_from_utf16(&range_utf16));
        let (start_line, _) = self.buffer.line_col(range.start);
        let (end_line, _) = self.buffer.line_col(range.end);
        let line_height = self.last_line_height.max(px(1.0));
        let start_line = start_line.min(lines.len().saturating_sub(1));
        let end_line = end_line.min(lines.len().saturating_sub(1));
        let (start_start, _) = self.buffer.line_bounds(start_line);
        let (end_start, _) = self.buffer.line_bounds(end_line);
        let x1 = lines
            .get(start_line)
            .map(|line| line.x_for_index(range.start.saturating_sub(start_start)))
            .unwrap_or(px(0.));
        let x2 = lines
            .get(end_line)
            .map(|line| line.x_for_index(range.end.saturating_sub(end_start)))
            .unwrap_or(px(0.));
        let y1 = line_height * start_line;
        let y2 = line_height * (end_line + 1);
        Some(Bounds::from_corners(
            point(element_bounds.left() + x1, element_bounds.top() + y1),
            point(element_bounds.left() + x2, element_bounds.top() + y2),
        ))
    }

    fn selection_bounds_for_range(
        &mut self,
        range_utf16: Range<usize>,
        element_bounds: Bounds<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<Bounds<Pixels>> {
        self.bounds_for_range(range_utf16, element_bounds, window, cx)
            .into_iter()
            .collect()
    }

    fn character_index_for_point(
        &mut self,
        point: Point<Pixels>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<usize> {
        let byte = self.index_for_mouse_position(point);
        Some(self.offset_to_utf16(byte))
    }

    fn set_selected_text_range(
        &mut self,
        range_utf16: Range<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.buffer.selected_range = self.range_from_utf16(&range_utf16);
        self.buffer.selection_reversed = false;
        window.notify_text_selection_changed(&self.focus_handle);
        cx.notify();
    }

    fn text_length_utf16(
        &mut self,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<usize> {
        Some(self.buffer.content().encode_utf16().count())
    }
}

struct ExprTextElement {
    input: Entity<ExprInput>,
}

struct ExprPrepaintState {
    lines: Vec<ShapedLine>,
    cursor: Option<PaintQuad>,
    selections: Vec<PaintQuad>,
    line_height: Pixels,
}

impl Element for ExprTextElement {
    type RequestLayoutState = ();
    type PrepaintState = ExprPrepaintState;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&gpui::InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let mut style = Style::default();
        style.size.width = relative(1.).into();
        style.size.height = relative(1.).into();
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&gpui::InspectorElementId>,
        bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        let tokens = &Theme::of(cx).tokens;
        let input = self.input.read(cx);
        let content = input.buffer.content().to_string();
        let selected_range = input.buffer.selected_range.clone();
        let marked_range = input.buffer.marked_range.clone();
        let cursor = input.buffer.cursor_offset();
        let style = window.text_style();
        let font_size = style.font_size.to_pixels(window.rem_size());
        let line_height = window.line_height();
        let ink: gpui::Hsla = tokens.ink.into();
        let ink3: gpui::Hsla = tokens.ink3.into();

        let mut line_starts = Vec::new();
        let mut line_texts: Vec<&str> = Vec::new();
        let mut start = 0usize;
        for line in content.split('\n') {
            line_starts.push(start);
            line_texts.push(line);
            start += line.len() + 1;
        }

        let placeholder_mode = content.is_empty();
        let mut lines = Vec::with_capacity(line_texts.len());
        for (line_index, line) in line_texts.iter().enumerate() {
            let display_text: SharedString = if placeholder_mode && line_index == 0 {
                input.placeholder.clone()
            } else {
                SharedString::from((*line).to_string())
            };
            let color = if placeholder_mode && line_index == 0 {
                ink3
            } else {
                ink
            };
            let mut runs: Vec<TextRun> = Vec::new();
            if placeholder_mode && line_index == 0 {
                if !display_text.is_empty() {
                    runs.push(TextRun {
                        len: display_text.len(),
                        font: style.font(),
                        color,
                        background_color: None,
                        underline: None,
                        strikethrough: None,
                    });
                }
            } else if !line.is_empty() {
                let base = TextRun {
                    len: line.len(),
                    font: style.font(),
                    color,
                    background_color: None,
                    underline: None,
                    strikethrough: None,
                };
                let line_start = line_starts[line_index];
                let line_end = line_start + line.len();
                let marked = marked_range.as_ref().and_then(|marked| {
                    let m_start = marked.start.max(line_start);
                    let m_end = marked.end.min(line_end);
                    (m_start < m_end).then_some((m_start - line_start, m_end - line_start))
                });
                if let Some((m_start, m_end)) = marked {
                    if m_start > 0 {
                        runs.push(TextRun {
                            len: m_start,
                            ..base.clone()
                        });
                    }
                    runs.push(TextRun {
                        len: m_end - m_start,
                        underline: Some(UnderlineStyle {
                            color: Some(color),
                            thickness: px(1.0),
                            wavy: false,
                        }),
                        ..base.clone()
                    });
                    if m_end < line.len() {
                        runs.push(TextRun {
                            len: line.len() - m_end,
                            ..base
                        });
                    }
                } else {
                    runs.push(base);
                }
            }
            let shaped = window
                .text_system()
                .shape_line(display_text, font_size, &runs, None);
            lines.push(shaped);
        }

        let cursor_line = input
            .buffer
            .line_col(cursor)
            .0
            .min(lines.len().saturating_sub(1));
        let cursor_line_start = line_starts.get(cursor_line).copied().unwrap_or(0);
        let cursor_x = lines
            .get(cursor_line)
            .map(|line| line.x_for_index(cursor.saturating_sub(cursor_line_start)))
            .unwrap_or(px(0.));
        let cursor_y = line_height * cursor_line;
        let cursor_quad = fill(
            Bounds::new(
                point(bounds.left() + cursor_x, bounds.top() + cursor_y),
                size(px(1.5), line_height),
            ),
            tokens.accent,
        );

        let mut selections = Vec::new();
        if !selected_range.is_empty() {
            for (line_index, line) in lines.iter().enumerate() {
                let line_start = line_starts[line_index];
                let line_end = line_start + line_texts[line_index].len();
                let sel_start = selected_range.start.max(line_start);
                let sel_end = selected_range.end.min(line_end);
                let covers_newline = selected_range.start <= line_end
                    && selected_range.end > line_end
                    && line_end < content.len();
                if sel_start < sel_end || covers_newline {
                    let x1 = line.x_for_index(sel_start.saturating_sub(line_start));
                    let x2 = if covers_newline {
                        line.width() + font_size * 0.5
                    } else {
                        line.x_for_index(sel_end.saturating_sub(line_start))
                    };
                    let y = line_height * line_index;
                    selections.push(fill(
                        Bounds::from_corners(
                            point(bounds.left() + x1, bounds.top() + y),
                            point(bounds.left() + x2, bounds.top() + y + line_height),
                        ),
                        tokens.accent_soft,
                    ));
                }
            }
        }

        ExprPrepaintState {
            lines,
            cursor: Some(cursor_quad),
            selections,
            line_height,
        }
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&gpui::InspectorElementId>,
        bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        prepaint: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        let focus_handle = self.input.read(cx).focus_handle.clone();
        window.handle_input(
            &focus_handle,
            ElementInputHandler::new(bounds, self.input.clone()),
            cx,
        );
        for quad in prepaint.selections.drain(..) {
            window.paint_quad(quad);
        }
        let line_height = prepaint.line_height;
        let lines = std::mem::take(&mut prepaint.lines);
        for (index, line) in lines.iter().enumerate() {
            let origin = point(bounds.left(), bounds.top() + line_height * index);
            line.paint(origin, line_height, gpui::TextAlign::Left, None, window, cx)
                .unwrap();
        }
        if focus_handle.is_focused(window)
            && let Some(cursor) = prepaint.cursor.take()
        {
            window.paint_quad(cursor);
        }
        self.input.update(cx, |input, _cx| {
            input.last_layout = Some(lines);
            input.last_bounds = Some(bounds);
            input.last_line_height = line_height;
        });
    }
}

impl Render for ExprInput {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = Theme::of(cx);
        let tokens = &theme.tokens;
        let focused = self.focus_handle.is_focused(window);
        let border = if focused {
            tokens.accent
        } else {
            tokens.line_control
        };
        div()
            .key_context("ExprInput")
            .track_focus(&self.focus_handle)
            .cursor(CursorStyle::IBeam)
            .on_key_down(cx.listener(Self::on_key_down))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::on_mouse_down))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::on_mouse_up))
            .on_mouse_up_out(MouseButton::Left, cx.listener(Self::on_mouse_up))
            .on_mouse_move(cx.listener(Self::on_mouse_move))
            .w_full()
            .h_full()
            .rounded(px(theme.radii.sm))
            .border_1()
            .border_color(border)
            .bg(tokens.bg)
            .line_height(px(theme.layout.control * 0.9))
            .text_size(px(theme.sizes.md))
            .text_color(tokens.ink)
            .font_family(theme.fonts.mono.clone())
            .child(ExprTextElement { input: cx.entity() })
    }
}

// ---------------------------------------------------------------------------
// Expression dialog view controller
// ---------------------------------------------------------------------------

/// Boolean expression input dialog view.
pub struct ExprView {
    lang: Language,
    input: Entity<ExprInput>,
    text: String,
    parsed: Option<Vec<Expression>>,
    table: Option<TruthTable>,
    error: Option<ExprError>,
    suggested_inputs: Vec<String>,
    suggested_outputs: Vec<String>,
    focus_handle: FocusHandle,
    focus_on_render: bool,
    _input_sub: Subscription,
}

impl EventEmitter<ExprViewEvent> for ExprView {}

impl Focusable for ExprView {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.input.read(cx).focus_handle.clone()
    }
}

impl ExprView {
    /// Creates an empty expression dialog.
    pub fn new(lang: Language, cx: &mut Context<Self>) -> Self {
        let placeholder = t(lang, "expr.placeholder");
        let input = cx.new(|cx| ExprInput::new(placeholder, cx));
        let subscription = cx.subscribe(
            &input,
            |this: &mut Self, _input, ev: &ExprInputEvent, cx| match ev {
                ExprInputEvent::Changed(text) => {
                    this.text = text.clone();
                    this.reparse();
                    cx.notify();
                }
                ExprInputEvent::Submitted(text) => {
                    this.text = text.clone();
                    this.reparse();
                    this.open_truth_table_action(cx);
                }
            },
        );
        Self {
            lang,
            input,
            text: String::new(),
            parsed: None,
            table: None,
            error: None,
            suggested_inputs: Vec::new(),
            suggested_outputs: Vec::new(),
            focus_handle: cx.focus_handle(),
            focus_on_render: true,
            _input_sub: subscription,
        }
    }

    /// Focuses the expression editor input.
    pub fn focus_input(&self, window: &mut Window, cx: &mut Context<Self>) {
        let handle = self.input.read(cx).focus_handle.clone();
        window.focus(&handle, cx);
    }

    /// Updates the UI language.
    pub fn set_language(&mut self, lang: Language, cx: &mut Context<Self>) {
        self.lang = lang;
        let placeholder = t(lang, "expr.placeholder");
        self.input
            .update(cx, |input, cx| input.set_placeholder(placeholder, cx));
        self.reparse();
        cx.notify();
    }

    /// Current expression text.
    pub fn text(&self) -> &str {
        &self.text
    }

    /// Replaces the expression text programmatically.
    pub fn set_text(&mut self, text: &str, cx: &mut Context<Self>) {
        self.text = text.to_string();
        self.input.update(cx, |input, cx| input.set_value(text, cx));
        self.reparse();
        cx.notify();
    }

    /// Parsed expressions, when the current text is valid.
    pub fn parsed(&self) -> Option<&[Expression]> {
        self.parsed.as_deref()
    }

    /// Truth table generated from the current expressions, when valid.
    pub fn table(&self) -> Option<&TruthTable> {
        self.table.as_ref()
    }

    /// Current parse/evaluation error, if any.
    pub fn error(&self) -> Option<&ExprError> {
        self.error.as_ref()
    }

    /// Suggests input/output names from the current circuit. When the input is
    /// still empty a starter expression is prefilled from these names.
    pub fn set_suggested_names(
        &mut self,
        inputs: Vec<String>,
        outputs: Vec<String>,
        cx: &mut Context<Self>,
    ) {
        self.suggested_inputs = inputs;
        self.suggested_outputs = outputs;
        if self.text.trim().is_empty() {
            let template = suggested_template(&self.suggested_inputs, &self.suggested_outputs);
            if !template.is_empty() {
                self.set_text(&template, cx);
                return;
            }
        }
        cx.notify();
    }

    fn reparse(&mut self) {
        let analysis = analyze_text(&self.text, self.lang);
        self.parsed = analysis.parsed;
        self.table = analysis.table;
        self.error = analysis.error;
    }

    fn open_truth_table_action(&mut self, cx: &mut Context<Self>) {
        if self.text.trim().is_empty() {
            cx.emit(ExprViewEvent::Toast(t(self.lang, "expr.empty").to_string()));
            return;
        }
        if let Some(err) = &self.error {
            cx.emit(ExprViewEvent::Toast(format!(
                "{}: {}",
                t(self.lang, "expr.error"),
                err.message
            )));
            return;
        }
        if let Some(table) = &self.table {
            cx.emit(ExprViewEvent::OpenTruthTable(Box::new(table.clone())));
        }
    }

    fn create_circuit_action(&mut self, cx: &mut Context<Self>) {
        if self.text.trim().is_empty() {
            cx.emit(ExprViewEvent::Toast(t(self.lang, "expr.empty").to_string()));
            return;
        }
        if let Some(err) = &self.error {
            cx.emit(ExprViewEvent::Toast(format!(
                "{}: {}",
                t(self.lang, "expr.error"),
                err.message
            )));
            return;
        }
        let Some(table) = &self.table else {
            return;
        };
        match build_circuit_xml(table) {
            Ok((xml, name)) => cx.emit(ExprViewEvent::CreateCircuit { xml, name }),
            Err(err) => cx.emit(ExprViewEvent::Toast(format!(
                "{}: {err}",
                t(self.lang, "expr.error")
            ))),
        }
    }

    fn on_key_down(&mut self, ev: &KeyDownEvent, _window: &mut Window, cx: &mut Context<Self>) {
        let ks = &ev.keystroke;
        let key = ks.key.as_str();
        let ctrl = ks.modifiers.control || ks.modifiers.platform;
        if key == "escape" {
            cx.stop_propagation();
            cx.emit(ExprViewEvent::Close);
            return;
        }
        if ctrl && (key == "enter" || key == "return") {
            cx.stop_propagation();
            self.open_truth_table_action(cx);
        }
    }
}

fn table_to_rows(table: &TruthTable) -> Vec<TruthRow> {
    let inputs = table.vars().len();
    let outputs = table.result_count();
    let mut rows = Vec::with_capacity(table.rows());
    for row in 0..table.rows() {
        let input_bits = (0..inputs)
            .map(|col| BitValue::from_bool(table.input_value(row, col)))
            .collect();
        let output_bits = (0..outputs)
            .map(|out| match table.get_value(row, inputs + out) {
                0 => BitValue::Zero,
                1 => BitValue::One,
                _ => BitValue::DontCare,
            })
            .collect();
        rows.push(TruthRow::new(input_bits, output_bits));
    }
    rows
}

impl Render for ExprView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.focus_on_render {
            self.focus_on_render = false;
            self.focus_input(window, cx);
        }
        let theme = Theme::of(cx).clone();
        let (overlay_w, overlay_h) = skin::fit_overlay_size(
            window,
            theme.layout.palette_width * EXPR_WIDTH_SCALE,
            theme.layout.row * EXPR_HEIGHT_ROWS,
        );
        let tokens = &theme.tokens;
        let lang = self.lang;

        let close = widgets::button(
            &theme,
            "expr-close",
            t(lang, "view.close"),
            ButtonVariant::Ghost,
            ButtonSize::Sm,
            ControlState::new(),
            None,
        )
        .on_click(cx.listener(|_, _: &ClickEvent, _window, cx| {
            cx.emit(ExprViewEvent::Close);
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
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(tokens.ink)
                            .child(t(lang, "expr.title")),
                    )
                    .child(
                        div()
                            .font_family(theme.fonts.mono.clone())
                            .text_size(px(theme.sizes.xs))
                            .text_color(tokens.ink3)
                            .child(t(lang, "expr.hint")),
                    ),
            )
            .child(close);

        let input_box = div()
            .w_full()
            .h(px(theme.layout.row * EXPR_INPUT_ROWS))
            .child(self.input.clone());

        let mut body = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h(px(0.))
            .gap(px(space::S3))
            .p(px(space::S3))
            .child(input_box);

        if !self.suggested_inputs.is_empty() || !self.suggested_outputs.is_empty() {
            let suggested = format!(
                "{}: {} \u{00b7} {}: {}",
                t(lang, "truth.inputs"),
                self.suggested_inputs.join(", "),
                t(lang, "truth.outputs"),
                self.suggested_outputs.join(", ")
            );
            body = body.child(
                div()
                    .font_family(theme.fonts.mono.clone())
                    .text_size(px(theme.sizes.xs))
                    .text_color(tokens.ink3)
                    .child(suggested),
            );
        }

        if let Some(err) = &self.error {
            let mut panel = div()
                .flex()
                .flex_col()
                .gap(px(space::S1))
                .p(px(space::S3))
                .rounded(px(theme.radii.sm))
                .border_1()
                .border_color(tokens.err)
                .bg(skin::alpha(tokens.err, 0.08))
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
                                .text_color(tokens.err)
                                .child(t(lang, "expr.error")),
                        )
                        .child(
                            div()
                                .text_size(px(theme.sizes.xs))
                                .text_color(tokens.ink2)
                                .child(err.message.clone()),
                        ),
                );
            if let (Some(line), Some(column)) = (err.line, err.column) {
                panel = panel.child(
                    div()
                        .font_family(theme.fonts.mono.clone())
                        .text_size(px(theme.sizes.xs))
                        .text_color(tokens.ink2)
                        .child(format!(
                            "{} {line}, {} {column}",
                            t(lang, "expr.line"),
                            t(lang, "expr.column")
                        )),
                );
            }
            if let Some(snippet) = &err.snippet {
                for part in snippet.split('\n') {
                    panel = panel.child(
                        div()
                            .font_family(theme.fonts.mono.clone())
                            .text_size(px(theme.sizes.xs))
                            .text_color(tokens.ink)
                            .whitespace_nowrap()
                            .child(part.to_string()),
                    );
                }
            }
            body = body.child(panel);
        }

        if let Some(table) = &self.table {
            let summary = format!(
                "{}: {} \u{00b7} {}: {} \u{00b7} {} {}",
                t(lang, "truth.variables"),
                table.vars().join(", "),
                t(lang, "truth.outputs"),
                table.get_result_names().join(", "),
                table.rows(),
                t(lang, "truth.rows")
            );
            let mut labels = TruthTableLabels::from_lang(lang);
            labels.empty = t(lang, "view.empty").to_owned();
            labels.truth_table = t(lang, "truth.title").to_owned();
            labels.karnaugh = t(lang, "truth.kmap").to_owned();
            labels.inputs = t(lang, "truth.inputs").to_owned();
            labels.outputs = t(lang, "truth.outputs").to_owned();
            labels.output = t(lang, "truth.outputs").to_owned();
            let props = TruthTableProps {
                id: "expr-preview".to_owned(),
                inputs: table.vars().to_vec(),
                outputs: table.get_result_names(),
                rows: table_to_rows(table),
                selected_row: None,
                selected_input: None,
                selected_cell: None,
                selected_output: 0,
                show_karnaugh: false,
                labels,
            };
            let preview = div()
                .flex()
                .flex_col()
                .flex_1()
                .min_h(px(0.))
                .gap(px(space::S1))
                .child(
                    div()
                        .font_family(theme.fonts.mono.clone())
                        .text_size(px(theme.sizes.xs))
                        .text_color(tokens.ink3)
                        .child(summary),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .min_h(px(0.))
                        .rounded(px(theme.radii.md))
                        .border_1()
                        .border_color(tokens.line)
                        .overflow_hidden()
                        .child(render_truth_table(&theme, &props)),
                );
            body = body.child(preview);
        }

        let has_table = self.table.is_some();
        let create_truth = widgets::button(
            &theme,
            "expr-create-truth",
            t(lang, "expr.truth_table"),
            ButtonVariant::Primary,
            ButtonSize::Sm,
            ControlState::new().with_disabled(!has_table),
            None,
        );
        let create_truth = if has_table {
            create_truth.on_click(cx.listener(|this, _: &ClickEvent, _window, cx| {
                this.open_truth_table_action(cx);
            }))
        } else {
            create_truth
        };
        let create_circuit = widgets::button(
            &theme,
            "expr-create-circuit",
            t(lang, "expr.circuit"),
            ButtonVariant::Secondary,
            ButtonSize::Sm,
            ControlState::new().with_disabled(!has_table),
            None,
        );
        let create_circuit = if has_table {
            create_circuit.on_click(cx.listener(|this, _: &ClickEvent, _window, cx| {
                this.create_circuit_action(cx);
            }))
        } else {
            create_circuit
        };
        let status = if self.error.is_some() {
            div()
                .text_size(px(theme.sizes.xs))
                .text_color(tokens.err)
                .child(t(lang, "expr.error"))
        } else if has_table {
            div()
                .text_size(px(theme.sizes.xs))
                .text_color(tokens.ok)
                .child(t(lang, "expr.parse_ok"))
        } else {
            div()
                .text_size(px(theme.sizes.xs))
                .text_color(tokens.ink3)
                .child(t(lang, "expr.empty"))
        };
        let footer = div()
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .gap(px(space::S2))
            .px(px(space::S3))
            .py(px(space::S1))
            .bg(tokens.surface)
            .border_t_1()
            .border_color(tokens.line)
            .child(status)
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(space::S2))
                    .child(create_truth)
                    .child(create_circuit),
            );

        skin::glass_overlay(&theme)
            .flex()
            .flex_col()
            .w(px(overlay_w))
            .h(px(overlay_h))
            .overflow_hidden()
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(Self::on_key_down))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _: &MouseDownEvent, window, cx| {
                    let handle = this.input.read(cx).focus_handle.clone();
                    window.focus(&handle, cx);
                }),
            )
            .child(header)
            .child(body)
            .child(footer)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use digital_analysis::expression::truth::MAX_TRUTH_TABLE_VARS;

    #[test]
    fn buffer_multiline_editing() {
        let mut buffer = ExprBuffer::default();
        buffer.set_content("A & B");
        assert_eq!(buffer.cursor_offset(), 5);
        buffer.replace_selection("\nC | D");
        assert_eq!(buffer.content(), "A & B\nC | D");
        assert_eq!(buffer.line_count(), 2);
        assert_eq!(buffer.line_col(buffer.cursor_offset()), (1, 5));

        buffer.move_home(false);
        assert_eq!(buffer.cursor_offset(), 6);
        buffer.move_vertical(-1, false);
        assert_eq!(buffer.cursor_offset(), 0);
        buffer.move_end(false);
        assert_eq!(buffer.cursor_offset(), 5);
        buffer.move_vertical(1, false);
        assert_eq!(buffer.cursor_offset(), 11);

        buffer.backspace();
        assert_eq!(buffer.content(), "A & B\nC | ");
        buffer.move_home(false);
        buffer.backspace();
        assert_eq!(buffer.content(), "A & BC | ");
        assert_eq!(buffer.cursor_offset(), 5);
    }

    #[test]
    fn buffer_selection_and_unicode_boundaries() {
        let mut buffer = ExprBuffer::default();
        buffer.set_content("A \u{2228} B");
        buffer.move_left(false);
        buffer.move_left(false);
        assert_eq!(buffer.cursor_offset(), 5);
        buffer.move_left(false);
        assert_eq!(buffer.cursor_offset(), 2);
        buffer.select_all();
        assert_eq!(buffer.selected_text(), "A \u{2228} B");
        buffer.replace_selection("\u{00ac}A");
        assert_eq!(buffer.content(), "\u{00ac}A");
        assert_eq!(buffer.cursor_offset(), 3);

        buffer.set_content("A\nB");
        buffer.move_home(false);
        buffer.move_vertical(1, false);
        assert_eq!(buffer.cursor_offset(), 2);
        buffer.move_vertical(-1, false);
        assert_eq!(buffer.cursor_offset(), 0);
    }

    #[test]
    fn analyze_reports_error_position_and_snippet() {
        let analysis = analyze_text("A & B,\nC +", Language::En);
        assert!(analysis.table.is_none());
        let err = analysis.error.unwrap();
        assert_eq!(err.message, "Unexpected Token EOF");
        assert_eq!(err.line, Some(2));
        assert_eq!(err.column, Some(4));
        assert_eq!(err.snippet.as_deref(), Some("C +\n   ^"));
    }

    #[test]
    fn analyze_builds_table_for_let_and_multiple_expressions() {
        let analysis = analyze_text("let u = A | B; let v = u & C", Language::En);
        assert!(analysis.error.is_none());
        let table = analysis.table.unwrap();
        assert_eq!(
            table.vars(),
            &["A".to_string(), "B".to_string(), "C".to_string()]
        );
        assert_eq!(
            table.get_result_names(),
            vec!["u".to_string(), "v".to_string()]
        );
        assert_eq!(table.rows(), 8);
        assert_eq!(analysis.parsed.unwrap().len(), 2);
    }

    #[test]
    fn analyze_handles_empty_and_too_many_variables() {
        let empty = analyze_text("   ", Language::En);
        assert!(empty.parsed.is_none());
        assert!(empty.table.is_none());
        assert!(empty.error.is_none());

        let names: Vec<String> = (0..=MAX_TRUTH_TABLE_VARS)
            .map(|i| format!("V{i}"))
            .collect();
        let analysis = analyze_text(&names.join(" & "), Language::En);
        assert!(analysis.table.is_none());
        let err = analysis.error.unwrap();
        assert!(
            err.message
                .contains(&format!("{}", MAX_TRUTH_TABLE_VARS + 1))
        );
        assert!(err.line.is_none());
    }

    #[test]
    fn suggested_template_uses_circuit_names() {
        assert_eq!(
            suggested_template(&["A".to_string(), "B".to_string()], &["Y".to_string()]),
            "let Y = A & B"
        );
        assert_eq!(
            suggested_template(&["in 0".to_string()], &["out 1".to_string()]),
            "let out_1 = in_0"
        );
        assert_eq!(suggested_template(&[], &["Y".to_string()]), "let Y = 1");
        assert_eq!(
            suggested_template(&["Y".to_string(), "B".to_string()], &["Y".to_string()]),
            "let Y_Y = Y & B"
        );
        assert_eq!(suggested_template(&["A".to_string()], &[]), "A");
    }

    #[test]
    fn circuit_xml_is_generated_from_table() {
        let analysis = analyze_text("A & B", Language::En);
        let table = analysis.table.unwrap();
        let (xml, name) = build_circuit_xml(&table).unwrap();
        assert_eq!(name, "Y");
        assert!(xml.contains("<circuit>"), "{xml}");
        assert!(xml.contains("<elementName>"), "{xml}");
        assert!(xml.contains("And"), "{xml}");
    }

    #[test]
    fn circuit_name_prefers_named_single_output() {
        let analysis = analyze_text("let adder = A ^ B", Language::En);
        let table = analysis.table.unwrap();
        assert_eq!(circuit_name(&table), "adder");
        let analysis = analyze_text("A, B", Language::En);
        let table = analysis.table.unwrap();
        assert_eq!(circuit_name(&table), "expression");
    }
}
