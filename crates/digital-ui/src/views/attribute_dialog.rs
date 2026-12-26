//! Type-driven attribute editing form (the modern replacement for the
//! original `AttributeDialog`): renders the right control for each attribute
//! kind, validates values and emits change / focus / action events.

use gpui::{
    Div, ElementId, FontWeight, Hsla, IntoElement, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, StyledText, TextRun, div, font, prelude::*, px, relative,
};

use super::Handler;
use super::data_editor::WordSize;
use super::hdl::{HdlLanguage, token_color, tokenize_line};
use crate::i18n::{Language, t};
use crate::theme::Theme;
use crate::tokens::parse_color;
use crate::widgets::{self, space, transparent};
use digital_components::keys::{KeyKind, key_info};

/// Maximum height of the scrollable form body in `layout.row` units.
const BODY_MAX_ROWS: f32 = 16.0;
/// Height of the inline code preview in `layout.row` units.
const CODE_PREVIEW_ROWS: f32 = 6.0;
/// Number of data bytes shown in the inline hex preview.
const DATA_PREVIEW_BYTES: usize = 8;

/// Editor kind for one attribute.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AttributeKind {
    Text {
        placeholder: Option<String>,
    },
    Integer {
        min: Option<i64>,
        max: Option<i64>,
        step: i64,
    },
    Boolean,
    Choice {
        options: Vec<String>,
    },
    BitWidth {
        min: u8,
        max: u8,
    },
    Color,
    Code {
        language: HdlLanguage,
    },
    File {
        filter: String,
    },
    Data {
        word_size: WordSize,
    },
    MultiSelect {
        options: Vec<String>,
    },
    /// Input pins whose signal is inverted (`inverterConfig`).
    InverterConfig {
        options: Vec<String>,
    },
}

/// Value stored in an attribute field.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AttributeValue {
    Text(String),
    Integer(i64),
    Boolean(bool),
    Choice(usize),
    BitWidth(u8),
    Color(String),
    Code(String),
    File(String),
    Data(Vec<u8>),
    MultiSelect(Vec<usize>),
    InverterConfig(Vec<String>),
}

/// Resolves the editor kind for an attribute key from the shared
/// `digital_components::keys` metadata, with element-specific heuristics for
/// keys outside that table.
pub fn kind_for_key(key: &str, options: &[String]) -> AttributeKind {
    if let Some(info) = key_info(key) {
        return match info.kind {
            KeyKind::Int | KeyKind::Long => match key {
                "Bits" | "inputBits" | "outputBits" => AttributeKind::BitWidth { min: 1, max: 64 },
                "AddrBits" => AttributeKind::BitWidth { min: 1, max: 32 },
                _ => AttributeKind::Integer {
                    min: None,
                    max: None,
                    step: 1,
                },
            },
            KeyKind::Str => {
                if key.contains("Code") || key.contains("HDL") {
                    AttributeKind::Code {
                        language: HdlLanguage::Generic,
                    }
                } else {
                    AttributeKind::Text { placeholder: None }
                }
            }
            KeyKind::Bool => AttributeKind::Boolean,
            KeyKind::Color => AttributeKind::Color,
            KeyKind::Rotation => AttributeKind::Choice {
                options: vec![
                    "0".to_owned(),
                    "90".to_owned(),
                    "180".to_owned(),
                    "270".to_owned(),
                ],
            },
            KeyKind::InverterConfig => AttributeKind::InverterConfig {
                options: options.to_vec(),
            },
            KeyKind::DataField => AttributeKind::Data {
                word_size: WordSize::Bits8,
            },
        };
    }
    match key {
        "rotation" => AttributeKind::Choice {
            options: vec![
                "0".to_owned(),
                "90".to_owned(),
                "180".to_owned(),
                "270".to_owned(),
            ],
        },
        "inverterConfig" => AttributeKind::InverterConfig {
            options: options.to_vec(),
        },
        "Data" => AttributeKind::Data {
            word_size: WordSize::Bits8,
        },
        "GenericCode" | "Code" => AttributeKind::Code {
            language: HdlLanguage::Generic,
        },
        "Color" => AttributeKind::Color,
        "Bits" | "inputBits" | "outputBits" => AttributeKind::BitWidth { min: 1, max: 64 },
        "AddrBits" => AttributeKind::BitWidth { min: 1, max: 32 },
        "mirror" | "enabled" | "valueIsProbe" | "isHighZ" | "isProgramMemory" | "invertOutput" => {
            AttributeKind::Boolean
        }
        "Selector Bits" => AttributeKind::Integer {
            min: Some(1),
            max: Some(8),
            step: 1,
        },
        "Inputs" => AttributeKind::Integer {
            min: Some(2),
            max: Some(64),
            step: 1,
        },
        "Frequency" => AttributeKind::Integer {
            min: Some(1),
            max: None,
            step: 1,
        },
        "Value" | "Default" | "Size" | "Width" => AttributeKind::Integer {
            min: None,
            max: None,
            step: 1,
        },
        _ if key.ends_with("File") || key.ends_with("Path") => AttributeKind::File {
            filter: "*.hex, *.bin, *.txt, *.v, *.vhd, *.dig".to_owned(),
        },
        _ => AttributeKind::Text { placeholder: None },
    }
}

/// Default value for an attribute key, preferring the metadata defaults from
/// `digital_components::keys`.
pub fn default_value_for_key(key: &str, kind: &AttributeKind) -> AttributeValue {
    if let Some(info) = key_info(key) {
        return match info.kind {
            KeyKind::Int | KeyKind::Long => match kind {
                AttributeKind::BitWidth { min, max } => {
                    AttributeValue::BitWidth(info.int_default.clamp(*min as i64, *max as i64) as u8)
                }
                _ => AttributeValue::Integer(info.int_default),
            },
            KeyKind::Bool => AttributeValue::Boolean(info.int_default != 0),
            KeyKind::Color => {
                AttributeValue::Color(format!("#{:06X}", (info.int_default as u64) & 0x00ff_ffff))
            }
            KeyKind::Str => AttributeValue::Text(info.str_default.to_owned()),
            KeyKind::Rotation => AttributeValue::Choice(0),
            KeyKind::InverterConfig => AttributeValue::InverterConfig(Vec::new()),
            KeyKind::DataField => AttributeValue::Data(Vec::new()),
        };
    }
    match kind {
        AttributeKind::Color => AttributeValue::Color("#FF0000".to_owned()),
        AttributeKind::Boolean => AttributeValue::Boolean(false),
        AttributeKind::Integer { min, .. } => AttributeValue::Integer(min.unwrap_or(0)),
        AttributeKind::BitWidth { min, .. } => AttributeValue::BitWidth(*min),
        AttributeKind::InverterConfig { .. } => AttributeValue::InverterConfig(Vec::new()),
        other => default_for_kind(other),
    }
}

/// One attribute row in the form.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AttributeField {
    pub key: String,
    pub label: String,
    pub help: Option<String>,
    pub kind: AttributeKind,
    pub value: AttributeValue,
    pub default_value: Option<AttributeValue>,
    pub required: bool,
    pub read_only: bool,
}

