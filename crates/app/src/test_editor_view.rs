//! Testcase editor view controller (TEST-03/TEST-05).
//!
//! Edits the test vector text of the current circuit's `Testcase` elements
//! with a multi-line, IME-aware code input, validates the vector language via
//! `digital_core::testing_parser::parse_test`, runs one or all test cases
//! against the current circuit and shows per-row results.

use std::ops::Range;
use std::path::PathBuf;

use digital_core::attrs::AttrValue;
use digital_formats::library::Library;
use digital_formats::{CircuitData, TestCaseElement};
use digital_ui::widgets::{self, ButtonSize, ButtonVariant, ControlState, Tone, space};
use digital_ui::{Language, Theme, format_placeholders, t};
use gpui::{
    App, Bounds, ClickEvent, ClipboardItem, Context, CursorStyle, Div, Element, ElementId,
    ElementInputHandler, Entity, EntityInputHandler, EventEmitter, FocusHandle, Focusable,
    GlobalElementId, InspectorElementId, IntoElement, KeyDownEvent, LayoutId, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, PaintQuad, Pixels, Point, Render, ScrollHandle,
    ShapedLine, SharedString, Stateful, Style, Subscription, TextRun, UTF16Selection,
    UnderlineStyle, Window, div, fill, point, prelude::*, px, relative, size,
};
use unicode_segmentation::UnicodeSegmentation;

use crate::skin;
use crate::test_runner_view::{CaseRunOutcome, CaseStatus, count_test_rows, run_case_with_label};
use crate::text_input::{TextInput, TextInputEvent};

/// Overlay width as a multiple of `layout.palette_width`.
const EDITOR_WIDTH_SCALE: f32 = 2.1;
/// Overlay height in `layout.row` units.
const EDITOR_HEIGHT_ROWS: f32 = 26.0;
/// Height of the code input area in `layout.row` units.
const EDITOR_INPUT_ROWS: f32 = 9.0;
/// Gutter width in `layout.row` units.
const GUTTER_WIDTH_ROWS: f32 = 2.2;
/// Cursor width in logical pixels.
const CURSOR_WIDTH: f32 = 1.5;
/// Error-line background alpha.
const ERROR_BG_ALPHA: f32 = 0.12;
/// Spaces inserted for a Tab key press.
const TAB_SPACES: &str = "  ";
/// Maximum number of result rows rendered in the detail table.
const MAX_RESULT_ROWS: usize = 500;
/// Row-number column width in `layout.row` units.
const ROW_NUM_WIDTH_ROWS: f32 = 1.5;
/// Status column width in `layout.row` units.
const STATUS_WIDTH_ROWS: f32 = 2.5;

// ---------------------------------------------------------------------------
// Test case drafts and validation
// ---------------------------------------------------------------------------

/// Editable representation of one `Testcase` element.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TestCaseDraft {
    pub label: String,
    pub enabled: bool,
    pub source: String,
    pub generic: Option<String>,
    pub dirty: bool,
}

impl TestCaseDraft {
    pub fn new(label: impl Into<String>, source: impl Into<String>) -> Self {
        Self {
            label: label.into(),
            enabled: true,
            source: source.into(),
            generic: None,
            dirty: false,
        }
    }

    pub fn from_element(tc: &TestCaseElement) -> Self {
        Self {
            label: tc.label.clone(),
            enabled: tc.enabled,
            source: tc.test_data.clone(),
            generic: tc.generic.clone(),
            dirty: false,
        }
    }

    pub fn to_element(&self) -> TestCaseElement {
        TestCaseElement {
            label: self.label.clone(),
            enabled: self.enabled,
            test_data: self.source.clone(),
            generic: self.generic.clone(),
        }
    }

    pub fn with_generic(mut self, generic: Option<String>) -> Self {
        self.generic = generic;
        self
    }
}

/// Result of parsing the current test vector text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ValidationState {
    Valid {
        signals: usize,
        statements: usize,
    },
    Invalid {
        line: Option<usize>,
        message: String,
    },
}

/// Extracts a 1-based line number from parser messages such as
/// `Unexpected token (X) in line 3.` or `Value foo in line 2 is not a number!`.
pub fn extract_error_line(message: &str) -> Option<usize> {
    let lower = message.to_ascii_lowercase();
    let idx = lower.find("in line ")?;
    let rest = &message[idx + "in line ".len()..];
    let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
    digits.parse::<usize>().ok()
}

/// Parses `source` and reports either signal/statement counts or the error.
pub fn validate_source(source: &str) -> ValidationState {
    match digital_core::testing_parser::parse_test(source) {
        Ok(parsed) => ValidationState::Valid {
            signals: parsed.names.len(),
            statements: parsed.stmts.len(),
        },
        Err(err) => {
            let message = err.to_string();
            let line = extract_error_line(&message);
            ValidationState::Invalid { line, message }
        }
    }
}

fn push_unique(names: &mut Vec<String>, name: String) {
    if !name.is_empty() && !names.iter().any(|n| n == &name) {
        names.push(name);
    }
}

/// Collects every `Testcase` element of `circuit`, including disabled ones.
///
/// `CircuitData::test_cases()` filters out disabled test cases; the editor
/// needs all of them so the enabled checkbox can be toggled.
pub fn all_test_cases(circuit: &CircuitData) -> Vec<TestCaseElement> {
    circuit
        .elements
        .iter()
        .filter(|element| element.element_name == "Testcase")
        .map(|element| TestCaseElement {
            label: element.attributes.label(),
            enabled: element.attributes.bool_or("enabled", true),
            test_data: element
                .attributes
                .get("Testdata")
                .map(|value| value.deep_text())
                .unwrap_or_default(),
            generic: element
                .attributes
                .get("generic")
                .map(|value| value.deep_text()),
        })
        .collect()
}

/// Builds the `.dig` attributes for a `Testcase` visual element.
pub fn test_case_attributes(draft: &TestCaseDraft) -> Vec<(String, AttrValue)> {
    let mut attrs = Vec::new();
    attrs.push(("Label".to_string(), AttrValue::Text(draft.label.clone())));
    attrs.push((
        "Testdata".to_string(),
        AttrValue::Tagged {
            tag: "testData".to_string(),
            attrs: Vec::new(),
            children: vec![AttrValue::Tagged {
                tag: "dataString".to_string(),
                attrs: Vec::new(),
                children: Vec::new(),
                text: draft.source.clone(),
            }],
            text: String::new(),
        },
    ));
    attrs.push((
        "enabled".to_string(),
        AttrValue::Text(if draft.enabled { "true" } else { "false" }.to_string()),
    ));
    if let Some(generic) = draft.generic.as_deref().filter(|value| !value.is_empty()) {
        attrs.push(("generic".to_string(), AttrValue::Text(generic.to_string())));
    }
    attrs
}

/// Builds a test vector skeleton from the circuit's `In`/`Clock`/`Out` labels.
pub fn suggested_source(circuit: &CircuitData) -> String {
    let mut names: Vec<String> = Vec::new();
    for el in &circuit.elements {
        if el.element_name == "In" {
            push_unique(&mut names, el.attributes.label());
        }
    }
    for el in &circuit.elements {
        if el.element_name == "Clock" {
            push_unique(&mut names, el.attributes.label());
        }
    }
    for el in &circuit.elements {
        if el.element_name == "Out" {
            push_unique(&mut names, el.attributes.label());
        }
    }
    if names.is_empty() {
        return String::new();
    }
    let header = names.join(" ");
    let row = vec!["0"; names.len()].join(" ");
    format!("{header}\n{row}\n")
}

// ---------------------------------------------------------------------------
// Editor state (pure, testable without a GPUI context)
// ---------------------------------------------------------------------------

struct TestEditorState {
    lang: Language,
    circuit: Option<CircuitData>,
    library: Library,
    cases: Vec<TestCaseDraft>,
    selected: usize,
    results: Vec<Option<CaseRunOutcome>>,
    validation: ValidationState,
}

impl TestEditorState {
    fn new(lang: Language) -> Self {
        Self {
            lang,
            circuit: None,
            library: Library::empty(),
            cases: Vec::new(),
            selected: 0,
            results: Vec::new(),
            validation: ValidationState::Valid {
                signals: 0,
                statements: 0,
            },
        }
    }

    fn with_circuit(
        circuit: CircuitData,
        library: Library,
        cases: Vec<TestCaseDraft>,
        lang: Language,
    ) -> Self {
        let results = vec![None; cases.len()];
        let validation = match cases.first() {
            Some(case) => validate_source(&case.source),
            None => ValidationState::Valid {
                signals: 0,
                statements: 0,
            },
        };
        Self {
            lang,
            circuit: Some(circuit),
            library,
            cases,
            selected: 0,
            results,
            validation,
        }
    }

    fn source(&self) -> &str {
        self.cases
            .get(self.selected)
            .map(|case| case.source.as_str())
            .unwrap_or("")
    }

    fn current_label(&self) -> &str {
        self.cases
            .get(self.selected)
            .map(|case| case.label.as_str())
            .unwrap_or("")
    }

    fn current_enabled(&self) -> bool {
        self.cases
            .get(self.selected)
            .map(|case| case.enabled)
            .unwrap_or(false)
    }

    fn error_line(&self) -> Option<usize> {
        match &self.validation {
            ValidationState::Invalid { line, .. } => *line,
            ValidationState::Valid { .. } => None,
        }
    }

    fn clear_result(&mut self, index: usize) {
        if let Some(slot) = self.results.get_mut(index) {
            *slot = None;
        }
    }

    fn set_source(&mut self, text: &str) {
        if let Some(case) = self.cases.get_mut(self.selected) {
            case.source = text.to_string();
            case.dirty = false;
        }
        self.validation = validate_source(text);
        self.clear_result(self.selected);
    }

    fn on_user_edit(&mut self, text: &str) {
        if let Some(case) = self.cases.get_mut(self.selected) {
            case.source = text.to_string();
            case.dirty = true;
        }
        self.validation = validate_source(text);
        self.clear_result(self.selected);
    }

    fn set_cases(&mut self, cases: Vec<TestCaseDraft>) {
        self.cases = cases;
        self.selected = 0;
        self.results = vec![None; self.cases.len()];
        self.validation = match self.cases.first() {
            Some(case) => validate_source(&case.source),
            None => ValidationState::Valid {
                signals: 0,
                statements: 0,
            },
        };
    }

