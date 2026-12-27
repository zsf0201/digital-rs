//! Dedicated component symbols ported from the original Digital shape classes
//! (`RelayShape`, `FETShape*`, `DiodeShape`, `FuseShape`, `PullUpShape`,
//! `PullDownShape`, `ProbeShape`, `PinControlShape`, `MuxerShape`,
//! `DemuxerShape`, `SplitterShape`, `DriverShape`, `BreakShape`, `DelayShape`,
//! `SwitchDTShape`, `TransGateShape`, `BitSelShape`, `ButtonShape`,
//! `LightBulbShape`, `RGBLEDShape`, `PolarityAwareLEDShape`, `ResetShape`,
//! `GroundShape`, `VDDShape`, `NotConnectedShape`, `ScopeShape`,
//! `AsyncClockShape`, `DipSwitchShape`).

use crate::camera::Camera;
use crate::draw::{DrawCommand, DrawList, TextAlign};
use crate::geom::Vec2;
use crate::palette::Palette;
use crate::schematic::{ElementShape, SchematicElement};
use digital_components::pins::PinDir;

struct Pen<'a> {
    out: &'a mut DrawList,
    el: &'a SchematicElement,
    camera: &'a Camera,
    zoom: f32,
}

impl Pen<'_> {
    fn p(&self, x: f32, y: f32) -> Vec2 {
        self.camera
            .world_to_screen(self.el.local_to_world(Vec2::new(x, y)))
    }

    fn line(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, color: u32, width: f32) {
        let from = self.p(x1, y1);
        let to = self.p(x2, y2);
        self.out.push(DrawCommand::Line {
            from,
            to,
            color,
            width,
        });
    }

    fn path(
        &mut self,
        pts: &[(f32, f32)],
        closed: bool,
        fill: Option<u32>,
        stroke: Option<u32>,
        width: f32,
    ) {
        let points = pts.iter().map(|&(x, y)| self.p(x, y)).collect();
        self.out.push(DrawCommand::Path {
            points,
            closed,
            fill,
            stroke,
            width,
        });
    }

    fn circle(
        &mut self,
        cx: f32,
        cy: f32,
        r: f32,
        fill: Option<u32>,
        stroke: Option<u32>,
        width: f32,
    ) {
        let center = self.p(cx, cy);
        self.out.push(DrawCommand::Circle {
            center,
            radius: r * self.zoom,
            fill,
            stroke,
            width,
        });
    }

    fn text(&mut self, x: f32, y: f32, s: &str, size: f32, color: u32, align: TextAlign) {
        if s.is_empty() {
            return;
        }
        let position = self.p(x, y);
        self.out.push(DrawCommand::Text {
            text: s.to_string(),
            position,
            size,
            color,
            align,
        });
    }

    fn text_vcenter(&mut self, x: f32, y: f32, s: &str, size: f32, color: u32, align: TextAlign) {
        self.text(x, y + size * 0.35, s, size, color, align);
    }

    fn text_top(&mut self, x: f32, y: f32, s: &str, size: f32, color: u32, align: TextAlign) {
        self.text(x, y + size * 0.8, s, size, color, align);
    }

    fn text_bottom(&mut self, x: f32, y: f32, s: &str, size: f32, color: u32, align: TextAlign) {
        self.text(x, y - size * 0.15, s, size, color, align);
    }

    fn dashed(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, color: u32, width: f32) {
        let a = self.p(x1, y1);
        let b = self.p(x2, y2);
        let delta = b - a;
        let len = delta.length();
        if !len.is_finite() || len <= f32::EPSILON {
            return;
        }
        let dir = delta * (1.0 / len);
        let dash = 4.0 * self.zoom;
        let gap = 4.0 * self.zoom;
        let period = (dash + gap).max(f32::EPSILON);
        let mut t = 0.0;
        while t < len {
            let end = (t + dash).min(len);
            self.out.push(DrawCommand::Line {
                from: a + dir * t,
                to: a + dir * end,
                color,
                width,
            });
            t += period;
        }
    }
}

