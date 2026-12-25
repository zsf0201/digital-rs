//! State-machine editor view controller (FSM-01/02/03/04).
//!
//! Wraps the stateless [`digital_ui::views::fsm`] graph renderer with the
//! editing state: selection, property editing, `.fsm` load/save, SVG export,
//! state-number optimisation and transition-table generation.

use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use digital_fsm::model::RASTER;
use digital_fsm::{
    Fsm, Optimizer, State, TransitionTableCreator, Vec2, fsm_to_svg, fsm_to_xml,
    get_time_complexity, load_fsm, parse_fsm,
};
use digital_ui::views::fsm::{
    FsmHandlers, FsmLabels, FsmProps, FsmState, FsmTransform, FsmTransition, StateClicked,
    render_with_handlers,
};
use digital_ui::widgets::{self, ButtonSize, ButtonVariant, ControlState, Tone, space};
use digital_ui::{Language, Theme, t};
use gpui::{
    App, ClickEvent, Context, Div, EventEmitter, FocusHandle, Focusable, FontWeight, KeyDownEvent,
    MouseButton, MouseDownEvent, Render, SharedString, Stateful, Window, div, prelude::*, px,
};

use crate::skin;

/// Overlay width as a multiple of `layout.palette_width`.
const FSM_WIDTH_SCALE: f32 = 1.8;
/// Overlay maximum height in `layout.row` units.
const FSM_HEIGHT_ROWS: f32 = 24.0;
/// Grid spacing (in rasters) used when placing new states.
const NEW_STATE_GRID: f32 = 3.0;
/// Columns in the new-state placement grid.
const NEW_STATE_COLUMNS: usize = 4;
/// Zoom factor applied by the zoom-in / zoom-out buttons.
const ZOOM_STEP: f32 = 1.2;
/// Minimum zoom scale.
const MIN_ZOOM: f32 = 0.25;
/// Maximum zoom scale.
const MAX_ZOOM: f32 = 4.0;
/// Maximum number of characters accepted while editing a property field.
const MAX_EDIT_LEN: usize = 64;
/// Upper bound on the optimizer's permutation count before we refuse to run
/// it synchronously on the UI thread.
const MAX_OPTIMIZE_STEPS: i64 = 10_000;

/// Events emitted by [`FsmView`].
pub enum FsmViewEvent {
    Close,
    Toast(String),
    TransitionTable(Box<digital_fsm::TruthTable>),
    CounterCircuit(String),
}

/// Editable property fields in the inspector panel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum FsmField {
    StateName,
    StateOutputs,
    TransitionCondition,
}

/// State-machine editor view.
pub struct FsmView {
    fsm: Fsm,
    path: Option<PathBuf>,
    dirty: bool,
    selected_state: Option<usize>,
    selected_transition: Option<usize>,
    transform: FsmTransform,
    lang: Language,
    focus_handle: Option<FocusHandle>,
    editing: Option<FsmField>,
    edit_buffer: String,
}

impl EventEmitter<FsmViewEvent> for FsmView {}

impl Focusable for FsmView {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.focus_handle
            .clone()
            .unwrap_or_else(|| cx.focus_handle())
    }
}

impl FsmView {
    /// Creates an empty state machine with one initial state.
    pub fn new(lang: Language, cx: &mut Context<Self>) -> Self {
        let mut view = Self::new_inner(lang);
        view.focus_handle = Some(cx.focus_handle());
        view
    }

    /// Parses a `.fsm` XML document.
    pub fn from_xml(xml: &str, lang: Language, cx: &mut Context<Self>) -> Result<Self, String> {
        let mut view = Self::from_xml_inner(xml, lang)?;
        view.focus_handle = Some(cx.focus_handle());
        Ok(view)
    }

    /// Loads a `.fsm` file from disk.
    pub fn open_path(path: &Path, lang: Language, cx: &mut Context<Self>) -> Result<Self, String> {
        let mut view = Self::open_path_inner(path, lang)?;
        view.focus_handle = Some(cx.focus_handle());
        Ok(view)
    }

    /// Current file path, if the state machine has been saved or opened.
    pub fn path(&self) -> Option<&Path> {
        self.path.as_deref()
    }

    /// True when there are unsaved edits.
    pub fn is_dirty(&self) -> bool {
        self.dirty
    }

    /// The underlying state machine.
    pub fn fsm(&self) -> &Fsm {
        &self.fsm
    }

    /// Selected state index, if any.
    pub fn selected_state(&self) -> Option<usize> {
        self.selected_state
    }

    /// Selected transition index, if any.
    pub fn selected_transition(&self) -> Option<usize> {
        self.selected_transition
    }

    /// Saves the state machine as `.fsm` XML using an atomic tmp+rename write.
    pub fn save_to(&mut self, path: &Path, cx: &mut Context<Self>) -> Result<(), String> {
        let result = self.save_to_inner(path);
        cx.notify();
        result
    }

    /// Exports the diagram as SVG using an atomic tmp+rename write.
    pub fn export_svg(&mut self, path: &Path) -> Result<(), String> {
        let svg = fsm_to_svg(&self.fsm);
        atomic_write(path, &svg)
    }

    /// Updates the UI language.
    pub fn set_language(&mut self, lang: Language, cx: &mut Context<Self>) {
        self.lang = lang;
        cx.notify();
    }

    fn new_inner(lang: Language) -> Self {
        let mut fsm = Fsm::new();
        let mut state = State::new("S0");
        state.number = 0;
        state.position = Vec2::new(0.0, 0.0);
        fsm.add_state(state);
        fsm.set_modified(false);
        Self {
            fsm,
            path: None,
            dirty: false,
            selected_state: None,
            selected_transition: None,
            transform: FsmTransform::identity(),
            lang,
            focus_handle: None,
            editing: None,
            edit_buffer: String::new(),
        }
    }

