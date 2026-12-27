//! Interactive GPUI schematic canvas backed by `digital-scene`'s draw list.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Instant;

use digital_scene::{
    BoxSelectMode, Camera, ConnectionMarks, DrawCommand, DrawList, DrawOptions, GridStyle, Hit,
    Palette, Rect, Schematic, TextAlign, Vec2, build_draw_list, snap_point,
};
use digital_ui::widgets::space;
use digital_ui::{Language, Theme, t};
use gpui::{
    App, BorderStyle, Bounds, Context, CursorStyle, DragMoveEvent, EventEmitter, FocusHandle,
    Focusable, KeyDownEvent, LineCap, LineJoin, MouseButton, MouseDownEvent, MouseMoveEvent,
    MouseUpEvent, PathBuilder, PathStyle, Pixels, Point, Render, Rgba, ScrollDelta, ScrollEvent,
    SharedString, StrokeOptions, TextRun, Window, canvas, div, point, prelude::*, px, quad, rgba,
    size,
};

use crate::document::merge_wire_segments;
use crate::library::LibraryDragItem;
use crate::skin;

const WIRE_SNAP_RADIUS_PX: f32 = 12.0;
const WIRE_ENDPOINT_RADIUS_PX: f32 = 8.0;
const WIRE_MIDPOINT_RADIUS_PX: f32 = 7.0;
const DRAG_THRESHOLD_PX: f32 = 2.0;
const WIRE_PREVIEW_WIDTH: f32 = 2.0;
const WIRE_BEND_DOT_RADIUS: f32 = 3.0;
const SNAP_PIN_RADIUS: f32 = 6.0;
const SNAP_PIN_STROKE: f32 = 1.5;
const WIRE_HANDLE_RADIUS: f32 = 4.0;
const WIRE_HANDLE_STROKE: f32 = 1.5;
const WIRE_MIDPOINT_HANDLE_RADIUS: f32 = 3.0;
const PIPETTE_HIGHLIGHT_PAD: f32 = 4.0;
const PIPETTE_HIGHLIGHT_STROKE: f32 = 2.0;
const DROP_PREVIEW_W: f32 = 64.0;
const DROP_PREVIEW_H: f32 = 40.0;
const DROP_PREVIEW_STROKE: f32 = 1.5;
const DROP_PREVIEW_FONT_SIZE: f32 = 12.0;
const SCROLLBAR_THICKNESS: f32 = 10.0;
const SCROLLBAR_MARGIN: f32 = 4.0;
const SCROLLBAR_GAP: f32 = 2.0;
const SCROLLBAR_MIN_THUMB: f32 = 24.0;
const SCROLLBAR_MIN_BORDER: f32 = 200.0;
const SCROLLBAR_BORDER_FRACTION: f32 = 0.1;
const SCROLLBAR_EPSILON: f32 = 0.5;

/// Active canvas tool mode.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CanvasTool {
    Select,
    Wire,
    Place(String),
    Pipette(PipetteMode),
}

/// Wire drawing mode (Java `MouseControllerWireRect` / `MouseControllerWireDiag`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WireMode {
    Rect,
    Diag,
}

/// Pipette behaviour: copy attributes onto the target or replace its type.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PipetteMode {
    Copy,
    Replace,
}

/// Which endpoint of a wire is being dragged.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Endpoint {
    P1,
    P2,
}

/// How a wire split was triggered.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SplitTrigger {
    ClickPoint,
    Midpoint,
}

/// Scrollbar axis.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScrollAxis {
    Horizontal,
    Vertical,
}

/// Actions offered by the canvas right-click context menu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ContextAction {
    Delete,
    Rotate,
    Duplicate,
    Copy,
    Cut,
    Paste,
    Attributes,
}

#[derive(Clone, Copy, Debug)]
struct ContextMenuState {
    screen: Vec2,
    hit: Option<Hit>,
}

/// User-intent events emitted to the parent shell (which owns the document).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CanvasEvent {
    SelectionChanged {
        elements: Vec<usize>,
        wires: Vec<usize>,
    },
    MoveElements {
        indices: Vec<usize>,
        /// Wires attached to the moved elements: `(wire, p1_attached, p2_attached)`.
        wires: Vec<(usize, bool, bool)>,
        dx: i64,
        dy: i64,
    },
    AddWire {
        p1: (i64, i64),
        p2: (i64, i64),
    },
    ToggleInput(usize),
    /// Clicking a `Switch` element toggles its `Closed` attribute.
    ToggleSwitch(usize),
    PlaceAt {
        x: i64,
        y: i64,
    },
    CancelMode,
    SplitWire {
        wire: usize,
        point: (i64, i64),
    },
    /// Moves every wire endpoint at `from` to `to` (corner / junction drag).
    MoveWirePoint {
        from: (i64, i64),
        to: (i64, i64),
    },
    /// Translates a wire (and coincident endpoints of connected wires).
    MoveWire {
        wire: usize,
        dx: i64,
        dy: i64,
    },
    MergeWires {
        a: usize,
        b: usize,
    },
    PipetteApply {
        mode: PipetteMode,
        src: usize,
        dst: usize,
    },
    /// Several elements overlap at the clicked position; the shell shows the
    /// item picker so the user can choose one.
    PickElement {
        candidates: Vec<usize>,
    },
    PlaceElement {
        element_name: String,
        x: i64,
        y: i64,
    },
    /// A right-click context menu item was chosen.
    ContextAction(ContextAction),
}

#[derive(Clone, Copy, Debug, Default)]
struct CanvasMetrics {
    origin_x: f32,
    origin_y: f32,
    width: f32,
    height: f32,
}

/// Geometry of one scrollbar (track and thumb) in canvas pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ScrollbarBar {
    pub axis: ScrollAxis,
    pub track: Rect,
    pub thumb: Rect,
    pub bounds: Rect,
    pub view: Rect,
}

/// Horizontal and vertical scrollbar geometry for the current camera.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ScrollbarLayout {
    pub horizontal: Option<ScrollbarBar>,
    pub vertical: Option<ScrollbarBar>,
}

enum DragState {
    Pan {
        last_screen: Vec2,
        start_screen: Vec2,
        moved: bool,
        button: MouseButton,
    },
    Move {
        indices: Vec<usize>,
        start_world: Vec2,
        current_world: Vec2,
        moved: bool,
    },
    WirePoint {
        from: Vec2,
        current: Vec2,
        moved: bool,
        snap_pin: Option<(usize, usize)>,
        press_pin: Option<(usize, usize)>,
    },
    WireMove {
        wire: usize,
        start_world: Vec2,
        current_world: Vec2,
        moved: bool,
    },
    Scrollbar {
        axis: ScrollAxis,
        grab_offset: f32,
    },
}

/// Lock indicator state exposed for shells that render their own badge in
/// addition to the canvas overlay.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LockIndicator {
    pub locked: bool,
    pub label_key: &'static str,
}

#[derive(Clone, Copy, Debug)]
struct HighlightRect {
    rect: Rect,
    current: bool,
}

#[derive(Clone, Copy, Debug)]
struct ScrollbarColors {
    track: Rgba,
    thumb: Rgba,
    thumb_active: Rgba,
    radius: f32,
}

struct PaintFrame {
    dl: DrawList,
    font_ui: String,
    highlights: Vec<HighlightRect>,
    scrollbars: ScrollbarLayout,
    scrollbar_colors: ScrollbarColors,
    scrollbar_active: Option<ScrollAxis>,
    scrollbar_hover: Option<ScrollAxis>,
}

/// Interactive schematic editor canvas entity.
pub struct SchematicCanvas {
    focus_handle: FocusHandle,
    scene: Schematic,
    camera: Camera,
    metrics: Rc<RefCell<CanvasMetrics>>,
    palette: Palette,
    font_ui: String,
    font_mono: String,
    tool: CanvasTool,
    show_grid: bool,
    grid_lines: bool,
    selected_elements: Vec<usize>,
    selected_wires: Vec<usize>,
    wire_levels: Vec<Option<u8>>,
    flow_phase: Option<f32>,
    element_levels: Vec<Option<u8>>,
    connection_marks: ConnectionMarks,
    hover: Option<Hit>,
    marquee: Option<Rect>,
    marquee_start: Option<Vec2>,
    wire_start: Option<Vec2>,
    wire_mode: WireMode,
    wire_bend_horizontal: bool,
    wire_bend_manual: bool,
    wire_snap_pin: Option<(usize, usize)>,
    mouse_world: Vec2,
    drag: Option<DragState>,
    press_on_in: Option<usize>,
    press_on_switch: Option<usize>,
    wire_press: Option<(Vec2, Vec2)>,
    wire_press_moved: bool,
    context_menu: Option<ContextMenuState>,
    ctx_hover: Option<usize>,
    pending_click: Option<(Vec2, Vec2, bool, usize)>,
    last_placed: Option<String>,
    pipette_source: Option<usize>,
    drag_preview: Option<(String, Vec2)>,
    scrollbar_hover: Option<ScrollAxis>,
    scrollbar_active: Option<ScrollAxis>,
    pending_fit: bool,
    pending_reset: bool,
    locked: bool,
    running: bool,
    lang: Language,
    highlighted_elements: Vec<usize>,
    highlight_current: Option<usize>,
    font_scale: f32,
    show_wire_width: bool,
    ieee_shapes: bool,
    thin_lines: bool,
    mac_mouse: bool,
    wire_widths: Vec<Option<u32>>,
    hover_screen: Vec2,
    marquee_square: bool,
    snap_to_grid: bool,
    input_blocked: bool,
    wheel_zoom: bool,
    show_pin_names: bool,
    fps_log: bool,
    fps_frames: u32,
    fps_start: Instant,
}

impl EventEmitter<CanvasEvent> for SchematicCanvas {}

impl Focusable for SchematicCanvas {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl SchematicCanvas {
    pub fn new(
        scene: Schematic,
        palette: Palette,
        font_ui: String,
        font_mono: String,
        cx: &mut Context<Self>,
    ) -> Self {
        Self {
            focus_handle: cx.focus_handle(),
            scene,
            camera: Camera::default(),
            metrics: Rc::new(RefCell::new(CanvasMetrics::default())),
            palette,
            font_ui,
            font_mono,
            tool: CanvasTool::Select,
            show_grid: true,
            grid_lines: true,
            selected_elements: Vec::new(),
            selected_wires: Vec::new(),
            wire_levels: Vec::new(),
            flow_phase: None,
            running: false,
            element_levels: Vec::new(),
            connection_marks: ConnectionMarks::default(),
            hover: None,
            marquee: None,
            marquee_start: None,
            wire_start: None,
            wire_mode: WireMode::Rect,
            wire_bend_horizontal: true,
            wire_bend_manual: false,
            wire_snap_pin: None,
            mouse_world: Vec2::ZERO,
            drag: None,
            press_on_in: None,
            press_on_switch: None,
            wire_press: None,
            wire_press_moved: false,
            context_menu: None,
            ctx_hover: None,
            pending_click: None,
            last_placed: None,
            pipette_source: None,
            drag_preview: None,
            scrollbar_hover: None,
            scrollbar_active: None,
            pending_fit: false,
            pending_reset: false,
            locked: false,
            lang: Language::default(),
            highlighted_elements: Vec::new(),
            highlight_current: None,
            font_scale: 1.0,
            show_wire_width: false,
            ieee_shapes: true,
            thin_lines: false,
            mac_mouse: false,
            wire_widths: Vec::new(),
            hover_screen: Vec2::ZERO,
            marquee_square: false,
            snap_to_grid: true,
            input_blocked: false,
            wheel_zoom: true,
            show_pin_names: true,
            fps_log: std::env::var_os("DIGITAL_RS_FPS_LOG").is_some(),
            fps_frames: 0,
            fps_start: Instant::now(),
        }
    }

    pub fn set_scene(&mut self, scene: Schematic, cx: &mut Context<Self>) {
        self.scene = scene;
        self.connection_marks = self.scene.connection_marks();
        self.clamp_selection();
        self.clamp_highlights();
        if let Some(src) = self.pipette_source
            && self.scene.element_by_index(src).is_none()
        {
            self.pipette_source = None;
        }
        cx.notify();
    }

    pub fn set_palette(
        &mut self,
        palette: Palette,
        font_ui: String,
        font_mono: String,
        cx: &mut Context<Self>,
    ) {
        self.palette = palette;
        self.font_ui = font_ui;
        self.font_mono = font_mono;
        cx.notify();
    }

    pub fn set_tool(&mut self, tool: CanvasTool, cx: &mut Context<Self>) {
        if self.tool != tool {
            self.wire_start = None;
            self.wire_snap_pin = None;
            self.wire_bend_manual = false;
            self.marquee = None;
            self.marquee_start = None;
            self.pending_click = None;
            if !matches!(tool, CanvasTool::Pipette(_)) {
                self.pipette_source = None;
            }
            self.tool = tool;
            cx.notify();
        }
    }

    /// Current wire drawing mode (rect or diagonal).
    pub fn wire_mode(&self) -> WireMode {
        self.wire_mode
    }

    /// Sets the wire drawing mode used by the Wire tool.
    pub fn set_wire_mode(&mut self, mode: WireMode, cx: &mut Context<Self>) {
        if self.wire_mode != mode {
            self.wire_mode = mode;
            cx.notify();
        }
    }

    /// Flips the bend direction of the in-progress rect wire (Java `F`).
    /// Returns `true` when a wire is being drawn and the corner was flipped.
    pub fn flip_wire_corner(&mut self, cx: &mut Context<Self>) -> bool {
        if self.wire_start.is_none() {
            return false;
        }
        self.wire_bend_horizontal = !self.wire_bend_horizontal;
        self.wire_bend_manual = true;
        cx.notify();
        true
    }

    /// Element name of the most recently placed element (for `L` repeat).
    pub fn last_placed(&self) -> Option<&str> {
        self.last_placed.as_deref()
    }

    /// Re-enters placement mode with the most recently placed element.
    /// Returns `false` when nothing has been placed yet.
    pub fn repeat_last_placement(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(tool) = repeat_placement_tool(self.last_placed.as_deref()) else {
            return false;
        };
        self.set_tool(tool, cx);
        true
    }

    /// Snapped world coordinates at the center of the viewport (used for
    /// double-click placement from the component tree).
    pub fn viewport_center_snapped(&self) -> (i64, i64) {
        let p = snap_point(self.camera.center);
        (p.x.round() as i64, p.y.round() as i64)
    }

    /// Element index currently picked as the pipette source, if any.
    pub fn pipette_source(&self) -> Option<usize> {
        self.pipette_source
    }

    /// Scrollbar geometry for the current camera and scene bounds.
    pub fn scrollbar_layout(&self) -> ScrollbarLayout {
        scrollbar_layout(&self.camera, self.scene.bbox)
    }

