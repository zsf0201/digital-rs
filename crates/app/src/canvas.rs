//! Interactive GPUI schematic canvas backed by `digital-scene`'s draw list.

use std::cell::RefCell;
use std::rc::Rc;

use digital_scene::{
    BoxSelectMode, Camera, DrawCommand, DrawList, DrawOptions, GridStyle, Hit, Palette, Rect,
    Schematic, TextAlign, Vec2, build_draw_list, snap_point,
};
use gpui::{
    App, BorderStyle, Bounds, Context, CursorStyle, EventEmitter, FocusHandle, Focusable,
    KeyDownEvent, LineCap, LineJoin, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent,
    PathBuilder, PathStyle, Pixels, Point, Render, ScrollDelta, ScrollEvent, SharedString,
    StrokeOptions, TextRun, Window, canvas, div, font, point, prelude::*, px, quad, rgba, size,
};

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

struct PaintFrame {
    dl: DrawList,
    font_ui: String,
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
        }
    }

    pub fn set_scene(&mut self, scene: Schematic, cx: &mut Context<Self>) {
        self.scene = scene;
        self.clamp_selection();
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
        if self.camera.viewport_w <= 0.0 || self.camera.viewport_h <= 0.0 {
            self.pending_fit = true;
        } else {
            self.camera.fit(self.scene.bbox, 40.0);
        }
        cx.notify();
    }

    pub fn reset_zoom(&mut self, cx: &mut Context<Self>) {
        self.camera.zoom = 1.0;
        cx.notify();
    }

    pub fn zoom(&self) -> f32 {
        self.camera.zoom
    }

    pub fn focus(&self, window: &mut Window, cx: &mut Context<Self>) {
        let handle = self.focus_handle(cx);
        window.focus(&handle, cx);
    }

    fn clamp_selection(&mut self) {
        let elements = &self.scene.elements;
        self.selected_elements
            .retain(|idx| elements.iter().any(|el| el.index == *idx));
        let wire_len = self.scene.wires.len();
        self.selected_wires.retain(|&i| i < wire_len);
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
                let p = snap_point(world);
                cx.emit(CanvasEvent::PlaceAt {
                    x: p.x.round() as i64,
                    y: p.y.round() as i64,
                });
            }
            CanvasTool::Wire => {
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
                let raw_dx = (current_world.x - start_world.x).round() as i64;
                let raw_dy = (current_world.y - start_world.y).round() as i64;
                let (dx, dy) = snap_delta(raw_dx, raw_dy);
                if dx != 0 || dy != 0 {
                    cx.emit(CanvasEvent::MoveElements { indices, dx, dy });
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

fn canvas_cursor(tool: &CanvasTool, dragging_pan: bool) -> CursorStyle {
    if dragging_pan {
        CursorStyle::ClosedHand
    } else {
        match tool {
            CanvasTool::Select => CursorStyle::Arrow,
            CanvasTool::Wire | CanvasTool::Place(_) => CursorStyle::Crosshair,
        }
    }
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
                let (dl, cam, font_ui, pending_fit) = {
                    let this = entity.read(cx);
                    let mut cam = this.camera;
                    cam.set_viewport(w, h);
                    let pending_fit = this.pending_fit;
                    if pending_fit {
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
                    (dl, cam, this.font_ui.clone(), pending_fit)
                };
                if pending_fit {
                    entity.update(cx, |this, cx| {
                        this.pending_fit = false;
                        this.camera = cam;
                        cx.notify();
                    });
                }
                PaintFrame { dl, font_ui }
            }
        };

        let paint =
            move |bounds: Bounds<Pixels>, frame: PaintFrame, window: &mut Window, cx: &mut App| {
                paint_commands(&frame.dl, bounds.origin, &frame.font_ui, window, cx);
            };

        let dragging_pan = matches!(self.drag, Some(DragState::Pan { .. }));
        let bg = self.palette.canvas_bg;
        div()
            .relative()
            .size_full()
            .overflow_hidden()
            .bg(rgba(bg))
            .cursor(canvas_cursor(&self.tool, dragging_pan))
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
            )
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
}