    fn from_xml_inner(xml: &str, lang: Language) -> Result<Self, String> {
        let fsm = parse_fsm(xml).map_err(|e| e.to_string())?;
        Ok(Self {
            fsm,
            path: None,
            dirty: false,
            selected_state: None,
            selected_transition: None,
            transform: FsmTransform::identity(),
            lang,
            focus_handle: None,
            editing: None,
            edit_buffer: String::new(),
        })
    }

    fn open_path_inner(path: &Path, lang: Language) -> Result<Self, String> {
        let fsm = load_fsm(path).map_err(|e| e.to_string())?;
        Ok(Self {
            fsm,
            path: Some(path.to_path_buf()),
            dirty: false,
            selected_state: None,
            selected_transition: None,
            transform: FsmTransform::identity(),
            lang,
            focus_handle: None,
            editing: None,
            edit_buffer: String::new(),
        })
    }

    fn save_to_inner(&mut self, path: &Path) -> Result<(), String> {
        let xml = fsm_to_xml(&self.fsm);
        atomic_write(path, &xml)?;
        self.path = Some(path.to_path_buf());
        self.dirty = false;
        self.fsm.set_modified(false);
        Ok(())
    }

    fn adopt(&mut self, mut other: Self) {
        other.focus_handle = self.focus_handle.take();
        other.lang = self.lang;
        *self = other;
    }

    fn add_state_inner(&mut self) -> usize {
        let number = self
            .fsm
            .states
            .iter()
            .map(|s| s.number)
            .max()
            .map(|m| m + 1)
            .unwrap_or(0)
            .max(0);
        let index = self.fsm.states.len();
        let col = (index % NEW_STATE_COLUMNS) as f32;
        let row = (index / NEW_STATE_COLUMNS) as f32;
        let position = Vec2::new(col * RASTER * NEW_STATE_GRID, row * RASTER * NEW_STATE_GRID);
        let state = State::new(format!("S{number}"))
            .with_number(number)
            .with_position(position);
        let added = self.fsm.add_state(state);
        self.dirty = true;
        self.editing = None;
        self.selected_state = Some(added);
        self.selected_transition = None;
        added
    }

    fn add_transition_inner(&mut self) -> Result<usize, String> {
        let len = self.fsm.states.len();
        if len == 0 {
            return Err("no states".to_string());
        }
        let from = self.selected_state.unwrap_or(0).min(len - 1);
        let to = if len == 1 { from } else { (from + 1) % len };
        let index = self
            .fsm
            .add_transition(from, to, "1")
            .map_err(|e| e.to_string())?;
        self.dirty = true;
        self.editing = None;
        self.selected_transition = Some(index);
        self.selected_state = None;
        Ok(index)
    }

    fn delete_selected_inner(&mut self) -> bool {
        if let Some(index) = self.selected_transition.take() {
            if index < self.fsm.transitions.len() {
                self.fsm.remove_transition(index);
                self.dirty = true;
                self.editing = None;
                return true;
            }
            return false;
        }
        if let Some(index) = self.selected_state.take()
            && index < self.fsm.states.len()
        {
            self.fsm.remove_state(index);
            if !self.fsm.states.is_empty() && !self.fsm.states.iter().any(|s| s.is_initial) {
                self.fsm.set_initial(0);
            }
            self.dirty = true;
            self.editing = None;
            return true;
        }
        false
    }

    fn optimize_inner(&mut self) -> Result<(), String> {
        if get_time_complexity(&self.fsm) > MAX_OPTIMIZE_STEPS {
            return Err("too many states to optimize".to_string());
        }
        let mut optimizer = Optimizer::new(&self.fsm).map_err(|e| e.to_string())?;
        optimizer.optimize_and_apply().map_err(|e| e.to_string())?;
        self.fsm = optimizer.fsm().clone();
        self.dirty = true;
        Ok(())
    }

    fn transition_table_inner(&self) -> Result<digital_fsm::TruthTable, String> {
        TransitionTableCreator::new(&self.fsm, None)
            .create()
            .map_err(|e| e.to_string())
    }

    fn counter_circuit_inner(&self) -> Result<String, String> {
        let table = self.transition_table_inner()?;
        let mut analysis = digital_analysis::TruthTable::with_vars(table.vars.clone());
        for result in &table.results {
            analysis.add_result(result.name.clone());
        }
        for (index, result) in table.results.iter().enumerate() {
            let column = analysis.get_result_mut(index);
            for (row, &value) in result.values.iter().enumerate() {
                column.set(row, value);
            }
        }
        if let Some(source) = &table.model_analyser_info {
            let mut info = digital_analysis::ModelAnalyserInfo::default();
            for (name, value) in &source.init_values {
                info.set_sequential_init_value(name, *value);
            }
            info.set_state_signal_name(source.state_signal_name.clone());
            analysis.set_model_analyzer_info(info);
        }
        let options = digital_analysis::BuilderOptions::default();
        let circuit =
            digital_analysis::builder::build_circuit_from_truth_table(&analysis, &options)
                .map_err(|e| e.message)?;
        Ok(digital_analysis::builder::circuit_to_dig_xml(&circuit))
    }

    fn zoom_inner(&mut self, factor: f32) {
        self.transform.scale = (self.transform.scale * factor).clamp(MIN_ZOOM, MAX_ZOOM);
    }

    fn fit_inner(&mut self) {
        self.transform = FsmTransform::identity();
    }

    fn move_selected_state_inner(&mut self, dx: f32, dy: f32) -> bool {
        let Some(index) = self.selected_state else {
            return false;
        };
        let Some(state) = self.fsm.states.get(index) else {
            return false;
        };
        let position = state.position.add_xy(dx, dy);
        self.fsm.set_state_pos(index, position, false);
        self.dirty = true;
        true
    }

    fn toggle_initial_inner(&mut self) -> bool {
        let Some(index) = self.selected_state else {
            return false;
        };
        let Some(state) = self.fsm.states.get(index) else {
            return false;
        };
        let next = !state.is_initial;
        self.fsm.set_state_initial(index, next);
        self.dirty = true;
        true
    }

