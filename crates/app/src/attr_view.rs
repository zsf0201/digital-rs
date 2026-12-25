//! Attribute dialog view controller (EDIT-09).
//!
//! Wraps the stateless [`digital_ui::views::attribute_dialog`] renderer with
//! editable state, keyboard text/number entry, file browsing and validation.

use std::rc::Rc;

use digital_ui::views::attribute_dialog::{
    self, AttributeDialogHandlers, AttributeDialogLabels, AttributeDialogProps, AttributeField,
    AttributeKind, AttributeValue, DialogAction, DialogActionKind, FieldAction, FieldActionKind,
    FieldChanged, FieldFocused, FieldReset, clamp_integer, format_value, next_choice,
    validate_fields, validation_message,
};
use digital_ui::{Language, Theme, t};
use gpui::{
    App, Context, EventEmitter, FocusHandle, Focusable, IntoElement, KeyDownEvent, MouseButton,
    MouseDownEvent, ParentElement, Render, Window, div, prelude::*,
};

/// Events emitted by [`AttrView`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AttrViewEvent {
    /// The dialog was cancelled or closed.
    Close,
    /// Validation passed; the formatted `(key, value)` pairs to write back.
    Apply(Vec<(String, String)>),
    /// The user asked to edit a data block (`field index`, current hex string).
    EditData(usize, String),
    /// Localized message for the shell toast.
    Toast(String),
}

/// Modal attribute editor backed by the shared attribute dialog view.
pub struct AttrView {
    title: String,
    subtitle: Option<String>,
    fields: Vec<AttributeField>,
    selected: Option<usize>,
    focused: Option<usize>,
    edit_buffer: Option<String>,
    lang: Language,
    focus_handle: FocusHandle,
}

impl EventEmitter<AttrViewEvent> for AttrView {}

impl Focusable for AttrView {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl AttrView {
    pub fn new(
        title: String,
        subtitle: Option<String>,
        fields: Vec<AttributeField>,
        lang: Language,
        cx: &mut Context<Self>,
    ) -> Self {
        Self {
            title,
            subtitle,
            fields,
            selected: None,
            focused: None,
            edit_buffer: None,
            lang,
            focus_handle: cx.focus_handle(),
        }
    }

    pub fn set_language(&mut self, lang: Language, cx: &mut Context<Self>) {
        self.lang = lang;
        cx.notify();
    }

    pub fn fields(&self) -> &[AttributeField] {
        &self.fields
    }

    /// Currently focused field index.
    pub fn focused(&self) -> Option<usize> {
        self.focused
    }

    /// Currently selected field index.
    pub fn selected(&self) -> Option<usize> {
        self.selected
    }

    /// Formats every field as `(key, value)` for writing back to the element.
    pub fn values(&self) -> Vec<(String, String)> {
        values_of(&self.fields)
    }

    pub fn set_fields(&mut self, fields: Vec<AttributeField>, cx: &mut Context<Self>) {
        self.fields = fields;
        let len = self.fields.len();
        self.selected = self.selected.filter(|index| *index < len);
        self.focused = self.focused.filter(|index| *index < len);
        self.edit_buffer = None;
        cx.notify();
    }

    fn labels(&self) -> AttributeDialogLabels {
        let lang = self.lang;
        let invalid = t(lang, "attr.invalid").to_owned();
        let mut labels = AttributeDialogLabels::from_lang(lang);
        labels.title = t(lang, "attr.title").to_owned();
        labels.subtitle = t(lang, "attr.subtitle").to_owned();
        labels.ok = t(lang, "attr.ok").to_owned();
        labels.cancel = t(lang, "attr.cancel").to_owned();
        labels.reset = t(lang, "attr.reset").to_owned();
        labels.reset_all = t(lang, "attr.reset_all").to_owned();
        labels.empty = t(lang, "palette.empty").to_owned();
        labels.browse = t(lang, "attr.browse").to_owned();
        labels.edit = t(lang, "attr.edit_data").to_owned();
        labels.error_required = invalid.clone();
        labels.error_range = invalid.clone();
        labels.error_choice = invalid.clone();
        labels.error_bitwidth = invalid.clone();
        labels.error_color = invalid.clone();
        labels.error_multiselect = invalid.clone();
        labels.error_type = invalid;
        labels
    }

    fn validate_for_apply(&self) -> Result<Vec<(String, String)>, (usize, String)> {
        validate_for_apply(&self.fields, &self.labels())
    }