    fn select_case(&mut self, index: usize) -> bool {
        if index >= self.cases.len() {
            return false;
        }
        self.selected = index;
        self.validation = validate_source(self.source());
        true
    }

    fn add_case(&mut self) -> usize {
        let source = self
            .circuit
            .as_ref()
            .map(suggested_source)
            .unwrap_or_default();
        let mut draft = TestCaseDraft::new(String::new(), source);
        draft.dirty = true;
        self.cases.push(draft);
        self.results.push(None);
        self.selected = self.cases.len() - 1;
        self.validation = validate_source(self.source());
        self.selected
    }

    fn remove_case(&mut self) -> bool {
        if self.cases.is_empty() {
            return false;
        }
        self.cases.remove(self.selected);
        if self.selected < self.results.len() {
            self.results.remove(self.selected);
        }
        if self.cases.is_empty() {
            self.selected = 0;
            self.validation = ValidationState::Valid {
                signals: 0,
                statements: 0,
            };
        } else {
            if self.selected >= self.cases.len() {
                self.selected = self.cases.len() - 1;
            }
            self.validation = validate_source(self.source());
        }
        true
    }

    fn set_label(&mut self, label: &str) {
        if let Some(case) = self.cases.get_mut(self.selected) {
            case.label = label.to_string();
            case.dirty = true;
        }
        self.clear_result(self.selected);
    }

    fn set_enabled(&mut self, enabled: bool) {
        if let Some(case) = self.cases.get_mut(self.selected) {
            case.enabled = enabled;
            case.dirty = true;
        }
        self.clear_result(self.selected);
    }

    fn set_circuit(&mut self, circuit: CircuitData, library: Library) {
        self.circuit = Some(circuit);
        self.library = library;
        self.results.fill(None);
    }

    fn display_label(&self, index: usize) -> String {
        let label = self
            .cases
            .get(index)
            .map(|case| case.label.trim())
            .unwrap_or("");
        if label.is_empty() {
            let number = (index + 1).to_string();
            format_placeholders(t(self.lang, "test_editor.unnamed"), &[&number])
        } else {
            label.to_string()
        }
    }

    fn run_case_at(&mut self, index: usize) -> Option<CaseRunOutcome> {
        let draft = self.cases.get(index)?.clone();
        let label = self.display_label(index);
        let outcome = if !draft.enabled {
            CaseRunOutcome::skipped(&label)
        } else {
            match &self.circuit {
                Some(circuit) => {
                    let tc = draft.to_element();
                    run_case_with_label(&label, circuit, &self.library, &tc, false)
                }
                None => CaseRunOutcome::error(
                    &label,
                    1,
                    t(self.lang, "test_editor.no_circuit").to_string(),
                    None,
                ),
            }
        };
        if let Some(slot) = self.results.get_mut(index) {
            *slot = Some(outcome.clone());
        }
        Some(outcome)
    }

    fn run_selected(&mut self) -> Option<CaseRunOutcome> {
        self.run_case_at(self.selected)
    }

    fn run_all(&mut self) -> (usize, usize, usize, usize) {
        let mut passed = 0usize;
        let mut failed = 0usize;
        let mut errors = 0usize;
        let mut skipped = 0usize;
        for index in 0..self.cases.len() {
            if let Some(outcome) = self.run_case_at(index) {
                match outcome.status {
                    CaseStatus::Passed => passed += 1,
                    CaseStatus::Failed => failed += 1,
                    CaseStatus::Error => errors += 1,
                    CaseStatus::Skipped => skipped += 1,
                }
            }
        }
        (passed, failed, errors, skipped)
    }

    fn mark_applied(&mut self) {
        if let Some(case) = self.cases.get_mut(self.selected) {
            case.dirty = false;
        }
    }

    fn mark_all_applied(&mut self) {
        for case in &mut self.cases {
            case.dirty = false;
        }
    }

    fn is_dirty(&self) -> bool {
        self.cases
            .get(self.selected)
            .map(|case| case.dirty)
            .unwrap_or(false)
    }
}

// ---------------------------------------------------------------------------
// Multi-line IME-aware code input
// ---------------------------------------------------------------------------

fn line_starts(text: &str) -> Vec<usize> {
    let mut starts = vec![0];
    for (index, byte) in text.bytes().enumerate() {
        if byte == b'\n' {
            starts.push(index + 1);
        }
    }
    starts
}

fn line_count(text: &str) -> usize {
    text.bytes().filter(|byte| *byte == b'\n').count() + 1
}

fn line_col(text: &str, offset: usize) -> (usize, usize) {
    let offset = offset.min(text.len());
    let starts = line_starts(text);
    let line = match starts.binary_search(&offset) {
        Ok(index) => index,
        Err(index) => index.saturating_sub(1),
    };
    (line, offset - starts[line])
}

fn line_range(text: &str, line: usize) -> Option<(usize, usize)> {
    let starts = line_starts(text);
    let start = *starts.get(line)?;
    let end = if line + 1 < starts.len() {
        starts[line + 1] - 1
    } else {
        text.len()
    };
    Some((start, end))
}

fn floor_boundary(text: &str, mut index: usize) -> usize {
    index = index.min(text.len());
    while index > 0 && !text.is_char_boundary(index) {
        index -= 1;
    }
    index
}

fn ceil_boundary(text: &str, mut index: usize) -> usize {
    index = index.min(text.len());
    while index < text.len() && !text.is_char_boundary(index) {
        index += 1;
    }
    index
}

fn clamp_range(text: &str, range: Range<usize>) -> Range<usize> {
    let start = floor_boundary(text, range.start);
    let end = ceil_boundary(text, range.end.max(start));
    start..end
}

fn normalize_newlines(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '\r' {
            if chars.peek() == Some(&'\n') {
                chars.next();
            }
            out.push('\n');
        } else {
            out.push(ch);
        }
    }
    out
}