impl AttributeField {
    pub fn new(
        key: impl Into<String>,
        label: impl Into<String>,
        kind: AttributeKind,
        value: AttributeValue,
    ) -> Self {
        Self {
            key: key.into(),
            label: label.into(),
            help: None,
            kind,
            value,
            default_value: None,
            required: false,
            read_only: false,
        }
    }

    pub fn with_help(mut self, help: impl Into<String>) -> Self {
        self.help = Some(help.into());
        self
    }

    pub fn with_default(mut self, value: AttributeValue) -> Self {
        self.default_value = Some(value);
        self
    }

    pub fn required(mut self) -> Self {
        self.required = true;
        self
    }

    pub fn read_only(mut self) -> Self {
        self.read_only = true;
        self
    }

    /// True when a default is known and the current value differs from it.
    pub fn is_modified(&self) -> bool {
        self.default_value
            .as_ref()
            .is_some_and(|default| default != &self.value)
    }

    /// Value restored by the per-field reset action.
    pub fn reset_value(&self) -> AttributeValue {
        self.default_value
            .clone()
            .unwrap_or_else(|| default_for_kind(&self.kind))
    }
}

/// Validation failure for one field.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ValidationError {
    Required,
    OutOfRange { min: Option<i64>, max: Option<i64> },
    InvalidChoice,
    InvalidBitWidth { min: u8, max: u8 },
    InvalidColor,
    InvalidMultiSelect,
    InvalidInverterConfig,
    TypeMismatch,
}

/// Default value for an attribute kind.
pub fn default_for_kind(kind: &AttributeKind) -> AttributeValue {
    match kind {
        AttributeKind::Text { .. } => AttributeValue::Text(String::new()),
        AttributeKind::Integer { min, max, .. } => {
            let mut value = 0i64;
            if let Some(min) = min {
                value = value.max(*min);
            }
            if let Some(max) = max {
                value = value.min(*max);
            }
            AttributeValue::Integer(value)
        }
        AttributeKind::Boolean => AttributeValue::Boolean(false),
        AttributeKind::Choice { .. } => AttributeValue::Choice(0),
        AttributeKind::BitWidth { min, .. } => AttributeValue::BitWidth(*min),
        AttributeKind::Color => AttributeValue::Color(String::new()),
        AttributeKind::Code { .. } => AttributeValue::Code(String::new()),
        AttributeKind::File { .. } => AttributeValue::File(String::new()),
        AttributeKind::Data { .. } => AttributeValue::Data(Vec::new()),
        AttributeKind::MultiSelect { .. } => AttributeValue::MultiSelect(Vec::new()),
        AttributeKind::InverterConfig { .. } => AttributeValue::InverterConfig(Vec::new()),
    }
}

/// Validates one field against its kind and constraints.
pub fn validate_field(field: &AttributeField) -> Result<(), ValidationError> {
    match (&field.kind, &field.value) {
        (AttributeKind::Text { .. }, AttributeValue::Text(text)) => {
            if field.required && text.trim().is_empty() {
                Err(ValidationError::Required)
            } else {
                Ok(())
            }
        }
        (AttributeKind::Integer { min, max, .. }, AttributeValue::Integer(value)) => {
            if min.is_some_and(|min| *value < min) || max.is_some_and(|max| *value > max) {
                Err(ValidationError::OutOfRange {
                    min: *min,
                    max: *max,
                })
            } else {
                Ok(())
            }
        }
        (AttributeKind::Boolean, AttributeValue::Boolean(_)) => Ok(()),
        (AttributeKind::Choice { options }, AttributeValue::Choice(index)) => {
            if *index < options.len() {
                Ok(())
            } else {
                Err(ValidationError::InvalidChoice)
            }
        }
        (AttributeKind::BitWidth { min, max }, AttributeValue::BitWidth(value)) => {
            if value < min || value > max {
                Err(ValidationError::InvalidBitWidth {
                    min: *min,
                    max: *max,
                })
            } else {
                Ok(())
            }
        }
        (AttributeKind::Color, AttributeValue::Color(text)) => {
            if text.trim().is_empty() {
                if field.required {
                    Err(ValidationError::Required)
                } else {
                    Ok(())
                }
            } else if parse_color(text).is_ok() {
                Ok(())
            } else {
                Err(ValidationError::InvalidColor)
            }
        }
        (AttributeKind::Code { .. }, AttributeValue::Code(text)) => {
            if field.required && text.trim().is_empty() {
                Err(ValidationError::Required)
            } else {
                Ok(())
            }
        }
        (AttributeKind::File { .. }, AttributeValue::File(text)) => {
            if field.required && text.trim().is_empty() {
                Err(ValidationError::Required)
            } else {
                Ok(())
            }
        }
        (AttributeKind::Data { .. }, AttributeValue::Data(bytes)) => {
            if field.required && bytes.is_empty() {
                Err(ValidationError::Required)
            } else {
                Ok(())
            }
        }
        (AttributeKind::MultiSelect { options }, AttributeValue::MultiSelect(selected)) => {
            if selected.iter().any(|index| *index >= options.len()) {
                Err(ValidationError::InvalidMultiSelect)
            } else if field.required && selected.is_empty() {
                Err(ValidationError::Required)
            } else {
                Ok(())
            }
        }
        (AttributeKind::InverterConfig { options }, AttributeValue::InverterConfig(selected)) => {
            if !options.is_empty()
                && selected
                    .iter()
                    .any(|name| !options.iter().any(|option| option == name))
            {
                Err(ValidationError::InvalidInverterConfig)
            } else if field.required && selected.is_empty() {
                Err(ValidationError::Required)
            } else {
                Ok(())
            }
        }
        _ => Err(ValidationError::TypeMismatch),
    }
}

/// Validates every field, returning `(index, error)` pairs.
pub fn validate_fields(fields: &[AttributeField]) -> Vec<(usize, ValidationError)> {
    fields
        .iter()
        .enumerate()
        .filter_map(|(index, field)| validate_field(field).err().map(|error| (index, error)))
        .collect()
}

/// Clamps an integer to optional bounds.
pub fn clamp_integer(value: i64, min: Option<i64>, max: Option<i64>) -> i64 {
    let mut value = value;
    if let Some(min) = min {
        value = value.max(min);
    }
    if let Some(max) = max {
        value = value.min(max);
    }
    value
}

/// Parses an integer input string.
#[allow(clippy::result_unit_err)]
pub fn parse_integer(text: &str) -> Result<i64, ()> {
    text.trim().parse::<i64>().map_err(|_| ())
}

/// Cycles a choice index within `0..len`.
pub fn next_choice(current: usize, len: usize) -> usize {
    if len == 0 { 0 } else { (current + 1) % len }
}

/// Toggles `index` in a sorted multi-select index list.
pub fn toggle_multi(selected: &[usize], index: usize, len: usize) -> Vec<usize> {
    if index >= len {
        return selected.to_vec();
    }
    let mut out = selected.to_vec();
    if let Some(position) = out.iter().position(|item| *item == index) {
        out.remove(position);
    } else {
        out.push(index);
        out.sort_unstable();
    }
    out
}