    fn focus_field_inner(&mut self, index: Option<usize>) -> bool {
        focus_field(
            &self.fields,
            &mut self.focused,
            &mut self.selected,
            &mut self.edit_buffer,
            index,
        )
    }

    fn step_focus(&mut self, forward: bool) -> bool {
        let next = next_focusable(&self.fields, self.focused, forward);
        self.focus_field_inner(next)
    }

    fn apply_change(&mut self, index: usize, value: AttributeValue) -> bool {
        let Some(field) = self.fields.get_mut(index) else {
            return false;
        };
        let accepted = apply_field_change(field, value);
        if accepted {
            self.edit_buffer = None;
        }
        accepted
    }

    fn reset_field(&mut self, index: usize) -> bool {
        let Some(field) = self.fields.get_mut(index) else {
            return false;
        };
        let reset = reset_field_value(field);
        if reset {
            self.edit_buffer = None;
        }
        reset
    }

    fn reset_all(&mut self) -> usize {
        self.edit_buffer = None;
        reset_all_fields(&mut self.fields)
    }

    fn data_hex(&self, index: usize) -> String {
        match self.fields.get(index).map(|field| &field.value) {
            Some(AttributeValue::Data(bytes)) => bytes_to_hex(bytes),
            Some(value) => format_value(value),
            None => String::new(),
        }
    }

    fn handle_dialog_action(&mut self, action: DialogActionKind, cx: &mut Context<Self>) {
        match action {
            DialogActionKind::Ok => match self.validate_for_apply() {
                Ok(values) => cx.emit(AttrViewEvent::Apply(values)),
                Err((index, message)) => {
                    self.selected = Some(index);
                    self.focused = Some(index);
                    self.edit_buffer = None;
                    cx.emit(AttrViewEvent::Toast(message));
                }
            },
            DialogActionKind::Cancel => cx.emit(AttrViewEvent::Close),
            DialogActionKind::ResetAll => {
                self.reset_all();
            }
        }
        cx.notify();
    }

    fn on_key_down(&mut self, ev: &KeyDownEvent, _window: &mut Window, cx: &mut Context<Self>) {
        let ks = &ev.keystroke;
        let key = ks.key.as_str();
        let ctrl = ks.modifiers.control || ks.modifiers.platform;
        let alt = ks.modifiers.alt;
        if key == "escape" {
            cx.stop_propagation();
            cx.emit(AttrViewEvent::Close);
            return;
        }
        if key == "enter" || key == "return" {
            cx.stop_propagation();
            self.handle_dialog_action(DialogActionKind::Ok, cx);
            return;
        }
        if key == "tab" {
            let forward = !ks.modifiers.shift;
            self.step_focus(forward);
            cx.stop_propagation();
            cx.notify();
            return;
        }
        if ctrl || alt {
            return;
        }
        let Some(index) = self.focused else {
            let moved = match key {
                "down" => self.step_focus(true),
                "up" => self.step_focus(false),
                _ => false,
            };
            if moved {
                cx.stop_propagation();
                cx.notify();
            }
            return;
        };
        let Some(field) = self.fields.get_mut(index) else {
            return;
        };
        let key_char = ks.key_char.as_deref();
        if edit_field_key(field, &mut self.edit_buffer, key, key_char) {
            cx.stop_propagation();
            cx.notify();
            return;
        }
        if (key == "down" || key == "up") && self.step_focus(key == "down") {
            cx.stop_propagation();
            cx.notify();
        }
    }
}

impl Render for AttrView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = Theme::of(cx).clone();
        let props = AttributeDialogProps {
            id: "attr-view".to_owned(),
            title: self.title.clone(),
            subtitle: self.subtitle.clone(),
            fields: self.fields.clone(),
            selected: self.selected,
            focused: self.focused,
            labels: self.labels(),
            width: None,
        };
        let this = cx.entity();
        let this_changed = this.clone();
        let this_focused = this.clone();
        let this_action = this.clone();
        let this_reset = this.clone();
        let this_dialog = this;
        let handlers = AttributeDialogHandlers {
            on_field_changed: Some(Rc::new(move |ev: &FieldChanged, _window, cx| {
                let index = ev.index;
                let value = ev.value.clone();
                this_changed.update(cx, |view, cx| {
                    if view.apply_change(index, value) {
                        cx.notify();
                    }
                });
            })),
            on_field_focused: Some(Rc::new(move |ev: &FieldFocused, window, cx| {
                let index = ev.index;
                this_focused.update(cx, |view, cx| {
                    view.focus_field_inner(Some(index));
                    window.focus(&view.focus_handle, cx);
                    cx.notify();
                });
            })),
            on_field_action: Some(Rc::new(move |ev: &FieldAction, _window, cx| {
                let index = ev.index;
                match ev.action {
                    FieldActionKind::Browse => {
                        let info = this_action.read_with(cx, |view, _| {
                            let field = view.fields.get(index)?;
                            let AttributeKind::File { filter } = &field.kind else {
                                return None;
                            };
                            Some((field.label.clone(), filter.clone(), view.lang))
                        });
                        let Some((label, filter, lang)) = info else {
                            return;
                        };
                        let extensions = file_filter_extensions(&filter);
                        let filter_name = if label.trim().is_empty() {
                            t(lang, "attr.browse").to_owned()
                        } else {
                            label
                        };
                        let mut dialog = rfd::FileDialog::new();
                        dialog = if extensions.is_empty() {
                            dialog.add_filter(filter_name, &["*"])
                        } else {
                            let refs: Vec<&str> = extensions.iter().map(String::as_str).collect();
                            dialog.add_filter(filter_name, &refs)
                        };
                        if let Some(path) = dialog.pick_file() {
                            let text = path.to_string_lossy().into_owned();
                            this_action.update(cx, |view, cx| {
                                if let Some(field) = view.fields.get_mut(index) {
                                    field.value = AttributeValue::File(text);
                                    view.edit_buffer = None;
                                }
                                cx.notify();
                            });
                        }
                    }
                    FieldActionKind::EditData => {
                        let hex = this_action.read_with(cx, |view, _| view.data_hex(index));
                        this_action.update(cx, |_view, cx| {
                            cx.emit(AttrViewEvent::EditData(index, hex));
                            cx.notify();
                        });
                    }
                }
            })),
            on_field_reset: Some(Rc::new(move |ev: &FieldReset, _window, cx| {
                let index = ev.index;
                this_reset.update(cx, |view, cx| {
                    if view.reset_field(index) {
                        cx.notify();
                    }
                });
            })),
            on_action: Some(Rc::new(move |ev: &DialogAction, _window, cx| {
                let action = ev.action;
                this_dialog.update(cx, |view, cx| {
                    view.handle_dialog_action(action, cx);
                });
            })),
        };
        div()
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(Self::on_key_down))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _: &MouseDownEvent, window, cx| {
                    window.focus(&this.focus_handle, cx);
                }),
            )
            .child(attribute_dialog::render_with_handlers(
                &theme, &props, handlers,
            ))
    }
}