fn build_line_runs(
    line_len: usize,
    line_start: usize,
    marked_range: Option<&Range<usize>>,
    font: &gpui::Font,
    color: gpui::Hsla,
) -> Vec<TextRun> {
    let base = TextRun {
        len: line_len,
        font: font.clone(),
        color,
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    let Some(marked) = marked_range else {
        return if line_len == 0 {
            Vec::new()
        } else {
            vec![base]
        };
    };
    let line_end = line_start + line_len;
    let start = marked.start.max(line_start);
    let end = marked.end.min(line_end);
    if start >= end {
        return if line_len == 0 {
            Vec::new()
        } else {
            vec![base]
        };
    }
    let underline = UnderlineStyle {
        color: Some(color),
        thickness: px(1.0),
        wavy: false,
    };
    let mut runs = Vec::new();
    let prefix = start - line_start;
    let marked_len = end - start;
    let suffix = line_end - end;
    if prefix > 0 {
        runs.push(TextRun {
            len: prefix,
            ..base.clone()
        });
    }
    runs.push(TextRun {
        len: marked_len,
        underline: Some(underline),
        ..base.clone()
    });
    if suffix > 0 {
        runs.push(TextRun {
            len: suffix,
            ..base
        });
    }
    runs
}

pub(crate) enum MultilineInputEvent {
    Changed(String),
    Escape,
    RunRequested,
}

pub(crate) struct MultilineInput {
    focus_handle: FocusHandle,
    content: SharedString,
    placeholder: SharedString,
    selected_range: Range<usize>,
    selection_reversed: bool,
    marked_range: Option<Range<usize>>,
    is_selecting: bool,
    scroll_handle: ScrollHandle,
    last_lines: Vec<ShapedLine>,
    last_bounds: Option<Bounds<Pixels>>,
    last_line_height: Pixels,
    last_gutter: Pixels,
    last_pad: Pixels,
    error_line: Option<usize>,
}

impl EventEmitter<MultilineInputEvent> for MultilineInput {}

impl Focusable for MultilineInput {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl MultilineInput {
    fn new(placeholder: impl Into<SharedString>, cx: &mut Context<Self>) -> Self {
        Self {
            focus_handle: cx.focus_handle(),
            content: "".into(),
            placeholder: placeholder.into(),
            selected_range: 0..0,
            selection_reversed: false,
            marked_range: None,
            is_selecting: false,
            scroll_handle: ScrollHandle::new(),
            last_lines: Vec::new(),
            last_bounds: None,
            last_line_height: px(0.),
            last_gutter: px(0.),
            last_pad: px(0.),
            error_line: None,
        }
    }

    fn set_value(&mut self, text: &str, cx: &mut Context<Self>) {
        if self.content.as_ref() == text {
            return;
        }
        self.content = text.to_owned().into();
        self.selected_range = self.content.len()..self.content.len();
        self.selection_reversed = false;
        self.marked_range = None;
        cx.notify();
    }

    fn set_placeholder(&mut self, placeholder: impl Into<SharedString>, cx: &mut Context<Self>) {
        self.placeholder = placeholder.into();
        cx.notify();
    }

    fn set_error_line(&mut self, line: Option<usize>, cx: &mut Context<Self>) {
        if self.error_line == line {
            return;
        }
        self.error_line = line;
        cx.notify();
    }

    fn cursor_offset(&self) -> usize {
        if self.selection_reversed {
            self.selected_range.start
        } else {
            self.selected_range.end
        }
    }

    fn cursor_line(&self) -> usize {
        line_col(&self.content, self.cursor_offset()).0
    }

    fn line_count(&self) -> usize {
        line_count(&self.content)
    }

    fn emit_changed(&self, cx: &mut Context<Self>) {
        if self.marked_range.is_none() {
            cx.emit(MultilineInputEvent::Changed(self.content.to_string()));
        }
    }

    fn previous_boundary(&self, offset: usize) -> usize {
        self.content
            .grapheme_indices(true)
            .rev()
            .find_map(|(index, _)| (index < offset).then_some(index))
            .unwrap_or(0)
    }

    fn next_boundary(&self, offset: usize) -> usize {
        self.content
            .grapheme_indices(true)
            .find_map(|(index, _)| (index > offset).then_some(index))
            .unwrap_or(self.content.len())
    }

    fn offset_from_utf16(&self, offset: usize) -> usize {
        let mut utf8_offset = 0;
        let mut utf16_count = 0;
        for ch in self.content.chars() {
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
        for ch in self.content.chars() {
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

    fn scroll_line_into_view(&self, line: usize, cx: &App) {
        let theme = Theme::of(cx);
        let line_height = theme.layout.row;
        let pad = space::S2;
        let viewport = self.scroll_handle.bounds().size.height.as_f32();
        if viewport <= 0.0 {
            return;
        }
        let top = pad + line as f32 * line_height;
        let bottom = top + line_height;
        let offset = -self.scroll_handle.offset().y.as_f32();
        let max_offset =
            (line_count(&self.content) as f32 * line_height + pad * 2.0 - viewport).max(0.0);
        let mut new_offset = offset;
        if top < offset {
            new_offset = top;
        } else if bottom > offset + viewport {
            new_offset = bottom - viewport;
        }
        new_offset = new_offset.clamp(0.0, max_offset);
        if (new_offset - offset).abs() > 0.5 {
            self.scroll_handle
                .set_offset(point(px(0.), px(-new_offset)));
        }
    }

    fn ensure_cursor_visible(&self, cx: &App) {
        self.scroll_line_into_view(self.cursor_line(), cx);
    }

    fn scroll_to_line(&self, line: usize, cx: &App) {
        self.scroll_line_into_view(line, cx);
    }

    fn replace_range(
        &mut self,
        range: Range<usize>,
        text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let range = clamp_range(&self.content, range);
        let new_content = format!(
            "{}{}{}",
            &self.content[..range.start],
            text,
            &self.content[range.end..]
        );
        self.content = new_content.into();
        let caret = range.start + text.len();
        self.selected_range = caret..caret;
        self.selection_reversed = false;
        self.marked_range = None;
        window.notify_text_input_changed(&self.focus_handle);
        self.emit_changed(cx);
        self.ensure_cursor_visible(cx);
        cx.notify();
    }

    fn insert_text(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        let text = normalize_newlines(text);
        if text.is_empty() {
            return;
        }
        let range = self.selected_range.clone();
        self.replace_range(range, &text, window, cx);
    }

    fn backspace(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.selected_range.is_empty() {
            let range = self.selected_range.clone();
            self.replace_range(range, "", window, cx);
            return;
        }
        let cursor = self.cursor_offset();
        let previous = self.previous_boundary(cursor);
        if previous == cursor {
            window.play_system_bell();
            return;
        }
        self.replace_range(previous..cursor, "", window, cx);
    }

    fn delete(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.selected_range.is_empty() {
            let range = self.selected_range.clone();
            self.replace_range(range, "", window, cx);
            return;
        }
        let cursor = self.cursor_offset();
        let next = self.next_boundary(cursor);
        if next == cursor {
            window.play_system_bell();
            return;
        }
        self.replace_range(cursor..next, "", window, cx);
    }

    fn move_to(&mut self, offset: usize, window: &mut Window, cx: &mut Context<Self>) {
        let offset = floor_boundary(&self.content, offset);
        self.selected_range = offset..offset;
        self.selection_reversed = false;
        window.notify_text_selection_changed(&self.focus_handle);
        self.ensure_cursor_visible(cx);
        cx.notify();
    }

    fn select_to(&mut self, offset: usize, window: &mut Window, cx: &mut Context<Self>) {
        let offset = floor_boundary(&self.content, offset);
        if self.selection_reversed {
            self.selected_range.start = offset;
        } else {
            self.selected_range.end = offset;
        }
        if self.selected_range.end < self.selected_range.start {
            self.selection_reversed = !self.selection_reversed;
            self.selected_range = self.selected_range.end..self.selected_range.start;
        }
        window.notify_text_selection_changed(&self.focus_handle);
        self.ensure_cursor_visible(cx);
        cx.notify();
    }

    fn move_horizontal(
        &mut self,
        direction: i32,
        extend: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !extend && !self.selected_range.is_empty() {
            let target = if direction < 0 {
                self.selected_range.start
            } else {
                self.selected_range.end
            };
            self.move_to(target, window, cx);
            return;
        }
        let cursor = self.cursor_offset();
        let target = if direction < 0 {
            self.previous_boundary(cursor)
        } else {
            self.next_boundary(cursor)
        };
        if extend {
            self.select_to(target, window, cx);
        } else {
            self.move_to(target, window, cx);
        }
    }

    fn move_vertical(
        &mut self,
        delta: i32,
        extend: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let cursor = self.cursor_offset();
        let (line, col) = line_col(&self.content, cursor);
        let total_lines = line_count(&self.content);
        let target_line = (line as i32 + delta).clamp(0, total_lines as i32 - 1) as usize;
        if target_line == line {
            return;
        }
        let Some((start, end)) = line_range(&self.content, target_line) else {
            return;
        };
        let line_text = &self.content[start..end];
        let col = floor_boundary(line_text, col.min(line_text.len()));
        let target = start + col;
        if extend {
            self.select_to(target, window, cx);
        } else {
            self.move_to(target, window, cx);
        }
    }

    fn move_line_edge(
        &mut self,
        to_end: bool,
        extend: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let cursor = self.cursor_offset();
        let (line, _) = line_col(&self.content, cursor);
        let Some((start, end)) = line_range(&self.content, line) else {
            return;
        };
        let target = if to_end { end } else { start };
        if extend {
            self.select_to(target, window, cx);
        } else {
            self.move_to(target, window, cx);
        }
    }

    fn select_all(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.move_to(0, window, cx);
        self.select_to(self.content.len(), window, cx);
    }

    fn copy(&mut self, cx: &mut Context<Self>) {
        if !self.selected_range.is_empty() {
            cx.write_to_clipboard(ClipboardItem::new_string(
                self.content[self.selected_range.clone()].to_string(),
            ));
        }
    }

    fn cut(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.selected_range.is_empty() {
            cx.write_to_clipboard(ClipboardItem::new_string(
                self.content[self.selected_range.clone()].to_string(),
            ));
            let range = self.selected_range.clone();
            self.replace_range(range, "", window, cx);
        }
    }

    fn paste(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
            let text = normalize_newlines(&text);
            let range = self.selected_range.clone();
            self.replace_range(range, &text, window, cx);
        }
    }

    fn index_for_mouse_position(&self, position: Point<Pixels>) -> usize {
        let Some(bounds) = self.last_bounds else {
            return self.content.len();
        };
        let Some(local) = bounds.localize(&position) else {
            return self.content.len();
        };
        let line_height = self.last_line_height.as_f32().max(1.0);
        let pad = self.last_pad.as_f32();
        let gutter = self.last_gutter.as_f32();
        let total_lines = line_count(&self.content);
        let rel_y = (local.y.as_f32() - pad).max(0.0);
        let line = ((rel_y / line_height) as usize).min(total_lines.saturating_sub(1));
        let Some((start, end)) = line_range(&self.content, line) else {
            return self.content.len();
        };
        let x = (local.x.as_f32() - pad - gutter).max(0.0);
        let col = match self.last_lines.get(line) {
            Some(shaped) => shaped.closest_index_for_x(px(x)).min(end - start),
            None => 0,
        };
        start + col
    }

    fn on_key_down(&mut self, ev: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let key = ev.keystroke.key.as_str();
        let ctrl = ev.keystroke.modifiers.control || ev.keystroke.modifiers.platform;
        let shift = ev.keystroke.modifiers.shift;
        let alt = ev.keystroke.modifiers.alt;
        if key == "escape" {
            cx.stop_propagation();
            cx.emit(MultilineInputEvent::Escape);
            return;
        }
        if ctrl && (key == "enter" || key == "return") {
            cx.stop_propagation();
            cx.emit(MultilineInputEvent::RunRequested);
            return;
        }
        if ctrl && !alt {
            match key {
                "a" => {
                    self.select_all(window, cx);
                    cx.stop_propagation();
                    return;
                }
                "c" => {
                    self.copy(cx);
                    cx.stop_propagation();
                    return;
                }
                "x" => {
                    self.cut(window, cx);
                    cx.stop_propagation();
                    return;
                }
                "v" => {
                    self.paste(window, cx);
                    cx.stop_propagation();
                    return;
                }
                "home" => {
                    self.move_to(0, window, cx);
                    cx.stop_propagation();
                    return;
                }
                "end" => {
                    self.move_to(self.content.len(), window, cx);
                    cx.stop_propagation();
                    return;
                }
                _ => {}
            }
        }
        if alt {
            return;
        }
        match key {
            "backspace" => {
                self.backspace(window, cx);
                cx.stop_propagation();
            }
            "delete" => {
                self.delete(window, cx);
                cx.stop_propagation();
            }
            "left" => {
                self.move_horizontal(-1, shift, window, cx);
                cx.stop_propagation();
            }
            "right" => {
                self.move_horizontal(1, shift, window, cx);
                cx.stop_propagation();
            }
            "up" => {
                self.move_vertical(-1, shift, window, cx);
                cx.stop_propagation();
            }
            "down" => {
                self.move_vertical(1, shift, window, cx);
                cx.stop_propagation();
            }
            "home" => {
                self.move_line_edge(false, shift, window, cx);
                cx.stop_propagation();
            }
            "end" => {
                self.move_line_edge(true, shift, window, cx);
                cx.stop_propagation();
            }
            "enter" | "return" => {
                self.insert_text("\n", window, cx);
                cx.stop_propagation();
            }
            "tab" => {
                self.insert_text(TAB_SPACES, window, cx);
                cx.stop_propagation();
            }
            _ => {}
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
            self.select_to(offset, window, cx);
        } else {
            self.move_to(offset, window, cx);
        }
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
            self.select_to(offset, window, cx);
        }
    }
}

impl EntityInputHandler for MultilineInput {
    fn text_for_range(
        &mut self,
        range_utf16: Range<usize>,
        actual_range: &mut Option<Range<usize>>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<String> {
        let range = self.range_from_utf16(&range_utf16);
        actual_range.replace(self.range_to_utf16(&range));
        Some(self.content[range].to_string())
    }

    fn selected_text_range(
        &mut self,
        _ignore_disabled_input: bool,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        Some(UTF16Selection {
            range: self.range_to_utf16(&self.selected_range),
            reversed: self.selection_reversed,
        })
    }

    fn marked_text_range(
        &self,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<Range<usize>> {
        self.marked_range
            .as_ref()
            .map(|range| self.range_to_utf16(range))
    }

    fn unmark_text(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let had_mark = self.marked_range.take().is_some();
        window.notify_text_input_changed(&self.focus_handle);
        if had_mark {
            self.emit_changed(cx);
        }
        cx.notify();
    }

    fn replace_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let range = range_utf16
            .as_ref()
            .map(|range| self.range_from_utf16(range))
            .or(self.marked_range.clone())
            .unwrap_or(self.selected_range.clone());
        let new_text = normalize_newlines(new_text);
        let range = clamp_range(&self.content, range);
        let changed = !new_text.is_empty() || range.start != range.end;
        self.content = format!(
            "{}{}{}",
            &self.content[..range.start],
            new_text,
            &self.content[range.end..]
        )
        .into();
        let caret = range.start + new_text.len();
        self.selected_range = caret..caret;
        self.selection_reversed = false;
        self.marked_range = None;
        window.notify_text_input_changed(&self.focus_handle);
        if changed {
            self.emit_changed(cx);
        }
        self.ensure_cursor_visible(cx);
        cx.notify();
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
            .as_ref()
            .map(|range| self.range_from_utf16(range))
            .or(self.marked_range.clone())
            .unwrap_or(self.selected_range.clone());
        let new_text = normalize_newlines(new_text);
        let range = clamp_range(&self.content, range);
        let changed = !new_text.is_empty() || range.start != range.end;
        self.content = format!(
            "{}{}{}",
            &self.content[..range.start],
            new_text,
            &self.content[range.end..]
        )
        .into();
        if !new_text.is_empty() {
            self.marked_range = Some(range.start..range.start + new_text.len());
        } else {
            self.marked_range = None;
        }
        let insertion_start_utf16 = self.offset_to_utf16(range.start);
        let inserted_length_utf16 = new_text.encode_utf16().count();
        self.selected_range = new_selected_range_utf16
            .map(|selected| {
                self.range_from_utf16(
                    &(insertion_start_utf16 + selected.start.min(inserted_length_utf16)
                        ..insertion_start_utf16 + selected.end.min(inserted_length_utf16)),
                )
            })
            .unwrap_or_else(|| range.start + new_text.len()..range.start + new_text.len());
        self.selection_reversed = false;
        window.notify_text_input_changed(&self.focus_handle);
        if changed && self.marked_range.is_none() {
            self.emit_changed(cx);
        }
        self.ensure_cursor_visible(cx);
        cx.notify();
    }

    fn bounds_for_range(
        &mut self,
        range_utf16: Range<usize>,
        _bounds: Bounds<Pixels>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        let bounds = self.last_bounds?;
        let range = self.range_from_utf16(&range_utf16);
        let (line, col) = line_col(&self.content, range.start);
        let (end_line, end_col) = line_col(&self.content, range.end);
        let line_bounds = |line: usize, col: usize| -> Option<Bounds<Pixels>> {
            let shaped = self.last_lines.get(line)?;
            let x = shaped.x_for_index(col.min(shaped.text.len()));
            let y = bounds.top() + self.last_pad + self.last_line_height * line as f32;
            let left = bounds.left() + self.last_pad + self.last_gutter + x;
            Some(Bounds::from_corners(
                point(left, y),
                point(left, y + self.last_line_height),
            ))
        };
        let start = line_bounds(line, col)?;
        let end = line_bounds(end_line, end_col)?;
        Some(Bounds::from_corners(
            start.origin,
            point(end.right(), end.bottom()),
        ))
    }

    fn selection_bounds_for_range(
        &mut self,
        range_utf16: Range<usize>,
        bounds: Bounds<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<Bounds<Pixels>> {
        self.bounds_for_range(range_utf16, bounds, window, cx)
            .into_iter()
            .collect()
    }

    fn character_index_for_point(
        &mut self,
        point: Point<Pixels>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<usize> {
        let bounds = self.last_bounds?;
        let local = bounds.localize(&point)?;
        let line_height = self.last_line_height.as_f32().max(1.0);
        let pad = self.last_pad.as_f32();
        let gutter = self.last_gutter.as_f32();
        let total_lines = line_count(&self.content);
        let rel_y = (local.y.as_f32() - pad).max(0.0);
        let line = ((rel_y / line_height) as usize).min(total_lines.saturating_sub(1));
        let (start, end) = line_range(&self.content, line)?;
        let shaped = self.last_lines.get(line)?;
        let x = (local.x.as_f32() - pad - gutter).max(0.0);
        let col = shaped.closest_index_for_x(px(x)).min(end - start);
        Some(self.offset_to_utf16(start + col))
    }

    fn set_selected_text_range(
        &mut self,
        range_utf16: Range<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.selected_range = self.range_from_utf16(&range_utf16);
        self.selection_reversed = false;
        window.notify_text_selection_changed(&self.focus_handle);
        cx.notify();
    }

    fn text_length_utf16(
        &mut self,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<usize> {
        Some(self.content.encode_utf16().count())
    }
}

struct CodeEditorElement {
    input: Entity<MultilineInput>,
}

struct EditorPrepaint {
    lines: Vec<ShapedLine>,
    line_numbers: Vec<ShapedLine>,
    placeholder: Option<ShapedLine>,
    cursor: Option<PaintQuad>,
    selection: Vec<PaintQuad>,
    error_bg: Option<PaintQuad>,
    line_height: Pixels,
    gutter: Pixels,
    pad: Pixels,
}

impl Element for CodeEditorElement {
    type RequestLayoutState = ();
    type PrepaintState = EditorPrepaint;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let theme = Theme::of(cx);
        let line_height = theme.layout.row;
        let pad = space::S2;
        let lines = self.input.read(cx).line_count();
        let mut style = Style::default();
        style.size.width = relative(1.0).into();
        style.size.height = px(lines as f32 * line_height + pad * 2.0).into();
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        let theme = Theme::of(cx).clone();
        let tokens = &theme.tokens;
        let input = self.input.read(cx);
        let content = input.content.clone();
        let selected_range = input.selected_range.clone();
        let cursor_offset = input.cursor_offset();
        let marked_range = input.marked_range.clone();
        let error_line = input.error_line;
        let style = window.text_style();
        let mut font = style.font();
        font.family = theme.fonts.mono.clone().into();
        let font_size = px(theme.sizes.sm);
        let line_height = px(theme.layout.row);
        let pad = px(space::S2);
        let gutter = px(theme.layout.row * GUTTER_WIDTH_ROWS);
        let total_lines = line_count(&content);
        let digits = total_lines.to_string().len().max(1);
        let mut lines = Vec::with_capacity(total_lines);
        let mut line_numbers = Vec::with_capacity(total_lines);
        let mut selection = Vec::new();
        let mut error_bg = None;
        let mut line_start = 0usize;
        for line_index in 0..total_lines {
            let line_end = content[line_start..]
                .find('\n')
                .map(|index| line_start + index)
                .unwrap_or(content.len());
            let line_text = &content[line_start..line_end];
            let runs = build_line_runs(
                line_text.len(),
                line_start,
                marked_range.as_ref(),
                &font,
                tokens.ink.into(),
            );
            let shaped = window.text_system().shape_line(
                SharedString::from(line_text.to_string()),
                font_size,
                &runs,
                None,
            );
            let y = bounds.top() + pad + line_height * line_index as f32;
            if !selected_range.is_empty() {
                let sel_start = selected_range.start.max(line_start);
                let sel_end = selected_range.end.min(line_end);
                if sel_start < sel_end {
                    let x1 = shaped.x_for_index(sel_start - line_start);
                    let x2 = shaped.x_for_index(sel_end - line_start);
                    selection.push(fill(
                        Bounds::from_corners(
                            point(bounds.left() + pad + gutter + x1, y),
                            point(bounds.left() + pad + gutter + x2, y + line_height),
                        ),
                        tokens.accent_soft,
                    ));
                } else if selected_range.start <= line_end
                    && selected_range.end > line_end
                    && line_end < content.len()
                {
                    let x1 = shaped.x_for_index(0);
                    let x2 = shaped.width() + px(space::S1);
                    selection.push(fill(
                        Bounds::from_corners(
                            point(bounds.left() + pad + gutter + x1, y),
                            point(bounds.left() + pad + gutter + x2, y + line_height),
                        ),
                        tokens.accent_soft,
                    ));
                }
            }
            if error_line == Some(line_index + 1) {
                error_bg = Some(fill(
                    Bounds::new(
                        point(bounds.left(), y),
                        size(bounds.size.width, line_height),
                    ),
                    skin::alpha(tokens.err, ERROR_BG_ALPHA),
                ));
            }
            let number_text = format!("{:>width$}", line_index + 1, width = digits);
            let number_color = if error_line == Some(line_index + 1) {
                tokens.err
            } else {
                tokens.ink3
            };
            let number_run = TextRun {
                len: number_text.len(),
                font: font.clone(),
                color: number_color.into(),
                background_color: None,
                underline: None,
                strikethrough: None,
            };
            let number_line = window.text_system().shape_line(
                SharedString::from(number_text),
                px(theme.sizes.xs),
                &[number_run],
                None,
            );
            lines.push(shaped);
            line_numbers.push(number_line);
            line_start = line_end + 1;
            if line_start > content.len() {
                break;
            }
        }
        let placeholder = if content.is_empty() {
            let run = TextRun {
                len: input.placeholder.len(),
                font: font.clone(),
                color: tokens.ink3.into(),
                background_color: None,
                underline: None,
                strikethrough: None,
            };
            Some(window.text_system().shape_line(
                input.placeholder.clone(),
                font_size,
                &[run],
                None,
            ))
        } else {
            None
        };
        let cursor = if input.focus_handle.is_focused(window) {
            let (line, col) = line_col(&content, cursor_offset);
            lines.get(line).map(|shaped| {
                let x = shaped.x_for_index(col.min(shaped.text.len()));
                let y = bounds.top() + pad + line_height * line as f32;
                fill(
                    Bounds::new(
                        point(bounds.left() + pad + gutter + x, y),
                        size(px(CURSOR_WIDTH), line_height),
                    ),
                    tokens.accent,
                )
            })
        } else {
            None
        };
        EditorPrepaint {
            lines,
            line_numbers,
            placeholder,
            cursor,
            selection,
            error_bg,
            line_height,
            gutter,
            pad,
        }
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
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
        if let Some(error_bg) = prepaint.error_bg.take() {
            window.paint_quad(error_bg);
        }
        for quad in prepaint.selection.drain(..) {
            window.paint_quad(quad);
        }
        for (index, number) in prepaint.line_numbers.iter().enumerate() {
            let y = bounds.top() + prepaint.pad + prepaint.line_height * index as f32;
            let x = bounds.left() + prepaint.pad + prepaint.gutter - number.width() - px(space::S1);
            let _ = number.paint(
                point(x, y),
                prepaint.line_height,
                gpui::TextAlign::Left,
                None,
                window,
                cx,
            );
        }
        for (index, line) in prepaint.lines.iter().enumerate() {
            let y = bounds.top() + prepaint.pad + prepaint.line_height * index as f32;
            let _ = line.paint(
                point(bounds.left() + prepaint.pad + prepaint.gutter, y),
                prepaint.line_height,
                gpui::TextAlign::Left,
                None,
                window,
                cx,
            );
        }
        if let Some(placeholder) = prepaint.placeholder.take() {
            let y = bounds.top() + prepaint.pad;
            let _ = placeholder.paint(
                point(bounds.left() + prepaint.pad + prepaint.gutter, y),
                prepaint.line_height,
                gpui::TextAlign::Left,
                None,
                window,
                cx,
            );
        }
        if let Some(cursor) = prepaint.cursor.take() {
            window.paint_quad(cursor);
        }
        let lines = std::mem::take(&mut prepaint.lines);
        let line_height = prepaint.line_height;
        let gutter = prepaint.gutter;
        let pad = prepaint.pad;
        self.input.update(cx, |input, _cx| {
            input.last_lines = lines;
            input.last_bounds = Some(bounds);
            input.last_line_height = line_height;
            input.last_gutter = gutter;
            input.last_pad = pad;
        });
    }
}

impl Render for MultilineInput {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = Theme::of(cx).clone();
        let tokens = &theme.tokens;
        let focused = self.focus_handle.is_focused(window);
        let border = if focused {
            tokens.accent
        } else {
            tokens.line_control
        };
        div()
            .id("test-editor-input")
            .key_context("MultilineInput")
            .track_focus(&self.focus_handle(cx))
            .cursor(CursorStyle::IBeam)
            .on_key_down(cx.listener(Self::on_key_down))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::on_mouse_down))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::on_mouse_up))
            .on_mouse_up_out(MouseButton::Left, cx.listener(Self::on_mouse_up))
            .on_mouse_move(cx.listener(Self::on_mouse_move))
            .relative()
            .size_full()
            .overflow_y_scroll()
            .track_scroll(&self.scroll_handle)
            .rounded(px(theme.radii.sm))
            .border_1()
            .border_color(border)
            .bg(tokens.bg)
            .font_family(theme.fonts.mono.clone())
            .text_size(px(theme.sizes.sm))
            .line_height(px(theme.layout.row))
            .text_color(tokens.ink)
            .child(CodeEditorElement { input: cx.entity() })
    }
}

// ---------------------------------------------------------------------------
// Test editor view controller
// ---------------------------------------------------------------------------

/// Events emitted by [`TestEditorView`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TestEditorViewEvent {
    Close,
    Toast(String),
    /// The current test case text was applied.
    Apply(String),
    /// All test cases (including labels/enabled flags) were applied.
    ApplyCases(Vec<TestCaseDraft>),
    /// A result row was clicked: restore the circuit state at `row` (0-based
    /// flat row index across the enabled test cases).
    RestoreRow {
        file: Option<PathBuf>,
        row: usize,
    },
}

