//! Generic circuit argument dialog (EDIT-16 / EDIT-20).
//!
//! When a generic subcircuit (`<isGeneric>true</isGeneric>`) is placed, its
//! arguments are stored in the instance's `generic` attribute as HGS
//! declarations (`addr := 3; dataBits := 4;`). This dialog edits those
//! `key := value` pairs, validates them and emits
//! [`GenericDialogEvent::Apply`] with the trimmed pairs so the shell can
//! write the `generic` attribute back to the `.dig` file.
//!
//! Pure parsing/validation lives in [`GenericArgsState`] and the free
//! functions so it can be unit-tested without a GPUI context.

use digital_formats::CircuitData;
use digital_ui::widgets::{self, ButtonSize, ButtonVariant, ControlState, space};
use digital_ui::{Language, Theme, format_placeholders, t};
use gpui::{
    App, ClickEvent, Context, Div, Entity, EventEmitter, FocusHandle, Focusable, FontWeight,
    IntoElement, KeyDownEvent, ParentElement, Render, Stateful, Subscription, Window, div,
    prelude::*, px,
};

use crate::skin;
use crate::text_input::{TextInput, TextInputEvent};

/// Element attribute key holding the generic HGS code of an instance.
pub const GENERIC_KEY: &str = "generic";
/// Element name of the initialization code element inside a generic circuit.
pub const GENERIC_INIT_CODE_ELEMENT: &str = "GenericInitCode";

/// Overlay width as a multiple of `layout.palette_width`.
const GENERIC_WIDTH_SCALE: f32 = 1.25;
/// Overlay height in `layout.row` units.
const GENERIC_HEIGHT_ROWS: f32 = 18.0;
/// Maximum number of rows shown in the argument list before scrolling.
const LIST_MAX_ROWS: f32 = 7.0;

/// HGS keywords that cannot be used as argument names.
const RESERVED_KEYS: &[&str] = &[
    "if", "else", "for", "while", "func", "repeat", "until", "return", "export", "true", "false",
];

/// Parsed generic code: simple `key := value` declarations plus any complex
/// statements preserved verbatim.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GenericCode {
    pub args: Vec<(String, String)>,
    pub extra: Vec<String>,
}

impl GenericCode {
    /// Parses HGS generic code into declarations and extra statements.
    pub fn parse(code: &str) -> Self {
        let stripped = strip_line_comments(code);
        let mut args = Vec::new();
        let mut extra = Vec::new();
        for statement in split_statements(&stripped) {
            let trimmed = statement.trim();
            if trimmed.is_empty() {
                continue;
            }
            let body = trimmed
                .strip_prefix("export ")
                .map(str::trim_start)
                .unwrap_or(trimmed);
            match find_assignment(body) {
                Some((key, value)) if is_valid_arg_key(key.trim()) => {
                    args.push((key.trim().to_string(), value.trim().to_string()));
                }
                _ => extra.push(trimmed.to_string()),
            }
        }
        Self { args, extra }
    }

    /// Serializes back to HGS code.
    pub fn to_code(&self) -> String {
        let mut parts: Vec<String> = self
            .args
            .iter()
            .map(|(key, value)| format!("{} := {};", key.trim(), value.trim()))
            .collect();
        for statement in &self.extra {
            let trimmed = statement.trim();
            if trimmed.is_empty() {
                continue;
            }
            if trimmed.ends_with(';') {
                parts.push(trimmed.to_string());
            } else {
                parts.push(format!("{trimmed};"));
            }
        }
        parts.join("\n")
    }

    pub fn is_empty(&self) -> bool {
        self.args.is_empty() && self.extra.is_empty()
    }
}

/// Parses simple `key := value` declarations from generic code.
pub fn parse_generic_args(code: &str) -> Vec<(String, String)> {
    GenericCode::parse(code).args
}

/// Formats argument pairs as HGS declarations (`key := value;` per line).
pub fn format_generic_args(args: &[(String, String)]) -> String {
    args.iter()
        .map(|(key, value)| format!("{} := {};", key.trim(), value.trim()))
        .collect::<Vec<_>>()
        .join("\n")
}

/// True when `key` is a valid HGS identifier (`[A-Za-z_][A-Za-z0-9_]*`).
pub fn is_valid_arg_key(key: &str) -> bool {
    let mut chars = key.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    if !(first.is_ascii_alphabetic() || first == '_') {
        return false;
    }
    chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// True when `key` is an HGS keyword and cannot be used as an argument name.
pub fn is_reserved_arg_key(key: &str) -> bool {
    RESERVED_KEYS.contains(&key)
}

/// Returns the enabled `GenericInitCode` code of a generic circuit, if any.
pub fn generic_init_code(circuit: &CircuitData) -> Option<String> {
    for element in &circuit.elements {
        if element.element_name != GENERIC_INIT_CODE_ELEMENT {
            continue;
        }
        if !element.attributes.bool_or("enabled", true) {
            continue;
        }
        let code = element.attributes.string(GENERIC_KEY);
        if !code.trim().is_empty() {
            return Some(code);
        }
    }
    None
}

/// Default arguments declared by a generic circuit's `GenericInitCode`.
pub fn default_args_from_circuit(circuit: &CircuitData) -> Vec<(String, String)> {
    generic_init_code(circuit)
        .map(|code| parse_generic_args(&code))
        .unwrap_or_default()
}

/// Validation failure of a generic argument list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GenericArgError {
    EmptyKey(usize),
    InvalidKey(String),
    ReservedKey(String),
    DuplicateKey(String),
    EmptyValue(String),
    InvalidValue(String),
}

