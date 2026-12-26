//! Peripheral windows and probe value table view controller (PERIPH-01…09).
//!
//! Renders the runtime state of every peripheral in the circuit as floating
//! windows (Terminal console, Keyboard key matrix, VGA / GraphicCard frame
//! buffer, LED matrix, Telnet traffic log, MIDI event log, rotary encoder and
//! stepper motor) plus a Probe value table.  Window positions and sizes are
//! remembered in an in-memory placement map (`label -> (x, y, w, h)`), and
//! windows can be moved, resized, focused and closed.
//!
//! The controller reads snapshots from [`PeripheralHandle`]s collected while
//! building the model (`digital_components::peripherals::collect_peripherals`)
//! and writes user input back through [`PeripheralInput`].  The shell is
//! responsible for feeding probe rows (`probe_rows_from_model`) and for
//! driving directly-driven peripherals (`drive_direct_peripherals`) after a
//! rotary-encoder input.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::{Arc, Mutex, MutexGuard};

use digital_components::peripherals::{
    MidiEvent, PeripheralHandle, PeripheralInput, PeripheralInstance, PeripheralKind,
    PeripheralState, Rgb, StepperKind, StepperSnapshot, TelnetDirection, TelnetLogEntry,
    keyboard_matrix,
};
use digital_core::model::{Model, SignalSetter};
use digital_ui::tokens::design;
use digital_ui::value_format::{DEFAULT_FORMATTER, ValueFormatter};
use digital_ui::widgets::{self, ButtonSize, ButtonVariant, ControlState, Tone, space};
use digital_ui::{Language, Theme, t};
use gpui::{
    BorderStyle, Bounds, ClickEvent, Context, CursorStyle, Div, ElementId, Entity, EventEmitter,
    FocusHandle, Focusable, FontWeight, IntoElement, KeyDownEvent, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, ParentElement, Pixels, Point, Render, SharedString, Subscription,
    Window, canvas, div, point, prelude::*, px, quad, rgba, size,
};

use crate::skin;
use crate::text_input::{TextInput, TextInputEvent};

/// Stable window key of the Probe value table.
pub const PROBE_KEY: &str = "Probe";

/// Default window height in `layout.row` units per kind.
const TERMINAL_ROWS: f32 = 14.0;
const KEYBOARD_ROWS: f32 = 15.0;
const VGA_ROWS: f32 = 16.0;
const GRAPHIC_ROWS: f32 = 15.0;
const LED_ROWS: f32 = 14.0;
const TELNET_ROWS: f32 = 14.0;
const MIDI_ROWS: f32 = 14.0;
const ROT_ROWS: f32 = 12.0;
const STEPPER_ROWS: f32 = 12.0;
const PROBE_ROWS: f32 = 16.0;
/// Width scale (of `layout.palette_width`) for narrow windows.
const NARROW_WIDTH_SCALE: f32 = 0.8;
/// Width scale (of `layout.palette_width`) for the probe table.
const PROBE_WIDTH_SCALE: f32 = 0.9;
/// Minimum window width (of `layout.left_panel`).
const MIN_WIDTH_SCALE: f32 = 0.75;
/// Minimum window height in `layout.row` units.
const MIN_HEIGHT_ROWS: f32 = 6.0;
/// Cascade offset per open window in `layout.row` units.
const CASCADE_STEP_ROWS: f32 = 0.75;
/// Maximum lines rendered in the terminal console.
const TERMINAL_MAX_LINES: usize = 200;
/// Terminal line height multiplier.
const TERMINAL_LINE_HEIGHT: f32 = 1.35;
/// Keyboard key width in `layout.control` units.
const KEY_WIDTH_CONTROLS: f32 = 1.6;
/// Width multiplier for wide keys (Backspace, Enter, Space).
const KEY_WIDE_FACTOR: f32 = 2.0;
/// Knob diameter in `layout.row` units.
const KNOB_ROWS: f32 = 4.0;
/// Probe value column width (of `layout.left_panel`).
const PROBE_VALUE_WIDTH_SCALE: f32 = 1.2;
/// Probe bit-width column width in `layout.row` units.
const PROBE_BITS_WIDTH_ROWS: f32 = 1.6;
/// Height of one Probe row in `layout.row` units (matches `widgets::list_row`).
const PROBE_ROW_HEIGHT_ROWS: f32 = 1.0;
/// Width of the Probe row reorder buttons in `layout.control` units.
const PROBE_MOVE_BUTTON_CONTROL_SCALE: f32 = 0.9;
/// Maximum framebuffer columns painted per frame.
const MAX_PAINT_COLS: usize = 320;
/// Maximum framebuffer rows painted per frame.
const MAX_PAINT_ROWS: usize = 240;
/// Fallback maximum window size when the root bounds are unknown.
const MAX_WINDOW_SIZE: f32 = 4096.0;

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// Floating window rectangle in logical pixels.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Placement {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Placement {
    pub const fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }

    pub const fn from_tuple(t: (f32, f32, f32, f32)) -> Self {
        Self {
            x: t.0,
            y: t.1,
            w: t.2,
            h: t.3,
        }
    }

    pub const fn to_tuple(self) -> (f32, f32, f32, f32) {
        (self.x, self.y, self.w, self.h)
    }
}

/// One row of the Probe value table.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProbeRow {
    pub name: String,
    pub value: String,
    pub bits: u32,
    pub editable: bool,
    pub high_z: bool,
}

/// Kind of a floating window managed by [`PeriphView`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PeriphWindowKind {
    Terminal,
    Keyboard,
    Vga,
    GraphicCard,
    LedMatrix,
    Telnet,
    Midi,
    RotEncoder,
    StepperMotorUnipolar,
    StepperMotorBipolar,
    Probe,
}

impl PeriphWindowKind {
    pub fn from_peripheral(kind: PeripheralKind) -> Self {
        match kind {
            PeripheralKind::Terminal => PeriphWindowKind::Terminal,
            PeripheralKind::Keyboard => PeriphWindowKind::Keyboard,
            PeripheralKind::Vga => PeriphWindowKind::Vga,
            PeripheralKind::GraphicCard => PeriphWindowKind::GraphicCard,
            PeripheralKind::LedMatrix => PeriphWindowKind::LedMatrix,
            PeripheralKind::Telnet => PeriphWindowKind::Telnet,
            PeripheralKind::Midi => PeriphWindowKind::Midi,
            PeripheralKind::RotEncoder => PeriphWindowKind::RotEncoder,
            PeripheralKind::StepperMotorUnipolar => PeriphWindowKind::StepperMotorUnipolar,
            PeripheralKind::StepperMotorBipolar => PeriphWindowKind::StepperMotorBipolar,
        }
    }

    /// Localized window kind name.
    pub fn i18n_key(self) -> &'static str {
        match self {
            PeriphWindowKind::Terminal => "periph.terminal",
            PeriphWindowKind::Keyboard => "periph.keyboard",
            PeriphWindowKind::Vga => "periph.vga",
            PeriphWindowKind::GraphicCard => "periph.graphic_card",
            PeriphWindowKind::LedMatrix => "periph.led_matrix",
            PeriphWindowKind::Telnet => "periph.telnet",
            PeriphWindowKind::Midi => "periph.midi",
            PeriphWindowKind::RotEncoder => "periph.rot_encoder",
            PeriphWindowKind::StepperMotorUnipolar => "periph.stepper_unipolar",
            PeriphWindowKind::StepperMotorBipolar => "periph.stepper_bipolar",
            PeriphWindowKind::Probe => "periph.probe",
        }
    }

    /// Default window size derived from the layout tokens.
    pub fn default_size(self) -> (f32, f32) {
        let l = design().layout;
        match self {
            PeriphWindowKind::Terminal => (l.palette_width, l.row * TERMINAL_ROWS),
            PeriphWindowKind::Keyboard => (l.palette_width, l.row * KEYBOARD_ROWS),
            PeriphWindowKind::Vga => (l.palette_width, l.row * VGA_ROWS),
            PeriphWindowKind::GraphicCard => (l.palette_width, l.row * GRAPHIC_ROWS),
            PeriphWindowKind::LedMatrix => (l.left_panel + l.right_panel, l.row * LED_ROWS),
            PeriphWindowKind::Telnet => (l.palette_width * NARROW_WIDTH_SCALE, l.row * TELNET_ROWS),
            PeriphWindowKind::Midi => (l.palette_width * NARROW_WIDTH_SCALE, l.row * MIDI_ROWS),
            PeriphWindowKind::RotEncoder => (l.left_panel + l.right_panel, l.row * ROT_ROWS),
            PeriphWindowKind::StepperMotorUnipolar | PeriphWindowKind::StepperMotorBipolar => {
                (l.left_panel + l.right_panel, l.row * STEPPER_ROWS)
            }
            PeriphWindowKind::Probe => (l.palette_width * PROBE_WIDTH_SCALE, l.row * PROBE_ROWS),
        }
    }

    /// Minimum window size derived from the layout tokens.
    pub fn min_size(self) -> (f32, f32) {
        let l = design().layout;
        (l.left_panel * MIN_WIDTH_SCALE, l.row * MIN_HEIGHT_ROWS)
    }
}

/// Events emitted by [`PeriphView`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PeriphViewEvent {
    /// The peripheral overlay should close.
    Close,
    /// Localized message for the shell toast.
    Toast(String),
    /// A peripheral window was closed (window key).
    WindowClosed(String),
    /// A peripheral window gained focus (window key).
    Focused(String),
    /// Input produced by a peripheral window.
    Input(PeripheralInput),
}

/// Content of one floating peripheral window.
#[derive(Clone, Debug)]
pub struct PeriphWindow {
    /// Unique window key (instance label, or `label #N` for duplicates).
    pub label: String,
    /// Original element label (may be empty).
    pub instance_label: String,
    /// Display label used as the base of the window key.
    pub display_label: String,
    pub kind: PeriphWindowKind,
    pub handle: Option<PeripheralHandle>,
    pub placement: Placement,
    pub z: u64,
    /// Text typed into the terminal / keyboard / telnet input bar.
    pub input: String,
    /// Selected row of the Probe table.
    pub selected_probe: Option<usize>,
    /// In-progress Probe value edit.
    pub probe_edit: Option<String>,
    /// Cached runtime snapshot.
    pub snapshot: Option<PeripheralState>,
    /// Explicit bank selected in the GraphicCard window.
    pub bank_view: Option<bool>,
}