/// Testcase editor view controller.
pub struct TestEditorView {
    state: TestEditorState,
    lang: Language,
    input: Entity<MultilineInput>,
    label_input: Entity<TextInput>,
    focus_handle: FocusHandle,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<TestEditorViewEvent> for TestEditorView {}

impl Focusable for TestEditorView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl TestEditorView {
    pub fn new(lang: Language, cx: &mut Context<Self>) -> Self {
        Self::build(TestEditorState::new(lang), cx)
    }

    /// Creates the editor for `cases` of `circuit`.
    pub fn new_with_circuit(
        circuit: CircuitData,
        library: Library,
        cases: Vec<TestCaseDraft>,
        lang: Language,
        cx: &mut Context<Self>,
    ) -> Self {
        Self::build(
            TestEditorState::with_circuit(circuit, library, cases, lang),
            cx,
        )
    }

    /// Creates the editor from the circuit's `Testcase` elements.
    pub fn new_with_elements(
        circuit: CircuitData,
        library: Library,
        elements: &[TestCaseElement],
        lang: Language,
        cx: &mut Context<Self>,
    ) -> Self {
        let cases = elements.iter().map(TestCaseDraft::from_element).collect();
        Self::new_with_circuit(circuit, library, cases, lang, cx)
    }

    /// Creates the editor from every `Testcase` element of `circuit`,
    /// including disabled ones.
    pub fn new_with_all_cases(
        circuit: CircuitData,
        library: Library,
        lang: Language,
        cx: &mut Context<Self>,
    ) -> Self {
        let elements = all_test_cases(&circuit);
        Self::new_with_elements(circuit, library, &elements, lang, cx)
    }

