//! Circuit properties dialog (FILE-02).
//!
//! Edits the circuit-level `<attributes>` block: shape type, width,
//! description, background colour, locked mode, preload program, measurement
//! ordering and ROM list.  [`CircuitProps::changes`] computes the minimal set
//! of attribute updates so untouched attributes (including unknown ones) stay
//! verbatim in the `.dig` file.

use std::collections::BTreeMap;

use digital_core::attrs::{AttrValue, Attrs};
use digital_formats::CircuitData;
use digital_ui::widgets::{self, ButtonSize, ButtonVariant, ControlState, space};
use digital_ui::{Language, Theme, t};
use gpui::{
    Context, Div, Entity, EventEmitter, Focusable, FontWeight, KeyDownEvent, ParentElement, Render,
    SharedString, Subscription, Window, div, prelude::*, px,
};

use crate::document::SchematicDocument;
use crate::skin;
use crate::text_input::{TextInput, TextInputEvent};

/// Dialog width as a fraction of `layout.palette_width`.
const PROPS_DIALOG_SCALE: f32 = 0.95;

/// Shape types offered for nested circuits (Java `CustomCircuitShapeType`).
pub const SHAPE_TYPES: [&str; 6] = ["DEFAULT", "SIMPLE", "DIL", "LAYOUT", "MINIMIZED", "CUSTOM"];

/// Editable circuit-level attributes.
#[derive(Clone, Debug, PartialEq)]
pub struct CircuitProps {
    pub shape_type: String,
    pub width: String,
    pub description: String,
    pub background_color: String,
    pub locked: bool,
    pub preload_program: bool,
    pub preload_program_file: String,
    pub big_endian: bool,
    pub measurement_ordering: String,
    pub rom_list: String,
    original: BTreeMap<String, String>,
}

fn empty_circuit() -> CircuitData {
    CircuitData {
        version: "1".to_string(),
        attributes: Attrs::new(),
        elements: Vec::new(),
        wires: Vec::new(),
        origin: None,
    }
}

impl Default for CircuitProps {
    fn default() -> Self {
        Self::from_circuit(&empty_circuit())
    }
}

fn norm(value: &str) -> String {
    value.trim().to_string()
}

impl CircuitProps {
    /// Reads the editable fields from a circuit's attributes.
    pub fn from_circuit(circuit: &CircuitData) -> Self {
        let a = &circuit.attributes;
        let shape_type = {
            let raw = a.string_or("shapeType", "DEFAULT");
            let up = raw.trim().to_ascii_uppercase();
            if SHAPE_TYPES.contains(&up.as_str()) {
                up
            } else {
                "DEFAULT".to_string()
            }
        };
        let width = a.int_or("Width", 3).to_string();
        let description = a.string("Description");
        let background_color = a.string("backgroundColor");
        let locked = a.bool_or("lockedMode", false);
        let preload_program = a.bool_or("preloadProgram", false);
        let preload_program_file = a.string("preloadProgramFile");
        let big_endian = a.bool_or("bigEndian", false);
        let measurement_ordering = a.string("measurementOrdering");
        let rom_list = a.string("romList");
        let mut props = Self {
            shape_type,
            width,
            description,
            background_color,
            locked,
            preload_program,
            preload_program_file,
            big_endian,
            measurement_ordering,
            rom_list,
            original: BTreeMap::new(),
        };
        props.original = props.current_map();
        props
    }

    fn current_map(&self) -> BTreeMap<String, String> {
        let mut map = BTreeMap::new();
        map.insert("shapeType".to_string(), self.shape_type.clone());
        map.insert("Width".to_string(), norm(&self.width));
        map.insert("Description".to_string(), self.description.clone());
        map.insert("backgroundColor".to_string(), self.background_color.clone());
        map.insert("lockedMode".to_string(), self.locked.to_string());
        map.insert(
            "preloadProgram".to_string(),
            self.preload_program.to_string(),
        );
        map.insert(
            "preloadProgramFile".to_string(),
            self.preload_program_file.clone(),
        );
        map.insert("bigEndian".to_string(), self.big_endian.to_string());
        map.insert(
            "measurementOrdering".to_string(),
            self.measurement_ordering.clone(),
        );
        map.insert("romList".to_string(), self.rom_list.clone());
        map
    }