/// Formats a value for a single-line input preview.
pub fn format_value(value: &AttributeValue) -> String {
    match value {
        AttributeValue::Text(text)
        | AttributeValue::Color(text)
        | AttributeValue::Code(text)
        | AttributeValue::File(text) => text.clone(),
        AttributeValue::Integer(value) => value.to_string(),
        AttributeValue::Boolean(value) => {
            if *value {
                "1".to_owned()
            } else {
                "0".to_owned()
            }
        }
        AttributeValue::Choice(index) => index.to_string(),
        AttributeValue::BitWidth(bits) => bits.to_string(),
        AttributeValue::Data(bytes) => bytes
            .iter()
            .take(DATA_PREVIEW_BYTES)
            .map(|byte| format!("{byte:02X}"))
            .collect::<Vec<_>>()
            .join(" "),
        AttributeValue::MultiSelect(selected) => selected
            .iter()
            .map(|index| index.to_string())
            .collect::<Vec<_>>()
            .join(", "),
        AttributeValue::InverterConfig(selected) => selected.join(", "),
    }
}

/// Resolves a validation error to caller-provided copy.
pub fn validation_message(error: &ValidationError, labels: &AttributeDialogLabels) -> String {
    match error {
        ValidationError::Required => labels.error_required.clone(),
        ValidationError::OutOfRange { .. } => labels.error_range.clone(),
        ValidationError::InvalidChoice => labels.error_choice.clone(),
        ValidationError::InvalidBitWidth { .. } => labels.error_bitwidth.clone(),
        ValidationError::InvalidColor => labels.error_color.clone(),
        ValidationError::InvalidMultiSelect => labels.error_multiselect.clone(),
        ValidationError::InvalidInverterConfig => labels.error_inverter.clone(),
        ValidationError::TypeMismatch => labels.error_type.clone(),
    }
}

/// Labels for the attribute dialog. `from_lang` fills the shared i18n keys;
/// callers override the remaining strings.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AttributeDialogLabels {
    pub title: String,
    pub subtitle: String,
    pub ok: String,
    pub cancel: String,
    pub reset: String,
    pub reset_all: String,
    pub required: String,
    pub modified: String,
    pub empty: String,
    pub browse: String,
    pub edit: String,
    pub error_required: String,
    pub error_range: String,
    pub error_choice: String,
    pub error_bitwidth: String,
    pub error_color: String,
    pub error_multiselect: String,
    pub error_inverter: String,
    pub error_type: String,
}

impl AttributeDialogLabels {
    pub fn from_lang(lang: Language) -> Self {
        Self {
            ok: t(lang, "dialog.ok").to_owned(),
            cancel: t(lang, "dialog.cancel").to_owned(),
            empty: t(lang, "palette.empty").to_owned(),
            ..Self::default()
        }
    }
}

/// Props accepted by [`render`] / [`render_with_handlers`].
#[derive(Clone, Debug)]
pub struct AttributeDialogProps {
    pub id: String,
    pub title: String,
    pub subtitle: Option<String>,
    pub fields: Vec<AttributeField>,
    pub selected: Option<usize>,
    pub focused: Option<usize>,
    pub labels: AttributeDialogLabels,
    pub width: Option<f32>,
    /// Label of the header help button; `None` hides the button.
    pub help_label: Option<String>,
}

impl Default for AttributeDialogProps {
    fn default() -> Self {
        Self {
            id: "attribute-dialog".to_owned(),
            title: String::new(),
            subtitle: None,
            fields: Vec::new(),
            selected: None,
            focused: None,
            labels: AttributeDialogLabels::default(),
            width: None,
            help_label: None,
        }
    }
}

/// Emitted when a direct control (switch / choice / checkbox) changes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FieldChanged {
    pub index: usize,
    pub value: AttributeValue,
}

/// Emitted when a text-like field is clicked and should receive focus.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FieldFocused {
    pub index: usize,
}

/// Secondary field actions (browse for a file, edit for a data block).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FieldActionKind {
    Browse,
    EditData,
}

/// Emitted for secondary field actions.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FieldAction {
    pub index: usize,
    pub action: FieldActionKind,
}

/// Emitted when a per-field reset is clicked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FieldReset {
    pub index: usize,
}

/// Emitted when the header help button is clicked (COMP-14).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HelpRequested;

/// Dialog-level actions.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DialogActionKind {
    Ok,
    Cancel,
    ResetAll,
}

/// Emitted for dialog-level actions.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DialogAction {
    pub action: DialogActionKind,
}

/// Optional callbacks for the attribute dialog.
#[derive(Clone, Default)]
pub struct AttributeDialogHandlers {
    pub on_field_changed: Option<Handler<FieldChanged>>,
    pub on_field_focused: Option<Handler<FieldFocused>>,
    pub on_field_action: Option<Handler<FieldAction>>,
    pub on_field_reset: Option<Handler<FieldReset>>,
    pub on_action: Option<Handler<DialogAction>>,
    pub on_help: Option<Handler<HelpRequested>>,
}

/// Renders the attribute form without callbacks.
pub fn render(theme: &Theme, props: &AttributeDialogProps) -> impl IntoElement {
    render_with_handlers(theme, props, AttributeDialogHandlers::default())
}

/// Renders the attribute form with optional callbacks.
pub fn render_with_handlers(
    theme: &Theme,
    props: &AttributeDialogProps,
    handlers: AttributeDialogHandlers,
) -> impl IntoElement {
    let width = props.width.unwrap_or(theme.layout.palette_width);
    let mut panel = widgets::modal_panel(
        theme,
        ElementId::Name(SharedString::from(format!("{}-panel", props.id))),
    )
    .w(px(width))
    .child(render_header(theme, props, &handlers));
    if props.fields.is_empty() {
        panel = panel.child(
            div()
                .flex()
                .items_center()
                .justify_center()
                .p(px(space::S6))
                .child(widgets::empty_state(
                    theme,
                    props.labels.empty.clone(),
                    None,
                )),
        );
    } else {
        let mut body = div()
            .id(ElementId::Name(SharedString::from(format!(
                "{}-body",
                props.id
            ))))
            .flex()
            .flex_col()
            .gap(px(space::S3))
            .p(px(space::S4))
            .max_h(px(theme.layout.row * BODY_MAX_ROWS))
            .overflow_y_scroll();
        for (index, field) in props.fields.iter().enumerate() {
            body = body.child(render_field(theme, props, index, field, &handlers));
        }
        panel = panel.child(body);
    }
    panel.child(render_footer(theme, props, &handlers))
}

