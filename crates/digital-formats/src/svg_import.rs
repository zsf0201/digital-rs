//! SVG import for custom circuit shapes (`draw/shapes/custom/svg/SvgImporter`).
//!
//! Parses the SVG subset supported by the original (paths, polygons,
//! polylines, rects, circles/ellipses, lines, text, groups, CSS classes,
//! transforms and `pin:`/`pin+:` circles) into a [`SvgCustomShape`] that can
//! be converted into a `.dig` `customShape` description.

use std::cell::RefCell;
use std::collections::HashMap;
use std::fmt;
use std::path::Path;
use std::rc::Rc;

use crate::xml::{XmlElement, XmlNode, parse_xml};

/// Java `GenericShape.SIZE` (pin grid).
const SIZE: f32 = 20.0;
/// Java `Context.PIXELPERMM` (`72 / 25.4f * 4 / 3`).
const PIXEL_PER_MM: f32 = 72.0 / 25.4 * 4.0 / 3.0;
/// Default font size (`Style.NORMAL.getFontSize()`).
const DEFAULT_FONT_SIZE: f32 = 24.0;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SvgImportError {
    pub message: String,
}

impl SvgImportError {
    pub fn new(message: impl Into<String>) -> Self {
        SvgImportError {
            message: message.into(),
        }
    }
}

impl fmt::Display for SvgImportError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for SvgImportError {}

/// An sRGB colour with alpha (`java.awt.Color`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SvgColor {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

impl SvgColor {
    pub const BLACK: SvgColor = SvgColor {
        r: 0,
        g: 0,
        b: 0,
        a: 255,
    };

    pub const fn new(r: u8, g: u8, b: u8, a: u8) -> Self {
        SvgColor { r, g, b, a }
    }

    pub const fn rgb(r: u8, g: u8, b: u8) -> Self {
        SvgColor { r, g, b, a: 255 }
    }

    pub fn with_alpha(self, opacity: f32) -> Self {
        let alpha = (255.0 * opacity).clamp(0.0, 255.0) as u8;
        SvgColor { a: alpha, ..self }
    }
}

/// Java `Orientation` (text anchor).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SvgOrientation {
    #[default]
    LeftBottom,
    CenterBottom,
    RightBottom,
    RightCenter,
    RightTop,
    CenterTop,
    LeftTop,
    LeftCenter,
    CenterCenter,
}

impl SvgOrientation {
    pub fn as_str(self) -> &'static str {
        match self {
            SvgOrientation::LeftBottom => "LEFTBOTTOM",
            SvgOrientation::CenterBottom => "CENTERBOTTOM",
            SvgOrientation::RightBottom => "RIGHTBOTTOM",
            SvgOrientation::RightCenter => "RIGHTCENTER",
            SvgOrientation::RightTop => "RIGHTTOP",
            SvgOrientation::CenterTop => "CENTERTOP",
            SvgOrientation::LeftTop => "LEFTTOP",
            SvgOrientation::LeftCenter => "LEFTCENTER",
            SvgOrientation::CenterCenter => "CENTERCENTER",
        }
    }

    #[allow(clippy::should_implement_trait)]
    pub fn from_str(text: &str) -> Option<Self> {
        let trimmed = text.trim();
        [
            SvgOrientation::LeftBottom,
            SvgOrientation::CenterBottom,
            SvgOrientation::RightBottom,
            SvgOrientation::RightCenter,
            SvgOrientation::RightTop,
            SvgOrientation::CenterTop,
            SvgOrientation::LeftTop,
            SvgOrientation::LeftCenter,
            SvgOrientation::CenterCenter,
        ]
        .into_iter()
        .find(|o| o.as_str().eq_ignore_ascii_case(trimmed))
    }
}

/// A text holder (`CustomShapeDescription.TextHolder`).
#[derive(Clone, Debug, PartialEq)]
pub struct SvgText {
    pub p1: (i64, i64),
    pub p2: (i64, i64),
    pub text: String,
    pub orientation: SvgOrientation,
    pub size: i64,
    pub color: Option<SvgColor>,
}

/// A pin definition (`CustomShapeDescription.Pin`).
#[derive(Clone, Debug, PartialEq)]
pub struct SvgPin {
    pub name: String,
    pub pos: (i64, i64),
    pub show_label: bool,
}

/// One path element of a polygon (`Polygon.PathElement`).
#[derive(Clone, Debug, PartialEq)]
pub enum SvgPathElement {
    MoveTo(f32, f32),
    LineTo(f32, f32),
    CurveTo((f32, f32), (f32, f32), (f32, f32)),
    QuadTo((f32, f32), (f32, f32)),
    ClosePath,
}

/// A polygon/path (`draw/graphics/Polygon`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SvgPolygon {
    pub elements: Vec<SvgPathElement>,
    pub closed: bool,
    pub even_odd: bool,
}

impl SvgPolygon {
    pub fn new(closed: bool) -> Self {
        SvgPolygon {
            elements: Vec::new(),
            closed,
            even_odd: false,
        }
    }

    pub fn is_closed(&self) -> bool {
        self.closed
    }

    pub fn set_closed(&mut self, closed: bool) {
        self.closed = closed;
    }

    pub fn set_even_odd(&mut self, even_odd: bool) {
        self.even_odd = even_odd;
    }

    pub fn add_point(&mut self, x: f32, y: f32) {
        if self.elements.is_empty() {
            self.elements.push(SvgPathElement::MoveTo(x, y));
        } else {
            self.elements.push(SvgPathElement::LineTo(x, y));
        }
    }

    pub fn add_move_to(&mut self, x: f32, y: f32) {
        self.elements.push(SvgPathElement::MoveTo(x, y));
    }

    pub fn add_curve(
        &mut self,
        c1: (f32, f32),
        c2: (f32, f32),
        p: (f32, f32),
    ) -> Result<(), SvgImportError> {
        if self.elements.is_empty() {
            return Err(SvgImportError::new(
                "cubic bezier curve is not allowed to be the first path element",
            ));
        }
        self.elements.push(SvgPathElement::CurveTo(c1, c2, p));
        Ok(())
    }

    pub fn add_quad(&mut self, c: (f32, f32), p: (f32, f32)) -> Result<(), SvgImportError> {
        if self.elements.is_empty() {
            return Err(SvgImportError::new(
                "quadratic bezier curve is not allowed to be the first path element",
            ));
        }
        self.elements.push(SvgPathElement::QuadTo(c, p));
        Ok(())
    }

    pub fn add_close_path(&mut self) {
        self.elements.push(SvgPathElement::ClosePath);
    }

    pub fn transform(&self, tr: &Transform) -> SvgPolygon {
        if tr.is_identity() {
            return self.clone();
        }
        let mut out = SvgPolygon {
            elements: Vec::with_capacity(self.elements.len()),
            closed: self.closed,
            even_odd: self.even_odd,
        };
        for element in &self.elements {
            out.elements.push(match element {
                SvgPathElement::MoveTo(x, y) => {
                    let p = tr.apply((*x, *y));
                    SvgPathElement::MoveTo(p.0, p.1)
                }
                SvgPathElement::LineTo(x, y) => {
                    let p = tr.apply((*x, *y));
                    SvgPathElement::LineTo(p.0, p.1)
                }
                SvgPathElement::CurveTo(c1, c2, p) => {
                    SvgPathElement::CurveTo(tr.apply(*c1), tr.apply(*c2), tr.apply(*p))
                }
                SvgPathElement::QuadTo(c, p) => SvgPathElement::QuadTo(tr.apply(*c), tr.apply(*p)),
                SvgPathElement::ClosePath => SvgPathElement::ClosePath,
            });
        }
        out
    }

    /// Java `Polygon.toString()`.
    pub fn to_path_string(&self) -> String {
        let mut out = String::new();
        for element in &self.elements {
            if !out.is_empty() {
                out.push(' ');
            }
            match element {
                SvgPathElement::MoveTo(x, y) => {
                    out.push_str("M ");
                    push_point(&mut out, *x, *y);
                }
                SvgPathElement::LineTo(x, y) => {
                    out.push_str("L ");
                    push_point(&mut out, *x, *y);
                }
                SvgPathElement::CurveTo(c1, c2, p) => {
                    out.push_str("C ");
                    push_point(&mut out, c1.0, c1.1);
                    out.push(' ');
                    push_point(&mut out, c2.0, c2.1);
                    out.push(' ');
                    push_point(&mut out, p.0, p.1);
                }
                SvgPathElement::QuadTo(c, p) => {
                    out.push_str("Q ");
                    push_point(&mut out, c.0, c.1);
                    out.push(' ');
                    push_point(&mut out, p.0, p.1);
                }
                SvgPathElement::ClosePath => out.push('Z'),
            }
        }
        if self.closed {
            out.push_str(" Z");
        }
        out
    }

    /// Java `Polygon.traverse` (used by tests and bounding-box helpers).
    pub fn traverse_points(&self) -> Vec<(f32, f32)> {
        let mut out = Vec::new();
        let mut start: Option<(f32, f32)> = None;
        for element in &self.elements {
            match element {
                SvgPathElement::MoveTo(x, y) | SvgPathElement::LineTo(x, y) => {
                    out.push((*x, *y));
                    start = Some((*x, *y));
                }
                SvgPathElement::CurveTo(c1, c2, p) => {
                    let s = start.unwrap_or(*p);
                    for t in [0.25f32, 0.5, 0.75] {
                        out.push(cubic_point(s, *c1, *c2, *p, t));
                    }
                    out.push(*p);
                    start = Some(*p);
                }
                SvgPathElement::QuadTo(c, p) => {
                    let s = start.unwrap_or(*p);
                    for t in [0.4f32, 0.5, 0.6] {
                        out.push(quad_point(s, *c, *p, t));
                    }
                    out.push(*p);
                    start = Some(*p);
                }
                SvgPathElement::ClosePath => {
                    start = None;
                }
            }
        }
        out
    }
}

fn cubic_point(s: (f32, f32), c1: (f32, f32), c2: (f32, f32), p: (f32, f32), t: f32) -> (f32, f32) {
    let omt = 1.0 - t;
    let a = omt * omt * omt;
    let b = 3.0 * t * omt * omt;
    let c = 3.0 * t * t * omt;
    let d = t * t * t;
    (
        s.0 * a + c1.0 * b + c2.0 * c + p.0 * d,
        s.1 * a + c1.1 * b + c2.1 * c + p.1 * d,
    )
}

fn quad_point(s: (f32, f32), c: (f32, f32), p: (f32, f32), t: f32) -> (f32, f32) {
    let omt = 1.0 - t;
    let a = omt * omt;
    let b = 2.0 * t * omt;
    let d = t * t;
    (s.0 * a + c.0 * b + p.0 * d, s.1 * a + c.1 * b + p.1 * d)
}