    fn cycle_endpoint_inner(&mut self, is_from: bool, delta: isize) -> bool {
        let Some(index) = self.selected_transition else {
            return false;
        };
        let len = self.fsm.states.len();
        if len == 0 {
            return false;
        }
        let Some(transition) = self.fsm.transitions.get(index) else {
            return false;
        };
        let current = if is_from {
            transition.from
        } else {
            transition.to
        } as isize;
        let next = (current + delta).rem_euclid(len as isize) as usize;
        let states = &self.fsm.states;
        if let Some(transition) = self.fsm.transitions.get_mut(index) {
            if is_from {
                transition.from = next;
            } else {
                transition.to = next;
            }
            transition.init_pos(states);
        }
        self.dirty = true;
        true
    }

    fn select_state(&mut self, index: usize) {
        if index >= self.fsm.states.len() {
            return;
        }
        self.commit_edit();
        self.selected_state = Some(index);
        self.selected_transition = None;
    }

    fn begin_edit(&mut self, field: FsmField, window: &mut Window, cx: &mut Context<Self>) {
        self.commit_edit();
        let value = match field {
            FsmField::StateName => self
                .selected_state
                .and_then(|i| self.fsm.states.get(i))
                .map(|s| s.name.clone()),
            FsmField::StateOutputs => self
                .selected_state
                .and_then(|i| self.fsm.states.get(i))
                .map(|s| s.values.clone()),
            FsmField::TransitionCondition => self
                .selected_transition
                .and_then(|i| self.fsm.transitions.get(i))
                .map(|t| t.condition.clone()),
        };
        let Some(value) = value else {
            return;
        };
        self.edit_buffer = value;
        self.editing = Some(field);
        if let Some(handle) = &self.focus_handle {
            window.focus(handle, cx);
        }
        cx.notify();
    }

    fn commit_edit(&mut self) -> bool {
        let Some(field) = self.editing.take() else {
            return false;
        };
        let text = std::mem::take(&mut self.edit_buffer);
        match field {
            FsmField::StateName => {
                if let Some(index) = self.selected_state
                    && self.fsm.states.get(index).is_some_and(|s| s.name != text)
                {
                    self.fsm.set_state_name(index, text);
                    self.dirty = true;
                    return true;
                }
            }
            FsmField::StateOutputs => {
                if let Some(index) = self.selected_state
                    && self.fsm.states.get(index).is_some_and(|s| s.values != text)
                {
                    self.fsm.set_state_values(index, text);
                    self.dirty = true;
                    return true;
                }
            }
            FsmField::TransitionCondition => {
                if let Some(index) = self.selected_transition
                    && self
                        .fsm
                        .transitions
                        .get(index)
                        .is_some_and(|t| t.condition != text)
                {
                    self.fsm.set_transition_condition(index, text);
                    self.dirty = true;
                    return true;
                }
            }
        }
        false
    }

    fn cancel_edit(&mut self) {
        self.editing = None;
        self.edit_buffer.clear();
    }

    fn on_key_down(&mut self, ev: &KeyDownEvent, _window: &mut Window, cx: &mut Context<Self>) {
        let key = ev.keystroke.key.as_str();
        if self.editing.is_some() {
            match key {
                "escape" => {
                    self.cancel_edit();
                    cx.stop_propagation();
                    cx.notify();
                }
                "enter" | "return" => {
                    self.commit_edit();
                    cx.stop_propagation();
                    cx.notify();
                }
                "backspace" => {
                    self.edit_buffer.pop();
                    cx.stop_propagation();
                    cx.notify();
                }
                _ => {
                    let ctrl = ev.keystroke.modifiers.control || ev.keystroke.modifiers.platform;
                    if !ctrl
                        && let Some(ch) = ev
                            .keystroke
                            .key_char
                            .as_deref()
                            .and_then(|s| s.chars().next())
                        && !ch.is_control()
                    {
                        if self.edit_buffer.chars().count() < MAX_EDIT_LEN {
                            self.edit_buffer.push(ch);
                        }
                        cx.stop_propagation();
                        cx.notify();
                    }
                }
            }
            return;
        }
        match key {
            "delete" | "backspace" => {
                if self.delete_selected_inner() {
                    cx.stop_propagation();
                    cx.notify();
                }
            }
            "escape" => {
                self.selected_state = None;
                self.selected_transition = None;
                cx.notify();
            }
            "left" | "right" | "up" | "down" => {
                let (dx, dy) = match key {
                    "left" => (-RASTER, 0.0),
                    "right" => (RASTER, 0.0),
                    "up" => (0.0, -RASTER),
                    _ => (0.0, RASTER),
                };
                if self.move_selected_state_inner(dx, dy) {
                    cx.stop_propagation();
                    cx.notify();
                }
            }
            _ => {}
        }
    }

    fn new_document(&mut self, cx: &mut Context<Self>) {
        let view = Self::new_inner(self.lang);
        self.adopt(view);
        cx.notify();
    }

    fn open_dialog(&mut self, cx: &mut Context<Self>) {
        let Some(path) = rfd::FileDialog::new()
            .add_filter("FSM", &["fsm"])
            .pick_file()
        else {
            return;
        };
        match Self::open_path_inner(&path, self.lang) {
            Ok(view) => {
                self.adopt(view);
                cx.notify();
            }
            Err(err) => cx.emit(FsmViewEvent::Toast(format!(
                "{}: {err}",
                t(self.lang, "fsm.error")
            ))),
        }
    }

    fn save_dialog(&mut self, cx: &mut Context<Self>) {
        self.commit_edit();
        let path = if let Some(path) = self.path.clone() {
            Some(path)
        } else {
            rfd::FileDialog::new()
                .add_filter("FSM", &["fsm"])
                .set_file_name("state.fsm")
                .save_file()
        };
        let Some(path) = path else {
            return;
        };
        match self.save_to_inner(&path) {
            Ok(()) => cx.emit(FsmViewEvent::Toast(t(self.lang, "fsm.saved").to_string())),
            Err(err) => cx.emit(FsmViewEvent::Toast(format!(
                "{}: {err}",
                t(self.lang, "fsm.error")
            ))),
        }
        cx.notify();
    }