fn render_header(
    theme: &Theme,
    props: &AttributeDialogProps,
    handlers: &AttributeDialogHandlers,
) -> Div {
    let tokens = &theme.tokens;
    let mut text = div().flex().flex_col().gap(px(space::S0)).child(
        div()
            .text_size(px(theme.sizes.md))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(tokens.ink)
            .child(props.title.clone()),
    );
    if let Some(subtitle) = &props.subtitle {
        text = text.child(
            div()
                .text_size(px(theme.sizes.xs))
                .text_color(tokens.ink3)
                .child(subtitle.clone()),
        );
    }
    let mut close = widgets::icon_button_glyph(
        theme,
        ElementId::Name(SharedString::from(format!("{}-close", props.id))),
        "\u{00d7}",
        widgets::ButtonVariant::Ghost,
        widgets::ButtonSize::Sm,
        widgets::ControlState::new(),
        None,
    )
    .text_color(tokens.ink3);
    if let Some(callback) = &handlers.on_action {
        let callback = callback.clone();
        close = close.on_click(move |_, window, cx| {
            callback(
                &DialogAction {
                    action: DialogActionKind::Cancel,
                },
                window,
                cx,
            );
        });
    }
    let mut actions = div().flex().flex_row().items_center().gap(px(space::S1));
    if let Some(label) = props.help_label.as_ref().filter(|label| !label.is_empty()) {
        let mut help = widgets::button(
            theme,
            ElementId::Name(SharedString::from(format!("{}-help", props.id))),
            label.clone(),
            widgets::ButtonVariant::Ghost,
            widgets::ButtonSize::Sm,
            widgets::ControlState::new(),
            None,
        );
        if let Some(callback) = &handlers.on_help {
            let callback = callback.clone();
            help = help.on_click(move |_, window, cx| {
                callback(&HelpRequested, window, cx);
            });
        }
        actions = actions.child(help);
    }
    actions = actions.child(close);
    div()
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .gap(px(space::S3))
        .px(px(space::S4))
        .py(px(space::S3))
        .border_b_1()
        .border_color(tokens.line)
        .child(text)
        .child(actions)
}

fn render_field(
    theme: &Theme,
    props: &AttributeDialogProps,
    index: usize,
    field: &AttributeField,
    handlers: &AttributeDialogHandlers,
) -> Div {
    let tokens = &theme.tokens;
    let labels = &props.labels;
    let error = validate_field(field).err();
    let selected = props.selected == Some(index);
    let focused = props.focused == Some(index);
    let mut label_row = div()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(space::S1))
        .child(
            div()
                .text_size(px(theme.sizes.xs))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(if selected { tokens.accent } else { tokens.ink2 })
                .child(field.label.clone()),
        );
    if field.required {
        label_row = label_row.child(
            div()
                .text_size(px(theme.sizes.xs))
                .text_color(tokens.accent)
                .child("*"),
        );
    }
    if field.is_modified() {
        label_row = label_row.child(widgets::status_dot(
            theme,
            widgets::Tone::Info,
            space::S1 + space::S0,
        ));
    }
    if !field.read_only {
        let mut reset = widgets::icon_button_glyph(
            theme,
            ElementId::Name(SharedString::from(format!("{}-reset-{index}", props.id))),
            "\u{21ba}",
            widgets::ButtonVariant::Ghost,
            widgets::ButtonSize::Sm,
            widgets::ControlState::new(),
            None,
        )
        .text_color(tokens.ink3);
        if let Some(callback) = &handlers.on_field_reset {
            let callback = callback.clone();
            reset = reset.on_click(move |_, window, cx| {
                callback(&FieldReset { index }, window, cx);
            });
        }
        label_row = label_row.child(reset);
    }

    let control = render_control(
        theme,
        props,
        index,
        field,
        focused,
        error.is_some(),
        handlers,
    );
    let mut container = div()
        .flex()
        .flex_col()
        .gap(px(space::S1))
        .child(label_row)
        .child(control);
    if let Some(help) = &field.help {
        container = container.child(widgets::field_help(theme, help.clone()));
    }
    if let Some(error) = &error {
        let message = validation_message(error, labels);
        if !message.is_empty() {
            container = container.child(widgets::field_error(theme, message));
        }
    }
    container
}