fn push_point(out: &mut String, x: f32, y: f32) {
    out.push_str(&format_polygon_coord(x));
    out.push(',');
    out.push_str(&format_polygon_coord(y));
}

/// Java `Math.round(float)`.
fn java_round_f32(x: f32) -> i32 {
    if x.is_nan() {
        return 0;
    }
    if x >= i32::MAX as f32 {
        return i32::MAX;
    }
    if x <= i32::MIN as f32 {
        return i32::MIN;
    }
    (x + 0.5).floor() as i32
}

fn round_point(p: (f32, f32)) -> (i64, i64) {
    (java_round_f32(p.0) as i64, java_round_f32(p.1) as i64)
}

fn format_polygon_coord(f: f32) -> String {
    if f.is_nan() {
        return "NaN".to_string();
    }
    if f.is_infinite() {
        return if f > 0.0 {
            "Infinity".to_string()
        } else {
            "-Infinity".to_string()
        };
    }
    let rounded = java_round_f32(f);
    if f == rounded as f32 {
        return rounded.to_string();
    }
    java_float_to_string(f)
}

/// Java `Float.toString(float)` (shortest round-trip representation).
fn java_float_to_string(f: f32) -> String {
    if f.is_nan() {
        return "NaN".to_string();
    }
    if f.is_infinite() {
        return if f > 0.0 {
            "Infinity".to_string()
        } else {
            "-Infinity".to_string()
        };
    }
    if f == 0.0 {
        return if f.is_sign_negative() {
            "-0.0".to_string()
        } else {
            "0.0".to_string()
        };
    }
    let neg = f < 0.0;
    let abs = f.abs();
    let sci = format!("{abs:e}");
    let (mantissa, exp_str) = sci.split_once('e').unwrap_or((&sci, "0"));
    let exp: i32 = exp_str.parse().unwrap_or(0);
    let digits: String = mantissa.chars().filter(|c| *c != '.').collect();
    let mut out = String::new();
    if neg {
        out.push('-');
    }
    if !(-3..7).contains(&exp) {
        out.push(digits.chars().next().unwrap_or('0'));
        out.push('.');
        if digits.len() > 1 {
            out.push_str(&digits[1..]);
        } else {
            out.push('0');
        }
        out.push('E');
        out.push_str(&exp.to_string());
    } else if exp >= 0 {
        let int_len = (exp + 1) as usize;
        if digits.len() <= int_len {
            out.push_str(&digits);
            for _ in digits.len()..int_len {
                out.push('0');
            }
            out.push_str(".0");
        } else {
            out.push_str(&digits[..int_len]);
            out.push('.');
            out.push_str(&digits[int_len..]);
        }
    } else {
        out.push_str("0.");
        for _ in 0..(-exp - 1) {
            out.push('0');
        }
        out.push_str(&digits);
    }
    out
}

/// A 2D affine transform (`draw/graphics/TransformMatrix`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Transform {
    pub a: f32,
    pub b: f32,
    pub c: f32,
    pub d: f32,
    pub x: f32,
    pub y: f32,
}

impl Transform {
    pub const IDENTITY: Transform = Transform {
        a: 1.0,
        b: 0.0,
        c: 0.0,
        d: 1.0,
        x: 0.0,
        y: 0.0,
    };

    pub fn translate(x: f32, y: f32) -> Self {
        Transform {
            a: 1.0,
            b: 0.0,
            c: 0.0,
            d: 1.0,
            x,
            y,
        }
    }

    pub fn scale(sx: f32, sy: f32) -> Self {
        Transform {
            a: sx,
            b: 0.0,
            c: 0.0,
            d: sy,
            x: 0.0,
            y: 0.0,
        }
    }

    /// Java `TransformMatrix.rotate(w)` (angle in degrees).
    pub fn rotate(w: f32) -> Self {
        let phi = w / 180.0 * std::f32::consts::PI;
        let cos = phi.cos();
        let sin = phi.sin();
        Transform {
            a: cos,
            b: -sin,
            c: sin,
            d: cos,
            x: 0.0,
            y: 0.0,
        }
    }

    /// Java `Transform.mul(t1, t2)`.
    #[allow(clippy::should_implement_trait)]
    pub fn mul(t1: Transform, t2: Transform) -> Transform {
        Transform {
            a: t1.a * t2.a + t1.c * t2.b,
            b: t1.b * t2.a + t1.d * t2.b,
            c: t1.a * t2.c + t1.c * t2.d,
            d: t1.b * t2.c + t1.d * t2.d,
            x: t2.a * t1.x + t2.b * t1.y + t2.x,
            y: t2.c * t1.x + t2.d * t1.y + t2.y,
        }
    }

    pub fn invert(&self) -> Transform {
        let q = self.a * self.d - self.b * self.c;
        Transform {
            a: self.d / q,
            b: -self.b / q,
            c: -self.c / q,
            d: self.a / q,
            x: (self.b * self.y - self.d * self.x) / q,
            y: (self.c * self.x - self.a * self.y) / q,
        }
    }

    pub fn apply(&self, p: (f32, f32)) -> (f32, f32) {
        (
            p.0 * self.a + p.1 * self.b + self.x,
            p.0 * self.c + p.1 * self.d + self.y,
        )
    }

    pub fn apply_direction(&self, p: (f32, f32)) -> (f32, f32) {
        (p.0 * self.a + p.1 * self.b, p.0 * self.c + p.1 * self.d)
    }

    pub fn is_identity(&self) -> bool {
        self.a == 1.0
            && self.b == 0.0
            && self.c == 0.0
            && self.d == 1.0
            && self.x == 0.0
            && self.y == 0.0
    }

    pub fn no_rotation(&self) -> bool {
        self.b.abs() < 1e-7 && self.c.abs() < 1e-7
    }

    pub fn is_uniform(&self) -> bool {
        (self.a - self.d).abs() < 1e-7 && (self.b + self.c).abs() < 1e-7
    }

    /// Java `Vector.transform(Transform)` for integer vectors.
    fn apply_int(&self, p: (i64, i64)) -> (i64, i64) {
        if self.a == 1.0 && self.b == 0.0 && self.c == 0.0 && self.d == 1.0 {
            (
                p.0 + java_round_f32(self.x) as i64,
                p.1 + java_round_f32(self.y) as i64,
            )
        } else {
            let x = p.0 as f32 * self.a + p.1 as f32 * self.b + self.x;
            let y = p.0 as f32 * self.c + p.1 as f32 * self.d + self.y;
            (x as i64, y as i64)
        }
    }
}

/// One drawable of a custom shape (`CustomShapeDescription.*Holder`).
#[derive(Clone, Debug, PartialEq)]
pub enum SvgDrawable {
    Line {
        p1: (i64, i64),
        p2: (i64, i64),
        thickness: i64,
        color: Option<SvgColor>,
    },
    Circle {
        p1: (i64, i64),
        p2: (i64, i64),
        thickness: i64,
        color: Option<SvgColor>,
        filled: bool,
    },
    Polygon {
        polygon: SvgPolygon,
        thickness: i64,
        color: Option<SvgColor>,
        filled: bool,
    },
    Text(SvgText),
}

impl SvgDrawable {
    /// Path string of a polygon drawable (for `.dig` `customShape` output).
    pub fn path_string(&self) -> Option<String> {
        match self {
            SvgDrawable::Polygon { polygon, .. } => Some(polygon.to_path_string()),
            _ => None,
        }
    }
}

/// The imported custom shape description (`CustomShapeDescription`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SvgCustomShape {
    pub pins: Vec<SvgPin>,
    pub drawables: Vec<SvgDrawable>,
    pub label: Option<SvgText>,
}

impl SvgCustomShape {
    pub fn is_empty(&self) -> bool {
        self.drawables.is_empty() && self.pins.is_empty()
    }

    pub fn pin(&self, name: &str) -> Option<&SvgPin> {
        self.pins.iter().find(|p| p.name == name)
    }

    pub fn pin_count(&self) -> usize {
        self.pins.len()
    }

    /// Java `CustomShapeDescription.transform`.
    pub fn transform(&mut self, tr: &Transform) {
        for drawable in self.drawables.iter_mut() {
            match drawable {
                SvgDrawable::Line { p1, p2, .. } => {
                    *p1 = tr.apply_int(*p1);
                    *p2 = tr.apply_int(*p2);
                }
                SvgDrawable::Circle { p1, p2, .. } => {
                    *p1 = tr.apply_int(*p1);
                    *p2 = tr.apply_int(*p2);
                }
                SvgDrawable::Polygon { polygon, .. } => {
                    *polygon = polygon.transform(tr);
                }
                SvgDrawable::Text(text) => {
                    text.p1 = tr.apply_int(text.p1);
                    text.p2 = tr.apply_int(text.p2);
                }
            }
        }
        for pin in self.pins.iter_mut() {
            pin.pos = tr.apply_int(pin.pos);
        }
        if let Some(label) = self.label.as_mut() {
            label.p1 = tr.apply_int(label.p1);
            label.p2 = tr.apply_int(label.p2);
        }
    }

    pub fn translate(&mut self, dx: i64, dy: i64) {
        self.transform(&Transform::translate(dx as f32, dy as f32));
    }
}

/// Java `SvgImporter`.
pub struct SvgImporter {
    root: XmlElement,
}

impl SvgImporter {
    pub fn new(svg: &str) -> Result<Self, SvgImportError> {
        let root =
            parse_xml(svg).map_err(|_| SvgImportError::new("Error while reading the SVG file."))?;
        Ok(SvgImporter { root })
    }

    pub fn from_file(path: &Path) -> Result<Self, SvgImportError> {
        let text = std::fs::read_to_string(path)
            .map_err(|e| SvgImportError::new(format!("Error while reading the SVG file. {e}")))?;
        Self::new(&text)
    }

    pub fn create(&self) -> Result<SvgCustomShape, SvgImportError> {
        let svg = find_svg(&self.root)
            .ok_or_else(|| SvgImportError::new("Error while reading the SVG file."))?;
        let mut builder = ShapeBuilder::default();
        let ctx = Context::default();
        create_children(&mut builder, &svg.children, &ctx)?;
        let mut shape = builder.build();
        if !shape.pins.is_empty() {
            let x_min = shape.pins.iter().map(|p| p.pos.0).min().unwrap_or(0);
            let y_min = shape.pins.iter().map(|p| p.pos.1).min().unwrap_or(0);
            shape.transform(&Transform::translate(-x_min as f32, -y_min as f32));
        }
        Ok(shape)
    }
}

/// Parses an SVG document into a custom shape.
pub fn import_svg(svg: &str) -> Result<SvgCustomShape, SvgImportError> {
    SvgImporter::new(svg)?.create()
}