    fn export_svg_dialog(&mut self, cx: &mut Context<Self>) {
        self.commit_edit();
        let Some(path) = rfd::FileDialog::new()
            .add_filter("SVG", &["svg"])
            .set_file_name("state.svg")
            .save_file()
        else {
            return;
        };
        match self.export_svg(&path) {
            Ok(()) => cx.emit(FsmViewEvent::Toast(t(self.lang, "view.saved").to_string())),
            Err(err) => cx.emit(FsmViewEvent::Toast(format!(
                "{}: {err}",
                t(self.lang, "fsm.error")
            ))),
        }
    }

    fn optimize_action(&mut self, cx: &mut Context<Self>) {
        self.commit_edit();
        match self.optimize_inner() {
            Ok(()) => cx.emit(FsmViewEvent::Toast(
                t(self.lang, "fsm.optimized").to_string(),
            )),
            Err(err) => cx.emit(FsmViewEvent::Toast(format!(
                "{}: {err}",
                t(self.lang, "fsm.error")
            ))),
        }
        cx.notify();
    }

    fn create_table_action(&mut self, cx: &mut Context<Self>) {
        self.commit_edit();
        match self.transition_table_inner() {
            Ok(table) => {
                cx.emit(FsmViewEvent::TransitionTable(Box::new(table)));
                cx.emit(FsmViewEvent::Toast(
                    t(self.lang, "fsm.table_ready").to_string(),
                ));
            }
            Err(err) => cx.emit(FsmViewEvent::Toast(format!(
                "{}: {err}",
                t(self.lang, "fsm.error")
            ))),
        }
    }

    fn counter_action(&mut self, cx: &mut Context<Self>) {
        self.commit_edit();
        match self.counter_circuit_inner() {
            Ok(xml) => cx.emit(FsmViewEvent::CounterCircuit(xml)),
            Err(err) => cx.emit(FsmViewEvent::Toast(format!(
                "{}: {err}",
                t(self.lang, "fsm.error")
            ))),
        }
        cx.notify();
    }

    fn add_state_action(&mut self, cx: &mut Context<Self>) {
        self.commit_edit();
        self.add_state_inner();
        cx.notify();
    }

    fn add_transition_action(&mut self, cx: &mut Context<Self>) {
        self.commit_edit();
        if let Err(err) = self.add_transition_inner() {
            cx.emit(FsmViewEvent::Toast(format!(
                "{}: {err}",
                t(self.lang, "fsm.error")
            )));
        }
        cx.notify();
    }

    fn delete_action(&mut self, cx: &mut Context<Self>) {
        self.commit_edit();
        self.delete_selected_inner();
        cx.notify();
    }

    fn fit_action(&mut self, cx: &mut Context<Self>) {
        self.fit_inner();
        cx.notify();
    }

    fn zoom_action(&mut self, factor: f32, cx: &mut Context<Self>) {
        self.zoom_inner(factor);
        cx.notify();
    }

    fn toggle_initial(&mut self, cx: &mut Context<Self>) {
        self.commit_edit();
        self.toggle_initial_inner();
        cx.notify();
    }

    fn move_selected_state(&mut self, dx: f32, dy: f32, cx: &mut Context<Self>) {
        self.commit_edit();
        self.move_selected_state_inner(dx, dy);
        cx.notify();
    }

    fn cycle_endpoint(&mut self, is_from: bool, delta: isize, cx: &mut Context<Self>) {
        self.commit_edit();
        self.cycle_endpoint_inner(is_from, delta);
        cx.notify();
    }