    /// Emits [`CanvasEvent::MergeWires`] when two selected wires are collinear
    /// and adjacent. Returns `true` when an event was emitted.
    pub fn merge_selected_wires(&mut self, cx: &mut Context<Self>) -> bool {
        if !edit_allowed(self.locked, self.running) {
            return false;
        }
        let Some((a, b)) = mergeable_wire_pair(&self.scene.wires, &self.selected_wires) else {
            return false;
        };
        cx.emit(CanvasEvent::MergeWires { a, b });
        cx.notify();
        true
    }

    pub fn set_show_grid(&mut self, show: bool, lines: bool, cx: &mut Context<Self>) {
        self.show_grid = show;
        self.grid_lines = lines;
        cx.notify();
    }

    pub fn set_selection(
        &mut self,
        elements: Vec<usize>,
        wires: Vec<usize>,
        cx: &mut Context<Self>,
    ) {
        self.selected_elements = elements;
        self.selected_wires = wires;
        self.clamp_selection();
        cx.notify();
    }

    /// Element or wire currently under the mouse pointer.
    pub fn hover_hit(&self) -> Option<Hit> {
        self.hover
    }

    /// True while a wire is being drawn (first point placed).
    pub fn is_wiring(&self) -> bool {
        self.wire_start.is_some()
    }

    pub fn set_element_levels(&mut self, levels: Vec<Option<u8>>, cx: &mut Context<Self>) {
        self.element_levels = levels;
        cx.notify();
    }

    /// Sets the current-flow animation phase (`None` stops the animation).
    pub fn set_flow_phase(&mut self, phase: Option<f32>, cx: &mut Context<Self>) {
        if self.flow_phase != phase {
            self.flow_phase = phase;
            cx.notify();
        }
    }

    pub fn set_wire_levels(&mut self, levels: Vec<Option<u8>>, cx: &mut Context<Self>) {
        self.wire_levels = levels;
        cx.notify();
    }

    /// Locks structural edits while the simulation is running; selection,
    /// panning, zooming and input toggles stay available.
    pub fn set_running(&mut self, running: bool, cx: &mut Context<Self>) {
        if self.running != running {
            self.running = running;
            if running {
                self.drag = None;
                self.wire_start = None;
                self.marquee = None;
                self.marquee_start = None;
                self.drag_preview = None;
            }
            cx.notify();
        }
    }

    /// Per-wire bit widths used by the `show_wire_width` overlay.
    pub fn set_wire_widths(&mut self, widths: Vec<Option<u32>>, cx: &mut Context<Self>) {
        self.wire_widths = widths;
        cx.notify();
    }

    /// Applies view preferences: font scaling (100–200%), wire width labels,
    /// IEEE vs DIN gate shapes, thin lines and macOS-style mouse modifiers.
    pub fn set_view_options(
        &mut self,
        font_scale: f32,
        show_wire_width: bool,
        ieee_shapes: bool,
        thin_lines: bool,
        mac_mouse: bool,
        cx: &mut Context<Self>,
    ) {
        let scale = font_scale.clamp(1.0, 2.0);
        if (self.font_scale - scale).abs() > f32::EPSILON
            || self.show_wire_width != show_wire_width
            || self.ieee_shapes != ieee_shapes
            || self.thin_lines != thin_lines
            || self.mac_mouse != mac_mouse
        {
            self.font_scale = scale;
            self.show_wire_width = show_wire_width;
            self.ieee_shapes = ieee_shapes;
            self.thin_lines = thin_lines;
            self.mac_mouse = mac_mouse;
            cx.notify();
        }
    }

    /// Editing preferences: grid snapping, wheel zoom and pin-name labels.
    /// Blocks canvas scroll/keys while an overlay, menu or dialog owns input.
    pub fn set_input_blocked(&mut self, blocked: bool, cx: &mut Context<Self>) {
        if self.input_blocked != blocked {
            self.input_blocked = blocked;
            cx.notify();
        }
    }

    pub fn set_edit_options(
        &mut self,
        snap_to_grid: bool,
        wheel_zoom: bool,
        show_pin_names: bool,
        cx: &mut Context<Self>,
    ) {
        if self.snap_to_grid != snap_to_grid
            || self.wheel_zoom != wheel_zoom
            || self.show_pin_names != show_pin_names
        {
            self.snap_to_grid = snap_to_grid;
            self.wheel_zoom = wheel_zoom;
            self.show_pin_names = show_pin_names;
            cx.notify();
        }
    }

    /// Tooltip text for the element, pin or wire currently under the pointer.
    pub fn hover_tooltip(&self) -> Option<String> {
        if self.context_menu.is_some() {
            return None;
        }
        match self.hover? {
            Hit::Element(index) => {
                let el = self.scene.element_by_index(index)?;
                let label = el.label();
                let name = if label.is_empty() {
                    el.element_name.clone()
                } else {
                    format!("{} ({})", el.element_name, label)
                };
                Some(
                    self.lang
                        .lang_code()
                        .t_fmt("canvas.hover_element", &[&name]),
                )
            }
            Hit::Pin { element, pin_index } => {
                let el = self.scene.element_by_index(element)?;
                let pin = el.pins.get(pin_index)?;
                let dir = match pin.dir {
                    digital_components::pins::PinDir::Input => {
                        digital_ui::i18n::t(self.lang, "canvas.pin_input")
                    }
                    digital_components::pins::PinDir::Output => {
                        digital_ui::i18n::t(self.lang, "canvas.pin_output")
                    }
                    digital_components::pins::PinDir::Both => {
                        digital_ui::i18n::t(self.lang, "canvas.pin_both")
                    }
                };
                Some(
                    self.lang
                        .lang_code()
                        .t_fmt("canvas.hover_pin", &[&pin.name, dir]),
                )
            }
            Hit::Wire(index) => {
                let &(a, b) = self.scene.wires.get(index)?;
                let bits = self
                    .wire_widths
                    .get(index)
                    .copied()
                    .flatten()
                    .map(|w| w.to_string())
                    .unwrap_or_else(|| "?".to_string());
                Some(self.lang.lang_code().t_fmt(
                    "canvas.hover_wire",
                    &[
                        &format!("({}, {})", a.x.round() as i64, a.y.round() as i64),
                        &format!("({}, {})", b.x.round() as i64, b.y.round() as i64),
                        &bits,
                    ],
                ))
            }
        }
    }

    pub fn zoom_in(&mut self, cx: &mut Context<Self>) {
        let anchor = Vec2::new(self.camera.viewport_w * 0.5, self.camera.viewport_h * 0.5);
        self.camera.zoom_at(anchor, 1.25);
        cx.notify();
    }

    pub fn zoom_out(&mut self, cx: &mut Context<Self>) {
        let anchor = Vec2::new(self.camera.viewport_w * 0.5, self.camera.viewport_h * 0.5);
        self.camera.zoom_at(anchor, 1.0 / 1.25);
        cx.notify();
    }

    pub fn fit(&mut self, cx: &mut Context<Self>) {
        self.pending_reset = false;
        if self.camera.viewport_w <= 0.0 || self.camera.viewport_h <= 0.0 {
            self.pending_fit = true;
        } else {
            self.camera.fit(self.scene.bbox, 40.0);
        }
        cx.notify();
    }

    /// Sets 100% zoom while keeping the circuit centered in the viewport.
    pub fn reset_zoom(&mut self, cx: &mut Context<Self>) {
        if self.camera.viewport_w <= 0.0 || self.camera.viewport_h <= 0.0 {
            self.pending_fit = false;
            self.pending_reset = true;
        } else {
            self.camera.zoom = 1.0;
            self.camera.center = self.scene.bbox.center();
        }
        cx.notify();
    }

    pub fn zoom(&self) -> f32 {
        self.camera.zoom
    }

    pub fn focus(&self, window: &mut Window, cx: &mut Context<Self>) {
        let handle = self.focus_handle(cx);
        window.focus(&handle, cx);
    }

    /// Enables or disables the circuit lock overlay. While locked, placement,
    /// wire creation and element dragging are ignored; selection, panning,
    /// zooming and simulation input toggles remain available.
    pub fn set_locked(&mut self, locked: bool, cx: &mut Context<Self>) {
        if self.locked == locked {
            return;
        }
        self.locked = locked;
        if locked {
            self.wire_start = None;
            self.wire_snap_pin = None;
            self.wire_bend_manual = false;
            self.marquee = None;
            self.marquee_start = None;
            self.drag = None;
            self.press_on_in = None;
            self.pending_click = None;
            self.pipette_source = None;
            self.drag_preview = None;
            self.scrollbar_active = None;
        }
        cx.notify();
    }

    pub fn is_locked(&self) -> bool {
        self.locked
    }

    /// Lock indicator metadata for shells that render their own badge.
    pub fn lock_indicator(&self) -> LockIndicator {
        LockIndicator {
            locked: self.locked,
            label_key: "canvas.locked",
        }
    }

    pub fn set_language(&mut self, lang: Language, cx: &mut Context<Self>) {
        if self.lang != lang {
            self.lang = lang;
            cx.notify();
        }
    }

    /// Highlights the given element indices (e.g. find matches). Indices that
    /// do not exist in the current scene are ignored.
    pub fn highlight_elements(&mut self, indices: Vec<usize>, cx: &mut Context<Self>) {
        let mut unique = Vec::with_capacity(indices.len());
        for idx in indices {
            if self.scene.element_by_index(idx).is_some() && !unique.contains(&idx) {
                unique.push(idx);
            }
        }
        self.highlighted_elements = unique;
        if let Some(current) = self.highlight_current
            && !self.highlighted_elements.contains(&current)
        {
            self.highlight_current = None;
        }
        cx.notify();
    }

    /// Marks the current find match (drawn with the warning accent). The
    /// element is added to the highlighted set when it exists.
    pub fn set_highlight_current(&mut self, index: Option<usize>, cx: &mut Context<Self>) {
        let next = index.filter(|idx| self.scene.element_by_index(*idx).is_some());
        if let Some(idx) = next
            && !self.highlighted_elements.contains(&idx)
        {
            self.highlighted_elements.push(idx);
        }
        if self.highlight_current != next {
            self.highlight_current = next;
            cx.notify();
        }
    }

    pub fn clear_highlights(&mut self, cx: &mut Context<Self>) {
        if !self.highlighted_elements.is_empty() || self.highlight_current.is_some() {
            self.highlighted_elements.clear();
            self.highlight_current = None;
            cx.notify();
        }
    }

    pub fn highlighted_elements(&self) -> &[usize] {
        &self.highlighted_elements
    }

    pub fn highlight_current(&self) -> Option<usize> {
        self.highlight_current
    }

    /// Centers the camera on a world-space point.
    pub fn center_on(&mut self, world: Vec2, cx: &mut Context<Self>) {
        if world.is_finite() {
            self.camera.center = world;
            cx.notify();
        }
    }

    /// Centers the camera on the body of element `element_index`. Returns
    /// `false` when the element is not in the current scene.
    pub fn center_on_element(&mut self, element_index: usize, cx: &mut Context<Self>) -> bool {
        let Some(element) = self.scene.element_by_index(element_index) else {
            return false;
        };
        self.camera.center = element.body.center();
        cx.notify();
        true
    }

    /// Current camera (including viewport size).
    pub fn camera(&self) -> Camera {
        self.camera
    }

    /// Replaces the camera center/zoom while keeping the current viewport.
    pub fn set_camera(&mut self, camera: Camera, cx: &mut Context<Self>) {
        self.camera.center = camera.center;
        self.camera.zoom = camera.zoom.clamp(Camera::MIN_ZOOM, Camera::MAX_ZOOM);
        cx.notify();
    }

    /// Restores a saved view (`center`, `zoom`) while keeping the viewport.
    pub fn restore_view(&mut self, center: Vec2, zoom: f32, cx: &mut Context<Self>) {
        if apply_view_state(&mut self.camera, center, zoom) {
            cx.notify();
        }
    }

    /// Current `(center, zoom)` pair for view bookmarks.
    pub fn camera_state(&self) -> (Vec2, f32) {
        (self.camera.center, self.camera.zoom)
    }

    fn clamp_selection(&mut self) {
        let elements = &self.scene.elements;
        self.selected_elements
            .retain(|idx| elements.iter().any(|el| el.index == *idx));
        let wire_len = self.scene.wires.len();
        self.selected_wires.retain(|&i| i < wire_len);
    }

    fn clamp_highlights(&mut self) {
        let elements = &self.scene.elements;
        self.highlighted_elements
            .retain(|idx| elements.iter().any(|el| el.index == *idx));
        if let Some(current) = self.highlight_current
            && !self.highlighted_elements.contains(&current)
        {
            self.highlight_current = None;
        }
    }

    fn local_pos(&self, p: Point<Pixels>) -> Vec2 {
        let m = self.metrics.borrow();
        Vec2::new(p.x.as_f32() - m.origin_x, p.y.as_f32() - m.origin_y)
    }

    fn emit_selection(&self, cx: &mut Context<Self>) {
        cx.emit(CanvasEvent::SelectionChanged {
            elements: self.selected_elements.clone(),
            wires: self.selected_wires.clone(),
        });
    }

    fn on_scroll_wheel(&mut self, ev: &ScrollEvent, _window: &mut Window, cx: &mut Context<Self>) {
        if self.input_blocked {
            return;
        }
        let (dx, dy) = match ev.delta {
            ScrollDelta::Pixels(p) => (p.x.as_f32(), p.y.as_f32()),
            ScrollDelta::Lines(p) => (p.x * 40.0, p.y * 40.0),
        };
        let local = self.local_pos(ev.position);
        if ev.modifiers.control && self.wheel_zoom {
            let factor = (dy * 0.002).exp();
            self.camera.zoom_at(local, factor);
        } else if ev.modifiers.shift {
            self.camera.pan_by_pixels(dy, dx);
        } else if dy.abs() > f32::EPSILON {
            if self.wheel_zoom {
                let factor = (dy * 0.0018).exp();
                self.camera.zoom_at(local, factor);
            } else {
                self.camera.pan_by_pixels(0.0, dy);
            }
        } else if dx.abs() > f32::EPSILON {
            self.camera.pan_by_pixels(dx, 0.0);
        }
        crate::audit::log(&format!("zoom {:.4}", self.camera.zoom));
        cx.notify();
    }

    fn on_mouse_down(&mut self, ev: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.focus_handle, cx);
        let local = self.local_pos(ev.position);
        let world = self.camera.screen_to_world(local);
        self.mouse_world = world;

        if self.context_menu.take().is_some() {
            self.ctx_hover = None;
            cx.notify();
        }
        if ev.button == MouseButton::Right || ev.button == MouseButton::Middle {
            self.drag = Some(DragState::Pan {
                last_screen: local,
                start_screen: local,
                moved: false,
                button: ev.button,
            });
            cx.notify();
            return;
        }
        if ev.button != MouseButton::Left {
            return;
        }

        let layout = scrollbar_layout(&self.camera, self.scene.bbox);
        if let Some((axis, grab_offset)) = scrollbar_hit(&layout, local) {
            self.drag = Some(DragState::Scrollbar { axis, grab_offset });
            self.scrollbar_active = Some(axis);
            cx.notify();
            return;
        }