fn bytes_to_hex(bytes: &[u8]) -> String {
    use std::fmt::Write as _;
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        let _ = write!(out, "{byte:02X}");
    }
    out
}

fn format_field_value(value: &AttributeValue) -> String {
    match value {
        AttributeValue::Data(bytes) => bytes_to_hex(bytes),
        other => format_value(other),
    }
}

fn values_of(fields: &[AttributeField]) -> Vec<(String, String)> {
    fields
        .iter()
        .map(|field| (field.key.clone(), format_field_value(&field.value)))
        .collect()
}

fn validate_for_apply(
    fields: &[AttributeField],
    labels: &AttributeDialogLabels,
) -> Result<Vec<(String, String)>, (usize, String)> {
    let errors = validate_fields(fields);
    if let Some((index, error)) = errors.first() {
        Err((*index, validation_message(error, labels)))
    } else {
        Ok(values_of(fields))
    }
}

fn reset_field_value(field: &mut AttributeField) -> bool {
    if field.read_only {
        return false;
    }
    field.value = field.reset_value();
    true
}

fn reset_all_fields(fields: &mut [AttributeField]) -> usize {
    let mut count = 0;
    for field in fields {
        if reset_field_value(field) {
            count += 1;
        }
    }
    count
}

fn apply_field_change(field: &mut AttributeField, value: AttributeValue) -> bool {
    if field.read_only {
        return false;
    }
    match (&field.kind, value) {
        (AttributeKind::Boolean, AttributeValue::Boolean(value)) => {
            field.value = AttributeValue::Boolean(value);
            true
        }
        (AttributeKind::Choice { options }, AttributeValue::Choice(selected)) => {
            if selected < options.len() {
                field.value = AttributeValue::Choice(selected);
                true
            } else {
                false
            }
        }
        (AttributeKind::MultiSelect { options }, AttributeValue::MultiSelect(selected)) => {
            let mut next: Vec<usize> = selected
                .into_iter()
                .filter(|index| *index < options.len())
                .collect();
            next.sort_unstable();
            next.dedup();
            field.value = AttributeValue::MultiSelect(next);
            true
        }
        (AttributeKind::Integer { min, max, .. }, AttributeValue::Integer(value)) => {
            field.value = AttributeValue::Integer(clamp_integer(value, *min, *max));
            true
        }
        (AttributeKind::BitWidth { min, max }, AttributeValue::BitWidth(value)) => {
            field.value = AttributeValue::BitWidth(value.clamp(*min, *max));
            true
        }
        (AttributeKind::Text { .. }, AttributeValue::Text(value)) => {
            field.value = AttributeValue::Text(value);
            true
        }
        (AttributeKind::Color, AttributeValue::Color(value)) => {
            field.value = AttributeValue::Color(value);
            true
        }
        (AttributeKind::Code { .. }, AttributeValue::Code(value)) => {
            field.value = AttributeValue::Code(value);
            true
        }
        (AttributeKind::File { .. }, AttributeValue::File(value)) => {
            field.value = AttributeValue::File(value);
            true
        }
        (AttributeKind::Data { .. }, AttributeValue::Data(value)) => {
            field.value = AttributeValue::Data(value);
            true
        }
        _ => false,
    }
}