    fn render_field(
        &self,
        theme: &Theme,
        label: &str,
        value: &str,
        placeholder: &str,
        field: FsmField,
        cx: &mut Context<Self>,
    ) -> Div {
        let tokens = &theme.tokens;
        let editing = self.editing == Some(field);
        let display = if editing {
            self.edit_buffer.clone()
        } else {
            value.to_owned()
        };
        let empty = display.is_empty();
        let shown = if empty && !editing {
            placeholder.to_owned()
        } else {
            display
        };
        let text_color = if empty && !editing {
            tokens.ink3
        } else {
            tokens.ink
        };
        div()
            .flex()
            .flex_col()
            .gap(px(space::S1))
            .child(
                div()
                    .text_size(px(theme.sizes.xs))
                    .text_color(tokens.ink3)
                    .child(label.to_owned()),
            )
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .h(px(theme.layout.control))
                    .px(px(space::S2))
                    .rounded(px(theme.radii.sm))
                    .border_1()
                    .border_color(if editing {
                        tokens.focus
                    } else {
                        tokens.line_control
                    })
                    .bg(if editing {
                        tokens.overlay
                    } else {
                        tokens.raised
                    })
                    .text_size(px(theme.sizes.sm))
                    .text_color(text_color)
                    .font_family(if editing {
                        theme.fonts.mono.clone()
                    } else {
                        theme.fonts.ui.clone()
                    })
                    .truncate()
                    .cursor_pointer()
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _: &MouseDownEvent, window, cx| {
                            this.begin_edit(field, window, cx);
                        }),
                    )
                    .child(shown),
            )
    }

    fn move_button(
        &self,
        theme: &Theme,
        id: &'static str,
        glyph: &'static str,
        dx: f32,
        dy: f32,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        widgets::button(
            theme,
            id,
            glyph,
            ButtonVariant::Secondary,
            ButtonSize::Sm,
            ControlState::new(),
            None,
        )
        .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
            this.move_selected_state(dx, dy, cx);
        }))
    }

    fn render_endpoint_row(
        &self,
        theme: &Theme,
        label: &str,
        index: usize,
        is_from: bool,
        cx: &mut Context<Self>,
    ) -> Div {
        let tokens = &theme.tokens;
        let display = self
            .fsm
            .states
            .get(index)
            .map(|s| s.display())
            .unwrap_or_else(|| index.to_string());
        let prev_id = if is_from {
            "fsm-from-prev"
        } else {
            "fsm-to-prev"
        };
        let next_id = if is_from {
            "fsm-from-next"
        } else {
            "fsm-to-next"
        };
        let prev = widgets::button(
            theme,
            prev_id,
            "◀",
            ButtonVariant::Secondary,
            ButtonSize::Sm,
            ControlState::new(),
            None,
        )
        .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
            this.cycle_endpoint(is_from, -1, cx);
        }));
        let next = widgets::button(
            theme,
            next_id,
            "▶",
            ButtonVariant::Secondary,
            ButtonSize::Sm,
            ControlState::new(),
            None,
        )
        .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
            this.cycle_endpoint(is_from, 1, cx);
        }));
        div()
            .flex()
            .flex_col()
            .gap(px(space::S1))
            .child(
                div()
                    .text_size(px(theme.sizes.xs))
                    .text_color(tokens.ink3)
                    .child(label.to_owned()),
            )
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(space::S1))
                    .child(prev)
                    .child(
                        div()
                            .flex()
                            .flex_1()
                            .flex_row()
                            .items_center()
                            .justify_center()
                            .h(px(theme.layout.control))
                            .rounded(px(theme.radii.sm))
                            .border_1()
                            .border_color(tokens.line_control)
                            .bg(tokens.raised)
                            .text_size(px(theme.sizes.sm))
                            .text_color(tokens.ink)
                            .truncate()
                            .child(display),
                    )
                    .child(next),
            )
    }

    fn render_property_panel(&self, theme: &Theme, cx: &mut Context<Self>) -> Div {
        let tokens = &theme.tokens;
        let mut panel = div()
            .flex()
            .flex_col()
            .gap(px(space::S2))
            .w(px(theme.layout.right_panel))
            .flex_shrink_0()
            .p(px(space::S3))
            .rounded(px(theme.radii.md))
            .border_1()
            .border_color(tokens.line)
            .bg(tokens.surface);

        if let Some(index) = self.selected_state
            && let Some(state) = self.fsm.states.get(index)
        {
            panel = panel.child(
                div()
                    .text_size(px(theme.sizes.sm))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(tokens.ink)
                    .child(format!("{} {}", t(self.lang, "fsm.states"), state.number)),
            );
            panel = panel.child(self.render_field(
                theme,
                t(self.lang, "fsm.name"),
                &state.name,
                t(self.lang, "fsm.name"),
                FsmField::StateName,
                cx,
            ));
            panel = panel.child(self.render_field(
                theme,
                t(self.lang, "fsm.outputs"),
                &state.values,
                t(self.lang, "fsm.outputs"),
                FsmField::StateOutputs,
                cx,
            ));
            let initial = widgets::button(
                theme,
                "fsm-initial",
                t(self.lang, "fsm.initial"),
                ButtonVariant::Secondary,
                ButtonSize::Sm,
                if state.is_initial {
                    ControlState::selected()
                } else {
                    ControlState::new()
                },
                None,
            )
            .on_click(cx.listener(|this, _: &ClickEvent, _window, cx| this.toggle_initial(cx)));
            panel = panel.child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(space::S2))
                    .child(initial),
            );
            panel = panel.child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(space::S1))
                    .child(self.move_button(theme, "fsm-move-left", "←", -RASTER, 0.0, cx))
                    .child(self.move_button(theme, "fsm-move-right", "→", RASTER, 0.0, cx))
                    .child(self.move_button(theme, "fsm-move-up", "↑", 0.0, -RASTER, cx))
                    .child(self.move_button(theme, "fsm-move-down", "↓", 0.0, RASTER, cx)),
            );
        } else if let Some(index) = self.selected_transition
            && let Some(transition) = self.fsm.transitions.get(index)
        {
            panel = panel.child(
                div()
                    .text_size(px(theme.sizes.sm))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(tokens.ink)
                    .child(format!("{} #{}", t(self.lang, "fsm.transitions"), index)),
            );
            panel = panel.child(self.render_field(
                theme,
                t(self.lang, "fsm.condition"),
                &transition.condition,
                t(self.lang, "fsm.condition"),
                FsmField::TransitionCondition,
                cx,
            ));
            panel = panel.child(self.render_endpoint_row(
                theme,
                t(self.lang, "fsm.from"),
                transition.from,
                true,
                cx,
            ));
            panel = panel.child(self.render_endpoint_row(
                theme,
                t(self.lang, "fsm.to"),
                transition.to,
                false,
                cx,
            ));
        } else {
            panel = panel.child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_center()
                    .py(px(space::S3))
                    .text_size(px(theme.sizes.sm))
                    .text_color(tokens.ink3)
                    .child(t(self.lang, "fsm.no_selection")),
            );
        }

        let mut list = div()
            .id("fsm-transition-list")
            .flex()
            .flex_col()
            .flex_1()
            .min_h(px(0.))
            .gap(px(space::S1))
            .overflow_y_scroll();
        if self.fsm.transitions.is_empty() {
            list = list.child(
                div()
                    .text_size(px(theme.sizes.xs))
                    .text_color(tokens.ink3)
                    .child(t(self.lang, "view.empty")),
            );
        } else {
            for (index, transition) in self.fsm.transitions.iter().enumerate() {
                let selected = self.selected_transition == Some(index);
                let from = self
                    .fsm
                    .states
                    .get(transition.from)
                    .map(|s| s.display())
                    .unwrap_or_default();
                let to = self
                    .fsm
                    .states
                    .get(transition.to)
                    .map(|s| s.display())
                    .unwrap_or_default();
                let label = format!("{from} --[{}]-> {to}", transition.condition);
                let row = div()
                    .id(("fsm-transition-row", index))
                    .flex()
                    .flex_row()
                    .items_center()
                    .px(px(space::S2))
                    .py(px(space::S1))
                    .rounded(px(theme.radii.sm))
                    .border_1()
                    .border_color(if selected { tokens.accent } else { tokens.line })
                    .bg(if selected {
                        tokens.accent_soft
                    } else {
                        tokens.raised
                    })
                    .font_family(theme.fonts.mono.clone())
                    .text_size(px(theme.sizes.xs))
                    .text_color(if selected { tokens.accent } else { tokens.ink2 })
                    .truncate()
                    .cursor_pointer()
                    .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                        this.commit_edit();
                        this.selected_transition = Some(index);
                        this.selected_state = None;
                        cx.notify();
                    }))
                    .child(label);
                list = list.child(row);
            }
        }
        panel.child(
            div()
                .flex()
                .flex_col()
                .gap(px(space::S1))
                .flex_1()
                .min_h(px(0.))
                .child(
                    div()
                        .text_size(px(theme.sizes.xs))
                        .text_color(tokens.ink3)
                        .child(t(self.lang, "fsm.transitions")),
                )
                .child(list),
        )
    }
}