/// Draws the dedicated symbol for `el.shape`. Returns `false` when the shape
/// has no custom symbol (the caller falls back to the generic rectangle).
#[allow(clippy::too_many_arguments)]
pub(crate) fn draw_custom_symbol(
    out: &mut DrawList,
    el: &SchematicElement,
    camera: &Camera,
    palette: &Palette,
    stroke: u32,
    stroke_width: f32,
    zoom: f32,
    hovered_pin: Option<usize>,
    level: Option<u8>,
) -> bool {
    let mut pen = Pen {
        out,
        el,
        camera,
        zoom,
    };
    let thin = (1.0 * zoom).clamp(0.8, 1.6);
    let normal = stroke_width;
    let fill = palette.body_fill;
    let label = el.label();
    let attrs = &el.attributes;

    match el.shape {
        ElementShape::Relay => {
            let poles = attrs.int_or("poles", 1).max(1);
            let closed = attrs.bool_or("relayNormallyClosed", false);
            let (tip_x, tip_y) = if closed { (40.0, 0.0) } else { (36.0, 10.0) };
            for p in 0..poles {
                let y = 40.0 * p as f32;
                pen.line(0.0, y, tip_x, y - tip_y, stroke, normal);
            }
            let y_offs = 5.0 + tip_y / 2.0;
            pen.dashed(
                20.0,
                (poles - 1) as f32 * 40.0 - y_offs,
                20.0,
                1.0 - 20.0,
                palette.label_muted,
                thin,
            );
            pen.path(
                &[(10.0, -20.0), (10.0, -60.0), (30.0, -60.0), (30.0, -20.0)],
                true,
                Some(fill),
                Some(stroke),
                normal,
            );
            pen.line(10.0, -30.0, 30.0, -50.0, stroke, thin);
            pen.line(10.0, -40.0, 0.0, -40.0, stroke, normal);
            pen.line(30.0, -40.0, 40.0, -40.0, stroke, normal);
            if !label.is_empty() {
                pen.text_bottom(
                    20.0,
                    -64.0,
                    &label,
                    12.0,
                    palette.pin_text,
                    TextAlign::Center,
                );
            }
        }
        ElementShape::RelayDT => {
            let poles = attrs.int_or("poles", 1).max(1);
            let closed = attrs.bool_or("Closed", false);
            let y_offs = if closed { 0.0 } else { 5.0 };
            for p in 0..poles {
                let y = 40.0 * p as f32;
                pen.path(
                    &[(40.0, y + 20.0), (35.0, y + 20.0), (35.0, y + 22.0)],
                    false,
                    None,
                    Some(stroke),
                    normal,
                );
                if closed {
                    pen.line(0.0, y, 40.0, y, stroke, normal);
                } else {
                    pen.line(0.0, y, 36.0, y + y_offs * 2.0, stroke, normal);
                }
            }
            pen.dashed(
                20.0,
                (poles - 1) as f32 * 40.0 + y_offs,
                20.0,
                1.0 - 20.0,
                palette.label_muted,
                thin,
            );
            pen.path(
                &[(10.0, -20.0), (10.0, -60.0), (30.0, -60.0), (30.0, -20.0)],
                true,
                Some(fill),
                Some(stroke),
                normal,
            );
            pen.line(10.0, -30.0, 30.0, -50.0, stroke, thin);
            pen.line(10.0, -40.0, 0.0, -40.0, stroke, normal);
            pen.line(30.0, -40.0, 40.0, -40.0, stroke, normal);
            if !label.is_empty() {
                pen.text_bottom(
                    20.0,
                    -64.0,
                    &label,
                    12.0,
                    palette.pin_text,
                    TextAlign::Center,
                );
            }
        }
        ElementShape::FetN | ElementShape::FetP | ElementShape::FgFetN | ElementShape::FgFetP => {
            let fg = matches!(el.shape, ElementShape::FgFetN | ElementShape::FgFetP);
            let x_offs = if fg { 11.0 } else { 8.0 };
            let g = 5.0;
            pen.path(
                &[(20.0, 0.0), (x_offs, 0.0), (x_offs, 10.0 - g)],
                false,
                None,
                Some(stroke),
                normal,
            );
            pen.path(
                &[(20.0, 40.0), (x_offs, 40.0), (x_offs, 40.0 - 10.0 + g)],
                false,
                None,
                Some(stroke),
                normal,
            );
            pen.line(x_offs, 10.0 + g, x_offs, 20.0 + 10.0 - g, stroke, normal);
            pen.line(1.0, 0.0, 1.0, 40.0, stroke, normal);
            if fg {
                let programmed = attrs.bool_or("Blown", false);
                let gate_color = if programmed { palette.dangling } else { stroke };
                pen.line(6.0, 36.0, 6.0, 4.0, gate_color, thin);
            }
            match el.shape {
                ElementShape::FetN => {
                    pen.line(15.0, 20.0, 20.0, 20.0, stroke, thin);
                    pen.path(
                        &[(12.0, 20.0), (16.67, 17.5), (16.67, 22.5)],
                        true,
                        Some(stroke),
                        None,
                        0.0,
                    );
                }
                ElementShape::FetP => {
                    pen.line(8.0, 20.0, 14.0, 20.0, stroke, thin);
                    pen.path(
                        &[(18.67, 20.0), (14.0, 17.5), (14.0, 22.5)],
                        true,
                        Some(stroke),
                        None,
                        0.0,
                    );
                }
                ElementShape::FgFetN => {
                    pen.line(18.0, 20.0, 23.0, 20.0, stroke, thin);
                    pen.path(
                        &[(15.0, 20.0), (19.67, 17.5), (19.67, 22.5)],
                        true,
                        Some(stroke),
                        None,
                        0.0,
                    );
                }
                _ => {
                    pen.line(11.0, 20.0, 17.0, 20.0, stroke, thin);
                    pen.path(
                        &[(21.67, 20.0), (17.0, 17.5), (17.0, 22.5)],
                        true,
                        Some(stroke),
                        None,
                        0.0,
                    );
                }
            }
            if !label.is_empty() {
                pen.text_bottom(30.0, 40.0, &label, 12.0, palette.pin_text, TextAlign::Left);
            }
        }
        ElementShape::Diode | ElementShape::DiodeBackward => {
            let blown = attrs.bool_or("Blown", false);
            if blown {
                pen.dashed(-10.0, -19.0, 10.0, -19.0, stroke, normal);
                pen.dashed(10.0, -19.0, 0.0, -1.0, stroke, normal);
                pen.dashed(0.0, -1.0, -10.0, -19.0, stroke, normal);
                pen.dashed(-10.0, -1.0, 10.0, -1.0, stroke, normal);
            } else {
                pen.path(
                    &[(-10.0, -19.0), (10.0, -19.0), (0.0, -1.0)],
                    true,
                    Some(fill),
                    Some(stroke),
                    normal,
                );
                pen.line(-10.0, -1.0, 10.0, -1.0, stroke, normal);
            }
        }
        ElementShape::DiodeForward => {
            let blown = attrs.bool_or("Blown", false);
            if blown {
                pen.dashed(-10.0, 1.0, 10.0, 1.0, stroke, normal);
                pen.dashed(10.0, 1.0, 0.0, 19.0, stroke, normal);
                pen.dashed(0.0, 19.0, -10.0, 1.0, stroke, normal);
                pen.dashed(-10.0, 19.0, 10.0, 19.0, stroke, normal);
            } else {
                pen.path(
                    &[(-10.0, 1.0), (10.0, 1.0), (0.0, 19.0)],
                    true,
                    Some(fill),
                    Some(stroke),
                    normal,
                );
                pen.line(-10.0, 19.0, 10.0, 19.0, stroke, normal);
            }
        }
        ElementShape::Fuse => {
            let blown = attrs.bool_or("Blown", false);
            if blown {
                pen.path(
                    &[(0.0, 0.0), (0.0, -3.0), (2.0, -5.0), (5.0, -5.0)],
                    false,
                    None,
                    Some(stroke),
                    thin,
                );
                pen.path(
                    &[(15.0, 5.0), (18.0, 5.0), (20.0, 2.0), (20.0, 0.0)],
                    false,
                    None,
                    Some(stroke),
                    thin,
                );
            } else {
                pen.path(
                    &[
                        (0.0, 0.0),
                        (0.0, -3.0),
                        (2.0, -5.0),
                        (5.0, -5.0),
                        (8.0, -5.0),
                        (10.0, -2.0),
                        (10.0, 0.0),
                        (10.0, 3.0),
                        (13.0, 5.0),
                        (15.0, 5.0),
                        (18.0, 5.0),
                        (20.0, 2.0),
                        (20.0, 0.0),
                    ],
                    false,
                    None,
                    Some(stroke),
                    thin,
                );
            }
        }
        ElementShape::PullUp => {
            pen.path(
                &[(-7.0, -1.0), (-7.0, -26.0), (7.0, -26.0), (7.0, -1.0)],
                true,
                Some(fill),
                Some(stroke),
                normal,
            );
            pen.line(0.0, -26.0, 0.0, -46.0, stroke, normal);
            pen.path(
                &[(-10.0, -36.0), (0.0, -49.0), (10.0, -36.0)],
                false,
                None,
                Some(stroke),
                normal,
            );
        }
        ElementShape::PullDown => {
            pen.path(
                &[(-7.0, 1.0), (-7.0, 26.0), (7.0, 26.0), (7.0, 1.0)],
                true,
                Some(fill),
                Some(stroke),
                normal,
            );
            pen.line(0.0, 26.0, 0.0, 40.0, stroke, normal);
            pen.line(-10.0, 40.0, 10.0, 40.0, stroke, normal * 1.6);
        }
        ElementShape::Probe => {
            let value = match level {
                Some(0) => "0",
                Some(1) => "1",
                _ => "?",
            };
            if !label.is_empty() {
                pen.text_bottom(2.0, -4.0, &label, 12.0, palette.label, TextAlign::Left);
                pen.text_top(2.0, 4.0, value, 12.0, palette.label, TextAlign::Left);
            } else {
                pen.text_vcenter(2.0, -1.0, value, 12.0, palette.label, TextAlign::Left);
            }
        }
        ElementShape::PinControl => {
            pen.line(0.0, 0.0, 10.0, 0.0, stroke, normal);
            pen.line(30.0, 0.0, 60.0, 0.0, stroke, normal);
            pen.line(40.0, 0.0, 40.0, 20.0, stroke, normal);
            pen.path(
                &[(10.0, 10.0), (10.0, -10.0), (30.0, 0.0)],
                true,
                Some(fill),
                Some(stroke),
                normal,
            );
            pen.line(20.0, -20.0, 20.0, -6.0, stroke, normal);
        }
        ElementShape::Muxer => {
            let count = 1usize << attrs.int_or("Selector Bits", 1).clamp(0, 8);
            let h = count as f32 * 20.0;
            pen.path(
                &[(1.0, -4.0), (39.0, 5.0), (39.0, h - 5.0), (1.0, h + 4.0)],
                true,
                Some(fill),
                Some(stroke),
                normal,
            );
            pen.text_top(3.0, 2.0, "0", 11.0, palette.pin_text, TextAlign::Left);
        }
        ElementShape::Demuxer => {
            let count = 1usize << attrs.int_or("Selector Bits", 1).clamp(0, 8);
            let is_demux = el.element_name == "Demultiplexer";
            let height = if is_demux || count <= 2 {
                count as f32 * 20.0
            } else {
                (count as f32 - 1.0) * 20.0
            };
            pen.path(
                &[
                    (1.0, 5.0),
                    (39.0, -4.0),
                    (39.0, height + 4.0),
                    (1.0, height - 5.0),
                ],
                true,
                Some(fill),
                Some(stroke),
                normal,
            );
            pen.text_top(37.0, 2.0, "0", 11.0, palette.pin_text, TextAlign::Right);
        }
        ElementShape::Splitter => {
            let mut max_y: f32 = 0.0;
            for (i, pin) in el.pins.iter().enumerate() {
                let Some(local) = el.pin_local_pos(i) else {
                    continue;
                };
                max_y = max_y.max(local.y);
                if pin.dir == PinDir::Output {
                    pen.text_bottom(
                        22.0,
                        local.y - 3.0,
                        &pin.name,
                        11.0,
                        palette.pin_text,
                        TextAlign::Left,
                    );
                    pen.line(20.0, local.y, 10.0, local.y, stroke, normal);
                } else {
                    pen.text_bottom(
                        -2.0,
                        local.y - 3.0,
                        &pin.name,
                        11.0,
                        palette.pin_text,
                        TextAlign::Right,
                    );
                    pen.line(0.0, local.y, 10.0, local.y, stroke, normal);
                }
            }
            let length = max_y + 2.0;
            pen.path(
                &[(8.0, -2.0), (12.0, -2.0), (12.0, length), (8.0, length)],
                true,
                Some(stroke),
                None,
                0.0,
            );
        }
        ElementShape::BusSplitter => {
            let bits = attrs.int_or("Bits", 1).clamp(0, 64);
            let spread = attrs.int_or("splitterSpreading", 1).max(1) as f32;
            for (i, pin) in el.pins.iter().enumerate() {
                let Some(local) = el.pin_local_pos(i) else {
                    continue;
                };
                if i < 2 {
                    pen.text_bottom(
                        -2.0,
                        local.y - 3.0,
                        &pin.name,
                        11.0,
                        palette.pin_text,
                        TextAlign::Right,
                    );
                    pen.line(0.0, local.y, 10.0, local.y, stroke, normal);
                } else {
                    pen.text_bottom(
                        22.0,
                        local.y - 3.0,
                        &pin.name,
                        11.0,
                        palette.pin_text,
                        TextAlign::Left,
                    );
                    pen.line(20.0, local.y, 10.0, local.y, stroke, normal);
                }
            }
            let length = (bits.max(3) as f32 - 1.0) * spread * 20.0 + 2.0;
            pen.path(
                &[(8.0, -2.0), (12.0, -2.0), (12.0, length), (8.0, length)],
                true,
                Some(stroke),
                None,
                0.0,
            );
        }
        ElementShape::Driver | ElementShape::DriverInvSel => {
            let bottom = attrs.bool_or("flipSelPos", false);
            let inverted_input = el.shape == ElementShape::DriverInvSel;
            let inverted_output = attrs.bool_or("invertDriverOutput", false);
            pen.path(
                &[(-19.0, -12.0), (19.0, 0.0), (-19.0, 12.0)],
                true,
                Some(fill),
                Some(stroke),
                normal,
            );
            let sy = if bottom { 20.0 } else { -20.0 };
            if inverted_input {
                pen.circle(0.0, sy * 0.55, 3.5, Some(fill), Some(stroke), normal);
            } else {
                pen.line(0.0, sy, 0.0, sy.signum() * 7.0, stroke, normal);
            }
            if inverted_output {
                pen.circle(20.0, 0.0, 3.0, Some(fill), Some(stroke), normal);
                pen.line(23.0, 0.0, 40.0, 0.0, stroke, normal);
            }
        }
        ElementShape::Break => {
            let enabled = attrs.bool_or("Enabled", true);
            let color = if enabled { stroke } else { palette.label_muted };
            pen.circle(17.0, 0.0, 15.0, None, Some(color), normal);
            pen.line(10.0, -7.0, 24.0, 7.0, color, normal);
            pen.line(10.0, 7.0, 24.0, -7.0, color, normal);
            if !label.is_empty() {
                pen.text_vcenter(45.0, 0.0, &label, 12.0, color, TextAlign::Left);
            }
        }
        ElementShape::Delay => {
            pen.path(
                &[(1.0, -10.0), (39.0, -10.0), (39.0, 10.0), (1.0, 10.0)],
                true,
                Some(fill),
                Some(stroke),
                normal,
            );
            pen.line(10.0, 0.0, 30.0, 0.0, stroke, thin);
            pen.line(10.0, 5.0, 10.0, -5.0, stroke, thin);
            pen.line(30.0, 5.0, 30.0, -5.0, stroke, thin);
        }
        ElementShape::SwitchDT => {
            let poles = attrs.int_or("poles", 1).max(1);
            let closed = attrs.bool_or("Closed", false);
            for p in 0..poles {
                let y = 40.0 * p as f32;
                pen.path(
                    &[(40.0, y + 20.0), (35.0, y + 20.0), (35.0, y + 22.0)],
                    false,
                    None,
                    Some(stroke),
                    normal,
                );
            }
            let y_offs = if closed { 0.0 } else { -5.0 };
            for p in 0..poles {
                let y = 40.0 * p as f32;
                if closed {
                    pen.line(0.0, y, 40.0, y, stroke, normal);
                } else {
                    pen.line(0.0, y, 36.0, y - y_offs * 2.0, stroke, normal);
                }
            }
            pen.dashed(
                20.0,
                -y_offs + (poles - 1) as f32 * 40.0,
                20.0,
                -y_offs - 20.0,
                palette.label_muted,
                thin,
            );
            pen.line(10.0, -y_offs - 20.0, 30.0, -y_offs - 20.0, stroke, thin);
            if !label.is_empty() {
                pen.text_top(
                    20.0,
                    24.0 + (poles - 1) as f32 * 40.0,
                    &label,
                    12.0,
                    palette.pin_text,
                    TextAlign::Center,
                );
            }
        }
        ElementShape::TransGate => {
            pen.path(
                &[
                    (0.0, 0.0),
                    (0.0, -20.0),
                    (40.0, 0.0),
                    (40.0, -20.0),
                    (0.0, 0.0),
                ],
                true,
                Some(fill),
                Some(stroke),
                normal,
            );
            pen.path(
                &[
                    (0.0, 0.0),
                    (0.0, 20.0),
                    (40.0, 0.0),
                    (40.0, 20.0),
                    (0.0, 0.0),
                ],
                true,
                Some(fill),
                Some(stroke),
                normal,
            );
            pen.line(20.0, -20.0, 20.0, -10.0, stroke, normal);
            pen.circle(20.0, 15.0, 4.0, Some(fill), Some(stroke), normal);
        }
        ElementShape::BitSel => {
            pen.path(
                &[(1.0, -24.0), (39.0, -15.0), (39.0, 15.0), (1.0, 24.0)],
                true,
                Some(fill),
                Some(stroke),
                normal,
            );
        }
        ElementShape::Button | ElementShape::ButtonLED => {
            let height = 7.5;
            pen.path(
                &[
                    (-38.5, -22.5),
                    (-8.5, -22.5),
                    (-1.0, -15.0),
                    (-1.0, 15.0),
                    (-31.0, 15.0),
                    (-38.5, 7.5),
                ],
                true,
                Some(fill),
                Some(stroke),
                normal,
            );
            pen.path(
                &[(-8.5, -15.0), (-8.5, 7.5), (-31.0, 7.5)],
                false,
                None,
                Some(stroke),
                normal,
            );
            pen.line(-8.5, 7.5, -1.0, 15.0, stroke, normal);
            let center_label = attrs.bool_or("mapToKey", false) && label.chars().count() == 1;
            if center_label {
                pen.text_vcenter(
                    -16.0 - height,
                    -height,
                    &label,
                    12.0,
                    palette.label,
                    TextAlign::Center,
                );
            } else if !label.is_empty() {
                pen.text_vcenter(-45.0, -4.0, &label, 12.0, palette.label, TextAlign::Right);
            }
            if el.shape == ElementShape::ButtonLED {
                let on = level == Some(1);
                let (cx, cy) = (-16.0 - height, -height);
                if on {
                    pen.circle(cx, cy, 10.0, Some(palette.led_on), None, 0.0);
                }
                pen.circle(cx, cy, 10.0, None, Some(stroke), thin);
            }
        }
        ElementShape::LightBulb => {
            let on = level == Some(1);
            pen.circle(
                0.0,
                20.0,
                18.0,
                if on { Some(palette.led_on) } else { None },
                Some(stroke),
                normal,
            );
            if !on {
                pen.line(-11.3, 8.7, 11.3, 31.3, stroke, normal);
                pen.line(-11.3, 31.3, 11.3, 8.7, stroke, normal);
            }
            if !label.is_empty() {
                pen.text_vcenter(30.0, 20.0, &label, 12.0, palette.label, TextAlign::Left);
            }
        }
        ElementShape::RgbLed => {
            let size = 10.0;
            let cx = 1.0 + size;
            pen.line(0.0, -20.0, cx, 0.0, stroke, normal);
            pen.line(0.0, 20.0, cx, 0.0, stroke, normal);
            pen.circle(cx, 0.0, size, Some(fill), Some(stroke), normal);
            pen.circle(cx, 0.0, size - 2.0, Some(palette.led_on), None, 0.0);
            if !label.is_empty() {
                pen.text_vcenter(
                    2.0 * size + 15.0,
                    0.0,
                    &label,
                    12.0,
                    palette.label,
                    TextAlign::Left,
                );
            }
        }
        ElementShape::PolarityLed => {
            let width2 = 7.0;
            let height = 26.0;
            pen.path(
                &[
                    (-width2, 69.0),
                    (-width2, 44.0),
                    (width2, 44.0),
                    (width2, 69.0),
                ],
                true,
                Some(fill),
                Some(stroke),
                normal,
            );
            pen.line(0.0, 70.0, 0.0, 80.0, stroke, normal);
            if !label.is_empty() {
                pen.text_vcenter(30.0, 20.0, &label, 12.0, palette.label, TextAlign::Left);
            }
            pen.path(
                &[(-10.0, 11.0), (10.0, 11.0), (0.0, 29.0)],
                true,
                Some(fill),
                Some(stroke),
                normal,
            );
            pen.line(-10.0, 29.0, 10.0, 29.0, stroke, normal);
            pen.line(0.0, 29.0, 0.0, 44.0, stroke, normal);
            pen.line(0.0, 0.0, 0.0, 10.0, stroke, normal);
            pen.line(20.0, 12.0, 11.0, 21.0, stroke, thin);
            pen.line(18.0, 11.0, 21.0, 11.0, stroke, thin);
            pen.line(21.0, 14.0, 21.0, 11.0, stroke, thin);
            pen.line(26.0, 18.0, 17.0, 27.0, stroke, thin);
            pen.line(24.0, 17.0, 27.0, 17.0, stroke, thin);
            pen.line(27.0, 20.0, 27.0, 17.0, stroke, thin);
            let _ = height;
        }
        ElementShape::Reset => {
            let inv = attrs.bool_or("invertOutput", false);
            let x = if inv { -19.0 } else { 0.0 };
            if inv {
                pen.circle(-10.0, 0.0, 9.0, Some(fill), Some(stroke), normal);
            }
            pen.path(
                &[
                    (x - 32.0, -15.0),
                    (x - 2.0, -15.0),
                    (x - 2.0, 15.0),
                    (x - 32.0, 15.0),
                ],
                true,
                Some(fill),
                Some(stroke),
                normal,
            );
            pen.text_top(
                x - 28.0,
                -13.0,
                "R",
                11.0,
                palette.pin_text,
                TextAlign::Left,
            );
            if !label.is_empty() {
                pen.text_vcenter(x - 45.0, 0.0, &label, 12.0, palette.label, TextAlign::Right);
            }
        }
        ElementShape::Ground => {
            pen.line(-10.0, 0.0, 10.0, 0.0, stroke, normal * 1.6);
            if !label.is_empty() {
                pen.text_top(0.0, 10.0, &label, 12.0, palette.pin_text, TextAlign::Center);
            }
        }
        ElementShape::Vdd => {
            pen.path(
                &[(-10.0, 4.0), (0.0, -9.33), (10.0, 4.0)],
                false,
                None,
                Some(stroke),
                normal,
            );
            pen.line(0.0, -6.0, 0.0, 0.0, stroke, normal);
            if !label.is_empty() {
                pen.text_bottom(
                    0.0,
                    -19.33,
                    &label,
                    12.0,
                    palette.pin_text,
                    TextAlign::Center,
                );
            }
        }
        ElementShape::NotConnected => {
            pen.line(-6.0, -6.0, 6.0, 6.0, stroke, normal);
            pen.line(-6.0, 6.0, 6.0, -6.0, stroke, normal);
        }
        ElementShape::Scope => {
            pen.path(
                &[(2.0, 10.0), (2.0, -40.0), (80.0, -40.0), (80.0, 10.0)],
                false,
                None,
                Some(stroke),
                normal,
            );
            pen.path(
                &[(8.67, 3.33), (8.67, -33.33), (53.33, -33.33), (53.33, 3.33)],
                true,
                None,
                Some(stroke),
                thin,
            );
            pen.path(
                &[
                    (9.67, -6.67),
                    (26.67, -6.67),
                    (26.67, -26.67),
                    (46.67, -26.67),
                    (46.67, -6.67),
                    (53.33, -6.67),
                ],
                false,
                None,
                Some(palette.wire_low),
                thin,
            );
        }
        ElementShape::AsyncClock => {
            pen.path(
                &[(10.0, 10.0), (90.0, 10.0), (90.0, 50.0), (10.0, 50.0)],
                true,
                Some(palette.accent_soft),
                Some(stroke),
                thin,
            );
            pen.text_vcenter(50.0, 30.0, "Async", 12.0, palette.label, TextAlign::Center);
            if !label.is_empty() {
                pen.text_bottom(50.0, 0.0, &label, 12.0, palette.label, TextAlign::Center);
            }
        }
        ElementShape::DipSwitch => {
            pen.path(
                &[(-1.0, 10.0), (-59.0, 10.0), (-59.0, -10.0), (-1.0, -10.0)],
                true,
                Some(fill),
                Some(stroke),
                normal,
            );
            let on = attrs.bool_or("DipDefault", false);
            if on {
                pen.path(
                    &[(-5.0, 6.0), (-30.0, 6.0), (-30.0, -6.0), (-5.0, -6.0)],
                    true,
                    Some(palette.pin),
                    None,
                    0.0,
                );
            } else {
                pen.path(
                    &[(-55.0, 6.0), (-30.0, 6.0), (-30.0, -6.0), (-55.0, -6.0)],
                    true,
                    Some(palette.pin),
                    None,
                    0.0,
                );
            }
            if !label.is_empty() {
                pen.text_vcenter(-70.0, 0.0, &label, 12.0, palette.label, TextAlign::Right);
            }
        }
        _ => return false,
    }
    crate::draw::draw_generic_pins(pen.out, el, camera, palette, hovered_pin);
    true
}