fn focus_field(
    fields: &[AttributeField],
    focused: &mut Option<usize>,
    selected: &mut Option<usize>,
    edit_buffer: &mut Option<String>,
    index: Option<usize>,
) -> bool {
    let len = fields.len();
    let next = index.filter(|index| *index < len);
    if *focused == next && *selected == next {
        return false;
    }
    *focused = next;
    *selected = next;
    *edit_buffer = next
        .and_then(|index| fields.get(index))
        .and_then(|field| match &field.value {
            AttributeValue::Integer(value) => Some(value.to_string()),
            AttributeValue::BitWidth(value) => Some(value.to_string()),
            _ => None,
        });
    true
}

fn next_focusable(fields: &[AttributeField], from: Option<usize>, forward: bool) -> Option<usize> {
    let len = fields.len();
    if len == 0 {
        return None;
    }
    let start = match from {
        Some(index) if index < len => index,
        _ => {
            if forward {
                len - 1
            } else {
                0
            }
        }
    };
    for step in 1..=len {
        let index = if forward {
            (start + step) % len
        } else {
            (start + len - (step % len)) % len
        };
        if !fields[index].read_only {
            return Some(index);
        }
    }
    Some(if forward {
        (start + 1) % len
    } else {
        (start + len - 1) % len
    })
}

fn text_value_mut(value: &mut AttributeValue) -> Option<&mut String> {
    match value {
        AttributeValue::Text(text)
        | AttributeValue::Color(text)
        | AttributeValue::Code(text)
        | AttributeValue::File(text) => Some(text),
        _ => None,
    }
}

fn apply_integer_buffer(
    field: &mut AttributeField,
    text: Option<&str>,
    min: Option<i64>,
    max: Option<i64>,
) {
    let Some(text) = text else {
        return;
    };
    let Ok(value) = text.parse::<i64>() else {
        return;
    };
    field.value = AttributeValue::Integer(clamp_integer(value, min, max));
}

fn apply_bitwidth_buffer(field: &mut AttributeField, text: Option<&str>, min: u8, max: u8) {
    let Some(text) = text else {
        return;
    };
    let Ok(value) = text.parse::<u16>() else {
        return;
    };
    field.value = AttributeValue::BitWidth(value.clamp(min as u16, max as u16) as u8);
}