    fn build(state: TestEditorState, cx: &mut Context<Self>) -> Self {
        let lang = state.lang;
        let input = cx.new(|cx| MultilineInput::new(t(lang, "test_editor.placeholder"), cx));
        let label_input = cx.new(|cx| TextInput::new(t(lang, "test_editor.label_placeholder"), cx));
        let source = state.source().to_string();
        let error_line = state.error_line();
        input.update(cx, |input, cx| {
            input.set_value(&source, cx);
            input.set_error_line(error_line, cx);
        });
        let label = state.current_label().to_string();
        label_input.update(cx, |input, cx| input.set_value(&label, cx));
        let mut subscriptions = Vec::new();
        let sub = cx.subscribe(
            &input,
            |this: &mut Self, _input, ev: &MultilineInputEvent, cx| match ev {
                MultilineInputEvent::Changed(text) => {
                    this.state.on_user_edit(text);
                    let error_line = this.state.error_line();
                    this.input
                        .update(cx, |input, cx| input.set_error_line(error_line, cx));
                    cx.notify();
                }
                MultilineInputEvent::Escape => cx.emit(TestEditorViewEvent::Close),
                MultilineInputEvent::RunRequested => this.run_selected(cx),
            },
        );
        subscriptions.push(sub);
        let sub = cx.subscribe(
            &label_input,
            |this: &mut Self, _input, ev: &TextInputEvent, cx| {
                if let TextInputEvent::Changed(label) = ev {
                    this.state.set_label(label);
                    cx.notify();
                }
            },
        );
        subscriptions.push(sub);
        Self {
            state,
            lang,
            input,
            label_input,
            focus_handle: cx.focus_handle(),
            _subscriptions: subscriptions,
        }
    }

    pub fn set_language(&mut self, lang: Language, cx: &mut Context<Self>) {
        self.lang = lang;
        self.state.lang = lang;
        self.input.update(cx, |input, cx| {
            input.set_placeholder(t(lang, "test_editor.placeholder"), cx);
        });
        self.label_input.update(cx, |input, cx| {
            input.set_placeholder(t(lang, "test_editor.label_placeholder"), cx);
        });
        cx.notify();
    }

    /// Focuses the multi-line test vector input.
    pub fn focus_input(&self, window: &mut Window, cx: &mut Context<Self>) {
        self.input.update(cx, |input, cx| {
            window.focus(&input.focus_handle(cx), cx);
        });
    }

    pub fn set_circuit(&mut self, circuit: CircuitData, library: Library, cx: &mut Context<Self>) {
        self.state.set_circuit(circuit, library);
        cx.notify();
    }

    pub fn set_cases(&mut self, cases: Vec<TestCaseDraft>, cx: &mut Context<Self>) {
        self.state.set_cases(cases);
        self.sync_inputs(cx);
        cx.notify();
    }

    /// Replaces the cases from `Testcase` elements.
    pub fn set_elements(&mut self, elements: &[TestCaseElement], cx: &mut Context<Self>) {
        let cases = elements.iter().map(TestCaseDraft::from_element).collect();
        self.set_cases(cases, cx);
    }

    /// Replaces the cases from every `Testcase` element of the current circuit.
    pub fn set_all_cases(&mut self, cx: &mut Context<Self>) {
        let elements = self
            .state
            .circuit
            .as_ref()
            .map(all_test_cases)
            .unwrap_or_default();
        self.set_elements(&elements, cx);
    }

    /// Replaces the current test case text (marks it clean).
    pub fn set_source(&mut self, text: impl AsRef<str>, cx: &mut Context<Self>) {
        self.state.set_source(text.as_ref());
        self.sync_inputs(cx);
        cx.notify();
    }

    /// Current test case text.
    pub fn source(&self) -> &str {
        self.state.source()
    }

    pub fn cases(&self) -> &[TestCaseDraft] {
        &self.state.cases
    }

    pub fn selected_case(&self) -> usize {
        self.state.selected
    }

    /// Draft of the currently selected test case.
    pub fn selected_draft(&self) -> Option<&TestCaseDraft> {
        self.state.cases.get(self.state.selected)
    }

    pub fn validation(&self) -> &ValidationState {
        &self.state.validation
    }

    pub fn results(&self) -> &[Option<CaseRunOutcome>] {
        &self.state.results
    }

    pub fn is_dirty(&self) -> bool {
        self.state.is_dirty()
    }

    pub fn select_case(&mut self, index: usize, cx: &mut Context<Self>) {
        if self.state.select_case(index) {
            self.sync_inputs(cx);
            cx.notify();
        }
    }

    pub fn add_case(&mut self, cx: &mut Context<Self>) {
        self.state.add_case();
        self.sync_inputs(cx);
        cx.notify();
    }

    pub fn remove_case(&mut self, cx: &mut Context<Self>) {
        if self.state.remove_case() {
            self.sync_inputs(cx);
            cx.notify();
        }
    }

    pub fn set_enabled(&mut self, enabled: bool, cx: &mut Context<Self>) {
        self.state.set_enabled(enabled);
        cx.notify();
    }

    fn sync_inputs(&mut self, cx: &mut Context<Self>) {
        let source = self.state.source().to_string();
        let error_line = self.state.error_line();
        self.input.update(cx, |input, cx| {
            input.set_value(&source, cx);
            input.set_error_line(error_line, cx);
            if let Some(line) = error_line {
                input.scroll_to_line(line.saturating_sub(1), cx);
            }
        });
        let label = self.state.current_label().to_string();
        self.label_input
            .update(cx, |input, cx| input.set_value(&label, cx));
    }

    fn summary_toast(&self, passed: usize, failed: usize, errors: usize, skipped: usize) -> String {
        let passed = passed.to_string();
        let failed = failed.to_string();
        let errors = errors.to_string();
        let skipped = skipped.to_string();
        format_placeholders(
            t(self.lang, "test_editor.summary"),
            &[&passed, &failed, &errors, &skipped],
        )
    }