    /// Attribute updates needed to persist the current edits: `Some(value)`
    /// sets the attribute, `None` removes it (empty value / default).
    pub fn changes(&self) -> Vec<(String, Option<AttrValue>)> {
        let current = self.current_map();
        let mut out = Vec::new();
        for (key, value) in current {
            let before = self.original.get(&key).cloned().unwrap_or_default();
            if value == before {
                continue;
            }
            let update = match key.as_str() {
                "shapeType" => {
                    if value == "DEFAULT" {
                        None
                    } else {
                        Some(AttrValue::Text(value))
                    }
                }
                "Width" => {
                    if value.is_empty() || value == "3" {
                        None
                    } else {
                        Some(AttrValue::Text(value))
                    }
                }
                "lockedMode" | "preloadProgram" | "bigEndian" => {
                    if value == "false" {
                        None
                    } else {
                        Some(AttrValue::Text(value))
                    }
                }
                _ => {
                    if value.is_empty() {
                        None
                    } else {
                        Some(AttrValue::Text(value))
                    }
                }
            };
            out.push((key, update));
        }
        out
    }

    /// True when any field differs from the loaded circuit.
    pub fn is_dirty(&self) -> bool {
        !self.changes().is_empty()
    }

    /// Applies the pending edits to `doc`; returns the number of attributes
    /// written or removed.
    pub fn apply(&self, doc: &mut SchematicDocument) -> Result<usize, String> {
        let changes = self.changes();
        for (key, value) in &changes {
            match value {
                Some(v) => doc.set_circuit_attribute(key, v.clone())?,
                None => doc.remove_circuit_attribute(key)?,
            }
        }
        Ok(changes.len())
    }

    /// Parsed width (clamped to the Java minimum of 2).
    pub fn width_value(&self) -> i64 {
        self.width.trim().parse::<i64>().unwrap_or(3).max(2)
    }
}

/// Events emitted by [`CircuitPropsDialog`].
#[derive(Clone, Debug, PartialEq)]
pub enum CircuitPropsEvent {
    Close,
    Apply {
        changes: Vec<(String, Option<AttrValue>)>,
    },
}

/// Modal circuit-properties dialog.
pub struct CircuitPropsDialog {
    lang: Language,
    props: CircuitProps,
    shape_type: String,
    width_input: Entity<TextInput>,
    description_input: Entity<TextInput>,
    background_input: Entity<TextInput>,
    preload_input: Entity<TextInput>,
    ordering_input: Entity<TextInput>,
    rom_list_input: Entity<TextInput>,
    _subs: Vec<Subscription>,
}

impl EventEmitter<CircuitPropsEvent> for CircuitPropsDialog {}

impl Focusable for CircuitPropsDialog {
    fn focus_handle(&self, cx: &gpui::App) -> gpui::FocusHandle {
        self.description_input.read(cx).focus_handle(cx)
    }
}

impl CircuitPropsDialog {
    pub fn new(lang: Language, circuit: &CircuitData, cx: &mut Context<Self>) -> Self {
        let props = CircuitProps::from_circuit(circuit);
        let mut subs = Vec::new();
        let width_input = Self::text_field(
            cx,
            &mut subs,
            t(lang, "circuit_props.width"),
            &props.width,
            |this, text| this.props.width = text.to_string(),
        );
        let description_input = Self::text_field(
            cx,
            &mut subs,
            t(lang, "circuit_props.description"),
            &props.description,
            |this, text| this.props.description = text.to_string(),
        );
        let background_input = Self::text_field(
            cx,
            &mut subs,
            t(lang, "circuit_props.background"),
            &props.background_color,
            |this, text| this.props.background_color = text.to_string(),
        );
        let preload_input = Self::text_field(
            cx,
            &mut subs,
            t(lang, "circuit_props.preload_file"),
            &props.preload_program_file,
            |this, text| this.props.preload_program_file = text.to_string(),
        );
        let ordering_input = Self::text_field(
            cx,
            &mut subs,
            t(lang, "circuit_props.measurement_ordering"),
            &props.measurement_ordering,
            |this, text| this.props.measurement_ordering = text.to_string(),
        );
        let rom_list_input = Self::text_field(
            cx,
            &mut subs,
            t(lang, "circuit_props.rom_list"),
            &props.rom_list,
            |this, text| this.props.rom_list = text.to_string(),
        );
        let shape_type = props.shape_type.clone();
        cx.notify();
        Self {
            lang,
            props,
            shape_type,
            width_input,
            description_input,
            background_input,
            preload_input,
            ordering_input,
            rom_list_input,
            _subs: subs,
        }
    }