fn edit_field_key(
    field: &mut AttributeField,
    edit_buffer: &mut Option<String>,
    key: &str,
    key_char: Option<&str>,
) -> bool {
    if field.read_only {
        return false;
    }
    let kind = field.kind.clone();
    match kind {
        AttributeKind::Boolean => {
            if key == "space"
                && let AttributeValue::Boolean(value) = &mut field.value
            {
                *value = !*value;
                return true;
            }
            false
        }
        AttributeKind::Choice { options } => {
            let len = options.len();
            if len == 0 {
                return false;
            }
            let forward = matches!(key, "right" | "down" | "space");
            let backward = matches!(key, "left" | "up");
            if !forward && !backward {
                return false;
            }
            if let AttributeValue::Choice(selected) = &mut field.value {
                *selected = if forward {
                    next_choice(*selected, len)
                } else {
                    (*selected + len - 1) % len
                };
            }
            true
        }
        AttributeKind::Integer { min, max, step } => {
            if key == "up" || key == "down" {
                let delta = if key == "up" { step } else { -step };
                if let AttributeValue::Integer(value) = &mut field.value {
                    *value = clamp_integer(value.saturating_add(delta), min, max);
                }
                *edit_buffer = None;
                return true;
            }
            if key == "backspace" {
                let buffer = edit_buffer.get_or_insert_with(|| match &field.value {
                    AttributeValue::Integer(value) => value.to_string(),
                    _ => String::new(),
                });
                buffer.pop();
                apply_integer_buffer(field, Some(buffer.as_str()), min, max);
                return true;
            }
            if let Some(ch) = key_char.and_then(|text| text.chars().next())
                && (ch.is_ascii_digit() || (ch == '-' && min.is_none_or(|value| value < 0)))
            {
                let buffer = edit_buffer.get_or_insert_with(|| match &field.value {
                    AttributeValue::Integer(value) => value.to_string(),
                    _ => String::new(),
                });
                buffer.push(ch);
                apply_integer_buffer(field, Some(buffer.as_str()), min, max);
                return true;
            }
            false
        }
        AttributeKind::BitWidth { min, max } => {
            if key == "up" || key == "down" {
                let delta: i64 = if key == "up" { 1 } else { -1 };
                if let AttributeValue::BitWidth(value) = &mut field.value {
                    *value = (*value as i64 + delta).clamp(min as i64, max as i64) as u8;
                }
                *edit_buffer = None;
                return true;
            }
            if key == "backspace" {
                let buffer = edit_buffer.get_or_insert_with(|| match &field.value {
                    AttributeValue::BitWidth(value) => value.to_string(),
                    _ => String::new(),
                });
                buffer.pop();
                apply_bitwidth_buffer(field, Some(buffer.as_str()), min, max);
                return true;
            }
            if let Some(ch) = key_char.and_then(|text| text.chars().next())
                && ch.is_ascii_digit()
            {
                let buffer = edit_buffer.get_or_insert_with(|| match &field.value {
                    AttributeValue::BitWidth(value) => value.to_string(),
                    _ => String::new(),
                });
                buffer.push(ch);
                apply_bitwidth_buffer(field, Some(buffer.as_str()), min, max);
                return true;
            }
            false
        }
        AttributeKind::Text { .. }
        | AttributeKind::Code { .. }
        | AttributeKind::Color
        | AttributeKind::File { .. } => {
            if key == "backspace" {
                if let Some(text) = text_value_mut(&mut field.value) {
                    text.pop();
                }
                return true;
            }
            if let Some(ch) = key_char.and_then(|text| text.chars().next())
                && !ch.is_control()
                && let Some(text) = text_value_mut(&mut field.value)
            {
                text.push(ch);
                return true;
            }
            false
        }
        AttributeKind::Data { .. } | AttributeKind::MultiSelect { .. } => false,
    }
}

