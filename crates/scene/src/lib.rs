//! `scene` — platform-independent 2D schematic scene for the Digital-RS spike.
//!
//! The crate deliberately has no UI dependencies: it owns the document model
//! (`Scene`), the camera (`Camera`) and the conversion from world space into a
//! flat, GPU-friendly `DrawList` (culled, LOD-reduced, in screen pixels).
//! A UI layer only has to turn `DrawList` primitives into paint calls.

use std::f32::consts::PI;

// ---------------------------------------------------------------------------
// Basic geometry
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Vec2 {
    pub x: f32,
    pub y: f32,
}

impl Vec2 {
    pub const ZERO: Self = Self { x: 0.0, y: 0.0 };

    pub const fn new(x: f32, y: f32) -> Self {
        Self { x, y }
    }

    pub fn scale(self, s: f32) -> Self {
        Self::new(self.x * s, self.y * s)
    }
}

impl std::ops::Add for Vec2 {
    type Output = Self;

    fn add(self, o: Self) -> Self {
        Self::new(self.x + o.x, self.y + o.y)
    }
}

impl std::ops::Sub for Vec2 {
    type Output = Self;

    fn sub(self, o: Self) -> Self {
        Self::new(self.x - o.x, self.y - o.y)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    pub const fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }

    pub fn right(&self) -> f32 {
        self.x + self.w
    }

    pub fn bottom(&self) -> f32 {
        self.y + self.h
    }

    pub fn center(&self) -> Vec2 {
        Vec2::new(self.x + self.w * 0.5, self.y + self.h * 0.5)
    }

    pub fn contains(&self, p: Vec2) -> bool {
        p.x >= self.x && p.x <= self.right() && p.y >= self.y && p.y <= self.bottom()
    }

    pub fn intersects(&self, o: &Rect) -> bool {
        self.x < o.right() && o.x < self.right() && self.y < o.bottom() && o.y < self.bottom()
    }

    pub fn from_points(a: Vec2, b: Vec2) -> Self {
        let x = a.x.min(b.x);
        let y = a.y.min(b.y);
        Self::new(x, y, (a.x - b.x).abs(), (a.y - b.y).abs())
    }

    pub fn union(&self, o: &Rect) -> Self {
        let x = self.x.min(o.x);
        let y = self.y.min(o.y);
        let r = self.right().max(o.right());
        let b = self.bottom().max(o.bottom());
        Self::new(x, y, r - x, b - y)
    }
}

// ---------------------------------------------------------------------------
// Camera
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Camera {
    /// World coordinate shown at the center of the viewport.
    pub center: Vec2,
    /// Pixels per world unit.
    pub zoom: f32,
    pub viewport_w: f32,
    pub viewport_h: f32,
}

impl Default for Camera {
    fn default() -> Self {
        Self {
            center: Vec2::ZERO,
            zoom: 1.0,
            viewport_w: 0.0,
            viewport_h: 0.0,
        }
    }
}

impl Camera {
    pub const MIN_ZOOM: f32 = 0.04;
    pub const MAX_ZOOM: f32 = 8.0;

    pub fn world_to_screen(&self, p: Vec2) -> Vec2 {
        Vec2::new(
            (p.x - self.center.x) * self.zoom + self.viewport_w * 0.5,
            (p.y - self.center.y) * self.zoom + self.viewport_h * 0.5,
        )
    }

    pub fn screen_to_world(&self, p: Vec2) -> Vec2 {
        Vec2::new(
            (p.x - self.viewport_w * 0.5) / self.zoom + self.center.x,
            (p.y - self.viewport_h * 0.5) / self.zoom + self.center.y,
        )
    }

    /// Zoom by `factor` while keeping the world point under `screen` fixed.
    pub fn zoom_at(&mut self, screen: Vec2, factor: f32) {
        let before = self.screen_to_world(screen);
        self.zoom = (self.zoom * factor).clamp(Self::MIN_ZOOM, Self::MAX_ZOOM);
        let after = self.screen_to_world(screen);
        self.center = self.center + (before - after);
    }

    /// Pan by a delta given in screen pixels.
    pub fn pan_by_pixels(&mut self, dx: f32, dy: f32) {
        self.center.x -= dx / self.zoom;
        self.center.y -= dy / self.zoom;
    }

    pub fn visible_world_rect(&self) -> Rect {
        let tl = self.screen_to_world(Vec2::ZERO);
        let br = self.screen_to_world(Vec2::new(self.viewport_w, self.viewport_h));
        Rect::new(tl.x, tl.y, br.x - tl.x, br.y - tl.y)
    }

    /// Fit `bounds` into the current viewport with a margin given in pixels.
    pub fn fit(&mut self, bounds: Rect, margin_px: f32) {
        if self.viewport_w <= 1.0 || self.viewport_h <= 1.0 || bounds.w <= 1.0 || bounds.h <= 1.0 {
            return;
        }
        let avail_w = (self.viewport_w - 2.0 * margin_px).max(64.0);
        let avail_h = (self.viewport_h - 2.0 * margin_px).max(64.0);
        self.zoom = (avail_w / bounds.w)
            .min(avail_h / bounds.h)
            .clamp(Self::MIN_ZOOM, Self::MAX_ZOOM);
        self.center = bounds.center();
    }
}