impl PeriphWindow {
    /// Localized window title.
    pub fn title(&self, lang: Language) -> String {
        if self.kind == PeriphWindowKind::Probe {
            return t(lang, "periph.probe").to_owned();
        }
        let base = if self.instance_label.trim().is_empty() {
            t(lang, self.kind.i18n_key()).to_owned()
        } else {
            self.instance_label.clone()
        };
        let suffix = self
            .label
            .strip_prefix(&self.display_label)
            .map(str::trim)
            .unwrap_or("");
        if suffix.is_empty() {
            base
        } else {
            format!("{base} {suffix}")
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum InputField {
    Terminal,
    Keyboard,
    Telnet,
    Probe,
}

impl InputField {
    fn placeholder_key(self) -> &'static str {
        match self {
            InputField::Terminal => "periph.terminal_input",
            InputField::Keyboard => "periph.keyboard_input",
            InputField::Telnet => "periph.telnet_send",
            InputField::Probe => "periph.probe_edit",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct InputTarget {
    label: String,
    field: InputField,
}

#[derive(Clone, Debug)]
enum DragState {
    Move {
        label: String,
        pointer: (f32, f32),
        origin: Placement,
    },
    Resize {
        label: String,
        pointer: (f32, f32),
        origin: Placement,
    },
    ProbeRow {
        label: String,
        index: usize,
        pointer: (f32, f32),
    },
}

impl DragState {
    fn label(&self) -> &str {
        match self {
            DragState::Move { label, .. }
            | DragState::Resize { label, .. }
            | DragState::ProbeRow { label, .. } => label,
        }
    }
}

#[derive(Clone, Copy, Debug, Default)]
struct RootBounds {
    x: f32,
    y: f32,
    w: f32,
    h: f32,
}

/// Keeps a floating window inside the peripheral overlay's root bounds.
fn clamp_placement_to_bounds(placement: Placement, bounds: RootBounds) -> Placement {
    if bounds.w <= 0.0 || bounds.h <= 0.0 {
        return placement;
    }
    let w = placement.w.min(bounds.w);
    let h = placement.h.min(bounds.h);
    Placement {
        x: placement.x.clamp(0.0, (bounds.w - w).max(0.0)),
        y: placement.y.clamp(0.0, (bounds.h - h).max(0.0)),
        w,
        h,
    }
}

/// Errors produced while writing a Probe value.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProbeWriteError {
    NotFound,
    ReadOnly,
    Invalid,
}

/// Peripheral windows and Probe value table view controller.
pub struct PeriphView {
    lang: Language,
    instances: Vec<PeripheralInstance>,
    windows: Vec<PeriphWindow>,
    placements: HashMap<String, Placement>,
    dismissed: HashSet<String>,
    focused: Option<String>,
    z_counter: u64,
    probe_rows: Vec<ProbeRow>,
    probe_order: Vec<String>,
    probe_open: bool,
    drag: Option<DragState>,
    input_target: Option<InputTarget>,
    input: Option<Entity<TextInput>>,
    _input_sub: Option<Subscription>,
    focus_handle: Option<FocusHandle>,
    bounds: Rc<RefCell<RootBounds>>,
}

impl EventEmitter<PeriphViewEvent> for PeriphView {}

impl PeriphView {
    /// Creates an empty peripheral view.
    pub fn new(lang: Language, cx: &mut Context<Self>) -> Self {
        let mut view = Self::new_inner(lang);
        view.focus_handle = Some(cx.focus_handle());
        let placeholder = t(lang, "periph.input_placeholder");
        let input = cx.new(|cx| TextInput::new(placeholder, cx));
        let sub = cx.subscribe(
            &input,
            |this: &mut Self, _input, event: &TextInputEvent, cx| {
                this.on_input_event(event, cx);
            },
        );
        view.input = Some(input);
        view._input_sub = Some(sub);
        view
    }

    fn new_inner(lang: Language) -> Self {
        Self {
            lang,
            instances: Vec::new(),
            windows: Vec::new(),
            placements: HashMap::new(),
            dismissed: HashSet::new(),
            focused: None,
            z_counter: 0,
            probe_rows: Vec::new(),
            probe_order: Vec::new(),
            probe_open: false,
            drag: None,
            input_target: None,
            input: None,
            _input_sub: None,
            focus_handle: None,
            bounds: Rc::new(RefCell::new(RootBounds::default())),
        }
    }

    /// Updates the UI language.
    pub fn set_language(&mut self, lang: Language, cx: &mut Context<Self>) {
        self.lang = lang;
        if let Some(target) = &self.input_target
            && let Some(input) = &self.input
        {
            let placeholder = t(lang, target.field.placeholder_key());
            input.update(cx, |input, cx| input.set_placeholder(placeholder, cx));
        }
        cx.notify();
    }

    /// Available peripheral instances.
    pub fn instances(&self) -> &[PeripheralInstance] {
        &self.instances
    }

    /// Replaces the available peripherals, keeping open windows and their
    /// remembered placements.  New peripherals open automatically unless the
    /// user closed their window earlier.
    pub fn set_instances(&mut self, instances: Vec<PeripheralInstance>, cx: &mut Context<Self>) {
        self.set_instances_inner(instances);
        cx.notify();
    }

    fn set_instances_inner(&mut self, instances: Vec<PeripheralInstance>) {
        self.instances = instances;
        let keys = instance_keys(&self.instances);
        let mut removed = Vec::new();
        for window in &mut self.windows {
            if window.kind == PeriphWindowKind::Probe {
                continue;
            }
            if let Some(pos) = keys.iter().position(|key| key == &window.label) {
                let inst = &self.instances[pos];
                window.handle = Some(inst.handle.clone());
                window.kind = PeriphWindowKind::from_peripheral(inst.kind);
                window.instance_label = inst.label.clone();
                window.display_label = inst.display_label();
                refresh_window_snapshot(window);
            } else {
                removed.push(window.label.clone());
            }
        }
        for label in removed {
            self.remove_window_inner(&label);
            self.dismissed.remove(&label);
        }
        let to_open: Vec<(String, PeriphWindowKind)> = self
            .instances
            .iter()
            .zip(keys.iter())
            .filter(|(_, key)| {
                !self.dismissed.contains(*key)
                    && !self.windows.iter().any(|window| &window.label == *key)
            })
            .map(|(inst, key)| (key.clone(), PeriphWindowKind::from_peripheral(inst.kind)))
            .collect();
        for (key, kind) in to_open {
            self.open_window_inner(&key, kind, false);
        }
    }

    /// Adds one peripheral instance and opens its window.
    pub fn add_instance(&mut self, instance: PeripheralInstance, cx: &mut Context<Self>) {
        self.instances.push(instance);
        let keys = instance_keys(&self.instances);
        if let Some(key) = keys.last().cloned()
            && !self.dismissed.contains(&key)
            && !self.windows.iter().any(|window| window.label == key)
            && let Some(inst) = self.instances.last()
        {
            let kind = PeriphWindowKind::from_peripheral(inst.kind);
            self.open_window_inner(&key, kind, false);
        }
        cx.notify();
    }

    /// Open windows in z-order (bottom first).
    pub fn windows(&self) -> &[PeriphWindow] {
        &self.windows
    }

    /// Looks up an open window by key.
    pub fn window(&self, label: &str) -> Option<&PeriphWindow> {
        self.windows.iter().find(|window| window.label == label)
    }

    fn window_mut(&mut self, label: &str) -> Option<&mut PeriphWindow> {
        self.windows.iter_mut().find(|window| window.label == label)
    }

    /// Currently focused window key.
    pub fn focused(&self) -> Option<&str> {
        self.focused.as_deref()
    }

    /// Keyboard focus handle of the peripheral overlay, if created with a context.
    pub fn focus_handle(&self) -> Option<FocusHandle> {
        self.focus_handle.clone()
    }

    /// Currently focused window.
    pub fn focused_window(&self) -> Option<&PeriphWindow> {
        self.focused.as_deref().and_then(|label| self.window(label))
    }

    /// Remembered placement of a window key.
    pub fn placement(&self, label: &str) -> Option<Placement> {
        self.placements.get(label).copied()
    }

    /// In-memory placement map (`label -> (x, y, w, h)`).
    pub fn placements(&self) -> &HashMap<String, Placement> {
        &self.placements
    }

    /// Opens (or focuses) the window for an available peripheral.
    pub fn open_window(&mut self, label: &str, cx: &mut Context<Self>) -> bool {
        let keys = instance_keys(&self.instances);
        let Some(pos) = keys.iter().position(|key| key == label) else {
            return false;
        };
        let kind = PeriphWindowKind::from_peripheral(self.instances[pos].kind);
        let opened = self.open_window_inner(label, kind, true);
        cx.notify();
        opened
    }

    /// Opens (or focuses) the first peripheral of `kind`.
    pub fn open_kind(&mut self, kind: PeripheralKind, cx: &mut Context<Self>) -> bool {
        let keys = instance_keys(&self.instances);
        let Some(pos) = self.instances.iter().position(|inst| inst.kind == kind) else {
            return false;
        };
        let key = keys[pos].clone();
        let opened = self.open_window_inner(&key, PeriphWindowKind::from_peripheral(kind), true);
        cx.notify();
        opened
    }

    /// Opens every available peripheral window.
    pub fn open_all(&mut self, cx: &mut Context<Self>) {
        let keys = instance_keys(&self.instances);
        let to_open: Vec<(String, PeriphWindowKind)> = self
            .instances
            .iter()
            .zip(keys.iter())
            .map(|(inst, key)| (key.clone(), PeriphWindowKind::from_peripheral(inst.kind)))
            .collect();
        for (key, kind) in to_open {
            self.open_window_inner(&key, kind, false);
        }
        cx.notify();
    }

    fn open_window_inner(&mut self, key: &str, kind: PeriphWindowKind, focus: bool) -> bool {
        if self.windows.iter().any(|window| window.label == key) {
            if focus {
                self.focus_window_inner(key);
            }
            return false;
        }
        let (handle, instance_label, display_label) = if kind == PeriphWindowKind::Probe {
            (None, String::new(), PROBE_KEY.to_string())
        } else {
            let keys = instance_keys(&self.instances);
            let Some(pos) = keys.iter().position(|k| k == key) else {
                return false;
            };
            let inst = &self.instances[pos];
            (
                Some(inst.handle.clone()),
                inst.label.clone(),
                inst.display_label(),
            )
        };
        let placement = self.placements.get(key).copied().unwrap_or_else(|| {
            let placement = self.default_placement(kind);
            self.placements.insert(key.to_string(), placement);
            placement
        });
        let placement = clamp_placement_to_bounds(placement, *self.bounds.borrow());
        self.z_counter = self.z_counter.wrapping_add(1);
        let z = self.z_counter;
        let mut window = PeriphWindow {
            label: key.to_string(),
            instance_label,
            display_label,
            kind,
            handle,
            placement,
            z,
            input: String::new(),
            selected_probe: None,
            probe_edit: None,
            snapshot: None,
            bank_view: None,
        };
        refresh_window_snapshot(&mut window);
        self.windows.push(window);
        self.dismissed.remove(key);
        if kind == PeriphWindowKind::Probe {
            self.probe_open = true;
        }
        if focus {
            self.focused = Some(key.to_string());
        }
        true
    }

    /// Closes a window, remembering its placement.
    pub fn close_window(&mut self, label: &str, cx: &mut Context<Self>) -> bool {
        let closed = self.remove_window_inner(label);
        if closed {
            cx.emit(PeriphViewEvent::WindowClosed(label.to_string()));
            cx.notify();
        }
        closed
    }

    fn remove_window_inner(&mut self, label: &str) -> bool {
        let Some(index) = self.windows.iter().position(|window| window.label == label) else {
            return false;
        };
        let removed = self.windows.remove(index);
        if removed.kind == PeriphWindowKind::Probe {
            self.probe_open = false;
        } else {
            self.dismissed.insert(label.to_string());
        }
        if self.focused.as_deref() == Some(label) {
            self.focused = self
                .windows
                .iter()
                .max_by_key(|window| window.z)
                .map(|window| window.label.clone());
        }
        if self
            .input_target
            .as_ref()
            .is_some_and(|target| target.label == label)
        {
            self.input_target = None;
        }
        if self.drag.as_ref().is_some_and(|drag| drag.label() == label) {
            self.drag = None;
        }
        true
    }

    /// Closes every window without forgetting placements.
    pub fn close_all(&mut self, cx: &mut Context<Self>) {
        self.windows.clear();
        self.focused = None;
        self.probe_open = false;
        self.drag = None;
        self.input_target = None;
        cx.notify();
    }

    /// Brings a window to the front and focuses it.
    pub fn focus_window(&mut self, label: &str, cx: &mut Context<Self>) -> bool {
        let focused = self.focus_window_inner(label);
        if focused {
            cx.notify();
        }
        focused
    }

    fn focus_window_inner(&mut self, label: &str) -> bool {
        let Some(index) = self.windows.iter().position(|window| window.label == label) else {
            return false;
        };
        self.z_counter = self.z_counter.wrapping_add(1);
        let z = self.z_counter;
        self.windows[index].z = z;
        self.focused = Some(label.to_string());
        true
    }

    /// Stores a placement (clamped to the minimum window size).
    pub fn set_placement(&mut self, label: &str, placement: Placement, cx: &mut Context<Self>) {
        self.set_placement_inner(label, placement);
        cx.notify();
    }

    fn set_placement_inner(&mut self, label: &str, placement: Placement) -> bool {
        let kind = self
            .window(label)
            .map(|window| window.kind)
            .unwrap_or(PeriphWindowKind::Terminal);
        let (min_w, min_h) = kind.min_size();
        let clamped = Placement {
            x: placement.x.max(0.0),
            y: placement.y.max(0.0),
            w: placement.w.max(min_w),
            h: placement.h.max(min_h),
        };
        self.placements.insert(label.to_string(), clamped);
        if let Some(window) = self.window_mut(label) {
            window.placement = clamped;
        }
        true
    }

    /// Moves a window to `(x, y)` and remembers the placement.
    pub fn move_window(&mut self, label: &str, x: f32, y: f32, cx: &mut Context<Self>) -> bool {
        let moved = self.move_window_inner(label, x, y);
        if moved {
            cx.notify();
        }
        moved
    }

    fn move_window_inner(&mut self, label: &str, x: f32, y: f32) -> bool {
        let Some(window) = self.window(label) else {
            return false;
        };
        let placement = Placement {
            x: x.max(0.0),
            y: y.max(0.0),
            w: window.placement.w,
            h: window.placement.h,
        };
        self.apply_placement(label, placement);
        true
    }

    /// Resizes a window and remembers the placement.
    pub fn resize_window(&mut self, label: &str, w: f32, h: f32, cx: &mut Context<Self>) -> bool {
        let resized = self.resize_window_inner(label, w, h);
        if resized {
            cx.notify();
        }
        resized
    }

    fn resize_window_inner(&mut self, label: &str, w: f32, h: f32) -> bool {
        let Some(window) = self.window(label) else {
            return false;
        };
        let (min_w, min_h) = window.kind.min_size();
        let placement = Placement {
            x: window.placement.x,
            y: window.placement.y,
            w: w.max(min_w),
            h: h.max(min_h),
        };
        self.apply_placement(label, placement);
        true
    }

    fn apply_placement(&mut self, label: &str, placement: Placement) {
        self.placements.insert(label.to_string(), placement);
        if let Some(window) = self.window_mut(label) {
            window.placement = placement;
        }
    }

    fn default_placement(&self, kind: PeriphWindowKind) -> Placement {
        let l = design().layout;
        let (w, h) = kind.default_size();
        let step = l.row * CASCADE_STEP_ROWS;
        let index = self.windows.len() as f32;
        let bounds = *self.bounds.borrow();
        let (max_w, max_h) = if bounds.w > 0.0 && bounds.h > 0.0 {
            (bounds.w, bounds.h)
        } else {
            (MAX_WINDOW_SIZE, MAX_WINDOW_SIZE)
        };
        let w = w.min(max_w);
        let h = h.min(max_h);
        Placement {
            x: (l.left_panel * 0.5 + index * step).min((max_w - w).max(0.0)),
            y: (l.toolbar * 2.0 + index * step).min((max_h - h).max(0.0)),
            w,
            h,
        }
    }

    /// Probe table rows.
    pub fn probe_rows(&self) -> &[ProbeRow] {
        &self.probe_rows
    }

    /// Replaces the Probe table rows (built with [`probe_rows_from_model`]).
    pub fn set_probe_rows(&mut self, rows: Vec<ProbeRow>, cx: &mut Context<Self>) {
        self.set_probe_rows_inner(rows);
        cx.notify();
    }

    fn set_probe_rows_inner(&mut self, rows: Vec<ProbeRow>) {
        let selected_name = self.selected_probe_name(PROBE_KEY);
        let mut rows = rows;
        order_probe_rows(&mut rows, &self.probe_order);
        self.probe_rows = rows;
        let len = self.probe_rows.len();
        let new_selected =
            selected_name.and_then(|name| self.probe_rows.iter().position(|row| row.name == name));
        if let Some(window) = self.window_mut(PROBE_KEY) {
            if new_selected.is_some() {
                window.selected_probe = new_selected;
            }
            if let Some(selected) = window.selected_probe {
                window.selected_probe = if len == 0 {
                    None
                } else {
                    Some(selected.min(len - 1))
                };
            }
        }
    }

    /// Saved Probe row order (signal names, Java `measurementOrdering`).
    pub fn probe_order(&self) -> &[String] {
        &self.probe_order
    }

    /// Replaces the saved Probe row order and reorders the current rows.
    pub fn set_probe_order(&mut self, order: Vec<String>, cx: &mut Context<Self>) {
        self.set_probe_order_inner(order);
        cx.notify();
    }

    fn set_probe_order_inner(&mut self, order: Vec<String>) {
        self.probe_order = order;
        let order = self.probe_order.clone();
        order_probe_rows(&mut self.probe_rows, &order);
    }

    /// Moves a Probe row to another index and remembers the new order.
    pub fn move_probe_row(&mut self, from: usize, to: usize, cx: &mut Context<Self>) -> bool {
        let moved = self.move_probe_row_inner(from, to);
        if moved {
            cx.notify();
        }
        moved
    }

    fn move_probe_row_inner(&mut self, from: usize, to: usize) -> bool {
        let len = self.probe_rows.len();
        if from >= len || to >= len || from == to {
            return false;
        }
        let row = self.probe_rows.remove(from);
        self.probe_rows.insert(to, row);
        self.probe_order = self.probe_rows.iter().map(|row| row.name.clone()).collect();
        true
    }

    /// Moves a Probe row one position up.
    pub fn move_probe_row_up(&mut self, index: usize, cx: &mut Context<Self>) -> bool {
        let moved = self.move_probe_row_up_inner(index);
        if moved {
            cx.notify();
        }
        moved
    }

    fn move_probe_row_up_inner(&mut self, index: usize) -> bool {
        if index == 0 {
            return false;
        }
        self.move_probe_row_inner(index, index - 1)
    }

    /// Moves a Probe row one position down.
    pub fn move_probe_row_down(&mut self, index: usize, cx: &mut Context<Self>) -> bool {
        let moved = self.move_probe_row_down_inner(index);
        if moved {
            cx.notify();
        }
        moved
    }

    fn move_probe_row_down_inner(&mut self, index: usize) -> bool {
        self.move_probe_row_inner(index, index + 1)
    }

    /// Serializes remembered window placements and the Probe row order as JSON
    /// so the shell can persist them across sessions.
    pub fn to_config(&self) -> String {
        let mut out = String::from("{\"placements\":{");
        let mut keys: Vec<&String> = self.placements.keys().collect();
        keys.sort();
        for (i, key) in keys.iter().enumerate() {
            if i > 0 {
                out.push(',');
            }
            let p = self.placements[*key];
            out.push_str(&format!(
                "{}:{{\"x\":{},\"y\":{},\"w\":{},\"h\":{}}}",
                json_string(key),
                json_number(p.x),
                json_number(p.y),
                json_number(p.w),
                json_number(p.h)
            ));
        }
        out.push_str("},\"probe_order\":[");
        for (i, name) in self.probe_order.iter().enumerate() {
            if i > 0 {
                out.push(',');
            }
            out.push_str(&json_string(name));
        }
        out.push_str("]}");
        out
    }

    /// Restores placements and the Probe row order from [`Self::to_config`].
    #[allow(clippy::wrong_self_convention)]
    pub fn from_config(&mut self, config: &str, cx: &mut Context<Self>) -> bool {
        let restored = self.from_config_inner(config);
        if restored {
            cx.notify();
        }
        restored
    }

    #[allow(clippy::wrong_self_convention)]
    fn from_config_inner(&mut self, config: &str) -> bool {
        let Some(value) = parse_json(config) else {
            return false;
        };
        if !matches!(value, JsonValue::Object(_)) {
            return false;
        }
        let mut new_placements = None;
        if let Some(placements) = value.get("placements") {
            let JsonValue::Object(entries) = placements else {
                return false;
            };
            let mut restored = HashMap::new();
            for (label, p) in entries {
                let (Some(x), Some(y), Some(w), Some(h)) = (
                    p.get("x").and_then(JsonValue::as_f64),
                    p.get("y").and_then(JsonValue::as_f64),
                    p.get("w").and_then(JsonValue::as_f64),
                    p.get("h").and_then(JsonValue::as_f64),
                ) else {
                    continue;
                };
                restored.insert(
                    label.clone(),
                    Placement::new(x as f32, y as f32, w as f32, h as f32),
                );
            }
            new_placements = Some(restored);
        }
        let mut new_order = None;
        if let Some(order) = value.get("probe_order") {
            let JsonValue::Array(items) = order else {
                return false;
            };
            new_order = Some(
                items
                    .iter()
                    .filter_map(|item| item.as_str().map(str::to_string))
                    .collect::<Vec<_>>(),
            );
        }
        if let Some(placements) = new_placements {
            self.placements = placements;
        }
        if let Some(order) = new_order {
            self.probe_order = order;
        }
        for window in &mut self.windows {
            if let Some(placement) = self.placements.get(&window.label).copied() {
                window.placement = placement;
            }
        }
        order_probe_rows(&mut self.probe_rows, &self.probe_order);
        true
    }

    /// Clears everything tied to a simulation run (handles, windows, probe
    /// rows) while keeping remembered placements and the Probe row order.
    /// Mirrors Java `WindowPosManager.shutdown`.
    pub fn clear_handles(&mut self) {
        self.instances.clear();
        self.windows.clear();
        self.dismissed.clear();
        self.focused = None;
        self.probe_rows.clear();
        self.probe_open = false;
        self.drag = None;
        self.input_target = None;
        self.z_counter = 0;
    }

    /// Called by the shell when the simulation stops.
    pub fn on_simulation_stopped(&mut self, cx: &mut Context<Self>) {
        self.clear_handles();
        cx.notify();
    }

    /// True while the Probe window is open.
    pub fn probe_open(&self) -> bool {
        self.probe_open
    }

    /// Opens (or focuses) the Probe value table window.
    pub fn open_probe(&mut self, cx: &mut Context<Self>) {
        self.open_probe_inner();
        cx.notify();
    }

    fn open_probe_inner(&mut self) -> bool {
        let opened = self.open_window_inner(PROBE_KEY, PeriphWindowKind::Probe, true);
        self.probe_open = true;
        opened
    }

    /// Closes the Probe value table window.
    pub fn close_probe(&mut self, cx: &mut Context<Self>) {
        self.close_probe_inner();
        cx.notify();
    }

    fn close_probe_inner(&mut self) -> bool {
        let closed = self.remove_window_inner(PROBE_KEY);
        self.probe_open = false;
        closed
    }

    /// Re-reads every peripheral snapshot.
    pub fn refresh(&mut self, cx: &mut Context<Self>) {
        self.refresh_inner();
        cx.notify();
    }

    fn refresh_inner(&mut self) {
        for window in &mut self.windows {
            refresh_window_snapshot(window);
        }
    }

    /// Drives directly-driven peripherals (the input-less `RotEncoder`) in
    /// `model`.  Call after a `PeripheralInput::RotEncoder` /
    /// `RotEncoderButton` event, then step the model.
    pub fn drive_direct_peripherals(
        &self,
        model: &mut Model,
    ) -> digital_core::model::CoreResult<()> {
        for window in &self.windows {
            if let Some(handle) = &window.handle {
                handle.drive_model(model)?;
            }
        }
        Ok(())
    }

    /// Appends text to a terminal's display buffer.
    pub fn send_terminal_input(&mut self, label: &str, text: &str, cx: &mut Context<Self>) -> bool {
        let Some(input) = self.send_terminal_input_inner(label, text) else {
            return false;
        };
        cx.emit(PeriphViewEvent::Input(input));
        cx.notify();
        true
    }

    fn send_terminal_input_inner(&mut self, label: &str, text: &str) -> Option<PeripheralInput> {
        let window = self.window_mut(label)?;
        let handle = window.handle.as_ref()?;
        let input = PeripheralInput::Terminal {
            label: label.to_string(),
            text: text.to_string(),
        };
        if !handle.apply_input(&input) {
            return None;
        }
        refresh_window_snapshot(window);
        Some(input)
    }

    /// Pushes one UTF-16 code unit into a keyboard queue.
    pub fn press_key(&mut self, label: &str, code: u16, cx: &mut Context<Self>) -> bool {
        let Some(input) = self.press_key_inner(label, code) else {
            return false;
        };
        cx.emit(PeriphViewEvent::Input(input));
        cx.notify();
        true
    }

    fn press_key_inner(&mut self, label: &str, code: u16) -> Option<PeripheralInput> {
        let window = self.window_mut(label)?;
        let handle = window.handle.as_ref()?;
        let input = PeripheralInput::Keyboard {
            label: label.to_string(),
            code,
        };
        if !handle.apply_input(&input) {
            return None;
        }
        refresh_window_snapshot(window);
        Some(input)
    }

    /// Pushes text into a keyboard queue.
    pub fn send_keyboard_text(&mut self, label: &str, text: &str, cx: &mut Context<Self>) -> bool {
        let Some(input) = self.send_keyboard_text_inner(label, text) else {
            return false;
        };
        cx.emit(PeriphViewEvent::Input(input));
        cx.notify();
        true
    }

    fn send_keyboard_text_inner(&mut self, label: &str, text: &str) -> Option<PeripheralInput> {
        let window = self.window_mut(label)?;
        let handle = window.handle.as_ref()?;
        let input = PeripheralInput::KeyboardText {
            label: label.to_string(),
            text: text.to_string(),
        };
        if !handle.apply_input(&input) {
            return None;
        }
        refresh_window_snapshot(window);
        Some(input)
    }

    /// Sends UTF-8 text to the connected telnet client.
    pub fn send_telnet(&mut self, label: &str, text: &str, cx: &mut Context<Self>) -> bool {
        let Some(input) = self.send_telnet_inner(label, text) else {
            return false;
        };
        cx.emit(PeriphViewEvent::Input(input));
        cx.notify();
        true
    }

    fn send_telnet_inner(&mut self, label: &str, text: &str) -> Option<PeripheralInput> {
        let window = self.window_mut(label)?;
        let handle = window.handle.as_ref()?;
        let input = PeripheralInput::Telnet {
            label: label.to_string(),
            bytes: text.as_bytes().to_vec(),
        };
        if !handle.apply_input(&input) {
            return None;
        }
        refresh_window_snapshot(window);
        Some(input)
    }

    /// Rotates a rotary encoder by `delta` steps.
    pub fn rotate_encoder(&mut self, label: &str, delta: i32, cx: &mut Context<Self>) -> bool {
        let Some(input) = self.rotate_encoder_inner(label, delta) else {
            return false;
        };
        cx.emit(PeriphViewEvent::Input(input));
        cx.notify();
        true
    }

    fn rotate_encoder_inner(&mut self, label: &str, delta: i32) -> Option<PeripheralInput> {
        let window = self.window_mut(label)?;
        let handle = window.handle.as_ref()?;
        let input = PeripheralInput::RotEncoder {
            label: label.to_string(),
            delta,
        };
        if !handle.apply_input(&input) {
            return None;
        }
        refresh_window_snapshot(window);
        Some(input)
    }

    /// Presses or releases the rotary encoder push button.
    pub fn press_encoder_button(
        &mut self,
        label: &str,
        pressed: bool,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(input) = self.press_encoder_button_inner(label, pressed) else {
            return false;
        };
        cx.emit(PeriphViewEvent::Input(input));
        cx.notify();
        true
    }

    fn press_encoder_button_inner(
        &mut self,
        label: &str,
        pressed: bool,
    ) -> Option<PeripheralInput> {
        let window = self.window_mut(label)?;
        let handle = window.handle.as_ref()?;
        let input = PeripheralInput::RotEncoderButton {
            label: label.to_string(),
            pressed,
        };
        if !handle.apply_input(&input) {
            return None;
        }
        refresh_window_snapshot(window);
        Some(input)
    }

    /// Writes a Probe value from its text representation.
    pub fn write_probe(&mut self, name: &str, text: &str, cx: &mut Context<Self>) -> bool {
        match self.write_probe_inner(name, text) {
            Ok(input) => {
                cx.emit(PeriphViewEvent::Input(input));
                cx.notify();
                true
            }
            Err(error) => {
                cx.emit(PeriphViewEvent::Toast(self.probe_error_message(error)));
                cx.notify();
                false
            }
        }
    }

    fn write_probe_inner(
        &mut self,
        name: &str,
        text: &str,
    ) -> Result<PeripheralInput, ProbeWriteError> {
        let Some(index) = self.probe_rows.iter().position(|row| row.name == name) else {
            return Err(ProbeWriteError::NotFound);
        };
        let row = &self.probe_rows[index];
        if !row.editable {
            return Err(ProbeWriteError::ReadOnly);
        }
        let bits = row.bits;
        let (value, high_z) = parse_probe_value(text, bits).ok_or(ProbeWriteError::Invalid)?;
        let input = PeripheralInput::Probe {
            name: name.to_string(),
            value,
            high_z,
        };
        let row = &mut self.probe_rows[index];
        row.value = format_probe_value(value, high_z, bits);
        row.high_z = high_z != 0;
        Ok(input)
    }

    fn probe_error_message(&self, error: ProbeWriteError) -> String {
        match error {
            ProbeWriteError::NotFound => t(self.lang, "periph.probe_not_found").to_owned(),
            ProbeWriteError::ReadOnly => t(self.lang, "periph.probe_readonly").to_owned(),
            ProbeWriteError::Invalid => t(self.lang, "periph.probe_invalid").to_owned(),
        }
    }

    fn selected_probe_name(&self, label: &str) -> Option<String> {
        let window = self.window(label)?;
        let index = window.selected_probe?;
        self.probe_rows.get(index).map(|row| row.name.clone())
    }

    fn select_probe_row_inner(&mut self, label: &str, index: usize) -> bool {
        if index >= self.probe_rows.len() {
            return false;
        }
        let Some(window) = self.window_mut(label) else {
            return false;
        };
        window.selected_probe = Some(index);
        window.probe_edit = None;
        true
    }

    fn set_bank_view_inner(&mut self, label: &str, bank: bool) -> bool {
        let Some(window) = self.window_mut(label) else {
            return false;
        };
        window.bank_view = Some(bank);
        refresh_window_snapshot(window);
        true
    }

    fn local_pos(&self, pos: Point<Pixels>) -> (f32, f32) {
        let bounds = *self.bounds.borrow();
        (pos.x.as_f32() - bounds.x, pos.y.as_f32() - bounds.y)
    }

    fn on_input_event(&mut self, event: &TextInputEvent, cx: &mut Context<Self>) {
        let Some(target) = self.input_target.clone() else {
            return;
        };
        match event {
            TextInputEvent::Changed(text) => {
                if let Some(window) = self.window_mut(&target.label) {
                    match target.field {
                        InputField::Probe => window.probe_edit = Some(text.clone()),
                        _ => window.input = text.clone(),
                    }
                }
                cx.notify();
            }
            TextInputEvent::Submitted(text) => {
                let text = text.clone();
                self.submit_text(&target, &text, cx);
                if let Some(input) = &self.input {
                    input.update(cx, |input, cx| input.set_value("", cx));
                }
                cx.notify();
            }
        }
    }

    fn submit_text(&mut self, target: &InputTarget, text: &str, cx: &mut Context<Self>) {
        if !text.is_empty() {
            match target.field {
                InputField::Terminal => {
                    if let Some(input) = self.send_terminal_input_inner(&target.label, text) {
                        cx.emit(PeriphViewEvent::Input(input));
                    }
                }
                InputField::Keyboard => {
                    if let Some(input) = self.send_keyboard_text_inner(&target.label, text) {
                        cx.emit(PeriphViewEvent::Input(input));
                    }
                }
                InputField::Telnet => {
                    if let Some(input) = self.send_telnet_inner(&target.label, text) {
                        cx.emit(PeriphViewEvent::Input(input));
                    }
                }
                InputField::Probe => {
                    if let Some(name) = self.selected_probe_name(&target.label) {
                        match self.write_probe_inner(&name, text) {
                            Ok(input) => cx.emit(PeriphViewEvent::Input(input)),
                            Err(error) => {
                                cx.emit(PeriphViewEvent::Toast(self.probe_error_message(error)));
                            }
                        }
                    }
                }
            }
        }
        if let Some(window) = self.window_mut(&target.label) {
            window.input.clear();
            if target.field == InputField::Probe {
                window.probe_edit = None;
            }
        }
    }

    fn begin_input(
        &mut self,
        label: &str,
        field: InputField,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let current = {
            let Some(w) = self.window(label) else {
                return;
            };
            match field {
                InputField::Probe => w
                    .probe_edit
                    .clone()
                    .or_else(|| {
                        w.selected_probe
                            .and_then(|index| self.probe_rows.get(index))
                            .map(|row| row.value.clone())
                    })
                    .unwrap_or_default(),
                _ => w.input.clone(),
            }
        };
        self.input_target = Some(InputTarget {
            label: label.to_string(),
            field,
        });
        let placeholder = t(self.lang, field.placeholder_key());
        if let Some(input) = &self.input {
            let handle = input.read(cx).focus_handle(cx);
            window.focus(&handle, cx);
            input.update(cx, |input, cx| {
                input.set_placeholder(placeholder, cx);
                input.set_value(&current, cx);
            });
        }
        cx.notify();
    }

    fn submit_input(&mut self, label: &str, field: InputField, cx: &mut Context<Self>) {
        let text = self
            .window(label)
            .map(|window| match field {
                InputField::Probe => window.probe_edit.clone().unwrap_or_default(),
                _ => window.input.clone(),
            })
            .unwrap_or_default();
        let target = InputTarget {
            label: label.to_string(),
            field,
        };
        self.submit_text(&target, &text, cx);
        if let Some(input) = &self.input {
            input.update(cx, |input, cx| input.set_value("", cx));
        }
        cx.notify();
    }

    fn on_key_down(&mut self, ev: &KeyDownEvent, _window: &mut Window, cx: &mut Context<Self>) {
        if ev.keystroke.key == "escape" {
            cx.stop_propagation();
            cx.emit(PeriphViewEvent::Close);
        }
    }

    fn on_root_mouse_down(
        &mut self,
        _ev: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.input_target.take().is_some() {
            if let Some(handle) = &self.focus_handle {
                window.focus(handle, cx);
            }
            cx.notify();
        }
    }

    fn on_title_mouse_down(
        &mut self,
        label: &str,
        ev: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.focus_window_inner(label);
        if let Some(w) = self.window(label) {
            let origin = w.placement;
            let pointer = self.local_pos(ev.position);
            self.drag = Some(DragState::Move {
                label: label.to_string(),
                pointer,
                origin,
            });
        }
        if let Some(handle) = &self.focus_handle {
            window.focus(handle, cx);
        }
        cx.emit(PeriphViewEvent::Focused(label.to_string()));
        cx.notify();
    }

    fn on_resize_mouse_down(
        &mut self,
        label: &str,
        ev: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.focus_window_inner(label);
        if let Some(w) = self.window(label) {
            let origin = w.placement;
            let pointer = self.local_pos(ev.position);
            self.drag = Some(DragState::Resize {
                label: label.to_string(),
                pointer,
                origin,
            });
        }
        if let Some(handle) = &self.focus_handle {
            window.focus(handle, cx);
        }
        cx.notify();
    }

    fn on_mouse_move(&mut self, ev: &MouseMoveEvent, _window: &mut Window, cx: &mut Context<Self>) {
        let Some(drag) = self.drag.clone() else {
            return;
        };
        if let DragState::ProbeRow {
            label,
            index,
            pointer,
        } = drag
        {
            let pointer_now = self.local_pos(ev.position);
            let row_h = (design().layout.row * PROBE_ROW_HEIGHT_ROWS).max(1.0);
            let delta = ((pointer_now.1 - pointer.1) / row_h).round() as isize;
            let max_index = self.probe_rows.len().saturating_sub(1) as isize;
            let target = (index as isize + delta).clamp(0, max_index) as usize;
            if target != index && self.move_probe_row_inner(index, target) {
                self.drag = Some(DragState::ProbeRow {
                    label,
                    index: target,
                    pointer: pointer_now,
                });
            }
            cx.notify();
            return;
        }
        let (label, start, origin, resize) = match drag {
            DragState::Move {
                label,
                pointer,
                origin,
            } => (label, pointer, origin, false),
            DragState::Resize {
                label,
                pointer,
                origin,
            } => (label, pointer, origin, true),
            DragState::ProbeRow { .. } => return,
        };
        let pointer = self.local_pos(ev.position);
        let dx = pointer.0 - start.0;
        let dy = pointer.1 - start.1;
        let bounds = *self.bounds.borrow();
        let max_w = if bounds.w > 0.0 {
            bounds.w
        } else {
            MAX_WINDOW_SIZE
        };
        let max_h = if bounds.h > 0.0 {
            bounds.h
        } else {
            MAX_WINDOW_SIZE
        };
        let kind = self
            .window(&label)
            .map(|window| window.kind)
            .unwrap_or(PeriphWindowKind::Terminal);
        let (min_w, min_h) = kind.min_size();
        let next = if resize {
            Placement {
                x: origin.x,
                y: origin.y,
                w: (origin.w + dx).clamp(min_w, max_w.max(min_w)),
                h: (origin.h + dy).clamp(min_h, max_h.max(min_h)),
            }
        } else {
            Placement {
                x: (origin.x + dx).clamp(0.0, (max_w - origin.w).max(0.0)),
                y: (origin.y + dy).clamp(0.0, (max_h - origin.h).max(0.0)),
                w: origin.w,
                h: origin.h,
            }
        };
        self.apply_placement(&label, next);
        cx.notify();
    }

    fn on_mouse_up(&mut self, ev: &MouseUpEvent, _window: &mut Window, cx: &mut Context<Self>) {
        if ev.button == MouseButton::Left && self.drag.take().is_some() {
            cx.notify();
        }
    }

    fn render_top_bar(&self, theme: &Theme, cx: &mut Context<Self>) -> Div {
        let tokens = &theme.tokens;
        let lang = self.lang;
        let keys = instance_keys(&self.instances);
        let mut chips = div().flex().flex_row().items_center().gap(px(space::S1));
        for (inst, key) in self.instances.iter().zip(keys.iter()) {
            let open = self.windows.iter().any(|window| &window.label == key);
            let variant = if open {
                ButtonVariant::Secondary
            } else {
                ButtonVariant::Ghost
            };
            let label = key.clone();
            let title = if inst.label.trim().is_empty() {
                t(
                    lang,
                    PeriphWindowKind::from_peripheral(inst.kind).i18n_key(),
                )
                .to_owned()
            } else {
                inst.label.clone()
            };
            let chip = widgets::button(
                theme,
                ElementId::Name(SharedString::from(format!("periph-chip-{key}"))),
                title,
                variant,
                ButtonSize::Sm,
                ControlState::new(),
                None,
            )
            .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                if this.window(&label).is_some() {
                    this.focus_window(&label, cx);
                    cx.emit(PeriphViewEvent::Focused(label.clone()));
                } else {
                    this.open_window(&label, cx);
                }
            }));
            chips = chips.child(chip);
        }
        let probe_variant = if self.probe_open {
            ButtonVariant::Primary
        } else {
            ButtonVariant::Secondary
        };
        let probe = widgets::button(
            theme,
            "periph-probe-button",
            t(lang, "periph.probe"),
            probe_variant,
            ButtonSize::Sm,
            ControlState::new(),
            None,
        )
        .on_click(cx.listener(|this, _: &ClickEvent, _window, cx| {
            this.open_probe(cx);
        }));
        let close = widgets::button(
            theme,
            "periph-close-button",
            t(lang, "view.close"),
            ButtonVariant::Ghost,
            ButtonSize::Sm,
            ControlState::new(),
            None,
        )
        .on_click(cx.listener(|_, _: &ClickEvent, _window, cx| {
            cx.emit(PeriphViewEvent::Close);
        }));
        let count = format!("{} {}", self.windows.len(), t(lang, "periph.windows"));
        div()
            .absolute()
            .top(px(space::S3))
            .left_0()
            .right_0()
            .flex()
            .flex_row()
            .justify_center()
            .child(
                skin::glass_overlay(theme)
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(space::S2))
                    .px(px(space::S3))
                    .py(px(space::S1))
                    .child(
                        div()
                            .text_size(px(theme.sizes.sm))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(tokens.ink)
                            .whitespace_nowrap()
                            .child(t(lang, "periph.title")),
                    )
                    .child(widgets::badge(theme, count))
                    .child(chips)
                    .child(probe)
                    .child(close),
            )
    }