impl GenericArgError {
    /// Localized message shown inline in the dialog.
    pub fn message(&self, lang: Language) -> String {
        match self {
            Self::EmptyKey(index) => {
                format!("{} ({})", t(lang, "generic.empty_key"), index + 1)
            }
            Self::InvalidKey(key) => format_placeholders(t(lang, "generic.invalid_key"), &[key]),
            Self::ReservedKey(key) => format_placeholders(t(lang, "generic.reserved_key"), &[key]),
            Self::DuplicateKey(key) => {
                format_placeholders(t(lang, "generic.duplicate_key"), &[key])
            }
            Self::EmptyValue(key) => format_placeholders(t(lang, "generic.empty_value"), &[key]),
            Self::InvalidValue(key) => {
                format_placeholders(t(lang, "generic.invalid_value"), &[key])
            }
        }
    }
}

/// Validates and trims argument pairs.
pub fn validate_generic_args(
    args: &[(String, String)],
) -> Result<Vec<(String, String)>, GenericArgError> {
    let mut seen: Vec<String> = Vec::with_capacity(args.len());
    let mut out = Vec::with_capacity(args.len());
    for (index, (key, value)) in args.iter().enumerate() {
        let key = key.trim();
        if key.is_empty() {
            return Err(GenericArgError::EmptyKey(index));
        }
        if is_reserved_arg_key(key) {
            return Err(GenericArgError::ReservedKey(key.to_string()));
        }
        if !is_valid_arg_key(key) {
            return Err(GenericArgError::InvalidKey(key.to_string()));
        }
        if seen.iter().any(|existing| existing == key) {
            return Err(GenericArgError::DuplicateKey(key.to_string()));
        }
        seen.push(key.to_string());
        let value = value.trim();
        if value.is_empty() {
            return Err(GenericArgError::EmptyValue(key.to_string()));
        }
        if !is_valid_arg_value(value) {
            return Err(GenericArgError::InvalidValue(key.to_string()));
        }
        out.push((key.to_string(), value.to_string()));
    }
    Ok(out)
}

/// Checks that a value has balanced quotes/brackets and no top-level `;`.
pub fn is_valid_arg_value(value: &str) -> bool {
    let mut in_string = false;
    let mut escaped = false;
    let mut paren = 0i32;
    let mut bracket = 0i32;
    let mut brace = 0i32;
    for ch in value.chars() {
        if in_string {
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == '"' {
                in_string = false;
            }
            continue;
        }
        match ch {
            '"' => in_string = true,
            '(' => paren += 1,
            ')' => {
                paren -= 1;
                if paren < 0 {
                    return false;
                }
            }
            '[' => bracket += 1,
            ']' => {
                bracket -= 1;
                if bracket < 0 {
                    return false;
                }
            }
            '{' => brace += 1,
            '}' => {
                brace -= 1;
                if brace < 0 {
                    return false;
                }
            }
            ';' if paren == 0 && bracket == 0 && brace == 0 => return false,
            _ => {}
        }
    }
    !in_string && !escaped && paren == 0 && bracket == 0 && brace == 0
}

fn strip_line_comments(code: &str) -> String {
    let mut out = String::with_capacity(code.len());
    let mut chars = code.chars().peekable();
    let mut in_string = false;
    let mut escaped = false;
    while let Some(ch) = chars.next() {
        if in_string {
            out.push(ch);
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == '"' {
                in_string = false;
            }
            continue;
        }
        if ch == '"' {
            in_string = true;
            out.push(ch);
            continue;
        }
        if ch == '/' && chars.peek() == Some(&'/') {
            for next in chars.by_ref() {
                if next == '\n' {
                    out.push('\n');
                    break;
                }
            }
            continue;
        }
        out.push(ch);
    }
    out
}

fn split_statements(code: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut current = String::new();
    let mut in_string = false;
    let mut escaped = false;
    let mut depth = 0i32;
    for ch in code.chars() {
        if in_string {
            current.push(ch);
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == '"' {
                in_string = false;
            }
            continue;
        }
        match ch {
            '"' => {
                in_string = true;
                current.push(ch);
            }
            '(' | '[' | '{' => {
                depth += 1;
                current.push(ch);
            }
            ')' | ']' | '}' => {
                depth -= 1;
                current.push(ch);
            }
            ';' if depth <= 0 => {
                out.push(std::mem::take(&mut current));
            }
            _ => current.push(ch),
        }
    }
    if !current.trim().is_empty() {
        out.push(current);
    }
    out
}

fn find_assignment(statement: &str) -> Option<(&str, &str)> {
    let bytes = statement.as_bytes();
    let mut in_string = false;
    let mut escaped = false;
    let mut depth = 0i32;
    let mut index = 0usize;
    while index < bytes.len() {
        let b = bytes[index];
        if in_string {
            if escaped {
                escaped = false;
            } else if b == b'\\' {
                escaped = true;
            } else if b == b'"' {
                in_string = false;
            }
            index += 1;
            continue;
        }
        match b {
            b'"' => in_string = true,
            b'(' | b'[' | b'{' => depth += 1,
            b')' | b']' | b'}' => depth -= 1,
            b':' if depth == 0 && bytes.get(index + 1) == Some(&b'=') => {
                return Some((&statement[..index], &statement[index + 2..]));
            }
            b'=' if depth == 0 => {
                let prev = index.checked_sub(1).and_then(|i| bytes.get(i)).copied();
                let next = bytes.get(index + 1).copied();
                let is_compare = matches!(
                    prev,
                    Some(b'!') | Some(b'<') | Some(b'>') | Some(b'=') | Some(b':')
                ) || next == Some(b'=');
                if !is_compare {
                    return Some((&statement[..index], &statement[index + 1..]));
                }
            }
            _ => {}
        }
        index += 1;
    }
    None
}