/// Reads and parses an SVG file into a custom shape.
pub fn import_svg_file(path: &Path) -> Result<SvgCustomShape, SvgImportError> {
    SvgImporter::from_file(path)?.create()
}

fn find_svg(el: &XmlElement) -> Option<&XmlElement> {
    if el.name == "svg" {
        return Some(el);
    }
    for child in el.element_children() {
        if let Some(found) = find_svg(child) {
            return Some(found);
        }
    }
    None
}

fn full_text(el: &XmlElement) -> String {
    let mut out = String::new();
    for node in &el.children {
        match node {
            XmlNode::Text(t) => out.push_str(t),
            XmlNode::Element(e) => out.push_str(&full_text(e)),
        }
    }
    out
}

fn collect_descendants<'a>(el: &'a XmlElement, out: &mut Vec<&'a XmlElement>) {
    for child in el.element_children() {
        out.push(child);
        collect_descendants(child, out);
    }
}

fn attr<'a>(el: &'a XmlElement, name: &str) -> &'a str {
    el.attr(name).unwrap_or("")
}

#[derive(Default)]
struct ShapeBuilder {
    pins: Vec<SvgPin>,
    drawables: Vec<SvgDrawable>,
    label: Option<SvgText>,
}

impl ShapeBuilder {
    fn add_pin(&mut self, name: &str, pos: (i64, i64), show_label: bool) {
        if let Some(existing) = self.pins.iter_mut().find(|p| p.name == name) {
            existing.pos = pos;
            existing.show_label = show_label;
        } else {
            self.pins.push(SvgPin {
                name: name.to_string(),
                pos,
                show_label,
            });
        }
    }

    fn add_line(
        &mut self,
        p1: (i64, i64),
        p2: (i64, i64),
        thickness: i64,
        color: Option<SvgColor>,
    ) {
        self.drawables.push(SvgDrawable::Line {
            p1,
            p2,
            thickness,
            color,
        });
    }

    fn add_circle(
        &mut self,
        p1: (i64, i64),
        p2: (i64, i64),
        thickness: i64,
        color: Option<SvgColor>,
        filled: bool,
    ) {
        self.drawables.push(SvgDrawable::Circle {
            p1,
            p2,
            thickness,
            color,
            filled,
        });
    }

    fn add_polygon(
        &mut self,
        polygon: SvgPolygon,
        thickness: i64,
        color: Option<SvgColor>,
        filled: bool,
    ) {
        self.drawables.push(SvgDrawable::Polygon {
            polygon,
            thickness,
            color,
            filled,
        });
    }

    fn add_text(
        &mut self,
        p1: (i64, i64),
        p2: (i64, i64),
        text: String,
        orientation: SvgOrientation,
        size: i64,
        color: Option<SvgColor>,
    ) {
        self.drawables.push(SvgDrawable::Text(SvgText {
            p1,
            p2,
            text,
            orientation,
            size,
            color,
        }));
    }

    fn set_label(
        &mut self,
        p1: (i64, i64),
        p2: (i64, i64),
        orientation: SvgOrientation,
        size: i64,
        color: Option<SvgColor>,
    ) {
        self.label = Some(SvgText {
            p1,
            p2,
            text: String::new(),
            orientation,
            size,
            color,
        });
    }

    fn build(self) -> SvgCustomShape {
        SvgCustomShape {
            pins: self.pins,
            drawables: self.drawables,
            label: self.label,
        }
    }
}

#[derive(Clone)]
struct Context {
    transform: Transform,
    fill: Option<SvgColor>,
    fill_opacity: f32,
    stroke: Option<SvgColor>,
    stroke_opacity: f32,
    thickness: f32,
    font_size: f32,
    text_anchor: Option<String>,
    fill_rule_even_odd: bool,
    classes: Rc<RefCell<HashMap<String, String>>>,
}

impl Default for Context {
    fn default() -> Self {
        Context {
            transform: Transform::IDENTITY,
            fill: Some(SvgColor::BLACK),
            fill_opacity: 1.0,
            stroke: Some(SvgColor::BLACK),
            stroke_opacity: 1.0,
            thickness: 1.0,
            font_size: DEFAULT_FONT_SIZE,
            text_anchor: None,
            fill_rule_even_odd: false,
            classes: Rc::new(RefCell::new(HashMap::new())),
        }
    }
}

impl Context {
    fn with_element(parent: &Context, el: &XmlElement) -> Result<Self, SvgImportError> {
        let mut ctx = parent.clone();
        for (name, value) in &el.attrs {
            ctx.apply_attr(name, value.trim())?;
        }
        Ok(ctx)
    }

    fn apply_attr(&mut self, name: &str, value: &str) -> Result<(), SvgImportError> {
        match name {
            "transform" => {
                let t = TransformParser::new(value).parse();
                self.transform = Transform::mul(t, self.transform);
            }
            "fill" => self.fill = parse_color(value),
            "fill-opacity" => self.fill_opacity = parse_f32_or(value, 1.0),
            "stroke" => self.stroke = parse_color(value),
            "stroke-opacity" => self.stroke_opacity = parse_f32_or(value, 1.0),
            "stroke-width" => self.thickness = parse_length(self, value, 1.0, 1.0),
            "font-size" => {
                let current = self.font_size;
                self.font_size = parse_length(self, value, current, current);
            }
            "style" => read_style(self, value)?,
            "text-anchor" => self.text_anchor = Some(value.to_string()),
            "fill-rule" => self.fill_rule_even_odd = value.eq_ignore_ascii_case("evenodd"),
            "class" => eval_class(self, value)?,
            _ => {}
        }
        Ok(())
    }

    fn get_stroke(&self) -> Option<SvgColor> {
        create_color(self.stroke, self.stroke_opacity)
    }

    fn get_filled(&self) -> Option<SvgColor> {
        create_color(self.fill, self.fill_opacity)
    }

    fn get_thickness(&self) -> i64 {
        self.thickness as i64
    }

    fn get_text_orientation(&self) -> SvgOrientation {
        match self.text_anchor.as_deref() {
            Some("end") => SvgOrientation::RightBottom,
            Some("middle") => SvgOrientation::CenterBottom,
            _ => SvgOrientation::LeftBottom,
        }
    }

    fn get_length(&self, value: &str) -> f32 {
        parse_length(self, value, 1.0, 0.0)
    }

    fn v(&self, x: f32, y: f32) -> (f32, f32) {
        self.transform.apply((x, y))
    }

    fn add_classes(&self, classes: &str) {
        let mut t = SvgTokenizer::new(classes);
        while let Ok(true) = t.next_is_char('.') {
            let key = t.read_to('{');
            let val = t.read_to('}');
            self.classes.borrow_mut().insert(key, val);
        }
    }

    fn get_css_class(&self, key: &str) -> Option<String> {
        self.classes.borrow().get(key).cloned()
    }
}

fn create_color(color: Option<SvgColor>, opacity: f32) -> Option<SvgColor> {
    let color = color?;
    if opacity == 1.0 {
        Some(color)
    } else {
        Some(color.with_alpha(opacity))
    }
}

fn parse_f32_or(value: &str, default: f32) -> f32 {
    value.trim().parse::<f32>().unwrap_or(default)
}

fn read_style(ctx: &mut Context, style: &str) -> Result<(), SvgImportError> {
    let mut t = SvgTokenizer::new(style);
    loop {
        let command = t.read_to(':');
        if command.is_empty() {
            break;
        }
        let value = t.read_to(';');
        ctx.apply_attr(&command, &value)?;
    }
    Ok(())
}

fn eval_class(ctx: &mut Context, value: &str) -> Result<(), SvgImportError> {
    for token in value.split([',', ' ']).filter(|s| !s.is_empty()) {
        if let Some(style) = ctx.get_css_class(token) {
            read_style(ctx, &style)?;
        }
    }
    Ok(())
}

fn parse_length(ctx: &Context, value: &str, percent100: f32, default: f32) -> f32 {
    if value.is_empty() {
        return default;
    }
    let mut t = SvgTokenizer::new(value);
    let s = match t.read_float() {
        Ok(v) => v,
        Err(_) => return default,
    };
    if t.is_eof() {
        return s;
    }
    if t.next_is_char('%').unwrap_or(false) {
        return s * percent100 / 100.0;
    }
    match t.read_command() {
        Ok(cmd) => match cmd.as_str() {
            "em" => s * ctx.font_size,
            "pt" => 4.0 * s / 3.0,
            "pc" => 16.0 * s,
            "px" => s,
            "mm" => s * PIXEL_PER_MM,
            "cm" => 10.0 * s * PIXEL_PER_MM,
            "in" => 25.4 * s * PIXEL_PER_MM,
            _ => default,
        },
        Err(_) => default,
    }
}

fn parse_color(v: &str) -> Option<SvgColor> {
    let mut t = SvgTokenizer::new(v);
    if t.next_is_char('#').unwrap_or(false) {
        let c = t.remaining();
        if c.len() == 3 {
            let mut chars = c.chars();
            let r = chars.next().and_then(|ch| ch.to_digit(16)).unwrap_or(0);
            let g = chars.next().and_then(|ch| ch.to_digit(16)).unwrap_or(0);
            let b = chars.next().and_then(|ch| ch.to_digit(16)).unwrap_or(0);
            return Some(SvgColor::rgb(
                (r * 16 + r) as u8,
                (g * 16 + g) as u8,
                (b * 16 + b) as u8,
            ));
        }
        return decode_color(v);
    }
    let command = match t.read_command() {
        Ok(c) => c,
        Err(_) => return Some(SvgColor::BLACK),
    };
    match command.as_str() {
        "none" => None,
        "rgb" => {
            if t.expect('(').is_err() {
                return Some(SvgColor::BLACK);
            }
            let r = match rgb_component(&mut t) {
                Ok(v) => v,
                Err(_) => return Some(SvgColor::BLACK),
            };
            let g = match rgb_component(&mut t) {
                Ok(v) => v,
                Err(_) => return Some(SvgColor::BLACK),
            };
            let b = match rgb_component(&mut t) {
                Ok(v) => v,
                Err(_) => return Some(SvgColor::BLACK),
            };
            if t.expect(')').is_err() {
                return Some(SvgColor::BLACK);
            }
            Some(SvgColor::rgb(r, g, b))
        }
        other => named_color(other).or(Some(SvgColor::BLACK)),
    }
}

fn decode_color(v: &str) -> Option<SvgColor> {
    let hex = v
        .trim()
        .strip_prefix('#')
        .or_else(|| v.trim().strip_prefix("0x"))
        .or_else(|| v.trim().strip_prefix("0X"))?;
    let value = u32::from_str_radix(hex, 16).ok()?;
    Some(SvgColor::rgb(
        ((value >> 16) & 0xFF) as u8,
        ((value >> 8) & 0xFF) as u8,
        (value & 0xFF) as u8,
    ))
}