    fn text_field(
        cx: &mut Context<Self>,
        subs: &mut Vec<Subscription>,
        placeholder: &str,
        initial: &str,
        set: fn(&mut Self, &str),
    ) -> Entity<TextInput> {
        let placeholder = placeholder.to_string();
        let initial = initial.to_string();
        let input = cx.new(|cx| {
            let mut input = TextInput::new(placeholder, cx);
            input.set_value(&initial, cx);
            input
        });
        let sub = cx.subscribe(
            &input,
            move |this: &mut Self, _input, event: &TextInputEvent, cx| {
                if let TextInputEvent::Changed(text) = event {
                    set(this, text);
                    cx.notify();
                }
            },
        );
        subs.push(sub);
        input
    }

    pub fn props(&self) -> &CircuitProps {
        &self.props
    }

    pub fn set_language(&mut self, lang: Language, cx: &mut Context<Self>) {
        self.lang = lang;
        cx.notify();
    }

    pub fn set_shape_type(&mut self, shape_type: &str, cx: &mut Context<Self>) {
        let up = shape_type.trim().to_ascii_uppercase();
        if SHAPE_TYPES.contains(&up.as_str()) {
            self.shape_type = up.clone();
            self.props.shape_type = up;
            cx.notify();
        }
    }

    pub fn toggle_locked(&mut self, cx: &mut Context<Self>) {
        self.props.locked = !self.props.locked;
        cx.notify();
    }

    pub fn toggle_preload(&mut self, cx: &mut Context<Self>) {
        self.props.preload_program = !self.props.preload_program;
        cx.notify();
    }

    pub fn toggle_big_endian(&mut self, cx: &mut Context<Self>) {
        self.props.big_endian = !self.props.big_endian;
        cx.notify();
    }

    pub fn submit(&mut self, cx: &mut Context<Self>) {
        let changes = self.props.changes();
        cx.emit(CircuitPropsEvent::Apply { changes });
    }

    fn on_key_down(&mut self, event: &KeyDownEvent, _window: &mut Window, cx: &mut Context<Self>) {
        match event.keystroke.key.as_str() {
            "escape" => {
                cx.stop_propagation();
                cx.emit(CircuitPropsEvent::Close);
            }
            "enter" | "return" => {
                cx.stop_propagation();
                self.submit(cx);
            }
            _ => {}
        }
    }

    fn render_shape_row(&self, theme: &Theme, cx: &mut Context<Self>) -> Div {
        let tokens = &theme.tokens;
        let mut row = div().flex().flex_row().flex_wrap().gap(px(space::S1));
        for shape in SHAPE_TYPES {
            let selected = self.shape_type == shape;
            let key = match shape {
                "DEFAULT" => "circuit_props.shape_default",
                "SIMPLE" => "circuit_props.shape_simple",
                "DIL" => "circuit_props.shape_dil",
                "LAYOUT" => "circuit_props.shape_layout",
                "MINIMIZED" => "circuit_props.shape_minimized",
                _ => "circuit_props.shape_custom",
            };
            let label = t(self.lang, key);
            let button = widgets::button(
                theme,
                SharedString::from(format!("circuit-shape-{shape}")),
                label,
                ButtonVariant::Pill,
                ButtonSize::Sm,
                ControlState {
                    disabled: false,
                    selected,
                },
                None,
            )
            .on_click(cx.listener(move |this, _, _window, cx| {
                this.set_shape_type(shape, cx);
            }));
            row = row.child(button);
        }
        div()
            .flex()
            .flex_col()
            .gap(px(space::S1))
            .child(
                div()
                    .text_size(px(theme.sizes.xs))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(tokens.ink3)
                    .child(t(self.lang, "circuit_props.shape")),
            )
            .child(row)
    }