        match self.tool.clone() {
            CanvasTool::Place(name) => {
                if !edit_allowed(self.locked, self.running) {
                    return;
                }
                self.last_placed = Some(name);
                if let Some(ev) = place_at_event(&self.tool, world, self.snap_to_grid) {
                    cx.emit(ev);
                }
                let keep = if self.mac_mouse {
                    ev.modifiers.shift
                } else {
                    ev.modifiers.control
                };
                if !keep {
                    cx.emit(CanvasEvent::CancelMode);
                }
            }
            CanvasTool::Wire => {
                self.wire_click_at(local, world, cx);
            }
            CanvasTool::Pipette(mode) => {
                if !edit_allowed(self.locked, self.running) {
                    return;
                }
                let hit = match self.scene.hit_test_screen(local, &self.camera) {
                    Some(Hit::Pin { element, .. }) | Some(Hit::Element(element)) => Some(element),
                    _ => None,
                };
                let (next_source, event) = pipette_click(mode, self.pipette_source, hit);
                self.pipette_source = next_source;
                if let Some(ev) = event {
                    cx.emit(ev);
                    cx.emit(CanvasEvent::CancelMode);
                }
                cx.notify();
            }
            CanvasTool::Select => {
                let modifier = if self.mac_mouse {
                    ev.modifiers.shift
                } else {
                    ev.modifiers.control || ev.modifiers.shift
                };
                self.marquee_square = modifier;
                if self.wire_start.is_some() && !modifier {
                    self.wire_click_at(local, world, cx);
                    return;
                }
                if !modifier && edit_allowed(self.locked, self.running) {
                    if let Some((_, _, endpoint)) =
                        nearest_wire_endpoint(&self.scene.wires, world, self.camera.zoom)
                    {
                        let press_pin = pin_at_point(&self.scene, endpoint);
                        self.drag = Some(DragState::WirePoint {
                            from: endpoint,
                            current: endpoint,
                            moved: false,
                            snap_pin: None,
                            press_pin,
                        });
                        self.pending_click = Some((local, world, modifier, ev.click_count));
                        cx.notify();
                        return;
                    }
                    if let Some(Hit::Pin { element, pin_index }) =
                        self.scene.hit_test_screen(local, &self.camera)
                        && let Some(pos) = self
                            .scene
                            .element_by_index(element)
                            .and_then(|el| el.pin_world_pos(pin_index))
                    {
                        self.wire_start = Some(pos);
                        self.wire_snap_pin = Some((element, pin_index));
                        self.wire_bend_manual = false;
                        self.wire_bend_horizontal = true;
                        self.wire_press = Some((local, world));
                        self.wire_press_moved = false;
                        cx.notify();
                        return;
                    }
                }
                self.select_mouse_down(local, world, modifier, ev.click_count, cx)
            }
        }
    }

    fn wire_click_at(&mut self, local: Vec2, world: Vec2, cx: &mut Context<Self>) {
        if !edit_allowed(self.locked, self.running) {
            return;
        }
        let (target, snap_pin) = wire_target(&self.scene, world, self.camera.zoom);
        if let Some(start) = self.wire_start.take() {
            let first_horizontal = if self.wire_bend_manual {
                self.wire_bend_horizontal
            } else {
                auto_first_horizontal(start, target)
            };
            let events = wire_click_events(start, target, self.wire_mode, first_horizontal);
            let mut added = false;
            for ev in events {
                if let CanvasEvent::AddWire { p1, p2 } = &ev
                    && p1 != p2
                {
                    added = true;
                }
                cx.emit(ev);
            }
            let end_on_pin = snap_pin.is_some();
            let end_on_wire = matches!(
                self.scene.hit_test_screen(local, &self.camera),
                Some(Hit::Wire(_))
            );
            if added && (end_on_pin || end_on_wire) {
                self.wire_start = None;
                self.wire_bend_manual = false;
                self.wire_snap_pin = None;
                cx.emit(CanvasEvent::CancelMode);
            } else if added {
                self.wire_start = Some(target);
                self.wire_bend_manual = false;
                self.wire_bend_horizontal = true;
                self.wire_snap_pin = snap_pin;
            } else {
                self.wire_start = None;
                self.wire_bend_manual = false;
                self.wire_snap_pin = None;
            }
        } else {
            self.wire_start = Some(target);
            self.wire_bend_manual = false;
            self.wire_bend_horizontal = true;
            self.wire_snap_pin = snap_pin;
        }
        cx.notify();
    }

    fn select_mouse_down(
        &mut self,
        local: Vec2,
        world: Vec2,
        shift: bool,
        click_count: usize,
        cx: &mut Context<Self>,
    ) {
        self.press_on_in = None;
        self.press_on_switch = None;
        if !shift
            && edit_allowed(self.locked, self.running)
            && let Some(Hit::Wire(wi)) = self.scene.hit_test_screen(local, &self.camera)
        {
            self.drag = Some(DragState::WireMove {
                wire: wi,
                start_world: world,
                current_world: world,
                moved: false,
            });
            self.pending_click = Some((local, world, shift, click_count));
            cx.notify();
            return;
        }
        self.select_click_at(local, world, shift, click_count, cx);
    }

    fn select_click_at(
        &mut self,
        local: Vec2,
        world: Vec2,
        shift: bool,
        click_count: usize,
        cx: &mut Context<Self>,
    ) {
        self.press_on_in = None;
        let element_hits: Vec<usize> = self
            .scene
            .hit_test_all_screen(local, &self.camera)
            .into_iter()
            .filter_map(|h| match h {
                Hit::Element(i) => Some(i),
                _ => None,
            })
            .collect();
        if element_hits.len() >= 2 {
            cx.emit(CanvasEvent::PickElement {
                candidates: element_hits,
            });
            cx.notify();
            return;
        }
        match self.scene.hit_test_screen(local, &self.camera) {
            Some(Hit::Pin { element, .. }) | Some(Hit::Element(element)) => {
                let element_name = self
                    .scene
                    .element_by_index(element)
                    .map(|el| el.element_name.clone())
                    .unwrap_or_default();
                let is_in = element_name == "In";
                let is_switch = element_name == "Switch";
                if shift {
                    if let Some(pos) = self.selected_elements.iter().position(|&i| i == element) {
                        self.selected_elements.remove(pos);
                    } else {
                        self.selected_elements.push(element);
                    }
                    self.selected_wires.clear();
                    self.emit_selection(cx);
                } else if !self.selected_elements.contains(&element) {
                    self.selected_elements = vec![element];
                    self.selected_wires.clear();
                    self.emit_selection(cx);
                }
                if is_in {
                    self.press_on_in = Some(element);
                }
                if is_switch {
                    self.press_on_switch = Some(element);
                }
                let indices = self.selected_elements.clone();
                self.drag = Some(DragState::Move {
                    indices,
                    start_world: world,
                    current_world: world,
                    moved: false,
                });
            }
            Some(Hit::Wire(wi)) => {
                if edit_allowed(self.locked, self.running) {
                    if click_count >= 2
                        && self.selected_wires.contains(&wi)
                        && let Some((a, b)) =
                            mergeable_wire_pair(&self.scene.wires, &self.selected_wires)
                    {
                        cx.emit(CanvasEvent::MergeWires { a, b });
                        cx.notify();
                        return;
                    }
                    let (p1, p2) = self.scene.wires[wi];
                    let selected = self.selected_wires.contains(&wi);
                    let near_mid = near_wire_midpoint(p1, p2, world, self.camera.zoom);
                    if let Some(trigger) = wire_split_trigger(selected, click_count, near_mid) {
                        let point = match trigger {
                            SplitTrigger::ClickPoint => split_point_for_wire(
                                (p1.x.round() as i64, p1.y.round() as i64),
                                (p2.x.round() as i64, p2.y.round() as i64),
                                world,
                                true,
                            ),
                            SplitTrigger::Midpoint => split_point_for_wire(
                                (p1.x.round() as i64, p1.y.round() as i64),
                                (p2.x.round() as i64, p2.y.round() as i64),
                                Vec2::new((p1.x + p2.x) * 0.5, (p1.y + p2.y) * 0.5),
                                false,
                            ),
                        };
                        cx.emit(CanvasEvent::SplitWire { wire: wi, point });
                        cx.notify();
                        return;
                    }
                }
                if shift {
                    if let Some(pos) = self.selected_wires.iter().position(|&i| i == wi) {
                        self.selected_wires.remove(pos);
                    } else {
                        self.selected_wires.push(wi);
                    }
                } else {
                    self.selected_elements.clear();
                    self.selected_wires = vec![wi];
                }
                self.emit_selection(cx);
            }
            None => {
                if !shift {
                    self.selected_elements.clear();
                    self.selected_wires.clear();
                    self.emit_selection(cx);
                }
                self.marquee_start = Some(world);
                self.marquee = Some(Rect::from_two(world, world));
            }
        }
        cx.notify();
    }

    fn on_mouse_move(&mut self, ev: &MouseMoveEvent, _window: &mut Window, cx: &mut Context<Self>) {
        let local = self.local_pos(ev.position);
        let world = self.camera.screen_to_world(local);
        self.mouse_world = world;
        self.hover_screen = local;

        match &mut self.drag {
            Some(DragState::Pan {
                last_screen,
                start_screen,
                moved,
                ..
            }) => {
                if (local.x - start_screen.x).abs() > 3.0 || (local.y - start_screen.y).abs() > 3.0
                {
                    *moved = true;
                }
                let dx = local.x - last_screen.x;
                let dy = local.y - last_screen.y;
                last_screen.x = local.x;
                last_screen.y = local.y;
                self.camera.pan_by_pixels(dx, dy);
            }
            Some(DragState::Move {
                start_world,
                current_world,
                moved,
                ..
            }) => {
                *current_world = world;
                if (world.x - start_world.x).abs() > DRAG_THRESHOLD_PX
                    || (world.y - start_world.y).abs() > DRAG_THRESHOLD_PX
                {
                    *moved = true;
                    self.press_on_in = None;
                }
            }
            Some(DragState::WirePoint {
                from,
                current,
                moved,
                snap_pin,
                ..
            }) => {
                let from = *from;
                let (target, pin) = wire_target(&self.scene, world, self.camera.zoom);
                *current = target;
                *snap_pin = pin;
                if (world.x - from.x).abs() > DRAG_THRESHOLD_PX
                    || (world.y - from.y).abs() > DRAG_THRESHOLD_PX
                {
                    *moved = true;
                }
                self.wire_snap_pin = pin;
            }
            Some(DragState::WireMove {
                start_world,
                current_world,
                moved,
                ..
            }) => {
                *current_world = world;
                if (world.x - start_world.x).abs() > DRAG_THRESHOLD_PX
                    || (world.y - start_world.y).abs() > DRAG_THRESHOLD_PX
                {
                    *moved = true;
                }
            }
            Some(DragState::Scrollbar { axis, grab_offset }) => {
                let axis = *axis;
                let grab = *grab_offset;
                let layout = scrollbar_layout(&self.camera, self.scene.bbox);
                if let Some(center) =
                    scrollbar_drag_center(&self.camera, &layout, axis, local, grab)
                {
                    self.camera.center = center;
                }
            }
            None => {
                if let Some((press_screen, _)) = self.wire_press
                    && ((local.x - press_screen.x).abs() > DRAG_THRESHOLD_PX
                        || (local.y - press_screen.y).abs() > DRAG_THRESHOLD_PX)
                {
                    self.wire_press_moved = true;
                }
                if let Some(start) = self.marquee_start {
                    let end = if self.marquee_square {
                        square_marquee_end(start, world)
                    } else {
                        world
                    };
                    self.marquee = Some(Rect::from_two(start, end));
                } else {
                    let layout = scrollbar_layout(&self.camera, self.scene.bbox);
                    if let Some((axis, _)) = scrollbar_hit(&layout, local) {
                        self.scrollbar_hover = Some(axis);
                        self.hover = None;
                    } else {
                        self.scrollbar_hover = None;
                        self.hover = self.scene.hit_test_screen(local, &self.camera);
                    }
                    if matches!(self.tool, CanvasTool::Wire | CanvasTool::Select)
                        || self.wire_start.is_some()
                    {
                        let (target, pin) = wire_target(&self.scene, world, self.camera.zoom);
                        self.wire_snap_pin = pin;
                        if let Some(start) = self.wire_start
                            && !self.wire_bend_manual
                        {
                            self.wire_bend_horizontal = auto_first_horizontal(start, target);
                        }
                    } else {
                        self.wire_snap_pin = None;
                    }
                }
            }
        }
        cx.notify();
    }