    fn render_window(&self, window: &PeriphWindow, theme: &Theme, cx: &mut Context<Self>) -> Div {
        let tokens = &theme.tokens;
        let lang = self.lang;
        let focused = self.focused.as_deref() == Some(window.label.as_str());
        let placement = clamp_placement_to_bounds(window.placement, *self.bounds.borrow());
        let border = if focused {
            tokens.accent
        } else {
            tokens.glass_border
        };
        let label_focus = window.label.clone();
        let label_title = window.label.clone();
        let label_resize = window.label.clone();
        let label_close = window.label.clone();
        let close = widgets::button(
            theme,
            ElementId::Name(SharedString::from(format!("periph-close-{}", window.label))),
            t(lang, "view.close"),
            ButtonVariant::Ghost,
            ButtonSize::Sm,
            ControlState::new(),
            None,
        )
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
            this.close_window(&label_close, cx);
        }));
        let titlebar = div()
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .gap(px(space::S2))
            .h(px(theme.layout.panel_header))
            .px(px(space::S3))
            .bg(tokens.surface)
            .border_b_1()
            .border_color(tokens.line)
            .cursor(CursorStyle::OpenHand)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, ev: &MouseDownEvent, window, cx| {
                    this.on_title_mouse_down(&label_title, ev, window, cx);
                }),
            )
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(space::S2))
                    .min_w(px(0.))
                    .child(widgets::badge(theme, t(lang, window.kind.i18n_key())))
                    .child(
                        div()
                            .text_size(px(theme.sizes.sm))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(tokens.ink)
                            .whitespace_nowrap()
                            .truncate()
                            .child(window.title(lang)),
                    ),
            )
            .child(close);
        let grip = div()
            .id(ElementId::Name(SharedString::from(format!(
                "periph-resize-{}",
                window.label
            ))))
            .absolute()
            .bottom_0()
            .right_0()
            .size(px(space::S3))
            .cursor(CursorStyle::ResizeUpLeftDownRight)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, ev: &MouseDownEvent, window, cx| {
                    this.on_resize_mouse_down(&label_resize, ev, window, cx);
                }),
            );
        skin::glass_overlay(theme)
            .absolute()
            .left(px(placement.x))
            .top(px(placement.y))
            .w(px(placement.w))
            .h(px(placement.h))
            .flex()
            .flex_col()
            .relative()
            .overflow_hidden()
            .border_color(border)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _: &MouseDownEvent, _window, cx| {
                    this.focus_window_inner(&label_focus);
                    cx.notify();
                }),
            )
            .child(titlebar)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h(px(0.))
                    .child(self.render_body(window, theme, cx)),
            )
            .child(grip)
    }

    fn render_body(&self, window: &PeriphWindow, theme: &Theme, cx: &mut Context<Self>) -> Div {
        match window.kind {
            PeriphWindowKind::Terminal => self.render_terminal(window, theme, cx),
            PeriphWindowKind::Keyboard => self.render_keyboard(window, theme, cx),
            PeriphWindowKind::Vga => self.render_vga(window, theme, cx),
            PeriphWindowKind::GraphicCard => self.render_graphic_card(window, theme, cx),
            PeriphWindowKind::LedMatrix => self.render_led_matrix(window, theme, cx),
            PeriphWindowKind::Telnet => self.render_telnet(window, theme, cx),
            PeriphWindowKind::Midi => self.render_midi(window, theme, cx),
            PeriphWindowKind::RotEncoder => self.render_rot_encoder(window, theme, cx),
            PeriphWindowKind::StepperMotorUnipolar | PeriphWindowKind::StepperMotorBipolar => {
                self.render_stepper(window, theme, cx)
            }
            PeriphWindowKind::Probe => self.render_probe(window, theme, cx),
        }
    }

    fn render_input_bar(
        &self,
        window: &PeriphWindow,
        field: InputField,
        send_key: &'static str,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> Div {
        let tokens = &theme.tokens;
        let lang = self.lang;
        let active = self
            .input_target
            .as_ref()
            .is_some_and(|target| target.label == window.label && target.field == field);
        let field_el: gpui::AnyElement = if active && let Some(input) = &self.input {
            div()
                .flex_1()
                .min_w(px(0.))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(input.clone())
                .into_any_element()
        } else {
            let label = window.label.clone();
            div()
                .id(ElementId::Name(SharedString::from(format!(
                    "periph-input-{}-{}",
                    window.label,
                    field.placeholder_key()
                ))))
                .flex_1()
                .min_w(px(0.))
                .h(px(theme.layout.control))
                .flex()
                .flex_row()
                .items_center()
                .px(px(space::S2))
                .rounded(px(theme.radii.sm))
                .border_1()
                .border_color(tokens.line_control)
                .bg(tokens.bg)
                .text_size(px(theme.sizes.sm))
                .text_color(tokens.ink3)
                .cursor(CursorStyle::IBeam)
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _: &MouseDownEvent, window, cx| {
                        cx.stop_propagation();
                        this.begin_input(&label, field, window, cx);
                    }),
                )
                .child(t(lang, field.placeholder_key()))
                .into_any_element()
        };
        let label_send = window.label.clone();
        let send = widgets::button(
            theme,
            ElementId::Name(SharedString::from(format!(
                "periph-send-{}-{}",
                window.label,
                field.placeholder_key()
            ))),
            t(lang, send_key),
            ButtonVariant::Primary,
            ButtonSize::Sm,
            ControlState::new(),
            None,
        )
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
            this.submit_input(&label_send, field, cx);
        }));
        div()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(space::S2))
            .px(px(space::S2))
            .py(px(space::S1))
            .border_t_1()
            .border_color(tokens.line)
            .bg(tokens.surface)
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(field_el)
            .child(send)
    }

    fn render_terminal(&self, window: &PeriphWindow, theme: &Theme, cx: &mut Context<Self>) -> Div {
        let tokens = &theme.tokens;
        let lang = self.lang;
        let snapshot = match &window.snapshot {
            Some(PeripheralState::Terminal(snapshot)) => Some(snapshot.clone()),
            _ => None,
        };
        let text = snapshot
            .as_ref()
            .map(|snapshot| snapshot.text.clone())
            .unwrap_or_default();
        let screen = snapshot.as_ref().is_some_and(|snapshot| snapshot.screen);
        let cursor_col = snapshot
            .as_ref()
            .map(|snapshot| snapshot.cursor_col)
            .unwrap_or(0);
        let size_label = format!(
            "{}x{}",
            snapshot
                .as_ref()
                .map(|snapshot| snapshot.width)
                .unwrap_or(0),
            snapshot
                .as_ref()
                .map(|snapshot| snapshot.height)
                .unwrap_or(0)
        );
        let label_clear = window.label.clone();
        let clear = widgets::button(
            theme,
            ElementId::Name(SharedString::from(format!(
                "periph-term-clear-{}",
                window.label
            ))),
            t(lang, "periph.clear"),
            ButtonVariant::Ghost,
            ButtonSize::Sm,
            ControlState::new(),
            None,
        )
        .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
            if let Some(w) = this.window_mut(&label_clear) {
                if let Some(PeripheralHandle::Terminal(handle)) = &w.handle {
                    handle.clear();
                }
                refresh_window_snapshot(w);
            }
            cx.notify();
        }));
        let copy_text = text.clone();
        let copy = widgets::button(
            theme,
            ElementId::Name(SharedString::from(format!(
                "periph-term-copy-{}",
                window.label
            ))),
            t(lang, "view.copy"),
            ButtonVariant::Ghost,
            ButtonSize::Sm,
            ControlState::new(),
            None,
        )
        .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
            cx.write_to_clipboard(gpui::ClipboardItem::new_string(copy_text.clone()));
            cx.emit(PeriphViewEvent::Toast(
                t(this.lang, "periph.terminal_copied").to_owned(),
            ));
        }));
        let toolbar = div()
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .gap(px(space::S2))
            .px(px(space::S2))
            .py(px(space::S1))
            .border_b_1()
            .border_color(tokens.line)
            .child(widgets::badge(theme, size_label))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(space::S1))
                    .child(clear)
                    .child(copy),
            );
        let mut console = div()
            .id(ElementId::Name(SharedString::from(format!(
                "periph-term-console-{}",
                window.label
            ))))
            .flex()
            .flex_col()
            .flex_1()
            .min_h(px(0.))
            .overflow_y_scroll()
            .p(px(space::S2))
            .bg(tokens.bg)
            .font_family(theme.fonts.mono.clone())
            .text_size(px(theme.sizes.sm))
            .text_color(tokens.ink)
            .line_height(px(theme.sizes.sm * TERMINAL_LINE_HEIGHT));
        if text.is_empty() {
            console = console.child(
                div()
                    .text_color(tokens.ink3)
                    .child(t(lang, "periph.terminal_empty")),
            );
        } else {
            let lines: Vec<&str> = text.split('\n').collect();
            let start = lines.len().saturating_sub(TERMINAL_MAX_LINES);
            for line in &lines[start..] {
                console = console.child(div().whitespace_nowrap().child((*line).to_owned()));
            }
            if screen && cursor_col > 0 {
                console = console.child(
                    div()
                        .whitespace_nowrap()
                        .text_color(tokens.accent)
                        .child("\u{258c}"),
                );
            }
        }
        let input_bar =
            self.render_input_bar(window, InputField::Terminal, "periph.send", theme, cx);
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h(px(0.))
            .child(toolbar)
            .child(console)
            .child(input_bar)
    }

    fn render_keyboard(&self, window: &PeriphWindow, theme: &Theme, cx: &mut Context<Self>) -> Div {
        let tokens = &theme.tokens;
        let lang = self.lang;
        let snapshot = match &window.snapshot {
            Some(PeripheralState::Keyboard(snapshot)) => Some(snapshot.clone()),
            _ => None,
        };
        let queue_len = snapshot.as_ref().map(|s| s.queue.len()).unwrap_or(0);
        let next = snapshot.as_ref().and_then(|s| s.data).unwrap_or(0);
        let next_text = if next == 0 {
            t(lang, "periph.keyboard_empty").to_owned()
        } else {
            format!(
                "{} (U+{:04X})",
                char::from_u32(u32::from(next)).unwrap_or('\u{fffd}'),
                next
            )
        };
        let info = div()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(space::S3))
            .px(px(space::S3))
            .py(px(space::S2))
            .border_b_1()
            .border_color(tokens.line)
            .child(widgets::badge(
                theme,
                format!("{}: {}", t(lang, "periph.keyboard_queue"), queue_len),
            ))
            .child(
                div()
                    .text_size(px(theme.sizes.xs))
                    .text_color(tokens.ink3)
                    .child(format!(
                        "{}: {}",
                        t(lang, "periph.keyboard_next"),
                        next_text
                    )),
            );
        let key_w = theme.layout.control * KEY_WIDTH_CONTROLS;
        let mut grid = div()
            .id(ElementId::Name(SharedString::from(format!(
                "periph-keyboard-grid-{}",
                window.label
            ))))
            .flex()
            .flex_col()
            .gap(px(space::S1))
            .p(px(space::S3))
            .flex_1()
            .min_h(px(0.))
            .overflow_y_scroll();
        for row in keyboard_matrix() {
            let mut row_el = div().flex().flex_row().items_center().gap(px(space::S1));
            for key in *row {
                let label = window.label.clone();
                let code = key.code;
                let width = if key.wide {
                    key_w * KEY_WIDE_FACTOR
                } else {
                    key_w
                };
                let button = widgets::button(
                    theme,
                    ElementId::Name(SharedString::from(format!(
                        "periph-key-{}-{}",
                        window.label, code
                    ))),
                    key.label,
                    ButtonVariant::Secondary,
                    ButtonSize::Sm,
                    ControlState::new(),
                    None,
                )
                .w(px(width))
                .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                    if let Some(input) = this.press_key_inner(&label, code) {
                        cx.emit(PeriphViewEvent::Input(input));
                    }
                    cx.notify();
                }));
                row_el = row_el.child(button);
            }
            grid = grid.child(row_el);
        }
        let input_bar =
            self.render_input_bar(window, InputField::Keyboard, "periph.send", theme, cx);
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h(px(0.))
            .child(info)
            .child(grid)
            .child(input_bar)
    }

    fn render_vga(&self, window: &PeriphWindow, theme: &Theme, _cx: &mut Context<Self>) -> Div {
        let tokens = &theme.tokens;
        let lang = self.lang;
        let snapshot = match &window.snapshot {
            Some(PeripheralState::Vga(snapshot)) => Some(snapshot.clone()),
            _ => None,
        };
        let Some(snapshot) = snapshot else {
            return div().flex_1().child(widgets::empty_state(
                theme,
                t(lang, "periph.vga_no_signal"),
                None,
            ));
        };
        let meta = div()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(space::S2))
            .px(px(space::S3))
            .py(px(space::S1))
            .border_b_1()
            .border_color(tokens.line)
            .child(widgets::badge(
                theme,
                snapshot
                    .mode
                    .clone()
                    .unwrap_or_else(|| t(lang, "periph.vga_no_signal").to_owned()),
            ))
            .child(
                div()
                    .font_family(theme.fonts.mono.clone())
                    .text_size(px(theme.sizes.xs))
                    .text_color(tokens.ink3)
                    .child(format!("{}x{}", snapshot.width, snapshot.height)),
            );
        let body = if snapshot.width == 0 || snapshot.height == 0 || snapshot.rgba.is_empty() {
            div().flex_1().child(widgets::empty_state(
                theme,
                t(lang, "periph.vga_no_signal"),
                None,
            ))
        } else {
            framebuffer_view(
                theme,
                snapshot.width,
                snapshot.height,
                snapshot.rgba.clone(),
            )
        };
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h(px(0.))
            .child(meta)
            .child(body)
    }

    fn render_graphic_card(
        &self,
        window: &PeriphWindow,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> Div {
        let tokens = &theme.tokens;
        let lang = self.lang;
        let snapshot = match &window.snapshot {
            Some(PeripheralState::GraphicCard(snapshot)) => Some(snapshot.clone()),
            _ => None,
        };
        let Some(snapshot) = snapshot else {
            return div().flex_1().child(widgets::empty_state(
                theme,
                t(lang, "periph.graphic_empty"),
                None,
            ));
        };
        let label0 = window.label.clone();
        let label1 = window.label.clone();
        let bank0 = widgets::button(
            theme,
            ElementId::Name(SharedString::from(format!(
                "periph-gc-bank0-{}",
                window.label
            ))),
            t(lang, "periph.graphic_bank_0"),
            if snapshot.bank {
                ButtonVariant::Secondary
            } else {
                ButtonVariant::Primary
            },
            ButtonSize::Sm,
            ControlState::new(),
            None,
        )
        .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
            if this.set_bank_view_inner(&label0, false) {
                cx.notify();
            }
        }));
        let bank1 = widgets::button(
            theme,
            ElementId::Name(SharedString::from(format!(
                "periph-gc-bank1-{}",
                window.label
            ))),
            t(lang, "periph.graphic_bank_1"),
            if snapshot.bank {
                ButtonVariant::Primary
            } else {
                ButtonVariant::Secondary
            },
            ButtonSize::Sm,
            ControlState::new(),
            None,
        )
        .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
            if this.set_bank_view_inner(&label1, true) {
                cx.notify();
            }
        }));
        let meta = div()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(space::S2))
            .px(px(space::S3))
            .py(px(space::S1))
            .border_b_1()
            .border_color(tokens.line)
            .child(widgets::badge(
                theme,
                format!("{}x{}", snapshot.width, snapshot.height),
            ))
            .child(widgets::badge(
                theme,
                format!("{}: {}", t(lang, "periph.graphic_bits"), snapshot.bits),
            ))
            .child(bank0)
            .child(bank1)
            .child(
                div()
                    .font_family(theme.fonts.mono.clone())
                    .text_size(px(theme.sizes.xs))
                    .text_color(tokens.ink3)
                    .child(format!(
                        "{}: {}",
                        t(lang, "periph.graphic_updates"),
                        snapshot.update_count
                    )),
            );
        let body = if snapshot.width == 0 || snapshot.height == 0 || snapshot.rgba.is_empty() {
            div().flex_1().child(widgets::empty_state(
                theme,
                t(lang, "periph.graphic_empty"),
                None,
            ))
        } else {
            framebuffer_view(
                theme,
                snapshot.width,
                snapshot.height,
                snapshot.rgba.clone(),
            )
        };
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h(px(0.))
            .child(meta)
            .child(body)
    }

    fn render_led_matrix(
        &self,
        window: &PeriphWindow,
        theme: &Theme,
        _cx: &mut Context<Self>,
    ) -> Div {
        let tokens = &theme.tokens;
        let lang = self.lang;
        let snapshot = match &window.snapshot {
            Some(PeripheralState::LedMatrix(snapshot)) => Some(snapshot.clone()),
            _ => None,
        };
        let Some(snapshot) = snapshot else {
            return div()
                .flex_1()
                .child(widgets::empty_state(theme, t(lang, "view.empty"), None));
        };
        let meta = div()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(space::S2))
            .px(px(space::S3))
            .py(px(space::S1))
            .border_b_1()
            .border_color(tokens.line)
            .child(widgets::badge(
                theme,
                format!("{}x{}", snapshot.width, snapshot.height),
            ))
            .child(widgets::badge(
                theme,
                format!(
                    "{}: {}",
                    t(lang, "periph.led_persist"),
                    if snapshot.persist {
                        t(lang, "periph.led_persist_on")
                    } else {
                        t(lang, "periph.led_persist_off")
                    }
                ),
            ))
            .child(widgets::badge(
                theme,
                format!(
                    "{}: #{:02X}{:02X}{:02X}",
                    t(lang, "periph.led_color"),
                    snapshot.color.r,
                    snapshot.color.g,
                    snapshot.color.b
                ),
            ));
        let width = snapshot.width;
        let height = snapshot.height;
        let lit = Arc::new(snapshot.lit.clone());
        let color = snapshot.color;
        let off = tokens.line;
        let bg = tokens.bg;
        let canvas_el = canvas(
            move |_bounds, _window, _cx| {},
            move |bounds, _data, window, _cx| {
                paint_led_matrix(bounds, width, height, &lit, color, off, window);
            },
        )
        .size_full();
        let body = div()
            .flex_1()
            .min_h(px(0.))
            .p(px(space::S3))
            .bg(bg)
            .child(canvas_el);
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h(px(0.))
            .child(meta)
            .child(body)
    }

    fn render_telnet(&self, window: &PeriphWindow, theme: &Theme, cx: &mut Context<Self>) -> Div {
        let tokens = &theme.tokens;
        let lang = self.lang;
        let snapshot = match &window.snapshot {
            Some(PeripheralState::Telnet(snapshot)) => Some(snapshot.clone()),
            _ => None,
        };
        let (port, alive, connected, escape, log) = match snapshot {
            Some(snapshot) => (
                snapshot.port,
                snapshot.alive,
                snapshot.connected,
                snapshot.telnet_escape,
                snapshot.log,
            ),
            None => (0, false, false, false, Vec::new()),
        };
        let status = if alive {
            widgets::status_badge(theme, t(lang, "periph.telnet_listening"), Tone::Ok)
        } else {
            widgets::status_badge(theme, t(lang, "periph.telnet_stopped"), Tone::Err)
        };
        let connection = if connected {
            widgets::status_badge(theme, t(lang, "periph.telnet_connected"), Tone::Info)
        } else {
            widgets::badge(theme, t(lang, "periph.telnet_no_client"))
        };
        let label_clear = window.label.clone();
        let clear = widgets::button(
            theme,
            ElementId::Name(SharedString::from(format!(
                "periph-telnet-clear-{}",
                window.label
            ))),
            t(lang, "periph.telnet_clear"),
            ButtonVariant::Ghost,
            ButtonSize::Sm,
            ControlState::new(),
            None,
        )
        .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
            if let Some(w) = this.window_mut(&label_clear) {
                if let Some(PeripheralHandle::Telnet(server)) = &w.handle {
                    server.clear_log();
                }
                refresh_window_snapshot(w);
            }
            cx.notify();
        }));
        let meta = div()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(space::S2))
            .px(px(space::S3))
            .py(px(space::S1))
            .border_b_1()
            .border_color(tokens.line)
            .child(widgets::badge(
                theme,
                format!("{}: {}", t(lang, "periph.telnet_port"), port),
            ))
            .child(status)
            .child(connection)
            .when(escape, |el| {
                el.child(widgets::badge(theme, t(lang, "periph.telnet_escape")))
            })
            .child(div().flex_1())
            .child(clear);
        let mut log_el = div()
            .id(ElementId::Name(SharedString::from(format!(
                "periph-telnet-log-{}",
                window.label
            ))))
            .flex()
            .flex_col()
            .flex_1()
            .min_h(px(0.))
            .overflow_y_scroll()
            .p(px(space::S2))
            .bg(tokens.bg)
            .font_family(theme.fonts.mono.clone())
            .text_size(px(theme.sizes.xs))
            .text_color(tokens.ink);
        if log.is_empty() {
            log_el = log_el.child(
                div()
                    .text_color(tokens.ink3)
                    .child(t(lang, "periph.telnet_log_empty")),
            );
        } else {
            for entry in &log {
                let (arrow, color) = match entry.direction {
                    TelnetDirection::Sent => ("\u{2192}", tokens.accent),
                    TelnetDirection::Received => ("\u{2190}", tokens.ok),
                };
                log_el = log_el.child(
                    div()
                        .flex()
                        .flex_row()
                        .gap(px(space::S1))
                        .whitespace_nowrap()
                        .child(div().text_color(color).child(arrow))
                        .child(div().child(format_telnet_entry(entry))),
                );
            }
        }
        let input_bar = self.render_input_bar(window, InputField::Telnet, "periph.send", theme, cx);
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h(px(0.))
            .child(meta)
            .child(log_el)
            .child(input_bar)
    }

    fn render_midi(&self, window: &PeriphWindow, theme: &Theme, cx: &mut Context<Self>) -> Div {
        let tokens = &theme.tokens;
        let lang = self.lang;
        let snapshot = match &window.snapshot {
            Some(PeripheralState::Midi(snapshot)) => Some(snapshot.clone()),
            _ => None,
        };
        let (available, channel, instrument, events, backend, device) = match snapshot {
            Some(snapshot) => (
                snapshot.available,
                snapshot.channel,
                snapshot.instrument,
                snapshot.events,
                snapshot.backend,
                snapshot.device,
            ),
            None => (false, 0, String::new(), Vec::new(), String::new(), None),
        };
        let status = if available {
            widgets::status_badge(theme, t(lang, "periph.midi_available"), Tone::Ok)
        } else {
            widgets::status_badge(theme, t(lang, "periph.midi_unavailable"), Tone::Warn)
        };
        let label_clear = window.label.clone();
        let clear = widgets::button(
            theme,
            ElementId::Name(SharedString::from(format!(
                "periph-midi-clear-{}",
                window.label
            ))),
            t(lang, "periph.midi_clear"),
            ButtonVariant::Ghost,
            ButtonSize::Sm,
            ControlState::new(),
            None,
        )
        .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
            if let Some(w) = this.window_mut(&label_clear) {
                if let Some(PeripheralHandle::Midi(handle)) = &w.handle {
                    handle.clear();
                }
                refresh_window_snapshot(w);
            }
            cx.notify();
        }));
        let meta = div()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(space::S2))
            .px(px(space::S3))
            .py(px(space::S1))
            .border_b_1()
            .border_color(tokens.line)
            .child(status)
            .when(!backend.is_empty(), |el| {
                el.child(widgets::badge(
                    theme,
                    format!("{}: {}", t(lang, "periph.midi_backend"), backend),
                ))
            })
            .when_some(device.clone(), |el, dev| {
                el.child(widgets::badge(
                    theme,
                    format!("{}: {}", t(lang, "periph.midi_device"), dev),
                ))
            })
            .child(widgets::badge(
                theme,
                format!("{}: {}", t(lang, "periph.midi_channel"), channel),
            ))
            .when(!instrument.is_empty(), |el| {
                el.child(widgets::badge(
                    theme,
                    format!("{}: {}", t(lang, "periph.midi_instrument"), instrument),
                ))
            })
            .child(div().flex_1())
            .child(clear);
        let mut list = div()
            .id(ElementId::Name(SharedString::from(format!(
                "periph-midi-log-{}",
                window.label
            ))))
            .flex()
            .flex_col()
            .flex_1()
            .min_h(px(0.))
            .overflow_y_scroll()
            .p(px(space::S2))
            .bg(tokens.bg)
            .font_family(theme.fonts.mono.clone())
            .text_size(px(theme.sizes.xs))
            .text_color(tokens.ink);
        if events.is_empty() {
            list = list.child(
                div()
                    .text_color(tokens.ink3)
                    .child(t(lang, "periph.midi_empty")),
            );
            if !available {
                list = list.child(
                    div()
                        .text_color(tokens.ink3)
                        .child(t(lang, "periph.midi_fallback")),
                );
            }
        } else {
            for event in &events {
                list = list.child(
                    div()
                        .whitespace_nowrap()
                        .child(format_midi_event(lang, event)),
                );
            }
        }
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h(px(0.))
            .child(meta)
            .child(list)
    }

    fn render_rot_encoder(
        &self,
        window: &PeriphWindow,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> Div {
        let tokens = &theme.tokens;
        let lang = self.lang;
        let snapshot = match &window.snapshot {
            Some(PeripheralState::RotEncoder(snapshot)) => Some(snapshot.clone()),
            _ => None,
        };
        let (state, outputs, button, angle) = match snapshot {
            Some(snapshot) => (
                snapshot.state,
                snapshot.outputs,
                snapshot.button,
                snapshot.angle_degrees,
            ),
            None => (0, (false, false), false, 0.0),
        };
        let knob = knob_view(
            theme,
            angle,
            tokens.accent,
            tokens.raised,
            tokens.line_control,
        );
        let info = div()
            .flex()
            .flex_col()
            .gap(px(space::S1))
            .child(
                div()
                    .text_size(px(theme.sizes.xs))
                    .text_color(tokens.ink3)
                    .child(format!("{}: {}", t(lang, "periph.rot_state"), state)),
            )
            .child(
                div()
                    .text_size(px(theme.sizes.xs))
                    .text_color(tokens.ink3)
                    .child(format!(
                        "{}: {:.1}\u{00b0}",
                        t(lang, "periph.rot_angle"),
                        angle
                    )),
            )
            .child(
                div()
                    .text_size(px(theme.sizes.xs))
                    .text_color(tokens.ink3)
                    .child(format!(
                        "{}: A={} B={}",
                        t(lang, "periph.rot_outputs"),
                        u8::from(outputs.0),
                        u8::from(outputs.1)
                    )),
            )
            .child(
                div()
                    .text_size(px(theme.sizes.xs))
                    .text_color(tokens.ink3)
                    .child(format!(
                        "{}: {}",
                        t(lang, "periph.rot_button"),
                        if button {
                            t(lang, "periph.rot_pressed")
                        } else {
                            t(lang, "periph.rot_released")
                        }
                    )),
            );
        let label_left = window.label.clone();
        let label_right = window.label.clone();
        let label_press = window.label.clone();
        let left = widgets::button(
            theme,
            ElementId::Name(SharedString::from(format!(
                "periph-rot-left-{}",
                window.label
            ))),
            t(lang, "periph.rot_left"),
            ButtonVariant::Secondary,
            ButtonSize::Sm,
            ControlState::new(),
            None,
        )
        .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
            if let Some(input) = this.rotate_encoder_inner(&label_left, -1) {
                cx.emit(PeriphViewEvent::Input(input));
            }
            cx.notify();
        }));
        let right = widgets::button(
            theme,
            ElementId::Name(SharedString::from(format!(
                "periph-rot-right-{}",
                window.label
            ))),
            t(lang, "periph.rot_right"),
            ButtonVariant::Secondary,
            ButtonSize::Sm,
            ControlState::new(),
            None,
        )
        .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
            if let Some(input) = this.rotate_encoder_inner(&label_right, 1) {
                cx.emit(PeriphViewEvent::Input(input));
            }
            cx.notify();
        }));
        let press = widgets::button(
            theme,
            ElementId::Name(SharedString::from(format!(
                "periph-rot-press-{}",
                window.label
            ))),
            if button {
                t(lang, "periph.rot_release")
            } else {
                t(lang, "periph.rot_press")
            },
            ButtonVariant::Primary,
            ButtonSize::Sm,
            ControlState::new(),
            None,
        )
        .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
            let pressed = !this
                .window(&label_press)
                .and_then(|window| window.snapshot.as_ref())
                .map(|snapshot| matches!(snapshot, PeripheralState::RotEncoder(s) if s.button))
                .unwrap_or(false);
            if let Some(input) = this.press_encoder_button_inner(&label_press, pressed) {
                cx.emit(PeriphViewEvent::Input(input));
            }
            cx.notify();
        }));
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h(px(0.))
            .p(px(space::S3))
            .gap(px(space::S3))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(space::S4))
                    .child(knob)
                    .child(info),
            )
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(space::S2))
                    .child(left)
                    .child(right)
                    .child(press),
            )
    }

    fn render_stepper(&self, window: &PeriphWindow, theme: &Theme, _cx: &mut Context<Self>) -> Div {
        let tokens = &theme.tokens;
        let lang = self.lang;
        let snapshot = match &window.snapshot {
            Some(PeripheralState::StepperMotorUnipolar(snapshot))
            | Some(PeripheralState::StepperMotorBipolar(snapshot)) => Some(snapshot.clone()),
            _ => None,
        };
        let Some(snapshot) = snapshot else {
            return div()
                .flex_1()
                .child(widgets::empty_state(theme, t(lang, "view.empty"), None));
        };
        let knob = knob_view(
            theme,
            snapshot.angle_degrees,
            tokens.accent,
            tokens.raised,
            tokens.line_control,
        );
        let info = div()
            .flex()
            .flex_col()
            .gap(px(space::S1))
            .child(
                div()
                    .text_size(px(theme.sizes.xs))
                    .text_color(tokens.ink3)
                    .child(format!(
                        "{}: {}",
                        t(lang, "periph.stepper_pos"),
                        snapshot.pos
                    )),
            )
            .child(
                div()
                    .text_size(px(theme.sizes.xs))
                    .text_color(tokens.ink3)
                    .child(format!(
                        "{}: {:.1}\u{00b0}",
                        t(lang, "periph.stepper_angle"),
                        snapshot.angle_degrees
                    )),
            )
            .child(
                div()
                    .text_size(px(theme.sizes.xs))
                    .text_color(tokens.ink3)
                    .child(format!(
                        "{}: S0={} S1={}",
                        t(lang, "periph.stepper_limits"),
                        u8::from(snapshot.outputs.0),
                        u8::from(snapshot.outputs.1)
                    )),
            )
            .child(
                div()
                    .text_size(px(theme.sizes.xs))
                    .text_color(tokens.ink3)
                    .child(format!(
                        "{}: {}",
                        t(lang, "periph.stepper_coils"),
                        format_coils(&snapshot)
                    )),
            );
        let status = if snapshot.error {
            widgets::status_badge(theme, t(lang, "periph.stepper_error"), Tone::Err)
        } else {
            widgets::status_badge(theme, t(lang, "periph.stepper_ok"), Tone::Ok)
        };
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h(px(0.))
            .p(px(space::S3))
            .gap(px(space::S3))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(space::S4))
                    .child(knob)
                    .child(info),
            )
            .child(status)
    }

    fn render_probe(&self, window: &PeriphWindow, theme: &Theme, cx: &mut Context<Self>) -> Div {
        let tokens = &theme.tokens;
        let lang = self.lang;
        let value_w = theme.layout.left_panel * PROBE_VALUE_WIDTH_SCALE;
        let bits_w = theme.layout.row * PROBE_BITS_WIDTH_ROWS;
        let header = div()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(space::S2))
            .h(px(theme.layout.row))
            .px(px(space::S3))
            .bg(tokens.surface)
            .border_b_1()
            .border_color(tokens.line)
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.))
                    .text_size(px(theme.sizes.xs))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(tokens.ink2)
                    .child(t(lang, "periph.probe_name")),
            )
            .child(
                div()
                    .w(px(value_w))
                    .text_size(px(theme.sizes.xs))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(tokens.ink2)
                    .child(t(lang, "periph.probe_value")),
            )
            .child(
                div()
                    .w(px(bits_w))
                    .text_size(px(theme.sizes.xs))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(tokens.ink2)
                    .child(t(lang, "periph.probe_bits")),
            )
            .child(
                div()
                    .w(px(theme.layout.control
                        * PROBE_MOVE_BUTTON_CONTROL_SCALE
                        * 2.0
                        + space::S0))
                    .flex_shrink_0(),
            );
        let mut list = div()
            .id(ElementId::Name(SharedString::from(format!(
                "periph-probe-list-{}",
                window.label
            ))))
            .flex()
            .flex_col()
            .flex_1()
            .min_h(px(0.))
            .overflow_y_scroll();
        if self.probe_rows.is_empty() {
            list = list.child(widgets::empty_state(
                theme,
                t(lang, "periph.probe_empty"),
                None,
            ));
        } else {
            let move_w = theme.layout.control * PROBE_MOVE_BUTTON_CONTROL_SCALE;
            let row_count = self.probe_rows.len();
            for (index, row) in self.probe_rows.iter().enumerate() {
                let selected = window.selected_probe == Some(index);
                let label = window.label.clone();
                let label_drag = window.label.clone();
                let row_id = format!("periph-probe-row-{}-{}", window.label, index);
                let up = widgets::button(
                    theme,
                    ElementId::Name(SharedString::from(format!("{row_id}-up"))),
                    "\u{2191}",
                    ButtonVariant::Ghost,
                    ButtonSize::Sm,
                    ControlState::new().with_disabled(index == 0),
                    None,
                )
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation());
                let up = if index == 0 {
                    up
                } else {
                    up.on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                        cx.stop_propagation();
                        this.move_probe_row_up(index, cx);
                    }))
                };
                let down = widgets::button(
                    theme,
                    ElementId::Name(SharedString::from(format!("{row_id}-down"))),
                    "\u{2193}",
                    ButtonVariant::Ghost,
                    ButtonSize::Sm,
                    ControlState::new().with_disabled(index + 1 >= row_count),
                    None,
                )
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation());
                let down = if index + 1 >= row_count {
                    down
                } else {
                    down.on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                        cx.stop_propagation();
                        this.move_probe_row_down(index, cx);
                    }))
                };
                let row_el = widgets::list_row(
                    theme,
                    ElementId::Name(SharedString::from(row_id)),
                    ControlState::new().with_selected(selected),
                    None,
                )
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, ev: &MouseDownEvent, window, cx| {
                        cx.stop_propagation();
                        this.focus_window_inner(&label_drag);
                        if let Some(handle) = &this.focus_handle {
                            window.focus(handle, cx);
                        }
                        let pointer = this.local_pos(ev.position);
                        this.drag = Some(DragState::ProbeRow {
                            label: label_drag.clone(),
                            index,
                            pointer,
                        });
                        cx.notify();
                    }),
                )
                .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                    if this.select_probe_row_inner(&label, index) {
                        cx.notify();
                    }
                }))
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.))
                        .font_family(theme.fonts.mono.clone())
                        .text_size(px(theme.sizes.xs))
                        .truncate()
                        .child(row.name.clone()),
                )
                .child(
                    div()
                        .w(px(value_w))
                        .font_family(theme.fonts.mono.clone())
                        .text_size(px(theme.sizes.xs))
                        .text_color(if row.high_z { tokens.warn } else { tokens.ink })
                        .truncate()
                        .child(row.value.clone()),
                )
                .child(
                    div()
                        .w(px(bits_w))
                        .text_size(px(theme.sizes.xs))
                        .text_color(tokens.ink3)
                        .child(row.bits.to_string()),
                )
                .child(
                    div()
                        .w(px(move_w))
                        .flex()
                        .flex_row()
                        .gap(px(space::S0))
                        .child(up)
                        .child(down),
                );
                list = list.child(row_el);
            }
        }
        let input_bar = self.render_input_bar(window, InputField::Probe, "view.apply", theme, cx);
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h(px(0.))
            .child(header)
            .child(list)
            .child(input_bar)
    }
}