fn action_button(
    theme: &Theme,
    id: &'static str,
    label: impl Into<SharedString>,
    variant: ButtonVariant,
    cx: &mut Context<FsmView>,
    action: impl Fn(&mut FsmView, &mut Context<FsmView>) + 'static,
) -> Stateful<Div> {
    widgets::button(
        theme,
        id,
        label,
        variant,
        ButtonSize::Sm,
        ControlState::new(),
        None,
    )
    .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| action(this, cx)))
}

impl Render for FsmView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = Theme::of(cx).clone();
        let tokens = &theme.tokens;
        let lang = self.lang;

        let file_label = self
            .path
            .as_ref()
            .and_then(|p| p.file_name())
            .and_then(|n| n.to_str())
            .map(|s| s.to_owned())
            .unwrap_or_else(|| t(lang, "view.unsaved").to_owned());
        let (status_label, status_tone) = if self.dirty || self.path.is_none() {
            (t(lang, "view.unsaved"), Tone::Warn)
        } else {
            (t(lang, "view.saved"), Tone::Ok)
        };
        let close = widgets::button(
            &theme,
            "fsm-close",
            t(lang, "view.close"),
            ButtonVariant::Ghost,
            ButtonSize::Sm,
            ControlState::new(),
            None,
        )
        .on_click(cx.listener(|_, _: &ClickEvent, _window, cx| {
            cx.emit(FsmViewEvent::Close);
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
                            .child(t(lang, "fsm.title")),
                    )
                    .child(
                        div()
                            .font_family(theme.fonts.mono.clone())
                            .text_size(px(theme.sizes.xs))
                            .text_color(tokens.ink3)
                            .child(file_label),
                    )
                    .child(widgets::status_badge(&theme, status_label, status_tone)),
            )
            .child(close);

        let toolbar = div()
            .flex()
            .flex_row()
            .flex_wrap()
            .items_center()
            .gap(px(space::S1))
            .px(px(space::S3))
            .py(px(space::S2))
            .bg(tokens.surface)
            .border_b_1()
            .border_color(tokens.line)
            .child(action_button(
                &theme,
                "fsm-new",
                t(lang, "fsm.new"),
                ButtonVariant::Secondary,
                cx,
                |view, cx| view.new_document(cx),
            ))
            .child(action_button(
                &theme,
                "fsm-open",
                t(lang, "fsm.open"),
                ButtonVariant::Secondary,
                cx,
                |view, cx| view.open_dialog(cx),
            ))
            .child(action_button(
                &theme,
                "fsm-save",
                t(lang, "fsm.save"),
                ButtonVariant::Primary,
                cx,
                |view, cx| view.save_dialog(cx),
            ))
            .child(action_button(
                &theme,
                "fsm-export-svg",
                t(lang, "fsm.export_svg"),
                ButtonVariant::Secondary,
                cx,
                |view, cx| view.export_svg_dialog(cx),
            ))
            .child(action_button(
                &theme,
                "fsm-optimize",
                t(lang, "fsm.optimize"),
                ButtonVariant::Secondary,
                cx,
                |view, cx| view.optimize_action(cx),
            ))
            .child(action_button(
                &theme,
                "fsm-to-table",
                t(lang, "fsm.to_table"),
                ButtonVariant::Secondary,
                cx,
                |view, cx| view.create_table_action(cx),
            ))
            .child(action_button(
                &theme,
                "fsm-to-counter",
                t(lang, "fsm.to_counter"),
                ButtonVariant::Secondary,
                cx,
                |view, cx| view.counter_action(cx),
            ))
            .child(action_button(
                &theme,
                "fsm-add-state",
                t(lang, "fsm.add_state"),
                ButtonVariant::Secondary,
                cx,
                |view, cx| view.add_state_action(cx),
            ))
            .child(action_button(
                &theme,
                "fsm-add-transition",
                t(lang, "fsm.add_transition"),
                ButtonVariant::Secondary,
                cx,
                |view, cx| view.add_transition_action(cx),
            ))
            .child(action_button(
                &theme,
                "fsm-delete",
                t(lang, "fsm.delete"),
                ButtonVariant::Secondary,
                cx,
                |view, cx| view.delete_action(cx),
            ))
            .child(action_button(
                &theme,
                "fsm-fit",
                t(lang, "view.fit"),
                ButtonVariant::Secondary,
                cx,
                |view, cx| view.fit_action(cx),
            ))
            .child(action_button(
                &theme,
                "fsm-zoom-in",
                t(lang, "view.zoom_in"),
                ButtonVariant::Secondary,
                cx,
                |view, cx| view.zoom_action(ZOOM_STEP, cx),
            ))
            .child(action_button(
                &theme,
                "fsm-zoom-out",
                t(lang, "view.zoom_out"),
                ButtonVariant::Secondary,
                cx,
                |view, cx| view.zoom_action(1.0 / ZOOM_STEP, cx),
            ))
            .child(
                div()
                    .font_family(theme.fonts.mono.clone())
                    .text_size(px(theme.sizes.xs))
                    .text_color(tokens.ink3)
                    .child(format!("{:.0}%", self.transform.scale * 100.0)),
            );

        let states: Vec<FsmState> = self
            .fsm
            .states
            .iter()
            .map(|state| FsmState {
                id: state.number.to_string(),
                name: state.name.clone(),
                outputs: state.values.clone(),
                x: state.position.x,
                y: state.position.y,
                is_initial: state.is_initial,
            })
            .collect();
        let transitions: Vec<FsmTransition> = self
            .fsm
            .transitions
            .iter()
            .map(|transition| FsmTransition {
                from: transition.from,
                to: transition.to,
                condition: transition.condition.clone(),
                control: Some((transition.position.x, transition.position.y)),
            })
            .collect();
        let mut labels = FsmLabels::from_lang(lang);
        labels.states = t(lang, "fsm.states").to_owned();
        labels.transitions = t(lang, "fsm.transitions").to_owned();
        labels.current = t(lang, "fsm.current").to_owned();
        let props = FsmProps {
            id: "fsm-view".to_owned(),
            states,
            transitions,
            current_state: self.selected_state.or_else(|| self.fsm.get_active_state()),
            labels,
            show_grid: true,
        };
        let this = cx.entity();
        let handlers = FsmHandlers {
            on_state: Some(Rc::new(move |event: &StateClicked, _window, cx| {
                let index = event.index;
                this.update(cx, |view, cx| {
                    view.select_state(index);
                    cx.notify();
                });
            })),
        };
        let graph = div()
            .flex_1()
            .min_w(px(0.))
            .min_h(px(0.))
            .rounded(px(theme.radii.md))
            .border_1()
            .border_color(tokens.line)
            .overflow_hidden()
            .child(render_with_handlers(&theme, &props, handlers));

        let body = div()
            .flex()
            .flex_row()
            .flex_1()
            .min_h(px(0.))
            .gap(px(space::S3))
            .p(px(space::S3))
            .child(graph)
            .child(self.render_property_panel(&theme, cx));

        let mut root = skin::glass_overlay(&theme)
            .flex()
            .flex_col()
            .w(px(theme.layout.palette_width * FSM_WIDTH_SCALE))
            .h(px(theme.layout.row * FSM_HEIGHT_ROWS))
            .overflow_hidden();
        if let Some(handle) = &self.focus_handle {
            root = root.track_focus(handle);
        }
        root.on_key_down(cx.listener(Self::on_key_down))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _: &MouseDownEvent, window, cx| {
                    if let Some(handle) = &this.focus_handle {
                        window.focus(handle, cx);
                    }
                }),
            )
            .child(header)
            .child(toolbar)
            .child(body)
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