    fn on_mouse_up(&mut self, ev: &MouseUpEvent, _window: &mut Window, cx: &mut Context<Self>) {
        let local = self.local_pos(ev.position);
        let world = self.camera.screen_to_world(local);
        if ev.button == MouseButton::Right || ev.button == MouseButton::Middle {
            if let Some(DragState::Pan {
                moved,
                button,
                start_screen,
                ..
            }) = self.drag.take()
                && button == MouseButton::Right
                && !moved
            {
                let hit = self.scene.hit_test_screen(start_screen, &self.camera);
                match hit {
                    Some(Hit::Element(i)) | Some(Hit::Pin { element: i, .. }) => {
                        self.selected_elements = vec![i];
                        self.selected_wires.clear();
                        self.emit_selection(cx);
                    }
                    Some(Hit::Wire(w)) => {
                        self.selected_elements.clear();
                        self.selected_wires = vec![w];
                        self.emit_selection(cx);
                    }
                    None => {}
                }
                self.context_menu = Some(ContextMenuState {
                    screen: start_screen,
                    hit,
                });
            }
            cx.notify();
            return;
        }
        if ev.button != MouseButton::Left {
            return;
        }
        match self.drag.take() {
            Some(DragState::Move {
                indices,
                start_world,
                current_world,
                moved,
            }) => {
                if moved {
                    if edit_allowed(self.locked, self.running) {
                        let raw_dx = (current_world.x - start_world.x).round() as i64;
                        let raw_dy = (current_world.y - start_world.y).round() as i64;
                        let (dx, dy) = if self.snap_to_grid {
                            snap_delta(raw_dx, raw_dy)
                        } else {
                            (raw_dx, raw_dy)
                        };
                        if dx != 0 || dy != 0 {
                            let wires = self.scene.wire_attachments(&indices);
                            cx.emit(CanvasEvent::MoveElements {
                                indices,
                                wires,
                                dx,
                                dy,
                            });
                        }
                    }
                } else if let Some(idx) = self.press_on_in.take() {
                    cx.emit(CanvasEvent::ToggleInput(idx));
                } else if let Some(idx) = self.press_on_switch.take() {
                    cx.emit(CanvasEvent::ToggleSwitch(idx));
                }
            }
            Some(DragState::WirePoint {
                from,
                current,
                moved,
                press_pin,
                ..
            }) => {
                self.wire_snap_pin = None;
                if moved {
                    self.pending_click = None;
                    if edit_allowed(self.locked, self.running) {
                        let from_i = (from.x.round() as i64, from.y.round() as i64);
                        let to_i = (current.x.round() as i64, current.y.round() as i64);
                        if from_i != to_i {
                            cx.emit(CanvasEvent::MoveWirePoint {
                                from: from_i,
                                to: to_i,
                            });
                        }
                    }
                } else if let Some((element, pin_index)) = press_pin {
                    self.pending_click = None;
                    if let Some(pos) = self
                        .scene
                        .element_by_index(element)
                        .and_then(|el| el.pin_world_pos(pin_index))
                    {
                        self.wire_start = Some(pos);
                        self.wire_snap_pin = Some((element, pin_index));
                        self.wire_bend_manual = false;
                        self.wire_bend_horizontal = true;
                        self.wire_press = None;
                        self.wire_press_moved = false;
                    }
                } else if let Some((local, world, shift, click_count)) = self.pending_click.take() {
                    self.select_click_at(local, world, shift, click_count, cx);
                    if let Some(DragState::Move { .. }) = self.drag.take()
                        && let Some(idx) = self.press_on_in.take()
                    {
                        cx.emit(CanvasEvent::ToggleInput(idx));
                    }
                }
            }
            Some(DragState::WireMove {
                wire,
                start_world,
                current_world,
                moved,
                ..
            }) => {
                if moved {
                    self.pending_click = None;
                    if edit_allowed(self.locked, self.running) {
                        let raw_dx = (current_world.x - start_world.x).round() as i64;
                        let raw_dy = (current_world.y - start_world.y).round() as i64;
                        let (dx, dy) = if self.snap_to_grid {
                            snap_delta(raw_dx, raw_dy)
                        } else {
                            (raw_dx, raw_dy)
                        };
                        if dx != 0 || dy != 0 {
                            cx.emit(CanvasEvent::MoveWire { wire, dx, dy });
                        }
                    }
                } else if let Some((local, world, shift, click_count)) = self.pending_click.take() {
                    self.select_click_at(local, world, shift, click_count, cx);
                }
            }
            Some(DragState::Scrollbar { .. }) => {
                self.scrollbar_active = None;
            }
            Some(DragState::Pan { .. }) | None => {}
        }
        self.press_on_in = None;
        self.press_on_switch = None;
        if self.wire_press.take().is_some() {
            if self.wire_press_moved && self.wire_start.is_some() {
                self.wire_click_at(local, world, cx);
            }
            self.wire_press_moved = false;
        }
        self.marquee_square = false;
        if let (Some(start), Some(rect)) = (self.marquee_start.take(), self.marquee.take()) {
            let r = Rect::from_two(start, rect.min());
            if r.w > 1.0 || r.h > 1.0 {
                let sel = self.scene.box_select(r, BoxSelectMode::Contain);
                self.selected_elements = sel.elements;
                self.selected_wires = sel.wires;
            } else {
                self.selected_elements.clear();
                self.selected_wires.clear();
            }
            self.emit_selection(cx);
        }
        cx.notify();
    }

    fn on_key_down(&mut self, ev: &KeyDownEvent, _window: &mut Window, cx: &mut Context<Self>) {
        if self.input_blocked {
            return;
        }
        let key = ev.keystroke.key.as_str();
        if key == "escape" {
            if self.context_menu.take().is_some() {
                cx.stop_propagation();
                cx.notify();
                return;
            }
            let interacting = self.wire_start.is_some()
                || self.marquee.is_some()
                || self.marquee_start.is_some()
                || self.drag.is_some()
                || self.pipette_source.is_some()
                || self.drag_preview.is_some()
                || !matches!(self.tool, CanvasTool::Select);
            if interacting {
                self.wire_start = None;
                self.wire_snap_pin = None;
                self.wire_bend_manual = false;
                self.wire_press = None;
                self.wire_press_moved = false;
                self.marquee = None;
                self.marquee_start = None;
                self.drag = None;
                self.pending_click = None;
                self.pipette_source = None;
                self.drag_preview = None;
                self.scrollbar_active = None;
                cx.stop_propagation();
                cx.emit(CanvasEvent::CancelMode);
                cx.notify();
            }
            return;
        }
        if matches!(self.tool, CanvasTool::Wire) {
            if key == "d" {
                self.wire_mode = match self.wire_mode {
                    WireMode::Rect => WireMode::Diag,
                    WireMode::Diag => WireMode::Rect,
                };
                cx.stop_propagation();
                cx.notify();
                return;
            }
            if key == "f" && self.wire_start.is_some() {
                self.wire_bend_horizontal = !self.wire_bend_horizontal;
                self.wire_bend_manual = true;
                cx.stop_propagation();
                cx.notify();
                return;
            }
        }
        if key == "m" && matches!(self.tool, CanvasTool::Select) && self.merge_selected_wires(cx) {
            cx.stop_propagation();
        }
        if key == "s"
            && matches!(self.tool, CanvasTool::Select)
            && edit_allowed(self.locked, self.running)
            && let Some(Hit::Wire(wi)) = self.scene.hit_test(self.mouse_world, self.camera.zoom)
        {
            let (p1, p2) = self.scene.wires[wi];
            let point = split_point_for_wire(
                (p1.x.round() as i64, p1.y.round() as i64),
                (p2.x.round() as i64, p2.y.round() as i64),
                self.mouse_world,
                true,
            );
            cx.emit(CanvasEvent::SplitWire { wire: wi, point });
            cx.stop_propagation();
            cx.notify();
        }
    }

    fn on_library_drag_move(
        &mut self,
        ev: &DragMoveEvent<LibraryDragItem>,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !edit_allowed(self.locked, self.running) {
            self.drag_preview = None;
            cx.notify();
            return;
        }
        let origin = Vec2::new(ev.bounds.origin.x.as_f32(), ev.bounds.origin.y.as_f32());
        let size = Vec2::new(
            ev.bounds.size.width.as_f32(),
            ev.bounds.size.height.as_f32(),
        );
        let local = Vec2::new(
            ev.event.position.x.as_f32() - origin.x,
            ev.event.position.y.as_f32() - origin.y,
        );
        if local.x >= 0.0 && local.y >= 0.0 && local.x <= size.x && local.y <= size.y {
            let world = snap_point(self.camera.screen_to_world(local));
            self.drag_preview = Some((ev.drag(cx).element_name.clone(), world));
        } else {
            self.drag_preview = None;
        }
        cx.notify();
    }

    fn on_library_drop(
        &mut self,
        item: &LibraryDragItem,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !edit_allowed(self.locked, self.running) {
            self.drag_preview = None;
            cx.notify();
            return;
        }
        let world = self
            .drag_preview
            .take()
            .map(|(_, world)| world)
            .unwrap_or_else(|| snap_point(self.camera.center));
        self.last_placed = Some(item.element_name.clone());
        cx.emit(drop_place_event(item, world));
        cx.notify();
    }
}

/// Constrains a marquee drag to a square (Java `CircuitComponent.dragged`
/// with the click modifier held).
fn square_marquee_end(start: Vec2, end: Vec2) -> Vec2 {
    let dx = end.x - start.x;
    let dy = end.y - start.y;
    let ax = dx.abs();
    let ay = dy.abs();
    if (ax - ay).abs() < f32::EPSILON {
        return end;
    }
    let (nx, ny) = if ax > ay {
        (dx, if dy >= 0.0 { ax } else { -ax })
    } else {
        (if dx >= 0.0 { ay } else { -ay }, dy)
    };
    Vec2::new(start.x + nx, start.y + ny)
}

fn snap_delta(dx: i64, dy: i64) -> (i64, i64) {
    let g = digital_scene::GRID as i64;
    if g <= 0 {
        return (dx, dy);
    }
    (
        (dx as f32 / g as f32).round() as i64 * g,
        (dy as f32 / g as f32).round() as i64 * g,
    )
}

fn edit_allowed(locked: bool, running: bool) -> bool {
    !locked && !running
}

fn canvas_cursor(
    tool: &CanvasTool,
    dragging_pan: bool,
    locked: bool,
    hover: Option<Hit>,
    wire_active: bool,
) -> CursorStyle {
    if dragging_pan {
        CursorStyle::ClosedHand
    } else if locked && !matches!(tool, CanvasTool::Select) {
        CursorStyle::OperationNotAllowed
    } else {
        match tool {
            CanvasTool::Select => {
                if wire_active || matches!(hover, Some(Hit::Pin { .. })) {
                    CursorStyle::Crosshair
                } else if matches!(hover, Some(Hit::Element(_))) {
                    CursorStyle::OpenHand
                } else {
                    CursorStyle::Arrow
                }
            }
            CanvasTool::Wire | CanvasTool::Place(_) | CanvasTool::Pipette(_) => {
                CursorStyle::Crosshair
            }
        }
    }
}

fn auto_first_horizontal(start: Vec2, end: Vec2) -> bool {
    (end.x - start.x).abs() >= (end.y - start.y).abs()
}

fn wire_bend_point(start: Vec2, end: Vec2, first_horizontal: bool) -> Vec2 {
    if first_horizontal {
        Vec2::new(end.x, start.y)
    } else {
        Vec2::new(start.x, end.y)
    }
}

fn wire_segments(
    start: Vec2,
    end: Vec2,
    mode: WireMode,
    first_horizontal: bool,
) -> Vec<(Vec2, Vec2)> {
    if start == end {
        return Vec::new();
    }
    match mode {
        WireMode::Diag => vec![(start, end)],
        WireMode::Rect => {
            if start.x == end.x || start.y == end.y {
                return vec![(start, end)];
            }
            let bend = wire_bend_point(start, end, first_horizontal);
            let mut out = Vec::new();
            if start != bend {
                out.push((start, bend));
            }
            if bend != end {
                out.push((bend, end));
            }
            out
        }
    }
}

fn wire_click_events(
    start: Vec2,
    end: Vec2,
    mode: WireMode,
    first_horizontal: bool,
) -> Vec<CanvasEvent> {
    wire_segments(start, end, mode, first_horizontal)
        .into_iter()
        .filter_map(|(a, b)| {
            let p1 = (a.x.round() as i64, a.y.round() as i64);
            let p2 = (b.x.round() as i64, b.y.round() as i64);
            (p1 != p2).then_some(CanvasEvent::AddWire { p1, p2 })
        })
        .collect()
}

fn nearest_pin(
    scene: &Schematic,
    world: Vec2,
    zoom: f32,
    radius_px: f32,
) -> Option<(usize, usize, Vec2)> {
    let z = if zoom.is_finite() && zoom > 1e-6 {
        zoom
    } else {
        1.0
    };
    let radius = radius_px / z;
    let mut best: Option<(f32, usize, usize, Vec2)> = None;
    for el in &scene.elements {
        for (pin_index, pin) in el.pins.iter().enumerate() {
            let pos = Vec2::new(pin.pos.0 as f32, pin.pos.1 as f32);
            let d = world.distance(pos);
            if d > radius {
                continue;
            }
            let better = match best {
                Some((bd, be, bp, _)) => {
                    d < bd - 1e-4
                        || ((d - bd).abs() <= 1e-4
                            && (el.index < be || (el.index == be && pin_index < bp)))
                }
                None => true,
            };
            if better {
                best = Some((d, el.index, pin_index, pos));
            }
        }
    }
    best.map(|(_, element, pin_index, pos)| (element, pin_index, pos))
}

fn wire_target(scene: &Schematic, world: Vec2, zoom: f32) -> (Vec2, Option<(usize, usize)>) {
    if let Some((element, pin_index, pos)) = nearest_pin(scene, world, zoom, WIRE_SNAP_RADIUS_PX) {
        (pos, Some((element, pin_index)))
    } else {
        (snap_point(world), None)
    }
}

fn nearest_wire_endpoint(
    wires: &[(Vec2, Vec2)],
    world: Vec2,
    zoom: f32,
) -> Option<(usize, Endpoint, Vec2)> {
    let z = if zoom.is_finite() && zoom > 1e-6 {
        zoom
    } else {
        1.0
    };
    let radius = WIRE_ENDPOINT_RADIUS_PX / z;
    let mut best: Option<(f32, usize, Endpoint, Vec2)> = None;
    for (wi, &(a, b)) in wires.iter().enumerate() {
        for (which, pos) in [(Endpoint::P1, a), (Endpoint::P2, b)] {
            let d = world.distance(pos);
            if d > radius {
                continue;
            }
            let better = match best {
                Some((bd, bw, be, _)) => {
                    d < bd - 1e-4
                        || ((d - bd).abs() <= 1e-4
                            && (wi < bw || (wi == bw && (which as u8) < (be as u8))))
                }
                None => true,
            };
            if better {
                best = Some((d, wi, which, pos));
            }
        }
    }
    best.map(|(_, wire, which, pos)| (wire, which, pos))
}

fn wire_midpoint(p1: (i64, i64), p2: (i64, i64)) -> (i64, i64) {
    ((p1.0 + p2.0) / 2, (p1.1 + p2.1) / 2)
}

fn project_point_to_segment(p: Vec2, a: Vec2, b: Vec2) -> Vec2 {
    let ab = b - a;
    let len_sq = ab.length_sq();
    if len_sq <= 1e-9 {
        return a;
    }
    let t = ((p - a).dot(ab) / len_sq).clamp(0.0, 1.0);
    a + ab * t
}

fn split_point_for_wire(p1: (i64, i64), p2: (i64, i64), click: Vec2, snap: bool) -> (i64, i64) {
    let a = Vec2::new(p1.0 as f32, p1.1 as f32);
    let b = Vec2::new(p2.0 as f32, p2.1 as f32);
    let proj = project_point_to_segment(click, a, b);
    let mut x = proj.x.round() as i64;
    let mut y = proj.y.round() as i64;
    if snap {
        let g = digital_scene::GRID as i64;
        if g > 0 {
            x = (x as f32 / g as f32).round() as i64 * g;
            y = (y as f32 / g as f32).round() as i64 * g;
        }
    }
    if p1.1 == p2.1 {
        y = p1.1;
        x = x.clamp(p1.0.min(p2.0), p1.0.max(p2.0));
    } else if p1.0 == p2.0 {
        x = p1.0;
        y = y.clamp(p1.1.min(p2.1), p1.1.max(p2.1));
    } else {
        x = x.clamp(p1.0.min(p2.0), p1.0.max(p2.0));
        y = y.clamp(p1.1.min(p2.1), p1.1.max(p2.1));
    }
    if (x, y) == p1 || (x, y) == p2 {
        let mid = wire_midpoint(p1, p2);
        if mid != p1 && mid != p2 {
            return mid;
        }
    }
    (x, y)
}