impl Render for PeriphView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = Theme::of(cx).clone();
        self.refresh_inner();
        let bounds = self.bounds.clone();
        let probe = canvas(
            move |b: Bounds<Pixels>, _window, _cx| {
                *bounds.borrow_mut() = RootBounds {
                    x: b.origin.x.as_f32(),
                    y: b.origin.y.as_f32(),
                    w: b.size.width.as_f32(),
                    h: b.size.height.as_f32(),
                };
            },
            |_bounds, _data, _window, _cx| {},
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full();
        let mut root = div()
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .child(probe)
            .on_mouse_down(MouseButton::Left, cx.listener(Self::on_root_mouse_down))
            .on_mouse_move(cx.listener(Self::on_mouse_move))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::on_mouse_up))
            .on_mouse_up_out(MouseButton::Left, cx.listener(Self::on_mouse_up));
        if let Some(handle) = &self.focus_handle {
            root = root
                .track_focus(handle)
                .on_key_down(cx.listener(Self::on_key_down));
        }
        root = root.child(self.render_top_bar(&theme, cx));
        if self.windows.is_empty() {
            root = root.child(
                div()
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full()
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .child(widgets::empty_state(
                        &theme,
                        t(self.lang, "periph.empty"),
                        Some(t(self.lang, "periph.empty_hint")),
                    )),
            );
        } else {
            let mut order: Vec<(u64, String)> = self
                .windows
                .iter()
                .map(|window| (window.z, window.label.clone()))
                .collect();
            order.sort_by_key(|(z, _)| *z);
            for (_, label) in order {
                if let Some(window) = self.window(&label) {
                    root = root.child(self.render_window(window, &theme, cx));
                }
            }
        }
        root
    }
}

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