    pub fn run_selected(&mut self, cx: &mut Context<Self>) {
        if self.state.cases.is_empty() {
            cx.emit(TestEditorViewEvent::Toast(
                t(self.lang, "tests.no_cases").to_string(),
            ));
            return;
        }
        let outcome = self.state.run_selected();
        if let Some(outcome) = outcome {
            let (passed, failed, errors, skipped) = match outcome.status {
                CaseStatus::Passed => (1, 0, 0, 0),
                CaseStatus::Failed => (0, 1, 0, 0),
                CaseStatus::Error => (0, 0, 1, 0),
                CaseStatus::Skipped => (0, 0, 0, 1),
            };
            let msg = self.summary_toast(passed, failed, errors, skipped);
            cx.emit(TestEditorViewEvent::Toast(msg));
        }
        cx.notify();
    }

    pub fn run_all(&mut self, cx: &mut Context<Self>) {
        if self.state.cases.is_empty() {
            cx.emit(TestEditorViewEvent::Toast(
                t(self.lang, "tests.no_cases").to_string(),
            ));
            return;
        }
        let (passed, failed, errors, skipped) = self.state.run_all();
        let msg = self.summary_toast(passed, failed, errors, skipped);
        cx.emit(TestEditorViewEvent::Toast(msg));
        cx.notify();
    }

    pub fn apply(&mut self, cx: &mut Context<Self>) {
        if self.state.cases.is_empty() {
            return;
        }
        self.state.mark_applied();
        let text = self.state.source().to_string();
        cx.emit(TestEditorViewEvent::Apply(text));
        cx.emit(TestEditorViewEvent::Toast(
            t(self.lang, "test_editor.applied").to_string(),
        ));
        cx.notify();
    }

    pub fn apply_all(&mut self, cx: &mut Context<Self>) {
        if self.state.cases.is_empty() {
            return;
        }
        self.state.mark_all_applied();
        let cases = self.state.cases.clone();
        cx.emit(TestEditorViewEvent::ApplyCases(cases));
        cx.emit(TestEditorViewEvent::Toast(
            t(self.lang, "test_editor.applied").to_string(),
        ));
        cx.notify();
    }

    /// Emits [`TestEditorViewEvent::RestoreRow`] for a result row of the case
    /// at `case_index`.
    pub fn restore_row(&mut self, case_index: usize, row: usize, cx: &mut Context<Self>) -> bool {
        let Some((file, row)) = self.restore_row_inner(case_index, row) else {
            return false;
        };
        cx.emit(TestEditorViewEvent::RestoreRow { file, row });
        true
    }

    fn restore_row_inner(
        &mut self,
        case_index: usize,
        row: usize,
    ) -> Option<(Option<PathBuf>, usize)> {
        let circuit = self.state.circuit.as_ref()?;
        let flat = flat_row_index_for(
            circuit,
            &self.state.library,
            &self.state.cases,
            case_index,
            row,
        )?;
        Some((None, flat))
    }

    fn on_key_down(&mut self, ev: &KeyDownEvent, _window: &mut Window, cx: &mut Context<Self>) {
        let key = ev.keystroke.key.as_str();
        let ctrl = ev.keystroke.modifiers.control || ev.keystroke.modifiers.platform;
        if key == "escape" {
            cx.stop_propagation();
            cx.emit(TestEditorViewEvent::Close);
        } else if ctrl && (key == "enter" || key == "return") {
            cx.stop_propagation();
            self.run_selected(cx);
        }
    }
}

fn case_status_label(lang: Language, status: CaseStatus) -> (String, Tone) {
    match status {
        CaseStatus::Passed => (t(lang, "tests.passed").to_string(), Tone::Ok),
        CaseStatus::Failed => (t(lang, "tests.failed").to_string(), Tone::Err),
        CaseStatus::Error => (t(lang, "test_runner.error").to_string(), Tone::Err),
        CaseStatus::Skipped => (t(lang, "tests.skipped").to_string(), Tone::Neutral),
    }
}

fn case_status_glyph(status: CaseStatus) -> &'static str {
    match status {
        CaseStatus::Passed => "\u{2713}",
        CaseStatus::Failed => "\u{00d7}",
        CaseStatus::Error => "!",
        CaseStatus::Skipped => "\u{2013}",
    }
}

fn case_detail_text(lang: Language, result: &CaseRunOutcome) -> String {
    let total = result.passed + result.failed;
    let passed = result.passed.to_string();
    let total_text = total.to_string();
    let rows = format_placeholders(t(lang, "test_editor.rows_passed"), &[&passed, &total_text]);
    match result.status {
        CaseStatus::Passed => rows,
        CaseStatus::Failed => {
            let pct = result.failed_percent.unwrap_or(0).to_string();
            let pct_text = format_placeholders(t(lang, "test_editor.failed_percent"), &[&pct]);
            format!("{rows} \u{00b7} {pct_text}")
        }
        CaseStatus::Error => result
            .message
            .clone()
            .unwrap_or_else(|| t(lang, "test_runner.error").to_string()),
        CaseStatus::Skipped => t(lang, "tests.skipped").to_string(),
    }
}

fn flat_row_index_for(
    circuit: &CircuitData,
    library: &Library,
    cases: &[TestCaseDraft],
    case_index: usize,
    row: usize,
) -> Option<usize> {
    let case = cases.get(case_index)?;
    if !case.enabled {
        return None;
    }
    let mut flat = 0usize;
    for (index, draft) in cases.iter().enumerate() {
        if !draft.enabled {
            continue;
        }
        let generic = draft.generic.as_deref().filter(|s| !s.is_empty());
        let count = count_test_rows(circuit, library, &draft.source, generic).ok()?;
        if index == case_index {
            return (row < count).then_some(flat + row);
        }
        flat += count;
    }
    None
}

fn render_case_detail(
    theme: &Theme,
    lang: Language,
    result: &CaseRunOutcome,
    case_index: usize,
    cx: &mut Context<TestEditorView>,
) -> Div {
    let tokens = &theme.tokens;
    let mut detail = div()
        .flex()
        .flex_col()
        .border_t_1()
        .border_color(tokens.line)
        .bg(tokens.bg);
    if result.status == CaseStatus::Error || result.status == CaseStatus::Skipped {
        let message = match result.status {
            CaseStatus::Error => result
                .message
                .clone()
                .unwrap_or_else(|| t(lang, "test_runner.error").to_string()),
            _ => t(lang, "tests.skipped").to_string(),
        };
        detail = detail.child(
            div()
                .px(px(space::S3))
                .py(px(space::S2))
                .text_size(px(theme.sizes.sm))
                .text_color(if result.status == CaseStatus::Error {
                    tokens.err
                } else {
                    tokens.ink3
                })
                .child(message),
        );
        if let Some(extra) = &result.detail {
            detail = detail.child(
                div()
                    .px(px(space::S3))
                    .pb(px(space::S2))
                    .font_family(theme.fonts.mono.clone())
                    .text_size(px(theme.sizes.xs))
                    .text_color(tokens.ink3)
                    .child(extra.clone()),
            );
        }
        if let Some(row) = result.first_failed_row {
            detail = detail.child(
                div()
                    .px(px(space::S3))
                    .pb(px(space::S2))
                    .text_size(px(theme.sizes.xs))
                    .text_color(tokens.ink3)
                    .child(format!("{} {}", t(lang, "tests.line"), row + 1)),
            );
        }
        return detail;
    }
    let header = div()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(space::S2))
        .px(px(space::S3))
        .py(px(space::S1))
        .bg(tokens.surface)
        .border_b_1()
        .border_color(tokens.line)
        .text_size(px(theme.sizes.xs))
        .text_color(tokens.ink3)
        .child(
            div()
                .w(px(theme.layout.row * ROW_NUM_WIDTH_ROWS))
                .child("#"),
        )
        .child(
            div()
                .w(px(theme.layout.row * STATUS_WIDTH_ROWS))
                .child(t(lang, "tests.status")),
        )
        .child(div().flex_1().min_w(px(0.)).child(t(lang, "tests.actual")))
        .child(
            div()
                .flex_1()
                .min_w(px(0.))
                .child(t(lang, "tests.description")),
        );
    detail = detail.child(header);
    let visible = result.rows.len().min(MAX_RESULT_ROWS);
    for (row_index, row) in result.rows[..visible].iter().enumerate() {
        let color = if row.passed { tokens.ok } else { tokens.err };
        let values = row.values.join(" ");
        let description = row.description.clone().unwrap_or_default();
        detail = detail.child(
            div()
                .id(format!("test-editor-result-row-{case_index}-{row_index}"))
                .flex()
                .flex_row()
                .items_center()
                .gap(px(space::S2))
                .px(px(space::S3))
                .py(px(space::S0))
                .border_b_1()
                .border_color(tokens.line)
                .text_size(px(theme.sizes.xs))
                .cursor_pointer()
                .hover(|style| style.bg(tokens.hover))
                .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                    this.restore_row(case_index, row_index, cx);
                }))
                .child(
                    div()
                        .w(px(theme.layout.row * ROW_NUM_WIDTH_ROWS))
                        .font_family(theme.fonts.mono.clone())
                        .text_color(tokens.ink3)
                        .child(row.row.to_string()),
                )
                .child(
                    div()
                        .w(px(theme.layout.row * STATUS_WIDTH_ROWS))
                        .text_color(color)
                        .child(format!(
                            "{} {}",
                            if row.passed { "\u{2713}" } else { "\u{00d7}" },
                            if row.passed {
                                t(lang, "tests.passed")
                            } else {
                                t(lang, "tests.failed")
                            }
                        )),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.))
                        .font_family(theme.fonts.mono.clone())
                        .text_color(if row.passed { tokens.ink2 } else { tokens.err })
                        .truncate()
                        .child(values),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.))
                        .text_color(tokens.ink3)
                        .truncate()
                        .child(description),
                ),
        );
    }
    if result.rows.len() > MAX_RESULT_ROWS {
        let remaining = (result.rows.len() - MAX_RESULT_ROWS).to_string();
        detail = detail.child(
            div()
                .px(px(space::S3))
                .py(px(space::S1))
                .text_size(px(theme.sizes.xs))
                .text_color(tokens.ink3)
                .child(format_placeholders(
                    t(lang, "test_editor.more_rows"),
                    &[&remaining],
                )),
        );
    }
    detail
}