fn next_arg_key(rows: &[(String, String)]) -> String {
    for index in 1..=usize::MAX {
        let candidate = format!("arg{index}");
        if !rows.iter().any(|(key, _)| key.trim() == candidate) {
            return candidate;
        }
    }
    "arg".to_string()
}

/// Pure argument editor state (rows + selection + preserved extra code).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GenericArgsState {
    pub rows: Vec<(String, String)>,
    pub selected: Option<usize>,
    pub extra: Vec<String>,
}

impl GenericArgsState {
    pub fn from_code(code: &str) -> Self {
        let parsed = GenericCode::parse(code);
        let selected = if parsed.args.is_empty() {
            None
        } else {
            Some(0)
        };
        Self {
            rows: parsed.args,
            selected,
            extra: parsed.extra,
        }
    }

    pub fn from_args(args: Vec<(String, String)>) -> Self {
        let selected = if args.is_empty() { None } else { Some(0) };
        Self {
            rows: args,
            selected,
            extra: Vec::new(),
        }
    }

    pub fn add_row(&mut self) -> usize {
        let key = next_arg_key(&self.rows);
        self.rows.push((key, String::new()));
        let index = self.rows.len() - 1;
        self.selected = Some(index);
        index
    }

    pub fn remove_selected(&mut self) -> bool {
        let Some(index) = self.selected else {
            return false;
        };
        if index >= self.rows.len() {
            self.selected = None;
            return false;
        }
        self.rows.remove(index);
        self.selected = if self.rows.is_empty() {
            None
        } else {
            Some(index.min(self.rows.len() - 1))
        };
        true
    }

    pub fn select(&mut self, index: Option<usize>) {
        self.selected = index.filter(|i| *i < self.rows.len());
    }

    pub fn set_key(&mut self, index: usize, key: &str) -> bool {
        let Some(row) = self.rows.get_mut(index) else {
            return false;
        };
        if row.0 == key {
            return false;
        }
        row.0 = key.to_string();
        true
    }

    pub fn set_value(&mut self, index: usize, value: &str) -> bool {
        let Some(row) = self.rows.get_mut(index) else {
            return false;
        };
        if row.1 == value {
            return false;
        }
        row.1 = value.to_string();
        true
    }

    pub fn move_selected(&mut self, up: bool) -> bool {
        let Some(index) = self.selected else {
            return false;
        };
        let target = if up {
            index.checked_sub(1)
        } else if index + 1 < self.rows.len() {
            Some(index + 1)
        } else {
            None
        };
        let Some(target) = target else {
            return false;
        };
        self.rows.swap(index, target);
        self.selected = Some(target);
        true
    }

    /// Trimmed `(key, value)` pairs.
    pub fn args(&self) -> Vec<(String, String)> {
        self.rows
            .iter()
            .map(|(key, value)| (key.trim().to_string(), value.trim().to_string()))
            .collect()
    }

    pub fn validate(&self) -> Result<Vec<(String, String)>, GenericArgError> {
        validate_generic_args(&self.rows)
    }

    /// Full `generic` attribute code (arguments plus preserved extra code).
    pub fn generic_code(&self) -> String {
        let mut code = format_generic_args(&self.rows);
        for statement in &self.extra {
            let trimmed = statement.trim();
            if trimmed.is_empty() {
                continue;
            }
            if !code.is_empty() {
                code.push('\n');
            }
            code.push_str(trimmed);
            if !trimmed.ends_with(';') {
                code.push(';');
            }
        }
        code
    }

    pub fn is_empty(&self) -> bool {
        self.rows.is_empty() && self.extra.is_empty()
    }
}

/// Events emitted by [`GenericDialog`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GenericDialogEvent {
    /// The dialog was cancelled or closed.
    Close,
    /// Validation passed; the trimmed `(key, value)` pairs to write back.
    Apply(Vec<(String, String)>),
}

/// Modal editor for generic subcircuit arguments.
pub struct GenericDialog {
    lang: Language,
    state: GenericArgsState,
    subtitle: String,
    key_input: Entity<TextInput>,
    value_input: Entity<TextInput>,
    error: Option<String>,
    focus_handle: FocusHandle,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<GenericDialogEvent> for GenericDialog {}

impl Focusable for GenericDialog {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl GenericDialog {
    pub fn new(lang: Language, cx: &mut Context<Self>) -> Self {
        let key_placeholder = t(lang, "generic.key_placeholder");
        let value_placeholder = t(lang, "generic.value_placeholder");
        let key_input = cx.new(|cx| TextInput::new(key_placeholder, cx));
        let value_input = cx.new(|cx| TextInput::new(value_placeholder, cx));
        let subscriptions = vec![
            cx.subscribe(
                &key_input,
                |this: &mut Self, _input, event: &TextInputEvent, cx| match event {
                    TextInputEvent::Changed(text) => this.on_key_changed(text.clone(), cx),
                    TextInputEvent::Submitted(_) => this.apply(cx),
                },
            ),
            cx.subscribe(
                &value_input,
                |this: &mut Self, _input, event: &TextInputEvent, cx| match event {
                    TextInputEvent::Changed(text) => this.on_value_changed(text.clone(), cx),
                    TextInputEvent::Submitted(_) => this.apply(cx),
                },
            ),
        ];
        Self {
            lang,
            state: GenericArgsState::default(),
            subtitle: String::new(),
            key_input,
            value_input,
            error: None,
            focus_handle: cx.focus_handle(),
            _subscriptions: subscriptions,
        }
    }