/// Java `OrderMerger`: returns the permutation that moves the names listed in
/// `order` to the front in that order, keeping all other names in place.
fn merge_order(order: &[String], names: &[String]) -> Vec<usize> {
    let mut list: Vec<usize> = (0..names.len()).collect();
    if order.is_empty() {
        return list;
    }
    let mut n = 0usize;
    for wanted in order {
        let mut found = None;
        for (i, &row_index) in list.iter().enumerate().skip(n) {
            if &names[row_index] == wanted {
                found = Some(i);
                break;
            }
        }
        if let Some(found) = found {
            let row_index = list.remove(found);
            list.insert(n, row_index);
            n += 1;
        }
    }
    list
}

fn order_probe_rows(rows: &mut Vec<ProbeRow>, order: &[String]) {
    if order.is_empty() || rows.is_empty() {
        return;
    }
    let names: Vec<String> = rows.iter().map(|row| row.name.clone()).collect();
    let perm = merge_order(order, &names);
    let old = std::mem::take(rows);
    let mut slots: Vec<Option<ProbeRow>> = old.into_iter().map(Some).collect();
    for index in perm {
        if let Some(row) = slots[index].take() {
            rows.push(row);
        }
    }
}

fn json_number(value: f32) -> String {
    if value.is_finite() {
        format!("{value}")
    } else {
        "0".to_string()
    }
}