fn action_button(
    theme: &Theme,
    id: &'static str,
    label: impl Into<gpui::SharedString>,
    variant: ButtonVariant,
    state: ControlState,
    cx: &mut Context<TestEditorView>,
    action: impl Fn(&mut TestEditorView, &mut Context<TestEditorView>) + 'static,
) -> Stateful<Div> {
    widgets::button(theme, id, label, variant, ButtonSize::Sm, state, None)
        .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| action(this, cx)))
}

impl Render for TestEditorView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = Theme::of(cx).clone();
        let tokens = &theme.tokens;
        let lang = self.lang;
        let has_cases = !self.state.cases.is_empty();
        let (overlay_w, overlay_h) = skin::fit_overlay_size(
            window,
            theme.layout.palette_width * EDITOR_WIDTH_SCALE,
            theme.layout.row * EDITOR_HEIGHT_ROWS,
        );

        let close = widgets::button(
            &theme,
            "test-editor-close",
            t(lang, "view.close"),
            ButtonVariant::Ghost,
            ButtonSize::Sm,
            ControlState::new(),
            None,
        )
        .on_click(cx.listener(|_, _: &ClickEvent, _window, cx| {
            cx.emit(TestEditorViewEvent::Close);
        }));
        let subtitle = format!(
            "{}: {}",
            t(lang, "test_editor.cases"),
            self.state.cases.len()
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
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(tokens.ink)
                            .child(t(lang, "test_editor.title")),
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

        let active_state = if has_cases {
            ControlState::new()
        } else {
            ControlState::disabled()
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
                "test-editor-add",
                t(lang, "test_editor.add_case"),
                ButtonVariant::Secondary,
                ControlState::new(),
                cx,
                |view, cx| view.add_case(cx),
            ))
            .child(action_button(
                &theme,
                "test-editor-remove",
                t(lang, "test_editor.remove_case"),
                ButtonVariant::Secondary,
                active_state,
                cx,
                |view, cx| view.remove_case(cx),
            ))
            .child(action_button(
                &theme,
                "test-editor-run",
                t(lang, "test_editor.run_selected"),
                ButtonVariant::Primary,
                active_state,
                cx,
                |view, cx| view.run_selected(cx),
            ))
            .child(action_button(
                &theme,
                "test-editor-run-all",
                t(lang, "tests.run_all"),
                ButtonVariant::Secondary,
                active_state,
                cx,
                |view, cx| view.run_all(cx),
            ))
            .child(action_button(
                &theme,
                "test-editor-apply",
                t(lang, "view.apply"),
                ButtonVariant::Primary,
                active_state,
                cx,
                |view, cx| view.apply(cx),
            ))
            .child(action_button(
                &theme,
                "test-editor-apply-all",
                t(lang, "test_editor.apply_all"),
                ButtonVariant::Secondary,
                active_state,
                cx,
                |view, cx| view.apply_all(cx),
            ));

        let mut root = skin::glass_overlay(&theme)
            .flex()
            .flex_col()
            .w(px(overlay_w))
            .h(px(overlay_h))
            .overflow_hidden()
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(Self::on_key_down))
            .child(header)
            .child(toolbar);

        if has_cases {
            let mut chips = div()
                .flex()
                .flex_row()
                .flex_wrap()
                .items_center()
                .gap(px(space::S1))
                .px(px(space::S3))
                .py(px(space::S1))
                .bg(tokens.surface)
                .border_b_1()
                .border_color(tokens.line);
            for index in 0..self.state.cases.len() {
                let label = self.state.display_label(index);
                let selected = index == self.state.selected;
                let variant = if selected {
                    ButtonVariant::Primary
                } else {
                    ButtonVariant::Secondary
                };
                let chip = widgets::button(
                    &theme,
                    format!("test-editor-case-{index}"),
                    label,
                    variant,
                    ButtonSize::Sm,
                    ControlState::new(),
                    None,
                )
                .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                    this.select_case(index, cx);
                }));
                chips = chips.child(chip);
            }
            root = root.child(chips);

            let enabled = self.state.current_enabled();
            let this_enabled = cx.entity();
            let checkbox = widgets::checkbox_row(
                &theme,
                "test-editor-enabled",
                t(lang, "test_editor.enabled"),
                enabled,
                false,
                ControlState::new(),
                None,
                move |ev: &widgets::CheckboxToggled, _window, cx| {
                    let value = ev.0;
                    this_enabled.update(cx, |view, cx| view.set_enabled(value, cx));
                },
            );
            let label_row = div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(space::S2))
                .px(px(space::S3))
                .py(px(space::S1))
                .bg(tokens.surface)
                .border_b_1()
                .border_color(tokens.line)
                .child(
                    div()
                        .text_size(px(theme.sizes.xs))
                        .text_color(tokens.ink2)
                        .child(t(lang, "test_editor.label")),
                )
                .child(div().flex_1().min_w(px(0.)).child(self.label_input.clone()))
                .child(checkbox);
            root = root.child(label_row);
        }

        let editor = div()
            .h(px(theme.layout.row * EDITOR_INPUT_ROWS))
            .px(px(space::S3))
            .py(px(space::S2))
            .child(self.input.clone());
        root = root.child(editor);

        let validation_bar = if !has_cases {
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(space::S2))
                .px(px(space::S3))
                .py(px(space::S1))
                .bg(tokens.surface)
                .border_t_1()
                .border_b_1()
                .border_color(tokens.line)
                .child(
                    div()
                        .text_size(px(theme.sizes.xs))
                        .text_color(tokens.ink3)
                        .child(t(lang, "tests.no_cases")),
                )
        } else {
            let (text, color) = match &self.state.validation {
                ValidationState::Valid {
                    signals,
                    statements,
                } => (
                    format!(
                        "{} \u{00b7} {} {} \u{00b7} {} {}",
                        t(lang, "test_editor.valid"),
                        signals,
                        t(lang, "test_editor.signals"),
                        statements,
                        t(lang, "test_editor.statements")
                    ),
                    tokens.ok,
                ),
                ValidationState::Invalid { line, message } => {
                    let detail = match line {
                        Some(line) => {
                            let line_text = line.to_string();
                            format_placeholders(
                                t(lang, "test_editor.error_line"),
                                &[&line_text, message],
                            )
                        }
                        None => message.clone(),
                    };
                    (
                        format!("{} \u{00b7} {detail}", t(lang, "test_editor.invalid")),
                        tokens.err,
                    )
                }
            };
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(space::S2))
                .px(px(space::S3))
                .py(px(space::S1))
                .bg(tokens.surface)
                .border_t_1()
                .border_b_1()
                .border_color(tokens.line)
                .child(
                    div()
                        .w(px(space::S2))
                        .h(px(space::S2))
                        .rounded(px(theme.radii.xs))
                        .bg(color),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.))
                        .text_size(px(theme.sizes.xs))
                        .text_color(color)
                        .truncate()
                        .child(text),
                )
        };
        root = root.child(validation_bar);

        let has_results = self.state.results.iter().any(|result| result.is_some());
        let mut results_panel = div()
            .id("test-editor-results")
            .flex_1()
            .min_h(px(0.))
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .bg(tokens.bg);
        if !has_results {
            results_panel =
                results_panel.child(div().flex_1().flex().items_center().justify_center().child(
                    widgets::empty_state(&theme, t(lang, "test_editor.no_results"), None),
                ));
        } else {
            results_panel = results_panel.child(
                div()
                    .px(px(space::S3))
                    .py(px(space::S1))
                    .text_size(px(theme.sizes.xs))
                    .text_color(tokens.ink3)
                    .child(t(lang, "test_editor.results")),
            );
            for (index, result) in self.state.results.iter().enumerate() {
                let Some(result) = result else {
                    continue;
                };
                let selected = index == self.state.selected;
                let (status_label, tone) = case_status_label(lang, result.status);
                let detail = case_detail_text(lang, result);
                let row = div()
                    .id(format!("test-editor-result-{index}"))
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(space::S2))
                    .px(px(space::S3))
                    .py(px(space::S1))
                    .cursor_pointer()
                    .bg(if selected {
                        tokens.selection
                    } else {
                        tokens.bg
                    })
                    .hover(|style| {
                        style.bg(if selected {
                            skin::mix(tokens.selection, tokens.glass_rim, 0.35)
                        } else {
                            tokens.hover
                        })
                    })
                    .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                        this.select_case(index, cx);
                    }))
                    .child(
                        div()
                            .w(px(theme.layout.row))
                            .text_color(tone.color(tokens))
                            .child(case_status_glyph(result.status)),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.))
                            .text_size(px(theme.sizes.sm))
                            .text_color(tokens.ink)
                            .truncate()
                            .child(self.state.display_label(index)),
                    )
                    .child(widgets::status_badge(&theme, status_label, tone))
                    .child(
                        div()
                            .text_size(px(theme.sizes.xs))
                            .text_color(tokens.ink3)
                            .whitespace_nowrap()
                            .child(detail),
                    );
                results_panel = results_panel.child(row);
            }
            if let Some(Some(result)) = self.state.results.get(self.state.selected) {
                results_panel = results_panel.child(render_case_detail(
                    &theme,
                    lang,
                    result,
                    self.state.selected,
                    cx,
                ));
            }
        }
        root.child(results_panel)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use digital_formats::dig::DigFile;

    const CIRCUIT: &str = r#"<circuit><version>1</version><visualElements>