fn near_wire_midpoint(p1: Vec2, p2: Vec2, world: Vec2, zoom: f32) -> bool {
    let z = if zoom.is_finite() && zoom > 1e-6 {
        zoom
    } else {
        1.0
    };
    let mid = Vec2::new((p1.x + p2.x) * 0.5, (p1.y + p2.y) * 0.5);
    world.distance(mid) <= WIRE_MIDPOINT_RADIUS_PX / z
}

fn wire_split_trigger(
    selected: bool,
    click_count: usize,
    near_midpoint: bool,
) -> Option<SplitTrigger> {
    if click_count >= 2 {
        Some(SplitTrigger::ClickPoint)
    } else if selected && near_midpoint {
        Some(SplitTrigger::Midpoint)
    } else {
        None
    }
}

fn pin_at_point(scene: &Schematic, point: Vec2) -> Option<(usize, usize)> {
    let key = (point.x.round() as i64, point.y.round() as i64);
    for el in &scene.elements {
        for (pin_index, pin) in el.pins.iter().enumerate() {
            if pin.pos == key {
                return Some((el.index, pin_index));
            }
        }
    }
    None
}

fn wire_point_preview(wires: &[(Vec2, Vec2)], from: Vec2, to: Vec2) -> Vec<(Vec2, Vec2)> {
    wires
        .iter()
        .filter_map(|&(a, b)| {
            let na = if a == from { to } else { a };
            let nb = if b == from { to } else { b };
            (na != a || nb != b).then_some((na, nb))
        })
        .collect()
}

fn wire_move_preview(wires: &[(Vec2, Vec2)], wire: usize, dx: f32, dy: f32) -> Vec<(Vec2, Vec2)> {
    let Some(&(a, b)) = wires.get(wire) else {
        return Vec::new();
    };
    let delta = Vec2::new(dx, dy);
    wires
        .iter()
        .enumerate()
        .filter_map(|(i, &(p1, p2))| {
            let s1 = i == wire || p1 == a || p1 == b;
            let s2 = i == wire || p2 == a || p2 == b;
            let np1 = if s1 { p1 + delta } else { p1 };
            let np2 = if s2 { p2 + delta } else { p2 };
            (np1 != p1 || np2 != p2).then_some((np1, np2))
        })
        .collect()
}

fn wires_mergeable(a: (Vec2, Vec2), b: (Vec2, Vec2)) -> bool {
    let to_i = |p: Vec2| (p.x.round() as i64, p.y.round() as i64);
    merge_wire_segments((to_i(a.0), to_i(a.1)), (to_i(b.0), to_i(b.1))).is_some()
}

fn mergeable_wire_pair(wires: &[(Vec2, Vec2)], selected: &[usize]) -> Option<(usize, usize)> {
    let mut unique: Vec<usize> = Vec::new();
    for &i in selected {
        if i < wires.len() && !unique.contains(&i) {
            unique.push(i);
        }
    }
    for i in 0..unique.len() {
        for j in (i + 1)..unique.len() {
            let (a, b) = (unique[i], unique[j]);
            if wires_mergeable(wires[a], wires[b]) {
                return Some((a.min(b), a.max(b)));
            }
        }
    }
    None
}

fn pipette_click(
    mode: PipetteMode,
    source: Option<usize>,
    hit: Option<usize>,
) -> (Option<usize>, Option<CanvasEvent>) {
    let Some(dst) = hit else {
        return (source, None);
    };
    match source {
        None => (Some(dst), None),
        Some(src) if src == dst => (Some(src), None),
        Some(src) => (None, Some(CanvasEvent::PipetteApply { mode, src, dst })),
    }
}

fn repeat_placement_tool(last: Option<&str>) -> Option<CanvasTool> {
    last.map(|name| CanvasTool::Place(name.to_string()))
}

fn place_at_event(tool: &CanvasTool, world: Vec2, snap: bool) -> Option<CanvasEvent> {
    if let CanvasTool::Place(_) = tool {
        let p = if snap {
            snap_point(world)
        } else {
            Vec2::new(world.x.round(), world.y.round())
        };
        Some(CanvasEvent::PlaceAt {
            x: p.x.round() as i64,
            y: p.y.round() as i64,
        })
    } else {
        None
    }
}

fn drop_place_event(item: &LibraryDragItem, world: Vec2) -> CanvasEvent {
    let p = snap_point(world);
    CanvasEvent::PlaceElement {
        element_name: item.element_name.clone(),
        x: p.x.round() as i64,
        y: p.y.round() as i64,
    }
}

fn scrollable_bounds(scene_bbox: Rect) -> Rect {
    let bx = (scene_bbox.w * SCROLLBAR_BORDER_FRACTION).max(SCROLLBAR_MIN_BORDER);
    let by = (scene_bbox.h * SCROLLBAR_BORDER_FRACTION).max(SCROLLBAR_MIN_BORDER);
    Rect::new(
        scene_bbox.x - bx,
        scene_bbox.y - by,
        scene_bbox.w + 2.0 * bx,
        scene_bbox.h + 2.0 * by,
    )
}

fn scrollbar_thumb(track: Rect, axis: ScrollAxis, bounds: Rect, view: Rect) -> Rect {
    let (track_start, track_len, view_start, view_size, bounds_start, bounds_size) = match axis {
        ScrollAxis::Horizontal => (track.x, track.w, view.x, view.w, bounds.x, bounds.w),
        ScrollAxis::Vertical => (track.y, track.h, view.y, view.h, bounds.y, bounds.h),
    };
    if track_len <= 0.0 {
        return track;
    }
    let total = bounds_size.max(1.0);
    let view_size = view_size.clamp(0.0, total);
    let ratio = (view_size / total).clamp(0.0, 1.0);
    let thumb_len = (track_len * ratio).max(SCROLLBAR_MIN_THUMB).min(track_len);
    let max_scroll = (total - view_size).max(0.0);
    let scroll = (view_start - bounds_start).clamp(0.0, max_scroll);
    let frac = if max_scroll > 0.0 {
        scroll / max_scroll
    } else {
        0.0
    };
    let thumb_start = track_start + (track_len - thumb_len) * frac;
    match axis {
        ScrollAxis::Horizontal => Rect::new(thumb_start, track.y, thumb_len, track.h),
        ScrollAxis::Vertical => Rect::new(track.x, thumb_start, track.w, thumb_len),
    }
}

/// Computes horizontal/vertical scrollbar geometry from the camera viewport
/// and the scene's world bounding box.
pub fn scrollbar_layout(camera: &Camera, scene_bbox: Rect) -> ScrollbarLayout {
    if camera.viewport_w <= 0.0 || camera.viewport_h <= 0.0 {
        return ScrollbarLayout::default();
    }
    let view = camera.visible_world_rect();
    let bounds = scrollable_bounds(scene_bbox);
    let need_h =
        view.x > bounds.x + SCROLLBAR_EPSILON || view.right() < bounds.right() - SCROLLBAR_EPSILON;
    let need_v = view.y > bounds.y + SCROLLBAR_EPSILON
        || view.bottom() < bounds.bottom() - SCROLLBAR_EPSILON;
    if !need_h && !need_v {
        return ScrollbarLayout::default();
    }
    let mut layout = ScrollbarLayout::default();
    if need_h {
        let w = camera.viewport_w
            - 2.0 * SCROLLBAR_MARGIN
            - if need_v {
                SCROLLBAR_THICKNESS + SCROLLBAR_GAP
            } else {
                0.0
            };
        let track = Rect::new(
            SCROLLBAR_MARGIN,
            camera.viewport_h - SCROLLBAR_MARGIN - SCROLLBAR_THICKNESS,
            w.max(0.0),
            SCROLLBAR_THICKNESS,
        );
        if track.w > 0.0 {
            let thumb = scrollbar_thumb(track, ScrollAxis::Horizontal, bounds, view);
            layout.horizontal = Some(ScrollbarBar {
                axis: ScrollAxis::Horizontal,
                track,
                thumb,
                bounds,
                view,
            });
        }
    }
    if need_v {
        let h = camera.viewport_h
            - 2.0 * SCROLLBAR_MARGIN
            - if need_h {
                SCROLLBAR_THICKNESS + SCROLLBAR_GAP
            } else {
                0.0
            };
        let track = Rect::new(
            camera.viewport_w - SCROLLBAR_MARGIN - SCROLLBAR_THICKNESS,
            SCROLLBAR_MARGIN,
            SCROLLBAR_THICKNESS,
            h.max(0.0),
        );
        if track.h > 0.0 {
            let thumb = scrollbar_thumb(track, ScrollAxis::Vertical, bounds, view);
            layout.vertical = Some(ScrollbarBar {
                axis: ScrollAxis::Vertical,
                track,
                thumb,
                bounds,
                view,
            });
        }
    }
    layout
}

fn scrollbar_hit(layout: &ScrollbarLayout, local: Vec2) -> Option<(ScrollAxis, f32)> {
    for bar in [layout.horizontal, layout.vertical].into_iter().flatten() {
        if bar.thumb.contains(local) {
            let grab = match bar.axis {
                ScrollAxis::Horizontal => local.x - bar.thumb.x,
                ScrollAxis::Vertical => local.y - bar.thumb.y,
            };
            return Some((bar.axis, grab));
        }
        if bar.track.contains(local) {
            let grab = match bar.axis {
                ScrollAxis::Horizontal => bar.thumb.w * 0.5,
                ScrollAxis::Vertical => bar.thumb.h * 0.5,
            };
            return Some((bar.axis, grab));
        }
    }
    None
}

fn scrollbar_drag_center(
    camera: &Camera,
    layout: &ScrollbarLayout,
    axis: ScrollAxis,
    pointer: Vec2,
    grab_offset: f32,
) -> Option<Vec2> {
    let bar = match axis {
        ScrollAxis::Horizontal => layout.horizontal?,
        ScrollAxis::Vertical => layout.vertical?,
    };
    let (track_start, track_len, thumb_len, pointer_coord, view_size, bounds_start, bounds_size) =
        match axis {
            ScrollAxis::Horizontal => (
                bar.track.x,
                bar.track.w,
                bar.thumb.w,
                pointer.x,
                bar.view.w,
                bar.bounds.x,
                bar.bounds.w,
            ),
            ScrollAxis::Vertical => (
                bar.track.y,
                bar.track.h,
                bar.thumb.h,
                pointer.y,
                bar.view.h,
                bar.bounds.y,
                bar.bounds.h,
            ),
        };
    let max_thumb_start = (track_start + track_len - thumb_len).max(track_start);
    let thumb_start = (pointer_coord - grab_offset).clamp(track_start, max_thumb_start);
    let frac = if track_len > thumb_len {
        (thumb_start - track_start) / (track_len - thumb_len)
    } else {
        0.0
    };
    let total = bounds_size.max(1.0);
    let view_size = view_size.clamp(0.0, total);
    let max_scroll = (total - view_size).max(0.0);
    let new_view_start = bounds_start + frac * max_scroll;
    let new_center = new_view_start + view_size * 0.5;
    Some(match axis {
        ScrollAxis::Horizontal => Vec2::new(new_center, camera.center.y),
        ScrollAxis::Vertical => Vec2::new(camera.center.x, new_center),
    })
}

fn apply_view_state(camera: &mut Camera, center: Vec2, zoom: f32) -> bool {
    let mut changed = false;
    if center.is_finite() {
        camera.center = center;
        changed = true;
    }
    if zoom.is_finite() && zoom > 0.0 {
        camera.zoom = zoom.clamp(Camera::MIN_ZOOM, Camera::MAX_ZOOM);
        changed = true;
    }
    changed
}

fn compute_highlight_rects(
    scene: &Schematic,
    camera: &Camera,
    highlighted: &[usize],
    current: Option<usize>,
) -> Vec<HighlightRect> {
    let mut out = Vec::with_capacity(highlighted.len());
    for &index in highlighted {
        let Some(element) = scene.element_by_index(index) else {
            continue;
        };
        let min = camera.world_to_screen(element.body.min());
        let max = camera.world_to_screen(element.body.max());
        let rect = Rect::from_two(min, max);
        if !rect.w.is_finite() || !rect.h.is_finite() {
            continue;
        }
        out.push(HighlightRect {
            rect,
            current: current == Some(index),
        });
    }
    out
}

fn scale_draw_text(dl: &mut DrawList, scale: f32) {
    if (scale - 1.0).abs() < f32::EPSILON {
        return;
    }
    for cmd in dl.iter_mut() {
        if let DrawCommand::Text { size, .. } = cmd {
            *size *= scale;
        }
    }
}