    /// Builds a dialog from existing `generic` code.
    pub fn from_code(code: &str, lang: Language, cx: &mut Context<Self>) -> Self {
        let mut dialog = Self::new(lang, cx);
        dialog.state = GenericArgsState::from_code(code);
        dialog.sync_inputs(cx);
        dialog
    }

    /// Builds a dialog for a generic child circuit. When `existing_code` is
    /// `Some`, it is parsed (even when empty); when it is `None` (a newly
    /// placed instance), the child's `GenericInitCode` defaults are used.
    pub fn from_circuit(
        child: &CircuitData,
        existing_code: Option<&str>,
        lang: Language,
        cx: &mut Context<Self>,
    ) -> Self {
        match existing_code {
            Some(code) => Self::from_code(code, lang, cx),
            None => {
                let mut dialog = Self::new(lang, cx);
                dialog.state = GenericArgsState::from_args(default_args_from_circuit(child));
                dialog.sync_inputs(cx);
                dialog
            }
        }
    }

    pub fn set_language(&mut self, lang: Language, cx: &mut Context<Self>) {
        self.lang = lang;
        let key_placeholder = t(lang, "generic.key_placeholder");
        let value_placeholder = t(lang, "generic.value_placeholder");
        self.key_input
            .update(cx, |input, cx| input.set_placeholder(key_placeholder, cx));
        self.value_input
            .update(cx, |input, cx| input.set_placeholder(value_placeholder, cx));
        cx.notify();
    }

    pub fn set_subtitle(&mut self, subtitle: impl Into<String>, cx: &mut Context<Self>) {
        self.subtitle = subtitle.into();
        cx.notify();
    }

    pub fn state(&self) -> &GenericArgsState {
        &self.state
    }

    pub fn rows(&self) -> &[(String, String)] {
        &self.state.rows
    }

    pub fn selected(&self) -> Option<usize> {
        self.state.selected
    }

    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    pub fn args(&self) -> Vec<(String, String)> {
        self.state.args()
    }

    pub fn generic_code(&self) -> String {
        self.state.generic_code()
    }

    pub fn set_args(&mut self, args: Vec<(String, String)>, cx: &mut Context<Self>) {
        self.state = GenericArgsState::from_args(args);
        self.error = None;
        self.sync_inputs(cx);
        cx.notify();
    }

    fn sync_inputs(&mut self, cx: &mut Context<Self>) {
        let (key, value) = self
            .state
            .selected
            .and_then(|index| self.state.rows.get(index))
            .cloned()
            .unwrap_or_default();
        self.key_input
            .update(cx, |input, cx| input.set_value(&key, cx));
        self.value_input
            .update(cx, |input, cx| input.set_value(&value, cx));
    }

    fn on_key_changed(&mut self, text: String, cx: &mut Context<Self>) {
        self.error = None;
        if let Some(index) = self.state.selected {
            self.state.set_key(index, &text);
        } else if !text.is_empty() {
            let index = self.state.add_row();
            self.state.set_key(index, &text);
            self.sync_inputs(cx);
        }
        cx.notify();
    }

    fn on_value_changed(&mut self, text: String, cx: &mut Context<Self>) {
        self.error = None;
        if let Some(index) = self.state.selected {
            self.state.set_value(index, &text);
        } else if !text.is_empty() {
            let index = self.state.add_row();
            self.state.set_value(index, &text);
            self.sync_inputs(cx);
        }
        cx.notify();
    }

    pub fn select_row(&mut self, index: Option<usize>, cx: &mut Context<Self>) {
        self.state.select(index);
        self.error = None;
        self.sync_inputs(cx);
        cx.notify();
    }

    pub fn add_row(&mut self, cx: &mut Context<Self>) {
        self.state.add_row();
        self.error = None;
        self.sync_inputs(cx);
        cx.notify();
    }

    pub fn remove_selected(&mut self, cx: &mut Context<Self>) -> bool {
        let removed = self.state.remove_selected();
        self.error = None;
        self.sync_inputs(cx);
        cx.notify();
        removed
    }

    pub fn move_selected(&mut self, up: bool, cx: &mut Context<Self>) -> bool {
        let moved = self.state.move_selected(up);
        self.error = None;
        self.sync_inputs(cx);
        cx.notify();
        moved
    }

    pub fn apply(&mut self, cx: &mut Context<Self>) {
        match self.state.validate() {
            Ok(pairs) => {
                self.error = None;
                cx.emit(GenericDialogEvent::Apply(pairs));
            }
            Err(error) => {
                self.error = Some(error.message(self.lang));
            }
        }
        cx.notify();
    }

    pub fn close(&mut self, cx: &mut Context<Self>) {
        cx.emit(GenericDialogEvent::Close);
    }