fn render_control(
    theme: &Theme,
    props: &AttributeDialogProps,
    index: usize,
    field: &AttributeField,
    focused: bool,
    has_error: bool,
    handlers: &AttributeDialogHandlers,
) -> gpui::AnyElement {
    let tokens = &theme.tokens;
    let labels = &props.labels;
    let input_state = widgets::InputState {
        disabled: false,
        error: has_error,
    };
    let focus_click = |handlers: &AttributeDialogHandlers| {
        let callback = handlers.on_field_focused.clone();
        move |_: &gpui::ClickEvent, window: &mut gpui::Window, cx: &mut gpui::App| {
            if let Some(callback) = &callback {
                callback(&FieldFocused { index }, window, cx);
            }
        }
    };
    match (&field.kind, &field.value) {
        (AttributeKind::Text { placeholder }, AttributeValue::Text(value)) => {
            let mut input = widgets::input_container(
                theme,
                ElementId::Name(SharedString::from(format!("{}-field-{index}", props.id))),
                input_state,
                None,
            )
            .on_click(focus_click(handlers));
            if focused {
                input = input.border_color(tokens.focus);
            }
            if field.read_only {
                input = input.bg(tokens.surface).text_color(tokens.ink2);
            }
            if value.is_empty() {
                if let Some(placeholder) = placeholder {
                    input = input.child(widgets::input_placeholder(theme, placeholder.clone()));
                }
            } else {
                input = input.child(value.clone());
            }
            input.into_any_element()
        }
        (AttributeKind::Integer { .. }, AttributeValue::Integer(value)) => {
            let mut input = widgets::input_container(
                theme,
                ElementId::Name(SharedString::from(format!("{}-field-{index}", props.id))),
                input_state,
                None,
            )
            .on_click(focus_click(handlers));
            if focused {
                input = input.border_color(tokens.focus);
            }
            if field.read_only {
                input = input.bg(tokens.surface).text_color(tokens.ink2);
            }
            input
                .font_family(theme.fonts.mono.clone())
                .child(value.to_string())
                .into_any_element()
        }
        (AttributeKind::BitWidth { .. }, AttributeValue::BitWidth(value)) => {
            let mut input = widgets::input_container(
                theme,
                ElementId::Name(SharedString::from(format!("{}-field-{index}", props.id))),
                input_state,
                None,
            )
            .on_click(focus_click(handlers));
            if focused {
                input = input.border_color(tokens.focus);
            }
            if field.read_only {
                input = input.bg(tokens.surface).text_color(tokens.ink2);
            }
            input
                .font_family(theme.fonts.mono.clone())
                .child(value.to_string())
                .into_any_element()
        }
        (AttributeKind::Boolean, AttributeValue::Boolean(value)) => {
            let callback = handlers.on_field_changed.clone();
            let state = widgets::ControlState {
                disabled: field.read_only,
                selected: false,
            };
            widgets::switch(
                theme,
                ElementId::Name(SharedString::from(format!("{}-field-{index}", props.id))),
                *value,
                state,
                None,
                move |event, window, cx| {
                    if let Some(callback) = &callback {
                        callback(
                            &FieldChanged {
                                index,
                                value: AttributeValue::Boolean(event.0),
                            },
                            window,
                            cx,
                        );
                    }
                },
            )
            .into_any_element()
        }
        (AttributeKind::Choice { options }, AttributeValue::Choice(selected)) => {
            let mut row = div().flex().flex_row().flex_wrap().gap(px(space::S1));
            for (option_index, option) in options.iter().enumerate() {
                let is_selected = option_index == *selected;
                let mut button = widgets::button(
                    theme,
                    ElementId::Name(SharedString::from(format!(
                        "{}-field-{index}-opt-{option_index}",
                        props.id
                    ))),
                    option.clone(),
                    widgets::ButtonVariant::Pill,
                    widgets::ButtonSize::Sm,
                    widgets::ControlState {
                        disabled: field.read_only,
                        selected: is_selected,
                    },
                    None,
                );
                if !field.read_only {
                    let callback = handlers.on_field_changed.clone();
                    button = button.on_click(move |_, window, cx| {
                        if let Some(callback) = &callback {
                            callback(
                                &FieldChanged {
                                    index,
                                    value: AttributeValue::Choice(option_index),
                                },
                                window,
                                cx,
                            );
                        }
                    });
                }
                row = row.child(button);
            }
            if options.is_empty() {
                row = row.child(widgets::input_placeholder(theme, labels.empty.clone()));
            }
            row.into_any_element()
        }
        (AttributeKind::Color, AttributeValue::Color(value)) => {
            let swatch_color = parse_color(value).ok();
            let mut input = widgets::input_container(
                theme,
                ElementId::Name(SharedString::from(format!("{}-field-{index}", props.id))),
                input_state,
                None,
            )
            .on_click(focus_click(handlers));
            if focused {
                input = input.border_color(tokens.focus);
            }
            if field.read_only {
                input = input.bg(tokens.surface).text_color(tokens.ink2);
            }
            let swatch = div()
                .flex_shrink_0()
                .size(px(space::S4))
                .rounded(px(theme.radii.xs))
                .border_1()
                .border_color(tokens.line_control)
                .bg(swatch_color.unwrap_or_else(|| transparent(tokens.raised)));
            input
                .child(swatch)
                .font_family(theme.fonts.mono.clone())
                .child(value.clone())
                .into_any_element()
        }
        (AttributeKind::Code { language }, AttributeValue::Code(value)) => {
            let mut preview = div()
                .id(ElementId::Name(SharedString::from(format!(
                    "{}-field-{index}",
                    props.id
                ))))
                .flex()
                .flex_col()
                .gap(px(space::S0))
                .p(px(space::S2))
                .max_h(px(theme.layout.row * CODE_PREVIEW_ROWS))
                .overflow_y_scroll()
                .rounded(px(theme.radii.sm))
                .border_1()
                .border_color(if has_error {
                    tokens.err
                } else if focused {
                    tokens.focus
                } else {
                    tokens.line_control
                })
                .bg(tokens.raised)
                .font_family(theme.fonts.mono.clone())
                .text_size(px(theme.sizes.xs))
                .line_height(relative(1.5))
                .on_click(focus_click(handlers));
            if value.is_empty() {
                preview = preview.child(widgets::input_placeholder(theme, labels.empty.clone()));
            } else {
                for line in value.lines() {
                    let runs: Vec<TextRun> = tokenize_line(line, *language)
                        .into_iter()
                        .map(|token| TextRun {
                            len: token.end - token.start,
                            font: gpui::Font {
                                weight: FontWeight::MEDIUM,
                                ..font(theme.fonts.mono.clone())
                            },
                            color: Hsla::from(token_color(theme, token.kind)),
                            background_color: None,
                            underline: None,
                            strikethrough: None,
                        })
                        .collect();
                    preview = preview.child(
                        div()
                            .whitespace_nowrap()
                            .child(StyledText::new(line.to_owned()).with_runs(runs)),
                    );
                }
            }
            preview.into_any_element()
        }
        (AttributeKind::File { .. }, AttributeValue::File(value)) => {
            let mut input = widgets::input_container(
                theme,
                ElementId::Name(SharedString::from(format!("{}-field-{index}", props.id))),
                input_state,
                None,
            )
            .on_click(focus_click(handlers));
            if focused {
                input = input.border_color(tokens.focus);
            }
            if field.read_only {
                input = input.bg(tokens.surface).text_color(tokens.ink2);
            }
            if value.is_empty() {
                input = input.child(widgets::input_placeholder(theme, labels.empty.clone()));
            } else {
                input = input
                    .font_family(theme.fonts.mono.clone())
                    .child(value.clone());
            }
            let mut row = div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(space::S2))
                .child(input);
            if !field.read_only && !labels.browse.is_empty() {
                let mut browse = widgets::button(
                    theme,
                    ElementId::Name(SharedString::from(format!(
                        "{}-field-{index}-browse",
                        props.id
                    ))),
                    labels.browse.clone(),
                    widgets::ButtonVariant::Secondary,
                    widgets::ButtonSize::Sm,
                    widgets::ControlState::new(),
                    None,
                );
                if let Some(callback) = &handlers.on_field_action {
                    let callback = callback.clone();
                    browse = browse.on_click(move |_, window, cx| {
                        callback(
                            &FieldAction {
                                index,
                                action: FieldActionKind::Browse,
                            },
                            window,
                            cx,
                        );
                    });
                }
                row = row.child(browse);
            }
            row.into_any_element()
        }
        (AttributeKind::Data { .. }, AttributeValue::Data(bytes)) => {
            let mut row = div().flex().flex_row().items_center().gap(px(space::S2));
            let preview_text = format_value(&AttributeValue::Data(bytes.clone()));
            let mut preview = widgets::input_container(
                theme,
                ElementId::Name(SharedString::from(format!("{}-field-{index}", props.id))),
                input_state,
                None,
            )
            .on_click(focus_click(handlers));
            if focused {
                preview = preview.border_color(tokens.focus);
            }
            if field.read_only {
                preview = preview.bg(tokens.surface).text_color(tokens.ink2);
            }
            if preview_text.is_empty() {
                preview = preview.child(widgets::input_placeholder(theme, labels.empty.clone()));
            } else {
                preview = preview
                    .font_family(theme.fonts.mono.clone())
                    .child(preview_text);
            }
            row = row.child(preview);
            if !field.read_only && !labels.edit.is_empty() {
                let mut edit = widgets::button(
                    theme,
                    ElementId::Name(SharedString::from(format!(
                        "{}-field-{index}-edit",
                        props.id
                    ))),
                    labels.edit.clone(),
                    widgets::ButtonVariant::Secondary,
                    widgets::ButtonSize::Sm,
                    widgets::ControlState::new(),
                    None,
                );
                if let Some(callback) = &handlers.on_field_action {
                    let callback = callback.clone();
                    edit = edit.on_click(move |_, window, cx| {
                        callback(
                            &FieldAction {
                                index,
                                action: FieldActionKind::EditData,
                            },
                            window,
                            cx,
                        );
                    });
                }
                row = row.child(edit);
            }
            row.into_any_element()
        }
        (AttributeKind::MultiSelect { options }, AttributeValue::MultiSelect(selected)) => {
            let mut column = div().flex().flex_col().gap(px(space::S1));
            for (option_index, option) in options.iter().enumerate() {
                let checked = selected.contains(&option_index);
                let callback = handlers.on_field_changed.clone();
                let current = selected.clone();
                let state = widgets::ControlState {
                    disabled: field.read_only,
                    selected: checked,
                };
                column = column.child(widgets::checkbox_row(
                    theme,
                    ElementId::Name(SharedString::from(format!(
                        "{}-field-{index}-opt-{option_index}",
                        props.id
                    ))),
                    option.clone(),
                    checked,
                    false,
                    state,
                    None,
                    move |event, window, cx| {
                        if let Some(callback) = &callback {
                            let mut next = current.clone();
                            if event.0 {
                                if !next.contains(&option_index) {
                                    next.push(option_index);
                                    next.sort_unstable();
                                }
                            } else {
                                next.retain(|item| *item != option_index);
                            }
                            callback(
                                &FieldChanged {
                                    index,
                                    value: AttributeValue::MultiSelect(next),
                                },
                                window,
                                cx,
                            );
                        }
                    },
                ));
            }
            if options.is_empty() {
                column = column.child(widgets::input_placeholder(theme, labels.empty.clone()));
            }
            column.into_any_element()
        }
        (AttributeKind::InverterConfig { options }, AttributeValue::InverterConfig(selected)) => {
            let mut column = div().flex().flex_col().gap(px(space::S1));
            for option in options.iter() {
                let checked = selected.iter().any(|name| name == option);
                let callback = handlers.on_field_changed.clone();
                let current = selected.clone();
                let name = option.clone();
                let state = widgets::ControlState {
                    disabled: field.read_only,
                    selected: checked,
                };
                column = column.child(widgets::checkbox_row(
                    theme,
                    ElementId::Name(SharedString::from(format!(
                        "{}-field-{index}-inv-{option}",
                        props.id
                    ))),
                    option.clone(),
                    checked,
                    false,
                    state,
                    None,
                    move |event, window, cx| {
                        if let Some(callback) = &callback {
                            let mut next = current.clone();
                            if event.0 {
                                if !next.contains(&name) {
                                    next.push(name.clone());
                                }
                            } else {
                                next.retain(|item| item != &name);
                            }
                            callback(
                                &FieldChanged {
                                    index,
                                    value: AttributeValue::InverterConfig(next),
                                },
                                window,
                                cx,
                            );
                        }
                    },
                ));
            }
            if options.is_empty() {
                column = column.child(widgets::input_placeholder(theme, labels.empty.clone()));
            }
            column.into_any_element()
        }
        _ => widgets::input_container(
            theme,
            ElementId::Name(SharedString::from(format!("{}-field-{index}", props.id))),
            widgets::InputState {
                disabled: true,
                error: has_error,
            },
            None,
        )
        .child(format_value(&field.value))
        .into_any_element(),
    }
}