fn append_canvas_overlays(dl: &mut DrawList, this: &SchematicCanvas, cam: &Camera) {
    let palette = &this.palette;
    if this.show_wire_width {
        for (i, &(a, b)) in this.scene.wires.iter().enumerate() {
            let Some(Some(bits)) = this.wire_widths.get(i).copied() else {
                continue;
            };
            if bits <= 1 {
                continue;
            }
            let mid = Vec2::new((a.x + b.x) * 0.5, (a.y + b.y) * 0.5);
            let pos = cam.world_to_screen(mid);
            let text = this
                .lang
                .lang_code()
                .t_fmt("canvas.wire_bits", &[&bits.to_string()]);
            let size = 11.0 * this.font_scale;
            let w = text.chars().count() as f32 * size * 0.62 + 8.0;
            dl.push(DrawCommand::Rect {
                rect: Rect::new(pos.x - w * 0.5, pos.y - size * 0.75, w, size * 1.5),
                fill: Some(palette.canvas_bg),
                stroke: None,
                width: 0.0,
            });
            dl.push(DrawCommand::Text {
                text,
                position: Vec2::new(pos.x, pos.y + size * 0.35),
                size,
                color: palette.label,
                align: TextAlign::Center,
            });
        }
    }
    if let Some(tip) = this.hover_tooltip() {
        let size = 12.0 * this.font_scale;
        let w = tip.chars().count() as f32 * size * 0.72 + 16.0;
        let h = size * 1.9;
        let x = (this.hover_screen.x + 14.0).min((cam.viewport_w - w - 4.0).max(4.0));
        let y = (this.hover_screen.y + 18.0).min((cam.viewport_h - h - 4.0).max(4.0));
        dl.push(DrawCommand::Rect {
            rect: Rect::new(x, y, w, h),
            fill: Some(palette.raised),
            stroke: Some(palette.hover),
            width: 1.0,
        });
        dl.push(DrawCommand::Text {
            text: tip,
            position: Vec2::new(x + 8.0, y + h * 0.68),
            size,
            color: palette.label,
            align: TextAlign::Left,
        });
    }
    let mut previews: Vec<(Vec2, Vec2)> = Vec::new();
    let mut preview_bend: Option<(Vec2, Vec2, bool)> = None;
    match &this.drag {
        Some(DragState::WirePoint { from, current, .. }) => {
            previews = wire_point_preview(&this.scene.wires, *from, *current);
        }
        Some(DragState::WireMove {
            wire,
            start_world,
            current_world,
            ..
        }) => {
            let raw_dx = (current_world.x - start_world.x).round() as i64;
            let raw_dy = (current_world.y - start_world.y).round() as i64;
            let (dx, dy) = if this.snap_to_grid {
                snap_delta(raw_dx, raw_dy)
            } else {
                (raw_dx, raw_dy)
            };
            previews = wire_move_preview(&this.scene.wires, *wire, dx as f32, dy as f32);
        }
        _ => {}
    }
    if let Some(start) = this.wire_start {
        let (target, _) = wire_target(&this.scene, this.mouse_world, cam.zoom);
        let first_horizontal = if this.wire_bend_manual {
            this.wire_bend_horizontal
        } else {
            auto_first_horizontal(start, target)
        };
        previews = wire_segments(start, target, this.wire_mode, first_horizontal);
        if this.wire_mode == WireMode::Rect && start != target {
            preview_bend = Some((start, target, first_horizontal));
        }
    }
    for (a, b) in previews {
        let from = cam.world_to_screen(a);
        let to = cam.world_to_screen(b);
        dl.push(DrawCommand::Line {
            from,
            to,
            color: pack_alpha(palette.body_stroke_selected, 0.20),
            width: WIRE_PREVIEW_WIDTH + 3.0,
        });
        dl.push(DrawCommand::Line {
            from,
            to,
            color: palette.body_stroke_selected,
            width: WIRE_PREVIEW_WIDTH,
        });
    }
    if let Some((start, end, first_horizontal)) = preview_bend {
        let bend = wire_bend_point(start, end, first_horizontal);
        if bend != start && bend != end {
            dl.push(DrawCommand::Circle {
                center: cam.world_to_screen(bend),
                radius: WIRE_BEND_DOT_RADIUS,
                fill: Some(palette.body_stroke_selected),
                stroke: None,
                width: 0.0,
            });
        }
    }
    if let Some((element, pin_index)) = this.wire_snap_pin
        && let Some(pos) = this
            .scene
            .element_by_index(element)
            .and_then(|el| el.pin_world_pos(pin_index))
    {
        let center = cam.world_to_screen(pos);
        dl.push(DrawCommand::Circle {
            center,
            radius: SNAP_PIN_RADIUS + 3.0,
            fill: Some(palette.rubber_fill),
            stroke: Some(palette.body_stroke_selected),
            width: SNAP_PIN_STROKE,
        });
        dl.push(DrawCommand::Circle {
            center,
            radius: 2.6,
            fill: Some(palette.body_stroke_selected),
            stroke: None,
            width: 0.0,
        });
    }
    for &wi in &this.selected_wires {
        if let Some(&(a, b)) = this.scene.wires.get(wi) {
            for p in [a, b] {
                dl.push(DrawCommand::Circle {
                    center: cam.world_to_screen(p),
                    radius: WIRE_HANDLE_RADIUS,
                    fill: Some(palette.handle_fill),
                    stroke: Some(palette.body_stroke_selected),
                    width: WIRE_HANDLE_STROKE,
                });
            }
            let mid = Vec2::new((a.x + b.x) * 0.5, (a.y + b.y) * 0.5);
            dl.push(DrawCommand::Circle {
                center: cam.world_to_screen(mid),
                radius: WIRE_MIDPOINT_HANDLE_RADIUS,
                fill: Some(palette.body_stroke_selected),
                stroke: None,
                width: 0.0,
            });
        }
    }
    if let Some(src) = this.pipette_source
        && let Some(el) = this.scene.element_by_index(src)
    {
        let rect = Rect::from_two(
            cam.world_to_screen(el.body.min()),
            cam.world_to_screen(el.body.max()),
        )
        .expand(PIPETTE_HIGHLIGHT_PAD);
        dl.push(DrawCommand::Rect {
            rect,
            fill: Some(palette.rubber_fill),
            stroke: Some(palette.body_stroke_selected),
            width: PIPETTE_HIGHLIGHT_STROKE,
        });
    }
    if let Some((name, world)) = &this.drag_preview {
        let p = cam.world_to_screen(*world);
        let rect = Rect::new(
            p.x - DROP_PREVIEW_W * 0.5,
            p.y - DROP_PREVIEW_H * 0.5,
            DROP_PREVIEW_W,
            DROP_PREVIEW_H,
        );
        dl.push(DrawCommand::Rect {
            rect,
            fill: Some(palette.rubber_fill),
            stroke: Some(palette.body_stroke_selected),
            width: DROP_PREVIEW_STROKE,
        });
        dl.push(DrawCommand::Text {
            text: name.clone(),
            position: Vec2::new(p.x, p.y + DROP_PREVIEW_FONT_SIZE * 0.33),
            size: DROP_PREVIEW_FONT_SIZE,
            color: palette.label,
            align: TextAlign::Center,
        });
    }
}

fn pack_alpha(c: u32, alpha: f32) -> u32 {
    (c & 0xFFFF_FF00) | ((alpha.clamp(0.0, 1.0) * 255.0).round() as u32)
}

fn to_bounds(rect: Rect, origin: Point<Pixels>) -> Bounds<Pixels> {
    Bounds::new(
        point(
            px(origin.x.as_f32() + rect.x),
            px(origin.y.as_f32() + rect.y),
        ),
        size(px(rect.w.max(0.0)), px(rect.h.max(0.0))),
    )
}

fn paint_scrollbars(
    layout: &ScrollbarLayout,
    colors: &ScrollbarColors,
    active: Option<ScrollAxis>,
    hover: Option<ScrollAxis>,
    origin: Point<Pixels>,
    window: &mut Window,
) {
    for bar in [layout.horizontal, layout.vertical].into_iter().flatten() {
        let track = to_bounds(bar.track, origin);
        window.paint_quad(quad(
            track,
            px(colors.radius),
            colors.track,
            px(0.),
            rgba(0),
            BorderStyle::Solid,
        ));
        let is_active = active == Some(bar.axis) || hover == Some(bar.axis);
        let thumb_color = if is_active {
            colors.thumb_active
        } else {
            colors.thumb
        };
        let thumb = to_bounds(bar.thumb, origin);
        window.paint_quad(quad(
            thumb,
            px(colors.radius),
            thumb_color,
            px(0.),
            rgba(0),
            BorderStyle::Solid,
        ));
    }
}

impl Render for SchematicCanvas {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.fps_log {
            self.fps_frames += 1;
            let elapsed = self.fps_start.elapsed();
            if elapsed.as_millis() >= 1000 {
                let fps = self.fps_frames as f32 * 1000.0 / elapsed.as_millis() as f32;
                crate::audit::log(&format!("fps {fps:.1}"));
                self.fps_frames = 0;
                self.fps_start = Instant::now();
            }
        }
        let entity = cx.entity();
        let metrics = self.metrics.clone();

        let m = *metrics.borrow();
        self.camera.set_viewport(m.width, m.height);

        let prepaint = {
            let entity = entity.clone();
            let metrics = metrics.clone();
            move |bounds: Bounds<Pixels>, _window: &mut Window, cx: &mut App| -> PaintFrame {
                let w = bounds.size.width.as_f32();
                let h = bounds.size.height.as_f32();
                *metrics.borrow_mut() = CanvasMetrics {
                    origin_x: bounds.origin.x.as_f32(),
                    origin_y: bounds.origin.y.as_f32(),
                    width: w,
                    height: h,
                };
                let theme = Theme::of(cx).clone();
                let scrollbar_colors = ScrollbarColors {
                    track: skin::alpha(theme.tokens.ink, 0.08),
                    thumb: skin::alpha(theme.tokens.ink3, 0.55),
                    thumb_active: theme.tokens.accent,
                    radius: theme.radii.xs,
                };
                let (
                    dl,
                    cam,
                    font_ui,
                    pending_fit,
                    pending_reset,
                    highlights,
                    scrollbars,
                    scrollbar_active,
                    scrollbar_hover,
                ) = {
                    let this = entity.read(cx);
                    let mut cam = this.camera;
                    cam.set_viewport(w, h);
                    let pending_fit = this.pending_fit;
                    let pending_reset = this.pending_reset;
                    if pending_reset {
                        cam.zoom = 1.0;
                        cam.center = this.scene.bbox.center();
                    } else if pending_fit {
                        cam.fit(this.scene.bbox, 40.0);
                    }
                    let grid_style = if this.grid_lines {
                        GridStyle::Lines
                    } else {
                        GridStyle::Dots
                    };
                    let (drag_elements, drag_wires, drag_delta) = match &this.drag {
                        Some(DragState::Move {
                            indices,
                            start_world,
                            current_world,
                            moved: true,
                        }) if edit_allowed(this.locked, this.running) => {
                            let raw_dx = (current_world.x - start_world.x).round() as i64;
                            let raw_dy = (current_world.y - start_world.y).round() as i64;
                            let (dx, dy) = if this.snap_to_grid {
                                snap_delta(raw_dx, raw_dy)
                            } else {
                                (raw_dx, raw_dy)
                            };
                            let wires: Vec<usize> = this
                                .scene
                                .wire_attachments(indices)
                                .into_iter()
                                .map(|(wi, _, _)| wi)
                                .collect();
                            (indices.clone(), wires, Vec2::new(dx as f32, dy as f32))
                        }
                        _ => (Vec::new(), Vec::new(), Vec2::ZERO),
                    };
                    let opts = DrawOptions {
                        show_grid: this.show_grid,
                        grid_style,
                        selected_elements: &this.selected_elements,
                        selected_wires: &this.selected_wires,
                        hover: this.hover,
                        marquee: this.marquee,
                        wire_preview: None,
                        wire_levels: if this.wire_levels.is_empty() {
                            None
                        } else {
                            Some(this.wire_levels.as_slice())
                        },
                        thin_lines: this.thin_lines,
                        ieee_shapes: this.ieee_shapes,
                        show_pin_names: this.show_pin_names,
                        drag_elements: &drag_elements,
                        drag_wires: &drag_wires,
                        drag_delta,
                        element_levels: if this.element_levels.is_empty() {
                            None
                        } else {
                            Some(this.element_levels.as_slice())
                        },
                        connection_marks: Some(&this.connection_marks),
                        flow_phase: this.flow_phase,
                    };
                    let mut dl = build_draw_list(&this.scene, &cam, &this.palette, &opts);
                    scale_draw_text(&mut dl, this.font_scale);
                    append_canvas_overlays(&mut dl, this, &cam);
                    let highlights = compute_highlight_rects(
                        &this.scene,
                        &cam,
                        &this.highlighted_elements,
                        this.highlight_current,
                    );
                    let scrollbars = scrollbar_layout(&cam, this.scene.bbox);
                    (
                        dl,
                        cam,
                        this.font_ui.clone(),
                        pending_fit,
                        pending_reset,
                        highlights,
                        scrollbars,
                        this.scrollbar_active,
                        this.scrollbar_hover,
                    )
                };
                if pending_fit || pending_reset {
                    entity.update(cx, |this, cx| {
                        this.pending_fit = false;
                        this.pending_reset = false;
                        this.camera = cam;
                        cx.notify();
                    });
                }
                PaintFrame {
                    dl,
                    font_ui,
                    highlights,
                    scrollbars,
                    scrollbar_colors,
                    scrollbar_active,
                    scrollbar_hover,
                }
            }
        };

        let paint =
            move |bounds: Bounds<Pixels>, frame: PaintFrame, window: &mut Window, cx: &mut App| {
                paint_commands(&frame.dl, bounds.origin, &frame.font_ui, window, cx);
                paint_highlights(&frame.highlights, bounds.origin, window, cx);
                paint_scrollbars(
                    &frame.scrollbars,
                    &frame.scrollbar_colors,
                    frame.scrollbar_active,
                    frame.scrollbar_hover,
                    bounds.origin,
                    window,
                );
            };

        let dragging = matches!(
            self.drag,
            Some(DragState::Pan { .. } | DragState::Scrollbar { .. })
        );
        let bg = self.palette.canvas_bg;
        let mut root = div()
            .relative()
            .size_full()
            .overflow_hidden()
            .bg(rgba(bg))
            .cursor(canvas_cursor(
                &self.tool,
                dragging,
                self.locked,
                self.hover,
                self.wire_start.is_some(),
            ))
            .key_context("SchematicCanvas")
            .track_focus(&self.focus_handle(cx))
            .on_key_down(cx.listener(Self::on_key_down))
            .on_scroll(cx.listener(Self::on_scroll_wheel))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::on_mouse_down))
            .on_mouse_down(MouseButton::Right, cx.listener(Self::on_mouse_down))
            .on_mouse_down(MouseButton::Middle, cx.listener(Self::on_mouse_down))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::on_mouse_up))
            .on_mouse_up(MouseButton::Right, cx.listener(Self::on_mouse_up))
            .on_mouse_up(MouseButton::Middle, cx.listener(Self::on_mouse_up))
            .on_mouse_up_out(MouseButton::Left, cx.listener(Self::on_mouse_up))
            .on_mouse_up_out(MouseButton::Right, cx.listener(Self::on_mouse_up))
            .on_mouse_move(cx.listener(Self::on_mouse_move))
            .on_drag_move::<LibraryDragItem>(cx.listener(Self::on_library_drag_move))
            .on_drop::<LibraryDragItem>(cx.listener(Self::on_library_drop))
            .child(
                canvas(prepaint, paint)
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full(),
            );
        if let Some(menu) = self.context_menu {
            let theme = Theme::of(cx).clone();
            let tk = &theme.tokens;
            let lang = self.lang;
            let items: Vec<(ContextAction, &'static str)> = match menu.hit {
                Some(Hit::Element(_)) | Some(Hit::Pin { .. }) => vec![
                    (ContextAction::Delete, "ctx.delete"),
                    (ContextAction::Rotate, "canvas.rotate"),
                    (ContextAction::Duplicate, "menu.duplicate"),
                    (ContextAction::Copy, "menu.copy"),
                    (ContextAction::Cut, "menu.cut"),
                    (ContextAction::Attributes, "ctx.attributes"),
                ],
                Some(Hit::Wire(_)) => vec![
                    (ContextAction::Delete, "ctx.delete"),
                    (ContextAction::Copy, "menu.copy"),
                    (ContextAction::Cut, "menu.cut"),
                ],
                None => vec![(ContextAction::Paste, "menu.paste")],
            };
            let mut col = skin::glass_overlay(&theme)
                .flex()
                .flex_col()
                .gap(px(1.))
                .w(px(168.))
                .p(px(5.))
                .occlude()
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation());
            for (i, (action, key)) in items.into_iter().enumerate() {
                let hkey = skin::hover_key(&format!("ctx-{i}"));
                let hovered = self.ctx_hover == Some(i);
                let base_bg = skin::alpha(tk.raised, 0.0);
                let el = div()
                    .id(("ctx-item", action as usize))
                    .h(px(28.))
                    .px(px(10.))
                    .flex()
                    .items_center()
                    .rounded(px(theme.radii.sm))
                    .bg(base_bg)
                    .text_size(px(theme.sizes.sm))
                    .text_color(tk.ink)
                    .cursor_pointer()
                    .on_hover(cx.listener(move |this: &mut Self, hovered: &bool, _, cx| {
                        let next = if *hovered {
                            Some(i)
                        } else if this.ctx_hover == Some(i) {
                            None
                        } else {
                            this.ctx_hover
                        };
                        if next != this.ctx_hover {
                            this.ctx_hover = next;
                            cx.notify();
                        }
                    }))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            this.context_menu = None;
                            this.ctx_hover = None;
                            cx.emit(CanvasEvent::ContextAction(action));
                            cx.notify();
                        }),
                    )
                    .child(t(lang, key));
                col = col.child(skin::spring_hover(
                    el, hkey, hovered, base_bg, tk.hover, base_bg, base_bg, tk.ink, tk.ink,
                ));
            }
            let m = *self.metrics.borrow();
            let x = menu.screen.x.min((m.width - 180.0).max(4.0)).max(4.0);
            let y = menu.screen.y.min((m.height - 220.0).max(4.0)).max(4.0);
            let anim_id = skin::hover_key(&format!(
                "ctx-anim-{}-{}",
                menu.screen.x as i32, menu.screen.y as i32
            ));
            root = root.child(
                div()
                    .absolute()
                    .left(px(x))
                    .top(px(y))
                    .child(skin::fade_slide_in(col, anim_id, 120, 6.0)),
            );
        }
        if self.locked {
            let theme = Theme::of(cx).clone();
            let tokens = &theme.tokens;
            let badge = div()
                .absolute()
                .top(px(theme.radii.md))
                .right(px(theme.radii.md))
                .flex()
                .flex_row()
                .items_center()
                .gap(px(space::S1))
                .px(px(space::S2))
                .h(px(theme.radii.xl))
                .rounded(px(theme.radii.xl))
                .bg(skin::alpha(tokens.glass_strong, 0.9))
                .border_1()
                .border_color(tokens.warn)
                .shadow(skin::shadow_sm(&theme))
                .text_size(px(theme.sizes.xs))
                .text_color(tokens.warn)
                .child(
                    div()
                        .w(px(space::S1))
                        .h(px(space::S1))
                        .rounded(px(theme.radii.xs))
                        .bg(tokens.warn),
                )
                .child(t(self.lang, "canvas.locked"));
            root = root.child(badge);
        }
        root
    }
}

