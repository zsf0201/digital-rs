//! Interactive GPUI schematic canvas backed by `digital-scene`'s draw list.

use std::cell::RefCell;
use std::rc::Rc;

use digital_scene::{
    BoxSelectMode, Camera, DrawCommand, DrawList, DrawOptions, GridStyle, Hit, Palette, Rect,
    Schematic, TextAlign, Vec2, build_draw_list, snap_point,
};
use digital_ui::widgets::space;
use digital_ui::{Language, Theme, t};
use gpui::{
    App, BorderStyle, Bounds, Context, CursorStyle, EventEmitter, FocusHandle, Focusable,
    KeyDownEvent, LineCap, LineJoin, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent,
    PathBuilder, PathStyle, Pixels, Point, Render, ScrollDelta, ScrollEvent, SharedString,
    StrokeOptions, TextRun, Window, canvas, div, font, point, prelude::*, px, quad, rgba, size,
};

use crate::skin;

/// Active canvas tool mode.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CanvasTool {
    Select,
    Wire,
    Place(String),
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
        dx: i64,
        dy: i64,
    },
    AddWire {
        p1: (i64, i64),
        p2: (i64, i64),
    },
    ToggleInput(usize),
    PlaceAt {
        x: i64,
        y: i64,
    },
    CancelMode,
}

#[derive(Clone, Copy, Debug, Default)]
struct CanvasMetrics {
    origin_x: f32,
    origin_y: f32,
    width: f32,
    height: f32,
}

enum DragState {
    Pan {
        last_screen: Vec2,
    },
    Move {
        indices: Vec<usize>,
        start_world: Vec2,
        current_world: Vec2,
        moved: bool,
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

struct PaintFrame {
    dl: DrawList,
    font_ui: String,
    highlights: Vec<HighlightRect>,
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
    hover: Option<Hit>,
    marquee: Option<Rect>,
    marquee_start: Option<Vec2>,
    wire_start: Option<Vec2>,
    mouse_world: Vec2,
    drag: Option<DragState>,
    press_on_in: Option<usize>,
    pending_fit: bool,
    pending_reset: bool,
    locked: bool,
    lang: Language,
    highlighted_elements: Vec<usize>,
    highlight_current: Option<usize>,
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
            hover: None,
            marquee: None,
            marquee_start: None,
            wire_start: None,
            mouse_world: Vec2::ZERO,
            drag: None,
            press_on_in: None,
            pending_fit: false,
            pending_reset: false,
            locked: false,
            lang: Language::default(),
            highlighted_elements: Vec::new(),
            highlight_current: None,
        }
    }

    pub fn set_scene(&mut self, scene: Schematic, cx: &mut Context<Self>) {
        self.scene = scene;
        self.clamp_selection();
        self.clamp_highlights();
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
            self.marquee = None;
            self.marquee_start = None;
            self.tool = tool;
            cx.notify();
        }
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

    pub fn set_wire_levels(&mut self, levels: Vec<Option<u8>>, cx: &mut Context<Self>) {
        self.wire_levels = levels;
        cx.notify();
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
            self.marquee = None;
            self.marquee_start = None;
            self.drag = None;
            self.press_on_in = None;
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
        let (dx, dy) = match ev.delta {
            ScrollDelta::Pixels(p) => (p.x.as_f32(), p.y.as_f32()),
            ScrollDelta::Lines(p) => (p.x * 40.0, p.y * 40.0),
        };
        let local = self.local_pos(ev.position);
        if ev.modifiers.control {
            let factor = (dy * 0.002).exp();
            self.camera.zoom_at(local, factor);
        } else if ev.modifiers.shift {
            self.camera.pan_by_pixels(dy, dx);
        } else if dy.abs() > f32::EPSILON {
            let factor = (dy * 0.0018).exp();
            self.camera.zoom_at(local, factor);
        } else if dx.abs() > f32::EPSILON {
            self.camera.pan_by_pixels(dx, 0.0);
        }
        cx.notify();
    }

    fn on_mouse_down(&mut self, ev: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.focus_handle, cx);
        let local = self.local_pos(ev.position);
        let world = self.camera.screen_to_world(local);
        self.mouse_world = world;

        if ev.button == MouseButton::Right || ev.button == MouseButton::Middle {
            self.drag = Some(DragState::Pan { last_screen: local });
            cx.notify();
            return;
        }
        if ev.button != MouseButton::Left {
            return;
        }