fn json_string(value: &str) -> String {
    let mut out = String::with_capacity(value.len() + 2);
    out.push('"');
    for ch in value.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

#[derive(Clone, Debug, PartialEq)]
enum JsonValue {
    Null,
    Bool(bool),
    Number(f64),
    String(String),
    Array(Vec<JsonValue>),
    Object(Vec<(String, JsonValue)>),
}

impl JsonValue {
    fn get(&self, key: &str) -> Option<&JsonValue> {
        match self {
            JsonValue::Object(entries) => entries.iter().find(|(k, _)| k == key).map(|(_, v)| v),
            _ => None,
        }
    }

    fn as_str(&self) -> Option<&str> {
        match self {
            JsonValue::String(s) => Some(s),
            _ => None,
        }
    }

    fn as_f64(&self) -> Option<f64> {
        match self {
            JsonValue::Number(n) => Some(*n),
            _ => None,
        }
    }
}

struct JsonParser<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> JsonParser<'a> {
    fn new(text: &'a str) -> Self {
        Self {
            bytes: text.as_bytes(),
            pos: 0,
        }
    }

    fn skip_ws(&mut self) {
        while let Some(&b) = self.bytes.get(self.pos) {
            if matches!(b, b' ' | b'\t' | b'\n' | b'\r') {
                self.pos += 1;
            } else {
                break;
            }
        }
    }

    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.pos).copied()
    }

    fn parse_value(&mut self) -> Option<JsonValue> {
        self.skip_ws();
        match self.peek()? {
            b'{' => self.parse_object(),
            b'[' => self.parse_array(),
            b'"' => self.parse_string().map(JsonValue::String),
            b't' => self.expect_literal("true").map(|_| JsonValue::Bool(true)),
            b'f' => self.expect_literal("false").map(|_| JsonValue::Bool(false)),
            b'n' => self.expect_literal("null").map(|_| JsonValue::Null),
            _ => self.parse_number(),
        }
    }

    fn expect_literal(&mut self, literal: &str) -> Option<()> {
        let end = self.pos + literal.len();
        if self.bytes.get(self.pos..end)? == literal.as_bytes() {
            self.pos = end;
            Some(())
        } else {
            None
        }
    }

    fn parse_object(&mut self) -> Option<JsonValue> {
        self.pos += 1;
        let mut entries = Vec::new();
        self.skip_ws();
        if self.peek() == Some(b'}') {
            self.pos += 1;
            return Some(JsonValue::Object(entries));
        }
        loop {
            self.skip_ws();
            if self.peek() != Some(b'"') {
                return None;
            }
            let key = self.parse_string()?;
            self.skip_ws();
            if self.peek() != Some(b':') {
                return None;
            }
            self.pos += 1;
            let value = self.parse_value()?;
            entries.push((key, value));
            self.skip_ws();
            match self.peek()? {
                b',' => self.pos += 1,
                b'}' => {
                    self.pos += 1;
                    return Some(JsonValue::Object(entries));
                }
                _ => return None,
            }
        }
    }

    fn parse_array(&mut self) -> Option<JsonValue> {
        self.pos += 1;
        let mut items = Vec::new();
        self.skip_ws();
        if self.peek() == Some(b']') {
            self.pos += 1;
            return Some(JsonValue::Array(items));
        }
        loop {
            let value = self.parse_value()?;
            items.push(value);
            self.skip_ws();
            match self.peek()? {
                b',' => self.pos += 1,
                b']' => {
                    self.pos += 1;
                    return Some(JsonValue::Array(items));
                }
                _ => return None,
            }
        }
    }

    fn parse_string(&mut self) -> Option<String> {
        if self.peek() != Some(b'"') {
            return None;
        }
        self.pos += 1;
        let mut out = String::new();
        loop {
            let b = self.peek()?;
            self.pos += 1;
            match b {
                b'"' => return Some(out),
                b'\\' => {
                    let esc = self.peek()?;
                    self.pos += 1;
                    match esc {
                        b'"' => out.push('"'),
                        b'\\' => out.push('\\'),
                        b'/' => out.push('/'),
                        b'b' => out.push('\u{0008}'),
                        b'f' => out.push('\u{000c}'),
                        b'n' => out.push('\n'),
                        b'r' => out.push('\r'),
                        b't' => out.push('\t'),
                        b'u' => {
                            let code = self.parse_hex4()?;
                            if (0xD800..0xDC00).contains(&code) {
                                if self.peek() == Some(b'\\') {
                                    self.pos += 1;
                                    if self.peek() != Some(b'u') {
                                        return None;
                                    }
                                    self.pos += 1;
                                    let low = self.parse_hex4()?;
                                    if !(0xDC00..0xE000).contains(&low) {
                                        return None;
                                    }
                                    let combined =
                                        0x10000 + ((code - 0xD800) << 10) + (low - 0xDC00);
                                    out.push(char::from_u32(combined)?);
                                } else {
                                    return None;
                                }
                            } else {
                                out.push(char::from_u32(code)?);
                            }
                        }
                        _ => return None,
                    }
                }
                b if b < 0x20 => return None,
                _ => {
                    let start = self.pos - 1;
                    let len = utf8_len(b);
                    let end = start + len;
                    let chunk = self.bytes.get(start..end)?;
                    out.push_str(std::str::from_utf8(chunk).ok()?);
                    self.pos = end;
                }
            }
        }
    }

    fn parse_hex4(&mut self) -> Option<u32> {
        let end = self.pos + 4;
        let chunk = self.bytes.get(self.pos..end)?;
        let text = std::str::from_utf8(chunk).ok()?;
        let value = u32::from_str_radix(text, 16).ok()?;
        self.pos = end;
        Some(value)
    }

    fn parse_number(&mut self) -> Option<JsonValue> {
        let start = self.pos;
        if self.peek() == Some(b'-') {
            self.pos += 1;
        }
        while let Some(b) = self.peek() {
            if b.is_ascii_digit() || matches!(b, b'.' | b'e' | b'E' | b'+' | b'-') {
                self.pos += 1;
            } else {
                break;
            }
        }
        let text = std::str::from_utf8(self.bytes.get(start..self.pos)?).ok()?;
        text.parse::<f64>().ok().map(JsonValue::Number)
    }
}

fn utf8_len(first: u8) -> usize {
    if first < 0x80 {
        1
    } else if first >> 5 == 0b110 {
        2
    } else if first >> 4 == 0b1110 {
        3
    } else {
        4
    }
}

fn parse_json(text: &str) -> Option<JsonValue> {
    let mut parser = JsonParser::new(text);
    let value = parser.parse_value()?;
    parser.skip_ws();
    if parser.pos == parser.bytes.len() {
        Some(value)
    } else {
        None
    }
}

fn instance_keys(instances: &[PeripheralInstance]) -> Vec<String> {
    let mut used: HashMap<String, usize> = HashMap::new();
    let mut keys = Vec::with_capacity(instances.len());
    for inst in instances {
        let base = inst.display_label();
        let count = used.entry(base.clone()).or_insert(0);
        *count += 1;
        let key = if *count == 1 {
            base
        } else {
            format!("{base} #{}", *count)
        };
        keys.push(key);
    }
    keys
}

fn refresh_window_snapshot(window: &mut PeriphWindow) {
    let Some(handle) = &window.handle else {
        return;
    };
    match handle {
        PeripheralHandle::Vga(vga) => {
            let (writes, mode) = {
                let vga = lock(vga);
                (vga.pixel_writes(), vga.mode_name())
            };
            if let Some(PeripheralState::Vga(previous)) = &window.snapshot
                && previous.pixel_writes == writes
                && previous.mode == mode
            {
                return;
            }
            window.snapshot = Some(PeripheralState::Vga(lock(vga).snapshot()));
        }
        PeripheralHandle::GraphicCard(card) => {
            let (updates, bank) = {
                let card = lock(card);
                (
                    card.graphic_update_count(),
                    window
                        .bank_view
                        .unwrap_or_else(|| card.last_graphic_bank().unwrap_or(false)),
                )
            };
            if let Some(PeripheralState::GraphicCard(previous)) = &window.snapshot
                && previous.update_count == updates
                && previous.bank == bank
            {
                return;
            }
            window.snapshot = Some(PeripheralState::GraphicCard(
                lock(card).snapshot_for_bank(bank),
            ));
        }
        _ => {
            window.snapshot = Some(handle.snapshot());
        }
    }
}

/// Builds Probe table rows from every named signal in `model`.  A row is
/// editable when the first registered signal with that name has a setter
/// (mirroring `Model::set_signal_by_name`).
pub fn probe_rows_from_model(model: &Model) -> Vec<ProbeRow> {
    let mut rows = Vec::new();
    for signal in &model.signals {
        if signal.name.is_empty() {
            continue;
        }
        let editable = model
            .registered_signals
            .iter()
            .find(|registration| registration.name == signal.name)
            .is_some_and(|registration| registration.setter != SignalSetter::None);
        rows.push(ProbeRow {
            name: signal.name.clone(),
            value: DEFAULT_FORMATTER.format_to_view(&signal.snapshot()),
            bits: signal.bits,
            editable,
            high_z: signal.is_high_z(),
        });
    }
    rows.sort_by_key(|row| row.name == "out");
    rows
}

/// Parses a Probe value: decimal, `0x` hex, `0b` binary, `0o` octal, or
/// `?`/`z`/`Z` for all bits high-Z.  The value is masked to `bits`.
pub fn parse_probe_value(text: &str, bits: u32) -> Option<(u64, u64)> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return None;
    }
    let mask = if bits >= 64 {
        u64::MAX
    } else if bits == 0 {
        0
    } else {
        (1u64 << bits) - 1
    };
    if matches!(trimmed, "?" | "z" | "Z") {
        return Some((0, mask));
    }
    let (radix, digits) = if let Some(rest) = trimmed
        .strip_prefix("0x")
        .or_else(|| trimmed.strip_prefix("0X"))
    {
        (16, rest)
    } else if let Some(rest) = trimmed
        .strip_prefix("0b")
        .or_else(|| trimmed.strip_prefix("0B"))
    {
        (2, rest)
    } else if let Some(rest) = trimmed
        .strip_prefix("0o")
        .or_else(|| trimmed.strip_prefix("0O"))
    {
        (8, rest)
    } else {
        (10, trimmed)
    };
    if digits.is_empty() {
        return None;
    }
    let value = u64::from_str_radix(digits, radix).ok()?;
    Some((value & mask, 0))
}

fn format_probe_value(value: u64, high_z: u64, bits: u32) -> String {
    let value = digital_core::bits::Value::from_parts(value, high_z, bits);
    DEFAULT_FORMATTER.format_to_view(&value)
}