fn to_point(p: Vec2, origin: Point<Pixels>) -> Point<Pixels> {
    point(px(origin.x.as_f32() + p.x), px(origin.y.as_f32() + p.y))
}

fn paint_commands(
    commands: &[DrawCommand],
    origin: Point<Pixels>,
    font_ui: &str,
    window: &mut Window,
    cx: &mut App,
) {
    let font = gpui::Font {
        family: font_ui.to_string().into(),
        fallbacks: Some(gpui::FontFallbacks::from_fonts(vec![
            "Noto Sans SC".to_string(),
            "Microsoft YaHei UI".to_string(),
            "Segoe UI".to_string(),
        ])),
        ..Default::default()
    };
    for cmd in commands {
        match cmd {
            DrawCommand::Line {
                from,
                to,
                color,
                width,
            } => {
                let w = width.max(0.5);
                let a = to_point(*from, origin);
                let b = to_point(*to, origin);
                let (ax, ay) = (a.x.as_f32(), a.y.as_f32());
                let (bx, by) = (b.x.as_f32(), b.y.as_f32());
                if (ax - bx).abs() < 0.01 || (ay - by).abs() < 0.01 {
                    let half = w * 0.5;
                    let bounds = if (ax - bx).abs() < 0.01 {
                        let (y0, y1) = if ay <= by { (ay, by) } else { (by, ay) };
                        Bounds::new(
                            point(px(ax - half), px(y0)),
                            size(px(w), px((y1 - y0).max(w))),
                        )
                    } else {
                        let (x0, x1) = if ax <= bx { (ax, bx) } else { (bx, ax) };
                        Bounds::new(
                            point(px(x0), px(ay - half)),
                            size(px((x1 - x0).max(w)), px(w)),
                        )
                    };
                    window.paint_quad(quad(
                        bounds,
                        px(0.),
                        rgba(*color),
                        px(0.),
                        rgba(0),
                        BorderStyle::Solid,
                    ));
                } else {
                    let mut pb = PathBuilder::stroke(px(w))
                        .with_style(PathStyle::Stroke(stroke_style(*width)));
                    pb.move_to(a);
                    pb.line_to(b);
                    if let Ok(path) = pb.build() {
                        window.paint_path(path, rgba(*color));
                    }
                }
            }
            DrawCommand::Path {
                points,
                closed,
                fill,
                stroke,
                width,
            } => {
                if points.len() < 2 {
                    continue;
                }
                if let Some(fc) = fill {
                    let mut pb = PathBuilder::fill();
                    pb.move_to(to_point(points[0], origin));
                    for p in &points[1..] {
                        pb.line_to(to_point(*p, origin));
                    }
                    pb.close();
                    if let Ok(path) = pb.build() {
                        window.paint_path(path, rgba(*fc));
                    }
                }
                if let Some(sc) = stroke {
                    let mut pb = PathBuilder::stroke(px(width.max(0.5)))
                        .with_style(PathStyle::Stroke(stroke_style(*width)));
                    pb.move_to(to_point(points[0], origin));
                    for p in &points[1..] {
                        pb.line_to(to_point(*p, origin));
                    }
                    if *closed {
                        pb.close();
                    }
                    if let Ok(path) = pb.build() {
                        window.paint_path(path, rgba(*sc));
                    }
                }
            }
            DrawCommand::Rect {
                rect,
                fill,
                stroke,
                width,
            } => {
                let b = Bounds::new(
                    point(
                        px(origin.x.as_f32() + rect.x),
                        px(origin.y.as_f32() + rect.y),
                    ),
                    size(px(rect.w.max(0.0)), px(rect.h.max(0.0))),
                );
                let bg = fill.map(rgba).unwrap_or_else(|| rgba(0));
                let bw = if stroke.is_some() {
                    px(width.max(0.5))
                } else {
                    px(0.)
                };
                let bc = stroke.map(rgba).unwrap_or_else(|| rgba(0));
                window.paint_quad(quad(b, px(0.), bg, bw, bc, BorderStyle::Solid));
            }
            DrawCommand::Circle {
                center,
                radius,
                fill,
                stroke,
                width,
            } => {
                let r = radius.max(0.5);
                let b = Bounds::new(
                    point(
                        px(origin.x.as_f32() + center.x - r),
                        px(origin.y.as_f32() + center.y - r),
                    ),
                    size(px(r * 2.0), px(r * 2.0)),
                );
                let bg = fill.map(rgba).unwrap_or_else(|| rgba(0));
                let bw = if stroke.is_some() {
                    px(width.max(0.5))
                } else {
                    px(0.)
                };
                let bc = stroke.map(rgba).unwrap_or_else(|| rgba(0));
                window.paint_quad(quad(b, px(r), bg, bw, bc, BorderStyle::Solid));
            }
            DrawCommand::Text {
                text,
                position,
                size: font_size,
                color,
                align,
            } => {
                if text.is_empty() {
                    continue;
                }
                let run = TextRun {
                    len: text.len(),
                    font: font.clone(),
                    color: rgba(*color).into(),
                    background_color: None,
                    underline: None,
                    strikethrough: None,
                };
                let line = window.text_system().shape_line(
                    SharedString::from(text.clone()),
                    px(*font_size),
                    &[run],
                    None,
                );
                let w = line.width().as_f32();
                let dx = match align {
                    TextAlign::Left => 0.0,
                    TextAlign::Center => -w * 0.5,
                    TextAlign::Right => -w,
                };
                let p = point(
                    px(origin.x.as_f32() + position.x + dx),
                    px(origin.y.as_f32() + position.y - font_size * 0.85),
                );
                let _ = line.paint(
                    p,
                    px(font_size * 1.25),
                    gpui::TextAlign::Left,
                    None,
                    window,
                    cx,
                );
            }
        }
    }
}

fn stroke_style(width: f32) -> StrokeOptions {
    StrokeOptions {
        line_width: width.max(0.5),
        line_cap: LineCap::Round,
        line_join: LineJoin::Round,
        miter_limit: 4.0,
    }
}