    fn render_toggle_row(&self, theme: &Theme, cx: &mut Context<Self>) -> Div {
        let tokens = &theme.tokens;
        let toggle = |id: &'static str, label: String, on: bool| {
            widgets::button(
                theme,
                id,
                label,
                ButtonVariant::Pill,
                ButtonSize::Sm,
                ControlState {
                    disabled: false,
                    selected: on,
                },
                None,
            )
        };
        let locked = toggle(
            "circuit-locked",
            t(self.lang, "circuit_props.locked").to_string(),
            self.props.locked,
        )
        .on_click(cx.listener(|this, _, _window, cx| this.toggle_locked(cx)));
        let preload = toggle(
            "circuit-preload",
            t(self.lang, "circuit_props.preload").to_string(),
            self.props.preload_program,
        )
        .on_click(cx.listener(|this, _, _window, cx| this.toggle_preload(cx)));
        let big_endian = toggle(
            "circuit-big-endian",
            t(self.lang, "circuit_props.big_endian").to_string(),
            self.props.big_endian,
        )
        .on_click(cx.listener(|this, _, _window, cx| this.toggle_big_endian(cx)));
        div()
            .flex()
            .flex_row()
            .flex_wrap()
            .gap(px(space::S1))
            .child(
                div()
                    .text_size(px(theme.sizes.xs))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(tokens.ink3)
                    .child(t(self.lang, "circuit_props.flags")),
            )
            .child(locked)
            .child(preload)
            .child(big_endian)
    }

    fn render_field(&self, theme: &Theme, label: &str, input: Entity<TextInput>) -> Div {
        let tokens = &theme.tokens;
        div()
            .flex()
            .flex_col()
            .gap(px(space::S1))
            .child(
                div()
                    .text_size(px(theme.sizes.xs))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(tokens.ink3)
                    .child(label.to_string()),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .h(px(theme.layout.control))
                    .px(px(space::S2))
                    .rounded(px(theme.radii.sm))
                    .border_1()
                    .border_color(tokens.line_control)
                    .bg(tokens.surface)
                    .child(input),
            )
    }
}

impl Render for CircuitPropsDialog {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = Theme::of(cx).clone();
        let tokens = &theme.tokens;

        let close = widgets::button(
            &theme,
            "circuit-props-close",
            t(self.lang, "dialog.close"),
            ButtonVariant::Ghost,
            ButtonSize::Sm,
            ControlState::new(),
            None,
        )
        .on_click(cx.listener(|_, _, _window, cx| {
            cx.emit(CircuitPropsEvent::Close);
        }));

        let body = div()
            .flex()
            .flex_col()
            .gap(px(theme.radii.md))
            .child(self.render_shape_row(&theme, cx))
            .child(self.render_toggle_row(&theme, cx))
            .child(self.render_field(
                &theme,
                t(self.lang, "circuit_props.width"),
                self.width_input.clone(),
            ))
            .child(self.render_field(
                &theme,
                t(self.lang, "circuit_props.description"),
                self.description_input.clone(),
            ))
            .child(self.render_field(
                &theme,
                t(self.lang, "circuit_props.background"),
                self.background_input.clone(),
            ))
            .child(self.render_field(
                &theme,
                t(self.lang, "circuit_props.preload_file"),
                self.preload_input.clone(),
            ))
            .child(self.render_field(
                &theme,
                t(self.lang, "circuit_props.measurement_ordering"),
                self.ordering_input.clone(),
            ))
            .child(self.render_field(
                &theme,
                t(self.lang, "circuit_props.rom_list"),
                self.rom_list_input.clone(),
            ));

        let cancel = widgets::button(
            &theme,
            "circuit-props-cancel",
            t(self.lang, "dialog.cancel"),
            ButtonVariant::Secondary,
            ButtonSize::Sm,
            ControlState::new(),
            None,
        )
        .on_click(cx.listener(|_, _, _window, cx| {
            cx.emit(CircuitPropsEvent::Close);
        }));
        let apply = widgets::button(
            &theme,
            "circuit-props-apply",
            t(self.lang, "circuit_props.apply"),
            ButtonVariant::Primary,
            ButtonSize::Sm,
            ControlState {
                disabled: !self.props.is_dirty(),
                selected: false,
            },
            None,
        )
        .on_click(cx.listener(|this, _, _window, cx| {
            this.submit(cx);
        }));