    pub fn focus_key_input(&self, window: &mut Window, cx: &mut Context<Self>) {
        let handle = self.key_input.read(cx).focus_handle(cx);
        window.focus(&handle, cx);
    }

    fn on_key_down(&mut self, ev: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let ks = &ev.keystroke;
        let key = ks.key.as_str();
        let ctrl = ks.modifiers.control || ks.modifiers.platform;
        if key == "escape" {
            cx.stop_propagation();
            self.close(cx);
            return;
        }
        if (key == "enter" || key == "return") && ctrl {
            cx.stop_propagation();
            self.apply(cx);
            return;
        }
        let input_focused = self.key_input.read(cx).is_focused(window)
            || self.value_input.read(cx).is_focused(window);
        if input_focused {
            return;
        }
        match key {
            "up" | "down" => {
                cx.stop_propagation();
                let len = self.state.rows.len();
                if len > 0 {
                    let next = match self.state.selected {
                        Some(index) if key == "up" => index.saturating_sub(1),
                        Some(index) => (index + 1).min(len - 1),
                        None => 0,
                    };
                    self.select_row(Some(next), cx);
                }
            }
            "delete" | "backspace" => {
                cx.stop_propagation();
                self.remove_selected(cx);
            }
            "enter" | "return" => {
                cx.stop_propagation();
                self.focus_key_input(window, cx);
            }
            _ => {}
        }
    }

    fn render_header(&self, theme: &Theme, cx: &mut Context<Self>) -> Div {
        let tokens = &theme.tokens;
        let lang = self.lang;
        let close = widgets::button(
            theme,
            "generic-close",
            t(lang, "view.close"),
            ButtonVariant::Ghost,
            ButtonSize::Sm,
            ControlState::new(),
            None,
        )
        .on_click(cx.listener(|this, _: &ClickEvent, _window, cx| this.close(cx)));
        let subtitle = if self.subtitle.is_empty() {
            t(lang, "generic.subtitle").to_string()
        } else {
            self.subtitle.clone()
        };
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
                    .flex_col()
                    .min_w(px(0.))
                    .child(
                        div()
                            .text_size(px(theme.sizes.sm))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(tokens.ink)
                            .whitespace_nowrap()
                            .child(t(lang, "generic.title")),
                    )
                    .child(
                        div()
                            .text_size(px(theme.sizes.xs))
                            .text_color(tokens.ink3)
                            .truncate()
                            .child(subtitle),
                    ),
            )
            .child(close)
    }

    fn render_list(&self, theme: &Theme, cx: &mut Context<Self>) -> Stateful<Div> {
        let tokens = &theme.tokens;
        let lang = self.lang;
        let mut list = div()
            .id("generic-list")
            .flex()
            .flex_col()
            .gap(px(space::S0))
            .max_h(px(theme.layout.row * LIST_MAX_ROWS))
            .overflow_y_scroll();
        if self.state.rows.is_empty() {
            list = list.child(
                div()
                    .px(px(space::S2))
                    .py(px(space::S3))
                    .text_size(px(theme.sizes.xs))
                    .text_color(tokens.ink3)
                    .child(t(lang, "generic.no_args")),
            );
        }
        for (index, (key, value)) in self.state.rows.iter().enumerate() {
            let selected = self.state.selected == Some(index);
            let text = format!("{key} := {value}");
            let row = div()
                .id(("generic-row", index))
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .gap(px(space::S2))
                .min_h(px(theme.layout.row))
                .px(px(space::S2))
                .rounded(px(theme.radii.sm))
                .bg(if selected {
                    tokens.selection
                } else {
                    skin::alpha(tokens.raised, 0.0)
                })
                .cursor_pointer()
                .hover(|style| {
                    style.bg(if selected {
                        skin::mix(tokens.selection, tokens.glass_rim, 0.35)
                    } else {
                        tokens.hover
                    })
                })
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                    this.select_row(Some(index), cx);
                    window.focus(&this.focus_handle, cx);
                }))
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.))
                        .font_family(theme.fonts.mono.clone())
                        .text_size(px(theme.sizes.xs))
                        .text_color(if selected { tokens.accent } else { tokens.ink })
                        .truncate()
                        .child(text),
                );
            list = list.child(row);
        }
        list
    }

    fn render_editor(&self, theme: &Theme, cx: &mut Context<Self>) -> Div {
        let tokens = &theme.tokens;
        let lang = self.lang;
        let has_selection = self.state.selected.is_some();
        let add = widgets::button(
            theme,
            "generic-add",
            t(lang, "generic.add"),
            ButtonVariant::Secondary,
            ButtonSize::Sm,
            ControlState::new(),
            None,
        )
        .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
            this.add_row(cx);
            this.focus_key_input(window, cx);
        }));
        let remove = widgets::button(
            theme,
            "generic-remove",
            t(lang, "view.remove"),
            ButtonVariant::Ghost,
            ButtonSize::Sm,
            ControlState::new().with_disabled(!has_selection),
            None,
        );
        let remove = if has_selection {
            remove.on_click(cx.listener(|this, _: &ClickEvent, _window, cx| {
                this.remove_selected(cx);
            }))
        } else {
            remove
        };
        let up = widgets::button(
            theme,
            "generic-up",
            t(lang, "generic.move_up"),
            ButtonVariant::Ghost,
            ButtonSize::Sm,
            ControlState::new().with_disabled(!has_selection),
            None,
        );
        let up = if has_selection {
            up.on_click(cx.listener(|this, _: &ClickEvent, _window, cx| {
                this.move_selected(true, cx);
            }))
        } else {
            up
        };
        let down = widgets::button(
            theme,
            "generic-down",
            t(lang, "generic.move_down"),
            ButtonVariant::Ghost,
            ButtonSize::Sm,
            ControlState::new().with_disabled(!has_selection),
            None,
        );
        let down = if has_selection {
            down.on_click(cx.listener(|this, _: &ClickEvent, _window, cx| {
                this.move_selected(false, cx);
            }))
        } else {
            down
        };

        let mut panel = div().flex().flex_col().gap(px(space::S2));
        panel = panel.child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(space::S1))
                .child(add)
                .child(remove)
                .child(up)
                .child(down),
        );
        panel = panel.child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(space::S2))
                .child(
                    div()
                        .w(px(theme.layout.row * 2.5))
                        .flex_shrink_0()
                        .child(widgets::field_label(theme, t(lang, "generic.key"))),
                )
                .child(div().flex_1().min_w(px(0.)).child(self.key_input.clone())),
        );
        panel = panel.child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(space::S2))
                .child(
                    div()
                        .w(px(theme.layout.row * 2.5))
                        .flex_shrink_0()
                        .child(widgets::field_label(theme, t(lang, "generic.value"))),
                )
                .child(div().flex_1().min_w(px(0.)).child(self.value_input.clone())),
        );
        panel = panel.child(
            div()
                .text_size(px(theme.sizes.xs))
                .text_color(tokens.ink3)
                .child(t(lang, "generic.hint")),
        );
        if let Some(error) = &self.error {
            panel = panel.child(widgets::field_error(theme, error.clone()));
        }
        panel
    }

    fn render_preview(&self, theme: &Theme) -> Div {
        let tokens = &theme.tokens;
        let lang = self.lang;
        let code = self.state.generic_code();
        let is_empty = code.is_empty();
        let body = if is_empty {
            t(lang, "view.empty").to_string()
        } else {
            code
        };
        div()
            .flex()
            .flex_col()
            .gap(px(space::S1))
            .child(
                div()
                    .text_size(px(theme.sizes.xs))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(tokens.ink3)
                    .child(t(lang, "generic.code_preview")),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(space::S0))
                    .px(px(space::S3))
                    .py(px(space::S2))
                    .rounded(px(theme.radii.sm))
                    .border_1()
                    .border_color(tokens.line)
                    .bg(tokens.raised)
                    .font_family(theme.fonts.mono.clone())
                    .text_size(px(theme.sizes.xs))
                    .text_color(if is_empty { tokens.ink3 } else { tokens.ink })
                    .child(body),
            )
    }
}