fn atomic_write(path: &Path, text: &str) -> Result<(), String> {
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
    use digital_fsm::FSMDemos;

    struct TempDirGuard(PathBuf);

    impl TempDirGuard {
        fn new(tag: &str) -> Self {
            let stamp = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0);
            let dir = std::env::temp_dir().join(format!(
                "digital-rs-fsm-{tag}-{}-{stamp}",
                std::process::id()
            ));
            std::fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }
    }

    impl Drop for TempDirGuard {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn new_view_has_single_initial_state() {
        let view = FsmView::new_inner(Language::En);
        assert_eq!(view.fsm.states.len(), 1);
        assert!(view.fsm.states[0].is_initial);
        assert_eq!(view.fsm.states[0].number, 0);
        assert!(!view.is_dirty());
        assert!(view.path().is_none());
        assert_eq!(view.transform, FsmTransform::identity());
    }

    #[test]
    fn add_and_delete_states_and_transitions() {
        let mut view = FsmView::new_inner(Language::En);
        let second = view.add_state_inner();
        assert_eq!(second, 1);
        assert_eq!(view.fsm.states.len(), 2);
        assert_eq!(view.selected_state(), Some(1));
        assert!(view.is_dirty());

        view.selected_state = Some(0);
        let transition = view.add_transition_inner().unwrap();
        assert_eq!(transition, 0);
        assert_eq!(view.fsm.transitions.len(), 1);
        assert_eq!(view.fsm.transitions[0].from, 0);
        assert_eq!(view.fsm.transitions[0].to, 1);
        assert_eq!(view.fsm.transitions[0].condition, "1");
        assert_eq!(view.selected_transition(), Some(0));

        assert!(view.delete_selected_inner());
        assert!(view.fsm.transitions.is_empty());
        assert!(view.selected_transition().is_none());

        view.selected_state = Some(0);
        assert!(view.delete_selected_inner());
        assert_eq!(view.fsm.states.len(), 1);
        assert!(view.fsm.states[0].is_initial);

        view.selected_state = None;
        assert!(!view.delete_selected_inner());
    }

    #[test]
    fn save_and_reopen_roundtrip() {
        let dir = TempDirGuard::new("roundtrip");
        let path = dir.0.join("machine.fsm");
        let mut view = FsmView::new_inner(Language::En);
        view.add_state_inner();
        view.selected_state = Some(0);
        view.add_transition_inner().unwrap();
        view.fsm.set_state_name(0, "idle");
        view.fsm.set_state_values(0, "R=1");
        view.fsm.set_transition_condition(0, "go");

        view.save_to_inner(&path).unwrap();
        assert!(!view.is_dirty());
        assert_eq!(view.path(), Some(path.as_path()));
        assert!(path.exists());

        let xml = std::fs::read_to_string(&path).unwrap();
        let parsed = parse_fsm(&xml).unwrap();
        assert_eq!(parsed.states.len(), 2);
        assert_eq!(parsed.states[0].name, "idle");
        assert_eq!(parsed.states[0].values, "R=1");
        assert_eq!(parsed.transitions[0].condition, "go");

        let reopened = FsmView::open_path_inner(&path, Language::En).unwrap();
        assert_eq!(reopened.path(), Some(path.as_path()));
        assert!(!reopened.is_dirty());
        assert_eq!(reopened.fsm.states.len(), 2);
        assert_eq!(reopened.fsm.transitions.len(), 1);
        assert_eq!(fsm_to_xml(&reopened.fsm), fsm_to_xml(&parsed));

        let from_xml = FsmView::from_xml_inner(&xml, Language::En).unwrap();
        assert_eq!(from_xml.fsm.states.len(), 2);
        assert!(FsmView::from_xml_inner("<not-fsm/>", Language::En).is_err());
    }

    #[test]
    fn export_svg_writes_svg_document() {
        let dir = TempDirGuard::new("svg");
        let path = dir.0.join("machine.svg");
        let mut view = FsmView::new_inner(Language::En);
        view.add_state_inner();
        view.export_svg(&path).unwrap();
        let svg = std::fs::read_to_string(&path).unwrap();
        assert!(svg.contains("<svg"));
        assert!(svg.contains("</svg>"));
    }

    #[test]
    fn optimize_and_transition_table_do_not_panic() {
        let mut view = FsmView::new_inner(Language::En);
        view.fsm = FSMDemos::blink();
        view.optimize_inner().unwrap();
        assert_eq!(view.fsm.states.len(), 2);

        let table = view.transition_table_inner().unwrap();
        assert!(table.rows() > 0);
        assert!(table.result_count() > 0);

        let mut view = FsmView::new_inner(Language::En);
        view.add_state_inner();
        view.selected_state = Some(0);
        view.add_transition_inner().unwrap();
        view.optimize_inner().unwrap();
        let table = view.transition_table_inner().unwrap();
        assert!(table.rows() > 0);
    }

    #[test]
    fn counter_circuit_generates_parseable_dig_xml() {
        let mut view = FsmView::new_inner(Language::En);
        view.fsm = FSMDemos::blink();
        let xml = view.counter_circuit_inner().unwrap();
        assert!(xml.contains("<circuit"));
        assert!(xml.contains("D_FF") || xml.contains("JK_FF"));
        let doc = crate::document::SchematicDocument::from_xml(&xml).unwrap();
        assert!(!doc.circuit().elements.is_empty());

        let view = FsmView::new_inner(Language::En);
        let xml = view.counter_circuit_inner().unwrap();
        assert!(xml.contains("<circuit"));

        let mut view = FsmView::new_inner(Language::En);
        view.add_state_inner();
        view.selected_state = Some(0);
        view.add_transition_inner().unwrap();
        view.fsm.set_state_values(0, "R=1");
        view.fsm.set_transition_condition(0, "go");
        let xml = view.counter_circuit_inner().unwrap();
        assert!(xml.contains("<circuit"));
        assert!(xml.contains("R"));
        let doc = crate::document::SchematicDocument::from_xml(&xml).unwrap();
        assert!(!doc.circuit().elements.is_empty());
    }

    #[test]
    fn optimize_rejects_huge_state_space() {
        let mut view = FsmView::new_inner(Language::En);
        view.fsm = FSMDemos::rot_decoder();
        assert!(view.optimize_inner().is_err());
    }

    #[test]
    fn edit_fields_commit_and_cancel() {
        let mut view = FsmView::new_inner(Language::En);
        view.selected_state = Some(0);
        view.editing = Some(FsmField::StateName);
        view.edit_buffer = "running".to_string();
        assert!(view.commit_edit());
        assert_eq!(view.fsm.states[0].name, "running");
        assert!(view.is_dirty());

        view.editing = Some(FsmField::StateOutputs);
        view.edit_buffer = "A=1".to_string();
        assert!(view.commit_edit());
        assert_eq!(view.fsm.states[0].values, "A=1");

        view.add_state_inner();
        view.selected_state = Some(0);
        view.add_transition_inner().unwrap();
        view.editing = Some(FsmField::TransitionCondition);
        view.edit_buffer = "go".to_string();
        assert!(view.commit_edit());
        assert_eq!(view.fsm.transitions[0].condition, "go");

        view.editing = Some(FsmField::TransitionCondition);
        view.edit_buffer = "ignored".to_string();
        view.cancel_edit();
        assert_eq!(view.fsm.transitions[0].condition, "go");
        assert!(view.editing.is_none());
    }

    #[test]
    fn move_toggle_and_cycle_endpoints() {
        let mut view = FsmView::new_inner(Language::En);
        view.add_state_inner();
        view.selected_state = Some(0);
        let before = view.fsm.states[0].position;
        assert!(view.move_selected_state_inner(RASTER, 0.0));
        assert_eq!(view.fsm.states[0].position.x, before.x + RASTER);
        assert!(view.toggle_initial_inner());
        assert!(!view.fsm.states[0].is_initial);
        assert!(view.toggle_initial_inner());
        assert!(view.fsm.states[0].is_initial);

        view.add_transition_inner().unwrap();
        assert!(view.cycle_endpoint_inner(true, 1));
        assert_eq!(view.fsm.transitions[0].from, 1);
        assert!(view.cycle_endpoint_inner(false, -1));
        assert_eq!(view.fsm.transitions[0].to, 0);
    }

    #[test]
    fn zoom_and_fit_update_transform() {
        let mut view = FsmView::new_inner(Language::En);
        view.zoom_inner(ZOOM_STEP);
        assert!(view.transform.scale > 1.0);
        for _ in 0..40 {
            view.zoom_inner(ZOOM_STEP);
        }
        assert_eq!(view.transform.scale, MAX_ZOOM);
        for _ in 0..80 {
            view.zoom_inner(1.0 / ZOOM_STEP);
        }
        assert_eq!(view.transform.scale, MIN_ZOOM);
        view.fit_inner();
        assert_eq!(view.transform, FsmTransform::identity());
    }

    #[test]
    fn atomic_write_replaces_existing_file() {
        let dir = TempDirGuard::new("atomic");
        let path = dir.0.join("nested").join("out.txt");
        atomic_write(&path, "first").unwrap();
        atomic_write(&path, "second").unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "second");
        let leftovers: Vec<_> = std::fs::read_dir(path.parent().unwrap())
            .unwrap()
            .filter_map(|e| e.ok())
            .filter(|e| e.file_name().to_string_lossy().contains(".tmp."))
            .collect();
        assert!(leftovers.is_empty());
    }
}