fn file_filter_extensions(filter: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let has_dot = filter.contains('.');
    for token in filter.split(|c: char| c == ',' || c == ';' || c == '|' || c.is_whitespace()) {
        let token = token.trim();
        if token.is_empty() {
            continue;
        }
        let ext = if let Some((_, after)) = token.rsplit_once('.') {
            after.trim_matches(|c: char| !c.is_ascii_alphanumeric())
        } else if has_dot {
            continue;
        } else {
            token.trim_matches(|c: char| !c.is_ascii_alphanumeric())
        };
        if !ext.is_empty() && !out.iter().any(|item| item.eq_ignore_ascii_case(ext)) {
            out.push(ext.to_owned());
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use digital_ui::views::data_editor::WordSize;

    fn text_field(key: &str, value: &str) -> AttributeField {
        AttributeField::new(
            key,
            key,
            AttributeKind::Text { placeholder: None },
            AttributeValue::Text(value.to_owned()),
        )
    }

    #[test]
    fn values_format_all_kinds() {
        let fields = vec![
            text_field("label", "U1"),
            AttributeField::new(
                "count",
                "Count",
                AttributeKind::Integer {
                    min: Some(0),
                    max: Some(10),
                    step: 1,
                },
                AttributeValue::Integer(7),
            ),
            AttributeField::new(
                "enabled",
                "Enabled",
                AttributeKind::Boolean,
                AttributeValue::Boolean(true),
            ),
            AttributeField::new(
                "mode",
                "Mode",
                AttributeKind::Choice {
                    options: vec!["a".to_owned(), "b".to_owned()],
                },
                AttributeValue::Choice(1),
            ),
            AttributeField::new(
                "bits",
                "Bits",
                AttributeKind::BitWidth { min: 1, max: 8 },
                AttributeValue::BitWidth(8),
            ),
            AttributeField::new(
                "color",
                "Color",
                AttributeKind::Color,
                AttributeValue::Color("#112233".to_owned()),
            ),
            AttributeField::new(
                "file",
                "File",
                AttributeKind::File {
                    filter: "*.hex".to_owned(),
                },
                AttributeValue::File("rom.hex".to_owned()),
            ),
            AttributeField::new(
                "data",
                "Data",
                AttributeKind::Data {
                    word_size: WordSize::Bits8,
                },
                AttributeValue::Data(vec![0xDE, 0xAD, 0xBE, 0xEF]),
            ),
            AttributeField::new(
                "pins",
                "Pins",
                AttributeKind::MultiSelect {
                    options: vec!["a".to_owned(), "b".to_owned(), "c".to_owned()],
                },
                AttributeValue::MultiSelect(vec![0, 2]),
            ),
        ];
        let values = values_of(&fields);
        assert_eq!(
            values,
            vec![
                ("label".to_owned(), "U1".to_owned()),
                ("count".to_owned(), "7".to_owned()),
                ("enabled".to_owned(), "1".to_owned()),
                ("mode".to_owned(), "1".to_owned()),
                ("bits".to_owned(), "8".to_owned()),
                ("color".to_owned(), "#112233".to_owned()),
                ("file".to_owned(), "rom.hex".to_owned()),
                ("data".to_owned(), "DEADBEEF".to_owned()),
                ("pins".to_owned(), "0, 2".to_owned()),
            ]
        );
    }

    #[test]
    fn reset_restores_defaults_and_skips_read_only() {
        let mut fields = vec![
            AttributeField::new(
                "n",
                "N",
                AttributeKind::Integer {
                    min: Some(0),
                    max: Some(10),
                    step: 1,
                },
                AttributeValue::Integer(5),
            )
            .with_default(AttributeValue::Integer(1)),
            text_field("label", "changed"),
            AttributeField::new(
                "ro",
                "RO",
                AttributeKind::Boolean,
                AttributeValue::Boolean(true),
            )
            .with_default(AttributeValue::Boolean(false))
            .read_only(),
        ];
        assert!(reset_field_value(&mut fields[0]));
        assert_eq!(fields[0].value, AttributeValue::Integer(1));
        assert!(!reset_field_value(&mut fields[2]));
        assert_eq!(fields[2].value, AttributeValue::Boolean(true));
        fields[1].value = AttributeValue::Text("x".to_owned());
        let count = reset_all_fields(&mut fields);
        assert_eq!(count, 2);
        assert_eq!(fields[1].value, AttributeValue::Text(String::new()));
        assert_eq!(fields[2].value, AttributeValue::Boolean(true));
    }

    #[test]
    fn validation_failure_reports_first_invalid_field() {
        let labels = AttributeDialogLabels {
            error_required: "required".to_owned(),
            error_range: "range".to_owned(),
            ..AttributeDialogLabels::default()
        };
        let mut fields = vec![
            text_field("label", "ok"),
            AttributeField::new(
                "n",
                "N",
                AttributeKind::Integer {
                    min: Some(0),
                    max: Some(10),
                    step: 1,
                },
                AttributeValue::Integer(11),
            ),
        ];
        let error = validate_for_apply(&fields, &labels).unwrap_err();
        assert_eq!(error.0, 1);
        assert_eq!(error.1, "range");
        fields[1].value = AttributeValue::Integer(10);
        let ok = validate_for_apply(&fields, &labels).unwrap();
        assert_eq!(
            ok,
            vec![
                ("label".to_owned(), "ok".to_owned()),
                ("n".to_owned(), "10".to_owned()),
            ]
        );
    }

    #[test]
    fn field_changes_are_clamped_and_type_checked() {
        let mut int_field = AttributeField::new(
            "n",
            "N",
            AttributeKind::Integer {
                min: Some(0),
                max: Some(10),
                step: 1,
            },
            AttributeValue::Integer(0),
        );
        assert!(apply_field_change(
            &mut int_field,
            AttributeValue::Integer(99)
        ));
        assert_eq!(int_field.value, AttributeValue::Integer(10));
        assert!(!apply_field_change(
            &mut int_field,
            AttributeValue::Text("x".to_owned())
        ));
        assert_eq!(int_field.value, AttributeValue::Integer(10));

        let mut bits = AttributeField::new(
            "b",
            "B",
            AttributeKind::BitWidth { min: 1, max: 8 },
            AttributeValue::BitWidth(1),
        );
        assert!(apply_field_change(&mut bits, AttributeValue::BitWidth(0)));
        assert_eq!(bits.value, AttributeValue::BitWidth(1));
        assert!(apply_field_change(&mut bits, AttributeValue::BitWidth(99)));
        assert_eq!(bits.value, AttributeValue::BitWidth(8));

        let mut choice = AttributeField::new(
            "c",
            "C",
            AttributeKind::Choice {
                options: vec!["a".to_owned(), "b".to_owned()],
            },
            AttributeValue::Choice(0),
        );
        assert!(apply_field_change(&mut choice, AttributeValue::Choice(1)));
        assert_eq!(choice.value, AttributeValue::Choice(1));
        assert!(!apply_field_change(&mut choice, AttributeValue::Choice(2)));
        assert_eq!(choice.value, AttributeValue::Choice(1));

        let mut multi = AttributeField::new(
            "m",
            "M",
            AttributeKind::MultiSelect {
                options: vec!["a".to_owned(), "b".to_owned()],
            },
            AttributeValue::MultiSelect(Vec::new()),
        );
        assert!(apply_field_change(
            &mut multi,
            AttributeValue::MultiSelect(vec![1, 1, 5, 0])
        ));
        assert_eq!(multi.value, AttributeValue::MultiSelect(vec![0, 1]));

        let mut boolean = AttributeField::new(
            "f",
            "F",
            AttributeKind::Boolean,
            AttributeValue::Boolean(false),
        );
        assert!(apply_field_change(
            &mut boolean,
            AttributeValue::Boolean(true)
        ));
        assert_eq!(boolean.value, AttributeValue::Boolean(true));

        let mut read_only = AttributeField::new(
            "r",
            "R",
            AttributeKind::Boolean,
            AttributeValue::Boolean(false),
        )
        .read_only();
        assert!(!apply_field_change(
            &mut read_only,
            AttributeValue::Boolean(true)
        ));
        assert_eq!(read_only.value, AttributeValue::Boolean(false));
    }

    #[test]
    fn keyboard_editing_updates_focused_field() {
        let mut text = text_field("label", "ab");
        let mut buffer = None;
        assert!(edit_field_key(&mut text, &mut buffer, "backspace", None));
        assert_eq!(text.value, AttributeValue::Text("a".to_owned()));
        assert!(edit_field_key(&mut text, &mut buffer, "c", Some("c")));
        assert_eq!(text.value, AttributeValue::Text("ac".to_owned()));

        let mut boolean = AttributeField::new(
            "f",
            "F",
            AttributeKind::Boolean,
            AttributeValue::Boolean(false),
        );
        assert!(edit_field_key(
            &mut boolean,
            &mut buffer,
            "space",
            Some(" ")
        ));
        assert_eq!(boolean.value, AttributeValue::Boolean(true));

        let mut choice = AttributeField::new(
            "c",
            "C",
            AttributeKind::Choice {
                options: vec!["a".to_owned(), "b".to_owned(), "c".to_owned()],
            },
            AttributeValue::Choice(0),
        );
        assert!(edit_field_key(&mut choice, &mut buffer, "right", None));
        assert_eq!(choice.value, AttributeValue::Choice(1));
        assert!(edit_field_key(&mut choice, &mut buffer, "left", None));
        assert_eq!(choice.value, AttributeValue::Choice(0));

        let mut int = AttributeField::new(
            "n",
            "N",
            AttributeKind::Integer {
                min: Some(-10),
                max: Some(10),
                step: 2,
            },
            AttributeValue::Integer(0),
        );
        assert!(edit_field_key(&mut int, &mut buffer, "up", None));
        assert_eq!(int.value, AttributeValue::Integer(2));
        assert!(edit_field_key(&mut int, &mut buffer, "down", None));
        assert_eq!(int.value, AttributeValue::Integer(0));
        buffer = Some("1".to_owned());
        assert!(edit_field_key(&mut int, &mut buffer, "2", Some("2")));
        assert_eq!(int.value, AttributeValue::Integer(10));
        buffer = Some("-".to_owned());
        assert!(edit_field_key(&mut int, &mut buffer, "5", Some("5")));
        assert_eq!(int.value, AttributeValue::Integer(-5));

        let mut bits = AttributeField::new(
            "b",
            "B",
            AttributeKind::BitWidth { min: 1, max: 8 },
            AttributeValue::BitWidth(1),
        );
        buffer = None;
        assert!(edit_field_key(&mut bits, &mut buffer, "up", None));
        assert_eq!(bits.value, AttributeValue::BitWidth(2));
        buffer = Some("1".to_owned());
        assert!(edit_field_key(&mut bits, &mut buffer, "9", Some("9")));
        assert_eq!(bits.value, AttributeValue::BitWidth(8));

        let mut read_only = text_field("ro", "x");
        read_only.read_only = true;
        assert!(!edit_field_key(&mut read_only, &mut buffer, "a", Some("a")));
        assert_eq!(read_only.value, AttributeValue::Text("x".to_owned()));
    }

    #[test]
    fn file_filter_extracts_extensions() {
        assert_eq!(file_filter_extensions("*.hex"), vec!["hex".to_owned()]);
        assert_eq!(
            file_filter_extensions("*.hex, *.bin"),
            vec!["hex".to_owned(), "bin".to_owned()]
        );
        assert_eq!(
            file_filter_extensions("Hex files (*.hex)"),
            vec!["hex".to_owned()]
        );
        assert_eq!(
            file_filter_extensions("hex|txt"),
            vec!["hex".to_owned(), "txt".to_owned()]
        );
        assert!(file_filter_extensions("").is_empty());
    }

    #[test]
    fn focus_navigation_skips_read_only_and_wraps() {
        let fields = vec![
            text_field("label", "U1"),
            AttributeField::new(
                "ro",
                "RO",
                AttributeKind::Boolean,
                AttributeValue::Boolean(true),
            )
            .read_only(),
            AttributeField::new(
                "count",
                "Count",
                AttributeKind::Integer {
                    min: Some(0),
                    max: Some(10),
                    step: 1,
                },
                AttributeValue::Integer(7),
            ),
            AttributeField::new(
                "bits",
                "Bits",
                AttributeKind::BitWidth { min: 1, max: 8 },
                AttributeValue::BitWidth(4),
            ),
        ];
        assert_eq!(next_focusable(&fields, None, true), Some(0));
        assert_eq!(next_focusable(&fields, None, false), Some(3));
        assert_eq!(next_focusable(&fields, Some(0), true), Some(2));
        assert_eq!(next_focusable(&fields, Some(2), true), Some(3));
        assert_eq!(next_focusable(&fields, Some(3), true), Some(0));
        assert_eq!(next_focusable(&fields, Some(0), false), Some(3));
        assert_eq!(next_focusable(&fields, Some(2), false), Some(0));

        let mut focused = None;
        let mut selected = None;
        let mut buffer = None;
        let step = |forward: bool,
                    focused: &mut Option<usize>,
                    selected: &mut Option<usize>,
                    buffer: &mut Option<String>| {
            let next = next_focusable(&fields, *focused, forward);
            focus_field(&fields, focused, selected, buffer, next)
        };
        assert!(step(true, &mut focused, &mut selected, &mut buffer));
        assert_eq!(focused, Some(0));
        assert_eq!(selected, Some(0));
        assert_eq!(buffer, None);
        assert!(step(true, &mut focused, &mut selected, &mut buffer));
        assert_eq!(focused, Some(2));
        assert_eq!(buffer.as_deref(), Some("7"));
        assert!(step(true, &mut focused, &mut selected, &mut buffer));
        assert_eq!(focused, Some(3));
        assert_eq!(buffer.as_deref(), Some("4"));
        assert!(step(true, &mut focused, &mut selected, &mut buffer));
        assert_eq!(focused, Some(0));
        assert_eq!(buffer, None);
        assert!(step(false, &mut focused, &mut selected, &mut buffer));
        assert_eq!(focused, Some(3));
        assert_eq!(buffer.as_deref(), Some("4"));
    }

    #[test]
    fn focus_field_clamps_and_clears_buffer() {
        let fields = vec![text_field("label", "U1")];
        let mut focused = None;
        let mut selected = None;
        let mut buffer = Some("stale".to_owned());
        assert!(focus_field(
            &fields,
            &mut focused,
            &mut selected,
            &mut buffer,
            Some(0)
        ));
        assert_eq!(focused, Some(0));
        assert_eq!(buffer, None);
        assert!(!focus_field(
            &fields,
            &mut focused,
            &mut selected,
            &mut buffer,
            Some(0)
        ));
        assert!(focus_field(
            &fields,
            &mut focused,
            &mut selected,
            &mut buffer,
            Some(9)
        ));
        assert_eq!(focused, None);
        assert_eq!(selected, None);
        assert!(focus_field(
            &fields,
            &mut focused,
            &mut selected,
            &mut buffer,
            Some(0)
        ));
        assert_eq!(focused, Some(0));
    }
}