// ---------------------------------------------------------------------------
// Document model
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Logic {
    Low,
    High,
    Unknown,
    HighZ,
}

impl Logic {
    pub fn color(self) -> u32 {
        match self {
            Logic::Low => COLOR_STATE_LOW,
            Logic::High => COLOR_STATE_HIGH,
            Logic::Unknown => COLOR_STATE_UNKNOWN,
            Logic::HighZ => COLOR_STATE_HIGHZ,
        }
    }

    pub fn wire_color(self) -> u32 {
        match self {
            Logic::Low => COLOR_WIRE_LOW,
            Logic::High => COLOR_WIRE_HIGH,
            Logic::Unknown => COLOR_WIRE_UNKNOWN,
            Logic::HighZ => COLOR_WIRE_HIGHZ,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SymbolKind {
    And,
    Or,
    Xor,
    Not,
    Dff,
}

impl SymbolKind {
    pub fn label(self) -> &'static str {
        match self {
            SymbolKind::And => "AND",
            SymbolKind::Or => "OR",
            SymbolKind::Xor => "XOR",
            SymbolKind::Not => "NOT",
            SymbolKind::Dff => "DFF",
        }
    }

    pub fn input_count(self) -> usize {
        match self {
            SymbolKind::Not => 1,
            _ => 2,
        }
    }
}

/// Symbol body size in world units, without pins.
pub const SYM_W: f32 = 72.0;
pub const SYM_H: f32 = 48.0;
/// Length of the pin stub outside the body.
pub const PIN_LEN: f32 = 14.0;

#[derive(Clone, Debug)]
pub struct Symbol {
    pub kind: SymbolKind,
    /// Top-left corner of the 72x48 body, in world coordinates.
    pub pos: Vec2,
    pub name: String,
    pub state: Logic,
    pub selected: bool,
}

impl Symbol {
    /// Bounds used for hit-testing and rubber-band selection.
    pub fn bounds(&self) -> Rect {
        Rect::new(self.pos.x - 4.0, self.pos.y - 2.0, SYM_W + 8.0, SYM_H + 4.0)
    }

    /// World coordinates where wires attach to the input pins.
    pub fn input_pins(&self) -> Vec<Vec2> {
        match self.kind {
            SymbolKind::Not => vec![Vec2::new(self.pos.x - PIN_LEN, self.pos.y + 24.0)],
            _ => vec![
                Vec2::new(self.pos.x - PIN_LEN, self.pos.y + 14.0),
                Vec2::new(self.pos.x - PIN_LEN, self.pos.y + 34.0),
            ],
        }
    }

    /// World coordinate where wires attach to the output pin.
    pub fn output_pin(&self) -> Vec2 {
        Vec2::new(self.pos.x + SYM_W + PIN_LEN, self.pos.y + 24.0)
    }

    pub fn center(&self) -> Vec2 {
        Vec2::new(self.pos.x + SYM_W * 0.5, self.pos.y + SYM_H * 0.5)
    }
}

/// Sentinel `pulse` value for wires that never animate.
pub const PULSE_STATIC: u8 = 255;

#[derive(Clone, Copy, Debug)]
pub struct Wire {
    /// Up to four orthogonal route points in world coordinates.
    pub pts: [Vec2; 4],
    pub n: u8,
    pub state: Logic,
    /// 0..=3 for wires that participate in the running animation, otherwise
    /// `PULSE_STATIC`.
    pub pulse: u8,
}

impl Wire {
    pub fn points(&self) -> &[Vec2] {
        &self.pts[..self.n as usize]
    }

    pub fn bbox(&self) -> Rect {
        let pts = self.points();
        let mut min = pts[0];
        let mut max = pts[0];
        for p in &pts[1..] {
            min.x = min.x.min(p.x);
            min.y = min.y.min(p.y);
            max.x = max.x.max(p.x);
            max.y = max.y.max(p.y);
        }
        Rect::new(min.x, min.y, max.x - min.x, max.y - min.y)
    }
}

#[derive(Clone, Debug, Default)]
pub struct Scene {
    pub symbols: Vec<Symbol>,
    pub wires: Vec<Wire>,
}

impl Scene {
    pub fn bounds(&self) -> Rect {
        let mut acc: Option<Rect> = None;
        for s in &self.symbols {
            let b = s.bounds();
            acc = Some(match acc {
                Some(a) => a.union(&b),
                None => b,
            });
        }
        for w in &self.wires {
            let b = w.bbox();
            acc = Some(match acc {
                Some(a) => a.union(&b),
                None => b,
            });
        }
        acc.unwrap_or(Rect::new(0.0, 0.0, 100.0, 100.0))
    }

    /// Top-most symbol under a world-space point.
    pub fn hit_test(&self, world: Vec2) -> Option<usize> {
        self.symbols
            .iter()
            .enumerate()
            .rev()
            .find(|(_, s)| s.bounds().contains(world))
            .map(|(i, _)| i)
    }

    pub fn selected_count(&self) -> usize {
        self.symbols.iter().filter(|s| s.selected).count()
    }

    pub fn single_selected(&self) -> Option<usize> {
        let mut found = None;
        for (i, s) in self.symbols.iter().enumerate() {
            if s.selected {
                if found.is_some() {
                    return None;
                }
                found = Some(i);
            }
        }
        found
    }

    /// Advance the simulated activity pattern by `tick` (called while the
    /// "Animate" toggle is on). Static wires keep their state.
    pub fn apply_tick(&mut self, tick: u32) {
        for w in &mut self.wires {
            if w.pulse != PULSE_STATIC {
                w.state = if ((tick / 2) + w.pulse as u32).is_multiple_of(5) {
                    Logic::High
                } else {
                    Logic::Low
                };
            }
        }
    }

    /// Deterministically generate a benchmark schematic with `sym_count`
    /// logic symbols and `wire_count` orthogonal wires.
    pub fn generate_benchmark(sym_count: usize, wire_count: usize) -> Self {
        let sym_count = sym_count.max(1);
        let cols = ((sym_count as f32 * 1.7).sqrt().ceil() as usize).max(1);
        let rows = sym_count.div_ceil(cols);
        let mut rng = Rng::new(0xD161_7A15);

        let kinds = [
            SymbolKind::And,
            SymbolKind::And,
            SymbolKind::And,
            SymbolKind::Or,
            SymbolKind::Or,
            SymbolKind::Xor,
            SymbolKind::Not,
            SymbolKind::Dff,
        ];
        let states = [
            Logic::Low,
            Logic::Low,
            Logic::High,
            Logic::High,
            Logic::High,
            Logic::Unknown,
        ];

        let mut symbols = Vec::with_capacity(sym_count);
        for i in 0..sym_count {
            let col = i % cols;
            let row = i / cols;
            let jitter_x = (rng.f32() - 0.5) * 20.0;
            let jitter_y = (rng.f32() - 0.5) * 12.0;
            let pos = Vec2::new(
                GRID_ORIGIN_X + col as f32 * CELL_W + 44.0 + jitter_x,
                GRID_ORIGIN_Y + row as f32 * CELL_H + 32.0 + jitter_y,
            );
            let kind = kinds[rng.range(kinds.len())];
            let state = states[rng.range(states.len())];
            symbols.push(Symbol {
                kind,
                pos,
                name: format!("U{:04}", i + 1),
                state,
                selected: false,
            });
        }

        let mut wires = Vec::with_capacity(wire_count);
        let mut attempts = 0usize;
        while wires.len() < wire_count && attempts < wire_count * 8 {
            attempts += 1;
            let a = rng.range(sym_count);
            let a_col = a % cols;
            let a_row = a / cols;
            let d_col = 1 + rng.range(5.min(cols.saturating_sub(a_col + 1)).max(1));
            let b_col = a_col + d_col;
            if b_col >= cols {
                continue;
            }
            let d_row = rng.range(5) as isize - 2;
            let b_row = a_row as isize + d_row;
            if b_row < 0 || b_row as usize >= rows {
                continue;
            }
            let b = b_row as usize * cols + b_col;
            if b >= sym_count {
                continue;
            }
            let from = symbols[a].output_pin();
            let pins = symbols[b].input_pins();
            let to = pins[rng.range(pins.len())];
            let dx = to.x - from.x;
            if dx < 56.0 {
                continue;
            }
            let mid_x = from.x + 28.0 + rng.f32() * (dx - 56.0);
            let active = rng.range(100) < 72;
            let (state, pulse) = if active {
                let s = if rng.range(100) < 55 {
                    Logic::High
                } else {
                    Logic::Low
                };
                (s, rng.range(4) as u8)
            } else {
                let s = if rng.range(100) < 60 {
                    Logic::HighZ
                } else {
                    Logic::Unknown
                };
                (s, PULSE_STATIC)
            };
            wires.push(Wire {
                pts: [from, Vec2::new(mid_x, from.y), Vec2::new(mid_x, to.y), to],
                n: 4,
                state,
                pulse,
            });
        }

        let mut scene = Self { symbols, wires };
        scene.apply_tick(0);
        scene
    }
}

const GRID_ORIGIN_X: f32 = 120.0;
const GRID_ORIGIN_Y: f32 = 110.0;
const CELL_W: f32 = 196.0;
const CELL_H: f32 = 132.0;

// ---------------------------------------------------------------------------
// Draw list
// ---------------------------------------------------------------------------

// Dark "slate + teal/cyan" palette, RGBA packed as 0xRRGGBBAA.
pub const COLOR_BG: u32 = 0x0B0F14FF;
pub const COLOR_GRID_MINOR: u32 = 0x101823FF;
pub const COLOR_GRID_MAJOR: u32 = 0x182331FF;
pub const COLOR_WIRE_LOW: u32 = 0x3E4E66FF;
pub const COLOR_WIRE_HIGH: u32 = 0x2DD4BFFF;
pub const COLOR_WIRE_UNKNOWN: u32 = 0xF59E0BFF;
pub const COLOR_WIRE_HIGHZ: u32 = 0x5B6B82FF;
pub const COLOR_SYMBOL_FILL: u32 = 0x131C28FF;
pub const COLOR_SYMBOL_FILL_SEL: u32 = 0x13293EFF;
pub const COLOR_SYMBOL_STROKE: u32 = 0x7D93B2FF;
pub const COLOR_SYMBOL_STROKE_SEL: u32 = 0x38BDF8FF;
pub const COLOR_GLYPH: u32 = 0xD5E1F2FF;
pub const COLOR_PIN: u32 = 0x6E84A3FF;
pub const COLOR_STATE_LOW: u32 = 0x64748BFF;
pub const COLOR_STATE_HIGH: u32 = 0x2DD4BFFF;
pub const COLOR_STATE_UNKNOWN: u32 = 0xF59E0BFF;
pub const COLOR_STATE_HIGHZ: u32 = 0x475569FF;
pub const COLOR_LABEL: u32 = 0x9FB0C7FF;
pub const COLOR_LABEL_SEL: u32 = 0xE0F2FEFF;
pub const COLOR_RUBBER_FILL: u32 = 0x38BDF824;
pub const COLOR_RUBBER_BORDER: u32 = 0x38BDF8D9;

/// Below this zoom, symbols are drawn as plain rounded boxes.
pub const DETAIL_MIN_ZOOM: f32 = 0.38;
/// Label font size in world units.
pub const LABEL_WORLD_PX: f32 = 12.5;
/// Labels are hidden until their on-screen size reaches this many pixels.
pub const LABEL_MIN_SCREEN_PX: f32 = 9.5;

#[derive(Clone, Copy, Debug, Default)]
pub struct QuadCmd {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub color: u32,
    pub radius: f32,
    pub border_w: f32,
    pub border_color: u32,
}

/// A single closed (fill) or open (stroke) polyline indexing `DrawList::points`.
#[derive(Clone, Copy, Debug)]
pub struct PathCmd {
    pub start: u32,
    pub len: u32,
    pub color: u32,
    /// Stroke width in screen pixels (ignored for fills).
    pub width: f32,
    pub closed: bool,
}

/// Many polylines sharing one color and stroke width, painted as one path.
#[derive(Clone, Debug, Default)]
pub struct BatchedStroke {
    pub color: u32,
    pub width: f32,
    pub points: Vec<Vec2>,
    pub subpaths: Vec<(u32, u32)>,
}

impl BatchedStroke {
    fn new(color: u32, width: f32) -> Self {
        Self {
            color,
            width,
            points: Vec::new(),
            subpaths: Vec::new(),
        }
    }

    fn push_polyline(&mut self, pts: impl IntoIterator<Item = Vec2>) {
        let start = self.points.len() as u32;
        let mut n = 0u32;
        for p in pts {
            self.points.push(p);
            n += 1;
        }
        if n >= 2 {
            self.subpaths.push((start, n));
        }
    }
}

#[derive(Clone, Debug)]
pub struct TextCmd {
    /// Canvas-local screen position of the text anchor (top of the line box).
    pub x: f32,
    pub y: f32,
    /// Font size in screen pixels.
    pub size: f32,
    pub color: u32,
    pub bold: bool,
    pub centered: bool,
    pub text: String,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct DrawStats {
    pub visible_symbols: usize,
    pub visible_wires: usize,
    pub visible_labels: usize,
    pub simplified_symbols: bool,
}

#[derive(Clone, Debug, Default)]
pub struct DrawList {
    pub background: u32,
    pub grid_minor: BatchedStroke,
    pub grid_major: BatchedStroke,
    pub wire_batches: Vec<BatchedStroke>,
    /// Closed filled polygons (symbol bodies, gate fills).
    pub symbol_fills: Vec<PathCmd>,
    /// Open or closed stroked polylines (outlines, pins, glyph strokes).
    pub symbol_strokes: Vec<PathCmd>,
    /// Rounded boxes for simplified symbols + state dots.
    pub symbol_quads: Vec<QuadCmd>,
    /// Selection rubber band and other overlays, painted last.
    pub overlay_quads: Vec<QuadCmd>,
    pub texts: Vec<TextCmd>,
    /// Screen-space points referenced by `symbol_fills` / `symbol_strokes`.
    pub points: Vec<Vec2>,
    pub stats: DrawStats,
}

impl DrawList {
    pub fn primitive_count(&self) -> usize {
        let grid = self.grid_minor.subpaths.len() + self.grid_major.subpaths.len();
        let wires: usize = self.wire_batches.iter().map(|b| b.subpaths.len()).sum();
        grid + wires
            + self.symbol_fills.len()
            + self.symbol_strokes.len()
            + self.symbol_quads.len()
            + self.overlay_quads.len()
            + self.texts.len()
    }
}

fn logic_index(l: Logic) -> usize {
    match l {
        Logic::Low => 0,
        Logic::High => 1,
        Logic::Unknown => 2,
        Logic::HighZ => 3,
    }
}

/// Build the culled, LOD-reduced draw list for one frame.
///
/// `rubber` is an optional rubber-band rectangle given in world coordinates.
pub fn build_draw_list(scene: &Scene, cam: &Camera, rubber: Option<(Vec2, Vec2)>) -> DrawList {
    let mut dl = DrawList {
        background: COLOR_BG,
        ..Default::default()
    };
    let zoom = cam.zoom;
    let visible = cam.visible_world_rect();

    push_grid(&mut dl, cam, &visible);

    // --- wires: batched into one stroke path per logic state ---------------
    let wire_width = (1.15 + zoom * 0.9).clamp(1.3, 2.4);
    let mut batches = [
        BatchedStroke::new(COLOR_WIRE_LOW, wire_width),
        BatchedStroke::new(COLOR_WIRE_HIGH, wire_width),
        BatchedStroke::new(COLOR_WIRE_UNKNOWN, wire_width),
        BatchedStroke::new(COLOR_WIRE_HIGHZ, wire_width),
    ];
    let mut visible_wires = 0usize;
    for w in &scene.wires {
        if !w.bbox().intersects(&visible) {
            continue;
        }
        visible_wires += 1;
        let batch = &mut batches[logic_index(w.state)];
        let pts = w.points();
        batch.push_polyline(pts.iter().map(|p| cam.world_to_screen(*p)));
    }
    dl.wire_batches = batches
        .into_iter()
        .filter(|b| !b.subpaths.is_empty())
        .collect();

    // --- symbols -----------------------------------------------------------
    let detailed = zoom >= DETAIL_MIN_ZOOM;
    let show_labels = zoom * LABEL_WORLD_PX >= LABEL_MIN_SCREEN_PX;
    let mut visible_symbols = 0usize;
    let mut visible_labels = 0usize;

    for sym in &scene.symbols {
        if !sym.bounds().intersects(&visible) {
            continue;
        }
        visible_symbols += 1;
        if push_symbol(&mut dl, sym, cam, detailed, show_labels) {
            visible_labels += 1;
        }
    }

    // --- overlays ----------------------------------------------------------
    if let Some((a, b)) = rubber {
        let r = cam.world_to_screen(a);
        let s = cam.world_to_screen(b);
        let x = r.x.min(s.x);
        let y = r.y.min(s.y);
        let w = (r.x - s.x).abs();
        let h = (r.y - s.y).abs();
        dl.overlay_quads.push(QuadCmd {
            x,
            y,
            w,
            h,
            color: COLOR_RUBBER_FILL,
            radius: 2.0,
            border_w: 1.5,
            border_color: COLOR_RUBBER_BORDER,
        });
    }

    dl.stats = DrawStats {
        visible_symbols,
        visible_wires,
        visible_labels,
        simplified_symbols: !detailed,
    };
    dl
}

fn push_grid(dl: &mut DrawList, cam: &Camera, visible: &Rect) {
    let mut step = 50.0f32;
    while step * cam.zoom < 26.0 {
        step *= 2.0;
    }
    let ix0 = (visible.x / step).floor() as i64;
    let ix1 = (visible.right() / step).ceil() as i64;
    let iy0 = (visible.y / step).floor() as i64;
    let iy1 = (visible.bottom() / step).ceil() as i64;

    let mut minor = BatchedStroke::new(COLOR_GRID_MINOR, 1.0);
    let mut major = BatchedStroke::new(COLOR_GRID_MAJOR, 1.0);

    for ix in ix0..=ix1 {
        let x = ix as f32 * step;
        let a = cam.world_to_screen(Vec2::new(x, visible.y));
        let b = cam.world_to_screen(Vec2::new(x, visible.bottom()));
        if ix.rem_euclid(5) == 0 {
            major.push_polyline([a, b]);
        } else {
            minor.push_polyline([a, b]);
        }
    }
    for iy in iy0..=iy1 {
        let y = iy as f32 * step;
        let a = cam.world_to_screen(Vec2::new(visible.x, y));
        let b = cam.world_to_screen(Vec2::new(visible.right(), y));
        if iy.rem_euclid(5) == 0 {
            major.push_polyline([a, b]);
        } else {
            minor.push_polyline([a, b]);
        }
    }
    dl.grid_minor = minor;
    dl.grid_major = major;
}

/// Returns true if a text label was emitted.
fn push_symbol(
    dl: &mut DrawList,
    sym: &Symbol,
    cam: &Camera,
    detailed: bool,
    show_labels: bool,
) -> bool {
    let zoom = cam.zoom;
    let pos = sym.pos;
    let fill = if sym.selected {
        COLOR_SYMBOL_FILL_SEL
    } else {
        COLOR_SYMBOL_FILL
    };
    let outline = if sym.selected {
        COLOR_SYMBOL_STROKE_SEL
    } else {
        COLOR_SYMBOL_STROKE
    };
    let outline_w = ((1.6 * zoom).clamp(1.0, 3.2)) * if sym.selected { 1.35 } else { 1.0 };
    let pin_w = (1.4 * zoom).clamp(1.0, 2.6);

    if !detailed {
        let tl = cam.world_to_screen(pos);
        dl.symbol_quads.push(QuadCmd {
            x: tl.x,
            y: tl.y,
            w: SYM_W * zoom,
            h: SYM_H * zoom,
            color: fill,
            radius: (5.0 * zoom).clamp(1.5, 8.0),
            border_w: if sym.selected { 1.6 } else { 1.0 },
            border_color: outline,
        });
    } else {
        let body = gate_body_local(sym.kind);
        push_fill_local(dl, cam, pos, &body, fill);
        push_stroke_local(dl, cam, pos, &body, outline, outline_w, true);

        // pins
        let pins: &[(f32, f32, f32, f32)] = match sym.kind {
            SymbolKind::Not => &[(-PIN_LEN, 24.0, 12.0, 24.0)],
            _ => &[
                (-PIN_LEN, 14.0, body_input_x(sym.kind), 14.0),
                (-PIN_LEN, 34.0, body_input_x(sym.kind), 34.0),
            ],
        };
        for &(x0, y0, x1, y1) in pins {
            push_stroke_local(
                dl,
                cam,
                pos,
                &[Vec2::new(x0, y0), Vec2::new(x1, y1)],
                COLOR_PIN,
                pin_w,
                false,
            );
        }
        let out_x = gate_output_x(sym.kind);
        push_stroke_local(
            dl,
            cam,
            pos,
            &[Vec2::new(out_x, 24.0), Vec2::new(SYM_W + PIN_LEN, 24.0)],
            COLOR_PIN,
            pin_w,
            false,
        );

        // kind-specific details
        match sym.kind {
            SymbolKind::And | SymbolKind::Or | SymbolKind::Dff => {}
            SymbolKind::Xor => {
                let back = xor_back_local();
                push_stroke_local(dl, cam, pos, &back, outline, outline_w, false);
            }
            SymbolKind::Not => {
                let bubble = circle_local(53.0, 24.0, 5.0);
                push_fill_local(dl, cam, pos, &bubble, COLOR_SYMBOL_FILL);
                push_stroke_local(dl, cam, pos, &bubble, outline, outline_w, true);
            }
        }
        if sym.kind == SymbolKind::Dff {
            let clk = [
                Vec2::new(2.0, 29.0),
                Vec2::new(10.0, 34.0),
                Vec2::new(2.0, 39.0),
            ];
            push_stroke_local(dl, cam, pos, &clk, outline, pin_w, true);
        }
    }

    // state dot at the top-right corner of the body
    let dot = cam.world_to_screen(Vec2::new(pos.x + SYM_W - 9.0, pos.y + 9.0));
    let r = (3.1 * zoom).clamp(2.2, 5.0);
    dl.symbol_quads.push(QuadCmd {
        x: dot.x - r,
        y: dot.y - r,
        w: r * 2.0,
        h: r * 2.0,
        color: sym.state.color(),
        radius: r,
        border_w: 0.0,
        border_color: 0,
    });

    // label below the body
    if show_labels {
        let c = cam.world_to_screen(Vec2::new(pos.x + SYM_W * 0.5, pos.y + 54.0));
        dl.texts.push(TextCmd {
            x: c.x,
            y: c.y,
            size: (LABEL_WORLD_PX * zoom).clamp(LABEL_MIN_SCREEN_PX, 34.0),
            color: if sym.selected {
                COLOR_LABEL_SEL
            } else {
                COLOR_LABEL
            },
            bold: sym.selected,
            centered: true,
            text: sym.name.clone(),
        });
        return true;
    }
    false
}

fn body_input_x(kind: SymbolKind) -> f32 {
    match kind {
        SymbolKind::And => 4.0,
        SymbolKind::Or | SymbolKind::Xor => 10.0,
        SymbolKind::Not => 12.0,
        SymbolKind::Dff => 2.0,
    }
}

fn gate_output_x(kind: SymbolKind) -> f32 {
    match kind {
        SymbolKind::And => 58.0,
        SymbolKind::Or | SymbolKind::Xor => 60.0,
        SymbolKind::Not => 58.0,
        SymbolKind::Dff => 70.0,
    }
}

fn push_fill_local(dl: &mut DrawList, cam: &Camera, pos: Vec2, local: &[Vec2], color: u32) {
    let start = dl.points.len() as u32;
    for p in local {
        dl.points
            .push(cam.world_to_screen(Vec2::new(pos.x + p.x, pos.y + p.y)));
    }
    dl.symbol_fills.push(PathCmd {
        start,
        len: local.len() as u32,
        color,
        width: 0.0,
        closed: true,
    });
}

fn push_stroke_local(
    dl: &mut DrawList,
    cam: &Camera,
    pos: Vec2,
    local: &[Vec2],
    color: u32,
    width: f32,
    closed: bool,
) {
    let start = dl.points.len() as u32;
    for p in local {
        dl.points
            .push(cam.world_to_screen(Vec2::new(pos.x + p.x, pos.y + p.y)));
    }
    dl.symbol_strokes.push(PathCmd {
        start,
        len: local.len() as u32,
        color,
        width,
        closed,
    });
}

// ---------------------------------------------------------------------------
// Gate shapes in local (0..72 x 0..48) coordinates
// ---------------------------------------------------------------------------

fn cubic(p0: Vec2, p1: Vec2, p2: Vec2, p3: Vec2, t: f32) -> Vec2 {
    let u = 1.0 - t;
    let a = u * u * u;
    let b = 3.0 * u * u * t;
    let c = 3.0 * u * t * t;
    let d = t * t * t;
    Vec2::new(
        a * p0.x + b * p1.x + c * p2.x + d * p3.x,
        a * p0.y + b * p1.y + c * p2.y + d * p3.y,
    )
}

fn and_body_local() -> Vec<Vec2> {
    let mut pts = Vec::with_capacity(20);
    pts.push(Vec2::new(4.0, 4.0));
    pts.push(Vec2::new(38.0, 4.0));
    const N: usize = 14;
    for i in 0..=N {
        let a = -PI * 0.5 + PI * (i as f32 / N as f32);
        pts.push(Vec2::new(38.0 + 20.0 * a.cos(), 24.0 + 20.0 * a.sin()));
    }
    pts.push(Vec2::new(4.0, 44.0));
    pts
}

fn or_body_local() -> Vec<Vec2> {
    let mut pts = Vec::with_capacity(34);
    let (p0, p1, p2, p3) = (
        Vec2::new(4.0, 4.0),
        Vec2::new(26.0, 7.0),
        Vec2::new(46.0, 15.0),
        Vec2::new(60.0, 24.0),
    );
    const N: usize = 10;
    for i in 0..=N {
        pts.push(cubic(p0, p1, p2, p3, i as f32 / N as f32));
    }
    let (p0, p1, p2, p3) = (
        Vec2::new(60.0, 24.0),
        Vec2::new(46.0, 33.0),
        Vec2::new(26.0, 41.0),
        Vec2::new(4.0, 44.0),
    );
    for i in 1..=N {
        pts.push(cubic(p0, p1, p2, p3, i as f32 / N as f32));
    }
    let (p0, p1, p2, p3) = (
        Vec2::new(4.0, 44.0),
        Vec2::new(15.0, 34.0),
        Vec2::new(15.0, 14.0),
        Vec2::new(4.0, 4.0),
    );
    for i in 1..N {
        pts.push(cubic(p0, p1, p2, p3, i as f32 / N as f32));
    }
    pts
}

fn xor_back_local() -> Vec<Vec2> {
    let (p0, p1, p2, p3) = (
        Vec2::new(-1.0, 4.0),
        Vec2::new(10.0, 14.0),
        Vec2::new(10.0, 34.0),
        Vec2::new(-1.0, 44.0),
    );
    const N: usize = 12;
    (0..=N)
        .map(|i| cubic(p0, p1, p2, p3, i as f32 / N as f32))
        .collect()
}

fn round_rect_local(x: f32, y: f32, w: f32, h: f32, r: f32) -> Vec<Vec2> {
    let mut pts = Vec::new();
    let corners = [
        (x + w - r, y + r, -PI * 0.5), // top-right
        (x + w - r, y + h - r, 0.0),   // bottom-right
        (x + r, y + h - r, PI * 0.5),  // bottom-left
        (x + r, y + r, PI),            // top-left
    ];
    const SEG: usize = 5;
    for (cx, cy, start) in corners {
        for i in 0..=SEG {
            let a = start + (PI * 0.5) * (i as f32 / SEG as f32);
            pts.push(Vec2::new(cx + r * a.cos(), cy + r * a.sin()));
        }
    }
    pts
}

fn circle_local(cx: f32, cy: f32, r: f32) -> Vec<Vec2> {
    const N: usize = 16;
    (0..N)
        .map(|i| {
            let a = 2.0 * PI * (i as f32 / N as f32);
            Vec2::new(cx + r * a.cos(), cy + r * a.sin())
        })
        .collect()
}

fn gate_body_local(kind: SymbolKind) -> Vec<Vec2> {
    match kind {
        SymbolKind::And => and_body_local(),
        SymbolKind::Or | SymbolKind::Xor => or_body_local(),
        SymbolKind::Not => vec![
            Vec2::new(12.0, 6.0),
            Vec2::new(12.0, 42.0),
            Vec2::new(48.0, 24.0),
        ],
        SymbolKind::Dff => round_rect_local(2.0, 2.0, 68.0, 44.0, 6.0),
    }
}

// ---------------------------------------------------------------------------
// Deterministic RNG for the benchmark scene
// ---------------------------------------------------------------------------

struct Rng(u32);

impl Rng {
    fn new(seed: u32) -> Self {
        Self(if seed == 0 { 0x9E37_79B9 } else { seed })
    }

    fn next(&mut self) -> u32 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.0 = x;
        x
    }

    fn range(&mut self, n: usize) -> usize {
        (self.next() as usize) % n.max(1)
    }

    fn f32(&mut self) -> f32 {
        (self.next() >> 8) as f32 / 16_777_216.0
    }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    fn approx(a: f32, b: f32) {
        assert!((a - b).abs() < 1e-3, "{a} != {b}");
    }

    #[test]
    fn zoom_at_keeps_world_point_under_cursor() {
        let mut cam = Camera {
            center: Vec2::new(100.0, 50.0),
            zoom: 1.0,
            viewport_w: 1000.0,
            viewport_h: 800.0,
        };
        let screen = Vec2::new(321.0, 456.0);
        let before = cam.screen_to_world(screen);
        cam.zoom_at(screen, 1.7);
        let after = cam.screen_to_world(screen);
        approx(before.x, after.x);
        approx(before.y, after.y);
        approx(cam.zoom, 1.7);
    }

    #[test]
    fn fit_centers_and_fits_bounds() {
        let mut cam = Camera {
            viewport_w: 1000.0,
            viewport_h: 500.0,
            ..Default::default()
        };
        let bounds = Rect::new(0.0, 0.0, 2000.0, 500.0);
        cam.fit(bounds, 50.0);
        approx(cam.center.x, 1000.0);
        approx(cam.center.y, 250.0);
        // width-limited: (1000 - 100) / 2000 = 0.45
        approx(cam.zoom, 0.45);
    }

    #[test]
    fn benchmark_is_deterministic_and_hits_requested_counts() {
        let a = Scene::generate_benchmark(5000, 5000);
        let b = Scene::generate_benchmark(5000, 5000);
        assert_eq!(a.symbols.len(), 5000);
        assert_eq!(a.wires.len(), 5000);
        assert_eq!(a.symbols[0].name, b.symbols[0].name);
        assert_eq!(a.symbols[4999].pos, b.symbols[4999].pos);
        approx(a.wires[4999].pts[3].x, b.wires[4999].pts[3].x);
        // wires are orthogonal 4-point routes
        let w = a.wires[0];
        assert_eq!(w.n, 4);
        approx(w.pts[0].y, w.pts[1].y);
        approx(w.pts[1].x, w.pts[2].x);
        approx(w.pts[2].y, w.pts[3].y);
    }

    #[test]
    fn culling_reduces_visible_work_when_zoomed_in() {
        let scene = Scene::generate_benchmark(5000, 5000);
        let bounds = scene.bounds();
        let mut cam = Camera {
            viewport_w: 1000.0,
            viewport_h: 700.0,
            ..Default::default()
        };
        cam.fit(bounds, 40.0);
        let all = build_draw_list(&scene, &cam, None);
        assert!(all.stats.simplified_symbols);
        assert!(all.stats.visible_symbols > 4000);

        // zoom into the center at 1 px per world unit
        cam.zoom = 1.0;
        cam.center = bounds.center();
        let some = build_draw_list(&scene, &cam, None);
        assert!(!some.stats.simplified_symbols);
        assert!(some.stats.visible_symbols < 200);
        assert!(some.stats.visible_symbols > 0);
        assert!(some.stats.visible_wires > 0);
    }

    #[test]
    fn labels_respect_lod_threshold() {
        let scene = Scene::generate_benchmark(500, 500);
        let mut cam = Camera {
            viewport_w: 1000.0,
            viewport_h: 800.0,
            center: scene.symbols[0].center(),
            zoom: 0.5,
        };
        assert_eq!(build_draw_list(&scene, &cam, None).stats.visible_labels, 0);
        cam.zoom = 1.0;
        let dl = build_draw_list(&scene, &cam, None);
        assert!(dl.stats.visible_labels > 0);
        assert_eq!(dl.texts.len(), dl.stats.visible_labels);
    }

    #[test]
    fn hit_test_selects_topmost_symbol() {
        let scene = Scene::generate_benchmark(300, 100);
        let s = &scene.symbols[42];
        let c = s.center();
        assert_eq!(scene.hit_test(c), Some(42));
        assert_eq!(scene.hit_test(Vec2::new(c.x, c.y - 400.0)), None);
    }

    #[test]
    fn rubber_band_is_emitted_last() {
        let scene = Scene::generate_benchmark(50, 10);
        let cam = Camera {
            viewport_w: 800.0,
            viewport_h: 600.0,
            center: scene.bounds().center(),
            zoom: 0.5,
        };
        let dl = build_draw_list(
            &scene,
            &cam,
            Some((Vec2::new(0.0, 0.0), Vec2::new(50.0, 40.0))),
        );
        assert_eq!(dl.overlay_quads.len(), 1);
        let q = dl.overlay_quads[0];
        approx(q.w, 25.0);
        approx(q.h, 20.0);
        assert_eq!(q.border_color, COLOR_RUBBER_BORDER);
    }

    #[test]
    fn apply_tick_changes_only_active_wires() {
        let mut scene = Scene::generate_benchmark(200, 200);
        let mut saw_high = false;
        let mut saw_low = false;
        for tick in 0..20 {
            scene.apply_tick(tick);
            for w in &scene.wires {
                if w.pulse != PULSE_STATIC {
                    match w.state {
                        Logic::High => saw_high = true,
                        Logic::Low => saw_low = true,
                        other => panic!("active wire has state {other:?}"),
                    }
                } else {
                    assert!(matches!(w.state, Logic::HighZ | Logic::Unknown));
                }
            }
        }
        assert!(saw_high && saw_low);
    }
}