fn format_telnet_entry(entry: &TelnetLogEntry) -> String {
    let mut out = String::new();
    for &byte in &entry.bytes {
        match byte {
            b'\n' => out.push_str("\\n"),
            b'\r' => out.push_str("\\r"),
            b'\t' => out.push_str("\\t"),
            0x20..=0x7E => out.push(byte as char),
            _ => out.push_str(&format!("\\x{byte:02X}")),
        }
    }
    out
}

fn format_midi_event(lang: Language, event: &MidiEvent) -> String {
    match event {
        MidiEvent::NoteOn {
            channel,
            note,
            velocity,
        } => format!(
            "{} ch={} note={} vel={}",
            t(lang, "periph.midi_note_on"),
            channel,
            note,
            velocity
        ),
        MidiEvent::NoteOff { channel, note } => format!(
            "{} ch={} note={}",
            t(lang, "periph.midi_note_off"),
            channel,
            note
        ),
        MidiEvent::ProgramChange { channel, program } => format!(
            "{} ch={} program={}",
            t(lang, "periph.midi_program_change"),
            channel,
            program
        ),
    }
}

fn format_coils(snapshot: &StepperSnapshot) -> String {
    match snapshot.kind {
        StepperKind::Unipolar => format!(
            "P0={} P1={} P2={} P3={}",
            u8::from(snapshot.coil_states[0]),
            u8::from(snapshot.coil_states[1]),
            u8::from(snapshot.coil_states[2]),
            u8::from(snapshot.coil_states[3])
        ),
        StepperKind::Bipolar => format!(
            "A={:+} B={:+}",
            snapshot.coil_state.a, snapshot.coil_state.b
        ),
    }
}

fn gpui_rgb(color: Rgb) -> gpui::Rgba {
    rgba(((color.r as u32) << 24) | ((color.g as u32) << 16) | ((color.b as u32) << 8) | 0xFF)
}

fn framebuffer_view(theme: &Theme, width: usize, height: usize, pixels: Arc<Vec<u8>>) -> Div {
    let bg = theme.tokens.bg;
    let border = theme.tokens.line;
    div()
        .flex_1()
        .min_h(px(0.))
        .p(px(space::S2))
        .bg(bg)
        .border_1()
        .border_color(border)
        .child(
            canvas(
                move |_bounds, _window, _cx| {},
                move |bounds, _data, window, _cx| {
                    paint_framebuffer(bounds, width, height, &pixels, window);
                },
            )
            .size_full(),
        )
}

fn pixel_rgba(pixels: &[u8], width: usize, x: usize, y: usize) -> u32 {
    let index = (y * width + x) * 4;
    let r = pixels[index] as u32;
    let g = pixels[index + 1] as u32;
    let b = pixels[index + 2] as u32;
    let a = pixels[index + 3] as u32;
    (r << 24) | (g << 16) | (b << 8) | a
}

fn paint_framebuffer(
    bounds: Bounds<Pixels>,
    width: usize,
    height: usize,
    pixels: &[u8],
    window: &mut Window,
) {
    if width == 0 || height == 0 || pixels.len() < width * height * 4 {
        return;
    }
    let bw = bounds.size.width.as_f32();
    let bh = bounds.size.height.as_f32();
    if bw <= 0.0 || bh <= 0.0 {
        return;
    }
    let scale = (bw / width as f32).min(bh / height as f32);
    let dw = width as f32 * scale;
    let dh = height as f32 * scale;
    let ox = bounds.origin.x.as_f32() + (bw - dw) * 0.5;
    let oy = bounds.origin.y.as_f32() + (bh - dh) * 0.5;
    let backdrop = Bounds::new(point(px(ox), px(oy)), size(px(dw), px(dh)));
    window.paint_quad(quad(
        backdrop,
        px(0.),
        rgba(0x000000ff),
        px(0.),
        rgba(0),
        BorderStyle::Solid,
    ));
    let step_x = width.div_ceil(MAX_PAINT_COLS).max(1);
    let step_y = height.div_ceil(MAX_PAINT_ROWS).max(1);
    let cols = width.div_ceil(step_x);
    let rows = height.div_ceil(step_y);
    let cell_w = dw / cols as f32;
    let cell_h = dh / rows as f32;
    for cy in 0..rows {
        let y = (cy * step_y).min(height - 1);
        let mut run_start = 0usize;
        let mut run_color = pixel_rgba(pixels, width, 0, y);
        for cx in 1..=cols {
            let color = if cx < cols {
                let x = (cx * step_x).min(width - 1);
                pixel_rgba(pixels, width, x, y)
            } else {
                !run_color
            };
            if color != run_color {
                let x0 = ox + run_start as f32 * cell_w;
                let w = (cx - run_start) as f32 * cell_w;
                let b = Bounds::new(
                    point(px(x0), px(oy + cy as f32 * cell_h)),
                    size(px(w), px(cell_h)),
                );
                window.paint_quad(quad(
                    b,
                    px(0.),
                    rgba(run_color),
                    px(0.),
                    rgba(0),
                    BorderStyle::Solid,
                ));
                run_start = cx;
                run_color = color;
            }
        }
    }
}

fn paint_led_matrix(
    bounds: Bounds<Pixels>,
    width: usize,
    height: usize,
    lit: &[bool],
    color: Rgb,
    off: gpui::Rgba,
    window: &mut Window,
) {
    if width == 0 || height == 0 {
        return;
    }
    let bw = bounds.size.width.as_f32();
    let bh = bounds.size.height.as_f32();
    if bw <= 0.0 || bh <= 0.0 {
        return;
    }
    let cell = (bw / width as f32).min(bh / height as f32).max(1.0);
    let dw = cell * width as f32;
    let dh = cell * height as f32;
    let ox = bounds.origin.x.as_f32() + (bw - dw) * 0.5;
    let oy = bounds.origin.y.as_f32() + (bh - dh) * 0.5;
    let gap = (cell * 0.12).clamp(0.0, 2.0);
    let radius = (cell * 0.35).max(0.0);
    let on_color = gpui_rgb(color);
    for y in 0..height {
        for x in 0..width {
            let on = lit.get(y * width + x).copied().unwrap_or(false);
            let fill = if on { on_color } else { off };
            let b = Bounds::new(
                point(
                    px(ox + x as f32 * cell + gap),
                    px(oy + y as f32 * cell + gap),
                ),
                size(
                    px((cell - gap * 2.0).max(1.0)),
                    px((cell - gap * 2.0).max(1.0)),
                ),
            );
            window.paint_quad(quad(
                b,
                px(radius),
                fill,
                px(0.),
                rgba(0),
                BorderStyle::Solid,
            ));
        }
    }
}