        match self.tool.clone() {
            CanvasTool::Place(_) => {
                if !edit_allowed(self.locked) {
                    return;
                }
                let p = snap_point(world);
                cx.emit(CanvasEvent::PlaceAt {
                    x: p.x.round() as i64,
                    y: p.y.round() as i64,
                });
            }
            CanvasTool::Wire => {
                if !edit_allowed(self.locked) {
                    return;
                }
                let target = self.wire_endpoint_for(local, world);
                if let Some(start) = self.wire_start.take() {
                    cx.emit(CanvasEvent::AddWire {
                        p1: (start.x.round() as i64, start.y.round() as i64),
                        p2: (target.x.round() as i64, target.y.round() as i64),
                    });
                } else {
                    self.wire_start = Some(target);
                }
                cx.notify();
            }
            CanvasTool::Select => self.select_mouse_down(local, world, ev.modifiers.shift, cx),
        }
    }

    fn wire_endpoint_for(&self, local: Vec2, world: Vec2) -> Vec2 {
        match self.scene.hit_test_screen(local, &self.camera) {
            Some(Hit::Pin { element, pin_index }) => self
                .scene
                .element_by_index(element)
                .and_then(|el| el.pin_world_pos(pin_index))
                .map(snap_point)
                .unwrap_or_else(|| snap_point(world)),
            _ => snap_point(world),
        }
    }

    fn select_mouse_down(&mut self, local: Vec2, world: Vec2, shift: bool, cx: &mut Context<Self>) {
        self.press_on_in = None;
        match self.scene.hit_test_screen(local, &self.camera) {
            Some(Hit::Pin { element, .. }) | Some(Hit::Element(element)) => {
                let is_in = self
                    .scene
                    .element_by_index(element)
                    .map(|el| el.element_name == "In")
                    .unwrap_or(false);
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
                let indices = self.selected_elements.clone();
                self.drag = Some(DragState::Move {
                    indices,
                    start_world: world,
                    current_world: world,
                    moved: false,
                });
            }
            Some(Hit::Wire(wi)) => {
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

        match &mut self.drag {
            Some(DragState::Pan { last_screen }) => {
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
                if (world.x - start_world.x).abs() > 2.0 || (world.y - start_world.y).abs() > 2.0 {
                    *moved = true;
                    self.press_on_in = None;
                }
            }
            None => {
                if let Some(start) = self.marquee_start {
                    self.marquee = Some(Rect::from_two(start, world));
                } else {
                    self.hover = self.scene.hit_test_screen(local, &self.camera);
                }
            }
        }
        cx.notify();
    }

    fn on_mouse_up(&mut self, ev: &MouseUpEvent, _window: &mut Window, cx: &mut Context<Self>) {
        if ev.button == MouseButton::Right || ev.button == MouseButton::Middle {
            if matches!(self.drag, Some(DragState::Pan { .. })) {
                self.drag = None;
            }
            cx.notify();
            return;
        }
        if ev.button != MouseButton::Left {
            return;
        }
        if let Some(DragState::Move {
            indices,
            start_world,
            current_world,
            moved,
        }) = self.drag.take()
        {
            if moved {
                if edit_allowed(self.locked) {
                    let raw_dx = (current_world.x - start_world.x).round() as i64;
                    let raw_dy = (current_world.y - start_world.y).round() as i64;
                    let (dx, dy) = snap_delta(raw_dx, raw_dy);
                    if dx != 0 || dy != 0 {
                        cx.emit(CanvasEvent::MoveElements { indices, dx, dy });
                    }
                }
            } else if let Some(idx) = self.press_on_in.take() {
                cx.emit(CanvasEvent::ToggleInput(idx));
            }
        }
        self.press_on_in = None;
        if let (Some(start), Some(rect)) = (self.marquee_start.take(), self.marquee.take()) {
            let r = Rect::from_two(start, rect.min());
            if r.w > 1.0 || r.h > 1.0 {
                let sel = self.scene.box_select(r, BoxSelectMode::Intersect);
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
        if ev.keystroke.key == "escape" {
            let interacting = self.wire_start.is_some()
                || self.marquee.is_some()
                || self.marquee_start.is_some()
                || self.drag.is_some()
                || !matches!(self.tool, CanvasTool::Select);
            if interacting {
                self.wire_start = None;
                self.marquee = None;
                self.marquee_start = None;
                self.drag = None;
                cx.stop_propagation();
                cx.emit(CanvasEvent::CancelMode);
                cx.notify();
            }
        }
    }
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

fn edit_allowed(locked: bool) -> bool {
    !locked
}

fn canvas_cursor(tool: &CanvasTool, dragging_pan: bool, locked: bool) -> CursorStyle {
    if dragging_pan {
        CursorStyle::ClosedHand
    } else if locked && !matches!(tool, CanvasTool::Select) {
        CursorStyle::OperationNotAllowed
    } else {
        match tool {
            CanvasTool::Select => CursorStyle::Arrow,
            CanvasTool::Wire | CanvasTool::Place(_) => CursorStyle::Crosshair,
        }
    }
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

impl Render for SchematicCanvas {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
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
                let (dl, cam, font_ui, pending_fit, pending_reset, highlights) = {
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
                    let opts = DrawOptions {
                        show_grid: this.show_grid,
                        grid_style,
                        selected_elements: &this.selected_elements,
                        selected_wires: &this.selected_wires,
                        hover: this.hover,
                        marquee: this.marquee,
                        wire_preview: this.wire_start.map(|s| (s, snap_point(this.mouse_world))),
                        wire_levels: if this.wire_levels.is_empty() {
                            None
                        } else {
                            Some(this.wire_levels.as_slice())
                        },
                    };
                    let dl = build_draw_list(&this.scene, &cam, &this.palette, &opts);
                    let highlights = compute_highlight_rects(
                        &this.scene,
                        &cam,
                        &this.highlighted_elements,
                        this.highlight_current,
                    );
                    (
                        dl,
                        cam,
                        this.font_ui.clone(),
                        pending_fit,
                        pending_reset,
                        highlights,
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
                }
            }
        };

        let paint =
            move |bounds: Bounds<Pixels>, frame: PaintFrame, window: &mut Window, cx: &mut App| {
                paint_commands(&frame.dl, bounds.origin, &frame.font_ui, window, cx);
                paint_highlights(&frame.highlights, bounds.origin, window, cx);
            };

        let dragging_pan = matches!(self.drag, Some(DragState::Pan { .. }));
        let bg = self.palette.canvas_bg;
        let mut root = div()
            .relative()
            .size_full()
            .overflow_hidden()
            .bg(rgba(bg))
            .cursor(canvas_cursor(&self.tool, dragging_pan, self.locked))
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
            .child(
                canvas(prepaint, paint)
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full(),
            );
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
    for cmd in commands {
        match cmd {
            DrawCommand::Line {
                from,
                to,
                color,
                width,
            } => {
                let mut pb = PathBuilder::stroke(px(width.max(0.5)))
                    .with_style(PathStyle::Stroke(stroke_style(*width)));
                pb.move_to(to_point(*from, origin));
                pb.line_to(to_point(*to, origin));
                if let Ok(path) = pb.build() {
                    window.paint_path(path, rgba(*color));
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
                    font: font(font_ui.to_string()),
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
            tokens.accent
        };
        let fill = if highlight.current {
            skin::alpha(tokens.accent_soft, 0.45)
        } else {
            tokens.accent_soft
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
        assert!(edit_allowed(false));
        assert!(!edit_allowed(true));
        assert_eq!(
            canvas_cursor(&CanvasTool::Select, false, false),
            CursorStyle::Arrow
        );
        assert_eq!(
            canvas_cursor(&CanvasTool::Wire, false, false),
            CursorStyle::Crosshair
        );
        assert_eq!(
            canvas_cursor(&CanvasTool::Place("And".into()), false, false),
            CursorStyle::Crosshair
        );
        assert_eq!(
            canvas_cursor(&CanvasTool::Place("And".into()), false, true),
            CursorStyle::OperationNotAllowed
        );
        assert_eq!(
            canvas_cursor(&CanvasTool::Wire, false, true),
            CursorStyle::OperationNotAllowed
        );
        assert_eq!(
            canvas_cursor(&CanvasTool::Select, false, true),
            CursorStyle::Arrow
        );
        assert_eq!(
            canvas_cursor(&CanvasTool::Select, true, true),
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
}