fn rgb_component(t: &mut SvgTokenizer) -> Result<u8, TokenizerError> {
    let v = t.read_float()?;
    let value = if t.next_is_char('%')? {
        (v * 2.55) as i32
    } else {
        v as i32
    };
    if !(0..=255).contains(&value) {
        return Err(TokenizerError::new("colour component out of range"));
    }
    Ok(value as u8)
}

fn named_color(name: &str) -> Option<SvgColor> {
    let color = match name.to_ascii_lowercase().as_str() {
        "black" => SvgColor::rgb(0, 0, 0),
        "blue" => SvgColor::rgb(0, 0, 255),
        "cyan" => SvgColor::rgb(0, 255, 255),
        "darkgray" => SvgColor::rgb(64, 64, 64),
        "gray" => SvgColor::rgb(128, 128, 128),
        "green" => SvgColor::rgb(0, 255, 0),
        "lightgray" => SvgColor::rgb(192, 192, 192),
        "magenta" => SvgColor::rgb(255, 0, 255),
        "orange" => SvgColor::rgb(255, 200, 0),
        "pink" => SvgColor::rgb(255, 175, 175),
        "red" => SvgColor::rgb(255, 0, 0),
        "white" => SvgColor::rgb(255, 255, 255),
        "yellow" => SvgColor::rgb(255, 255, 0),
        _ => return None,
    };
    Some(color)
}

fn create_children(
    builder: &mut ShapeBuilder,
    nodes: &[XmlNode],
    ctx: &Context,
) -> Result<(), SvgImportError> {
    for node in nodes {
        if let XmlNode::Element(el) = node {
            if el.name == "style" {
                ctx.add_classes(&full_text(el));
            } else {
                create_element(builder, el, ctx)?;
            }
        }
    }
    Ok(())
}

fn create_element(
    builder: &mut ShapeBuilder,
    el: &XmlElement,
    parent: &Context,
) -> Result<(), SvgImportError> {
    let c = Context::with_element(parent, el)?;
    match el.name.as_str() {
        "a" | "g" => create_children(builder, &el.children, &c)?,
        "line" => {
            let p1 = round_point(c.v(c.get_length(attr(el, "x1")), c.get_length(attr(el, "y1"))));
            let p2 = round_point(c.v(c.get_length(attr(el, "x2")), c.get_length(attr(el, "y2"))));
            builder.add_line(p1, p2, c.get_thickness(), c.get_stroke());
        }
        "rect" => draw_rect(builder, el, &c)?,
        "path" => {
            let mut parser = PolygonParser::new(attr(el, "d"));
            let mut poly = parser
                .create()
                .map_err(|_| SvgImportError::new("invalid path"))?;
            poly.set_even_odd(c.fill_rule_even_odd);
            draw_transformed_polygon(builder, &c, &poly)?;
        }
        "polygon" => {
            let mut parser = PolygonParser::new(attr(el, "points"));
            let poly = parser
                .parse_polygon()
                .map_err(|_| SvgImportError::new("invalid points"))?;
            draw_transformed_polygon(builder, &c, &poly)?;
        }
        "polyline" => {
            let mut parser = PolygonParser::new(attr(el, "points"));
            let poly = parser
                .parse_polyline()
                .map_err(|_| SvgImportError::new("invalid points"))?;
            draw_transformed_polygon(builder, &c, &poly)?;
        }
        "circle" | "ellipse" => draw_circle(builder, el, &c)?,
        "text" => draw_text(builder, el, &c)?,
        _ => {}
    }
    Ok(())
}

fn draw_transformed_polygon(
    builder: &mut ShapeBuilder,
    c: &Context,
    poly: &SvgPolygon,
) -> Result<(), SvgImportError> {
    let transformed = poly.transform(&c.transform);
    draw_polygon(builder, c, &transformed)
}

fn draw_polygon(
    builder: &mut ShapeBuilder,
    c: &Context,
    poly: &SvgPolygon,
) -> Result<(), SvgImportError> {
    if let Some(filled) = c.get_filled()
        && poly.is_closed()
    {
        builder.add_polygon(poly.clone(), c.get_thickness(), Some(filled), true);
    }
    if let Some(stroke) = c.get_stroke() {
        builder.add_polygon(poly.clone(), c.get_thickness(), Some(stroke), false);
    }
    Ok(())
}

fn draw_rect(
    builder: &mut ShapeBuilder,
    el: &XmlElement,
    c: &Context,
) -> Result<(), SvgImportError> {
    let width = c.get_length(attr(el, "width"));
    let height = c.get_length(attr(el, "height"));
    let x = c.get_length(attr(el, "x"));
    let y = c.get_length(attr(el, "y"));
    let rx_str = attr(el, "rx");
    let ry_str = attr(el, "ry");
    let (rx, ry) = if rx_str.is_empty() && ry_str.is_empty() {
        (0.0, 0.0)
    } else if rx_str.is_empty() {
        let v = c.get_length(ry_str);
        (v, v)
    } else if ry_str.is_empty() {
        let v = c.get_length(rx_str);
        (v, v)
    } else {
        (c.get_length(rx_str), c.get_length(ry_str))
    };

    let mut polygon = SvgPolygon::new(true);
    if rx * ry != 0.0 {
        let w = width - 2.0 * rx;
        let h = height - 2.0 * ry;
        let f = 4.0 * (2.0f64.sqrt() - 1.0) / 3.0;
        let cx = (f * rx as f64) as f32;
        let cy = (f * ry as f64) as f32;
        let p = c.v(x + rx + w, y);
        polygon.add_point(p.0, p.1);
        polygon.add_curve(
            c.v(x + rx + w + cx, y),
            c.v(x + width, y + ry - cy),
            c.v(x + width, y + ry),
        )?;
        let p = c.v(x + width, y + ry + h);
        polygon.add_point(p.0, p.1);
        polygon.add_curve(
            c.v(x + width, y + ry + h + cy),
            c.v(x + rx + w + cx, y + height),
            c.v(x + rx + w, y + height),
        )?;
        let p = c.v(x + rx, y + height);
        polygon.add_point(p.0, p.1);
        polygon.add_curve(
            c.v(x + rx - cx, y + height),
            c.v(x, y + ry + h + cy),
            c.v(x, y + ry + h),
        )?;
        let p = c.v(x, y + ry);
        polygon.add_point(p.0, p.1);
        polygon.add_curve(c.v(x, y + ry - cy), c.v(x + rx - cx, y), c.v(x + rx, y))?;
    } else {
        let p = c.v(x, y);
        polygon.add_point(p.0, p.1);
        let p = c.v(x + width, y);
        polygon.add_point(p.0, p.1);
        let p = c.v(x + width, y + height);
        polygon.add_point(p.0, p.1);
        let p = c.v(x, y + height);
        polygon.add_point(p.0, p.1);
    }
    draw_polygon(builder, c, &polygon)
}

fn draw_circle(
    builder: &mut ShapeBuilder,
    el: &XmlElement,
    c: &Context,
) -> Result<(), SvgImportError> {
    if let Some(id) = el.attr("id") {
        let pos = c.v(c.get_length(attr(el, "cx")), c.get_length(attr(el, "cy")));
        if let Some(name) = id.strip_prefix("pin:") {
            builder.add_pin(name.trim(), to_grid(pos), false);
            return Ok(());
        } else if let Some(name) = id.strip_prefix("pin+:") {
            builder.add_pin(name.trim(), to_grid(pos), true);
            return Ok(());
        }
    }

    let mut r: Option<(f32, f32)> = None;
    if el.attr("r").is_some() {
        let rad = c.get_length(attr(el, "r"));
        r = Some((rad, rad));
    }
    if el.attr("rx").is_some() {
        r = Some((c.get_length(attr(el, "rx")), c.get_length(attr(el, "ry"))));
    }
    let Some((mut rx, mut ry)) = r else {
        return Ok(());
    };
    let pos = (c.get_length(attr(el, "cx")), c.get_length(attr(el, "cy")));
    let matrix = c.transform;
    if matrix.no_rotation() || (rx == ry && matrix.is_uniform()) {
        let dx = matrix.apply_direction((rx, 0.0));
        rx = (dx.0 * dx.0 + dx.1 * dx.1).sqrt();
        let dy = matrix.apply_direction((0.0, ry));
        ry = (dy.0 * dy.0 + dy.1 * dy.1).sqrt();
        let center = matrix.apply(pos);
        let p1 = round_point((center.0 - rx, center.1 - ry));
        let p2 = round_point((center.0 + rx, center.1 + ry));
        if let Some(stroke) = c.get_stroke() {
            builder.add_circle(p1, p2, c.get_thickness(), Some(stroke), false);
        }
        if let Some(filled) = c.get_filled() {
            builder.add_circle(p1, p2, c.get_thickness(), Some(filled), true);
        }
    } else {
        let f = 4.0 * (2.0f64.sqrt() - 1.0) / 3.0;
        let cx = (f * rx as f64) as f32;
        let cy = (f * ry as f64) as f32;
        let x = pos.0;
        let y = pos.1;
        let mut poly = SvgPolygon::new(true);
        let p = c.v(x - rx, y);
        poly.add_point(p.0, p.1);
        poly.add_curve(c.v(x - rx, y + cy), c.v(x - cx, y + ry), c.v(x, y + ry))?;
        poly.add_curve(c.v(x + cx, y + ry), c.v(x + rx, y + cy), c.v(x + rx, y))?;
        poly.add_curve(c.v(x + rx, y - cy), c.v(x + cx, y - ry), c.v(x, y - ry))?;
        poly.add_curve(c.v(x - cx, y - ry), c.v(x - rx, y - cy), c.v(x - rx, y))?;
        draw_polygon(builder, c, &poly)?;
    }
    Ok(())
}

fn draw_text(
    builder: &mut ShapeBuilder,
    el: &XmlElement,
    c: &Context,
) -> Result<(), SvgImportError> {
    let p = (c.get_length(attr(el, "x")), c.get_length(attr(el, "y")));
    let pos0 = c.transform.apply(p);
    let pos1 = c.transform.apply((p.0 + 1.0, p.1));
    if el.attr("id") == Some("label") {
        builder.set_label(
            round_point(pos0),
            round_point(pos1),
            c.get_text_orientation(),
            java_round_f32(c.font_size) as i64,
            c.get_filled(),
        );
    } else {
        draw_text_element(builder, c, el, pos0, pos1)?;
    }
    Ok(())
}