fn knob_view(
    theme: &Theme,
    angle_degrees: f64,
    accent: gpui::Rgba,
    raised: gpui::Rgba,
    border: gpui::Rgba,
) -> Div {
    let side = theme.layout.row * KNOB_ROWS;
    let angle = angle_degrees.to_radians();
    div().w(px(side)).h(px(side)).flex_shrink_0().child(
        canvas(
            move |_bounds, _window, _cx| {},
            move |bounds, _data, window, _cx| {
                let bw = bounds.size.width.as_f32();
                let bh = bounds.size.height.as_f32();
                let side = bw.min(bh);
                let cx0 = bounds.origin.x.as_f32() + bw * 0.5;
                let cy0 = bounds.origin.y.as_f32() + bh * 0.5;
                let r = side * 0.42;
                let circle = Bounds::new(
                    point(px(cx0 - r), px(cy0 - r)),
                    size(px(r * 2.0), px(r * 2.0)),
                );
                window.paint_quad(quad(
                    circle,
                    px(r),
                    raised,
                    px(widgets::HAIRLINE),
                    border,
                    BorderStyle::Solid,
                ));
                let marker_r = side * 0.08;
                let mx = cx0 + (r * 0.72) * angle.cos() as f32;
                let my = cy0 + (r * 0.72) * angle.sin() as f32;
                let marker = Bounds::new(
                    point(px(mx - marker_r), px(my - marker_r)),
                    size(px(marker_r * 2.0), px(marker_r * 2.0)),
                );
                window.paint_quad(quad(
                    marker,
                    px(marker_r),
                    accent,
                    px(0.),
                    rgba(0),
                    BorderStyle::Solid,
                ));
            },
        )
        .size_full(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use digital_components::peripherals::{
        KeyboardHandle, PeripheralHandle, RotEncoderNode, TelnetServer, TerminalHandle,
        TerminalOutput, TerminalScreen,
    };
    use digital_core::model::Model;

    fn terminal_instance(label: &str) -> PeripheralInstance {
        let handle = TerminalHandle::new(TerminalOutput::Screen(TerminalScreen::new(20, 5)));
        PeripheralInstance::new(
            PeripheralKind::Terminal,
            label,
            PeripheralHandle::Terminal(handle),
        )
    }

    fn keyboard_instance(label: &str) -> PeripheralInstance {
        PeripheralInstance::new(
            PeripheralKind::Keyboard,
            label,
            PeripheralHandle::Keyboard(KeyboardHandle::new()),
        )
    }

    #[test]
    fn placement_tuple_roundtrip() {
        let placement = Placement::new(10.0, 20.0, 300.0, 200.0);
        assert_eq!(placement.to_tuple(), (10.0, 20.0, 300.0, 200.0));
        assert_eq!(Placement::from_tuple((10.0, 20.0, 300.0, 200.0)), placement);
    }

    #[test]
    fn instance_keys_deduplicate_labels() {
        let instances = vec![
            terminal_instance("term"),
            terminal_instance("term"),
            keyboard_instance(""),
            keyboard_instance(""),
        ];
        let keys = instance_keys(&instances);
        assert_eq!(keys, vec!["term", "term #2", "Keyboard", "Keyboard #2"]);
    }

    #[test]
    fn window_titles_use_label_or_localized_kind() {
        let mut view = PeriphView::new_inner(Language::En);
        view.set_instances_inner(vec![terminal_instance("term"), keyboard_instance("")]);
        let term = view.window("term").unwrap();
        assert_eq!(term.title(Language::En), "term");
        assert_eq!(term.title(Language::Zh), "term");
        let kb = view.window("Keyboard").unwrap();
        assert_eq!(kb.title(Language::En), "Keyboard");
        assert_eq!(kb.title(Language::Zh), "键盘");
        assert_eq!(kb.kind, PeriphWindowKind::Keyboard);
    }

    #[test]
    fn set_instances_opens_windows_and_keeps_placements() {
        let mut view = PeriphView::new_inner(Language::En);
        view.set_instances_inner(vec![terminal_instance("term"), keyboard_instance("kb")]);
        assert_eq!(view.windows().len(), 2);
        assert!(view.window("term").is_some());
        assert!(view.window("kb").is_some());
        assert!(view.placement("term").is_some());
        assert!(view.placement("kb").is_some());

        // Move and resize, then close and reopen: placement is remembered.
        assert!(view.move_window_inner("term", 120.0, 80.0));
        assert!(view.resize_window_inner("term", 400.0, 300.0));
        assert_eq!(
            view.placement("term"),
            Some(Placement::new(120.0, 80.0, 400.0, 300.0))
        );
        assert!(view.remove_window_inner("term"));
        assert!(view.window("term").is_none());
        assert!(view.placement("term").is_some());
        assert!(view.dismissed.contains("term"));

        // Re-adding the instance does not reopen a dismissed window.
        view.set_instances_inner(vec![terminal_instance("term"), keyboard_instance("kb")]);
        assert!(view.window("term").is_none());
        assert!(view.window("kb").is_some());

        // Explicitly opening restores the remembered placement.
        assert!(view.open_window_inner("term", PeriphWindowKind::Terminal, true));
        let term = view.window("term").unwrap();
        assert_eq!(term.placement, Placement::new(120.0, 80.0, 400.0, 300.0));
        assert_eq!(view.focused(), Some("term"));
        assert!(!view.dismissed.contains("term"));
    }

    #[test]
    fn set_instances_closes_vanished_peripherals() {
        let mut view = PeriphView::new_inner(Language::En);
        view.set_instances_inner(vec![terminal_instance("term"), keyboard_instance("kb")]);
        view.set_instances_inner(vec![keyboard_instance("kb")]);
        assert!(view.window("term").is_none());
        assert!(view.window("kb").is_some());
        assert!(!view.dismissed.contains("term"));
        assert!(view.placement("term").is_some());
    }

    #[test]
    fn focus_and_close_update_z_order() {
        let mut view = PeriphView::new_inner(Language::En);
        view.set_instances_inner(vec![terminal_instance("a"), keyboard_instance("b")]);
        assert!(view.focus_window_inner("a"));
        assert_eq!(view.focused(), Some("a"));
        let z_a = view.window("a").unwrap().z;
        assert!(view.focus_window_inner("b"));
        assert_eq!(view.focused(), Some("b"));
        assert!(view.window("b").unwrap().z > z_a);
        assert!(!view.focus_window_inner("missing"));

        // Closing the focused window focuses the top-most remaining one.
        assert!(view.remove_window_inner("b"));
        assert_eq!(view.focused(), Some("a"));
        assert!(view.remove_window_inner("a"));
        assert_eq!(view.focused(), None);
        assert!(!view.remove_window_inner("a"));
    }

    #[test]
    fn move_and_resize_clamp_to_minimums() {
        let mut view = PeriphView::new_inner(Language::En);
        view.set_instances_inner(vec![terminal_instance("term")]);
        assert!(view.move_window_inner("term", -50.0, -20.0));
        let placement = view.placement("term").unwrap();
        assert_eq!((placement.x, placement.y), (0.0, 0.0));
        assert!(view.resize_window_inner("term", 1.0, 1.0));
        let placement = view.placement("term").unwrap();
        let (min_w, min_h) = PeriphWindowKind::Terminal.min_size();
        assert_eq!((placement.w, placement.h), (min_w, min_h));
        assert!(!view.move_window_inner("missing", 1.0, 1.0));
        assert!(!view.resize_window_inner("missing", 1.0, 1.0));
        assert!(view.set_placement_inner("term", Placement::new(5.0, 6.0, 700.0, 500.0)));
        assert_eq!(
            view.placement("term"),
            Some(Placement::new(5.0, 6.0, 700.0, 500.0))
        );
    }

    #[test]
    fn terminal_input_updates_snapshot_and_returns_event() {
        let mut view = PeriphView::new_inner(Language::En);
        view.set_instances_inner(vec![terminal_instance("term")]);
        let input = view.send_terminal_input_inner("term", "hello").unwrap();
        assert_eq!(
            input,
            PeripheralInput::Terminal {
                label: "term".into(),
                text: "hello".into()
            }
        );
        match &view.window("term").unwrap().snapshot {
            Some(PeripheralState::Terminal(snapshot)) => {
                assert_eq!(snapshot.text, "hello");
                assert_eq!(snapshot.cursor_col, 5);
            }
            other => panic!("unexpected snapshot: {other:?}"),
        }
        assert!(view.send_terminal_input_inner("missing", "x").is_none());
        assert!(view.send_terminal_input_inner("term", "!").is_some());
        match &view.window("term").unwrap().snapshot {
            Some(PeripheralState::Terminal(snapshot)) => assert_eq!(snapshot.text, "hello!"),
            other => panic!("unexpected snapshot: {other:?}"),
        }
    }

    #[test]
    fn keyboard_inputs_update_queue() {
        let mut view = PeriphView::new_inner(Language::En);
        view.set_instances_inner(vec![keyboard_instance("kb")]);
        let input = view.press_key_inner("kb", 65).unwrap();
        assert_eq!(
            input,
            PeripheralInput::Keyboard {
                label: "kb".into(),
                code: 65
            }
        );
        let input = view.send_keyboard_text_inner("kb", "BC").unwrap();
        assert_eq!(
            input,
            PeripheralInput::KeyboardText {
                label: "kb".into(),
                text: "BC".into()
            }
        );
        match &view.window("kb").unwrap().snapshot {
            Some(PeripheralState::Keyboard(snapshot)) => {
                assert_eq!(snapshot.queue, vec![65, 66, 67]);
                assert_eq!(snapshot.text, "ABC");
            }
            other => panic!("unexpected snapshot: {other:?}"),
        }
        assert!(view.press_key_inner("term", 65).is_none());
    }

    #[test]
    fn telnet_input_logs_bytes() {
        let server = TelnetServer::bind(0).unwrap();
        let instance = PeripheralInstance::new(
            PeripheralKind::Telnet,
            "net",
            PeripheralHandle::Telnet(server.clone()),
        );
        let mut view = PeriphView::new_inner(Language::En);
        view.set_instances_inner(vec![instance]);
        let input = view.send_telnet_inner("net", "ping").unwrap();
        assert_eq!(
            input,
            PeripheralInput::Telnet {
                label: "net".into(),
                bytes: b"ping".to_vec()
            }
        );
        let log = server.log();
        assert_eq!(log.len(), 1);
        assert_eq!(log[0].direction, TelnetDirection::Sent);
        assert_eq!(log[0].bytes, b"ping");
        match &view.window("net").unwrap().snapshot {
            Some(PeripheralState::Telnet(snapshot)) => {
                assert_eq!(snapshot.port, server.port());
                assert_eq!(snapshot.log.len(), 1);
            }
            other => panic!("unexpected snapshot: {other:?}"),
        }
        server.shutdown();
    }

    #[test]
    fn rot_encoder_inputs_drive_model() {
        let mut model = Model::new();
        let a = model.new_signal("A", 1);
        let b = model.new_signal("B", 1);
        let (node, handle) = RotEncoderNode::new(a, b, None);
        model.add_node(&[], Box::new(node));
        model.init_noise(false);
        let instance = PeripheralInstance::new(
            PeripheralKind::RotEncoder,
            "enc",
            PeripheralHandle::RotEncoder(handle),
        );
        let mut view = PeriphView::new_inner(Language::En);
        view.set_instances_inner(vec![instance]);
        let input = view.rotate_encoder_inner("enc", 1).unwrap();
        assert_eq!(
            input,
            PeripheralInput::RotEncoder {
                label: "enc".into(),
                delta: 1
            }
        );
        match &view.window("enc").unwrap().snapshot {
            Some(PeripheralState::RotEncoder(snapshot)) => {
                assert_eq!(snapshot.state, 1);
                assert_eq!(snapshot.outputs, (false, true));
            }
            other => panic!("unexpected snapshot: {other:?}"),
        }
        view.drive_direct_peripherals(&mut model).unwrap();
        model.do_step();
        assert_eq!((model.signals[a].value, model.signals[b].value), (0, 1));

        let input = view.press_encoder_button_inner("enc", true).unwrap();
        assert_eq!(
            input,
            PeripheralInput::RotEncoderButton {
                label: "enc".into(),
                pressed: true
            }
        );
        match &view.window("enc").unwrap().snapshot {
            Some(PeripheralState::RotEncoder(snapshot)) => assert!(snapshot.button),
            other => panic!("unexpected snapshot: {other:?}"),
        }
        assert!(view.rotate_encoder_inner("missing", 1).is_none());
    }

    #[test]
    fn probe_rows_and_writes() {
        let mut model = Model::new();
        let input = model.new_signal("a", 4);
        model.add_input(input, "a", None);
        let output = model.new_signal("y", 4);
        model.add_output(output, "y", None);
        model.signals[input].value = 3;
        model.signals[output].value = 5;
        let rows = probe_rows_from_model(&model);
        assert_eq!(rows.len(), 2);
        let row_a = rows.iter().find(|row| row.name == "a").unwrap();
        assert!(row_a.editable);
        assert_eq!(row_a.bits, 4);
        let row_y = rows.iter().find(|row| row.name == "y").unwrap();
        assert!(!row_y.editable);

        let mut view = PeriphView::new_inner(Language::En);
        view.set_probe_rows_inner(rows);
        view.open_probe_inner();
        assert!(view.probe_open());
        assert!(view.window(PROBE_KEY).is_some());
        assert!(view.select_probe_row_inner(PROBE_KEY, 0));
        assert!(!view.select_probe_row_inner(PROBE_KEY, 99));

        let input = view.write_probe_inner("a", "0xA").unwrap();
        assert_eq!(
            input,
            PeripheralInput::Probe {
                name: "a".into(),
                value: 10,
                high_z: 0
            }
        );
        assert_eq!(
            view.probe_rows()
                .iter()
                .find(|row| row.name == "a")
                .unwrap()
                .value,
            "A"
        );
        assert_eq!(
            view.write_probe_inner("a", "0b1111").unwrap(),
            PeripheralInput::Probe {
                name: "a".into(),
                value: 15,
                high_z: 0
            }
        );
        // Values are masked to the signal width.
        assert_eq!(
            view.write_probe_inner("a", "31").unwrap(),
            PeripheralInput::Probe {
                name: "a".into(),
                value: 15,
                high_z: 0
            }
        );
        assert_eq!(
            view.write_probe_inner("a", "?").unwrap(),
            PeripheralInput::Probe {
                name: "a".into(),
                value: 0,
                high_z: 15
            }
        );
        assert_eq!(
            view.write_probe_inner("y", "1"),
            Err(ProbeWriteError::ReadOnly)
        );
        assert_eq!(
            view.write_probe_inner("a", "nope"),
            Err(ProbeWriteError::Invalid)
        );
        assert_eq!(
            view.write_probe_inner("missing", "1"),
            Err(ProbeWriteError::NotFound)
        );

        view.close_probe_inner();
        assert!(!view.probe_open());
        assert!(view.window(PROBE_KEY).is_none());
    }

    #[test]
    fn parse_probe_value_handles_formats_and_widths() {
        assert_eq!(parse_probe_value("", 8), None);
        assert_eq!(parse_probe_value("   ", 8), None);
        assert_eq!(parse_probe_value("0x", 8), None);
        assert_eq!(parse_probe_value("12", 8), Some((12, 0)));
        assert_eq!(parse_probe_value("0x1F", 8), Some((0x1F, 0)));
        assert_eq!(parse_probe_value("0XFF", 4), Some((0xF, 0)));
        assert_eq!(parse_probe_value("0b1010", 8), Some((10, 0)));
        assert_eq!(parse_probe_value("0o17", 8), Some((15, 0)));
        assert_eq!(parse_probe_value("?", 8), Some((0, 0xFF)));
        assert_eq!(parse_probe_value("z", 4), Some((0, 0xF)));
        assert_eq!(parse_probe_value("Z", 64), Some((0, u64::MAX)));
        assert_eq!(parse_probe_value("1", 0), Some((0, 0)));
        assert_eq!(
            parse_probe_value("18446744073709551615", 64),
            Some((u64::MAX, 0))
        );
        assert_eq!(parse_probe_value("xyz", 8), None);
    }

    #[test]
    fn format_helpers() {
        let entry = TelnetLogEntry {
            direction: TelnetDirection::Sent,
            bytes: b"hi\r\n\x01".to_vec(),
        };
        assert_eq!(format_telnet_entry(&entry), "hi\\r\\n\\x01");
        let event = MidiEvent::NoteOn {
            channel: 1,
            note: 60,
            velocity: 100,
        };
        let text = format_midi_event(Language::En, &event);
        assert!(text.contains("ch=1"));
        assert!(text.contains("note=60"));
        assert!(text.contains("vel=100"));
        let event = MidiEvent::NoteOff {
            channel: 2,
            note: 61,
        };
        assert!(format_midi_event(Language::En, &event).contains("note=61"));
        let event = MidiEvent::ProgramChange {
            channel: 3,
            program: 7,
        };
        assert!(format_midi_event(Language::En, &event).contains("program=7"));
    }

    #[test]
    fn window_kinds_have_positive_sizes() {
        for kind in [
            PeriphWindowKind::Terminal,
            PeriphWindowKind::Keyboard,
            PeriphWindowKind::Vga,
            PeriphWindowKind::GraphicCard,
            PeriphWindowKind::LedMatrix,
            PeriphWindowKind::Telnet,
            PeriphWindowKind::Midi,
            PeriphWindowKind::RotEncoder,
            PeriphWindowKind::StepperMotorUnipolar,
            PeriphWindowKind::StepperMotorBipolar,
            PeriphWindowKind::Probe,
        ] {
            let (w, h) = kind.default_size();
            let (min_w, min_h) = kind.min_size();
            assert!(w > 0.0 && h > 0.0, "{kind:?}");
            assert!(min_w > 0.0 && min_h > 0.0, "{kind:?}");
            assert!(w >= min_w && h >= min_h, "{kind:?}");
            assert!(!kind.i18n_key().is_empty());
        }
    }

    #[test]
    fn close_all_keeps_placements() {
        let mut view = PeriphView::new_inner(Language::En);
        view.set_instances_inner(vec![terminal_instance("term")]);
        view.move_window_inner("term", 40.0, 50.0);
        view.open_probe_inner();
        view.windows.clear();
        view.focused = None;
        view.probe_open = false;
        assert!(view.placement("term").is_some());
        assert!(view.placement(PROBE_KEY).is_some());
    }

    #[test]
    fn placements_are_clamped_to_root_bounds() {
        let bounds = RootBounds {
            x: 0.0,
            y: 0.0,
            w: 800.0,
            h: 600.0,
        };
        let clamped = clamp_placement_to_bounds(Placement::new(700.0, 500.0, 400.0, 300.0), bounds);
        assert_eq!(clamped, Placement::new(400.0, 300.0, 400.0, 300.0));
        let oversized =
            clamp_placement_to_bounds(Placement::new(-20.0, -10.0, 1200.0, 900.0), bounds);
        assert_eq!(oversized, Placement::new(0.0, 0.0, 800.0, 600.0));
        let untouched = Placement::new(10.0, 20.0, 100.0, 80.0);
        assert_eq!(clamp_placement_to_bounds(untouched, bounds), untouched);
        assert_eq!(
            clamp_placement_to_bounds(untouched, RootBounds::default()),
            untouched
        );
    }

    #[test]
    fn probe_rows_list_named_signals_before_internal_out() {
        let mut model = Model::new();
        let out = model.new_signal("out", 1);
        model.add_output(out, "", None);
        let a = model.new_signal("A", 1);
        model.add_input(a, "A", None);
        let out2 = model.new_signal("out", 1);
        model.add_output(out2, "", None);
        let y = model.new_signal("Y", 1);
        model.add_output(y, "Y", None);
        let rows = probe_rows_from_model(&model);
        let names: Vec<&str> = rows.iter().map(|row| row.name.as_str()).collect();
        assert_eq!(names, vec!["A", "Y", "out", "out"]);
    }

    fn probe_row(name: &str) -> ProbeRow {
        ProbeRow {
            name: name.to_string(),
            value: "0".to_string(),
            bits: 1,
            editable: true,
            high_z: false,
        }
    }

    fn probe_names(view: &PeriphView) -> Vec<&str> {
        view.probe_rows()
            .iter()
            .map(|row| row.name.as_str())
            .collect()
    }

    #[test]
    fn probe_order_merges_and_moves_rows() {
        let mut view = PeriphView::new_inner(Language::En);
        view.set_probe_rows_inner(vec![
            probe_row("a"),
            probe_row("b"),
            probe_row("c"),
            probe_row("d"),
        ]);
        // OrderMerger moves listed names to the front, keeping the rest.
        view.set_probe_order_inner(vec!["c".into(), "a".into(), "missing".into()]);
        assert_eq!(probe_names(&view), vec!["c", "a", "b", "d"]);
        assert_eq!(
            view.probe_order(),
            &["c".to_string(), "a".to_string(), "missing".to_string()]
        );

        // New rows are merged into the saved order; unknown names stay at the end.
        view.set_probe_rows_inner(vec![
            probe_row("a"),
            probe_row("b"),
            probe_row("c"),
            probe_row("d"),
            probe_row("e"),
        ]);
        assert_eq!(probe_names(&view), vec!["c", "a", "b", "d", "e"]);

        assert!(view.move_probe_row_inner(0, 2));
        assert_eq!(probe_names(&view), vec!["a", "b", "c", "d", "e"]);
        assert_eq!(
            view.probe_order(),
            &[
                "a".to_string(),
                "b".to_string(),
                "c".to_string(),
                "d".to_string(),
                "e".to_string()
            ]
        );
        assert!(!view.move_probe_row_inner(0, 0));
        assert!(!view.move_probe_row_inner(0, 99));
        assert!(!view.move_probe_row_inner(99, 0));
        assert!(view.move_probe_row_up_inner(2));
        assert_eq!(probe_names(&view), vec!["a", "c", "b", "d", "e"]);
        assert!(!view.move_probe_row_up_inner(0));
        assert!(view.move_probe_row_down_inner(0));
        assert_eq!(probe_names(&view), vec!["c", "a", "b", "d", "e"]);
        assert!(!view.move_probe_row_down_inner(4));
    }

    #[test]
    fn probe_selection_follows_row_across_reorder() {
        let mut view = PeriphView::new_inner(Language::En);
        view.set_probe_rows_inner(vec![probe_row("a"), probe_row("b"), probe_row("c")]);
        view.open_probe_inner();
        assert!(view.select_probe_row_inner(PROBE_KEY, 1));
        assert_eq!(view.selected_probe_name(PROBE_KEY).as_deref(), Some("b"));
        view.set_probe_order_inner(vec!["c".into(), "b".into(), "a".into()]);
        assert_eq!(probe_names(&view), vec!["c", "b", "a"]);
        assert_eq!(view.selected_probe_name(PROBE_KEY).as_deref(), Some("b"));
        assert_eq!(view.window(PROBE_KEY).unwrap().selected_probe, Some(1));
    }

    #[test]
    fn config_roundtrip_persists_placements_and_order() {
        let mut view = PeriphView::new_inner(Language::En);
        view.set_instances_inner(vec![terminal_instance("term"), keyboard_instance("kb")]);
        view.move_window_inner("term", 120.0, 80.0);
        view.resize_window_inner("term", 400.0, 300.0);
        view.open_probe_inner();
        view.set_probe_rows_inner(vec![probe_row("a"), probe_row("b"), probe_row("c")]);
        assert!(view.move_probe_row_inner(2, 0));
        let config = view.to_config();
        assert!(config.contains("\"placements\""));
        assert!(config.contains("\"probe_order\":[\"c\",\"a\",\"b\"]"));

        let mut restored = PeriphView::new_inner(Language::En);
        assert!(restored.from_config_inner(&config));
        assert_eq!(
            restored.placement("term"),
            Some(Placement::new(120.0, 80.0, 400.0, 300.0))
        );
        assert!(restored.placement("kb").is_some());
        assert!(restored.placement(PROBE_KEY).is_some());
        assert_eq!(
            restored.probe_order(),
            &["c".to_string(), "a".to_string(), "b".to_string()]
        );
        restored.set_probe_rows_inner(vec![probe_row("a"), probe_row("b"), probe_row("c")]);
        assert_eq!(probe_names(&restored), vec!["c", "a", "b"]);

        // Open windows pick up the restored placement.
        restored.set_instances_inner(vec![terminal_instance("term")]);
        assert_eq!(
            restored.window("term").unwrap().placement,
            Placement::new(120.0, 80.0, 400.0, 300.0)
        );

        // Invalid input is rejected and leaves the state untouched.
        let before = restored.to_config();
        assert!(!restored.from_config_inner("not json"));
        assert!(!restored.from_config_inner("[]"));
        assert!(!restored.from_config_inner("{\"placements\":[]}"));
        assert_eq!(restored.to_config(), before);
    }

    #[test]
    fn config_escapes_labels_and_handles_unicode() {
        let mut view = PeriphView::new_inner(Language::En);
        view.set_instances_inner(vec![terminal_instance("a\"b\\c\n")]);
        let key = instance_keys(&view.instances).remove(0);
        view.move_window_inner(&key, 10.0, 20.0);
        let config = view.to_config();
        let mut restored = PeriphView::new_inner(Language::En);
        assert!(restored.from_config_inner(&config));
        assert_eq!(
            restored.placement(&key),
            Some(Placement::new(
                10.0,
                20.0,
                view.placement(&key).unwrap().w,
                view.placement(&key).unwrap().h
            ))
        );
        let parsed =
            parse_json("{\"s\":\"\\u4e2d\\u6587\",\"n\":-1.5e2,\"b\":true,\"z\":null}").unwrap();
        assert_eq!(parsed.get("s").and_then(JsonValue::as_str), Some("中文"));
        assert_eq!(parsed.get("n").and_then(JsonValue::as_f64), Some(-150.0));
        assert_eq!(parsed.get("b"), Some(&JsonValue::Bool(true)));
        assert_eq!(parsed.get("z"), Some(&JsonValue::Null));
    }

    #[test]
    fn simulation_stopped_clears_handles_but_keeps_placements() {
        let mut view = PeriphView::new_inner(Language::En);
        view.set_instances_inner(vec![terminal_instance("term"), keyboard_instance("kb")]);
        view.move_window_inner("term", 60.0, 70.0);
        view.open_probe_inner();
        view.set_probe_rows_inner(vec![probe_row("a"), probe_row("b")]);
        assert!(view.move_probe_row_inner(1, 0));
        assert!(view.select_probe_row_inner(PROBE_KEY, 0));
        view.dismissed.insert("kb".to_string());

        view.clear_handles();
        assert!(view.instances().is_empty());
        assert!(view.windows().is_empty());
        assert!(view.probe_rows().is_empty());
        assert!(!view.probe_open());
        assert!(view.focused().is_none());
        assert!(view.dismissed.is_empty());
        assert!(view.drag.is_none());
        assert!(view.input_target.is_none());
        assert_eq!(
            view.placement("term"),
            Some(Placement::new(
                60.0,
                70.0,
                view.placement("term").unwrap().w,
                view.placement("term").unwrap().h
            ))
        );
        assert!(view.placement(PROBE_KEY).is_some());
        assert_eq!(view.probe_order(), &["b".to_string(), "a".to_string()]);

        // A new simulation run reopens windows with the remembered placement.
        view.set_instances_inner(vec![terminal_instance("term")]);
        let term = view.window("term").unwrap();
        assert_eq!(term.placement.x, 60.0);
        assert_eq!(term.placement.y, 70.0);
    }
}