<visualElement><elementName>In</elementName><elementAttributes><entry><string>Label</string><string>A</string></entry></elementAttributes><pos x="100" y="100"/></visualElement>
<visualElement><elementName>Out</elementName><elementAttributes><entry><string>Label</string><string>Y</string></entry></elementAttributes><pos x="200" y="100"/></visualElement>
</visualElements><wires><wire><p1 x="100" y="100"/><p2 x="200" y="100"/></wire></wires></circuit>"#;

    fn circuit() -> CircuitData {
        DigFile::parse(CIRCUIT, None).unwrap().circuit()
    }

    #[test]
    fn validates_good_and_bad_sources() {
        assert_eq!(
            validate_source("A Y\n0 0\n1 1\n"),
            ValidationState::Valid {
                signals: 2,
                statements: 2
            }
        );
        let invalid = validate_source("A Y\n0 @\n");
        match invalid {
            ValidationState::Invalid { line, message } => {
                assert_eq!(line, Some(2));
                assert!(message.contains("in line 2"), "{message}");
            }
            other => panic!("expected invalid, got {other:?}"),
        }
        assert_eq!(
            extract_error_line("Value foo in line 7 is not a number!"),
            Some(7)
        );
        assert_eq!(extract_error_line("Signal A is used twice!"), None);
    }

    #[test]
    fn suggested_source_uses_io_labels() {
        let source = suggested_source(&circuit());
        assert_eq!(source, "A Y\n0 0\n");
        let empty = DigFile::parse("<circuit><version>1</version></circuit>", None)
            .unwrap()
            .circuit();
        assert_eq!(suggested_source(&empty), "");
    }

    #[test]
    fn test_case_attributes_match_dig_layout() {
        let draft = TestCaseDraft::new("t1", "A Y\n0 0\n").with_generic(Some("N=4".into()));
        let attrs = test_case_attributes(&draft);
        let get = |key: &str| {
            attrs
                .iter()
                .find(|(name, _)| name == key)
                .map(|(_, value)| value)
        };
        assert_eq!(get("Label").map(|v| v.as_text()), Some("t1"));
        assert_eq!(
            get("Testdata").map(|v| v.deep_text()).as_deref(),
            Some("A Y\n0 0\n")
        );
        assert_eq!(get("generic").map(|v| v.as_text()), Some("N=4"));
        assert_eq!(get("enabled").map(|v| v.as_text()), Some("true"));

        let mut disabled = TestCaseDraft::new("", "A Y\n");
        disabled.enabled = false;
        let attrs = test_case_attributes(&disabled);
        assert_eq!(
            attrs
                .iter()
                .find(|(name, _)| name == "Label")
                .map(|(_, value)| value.as_text()),
            Some("")
        );
        assert!(
            attrs
                .iter()
                .any(|(name, value)| name == "enabled" && value.as_text() == "false")
        );
    }

    #[test]
    fn all_test_cases_includes_disabled() {
        let xml = r#"<circuit><version>1</version><visualElements>
<visualElement><elementName>Testcase</elementName><elementAttributes>
<entry><string>Label</string><string>on</string></entry>
<entry><string>Testdata</string><testData><dataString>A Y
0 0
</dataString></testData></entry>
</elementAttributes><pos x="0" y="0"/></visualElement>
<visualElement><elementName>Testcase</elementName><elementAttributes>
<entry><string>Label</string><string>off</string></entry>
<entry><string>enabled</string><boolean>false</boolean></entry>
<entry><string>Testdata</string><testData><dataString>A Y
1 1
</dataString></testData></entry>
<entry><string>generic</string><string>N=2</string></entry>
</elementAttributes><pos x="0" y="0"/></visualElement>
</visualElements></circuit>"#;
        let data = DigFile::parse(xml, None).unwrap().circuit();
        assert_eq!(data.test_cases().len(), 1);
        let all = all_test_cases(&data);
        assert_eq!(all.len(), 2);
        assert_eq!(all[0].label, "on");
        assert!(all[0].enabled);
        assert_eq!(all[1].label, "off");
        assert!(!all[1].enabled);
        assert_eq!(all[1].generic.as_deref(), Some("N=2"));
    }

    #[test]
    fn draft_roundtrips_testcase_element() {
        let tc = TestCaseElement {
            label: "t1".into(),
            enabled: false,
            test_data: "A Y\n0 0\n".into(),
            generic: Some("N=4".into()),
        };
        let draft = TestCaseDraft::from_element(&tc);
        assert_eq!(draft.label, "t1");
        assert!(!draft.enabled);
        assert_eq!(draft.source, "A Y\n0 0\n");
        assert_eq!(draft.generic.as_deref(), Some("N=4"));
        let back = draft.to_element();
        assert_eq!(back.label, tc.label);
        assert_eq!(back.enabled, tc.enabled);
        assert_eq!(back.test_data, tc.test_data);
        assert_eq!(back.generic, tc.generic);
    }

    #[test]
    fn state_edits_cases_and_tracks_dirty() {
        let mut state = TestEditorState::with_circuit(
            circuit(),
            Library::empty(),
            vec![TestCaseDraft::new("first", "A Y\n0 0\n")],
            Language::En,
        );
        assert_eq!(state.source(), "A Y\n0 0\n");
        assert!(!state.is_dirty());
        state.on_user_edit("A Y\n0 0\n1 1\n");
        assert!(state.is_dirty());
        assert_eq!(state.source(), "A Y\n0 0\n1 1\n");
        assert_eq!(
            state.validation,
            ValidationState::Valid {
                signals: 2,
                statements: 2
            }
        );
        state.mark_applied();
        assert!(!state.is_dirty());
        state.on_user_edit("A Y\n0 0\n1 1\n");
        assert!(state.is_dirty());

        state.set_source("A Y\n0 0\n");
        assert!(!state.is_dirty());
        assert_eq!(state.source(), "A Y\n0 0\n");

        let index = state.add_case();
        assert_eq!(index, 1);
        assert_eq!(state.cases.len(), 2);
        assert_eq!(state.source(), "A Y\n0 0\n");
        assert!(state.is_dirty());
        let unnamed = format_placeholders(t(Language::En, "test_editor.unnamed"), &["2"]);
        assert_eq!(state.display_label(1), unnamed);

        state.set_label("second");
        assert_eq!(state.display_label(1), "second");
        state.set_enabled(false);
        assert!(!state.current_enabled());
        state.mark_all_applied();
        assert!(!state.is_dirty());

        assert!(state.select_case(0));
        assert_eq!(state.source(), "A Y\n0 0\n");
        assert!(!state.select_case(99));
        assert!(state.remove_case());
        assert_eq!(state.cases.len(), 1);
        assert_eq!(state.selected, 0);
        assert_eq!(state.source(), "A Y\n0 0\n");
        assert!(state.remove_case());
        assert!(state.cases.is_empty());
        assert!(!state.remove_case());
    }

    #[test]
    fn state_runs_selected_and_all_cases() {
        let mut state = TestEditorState::with_circuit(
            circuit(),
            Library::empty(),
            vec![
                TestCaseDraft::new("pass", "A Y\n0 0\n1 1\n"),
                TestCaseDraft::new("fail", "A Y\n0 1\n"),
                TestCaseDraft::new("bad", "A Y\n0 @\n"),
            ],
            Language::En,
        );
        let outcome = state.run_selected().unwrap();
        assert_eq!(outcome.status, CaseStatus::Passed);
        assert_eq!(outcome.passed, 2);
        assert_eq!(outcome.rows.len(), 2);
        assert!(state.results[0].is_some());

        let (passed, failed, errors, skipped) = state.run_all();
        assert_eq!((passed, failed, errors, skipped), (1, 1, 1, 0));
        let fail = state.results[1].as_ref().unwrap();
        assert_eq!(fail.status, CaseStatus::Failed);
        assert_eq!(fail.failed_percent, Some(100));
        assert_eq!(fail.first_failed_row, Some(0));
        let bad = state.results[2].as_ref().unwrap();
        assert_eq!(bad.status, CaseStatus::Error);
        assert!(
            bad.detail
                .as_deref()
                .is_some_and(|detail| detail.contains("in line 2"))
        );

        state.select_case(1);
        state.set_enabled(false);
        assert!(state.results[1].is_none());
        let outcome = state.run_selected().unwrap();
        assert_eq!(outcome.status, CaseStatus::Skipped);
        assert_eq!(outcome.error_count, 0);
    }

    #[test]
    fn state_without_circuit_reports_error() {
        let mut state = TestEditorState::new(Language::En);
        state.set_cases(vec![TestCaseDraft::new("x", "A Y\n0 0\n")]);
        let outcome = state.run_selected().unwrap();
        assert_eq!(outcome.status, CaseStatus::Error);
        assert_eq!(outcome.error_count, 1);
        assert!(outcome.message.is_some());
    }

    #[test]
    fn line_helpers_handle_trailing_newline_and_utf8() {
        let text = "ab\ncd\n";
        assert_eq!(line_count(text), 3);
        assert_eq!(line_col(text, 0), (0, 0));
        assert_eq!(line_col(text, 2), (0, 2));
        assert_eq!(line_col(text, 3), (1, 0));
        assert_eq!(line_col(text, 6), (2, 0));
        assert_eq!(line_range(text, 0), Some((0, 2)));
        assert_eq!(line_range(text, 1), Some((3, 5)));
        assert_eq!(line_range(text, 2), Some((6, 6)));
        assert_eq!(line_range(text, 3), None);

        let unicode = "A\n\u{4e2d}\u{6587}\n";
        assert_eq!(line_col(unicode, 2), (1, 0));
        assert_eq!(line_col(unicode, 8), (1, 6));
        assert_eq!(line_col(unicode, 9), (2, 0));
        assert_eq!(floor_boundary(unicode, 3), 2);
        assert_eq!(ceil_boundary(unicode, 3), 5);
    }

    #[test]
    fn newline_normalization_and_clamping() {
        assert_eq!(normalize_newlines("a\r\nb\rc\n"), "a\nb\nc\n");
        assert_eq!(normalize_newlines("plain"), "plain");
        let text = "ab\ncd";
        assert_eq!(clamp_range(text, 1..3), 1..3);
        assert_eq!(clamp_range(text, 99..120), 5..5);
    }

    #[test]
    fn flat_row_index_skips_disabled_and_counts_expansion() {
        let circuit = circuit();
        let library = Library::empty();
        let mut disabled = TestCaseDraft::new("off", "A Y\n0 0\n");
        disabled.enabled = false;
        let cases = vec![
            TestCaseDraft::new("first", "A Y\n0 0\n1 1\n"),
            disabled,
            TestCaseDraft::new("second", "A Y\nX 0\n"),
        ];
        assert_eq!(
            flat_row_index_for(&circuit, &library, &cases, 0, 0),
            Some(0)
        );
        assert_eq!(
            flat_row_index_for(&circuit, &library, &cases, 0, 1),
            Some(1)
        );
        assert_eq!(flat_row_index_for(&circuit, &library, &cases, 0, 2), None);
        assert_eq!(flat_row_index_for(&circuit, &library, &cases, 1, 0), None);
        assert_eq!(
            flat_row_index_for(&circuit, &library, &cases, 2, 0),
            Some(2)
        );
        assert_eq!(
            flat_row_index_for(&circuit, &library, &cases, 2, 1),
            Some(3)
        );
        assert_eq!(flat_row_index_for(&circuit, &library, &cases, 2, 2), None);
        assert_eq!(flat_row_index_for(&circuit, &library, &cases, 9, 0), None);
    }
}