fn draw_text_element(
    builder: &mut ShapeBuilder,
    c: &Context,
    el: &XmlElement,
    pos0: (f32, f32),
    pos1: (f32, f32),
) -> Result<(), SvgImportError> {
    let mut nodes = Vec::new();
    collect_descendants(el, &mut nodes);
    if nodes.is_empty() {
        builder.add_text(
            round_point(pos0),
            round_point(pos1),
            full_text(el),
            c.get_text_orientation(),
            java_round_f32(c.font_size) as i64,
            c.get_filled(),
        );
    } else {
        for node in nodes {
            let child = Context::with_element(c, node)?;
            draw_text_element(builder, &child, node, pos0, pos1)?;
        }
    }
    Ok(())
}

fn to_grid(pos: (f32, f32)) -> (i64, i64) {
    (
        java_round_f32(pos.0 / SIZE) as i64 * SIZE as i64,
        java_round_f32(pos.1 / SIZE) as i64 * SIZE as i64,
    )
}

// ---------------------------------------------------------------------------
// Tokenizer / transforms / path parser
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Eq)]
struct TokenizerError {
    message: String,
}

impl TokenizerError {
    fn new(message: impl Into<String>) -> Self {
        TokenizerError {
            message: message.into(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Token {
    Eof,
    Command,
    Number,
    Char,
}

struct SvgTokenizer {
    chars: Vec<char>,
    pos: usize,
    last_token_pos: usize,
    command: String,
    value: f32,
    character: char,
}

impl SvgTokenizer {
    fn new(code: &str) -> Self {
        SvgTokenizer {
            chars: code.chars().collect(),
            pos: 0,
            last_token_pos: 0,
            command: String::new(),
            value: 0.0,
            character: '\0',
        }
    }

    fn next(&mut self) -> Result<Token, TokenizerError> {
        self.last_token_pos = self.pos;
        while self.pos < self.chars.len()
            && (self.chars[self.pos].is_whitespace() || self.chars[self.pos] == ',')
        {
            self.pos += 1;
        }
        if self.pos == self.chars.len() {
            return Ok(Token::Eof);
        }
        self.character = self.chars[self.pos];
        if self.character.is_alphabetic() {
            self.command.clear();
            self.pos += 1;
            self.command.push(self.character);
            while self.pos < self.chars.len() && self.chars[self.pos].is_alphabetic() {
                self.command.push(self.chars[self.pos]);
                self.pos += 1;
            }
            return Ok(Token::Command);
        }
        if self.character.is_ascii_digit() || self.character == '-' || self.character == '+' {
            self.value = self.parse_number()?;
            return Ok(Token::Number);
        }
        self.pos += 1;
        Ok(Token::Char)
    }

    fn peek_char(&self) -> Option<char> {
        self.chars.get(self.pos).copied()
    }

    fn parse_number(&mut self) -> Result<f32, TokenizerError> {
        let p0 = self.pos;
        if matches!(self.peek_char(), Some('+') | Some('-')) {
            self.pos += 1;
        }
        while let Some(c) = self.peek_char() {
            if c.is_ascii_digit() || c == '.' {
                self.pos += 1;
            } else {
                break;
            }
        }
        if matches!(self.peek_char(), Some('e') | Some('E')) {
            self.pos += 1;
            if matches!(self.peek_char(), Some('+') | Some('-'))
                || self.peek_char().is_some_and(|c| c.is_ascii_digit())
            {
                self.pos += 1;
                while let Some(c) = self.peek_char() {
                    if c.is_ascii_digit() || c == '.' {
                        self.pos += 1;
                    } else {
                        break;
                    }
                }
            } else {
                self.pos -= 1;
            }
        }
        let text: String = self.chars[p0..self.pos].iter().collect();
        text.parse::<f32>()
            .map_err(|_| TokenizerError::new(format!("not a number {text}")))
    }

    fn unread_token(&mut self) {
        self.pos = self.last_token_pos;
    }

    fn expect(&mut self, c: char) -> Result<(), TokenizerError> {
        if self.next()? != Token::Char {
            return Err(TokenizerError::new(format!("expected character {c}")));
        }
        if self.character != c {
            return Err(TokenizerError::new(format!(
                "expected {c} found {}",
                self.character
            )));
        }
        Ok(())
    }

    fn read_float(&mut self) -> Result<f32, TokenizerError> {
        if self.next()? != Token::Number {
            return Err(TokenizerError::new("expected a number"));
        }
        Ok(self.value)
    }

    fn read_command(&mut self) -> Result<String, TokenizerError> {
        if self.next()? != Token::Command {
            return Err(TokenizerError::new("expected a command"));
        }
        Ok(self.command.clone())
    }

    fn next_is_number(&mut self) -> bool {
        let is_number = matches!(self.next(), Ok(Token::Number));
        self.unread_token();
        is_number
    }

    fn next_is_char(&mut self, c: char) -> Result<bool, TokenizerError> {
        if self.next()? == Token::Char {
            if self.character == c {
                Ok(true)
            } else {
                self.unread_token();
                Ok(false)
            }
        } else {
            self.unread_token();
            Ok(false)
        }
    }

    fn is_eof(&mut self) -> bool {
        let eof = matches!(self.next(), Ok(Token::Eof));
        if !eof {
            self.unread_token();
        }
        eof
    }

    fn remaining(&mut self) -> String {
        let s: String = self.chars[self.pos..].iter().collect();
        self.pos = self.chars.len();
        s.trim().to_string()
    }

    fn read_to(&mut self, c: char) -> String {
        let p = self.pos;
        let mut brace = 0i32;
        while self.pos < self.chars.len() && (self.chars[self.pos] != c || brace != 0) {
            match self.chars[self.pos] {
                '(' => brace += 1,
                ')' => brace -= 1,
                _ => {}
            }
            self.pos += 1;
        }
        let r: String = self.chars[p..self.pos].iter().collect();
        while self.pos < self.chars.len() && self.chars[self.pos] == c {
            self.pos += 1;
        }
        r.trim().to_string()
    }
}

struct TransformParser {
    tok: SvgTokenizer,
}

impl TransformParser {
    fn new(transform: &str) -> Self {
        TransformParser {
            tok: SvgTokenizer::new(transform),
        }
    }

    fn parse(&mut self) -> Transform {
        let mut combined = Transform::IDENTITY;
        while !self.tok.is_eof() {
            let Ok(command) = self.tok.read_command() else {
                break;
            };
            let Ok(t) = self.parse_one(&command) else {
                break;
            };
            combined = Transform::mul(t, combined);
        }
        combined
    }

    fn parse_one(&mut self, command: &str) -> Result<Transform, TokenizerError> {
        match command {
            "translate" => {
                self.tok.expect('(')?;
                let x = self.tok.read_float()?;
                let mut y = 0.0;
                if self.tok.next_is_number() {
                    y = self.tok.read_float()?;
                }
                self.tok.expect(')')?;
                Ok(Transform::translate(x, y))
            }
            "scale" => {
                self.tok.expect('(')?;
                let xs = self.tok.read_float()?;
                let mut ys = xs;
                if self.tok.next_is_number() {
                    ys = self.tok.read_float()?;
                }
                self.tok.expect(')')?;
                Ok(Transform::scale(xs, ys))
            }
            "matrix" => {
                self.tok.expect('(')?;
                let ma = self.tok.read_float()?;
                let mb = self.tok.read_float()?;
                let mc = self.tok.read_float()?;
                let md = self.tok.read_float()?;
                let mx = self.tok.read_float()?;
                let my = self.tok.read_float()?;
                self.tok.expect(')')?;
                Ok(Transform {
                    a: ma,
                    b: mc,
                    c: mb,
                    d: md,
                    x: mx,
                    y: my,
                })
            }
            "rotate" => {
                self.tok.expect('(')?;
                let w = self.tok.read_float()?;
                let t = if self.tok.next_is_number() {
                    let mut t = Transform::rotate(w);
                    let xc = self.tok.read_float()?;
                    let yc = self.tok.read_float()?;
                    t = Transform::mul(Transform::translate(-xc, -yc), t);
                    t = Transform::mul(t, Transform::translate(xc, yc));
                    t
                } else {
                    Transform::rotate(w)
                };
                self.tok.expect(')')?;
                Ok(t)
            }
            _ => Err(TokenizerError::new(format!("unknown transform: {command}"))),
        }
    }
}

struct PolygonParser {
    t: SvgTokenizer,
    x: f32,
    y: f32,
    poly_start: Option<(f32, f32)>,
    last_quad: Option<(f32, f32)>,
    last_cubic: Option<(f32, f32)>,
    command: String,
}

impl PolygonParser {
    fn new(path: &str) -> Self {
        PolygonParser {
            t: SvgTokenizer::new(path),
            x: 0.0,
            y: 0.0,
            poly_start: None,
            last_quad: None,
            last_cubic: None,
            command: String::new(),
        }
    }

    fn next_value(&mut self) -> Result<f32, TokenizerError> {
        self.t.read_float()
    }

    fn next_vector(&mut self) -> Result<(f32, f32), TokenizerError> {
        self.x = self.next_value()?;
        self.y = self.next_value()?;
        Ok((self.x, self.y))
    }

    fn next_vector_inc(&mut self) -> Result<(f32, f32), TokenizerError> {
        self.x += self.next_value()?;
        self.y += self.next_value()?;
        Ok((self.x, self.y))
    }

    fn next_vector_rel(&mut self) -> Result<(f32, f32), TokenizerError> {
        let dx = self.next_value()?;
        let dy = self.next_value()?;
        Ok((self.x + dx, self.y + dy))
    }

    fn current(&self) -> (f32, f32) {
        (self.x, self.y)
    }

    fn set_poly_start(&mut self, p: (f32, f32)) -> (f32, f32) {
        self.poly_start = Some(p);
        p
    }

    fn set_last_c2(&mut self, p: (f32, f32)) -> (f32, f32) {
        self.last_quad = Some(p);
        self.last_cubic = None;
        p
    }

    fn set_last_c3(&mut self, p: (f32, f32)) -> (f32, f32) {
        self.last_cubic = Some(p);
        self.last_quad = None;
        p
    }

    fn clear_control(&mut self) {
        self.last_quad = None;
        self.last_cubic = None;
    }

    fn get_last_c2(&self) -> (f32, f32) {
        self.last_quad.unwrap_or_else(|| self.current())
    }

    fn get_last_c3(&self) -> (f32, f32) {
        self.last_cubic.unwrap_or_else(|| self.current())
    }

    fn create(&mut self) -> Result<SvgPolygon, TokenizerError> {
        let mut p = SvgPolygon::new(false);
        let mut closed_pending = false;
        while !self.t.is_eof() {
            if self.t.next_is_number() {
                if self.command == "m" {
                    self.command = "l".to_string();
                } else if self.command == "M" {
                    self.command = "L".to_string();
                }
            } else {
                self.command = self.t.read_command()?;
            }
            match self.command.as_str() {
                "M" => {
                    if closed_pending {
                        closed_pending = false;
                        p.add_close_path();
                    }
                    let v = self.next_vector()?;
                    let v = self.set_poly_start(v);
                    p.add_move_to(v.0, v.1);
                    self.clear_control();
                }
                "m" => {
                    if closed_pending {
                        closed_pending = false;
                        p.add_close_path();
                    }
                    let v = self.next_vector_inc()?;
                    let v = self.set_poly_start(v);
                    p.add_move_to(v.0, v.1);
                    self.clear_control();
                }
                "V" => {
                    self.y = self.next_value()?;
                    let cur = self.current();
                    p.add_point(cur.0, cur.1);
                    self.clear_control();
                }
                "v" => {
                    self.y += self.next_value()?;
                    let cur = self.current();
                    p.add_point(cur.0, cur.1);
                    self.clear_control();
                }
                "H" => {
                    self.x = self.next_value()?;
                    let cur = self.current();
                    p.add_point(cur.0, cur.1);
                    self.clear_control();
                }
                "h" => {
                    self.x += self.next_value()?;
                    let cur = self.current();
                    p.add_point(cur.0, cur.1);
                    self.clear_control();
                }
                "l" => {
                    let v = self.next_vector_inc()?;
                    p.add_point(v.0, v.1);
                    self.clear_control();
                }
                "L" => {
                    let v = self.next_vector()?;
                    p.add_point(v.0, v.1);
                    self.clear_control();
                }
                "c" => {
                    let c1 = self.next_vector_rel()?;
                    let c2 = self.next_vector_rel()?;
                    self.set_last_c3(c2);
                    let end = self.next_vector_inc()?;
                    p.add_curve(c1, c2, end)
                        .map_err(|e| TokenizerError::new(e.message))?;
                }
                "C" => {
                    let c1 = self.next_vector()?;
                    let c2 = self.next_vector()?;
                    self.set_last_c3(c2);
                    let end = self.next_vector()?;
                    p.add_curve(c1, c2, end)
                        .map_err(|e| TokenizerError::new(e.message))?;
                }
                "q" => {
                    let c = self.next_vector_rel()?;
                    self.set_last_c2(c);
                    let end = self.next_vector_inc()?;
                    p.add_quad(c, end)
                        .map_err(|e| TokenizerError::new(e.message))?;
                }
                "Q" => {
                    let c = self.next_vector()?;
                    self.set_last_c2(c);
                    let end = self.next_vector()?;
                    p.add_quad(c, end)
                        .map_err(|e| TokenizerError::new(e.message))?;
                }
                "s" => {
                    let start = self.current();
                    let c2 = self.next_vector_rel()?;
                    let end = self.next_vector_inc()?;
                    self.add_cubic_with_reflect(&mut p, start, c2, end)?;
                }
                "S" => {
                    let start = self.current();
                    let c2 = self.next_vector()?;
                    let end = self.next_vector()?;
                    self.add_cubic_with_reflect(&mut p, start, c2, end)?;
                }
                "t" => {
                    let start = self.current();
                    let end = self.next_vector_inc()?;
                    self.add_quadratic_with_reflect(&mut p, start, end)?;
                }
                "T" => {
                    let start = self.current();
                    let end = self.next_vector()?;
                    self.add_quadratic_with_reflect(&mut p, start, end)?;
                }
                "a" => {
                    let current = self.current();
                    let rx = self.next_value()?;
                    let ry = self.next_value()?;
                    let rot = self.next_value()?;
                    let large = self.next_value()? != 0.0;
                    let sweep = self.next_value()? != 0.0;
                    let pos = self.next_vector_inc()?;
                    self.add_arc(&mut p, current, rx, ry, rot, large, sweep, pos);
                    self.clear_control();
                }
                "A" => {
                    let current = self.current();
                    let rx = self.next_value()?;
                    let ry = self.next_value()?;
                    let rot = self.next_value()?;
                    let large = self.next_value()? != 0.0;
                    let sweep = self.next_value()? != 0.0;
                    let pos = self.next_vector()?;
                    self.add_arc(&mut p, current, rx, ry, rot, large, sweep, pos);
                    self.clear_control();
                }
                "Z" | "z" => {
                    closed_pending = true;
                    if let Some(ps) = self.poly_start {
                        self.x = ps.0;
                        self.y = ps.1;
                    }
                    self.clear_control();
                }
                other => {
                    return Err(TokenizerError::new(format!(
                        "unsupported path command {other}"
                    )));
                }
            }
        }
        if closed_pending {
            p.set_closed(true);
        }
        Ok(p)
    }

    fn parse_polygon(&mut self) -> Result<SvgPolygon, TokenizerError> {
        self.parse_polygon_polyline(true)
    }

    fn parse_polyline(&mut self) -> Result<SvgPolygon, TokenizerError> {
        self.parse_polygon_polyline(false)
    }

    fn parse_polygon_polyline(&mut self, closed: bool) -> Result<SvgPolygon, TokenizerError> {
        let mut p = SvgPolygon::new(closed);
        while !self.t.is_eof() {
            let x = self.next_value()?;
            let y = self.next_value()?;
            p.add_point(x, y);
        }
        Ok(p)
    }

    fn add_quadratic_with_reflect(
        &mut self,
        poly: &mut SvgPolygon,
        start: (f32, f32),
        p: (f32, f32),
    ) -> Result<(), TokenizerError> {
        let last = self.get_last_c2();
        let c = (start.0 + (start.0 - last.0), start.1 + (start.1 - last.1));
        self.set_last_c2(c);
        poly.add_quad(c, p)
            .map_err(|e| TokenizerError::new(e.message))
    }

    fn add_cubic_with_reflect(
        &mut self,
        poly: &mut SvgPolygon,
        start: (f32, f32),
        c2: (f32, f32),
        p: (f32, f32),
    ) -> Result<(), TokenizerError> {
        let last = self.get_last_c3();
        let c1 = (start.0 + (start.0 - last.0), start.1 + (start.1 - last.1));
        self.set_last_c3(c2);
        poly.add_curve(c1, c2, p)
            .map_err(|e| TokenizerError::new(e.message))
    }

    #[allow(clippy::too_many_arguments)]
    fn add_arc(
        &mut self,
        p: &mut SvgPolygon,
        current: (f32, f32),
        mut rx: f32,
        mut ry: f32,
        rot: f32,
        large: bool,
        sweep: bool,
        pos: (f32, f32),
    ) {
        if rx == 0.0 || ry == 0.0 {
            p.add_point(pos.0, pos.1);
            return;
        }
        if rx < 0.0 {
            rx = -rx;
        }
        if ry < 0.0 {
            ry = -ry;
        }
        let mut tr = Transform::IDENTITY;
        if rx != ry {
            tr = Transform::scale(1.0, rx / ry);
        }
        if rot != 0.0 {
            tr = Transform::mul(Transform::rotate(-rot), tr);
        }
        let invert = tr.invert();
        let p1 = tr.apply(current);
        let p2 = tr.apply(pos);
        let mut r = rx;
        let dist = {
            let dx = p1.0 - p2.0;
            let dy = p1.1 - p2.1;
            (dx * dx + dy * dy).sqrt()
        };
        if dist > r * 2.0 {
            r = dist / 2.0;
        }
        let x1 = p1.0 as f64;
        let y1 = p1.1 as f64;
        let x2 = p2.0 as f64;
        let y2 = p2.1 as f64;
        let x1q = x1 * x1;
        let y1q = y1 * y1;
        let x2q = x2 * x2;
        let y2q = y2 * y2;
        let rq = (r * r) as f64;
        let r64 = r as f64;
        let common = rq * (y1q - 2.0 * y1 * y2 + y2q) + rq * (x1q - 2.0 * x1 * x2 + x2q);
        let common_sqrt = match sqrt(common) {
            Some(v) => v,
            None => {
                p.add_point(pos.0, pos.1);
                return;
            }
        };
        let other = rq * (4.0 * rq - y1q + y2 * (2.0 * y1 - y2)) - rq * (x1q - 2.0 * x1 * x2 + x2q);
        let other_sqrt = match sqrt(other) {
            Some(v) => v,
            None => {
                p.add_point(pos.0, pos.1);
                return;
            }
        };
        let denom = 2.0 * r64 * common_sqrt;
        let sign_x = sign(x1 - x2);
        let abs_x = (x1 - x2).abs();
        let x0a = (r64 * (y1 - y2) * other_sqrt * sign_x + r64 * (x1 + x2) * common_sqrt) / denom;
        let y0a = (r64 * (y1 + y2) * common_sqrt - r64 * other_sqrt * abs_x) / denom;
        let x0b = (r64 * (x1 + x2) * common_sqrt - r64 * (y1 - y2) * other_sqrt * sign_x) / denom;
        let y0b = (r64 * other_sqrt * abs_x + r64 * (y1 + y2) * common_sqrt) / denom;

        let start_a = (y1 - y0a).atan2(x1 - x0a);
        let mut end_a = (y2 - y0a).atan2(x2 - x0a);
        let start_b = (y1 - y0b).atan2(x1 - x0b);
        let mut end_b = (y2 - y0b).atan2(x2 - x0b);
        if sweep {
            if end_a < start_a {
                end_a += 2.0 * std::f64::consts::PI;
            }
            if end_b < start_b {
                end_b += 2.0 * std::f64::consts::PI;
            }
        } else {
            if end_a > start_a {
                end_a -= 2.0 * std::f64::consts::PI;
            }
            if end_b > start_b {
                end_b -= 2.0 * std::f64::consts::PI;
            }
        }
        let size_a = (start_a - end_a).abs();
        let size_b = (start_b - end_b).abs();
        let mut start = start_a;
        let mut end = end_a;
        let mut x0 = x0a;
        let mut y0 = y0a;
        if large ^ (size_a > size_b) {
            start = start_b;
            end = end_b;
            x0 = x0b;
            y0 = y0b;
        }
        let mut n = ((start - end).abs() / (2.0 * std::f64::consts::PI / 12.0)).round() as i32;
        if n < 1 {
            n = 1;
        }
        let mut delta = (start - end).abs() / n as f64;
        if !sweep {
            delta = -delta;
        }
        let mut last_start = start;
        start += delta;
        for _ in 1..n {
            add_arc_point(p, last_start, start, x0, y0, r, &invert);
            last_start = start;
            start += delta;
        }
        add_arc_point(p, last_start, end, x0, y0, r, &invert);
    }
}

fn add_arc_point(
    p: &mut SvgPolygon,
    alpha0: f64,
    alpha1: f64,
    x0: f64,
    y0: f64,
    r: f32,
    tr: &Transform,
) {
    let mean = (alpha0 + alpha1) / 2.0;
    let r_long = r as f64 / ((alpha0 - alpha1).abs() / 2.0).cos();
    let c = (
        (x0 + r_long * mean.cos()) as f32,
        (y0 + r_long * mean.sin()) as f32,
    );
    let p1 = (
        (x0 + r as f64 * alpha1.cos()) as f32,
        (y0 + r as f64 * alpha1.sin()) as f32,
    );
    let c = tr.apply(c);
    let p1 = tr.apply(p1);
    let _ = p.add_quad(c, p1);
}

fn sqrt(x: f64) -> Option<f64> {
    if x > 0.0 {
        Some(x.sqrt())
    } else if x > -1e-6 {
        Some(0.0)
    } else {
        None
    }
}

fn sign(x: f64) -> f64 {
    if x > 0.0 {
        1.0
    } else if x < 0.0 {
        -1.0
    } else {
        0.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse_path(text: &str) -> SvgPolygon {
        PolygonParser::new(text).create().unwrap()
    }

    fn assert_polygon(shape: &SvgCustomShape, index: usize, expected: &str, even_odd: bool) {
        let SvgDrawable::Polygon { polygon, .. } = &shape.drawables[index] else {
            panic!("drawable {index} is not a polygon");
        };
        assert_eq!(polygon.even_odd, even_odd);
        let expected = parse_path(expected);
        let got_points = polygon.traverse_points();
        let want_points = expected.traverse_points();
        assert_eq!(
            got_points.len(),
            want_points.len(),
            "point count differs:\n got: {}\nwant: {}",
            polygon.to_path_string(),
            expected.to_path_string()
        );
        for (i, (got, want)) in got_points.iter().zip(want_points.iter()).enumerate() {
            assert!(
                (got.0 - want.0).abs() < 1e-3 && (got.1 - want.1).abs() < 1e-3,
                "point {i} differs: got {got:?}, want {want:?}\n got: {}\nwant: {}",
                polygon.to_path_string(),
                expected.to_path_string()
            );
        }
    }

    fn assert_pin(shape: &SvgCustomShape, name: &str, x: i64, y: i64, show_label: bool) {
        let pin = shape
            .pin(name)
            .unwrap_or_else(|| panic!("pin {name} missing"));
        assert_eq!(pin.pos, (x, y), "pin {name} position");
        assert_eq!(pin.show_label, show_label, "pin {name} show_label");
    }

    #[test]
    fn imports_pins_and_translates_shape() {
        let shape = import_svg(
            "<svg viewBox=\"0 0 200 100\" xmlns=\"http://www.w3.org/2000/svg\">\n\
             <path d=\"M 0,0 l 0,100 l 100,0 l 0,-100\" />\n\
             <circle id=\"pin:test\" cx=\"22\" cy=\"19\" r=\"6.0923076\" />\n\
             <circle id=\"pin+:test2\" cx=\"0\" cy=\"45\" r=\"6.0923076\" />\n\
             </svg>",
        )
        .unwrap();
        assert_eq!(shape.pin_count(), 2);
        assert_pin(&shape, "test", 20, 0, false);
        assert_pin(&shape, "test2", 0, 20, true);
        assert_eq!(shape.drawables.len(), 1);
        assert_polygon(&shape, 0, "M 0,-20 L 0,80 L 100,80 L 100,-20", false);
    }

    #[test]
    fn imports_paths_and_even_odd() {
        let shape = import_svg(
            "<svg viewBox=\"0 0 200 100\" xmlns=\"http://www.w3.org/2000/svg\">\
             <path d=\"M 0,0 l 0,100 l 100,0 l 0,-100\" /></svg>",
        )
        .unwrap();
        assert_polygon(&shape, 0, "M 0,0 L 0,100 L 100,100 L 100,0", false);

        let shape = import_svg(
            "<svg viewBox=\"0 0 200 100\" xmlns=\"http://www.w3.org/2000/svg\">\
             <path fill-rule=\"evenOdd\" d=\"M 0,0 l 0,100 l 100,0 l 0,-100\" /></svg>",
        )
        .unwrap();
        assert_polygon(&shape, 0, "M 0,0 L 0,100 L 100,100 L 100,0", true);

        let shape = import_svg(
            "<svg viewBox=\"0 0 200 100\" xmlns=\"http://www.w3.org/2000/svg\">\
             <path style=\"fill-rule:evenOdd\" d=\"M 0,0 l 0,100 l 100,0 l 0,-100\" /></svg>",
        )
        .unwrap();
        assert_polygon(&shape, 0, "M 0,0 L 0,100 L 100,100 L 100,0", true);
    }

    #[test]
    fn imports_polyline_and_polygon() {
        let shape = import_svg(
            "<svg viewBox=\"0 0 200 100\" xmlns=\"http://www.w3.org/2000/svg\">\
             <polyline points=\"0,0 0,100 100,100 100,0\" /></svg>",
        )
        .unwrap();
        assert_polygon(&shape, 0, "M 0,0 L 0,100 L 100,100 L 100,0", false);

        let shape = import_svg(
            "<svg viewBox=\"0 0 200 100\" xmlns=\"http://www.w3.org/2000/svg\">\
             <polygon fill=\"none\" points=\"0,0 0,100 100,100 100,0\" /></svg>",
        )
        .unwrap();
        assert_polygon(&shape, 0, "M 0,0 L 0,100 L 100,100 L 100,0 Z", false);
    }

    #[test]
    fn imports_transforms() {
        let shape = import_svg(
            "<svg viewBox=\"0 0 200 100\" xmlns=\"http://www.w3.org/2000/svg\">\
             <polygon fill=\"none\" transform=\"translate(10,20)\" points=\"0,0 0,100 100,100 100,0\" /></svg>",
        )
        .unwrap();
        assert_polygon(&shape, 0, "M 10,20 L 10,120 L 110,120 L 110,20 Z", false);

        let shape = import_svg(
            "<svg viewBox=\"0 0 200 100\" xmlns=\"http://www.w3.org/2000/svg\">\
             <g transform=\"translate(10,20)\"><polygon fill=\"none\" points=\"0,0 0,100 100,100 100,0\" /></g></svg>",
        )
        .unwrap();
        assert_polygon(&shape, 0, "M 10,20 L 10,120 L 110,120 L 110,20 Z", false);

        let shape = import_svg(
            "<svg viewBox=\"0 0 200 100\" xmlns=\"http://www.w3.org/2000/svg\">\
             <g transform=\"translate(0,20)\"><polygon fill=\"none\" transform=\"translate(10,0)\" points=\"0,0 0,100 100,100 100,0\" /></g></svg>",
        )
        .unwrap();
        assert_polygon(&shape, 0, "M 10,20 L 10,120 L 110,120 L 110,20 Z", false);

        let shape = import_svg(
            "<svg viewBox=\"0 0 200 100\" xmlns=\"http://www.w3.org/2000/svg\">\
             <g transform=\"rotate(30)\"><path fill=\"none\" stroke=\"black\" d=\"M 0,0 L 0,100 L 100,100 L 100,0 Z\"/></g></svg>",
        )
        .unwrap();
        assert_polygon(
            &shape,
            0,
            "M 0,0 L -50,86.60254 L 36.60254,136.60254 L 86.60254,50 Z",
            false,
        );

        let shape = import_svg(
            "<svg viewBox=\"0 0 200 100\" xmlns=\"http://www.w3.org/2000/svg\">\
             <g transform=\"rotate(45, 50, 50)\"><path fill=\"none\" stroke=\"black\" d=\"M 0,0 L 0,100 L 100,100 L 100,0 Z\"/></g></svg>",
        )
        .unwrap();
        assert_polygon(
            &shape,
            0,
            "M 50,-20.710678 L -20.710678,50 L 50,120.71068 L 120.71068,50 Z",
            false,
        );

        let shape = import_svg(
            "<svg viewBox=\"0 0 200 100\" xmlns=\"http://www.w3.org/2000/svg\">\
             <g transform=\"matrix(0.8,0.2,0.1,0.9,5,10)\"><path fill=\"none\" stroke=\"black\" d=\"M 0,0 L 0,100 L 100,100 L 100,0 Z\"/></g></svg>",
        )
        .unwrap();
        assert_polygon(&shape, 0, "M 5,10 L 15,100 L 95,120 L 85,30 Z", false);
    }

    #[test]
    fn imports_rects_and_rounded_rects() {
        let shape = import_svg(
            "<svg viewBox=\"0 0 200 100\" xmlns=\"http://www.w3.org/2000/svg\">\
             <rect fill=\"none\" stroke=\"black\" x=\"10\" y=\"20\" width=\"70\" height=\"80\"/></svg>",
        )
        .unwrap();
        assert_polygon(&shape, 0, "M 10,20 L 80,20 L 80,100 L 10,100 Z", false);

        let shape = import_svg(
            "<svg viewBox=\"0 0 200 100\" xmlns=\"http://www.w3.org/2000/svg\">\
             <rect fill=\"none\" stroke=\"black\" x=\"10\" y=\"20\" rx=\"10\" ry=\"20\" width=\"70\" height=\"80\"/></svg>",
        )
        .unwrap();
        assert_polygon(
            &shape,
            0,
            "M 70,20 C 75.52285,20 80,28.954304 80,40 L 80,80 C 80,91.04569 75.52285,100 70,100 L 20,100 C 14.477152,100 10,91.04569 10,80 L 10,40 C 10,28.954304 14.477152,20 20,20 Z",
            false,
        );
    }

    #[test]
    fn imports_circles_and_ellipses() {
        let shape = import_svg(
            "<svg viewBox=\"0 0 200 100\" xmlns=\"http://www.w3.org/2000/svg\">\
             <g transform=\"matrix(0.8,0.2,0.1,0.9,5,10)\">\
             <circle fill=\"none\" stroke=\"black\" cx=\"50\" cy=\"60\" r=\"30\" /></g></svg>",
        )
        .unwrap();
        assert_polygon(
            &shape,
            0,
            "M 27,68 C 28.656855,82.91169 40.745167,97.686295 54,101 C 67.25484,104.313705 76.65685,94.91169 75,80 C 73.34315,65.08831 61.254833,50.31371 48,47 C 34.745167,43.68629 25.343145,53.08831 27,68 Z",
            false,
        );

        let shape = import_svg(
            "<svg viewBox=\"0 0 200 100\" xmlns=\"http://www.w3.org/2000/svg\">\
             <g transform=\"matrix(2,0,0,2,5,10)\"><circle fill=\"none\" stroke=\"black\" cx=\"30\" cy=\"30\" r=\"30\" /></g></svg>",
        )
        .unwrap();
        let SvgDrawable::Circle { p1, p2, .. } = &shape.drawables[0] else {
            panic!("expected circle");
        };
        assert_eq!(*p1, (5, 10));
        assert_eq!(*p2, (125, 130));

        let shape = import_svg(
            "<svg viewBox=\"0 0 200 100\" xmlns=\"http://www.w3.org/2000/svg\">\
             <g transform=\"rotate(10)\"><circle fill=\"none\" stroke=\"black\" cx=\"30\" cy=\"30\" r=\"30\" /></g></svg>",
        )
        .unwrap();
        let SvgDrawable::Circle { p1, p2, .. } = &shape.drawables[0] else {
            panic!("expected circle");
        };
        assert_eq!(*p1, (-6, 5));
        assert_eq!(*p2, (54, 65));

        let shape = import_svg(
            "<svg viewBox=\"0 0 200 100\" xmlns=\"http://www.w3.org/2000/svg\">\
             <g transform=\"rotate(10)\"><ellipse fill=\"none\" stroke=\"black\" cx=\"30\" cy=\"30\" rx=\"30\" ry=\"40\" /></g></svg>",
        )
        .unwrap();
        assert_polygon(
            &shape,
            0,
            "M -5.2094455,29.544231 C -9.045575,51.300007 1.072031,71.26889 17.388859,74.14598 C 33.70569,77.02308 50.04289,61.7189 53.879017,39.963123 C 57.71515,18.207352 47.59754,-1.7615356 31.280714,-4.6386323 C 14.963885,-7.51573 -1.3733156,7.78846 -5.2094455,29.544231 Z",
            false,
        );

        let shape = import_svg(
            "<svg viewBox=\"0 0 200 100\" xmlns=\"http://www.w3.org/2000/svg\">\
             <g transform=\"scale(1.5,2)\"><ellipse fill=\"none\" stroke=\"black\" cx=\"30\" cy=\"30\" rx=\"30\" ry=\"40\" /></g></svg>",
        )
        .unwrap();
        let SvgDrawable::Circle { p1, p2, .. } = &shape.drawables[0] else {
            panic!("expected circle");
        };
        assert_eq!(*p1, (0, -20));
        assert_eq!(*p2, (90, 140));
    }

    #[test]
    fn imports_lines_and_scaling_units() {
        let shape = import_svg(
            "<svg viewBox=\"0 0 200 100\" xmlns=\"http://www.w3.org/2000/svg\">\
             <g transform=\"scale(2,3)\"><line fill=\"none\" stroke=\"black\" x1=\"10\" y1=\"20\" x2=\"80\" y2=\"70\" /></g></svg>",
        )
        .unwrap();
        let SvgDrawable::Line { p1, p2, .. } = &shape.drawables[0] else {
            panic!("expected line");
        };
        assert_eq!(*p1, (20, 60));
        assert_eq!(*p2, (160, 210));

        let shape = import_svg(
            "<?xml version=\"1.0\" encoding=\"utf-8\"?>\
             <svg version=\"1.1\"><rect stroke=\"black\" stroke-width=\"3\" fill=\"none\" x=\"1cm\" y=\"1cm\" width=\"8cm\" height=\"8cm\"/></svg>",
        )
        .unwrap();
        assert_polygon(
            &shape,
            0,
            "M 37.795277,37.795277 L 340.1575,37.795277 L 340.1575,340.1575 L 37.795277,340.1575 Z",
            false,
        );
    }

    #[test]
    fn imports_arcs() {
        let shape = import_svg(
            "<svg viewBox=\"0 0 200 100\" xmlns=\"http://www.w3.org/2000/svg\">\
             <path fill=\"none\" stroke=\"black\" stroke-width=\"3\" d=\"M 0,0 L 40,0 A 31,80,30,0,0,100,0 L 140,0\"/></svg>",
        )
        .unwrap();
        assert_polygon(
            &shape,
            0,
            "M 0,0 L 40,0 Q 37.201767,16.104305 40.89812,25.364246 Q 44.594475,34.624187 53.821163,34.624184 Q 63.047855,34.624187 75.39799,25.364246 Q 87.748116,16.104305 100,0 L 140,0",
            false,
        );

        let shape = import_svg(
            "<svg viewBox=\"0 0 200 100\" xmlns=\"http://www.w3.org/2000/svg\">\
             <path fill=\"none\" stroke=\"black\" stroke-width=\"3\" d=\"M 0,0 L 40,0 A 31,80,30,1,0,100,0 L 140,0\"/></svg>",
        )
        .unwrap();
        assert_polygon(
            &shape,
            0,
            "M 0,0 L 40,0 Q 27.482368,16.453613 18.429781,35.611202 Q 9.377195,54.76879 6.2476597,71.42859 Q 3.118122,88.08838 6.761387,97.72682 Q 10.404648,107.36524 19.83147,107.36525 Q 29.25829,107.36525 41.90905,97.726814 Q 54.559814,88.08838 66.999504,71.42859 Q 79.4392,54.76879 88.29014,35.611202 Q 97.141075,16.453615 100,0 L 140,0",
            false,
        );
    }

    #[test]
    fn imports_inkscape_and_illustrator_files() {
        let shape = import_svg(
            "<svg viewBox=\"0 0 200 200\" xmlns=\"http://www.w3.org/2000/svg\">\
             <rect fill=\"none\" stroke=\"black\" stroke-width=\"3\" transform=\"rotate(45,100,100)\" x=\"50\" y=\"50\" width=\"100\" height=\"100\" /></svg>",
        )
        .unwrap();
        assert_polygon(
            &shape,
            0,
            "M 100,29.289322 L 170.71068,100 L 100,170.71068 L 29.289322,100 Z",
            false,
        );

        let shape = import_svg(
            "<svg viewBox=\"0 0 200 200\" xmlns=\"http://www.w3.org/2000/svg\">\
             <g transform=\"rotate(45, 100, 100)\"><g transform=\"translate(10,10)\">\
             <rect fill=\"none\" stroke=\"black\" stroke-width=\"3\" x=\"50\" y=\"50\" width=\"100\" height=\"100\" /></g></g></svg>",
        )
        .unwrap();
        assert_polygon(
            &shape,
            0,
            "M 100,43.431458 L 170.71068,114.142136 L 100,184.85281 L 29.289322,114.142136 Z",
            false,
        );

        let shape = import_svg(
            "<svg viewBox=\"-80 -80 240 200\">\
             <text xml:space=\"preserve\" style=\"font-style:normal;font-weight:normal;font-size:15px;line-height:25px;font-family:Sans;letter-spacing:0px;word-spacing:0px;fill:#000000;fill-opacity:1;stroke:none;stroke-width:1px;stroke-linecap:butt;stroke-linejoin:miter;stroke-opacity:1\" x=\"3.55761\" y=\"53.782589\" id=\"text4523\"><tspan sodipodi:role=\"line\" id=\"tspan4521\" x=\"3.55761\" y=\"53.782589\">FA</tspan></text></svg>",
        )
        .unwrap();
        let SvgDrawable::Text(text) = &shape.drawables[0] else {
            panic!("expected text");
        };
        assert_eq!(text.p1, (4, 54));
        assert_eq!(text.size, 15);
        assert_eq!(text.text, "FA");

        let shape = import_svg(
            "<svg viewBox=\"0 0 200 200\" xmlns=\"http://www.w3.org/2000/svg\">\
             <style type=\"text/css\">.st0{fill:#FFFFB4;fill-opacity:0.7843;stroke:#000000;stroke-width:3;}.st1{font-family:'ArialMT';}.st2{font-size:24px;}.st3{fill:#0000B2;}.st4{fill:#808080;}.st5{font-size:18px;}.st6{fill:#B20000;}</style>\
             <path class=\"st0\" d=\"M80,70c0,0,15,0,30,0c40,0,40,60,5,60c-15,0-35,0-35,0V70z\"/>\
             <text id=\"label\" transform=\"matrix(1 0 0 1 81.8621 60)\" class=\"st1 st2\">Label</text>\
             <g><circle id=\"pin:A\" class=\"st3\" cx=\"80\" cy=\"80\" r=\"3\"/><text transform=\"matrix(1 0 0 1 84 86)\" class=\"st4 st1 st5\">A</text></g>\
             <g><circle id=\"pin:B\" class=\"st3\" cx=\"79.5\" cy=\"118.8\" r=\"3\"/><text transform=\"matrix(1 0 0 1 83.5 124.8469)\" class=\"st4 st1 st5\">B</text></g>\
             <g><circle id=\"pin:Y\" class=\"st6\" cx=\"140\" cy=\"99\" r=\"3\"/><text transform=\"matrix(1 0 0 1 124.6611 105)\" class=\"st4 st1 st5\">Y</text></g>\
             </svg>",
        )
        .unwrap();
        assert_eq!(shape.pin_count(), 3);
        assert_pin(&shape, "A", 0, 0, false);
        assert_pin(&shape, "B", 0, 40, false);
        assert_pin(&shape, "Y", 60, 20, false);
        assert!(shape.label.is_some());
        let label = shape.label.as_ref().unwrap();
        assert_eq!(label.p1, (2, -20));
        assert_eq!(label.size, 24);
        assert_polygon(
            &shape,
            0,
            "M 0,-10 C 0,-10 15,-10 30,-10 C 70,-10 70,50 35,50 C 20,50 0,50 0,50 L 0,-10 Z",
            false,
        );
        assert_polygon(
            &shape,
            1,
            "M 0,-10 C 0,-10 15,-10 30,-10 C 70,-10 70,50 35,50 C 20,50 0,50 0,50 L 0,-10 Z",
            false,
        );
        let texts: Vec<&SvgText> = shape
            .drawables
            .iter()
            .filter_map(|d| match d {
                SvgDrawable::Text(t) => Some(t),
                _ => None,
            })
            .collect();
        assert_eq!(texts.len(), 3);
        assert_eq!(
            (texts[0].p1, texts[0].size, texts[0].text.as_str()),
            ((4, 6), 18, "A")
        );
        assert_eq!(
            (texts[1].p1, texts[1].size, texts[1].text.as_str()),
            ((4, 45), 18, "B")
        );
        assert_eq!(
            (texts[2].p1, texts[2].size, texts[2].text.as_str()),
            ((45, 25), 18, "Y")
        );
    }

    #[test]
    fn rejects_invalid_svg_and_paths() {
        assert!(import_svg("<not-svg").is_err());
        assert!(import_svg("<svg><path d=\"M 0,0 X 1,1\"/></svg>").is_err());
        assert!(import_svg("<svg><polygon points=\"0,0 1\"/></svg>").is_err());
    }
}