fn render_footer(
    theme: &Theme,
    props: &AttributeDialogProps,
    handlers: &AttributeDialogHandlers,
) -> Div {
    let labels = &props.labels;
    let mut footer = widgets::modal_footer(theme);
    if !labels.reset_all.is_empty() {
        let mut reset = widgets::button(
            theme,
            ElementId::Name(SharedString::from(format!("{}-reset-all", props.id))),
            labels.reset_all.clone(),
            widgets::ButtonVariant::Ghost,
            widgets::ButtonSize::Sm,
            widgets::ControlState::new(),
            None,
        );
        if let Some(callback) = &handlers.on_action {
            let callback = callback.clone();
            reset = reset.on_click(move |_, window, cx| {
                callback(
                    &DialogAction {
                        action: DialogActionKind::ResetAll,
                    },
                    window,
                    cx,
                );
            });
        }
        footer = footer.child(reset);
    }
    if !labels.cancel.is_empty() {
        let mut cancel = widgets::button(
            theme,
            ElementId::Name(SharedString::from(format!("{}-cancel", props.id))),
            labels.cancel.clone(),
            widgets::ButtonVariant::Secondary,
            widgets::ButtonSize::Sm,
            widgets::ControlState::new(),
            None,
        );
        if let Some(callback) = &handlers.on_action {
            let callback = callback.clone();
            cancel = cancel.on_click(move |_, window, cx| {
                callback(
                    &DialogAction {
                        action: DialogActionKind::Cancel,
                    },
                    window,
                    cx,
                );
            });
        }
        footer = footer.child(cancel);
    }
    if !labels.ok.is_empty() {
        let mut ok = widgets::button(
            theme,
            ElementId::Name(SharedString::from(format!("{}-ok", props.id))),
            labels.ok.clone(),
            widgets::ButtonVariant::Primary,
            widgets::ButtonSize::Sm,
            widgets::ControlState::new(),
            None,
        );
        if let Some(callback) = &handlers.on_action {
            let callback = callback.clone();
            ok = ok.on_click(move |_, window, cx| {
                callback(
                    &DialogAction {
                        action: DialogActionKind::Ok,
                    },
                    window,
                    cx,
                );
            });
        }
        footer = footer.child(ok);
    }
    footer
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tokens::ThemeId;

    fn text_field(required: bool) -> AttributeField {
        let mut field = AttributeField::new(
            "label",
            "Label",
            AttributeKind::Text { placeholder: None },
            AttributeValue::Text(String::new()),
        );
        field.required = required;
        field
    }

    #[test]
    fn defaults_for_every_kind() {
        assert_eq!(
            default_for_kind(&AttributeKind::Text { placeholder: None }),
            AttributeValue::Text(String::new())
        );
        assert_eq!(
            default_for_kind(&AttributeKind::Integer {
                min: Some(2),
                max: Some(8),
                step: 1
            }),
            AttributeValue::Integer(2)
        );
        assert_eq!(
            default_for_kind(&AttributeKind::Integer {
                min: Some(-4),
                max: Some(-1),
                step: 1
            }),
            AttributeValue::Integer(-1)
        );
        assert_eq!(
            default_for_kind(&AttributeKind::Integer {
                min: None,
                max: None,
                step: 1
            }),
            AttributeValue::Integer(0)
        );
        assert_eq!(
            default_for_kind(&AttributeKind::Boolean),
            AttributeValue::Boolean(false)
        );
        assert_eq!(
            default_for_kind(&AttributeKind::Choice {
                options: vec!["a".to_owned()]
            }),
            AttributeValue::Choice(0)
        );
        assert_eq!(
            default_for_kind(&AttributeKind::BitWidth { min: 1, max: 64 }),
            AttributeValue::BitWidth(1)
        );
        assert_eq!(
            default_for_kind(&AttributeKind::Color),
            AttributeValue::Color(String::new())
        );
        assert_eq!(
            default_for_kind(&AttributeKind::Code {
                language: HdlLanguage::Verilog
            }),
            AttributeValue::Code(String::new())
        );
        assert_eq!(
            default_for_kind(&AttributeKind::File {
                filter: "*.hex".to_owned()
            }),
            AttributeValue::File(String::new())
        );
        assert_eq!(
            default_for_kind(&AttributeKind::Data {
                word_size: super::super::data_editor::WordSize::Bits8
            }),
            AttributeValue::Data(Vec::new())
        );
        assert_eq!(
            default_for_kind(&AttributeKind::MultiSelect {
                options: vec!["x".to_owned()]
            }),
            AttributeValue::MultiSelect(Vec::new())
        );
        assert_eq!(
            default_for_kind(&AttributeKind::InverterConfig {
                options: vec!["In_1".to_owned()]
            }),
            AttributeValue::InverterConfig(Vec::new())
        );
    }

    #[test]
    fn validation_rules() {
        assert_eq!(
            validate_field(&text_field(true)),
            Err(ValidationError::Required)
        );
        assert_eq!(validate_field(&text_field(false)), Ok(()));
        let mut filled = text_field(true);
        filled.value = AttributeValue::Text("ok".to_owned());
        assert_eq!(validate_field(&filled), Ok(()));

        let int_field = AttributeField::new(
            "n",
            "N",
            AttributeKind::Integer {
                min: Some(0),
                max: Some(10),
                step: 1,
            },
            AttributeValue::Integer(11),
        );
        assert_eq!(
            validate_field(&int_field),
            Err(ValidationError::OutOfRange {
                min: Some(0),
                max: Some(10)
            })
        );
        let mut ok_int = int_field.clone();
        ok_int.value = AttributeValue::Integer(10);
        assert_eq!(validate_field(&ok_int), Ok(()));

        let bits = AttributeField::new(
            "bits",
            "Bits",
            AttributeKind::BitWidth { min: 1, max: 8 },
            AttributeValue::BitWidth(9),
        );
        assert_eq!(
            validate_field(&bits),
            Err(ValidationError::InvalidBitWidth { min: 1, max: 8 })
        );

        let choice = AttributeField::new(
            "mode",
            "Mode",
            AttributeKind::Choice {
                options: vec!["a".to_owned(), "b".to_owned()],
            },
            AttributeValue::Choice(2),
        );
        assert_eq!(validate_field(&choice), Err(ValidationError::InvalidChoice));

        let color = AttributeField::new(
            "color",
            "Color",
            AttributeKind::Color,
            AttributeValue::Color("#12GG34".to_owned()),
        );
        assert_eq!(validate_field(&color), Err(ValidationError::InvalidColor));
        let mut ok_color = color.clone();
        ok_color.value = AttributeValue::Color("#B83A24".to_owned());
        assert_eq!(validate_field(&ok_color), Ok(()));
        let mut empty_color = color.clone();
        empty_color.value = AttributeValue::Color(String::new());
        assert_eq!(validate_field(&empty_color), Ok(()));
        empty_color.required = true;
        assert_eq!(validate_field(&empty_color), Err(ValidationError::Required));

        let multi = AttributeField::new(
            "pins",
            "Pins",
            AttributeKind::MultiSelect {
                options: vec!["a".to_owned(), "b".to_owned()],
            },
            AttributeValue::MultiSelect(vec![0, 2]),
        );
        assert_eq!(
            validate_field(&multi),
            Err(ValidationError::InvalidMultiSelect)
        );
        let mut ok_multi = multi.clone();
        ok_multi.value = AttributeValue::MultiSelect(vec![0, 1]);
        assert_eq!(validate_field(&ok_multi), Ok(()));
        ok_multi.required = true;
        ok_multi.value = AttributeValue::MultiSelect(Vec::new());
        assert_eq!(validate_field(&ok_multi), Err(ValidationError::Required));

        let mismatch = AttributeField::new(
            "x",
            "X",
            AttributeKind::Boolean,
            AttributeValue::Text("no".to_owned()),
        );
        assert_eq!(
            validate_field(&mismatch),
            Err(ValidationError::TypeMismatch)
        );
    }

    #[test]
    fn validate_fields_collects_errors() {
        let fields = vec![
            text_field(true),
            AttributeField::new(
                "n",
                "N",
                AttributeKind::Integer {
                    min: Some(0),
                    max: Some(1),
                    step: 1,
                },
                AttributeValue::Integer(5),
            ),
            AttributeField::new(
                "b",
                "B",
                AttributeKind::Boolean,
                AttributeValue::Boolean(true),
            ),
        ];
        let errors = validate_fields(&fields);
        assert_eq!(errors.len(), 2);
        assert_eq!(errors[0].0, 0);
        assert_eq!(errors[1].0, 1);
    }

    #[test]
    fn integer_helpers() {
        assert_eq!(clamp_integer(5, Some(0), Some(3)), 3);
        assert_eq!(clamp_integer(-5, Some(0), Some(3)), 0);
        assert_eq!(clamp_integer(2, None, None), 2);
        assert_eq!(parse_integer(" 42 "), Ok(42));
        assert_eq!(parse_integer("-7"), Ok(-7));
        assert_eq!(parse_integer("x"), Err(()));
        assert_eq!(next_choice(0, 3), 1);
        assert_eq!(next_choice(2, 3), 0);
        assert_eq!(next_choice(0, 0), 0);
    }

    #[test]
    fn multi_select_toggling() {
        assert_eq!(toggle_multi(&[], 2, 4), vec![2]);
        assert_eq!(toggle_multi(&[2], 0, 4), vec![0, 2]);
        assert_eq!(toggle_multi(&[0, 2], 2, 4), vec![0]);
        assert_eq!(toggle_multi(&[0, 2], 9, 4), vec![0, 2]);
    }

    #[test]
    fn modified_and_reset_value() {
        let mut field = AttributeField::new(
            "n",
            "N",
            AttributeKind::Integer {
                min: Some(0),
                max: Some(10),
                step: 1,
            },
            AttributeValue::Integer(5),
        )
        .with_default(AttributeValue::Integer(1));
        assert!(field.is_modified());
        assert_eq!(field.reset_value(), AttributeValue::Integer(1));
        field.value = AttributeValue::Integer(1);
        assert!(!field.is_modified());
        let no_default = text_field(false);
        assert!(!no_default.is_modified());
        assert_eq!(
            no_default.reset_value(),
            AttributeValue::Text(String::new())
        );
    }

    #[test]
    fn value_formatting() {
        assert_eq!(format_value(&AttributeValue::Integer(42)), "42");
        assert_eq!(format_value(&AttributeValue::Boolean(true)), "1");
        assert_eq!(format_value(&AttributeValue::Boolean(false)), "0");
        assert_eq!(format_value(&AttributeValue::BitWidth(8)), "8");
        assert_eq!(
            format_value(&AttributeValue::Data(vec![0xDE, 0xAD, 0xBE, 0xEF])),
            "DE AD BE EF"
        );
        assert_eq!(
            format_value(&AttributeValue::MultiSelect(vec![0, 2])),
            "0, 2"
        );
    }

    #[test]
    fn validation_messages_use_labels() {
        let labels = AttributeDialogLabels {
            error_required: "required".to_owned(),
            error_range: "range".to_owned(),
            error_choice: "choice".to_owned(),
            error_bitwidth: "bits".to_owned(),
            error_color: "color".to_owned(),
            error_multiselect: "multi".to_owned(),
            error_inverter: "inverter".to_owned(),
            error_type: "type".to_owned(),
            ..AttributeDialogLabels::default()
        };
        assert_eq!(
            validation_message(&ValidationError::Required, &labels),
            "required"
        );
        assert_eq!(
            validation_message(
                &ValidationError::OutOfRange {
                    min: None,
                    max: None
                },
                &labels
            ),
            "range"
        );
        assert_eq!(
            validation_message(&ValidationError::InvalidColor, &labels),
            "color"
        );
        assert_eq!(
            validation_message(&ValidationError::InvalidInverterConfig, &labels),
            "inverter"
        );
    }

    #[test]
    fn key_metadata_selects_typed_editors() {
        let pins = vec!["In_1".to_owned(), "In_2".to_owned()];
        assert_eq!(
            kind_for_key("Bits", &pins),
            AttributeKind::BitWidth { min: 1, max: 64 }
        );
        assert_eq!(
            kind_for_key("AddrBits", &pins),
            AttributeKind::BitWidth { min: 1, max: 32 }
        );
        assert_eq!(
            kind_for_key("Inputs", &pins),
            AttributeKind::Integer {
                min: None,
                max: None,
                step: 1
            }
        );
        assert_eq!(kind_for_key("isHighZ", &pins), AttributeKind::Boolean);
        assert_eq!(kind_for_key("Color", &pins), AttributeKind::Color);
        assert_eq!(
            kind_for_key("Label", &pins),
            AttributeKind::Text { placeholder: None }
        );
        assert_eq!(
            kind_for_key("inverterConfig", &pins),
            AttributeKind::InverterConfig {
                options: pins.clone()
            }
        );
        assert_eq!(
            kind_for_key("Data", &pins),
            AttributeKind::Data {
                word_size: WordSize::Bits8
            }
        );
        assert_eq!(
            kind_for_key("rotation", &pins),
            AttributeKind::Choice {
                options: vec![
                    "0".to_owned(),
                    "90".to_owned(),
                    "180".to_owned(),
                    "270".to_owned()
                ]
            }
        );
        assert_eq!(
            kind_for_key("GenericCode", &pins),
            AttributeKind::Code {
                language: HdlLanguage::Generic
            }
        );
        assert_eq!(
            kind_for_key("romFile", &pins),
            AttributeKind::File {
                filter: "*.hex, *.bin, *.txt, *.v, *.vhd, *.dig".to_owned()
            }
        );
        assert_eq!(
            kind_for_key("Selector Bits", &pins),
            AttributeKind::Integer {
                min: Some(1),
                max: Some(8),
                step: 1
            }
        );
        assert_eq!(
            kind_for_key("UnknownKey", &pins),
            AttributeKind::Text { placeholder: None }
        );
    }

    #[test]
    fn key_defaults_follow_metadata() {
        let bits = kind_for_key("Bits", &[]);
        assert_eq!(
            default_value_for_key("Bits", &bits),
            AttributeValue::BitWidth(1)
        );
        let inputs = kind_for_key("Inputs", &[]);
        assert_eq!(
            default_value_for_key("Inputs", &inputs),
            AttributeValue::Integer(2)
        );
        let value = kind_for_key("Value", &[]);
        assert_eq!(
            default_value_for_key("Value", &value),
            AttributeValue::Integer(1)
        );
        let color = kind_for_key("Color", &[]);
        assert_eq!(
            default_value_for_key("Color", &color),
            AttributeValue::Color("#FF0000".to_owned())
        );
        let highz = kind_for_key("isHighZ", &[]);
        assert_eq!(
            default_value_for_key("isHighZ", &highz),
            AttributeValue::Boolean(false)
        );
        let invert = kind_for_key("invertOutput", &[]);
        assert_eq!(
            default_value_for_key("invertOutput", &invert),
            AttributeValue::Boolean(true)
        );
        let splitting = kind_for_key("Input Splitting", &[]);
        assert_eq!(
            default_value_for_key("Input Splitting", &splitting),
            AttributeValue::Text("4,4".to_owned())
        );
        let inverter = kind_for_key("inverterConfig", &["In_1".to_owned()]);
        assert_eq!(
            default_value_for_key("inverterConfig", &inverter),
            AttributeValue::InverterConfig(Vec::new())
        );
        let rotation = kind_for_key("rotation", &[]);
        assert_eq!(
            default_value_for_key("rotation", &rotation),
            AttributeValue::Choice(0)
        );
    }

    #[test]
    fn inverter_config_validation_and_formatting() {
        let options = vec!["In_1".to_owned(), "In_2".to_owned()];
        let mut field = AttributeField::new(
            "inverterConfig",
            "inverterConfig",
            AttributeKind::InverterConfig {
                options: options.clone(),
            },
            AttributeValue::InverterConfig(vec!["In_1".to_owned()]),
        );
        assert_eq!(validate_field(&field), Ok(()));
        field.value = AttributeValue::InverterConfig(vec!["In_9".to_owned()]);
        assert_eq!(
            validate_field(&field),
            Err(ValidationError::InvalidInverterConfig)
        );
        field.value = AttributeValue::InverterConfig(Vec::new());
        assert_eq!(validate_field(&field), Ok(()));
        field.required = true;
        assert_eq!(validate_field(&field), Err(ValidationError::Required));
        assert_eq!(
            format_value(&AttributeValue::InverterConfig(vec![
                "In_1".to_owned(),
                "In_2".to_owned()
            ])),
            "In_1, In_2"
        );
        // An empty option list accepts any stored pin name.
        let open = AttributeField::new(
            "inverterConfig",
            "inverterConfig",
            AttributeKind::InverterConfig {
                options: Vec::new(),
            },
            AttributeValue::InverterConfig(vec!["In_9".to_owned()]),
        );
        assert_eq!(validate_field(&open), Ok(()));
    }

    #[test]
    fn labels_use_i18n_defaults() {
        let zh = AttributeDialogLabels::from_lang(Language::Zh);
        assert_eq!(zh.ok, t(Language::Zh, "dialog.ok"));
        assert_eq!(zh.cancel, t(Language::Zh, "dialog.cancel"));
        assert_eq!(zh.empty, t(Language::Zh, "palette.empty"));
        let en = AttributeDialogLabels::from_lang(Language::En);
        assert_eq!(en.ok, t(Language::En, "dialog.ok"));
        assert_eq!(en.cancel, t(Language::En, "dialog.cancel"));
    }

    #[test]
    fn theme_is_available_for_render_tests() {
        let theme = Theme::from_id(ThemeId::ClearLight);
        assert!(theme.layout.palette_width > 0.0);
    }
}