impl Render for GenericDialog {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = Theme::of(cx).clone();
        let (overlay_w, overlay_h) = skin::fit_overlay_size(
            window,
            theme.layout.palette_width * GENERIC_WIDTH_SCALE,
            theme.layout.row * GENERIC_HEIGHT_ROWS,
        );
        let tokens = &theme.tokens;
        let lang = self.lang;
        let count = format_placeholders(
            t(lang, "generic.count"),
            &[&self.state.rows.len().to_string()],
        );
        let cancel = widgets::button(
            &theme,
            "generic-cancel",
            t(lang, "view.cancel"),
            ButtonVariant::Secondary,
            ButtonSize::Sm,
            ControlState::new(),
            None,
        )
        .on_click(cx.listener(|this, _: &ClickEvent, _window, cx| this.close(cx)));
        let apply = widgets::button(
            &theme,
            "generic-apply",
            t(lang, "view.apply"),
            ButtonVariant::Primary,
            ButtonSize::Sm,
            ControlState::new(),
            None,
        )
        .on_click(cx.listener(|this, _: &ClickEvent, _window, cx| this.apply(cx)));
        skin::glass_overlay(&theme)
            .flex()
            .flex_col()
            .w(px(overlay_w))
            .h(px(overlay_h))
            .overflow_hidden()
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(Self::on_key_down))
            .child(self.render_header(&theme, cx))
            .child(
                div()
                    .id("generic-body")
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h(px(0.))
                    .gap(px(space::S3))
                    .p(px(space::S3))
                    .overflow_y_scroll()
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .text_size(px(theme.sizes.xs))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(tokens.ink3)
                                    .child(t(lang, "generic.args")),
                            )
                            .child(
                                div()
                                    .font_family(theme.fonts.mono.clone())
                                    .text_size(px(theme.sizes.xs))
                                    .text_color(tokens.ink3)
                                    .child(count),
                            ),
                    )
                    .child(self.render_list(&theme, cx))
                    .child(div().h(px(widgets::HAIRLINE)).bg(tokens.line))
                    .child(self.render_editor(&theme, cx))
                    .child(self.render_preview(&theme)),
            )
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_end()
                    .gap(px(space::S2))
                    .h(px(theme.layout.toolbar))
                    .px(px(space::S3))
                    .bg(tokens.surface)
                    .border_t_1()
                    .border_color(tokens.line)
                    .child(cancel)
                    .child(apply),
            )
    }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use digital_formats::DigFile;

    #[test]
    fn parses_simple_assignments_and_preserves_extra_code() {
        let code = "addr := 3;\ndataBits := 4;\ndirection := \"left\";";
        let parsed = GenericCode::parse(code);
        assert_eq!(
            parsed.args,
            vec![
                ("addr".to_string(), "3".to_string()),
                ("dataBits".to_string(), "4".to_string()),
                ("direction".to_string(), "\"left\"".to_string()),
            ]
        );
        assert!(parsed.extra.is_empty());
        assert_eq!(parsed.to_code(), code);

        let complex = "addr := 3; if (args.x) { y := 1; }";
        let parsed = GenericCode::parse(complex);
        assert_eq!(parsed.args, vec![("addr".to_string(), "3".to_string())]);
        assert_eq!(parsed.extra, vec!["if (args.x) { y := 1; }".to_string()]);
        assert_eq!(parsed.to_code(), "addr := 3;\nif (args.x) { y := 1; };");
    }

    #[test]
    fn parses_equals_and_export_and_comments() {
        let code = "// comment\naddr = 3; // trailing\nexport dataBits := 4;";
        let parsed = GenericCode::parse(code);
        assert_eq!(
            parsed.args,
            vec![
                ("addr".to_string(), "3".to_string()),
                ("dataBits".to_string(), "4".to_string()),
            ]
        );
        assert!(parsed.extra.is_empty());
    }

    #[test]
    fn parses_expressions_with_nested_semicolons_and_strings() {
        let code = "expr := bitsNeededFor(args.dataBits-1); label := \"a;b\";";
        let parsed = GenericCode::parse(code);
        assert_eq!(
            parsed.args,
            vec![
                (
                    "expr".to_string(),
                    "bitsNeededFor(args.dataBits-1)".to_string()
                ),
                ("label".to_string(), "\"a;b\"".to_string()),
            ]
        );
        assert!(parsed.extra.is_empty());
    }

    #[test]
    fn format_generic_args_roundtrips() {
        let args = vec![
            ("addr".to_string(), "3".to_string()),
            ("direction".to_string(), "\"left\"".to_string()),
        ];
        let code = format_generic_args(&args);
        assert_eq!(code, "addr := 3;\ndirection := \"left\";");
        assert_eq!(parse_generic_args(&code), args);
        assert_eq!(format_generic_args(&[]), "");
    }

    #[test]
    fn validates_keys_and_values() {
        assert!(is_valid_arg_key("addr"));
        assert!(is_valid_arg_key("_x1"));
        assert!(!is_valid_arg_key(""));
        assert!(!is_valid_arg_key("1abc"));
        assert!(!is_valid_arg_key("a-b"));
        assert!(is_reserved_arg_key("if"));
        assert!(!is_reserved_arg_key("addr"));

        assert!(is_valid_arg_value("3"));
        assert!(is_valid_arg_value("\"left\""));
        assert!(is_valid_arg_value("bitsNeededFor(args.dataBits-1)"));
        assert!(!is_valid_arg_value("a;b"));
        assert!(!is_valid_arg_value("\"unterminated"));
        assert!(!is_valid_arg_value("(1 + 2"));
        assert!(!is_valid_arg_value("1 + 2)"));

        let ok = validate_generic_args(&[
            (" addr ".to_string(), " 3 ".to_string()),
            ("mode".to_string(), "\"left\"".to_string()),
        ])
        .unwrap();
        assert_eq!(
            ok,
            vec![
                ("addr".to_string(), "3".to_string()),
                ("mode".to_string(), "\"left\"".to_string()),
            ]
        );
        assert_eq!(
            validate_generic_args(&[("".to_string(), "3".to_string())]),
            Err(GenericArgError::EmptyKey(0))
        );
        assert_eq!(
            validate_generic_args(&[("if".to_string(), "3".to_string())]),
            Err(GenericArgError::ReservedKey("if".to_string()))
        );
        assert_eq!(
            validate_generic_args(&[("1bad".to_string(), "3".to_string())]),
            Err(GenericArgError::InvalidKey("1bad".to_string()))
        );
        assert_eq!(
            validate_generic_args(&[
                ("a".to_string(), "1".to_string()),
                ("a".to_string(), "2".to_string())
            ]),
            Err(GenericArgError::DuplicateKey("a".to_string()))
        );
        assert_eq!(
            validate_generic_args(&[("a".to_string(), "  ".to_string())]),
            Err(GenericArgError::EmptyValue("a".to_string()))
        );
        assert_eq!(
            validate_generic_args(&[("a".to_string(), "1;2".to_string())]),
            Err(GenericArgError::InvalidValue("a".to_string()))
        );
    }

    #[test]
    fn error_messages_are_localized_and_include_details() {
        let en = Language::En;
        let zh = Language::Zh;
        let message = GenericArgError::DuplicateKey("addr".to_string()).message(en);
        assert!(!message.is_empty());
        if t(en, "generic.duplicate_key").contains("{0}") {
            assert!(message.contains("addr"));
        }
        let message = GenericArgError::EmptyKey(1).message(en);
        assert!(!message.is_empty());
        if t(en, "generic.empty_key").contains("{0}") {
            assert!(message.contains('2'));
        }
        let message = GenericArgError::InvalidValue("x".to_string()).message(zh);
        assert!(!message.is_empty());
        if t(zh, "generic.invalid_value").contains("{0}") {
            assert!(message.contains('x'));
        }
        assert_eq!(
            format_placeholders("duplicate {0}", &["addr"]),
            "duplicate addr"
        );
    }

    #[test]
    fn state_adds_removes_and_moves_rows() {
        let mut state = GenericArgsState::from_args(vec![
            ("a".to_string(), "1".to_string()),
            ("b".to_string(), "2".to_string()),
        ]);
        assert_eq!(state.selected, Some(0));
        let index = state.add_row();
        assert_eq!(index, 2);
        assert_eq!(state.rows[2].0, "arg1");
        assert_eq!(state.selected, Some(2));
        assert!(state.set_key(2, "c"));
        assert!(state.set_value(2, "3"));
        assert_eq!(state.args()[2], ("c".to_string(), "3".to_string()));

        assert!(state.move_selected(true));
        assert_eq!(state.selected, Some(1));
        assert_eq!(state.rows[1].0, "c");
        assert!(state.move_selected(false));
        assert_eq!(state.selected, Some(2));
        assert!(!state.move_selected(false));

        assert!(state.remove_selected());
        assert_eq!(state.rows.len(), 2);
        assert_eq!(state.selected, Some(1));
        state.select(Some(99));
        assert_eq!(state.selected, None);
        assert!(!state.remove_selected());
    }

    #[test]
    fn state_from_code_keeps_extra_statements_in_generic_code() {
        let state = GenericArgsState::from_code("addr := 3; if (x) { y := 1; }");
        assert_eq!(state.rows, vec![("addr".to_string(), "3".to_string())]);
        assert_eq!(state.extra.len(), 1);
        assert_eq!(state.generic_code(), "addr := 3;\nif (x) { y := 1; };");
        assert_eq!(state.validate().unwrap(), state.args());
    }

    #[test]
    fn defaults_come_from_generic_init_code() {
        let xml = r#"<?xml version="1.0" encoding="utf-8"?>
<circuit>
  <version>1</version>
  <attributes>
    <entry><string>isGeneric</string><boolean>true</boolean></entry>
  </attributes>
  <visualElements>
    <visualElement>
      <elementName>GenericInitCode</elementName>
      <elementAttributes>
        <entry><string>generic</string><string>addr:=2;
dataBits := 8;</string></entry>
      </elementAttributes>
      <pos x="0" y="0"/>
    </visualElement>
  </visualElements>
  <wires/>
</circuit>"#;
        let file = DigFile::parse(xml, None).unwrap();
        let circuit = file.circuit();
        assert_eq!(
            generic_init_code(&circuit).as_deref(),
            Some("addr:=2;\ndataBits := 8;")
        );
        assert_eq!(
            default_args_from_circuit(&circuit),
            vec![
                ("addr".to_string(), "2".to_string()),
                ("dataBits".to_string(), "8".to_string()),
            ]
        );
    }

    #[test]
    fn disabled_init_code_is_ignored() {
        let xml = r#"<?xml version="1.0" encoding="utf-8"?>
<circuit>
  <version>1</version>
  <attributes/>
  <visualElements>
    <visualElement>
      <elementName>GenericInitCode</elementName>
      <elementAttributes>
        <entry><string>enabled</string><boolean>false</boolean></entry>
        <entry><string>generic</string><string>addr:=2;</string></entry>
      </elementAttributes>
      <pos x="0" y="0"/>
    </visualElement>
  </visualElements>
  <wires/>
</circuit>"#;
        let file = DigFile::parse(xml, None).unwrap();
        assert_eq!(generic_init_code(&file.circuit()), None);
        assert!(default_args_from_circuit(&file.circuit()).is_empty());
    }

    #[test]
    fn state_generic_code_roundtrips_through_parser() {
        let state = GenericArgsState::from_args(vec![
            ("addr".to_string(), "3".to_string()),
            ("mode".to_string(), "\"left\"".to_string()),
        ]);
        let code = state.generic_code();
        assert_eq!(code, "addr := 3;\nmode := \"left\";");
        let reparsed = GenericArgsState::from_code(&code);
        assert_eq!(reparsed.rows, state.rows);
        assert!(reparsed.extra.is_empty());
    }

    #[test]
    fn generic_args_write_back_to_dig_element_attribute() {
        use crate::document::SchematicDocument;
        use digital_core::attrs::AttrValue;
        let xml = r#"<?xml version="1.0" encoding="utf-8"?>
<circuit>
  <version>1</version>
  <attributes/>
  <visualElements>
    <visualElement>
      <elementName>TestIO.dig</elementName>
      <elementAttributes>
        <entry><string>Label</string><string>Reg3</string></entry>
      </elementAttributes>
      <pos x="0" y="0"/>
    </visualElement>
  </visualElements>
  <wires/>
</circuit>"#;
        let mut doc = SchematicDocument::from_xml(xml).unwrap();
        let state = GenericArgsState::from_args(vec![
            ("addr".to_string(), "3".to_string()),
            ("mode".to_string(), "\"left\"".to_string()),
        ]);
        let code = state.generic_code();
        doc.set_element_attribute(0, GENERIC_KEY, AttrValue::Text(code.clone()))
            .unwrap();
        let saved = doc.to_xml();
        assert!(saved.contains("<string>generic</string>"));
        assert!(saved.contains("<string>addr := 3;"));
        let reopened = DigFile::parse(&saved, None).unwrap();
        let circuit = reopened.circuit();
        let stored = circuit.elements[0].attributes.string(GENERIC_KEY);
        assert_eq!(stored, code);
        assert_eq!(parse_generic_args(&stored), state.args());
    }
}