        skin::glass_overlay(&theme)
            .flex()
            .flex_col()
            .w(px(theme.layout.palette_width * PROPS_DIALOG_SCALE))
            .overflow_hidden()
            .on_key_down(cx.listener(Self::on_key_down))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(theme.radii.md))
                    .p(px(theme.sizes.lg))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(px(theme.radii.sm))
                            .child(
                                div()
                                    .text_size(px(theme.sizes.md))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(tokens.ink)
                                    .child(t(self.lang, "circuit_props.title")),
                            )
                            .child(close),
                    )
                    .child(body)
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_end()
                            .gap(px(theme.radii.sm))
                            .child(cancel)
                            .child(apply),
                    ),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn circuit_with(attrs: &[(&str, &str)]) -> CircuitData {
        let mut c = empty_circuit();
        for (k, v) in attrs {
            c.attributes.insert(*k, AttrValue::Text((*v).to_string()));
        }
        c
    }

    #[test]
    fn reads_existing_circuit_attributes() {
        let circuit = circuit_with(&[
            ("shapeType", "DIL"),
            ("Width", "5"),
            ("Description", "adder"),
            ("lockedMode", "true"),
            ("preloadProgram", "true"),
            ("preloadProgramFile", "prog.hex"),
            ("bigEndian", "true"),
            ("measurementOrdering", "A,B"),
            ("romList", "ROM1,ROM2"),
        ]);
        let props = CircuitProps::from_circuit(&circuit);
        assert_eq!(props.shape_type, "DIL");
        assert_eq!(props.width, "5");
        assert_eq!(props.description, "adder");
        assert!(props.locked);
        assert!(props.preload_program);
        assert_eq!(props.preload_program_file, "prog.hex");
        assert!(props.big_endian);
        assert_eq!(props.measurement_ordering, "A,B");
        assert_eq!(props.rom_list, "ROM1,ROM2");
        assert!(!props.is_dirty());
        assert!(props.changes().is_empty());
    }

    #[test]
    fn unknown_shape_type_falls_back_to_default() {
        let circuit = circuit_with(&[("shapeType", "SOMETHING_NEW")]);
        let props = CircuitProps::from_circuit(&circuit);
        assert_eq!(props.shape_type, "DEFAULT");
        assert!(!props.is_dirty());
    }

    #[test]
    fn changes_are_minimal_and_remove_defaults() {
        let circuit = circuit_with(&[("shapeType", "DIL"), ("Description", "old")]);
        let mut props = CircuitProps::from_circuit(&circuit);
        props.shape_type = "DEFAULT".to_string();
        props.description = "new".to_string();
        props.locked = true;
        props.width = "7".to_string();
        let changes = props.changes();
        assert_eq!(
            changes,
            vec![
                (
                    "Description".to_string(),
                    Some(AttrValue::Text("new".to_string()))
                ),
                ("Width".to_string(), Some(AttrValue::Text("7".to_string()))),
                (
                    "lockedMode".to_string(),
                    Some(AttrValue::Text("true".to_string()))
                ),
                ("shapeType".to_string(), None),
            ]
        );
        assert!(props.is_dirty());
    }

    #[test]
    fn apply_writes_and_removes_attributes_on_document() {
        let mut doc = SchematicDocument::new_empty();
        doc.set_circuit_attribute("shapeType", AttrValue::Text("DIL".to_string()))
            .unwrap();
        doc.set_circuit_attribute("Description", AttrValue::Text("old".to_string()))
            .unwrap();
        let mut props = CircuitProps::from_circuit(doc.circuit());
        props.shape_type = "MINIMIZED".to_string();
        props.description = "new".to_string();
        props.locked = true;
        props.measurement_ordering = "X,Y".to_string();
        let applied = props.apply(&mut doc).unwrap();
        assert_eq!(applied, 4);
        let attrs = &doc.circuit().attributes;
        assert_eq!(attrs.string("shapeType"), "MINIMIZED");
        assert_eq!(attrs.string("Description"), "new");
        assert!(attrs.bool_or("lockedMode", false));
        assert_eq!(attrs.string("measurementOrdering"), "X,Y");
        // Applying again is a no-op.
        let props2 = CircuitProps::from_circuit(doc.circuit());
        assert!(!props2.is_dirty());
        assert_eq!(props2.apply(&mut doc).unwrap(), 0);
    }

    #[test]
    fn width_value_is_clamped_to_minimum() {
        let mut props = CircuitProps {
            width: "1".to_string(),
            ..Default::default()
        };
        assert_eq!(props.width_value(), 2);
        props.width = "abc".to_string();
        assert_eq!(props.width_value(), 3);
        props.width = "9".to_string();
        assert_eq!(props.width_value(), 9);
    }
}