fn paint_highlights(
    highlights: &[HighlightRect],
    origin: Point<Pixels>,
    window: &mut Window,
    cx: &mut App,
) {
    if highlights.is_empty() {
        return;
    }
    let theme = Theme::of(cx).clone();
    let tokens = &theme.tokens;
    let pad = space::S1;
    let radius = px(theme.radii.sm);
    let border = px(digital_ui::widgets::ACCENT_STROKE);
    for highlight in highlights {
        let rect = highlight.rect.expand(pad);
        let bounds = Bounds::new(
            point(
                px(origin.x.as_f32() + rect.x),
                px(origin.y.as_f32() + rect.y),
            ),
            size(px(rect.w.max(0.0)), px(rect.h.max(0.0))),
        );
        let stroke = if highlight.current {
            tokens.warn
        } else {
            tokens.selection_border
        };
        let fill = if highlight.current {
            skin::alpha(tokens.warn, 0.10)
        } else {
            skin::alpha(tokens.selection_border, 0.14)
        };
        window.paint_quad(quad(
            bounds,
            radius,
            fill,
            border,
            stroke,
            BorderStyle::Solid,
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn snap_delta_rounds_to_grid_multiples() {
        assert_eq!(snap_delta(23, -26), (20, -30));
        assert_eq!(snap_delta(4, -4), (0, 0));
    }

    #[test]
    fn canvas_tool_equality_and_modes() {
        assert_eq!(CanvasTool::Select, CanvasTool::Select);
        assert_ne!(CanvasTool::Wire, CanvasTool::Select);
        assert_ne!(
            CanvasTool::Place("And".to_string()),
            CanvasTool::Place("Or".to_string())
        );
        assert_ne!(
            CanvasTool::Pipette(PipetteMode::Copy),
            CanvasTool::Pipette(PipetteMode::Replace)
        );
        assert_ne!(CanvasTool::Pipette(PipetteMode::Copy), CanvasTool::Select);
    }

    fn sample_schematic() -> Schematic {
        let mut attrs = digital_core::attrs::Attrs::new();
        attrs.insert("Label", digital_core::attrs::AttrValue::text("G1"));
        let circuit = digital_formats::CircuitData {
            version: "1".to_string(),
            attributes: digital_core::attrs::Attrs::new(),
            elements: vec![digital_formats::DigElement {
                element_name: "And".to_string(),
                attributes: attrs,
                pos: (100, 100),
            }],
            wires: Vec::new(),
            origin: None,
        };
        Schematic::from_circuit(&circuit)
    }

    #[test]
    fn highlight_rects_follow_camera_and_skip_missing() {
        let scene = sample_schematic();
        let camera = Camera {
            center: Vec2::new(0.0, 0.0),
            zoom: 1.0,
            viewport_w: 800.0,
            viewport_h: 600.0,
        };
        let rects = compute_highlight_rects(&scene, &camera, &[0, 999], Some(0));
        assert_eq!(rects.len(), 1);
        assert!(rects[0].current);
        let element = scene.element_by_index(0).unwrap();
        let expected = camera.world_to_screen(element.body.center());
        let actual = rects[0].rect.center();
        assert!((actual.x - expected.x).abs() < 1e-3);
        assert!((actual.y - expected.y).abs() < 1e-3);

        let mut centered = camera;
        centered.center = element.body.center();
        let rects = compute_highlight_rects(&scene, &centered, &[0], None);
        assert_eq!(rects.len(), 1);
        assert!(!rects[0].current);
        let center = rects[0].rect.center();
        assert!((center.x - 400.0).abs() < 1e-3);
        assert!((center.y - 300.0).abs() < 1e-3);
    }

    #[test]
    fn apply_view_state_clamps_zoom_and_ignores_invalid() {
        let mut camera = Camera::default();
        assert!(apply_view_state(&mut camera, Vec2::new(10.0, 20.0), 100.0));
        assert_eq!(camera.center, Vec2::new(10.0, 20.0));
        assert_eq!(camera.zoom, Camera::MAX_ZOOM);

        let before = camera;
        assert!(!apply_view_state(
            &mut camera,
            Vec2::new(f32::NAN, 0.0),
            f32::NAN
        ));
        assert_eq!(camera, before);

        assert!(apply_view_state(&mut camera, Vec2::new(5.0, 6.0), 0.001));
        assert_eq!(camera.center, Vec2::new(5.0, 6.0));
        assert_eq!(camera.zoom, Camera::MIN_ZOOM);
    }

    #[test]
    fn lock_blocks_edits_and_changes_cursor() {
        assert!(edit_allowed(false, false));
        assert!(!edit_allowed(true, false));
        assert!(!edit_allowed(false, true));
        assert_eq!(
            canvas_cursor(&CanvasTool::Select, false, false, None, false),
            CursorStyle::Arrow
        );
        assert_eq!(
            canvas_cursor(&CanvasTool::Wire, false, false, None, false),
            CursorStyle::Crosshair
        );
        assert_eq!(
            canvas_cursor(&CanvasTool::Place("And".into()), false, false, None, false),
            CursorStyle::Crosshair
        );
        assert_eq!(
            canvas_cursor(&CanvasTool::Place("And".into()), false, true, None, false),
            CursorStyle::OperationNotAllowed
        );
        assert_eq!(
            canvas_cursor(&CanvasTool::Wire, false, true, None, false),
            CursorStyle::OperationNotAllowed
        );
        assert_eq!(
            canvas_cursor(&CanvasTool::Select, false, true, None, false),
            CursorStyle::Arrow
        );
        assert_eq!(
            canvas_cursor(&CanvasTool::Select, true, true, None, false),
            CursorStyle::ClosedHand
        );
    }

    #[test]
    fn lock_indicator_uses_i18n_key() {
        let indicator = LockIndicator {
            locked: true,
            label_key: "canvas.locked",
        };
        assert!(indicator.locked);
        assert_eq!(indicator.label_key, "canvas.locked");
    }

    #[test]
    fn wire_segments_rect_and_diag() {
        let start = Vec2::new(0.0, 0.0);
        let end = Vec2::new(100.0, 50.0);
        assert!(auto_first_horizontal(start, end));
        assert!(!auto_first_horizontal(start, Vec2::new(50.0, 100.0)));
        assert!(auto_first_horizontal(start, Vec2::new(50.0, 50.0)));

        let segs = wire_segments(start, end, WireMode::Rect, true);
        assert_eq!(
            segs,
            vec![
                (Vec2::new(0.0, 0.0), Vec2::new(100.0, 0.0)),
                (Vec2::new(100.0, 0.0), Vec2::new(100.0, 50.0)),
            ]
        );
        let segs = wire_segments(start, end, WireMode::Rect, false);
        assert_eq!(
            segs,
            vec![
                (Vec2::new(0.0, 0.0), Vec2::new(0.0, 50.0)),
                (Vec2::new(0.0, 50.0), Vec2::new(100.0, 50.0)),
            ]
        );
        assert_eq!(
            wire_segments(start, end, WireMode::Diag, true),
            vec![(start, end)]
        );
        assert_eq!(
            wire_segments(start, Vec2::new(100.0, 0.0), WireMode::Rect, false),
            vec![(start, Vec2::new(100.0, 0.0))]
        );
        assert!(wire_segments(start, start, WireMode::Rect, true).is_empty());
    }

    #[test]
    fn wire_click_events_emit_expected_events() {
        let start = Vec2::new(0.0, 0.0);
        let end = Vec2::new(100.0, 50.0);
        assert_eq!(
            wire_click_events(start, end, WireMode::Rect, true),
            vec![
                CanvasEvent::AddWire {
                    p1: (0, 0),
                    p2: (100, 0)
                },
                CanvasEvent::AddWire {
                    p1: (100, 0),
                    p2: (100, 50)
                },
            ]
        );
        assert_eq!(
            wire_click_events(start, end, WireMode::Rect, false),
            vec![
                CanvasEvent::AddWire {
                    p1: (0, 0),
                    p2: (0, 50)
                },
                CanvasEvent::AddWire {
                    p1: (0, 50),
                    p2: (100, 50)
                },
            ]
        );
        assert_eq!(
            wire_click_events(start, end, WireMode::Diag, true),
            vec![CanvasEvent::AddWire {
                p1: (0, 0),
                p2: (100, 50)
            }]
        );
        assert_eq!(
            wire_click_events(start, Vec2::new(100.0, 0.0), WireMode::Rect, false),
            vec![CanvasEvent::AddWire {
                p1: (0, 0),
                p2: (100, 0)
            }]
        );
        assert!(wire_click_events(start, start, WireMode::Rect, true).is_empty());
    }

    #[test]
    fn wire_target_snaps_to_nearest_pin_and_grid() {
        let scene = sample_schematic();
        let element = scene.element_by_index(0).unwrap();
        assert!(!element.pins.is_empty());
        for (pin_index, pin) in element.pins.iter().enumerate() {
            let pin_pos = Vec2::new(pin.pos.0 as f32, pin.pos.1 as f32);
            let near = pin_pos + Vec2::new(3.0, 2.0);
            let (target, snapped) = wire_target(&scene, near, 1.0);
            assert_eq!(target, pin_pos);
            assert_eq!(snapped, Some((0, pin_index)));
        }
        let far = Vec2::new(1000.0, 1000.0);
        let (target, snapped) = wire_target(&scene, far, 1.0);
        assert_eq!(snapped, None);
        assert_eq!(target, snap_point(far));
    }

    #[test]
    fn split_point_projects_and_snaps() {
        assert_eq!(
            split_point_for_wire((0, 0), (40, 0), Vec2::new(17.0, 3.0), true),
            (20, 0)
        );
        assert_eq!(
            split_point_for_wire((0, 0), (40, 0), Vec2::new(0.0, 0.0), true),
            (20, 0)
        );
        assert_eq!(
            split_point_for_wire((0, 0), (0, 40), Vec2::new(3.0, 17.0), true),
            (0, 20)
        );
        assert_eq!(
            split_point_for_wire((0, 0), (40, 40), Vec2::new(21.0, 19.0), true),
            (20, 20)
        );
        assert_eq!(
            split_point_for_wire((0, 0), (40, 0), Vec2::new(20.0, 0.0), false),
            (20, 0)
        );
        assert_eq!(wire_midpoint((0, 0), (30, 0)), (15, 0));
    }

    #[test]
    fn wire_split_trigger_rules() {
        assert_eq!(wire_split_trigger(false, 1, true), None);
        assert_eq!(
            wire_split_trigger(true, 1, true),
            Some(SplitTrigger::Midpoint)
        );
        assert_eq!(wire_split_trigger(true, 1, false), None);
        assert_eq!(
            wire_split_trigger(false, 2, false),
            Some(SplitTrigger::ClickPoint)
        );
        assert_eq!(
            wire_split_trigger(true, 2, true),
            Some(SplitTrigger::ClickPoint)
        );
    }

    #[test]
    fn nearest_wire_endpoint_and_drag_event() {
        let wires = vec![
            (Vec2::new(0.0, 0.0), Vec2::new(40.0, 0.0)),
            (Vec2::new(40.0, 0.0), Vec2::new(40.0, 40.0)),
        ];
        assert_eq!(
            nearest_wire_endpoint(&wires, Vec2::new(3.0, 2.0), 1.0),
            Some((0, Endpoint::P1, Vec2::new(0.0, 0.0)))
        );
        assert_eq!(
            nearest_wire_endpoint(&wires, Vec2::new(39.0, 1.0), 1.0),
            Some((0, Endpoint::P2, Vec2::new(40.0, 0.0)))
        );
        assert_eq!(
            nearest_wire_endpoint(&wires, Vec2::new(100.0, 100.0), 1.0),
            None
        );
        let preview = wire_point_preview(&wires, Vec2::new(40.0, 0.0), Vec2::new(60.0, 10.0));
        assert_eq!(
            preview,
            vec![
                (Vec2::new(0.0, 0.0), Vec2::new(60.0, 10.0)),
                (Vec2::new(60.0, 10.0), Vec2::new(40.0, 40.0)),
            ]
        );
        let moved = wire_move_preview(&wires, 0, 0.0, 10.0);
        assert_eq!(
            moved,
            vec![
                (Vec2::new(0.0, 10.0), Vec2::new(40.0, 10.0)),
                (Vec2::new(40.0, 10.0), Vec2::new(40.0, 40.0)),
            ]
        );
    }

    #[test]
    fn mergeable_wire_pair_and_event() {
        let wires = vec![
            (Vec2::new(0.0, 0.0), Vec2::new(20.0, 0.0)),
            (Vec2::new(20.0, 0.0), Vec2::new(40.0, 0.0)),
            (Vec2::new(0.0, 20.0), Vec2::new(20.0, 20.0)),
        ];
        assert_eq!(mergeable_wire_pair(&wires, &[0, 1]), Some((0, 1)));
        assert_eq!(mergeable_wire_pair(&wires, &[0, 2]), None);
        assert_eq!(mergeable_wire_pair(&wires, &[0, 1, 2]), Some((0, 1)));
        assert_eq!(mergeable_wire_pair(&wires, &[1]), None);
        assert_eq!(
            CanvasEvent::MergeWires { a: 0, b: 1 },
            CanvasEvent::MergeWires { a: 0, b: 1 }
        );
    }

    #[test]
    fn pipette_click_emits_apply_event() {
        assert_eq!(pipette_click(PipetteMode::Copy, None, None), (None, None));
        assert_eq!(
            pipette_click(PipetteMode::Copy, None, Some(0)),
            (Some(0), None)
        );
        assert_eq!(
            pipette_click(PipetteMode::Copy, Some(0), Some(0)),
            (Some(0), None)
        );
        assert_eq!(
            pipette_click(PipetteMode::Copy, Some(0), Some(1)),
            (
                None,
                Some(CanvasEvent::PipetteApply {
                    mode: PipetteMode::Copy,
                    src: 0,
                    dst: 1
                })
            )
        );
        assert_eq!(
            pipette_click(PipetteMode::Replace, Some(2), Some(3)),
            (
                None,
                Some(CanvasEvent::PipetteApply {
                    mode: PipetteMode::Replace,
                    src: 2,
                    dst: 3
                })
            )
        );
    }

    #[test]
    fn repeat_last_placement_and_place_events() {
        assert_eq!(repeat_placement_tool(None), None);
        assert_eq!(
            repeat_placement_tool(Some("And")),
            Some(CanvasTool::Place("And".to_string()))
        );
        assert_eq!(
            place_at_event(
                &CanvasTool::Place("And".into()),
                Vec2::new(23.0, 27.0),
                true
            ),
            Some(CanvasEvent::PlaceAt { x: 20, y: 30 })
        );
        assert_eq!(
            place_at_event(&CanvasTool::Select, Vec2::new(23.0, 27.0), true),
            None
        );
        let item = LibraryDragItem::new("Or", "Or");
        assert_eq!(
            drop_place_event(&item, Vec2::new(23.0, 27.0)),
            CanvasEvent::PlaceElement {
                element_name: "Or".to_string(),
                x: 20,
                y: 30
            }
        );
    }

    #[test]
    fn scrollbar_layout_hides_when_circuit_fits() {
        let camera = Camera {
            center: Vec2::new(0.0, 0.0),
            zoom: 1.0,
            viewport_w: 800.0,
            viewport_h: 600.0,
        };
        let layout = scrollbar_layout(&camera, Rect::new(0.0, 0.0, 100.0, 100.0));
        assert_eq!(layout, ScrollbarLayout::default());
        let empty = Camera::default();
        assert_eq!(
            scrollbar_layout(&empty, Rect::new(0.0, 0.0, 1000.0, 1000.0)),
            ScrollbarLayout::default()
        );
    }

    #[test]
    fn scrollbar_layout_positions_thumbs() {
        let camera = Camera {
            center: Vec2::new(1000.0, 500.0),
            zoom: 1.0,
            viewport_w: 800.0,
            viewport_h: 600.0,
        };
        let layout = scrollbar_layout(&camera, Rect::new(0.0, 0.0, 2000.0, 1000.0));
        let h = layout.horizontal.unwrap();
        assert_eq!(h.axis, ScrollAxis::Horizontal);
        assert_eq!(h.track, Rect::new(4.0, 586.0, 780.0, 10.0));
        assert!((h.thumb.x - 264.0).abs() < 0.01);
        assert!((h.thumb.y - 586.0).abs() < 0.01);
        assert!((h.thumb.w - 260.0).abs() < 0.01);
        assert!((h.thumb.h - 10.0).abs() < 0.01);

        let v = layout.vertical.unwrap();
        assert_eq!(v.axis, ScrollAxis::Vertical);
        assert_eq!(v.track, Rect::new(786.0, 4.0, 10.0, 580.0));
        assert!((v.thumb.x - 786.0).abs() < 0.01);
        assert!((v.thumb.y - 169.7143).abs() < 0.01);
        assert!((v.thumb.w - 10.0).abs() < 0.01);
        assert!((v.thumb.h - 248.5714).abs() < 0.01);
    }

    #[test]
    fn scrollbar_layout_single_axis() {
        let camera = Camera {
            center: Vec2::new(1000.0, 0.0),
            zoom: 1.0,
            viewport_w: 800.0,
            viewport_h: 600.0,
        };
        let layout = scrollbar_layout(&camera, Rect::new(0.0, 0.0, 2000.0, 100.0));
        let h = layout.horizontal.unwrap();
        assert_eq!(h.track, Rect::new(4.0, 586.0, 792.0, 10.0));
        assert!((h.thumb.x - 268.0).abs() < 0.01);
        assert!((h.thumb.w - 264.0).abs() < 0.01);
        assert!(layout.vertical.is_none());
    }

    #[test]
    fn scrollbar_hit_detects_thumb_and_track() {
        let camera = Camera {
            center: Vec2::new(1000.0, 500.0),
            zoom: 1.0,
            viewport_w: 800.0,
            viewport_h: 600.0,
        };
        let layout = scrollbar_layout(&camera, Rect::new(0.0, 0.0, 2000.0, 1000.0));
        assert_eq!(
            scrollbar_hit(&layout, Vec2::new(300.0, 590.0)),
            Some((ScrollAxis::Horizontal, 36.0))
        );
        assert_eq!(
            scrollbar_hit(&layout, Vec2::new(10.0, 590.0)),
            Some((ScrollAxis::Horizontal, 130.0))
        );
        let v = layout.vertical.unwrap();
        assert_eq!(
            scrollbar_hit(&layout, Vec2::new(790.0, 100.0)),
            Some((ScrollAxis::Vertical, v.thumb.h * 0.5))
        );
        assert_eq!(scrollbar_hit(&layout, Vec2::new(400.0, 300.0)), None);
    }

    #[test]
    fn scrollbar_drag_maps_thumb_to_center() {
        let camera = Camera {
            center: Vec2::new(1000.0, 500.0),
            zoom: 1.0,
            viewport_w: 800.0,
            viewport_h: 600.0,
        };
        let layout = scrollbar_layout(&camera, Rect::new(0.0, 0.0, 2000.0, 1000.0));
        let start = scrollbar_drag_center(
            &camera,
            &layout,
            ScrollAxis::Horizontal,
            Vec2::new(4.0, 590.0),
            0.0,
        )
        .unwrap();
        assert!((start.x - 200.0).abs() < 0.01);
        assert!((start.y - 500.0).abs() < 0.01);
        let end = scrollbar_drag_center(
            &camera,
            &layout,
            ScrollAxis::Horizontal,
            Vec2::new(524.0, 590.0),
            0.0,
        )
        .unwrap();
        assert!((end.x - 1800.0).abs() < 0.01);
        let grabbed = scrollbar_drag_center(
            &camera,
            &layout,
            ScrollAxis::Horizontal,
            Vec2::new(300.0, 590.0),
            36.0,
        )
        .unwrap();
        assert!((grabbed.x - 1000.0).abs() < 0.01);
        let top = scrollbar_drag_center(
            &camera,
            &layout,
            ScrollAxis::Vertical,
            Vec2::new(790.0, 4.0),
            0.0,
        )
        .unwrap();
        assert!((top.y - 100.0).abs() < 0.01);
        assert!((top.x - 1000.0).abs() < 0.01);
        let bottom = scrollbar_drag_center(
            &camera,
            &layout,
            ScrollAxis::Vertical,
            Vec2::new(790.0, 335.4286),
            0.0,
        )
        .unwrap();
        assert!((bottom.y - 900.0).abs() < 0.01);
    }

    #[test]
    fn scrollbar_thumbs_reach_track_ends() {
        let scene = Rect::new(0.0, 0.0, 2000.0, 1000.0);
        let start_cam = Camera {
            center: Vec2::new(200.0, 100.0),
            zoom: 1.0,
            viewport_w: 800.0,
            viewport_h: 600.0,
        };
        let layout = scrollbar_layout(&start_cam, scene);
        let h = layout.horizontal.unwrap();
        let v = layout.vertical.unwrap();
        assert!((h.thumb.x - 4.0).abs() < 0.01);
        assert!((v.thumb.y - 4.0).abs() < 0.01);

        let end_cam = Camera {
            center: Vec2::new(1800.0, 900.0),
            zoom: 1.0,
            viewport_w: 800.0,
            viewport_h: 600.0,
        };
        let layout = scrollbar_layout(&end_cam, scene);
        let h = layout.horizontal.unwrap();
        let v = layout.vertical.unwrap();
        assert!((h.thumb.x - 524.0).abs() < 0.01);
        assert!((v.thumb.y - 335.4286).abs() < 0.01);
    }
}
