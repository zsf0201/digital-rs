//! Drawing primitives, text markup formatting and SVG export for FSM diagrams.
//!
//! This is a focused port of Digital's `draw.graphics` pieces used by
//! `FSM.drawTo` (`GraphicSVG`, `GraphicMinMax`, `Style`, `Polygon` and the text
//! markup parser/formatter). It keeps the original SVG layout so exported
//! diagrams match the Java implementation.

use crate::model::{Fsm, Vec2};

// ---------------------------------------------------------------------------
// Java float / double formatting
// ---------------------------------------------------------------------------

/// Java `Math.round(float)`.
pub fn java_round_f32(x: f32) -> i32 {
    (x + 0.5).floor() as i32
}

/// Java `Math.round(double)`.
pub fn java_round_f64(x: f64) -> i32 {
    (x + 0.5).floor() as i32
}

/// Formats a float like Java's `Float.toString`.
pub fn java_float(f: f32) -> String {
    if f.is_nan() {
        return "NaN".to_string();
    }
    if f.is_infinite() {
        return if f.is_sign_negative() {
            "-Infinity".to_string()
        } else {
            "Infinity".to_string()
        };
    }
    if f == 0.0 {
        return if f.is_sign_negative() {
            "-0.0".to_string()
        } else {
            "0.0".to_string()
        };
    }
    let abs = f.abs();
    if (1e-3..1e7).contains(&abs) {
        let s = format!("{f}");
        let s = if s.contains('.') { s } else { format!("{s}.0") };
        java_tie_break(&s, f)
    } else {
        let s = format!("{f:e}");
        let (mant, exp) = s.split_once('e').unwrap_or((s.as_str(), "0"));
        let mant = if mant.contains('.') {
            mant.to_string()
        } else {
            format!("{mant}.0")
        };
        let exp = exp.strip_prefix('+').unwrap_or(exp);
        format!("{mant}E{exp}")
    }
}

/// Java's `Float.toString` breaks equidistant shortest-decimal ties towards
/// an even last digit (e.g. `485.578125f` prints as `485.57812`, while Rust's
/// shortest formatter prints `485.57813`). Adjust the last digit when the
/// neighbouring candidate round-trips to the same float and is at least as
/// close to the exact value.
fn java_tie_break(s: &str, f: f32) -> String {
    let (sign, body) = match s.strip_prefix('-') {
        Some(rest) => ("-", rest),
        None => ("", s),
    };
    let Some(dot) = body.find('.') else {
        return s.to_string();
    };
    let int_part = &body[..dot];
    let frac_part = &body[dot + 1..];
    let Some(last) = frac_part.as_bytes().last().copied() else {
        return s.to_string();
    };
    if !last.is_ascii_digit() {
        return s.to_string();
    }
    let exact = f as f64;
    let Ok(orig_f64) = s.parse::<f64>() else {
        return s.to_string();
    };
    let mut best = s.to_string();
    let mut best_dist = (orig_f64 - exact).abs();
    let mut best_even = (last - b'0').is_multiple_of(2);
    for delta in [-1i32, 1i32] {
        let d = (last - b'0') as i32 + delta;
        if !(0..=9).contains(&d) {
            continue;
        }
        let mut cand = String::with_capacity(s.len());
        cand.push_str(sign);
        cand.push_str(int_part);
        cand.push('.');
        cand.push_str(&frac_part[..frac_part.len() - 1]);
        cand.push((b'0' + d as u8) as char);
        if cand.parse::<f32>().map(|v| v.to_bits()) != Ok(f.to_bits()) {
            continue;
        }
        let Ok(cand_f64) = cand.parse::<f64>() else {
            continue;
        };
        let dist = (cand_f64 - exact).abs();
        let even = d % 2 == 0;
        if dist < best_dist || (dist == best_dist && even && !best_even) {
            best = cand;
            best_dist = dist;
            best_even = even;
        }
    }
    best
}

/// Formats a double like Java's `Double.toString`.
pub fn java_float64(f: f64) -> String {
    if f.is_nan() {
        return "NaN".to_string();
    }
    if f.is_infinite() {
        return if f.is_sign_negative() {
            "-Infinity".to_string()
        } else {
            "Infinity".to_string()
        };
    }
    if f == 0.0 {
        return if f.is_sign_negative() {
            "-0.0".to_string()
        } else {
            "0.0".to_string()
        };
    }
    let abs = f.abs();
    if (1e-3..1e7).contains(&abs) {
        let s = format!("{f}");
        if s.contains('.') { s } else { format!("{s}.0") }
    } else {
        let s = format!("{f:e}");
        let (mant, exp) = s.split_once('e').unwrap_or((s.as_str(), "0"));
        let mant = if mant.contains('.') {
            mant.to_string()
        } else {
            format!("{mant}.0")
        };
        let exp = exp.strip_prefix('+').unwrap_or(exp);
        format!("{mant}E{exp}")
    }
}

/// Java `Polygon.str(float)`: whole numbers are printed as integers.
fn path_float(f: f32) -> String {
    if f.is_finite() && f == f.trunc() {
        format!("{}", f as i64)
    } else {
        java_float(f)
    }
}

// ---------------------------------------------------------------------------
// Styles, orientation and polygons
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ColorKey {
    Main,
    Pins,
    Highlight,
}

impl ColorKey {
    pub fn rgb(self) -> (u8, u8, u8) {
        match self {
            ColorKey::Main => (0, 0, 0),
            ColorKey::Pins => (128, 128, 128),
            ColorKey::Highlight => (0, 255, 255),
        }
    }

    pub fn hex(self) -> String {
        let (r, g, b) = self.rgb();
        format!("#{r:02x}{g:02x}{b:02x}")
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Style {
    pub thickness: i32,
    pub filled: bool,
    pub color: ColorKey,
    pub font_size: i32,
    pub italic: bool,
}

impl Style {
    pub const fn normal() -> Self {
        Style {
            thickness: 4,
            filled: false,
            color: ColorKey::Main,
            font_size: 24,
            italic: false,
        }
    }

    pub const fn inout() -> Self {
        Style {
            thickness: 4,
            filled: false,
            color: ColorKey::Main,
            font_size: 24,
            italic: true,
        }
    }

    pub const fn shape_pin() -> Self {
        Style {
            thickness: 2,
            filled: false,
            color: ColorKey::Pins,
            font_size: 18,
            italic: false,
        }
    }

    pub const fn filled() -> Self {
        Style {
            thickness: 4,
            filled: true,
            color: ColorKey::Main,
            font_size: 24,
            italic: false,
        }
    }

    pub const fn highlight() -> Self {
        Style {
            thickness: 4,
            filled: false,
            color: ColorKey::Highlight,
            font_size: 24,
            italic: false,
        }
    }
}

/// Text orientation (only the values used by FSM drawing are needed, but the
/// full 3x3 grid is represented for completeness).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Orientation {
    pub x: i32,
    pub y: i32,
}

impl Orientation {
    pub const LEFT_BOTTOM: Orientation = Orientation { x: 0, y: 0 };
    pub const CENTER_BOTTOM: Orientation = Orientation { x: 1, y: 0 };
    pub const RIGHT_BOTTOM: Orientation = Orientation { x: 2, y: 0 };
    pub const RIGHT_CENTER: Orientation = Orientation { x: 2, y: 1 };
    pub const RIGHT_TOP: Orientation = Orientation { x: 2, y: 2 };
    pub const CENTER_TOP: Orientation = Orientation { x: 1, y: 2 };
    pub const LEFT_TOP: Orientation = Orientation { x: 0, y: 2 };
    pub const LEFT_CENTER: Orientation = Orientation { x: 0, y: 1 };
    pub const CENTER_CENTER: Orientation = Orientation { x: 1, y: 1 };

    pub fn rot(self, n: i32) -> Orientation {
        if self == Orientation::CENTER_CENTER {
            return self;
        }
        let all = [
            Orientation::LEFT_BOTTOM,
            Orientation::CENTER_BOTTOM,
            Orientation::RIGHT_BOTTOM,
            Orientation::RIGHT_CENTER,
            Orientation::RIGHT_TOP,
            Orientation::CENTER_TOP,
            Orientation::LEFT_TOP,
            Orientation::LEFT_CENTER,
        ];
        let idx = all.iter().position(|o| *o == self).unwrap_or(0) as i32;
        let mut p = idx + n * 2;
        if p > 7 {
            p -= 8;
        }
        if p < 0 {
            p += 8;
        }
        all[p as usize]
    }
}

/// `GraphicSwing.getMirrorYOrientation`.
pub fn mirror_y_orientation(orient: Orientation, p1: Vec2, p2: Vec2, p3: Vec2) -> i32 {
    let mut oy = orient.y;
    let d0 = p2.sub(p1).orthogonal();
    let d1 = p3.sub(p1);
    if d0.dot(d1) < 0.0 {
        oy = 2 - oy;
    }
    oy
}

#[derive(Clone, Debug)]
pub enum PathElem {
    MoveTo(Vec2),
    LineTo(Vec2),
    QuadTo(Vec2, Vec2),
    CurveTo(Vec2, Vec2, Vec2),
    ClosePath,
}

#[derive(Clone, Debug, Default)]
pub struct Polygon {
    pub path: Vec<PathElem>,
    pub closed: bool,
}

impl Polygon {
    pub fn new(closed: bool) -> Self {
        Polygon {
            path: Vec::new(),
            closed,
        }
    }

    pub fn add_point(&mut self, p: Vec2) -> &mut Self {
        if self.path.is_empty() {
            self.path.push(PathElem::MoveTo(p));
        } else {
            self.path.push(PathElem::LineTo(p));
        }
        self
    }

    pub fn add_quad(&mut self, c: Vec2, p: Vec2) -> &mut Self {
        self.path.push(PathElem::QuadTo(c, p));
        self
    }

    pub fn add_cubic(&mut self, c1: Vec2, c2: Vec2, p: Vec2) -> &mut Self {
        self.path.push(PathElem::CurveTo(c1, c2, p));
        self
    }

    pub fn add_close_path(&mut self) -> &mut Self {
        self.path.push(PathElem::ClosePath);
        self
    }

    /// Java `Polygon.toString()` (SVG path data).
    pub fn to_path_string(&self) -> String {
        let mut out = String::new();
        for pe in &self.path {
            if !out.is_empty() {
                out.push(' ');
            }
            match pe {
                PathElem::MoveTo(p) => {
                    out.push_str("M ");
                    out.push_str(&path_float(p.x));
                    out.push(',');
                    out.push_str(&path_float(p.y));
                }
                PathElem::LineTo(p) => {
                    out.push_str("L ");
                    out.push_str(&path_float(p.x));
                    out.push(',');
                    out.push_str(&path_float(p.y));
                }
                PathElem::QuadTo(c, p) => {
                    out.push_str("Q ");
                    out.push_str(&path_float(c.x));
                    out.push(',');
                    out.push_str(&path_float(c.y));
                    out.push(' ');
                    out.push_str(&path_float(p.x));
                    out.push(',');
                    out.push_str(&path_float(p.y));
                }
                PathElem::CurveTo(c1, c2, p) => {
                    out.push_str("C ");
                    out.push_str(&path_float(c1.x));
                    out.push(',');
                    out.push_str(&path_float(c1.y));
                    out.push(' ');
                    out.push_str(&path_float(c2.x));
                    out.push(',');
                    out.push_str(&path_float(c2.y));
                    out.push(' ');
                    out.push_str(&path_float(p.x));
                    out.push(',');
                    out.push_str(&path_float(p.y));
                }
                PathElem::ClosePath => out.push('Z'),
            }
        }
        if self.closed {
            out.push_str(" Z");
        }
        out
    }

    /// Java `Polygon.traverse`: visits the points used for bounding boxes.
    pub fn traverse_points(&self, f: &mut impl FnMut(Vec2)) {
        let mut start = Vec2::default();
        let mut have_start = false;
        for pe in &self.path {
            match pe {
                PathElem::MoveTo(p) | PathElem::LineTo(p) => {
                    f(*p);
                    start = *p;
                    have_start = true;
                }
                PathElem::QuadTo(c, p) => {
                    if have_start {
                        for t in [0.4f32, 0.5, 0.6] {
                            let omt = 1.0 - t;
                            let q = start
                                .mul(omt * omt)
                                .add(c.mul(2.0 * t * omt))
                                .add(p.mul(t * t));
                            f(q);
                        }
                    }
                    f(*p);
                    start = *p;
                }
                PathElem::CurveTo(c1, c2, p) => {
                    if have_start {
                        for t in [0.25f32, 0.5, 0.75] {
                            let omt = 1.0 - t;
                            let q = start
                                .mul(omt * omt * omt)
                                .add(c1.mul(3.0 * t * omt * omt))
                                .add(c2.mul(3.0 * t * t * omt))
                                .add(p.mul(t * t * t));
                            f(q);
                        }
                    }
                    f(*p);
                    start = *p;
                }
                PathElem::ClosePath => {}
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Graphic trait
// ---------------------------------------------------------------------------

pub trait Graphic {
    fn draw_line(&mut self, p1: Vec2, p2: Vec2, style: &Style);
    fn draw_polygon(&mut self, poly: &Polygon, style: &Style);
    fn draw_circle(&mut self, p1: Vec2, p2: Vec2, style: &Style);
    fn draw_text(
        &mut self,
        p1: Vec2,
        p2: Vec2,
        p3: Vec2,
        text: &str,
        orientation: Orientation,
        style: &Style,
    );
    fn set_bounding_box(&mut self, _min: Vec2, _max: Vec2) {}
    fn close(&mut self) {}
}

/// Convenience wrapper for horizontal centered text (`Graphic.drawText(pos, ...)`).
pub fn draw_text_cc(gr: &mut dyn Graphic, pos: Vec2, text: &str, style: &Style) {
    gr.draw_text(
        pos,
        pos.add_xy(1.0, 0.0),
        pos.add_xy(0.0, -1.0),
        text,
        Orientation::CENTER_CENTER,
        style,
    );
}

/// Java `Transition.drawArrow`.
pub fn draw_arrow(
    gr: &mut dyn Graphic,
    start: Vec2,
    anchor0: Option<Vec2>,
    anchor: Option<Vec2>,
    end: Vec2,
    style: &Style,
) {
    let anchor = anchor.unwrap_or_else(|| start.add(end).div(2.0));
    let mut poly = Polygon::new(false);
    poly.add_point(start);
    if let Some(a0) = anchor0 {
        poly.add_cubic(a0, anchor, end);
    } else {
        poly.add_quad(anchor, end);
    }
    gr.draw_polygon(&poly, style);

    let dir = anchor.sub(end).norm().mul(20.0);
    let lot = dir.orthogonal().mul(0.3);
    let mut head = Polygon::new(false);
    head.add_point(end.add(dir).add(lot));
    head.add_point(end.sub(dir.mul(0.1)));
    head.add_point(end.add(dir).sub(lot));
    gr.draw_polygon(&head, style);
}

// ---------------------------------------------------------------------------
// Text markup parser / formatter / width measurement
// ---------------------------------------------------------------------------

#[derive(Clone, Debug)]
enum Txt {
    Simple(String),
    Char(char),
    Blank,
    Sentence(Vec<Txt>),
    Index {
        var: Box<Txt>,
        sub: Option<Box<Txt>>,
        sup: Option<Box<Txt>>,
    },
    Decorate {
        style: DecStyle,
        content: Box<Txt>,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum DecStyle {
    Normal,
    Overline,
    Math,
}

impl Txt {
    fn simplify(self) -> Option<Txt> {
        match self {
            Txt::Simple(s) => {
                if s.is_empty() {
                    None
                } else {
                    Some(Txt::Simple(s))
                }
            }
            Txt::Sentence(list) => {
                if list.len() == 1 {
                    list.into_iter().next()
                } else {
                    Some(Txt::Sentence(list))
                }
            }
            Txt::Index { var, sub, sup } => {
                if sub.is_none() && sup.is_none() {
                    Some(*var)
                } else {
                    Some(Txt::Index { var, sub, sup })
                }
            }
            Txt::Decorate { style, content } => {
                if style == DecStyle::Normal {
                    Some(*content)
                } else {
                    Some(Txt::Decorate { style, content })
                }
            }
            other => Some(other),
        }
    }
}

struct TextParser {
    chars: Vec<char>,
    pos: usize,
}

impl TextParser {
    fn new(text: &str) -> Self {
        TextParser {
            chars: text.trim().chars().collect(),
            pos: 0,
        }
    }

    fn peek(&self) -> Option<char> {
        self.chars.get(self.pos).copied()
    }

    fn get(&mut self) -> Option<char> {
        let c = self.peek()?;
        self.pos += 1;
        Some(c)
    }

    fn is_normal(c: char) -> bool {
        c.is_ascii_alphanumeric()
    }

    fn read_word(&mut self) -> String {
        let mut s = String::new();
        while let Some(c) = self.peek() {
            if Self::is_normal(c) {
                s.push(self.get().unwrap());
            } else {
                break;
            }
        }
        s
    }

    fn parse(&mut self, end: Option<char>) -> Result<Txt, ()> {
        let mut list: Vec<Txt> = Vec::new();
        while let Some(c) = self.peek() {
            if Some(c) == end {
                break;
            }
            match c {
                ' ' | '\n' | '\r' | '\t' => {
                    self.get();
                    let last_blank = matches!(list.last(), Some(Txt::Blank) | None);
                    if !last_blank {
                        list.push(Txt::Blank);
                    }
                }
                '~' => {
                    self.get();
                    let content = self.parse_brace()?;
                    list.push(Txt::Decorate {
                        style: DecStyle::Overline,
                        content: Box::new(content),
                    });
                }
                '$' => {
                    self.get();
                    let content = self.parse(Some('$'))?;
                    list.push(Txt::Decorate {
                        style: DecStyle::Math,
                        content: Box::new(content),
                    });
                }
                '_' => {
                    self.get();
                    let sub = self.parse_brace()?;
                    add_index(&mut list, false, sub)?;
                }
                '{' => {
                    self.get();
                    if self.get() != Some('}') {
                        return Err(());
                    }
                }
                '^' => {
                    self.get();
                    let sup = self.parse_brace()?;
                    add_index(&mut list, true, sup)?;
                }
                '\\' => {
                    self.get();
                    match self.peek() {
                        Some('\\') | Some('^') | Some('_') => {
                            list.push(Txt::Char(self.get().unwrap()));
                        }
                        Some(_) => {
                            let cmd = self.read_word();
                            let mapped = match cmd.as_str() {
                                "sum" => Some('∑'),
                                "prod" => Some('∏'),
                                "wedge" => Some('∧'),
                                "vee" => Some('∨'),
                                "neg" => Some('¬'),
                                "oplus" => Some('⊕'),
                                "odot" => Some('⊙'),
                                "pm" => Some('±'),
                                "mp" => Some('∓'),
                                "div" => Some('÷'),
                                "cdot" => Some('·'),
                                "times" => Some('×'),
                                "otimes" => Some('⊗'),
                                _ => None,
                            };
                            if let Some(ch) = mapped {
                                list.push(Txt::Char(ch));
                                if self.peek() == Some(' ') {
                                    self.get();
                                }
                            } else {
                                list.push(Txt::Simple(format!("\\{cmd}")));
                            }
                        }
                        None => return Err(()),
                    }
                }
                _ => {
                    if Self::is_normal(c) {
                        let w = self.read_word();
                        if let Some(t) = Txt::Simple(w).simplify() {
                            list.push(t);
                        }
                    } else {
                        self.get();
                        list.push(Txt::Char(c));
                    }
                }
            }
        }
        if let Some(e) = end {
            if self.get() != Some(e) {
                return Err(());
            }
        } else if self.pos != self.chars.len() {
            return Err(());
        }
        Ok(Txt::Sentence(list)
            .simplify()
            .unwrap_or(Txt::Sentence(Vec::new())))
    }

    fn parse_brace(&mut self) -> Result<Txt, ()> {
        if self.peek() == Some('{') {
            self.get();
            self.parse(Some('}'))
        } else {
            Ok(Txt::Simple(self.read_word()))
        }
    }
}

fn add_index(list: &mut Vec<Txt>, is_super: bool, val: Txt) -> Result<(), ()> {
    let last = list.pop().ok_or(())?;
    let mut idx = match last {
        Txt::Index { var, sub, sup } => Txt::Index { var, sub, sup },
        other => Txt::Index {
            var: Box::new(other),
            sub: None,
            sup: None,
        },
    };
    if let Txt::Index { sub, sup, .. } = &mut idx {
        let slot = if is_super { sup } else { sub };
        *slot = Some(match slot.take() {
            None => Box::new(val),
            Some(existing) => {
                let mut items = match *existing {
                    Txt::Sentence(v) => v,
                    other => vec![other],
                };
                items.push(val);
                Box::new(Txt::Sentence(items))
            }
        });
    }
    list.push(idx);
    Ok(())
}

fn parse_text(text: &str) -> Option<Txt> {
    TextParser::new(text).parse(None).ok()
}

/// ASCII advance widths for Java's logical `Dialog` font at 24px, generated
/// from `Font.getStringBounds` (JDK 27 on Windows). Index 0 is ASCII 32.
const W24_PLAIN: [u8; 95] = [
    7, 8, 9, 13, 13, 21, 16, 5, 8, 8, 9, 14, 7, 8, 7, 7, 13, 13, 13, 13, 13, 13, 13, 13, 13, 13, 7,
    7, 14, 14, 14, 13, 24, 15, 16, 17, 17, 16, 15, 19, 17, 6, 12, 16, 13, 19, 17, 19, 16, 19, 17,
    16, 14, 17, 15, 23, 15, 16, 15, 7, 7, 7, 12, 13, 8, 13, 14, 12, 14, 13, 7, 14, 14, 5, 6, 12, 6,
    20, 14, 13, 14, 14, 8, 12, 7, 14, 11, 17, 11, 12, 12, 8, 6, 8, 14,
];
const W24_ITALIC: [u8; 95] = [
    7, 7, 9, 13, 13, 21, 16, 5, 8, 8, 9, 14, 7, 8, 7, 7, 13, 13, 13, 13, 13, 13, 13, 13, 13, 13, 7,
    7, 14, 14, 14, 13, 24, 16, 16, 17, 17, 16, 15, 19, 17, 6, 12, 16, 13, 20, 17, 19, 16, 19, 17,
    16, 15, 17, 16, 24, 17, 16, 15, 7, 7, 7, 11, 13, 8, 13, 13, 12, 13, 13, 7, 13, 13, 6, 5, 12, 6,
    20, 13, 13, 13, 12, 8, 12, 7, 13, 12, 16, 12, 12, 11, 8, 6, 8, 14,
];

fn char_width(c: char, size: f32, italic: bool) -> i32 {
    let tables = if italic { &W24_ITALIC } else { &W24_PLAIN };
    if c.is_ascii_graphic() || c == ' ' {
        tables[(c as usize) - 32] as i32
    } else if (c as u32) >= 0x2e80 {
        (size * 1.0).round() as i32
    } else {
        (size * 0.6).round() as i32
    }
}

fn string_width(s: &str, size: f32, italic: bool) -> i32 {
    s.chars().map(|c| char_width(c, size, italic)).sum()
}

fn fragment_width(t: &Txt, size: f32, italic: bool) -> i32 {
    match t {
        Txt::Simple(s) => string_width(s, size, italic),
        Txt::Char(c) => string_width(&c.to_string(), size, italic),
        Txt::Blank => 0,
        Txt::Sentence(list) => {
            let mut w = 0;
            for item in list {
                if matches!(item, Txt::Blank) {
                    w += (size / 2.0) as i32;
                } else {
                    w += fragment_width(item, size, italic);
                }
            }
            w
        }
        Txt::Index { var, sub, sup } => {
            let vw = fragment_width(var, size, italic);
            let sw = sub
                .as_ref()
                .map(|s| fragment_width(s, size, italic))
                .unwrap_or(0);
            let pw = sup
                .as_ref()
                .map(|s| fragment_width(s, size, italic))
                .unwrap_or(0);
            match (sub.is_some(), sup.is_some()) {
                (true, true) => vw + sw.max(pw),
                (true, false) => vw + sw,
                (false, true) => vw + pw,
                (false, false) => vw,
            }
        }
        Txt::Decorate { content, .. } => fragment_width(content, size, italic),
    }
}

/// Java `GraphicMinMax.getTextWidth`.
pub fn get_text_width(text: &str, size: f32, italic: bool) -> i32 {
    match parse_text(text) {
        Some(t) => fragment_width(&t, size, italic),
        None => string_width(text, size, italic),
    }
}

fn escape_xml_char(c: char) -> String {
    match c {
        '&' => "&amp;".into(),
        '<' => "&lt;".into(),
        '>' => "&gt;".into(),
        '"' => "&quot;".into(),
        _ => c.to_string(),
    }
}

fn format_svg_text(t: &Txt, math_mode: bool) -> String {
    match t {
        Txt::Simple(s) => s.clone(),
        Txt::Blank => " ".into(),
        Txt::Char(c) => escape_xml_char(*c),
        Txt::Decorate { style, content } => match style {
            DecStyle::Math => {
                if math_mode {
                    format_svg_text(content, true)
                } else {
                    format!(
                        "<tspan style=\"font-style:italic;\">{}</tspan>",
                        format_svg_text(content, true)
                    )
                }
            }
            DecStyle::Overline => format!(
                "<tspan style=\"text-decoration:overline;\">{}</tspan>",
                format_svg_text(content, math_mode)
            ),
            DecStyle::Normal => format_svg_text(content, math_mode),
        },
        Txt::Index { var, sub, sup } => {
            let mut s = format_svg_text(var, true);
            if let Some(sub) = sub {
                s.push_str(&format!(
                    "<tspan style=\"font-size:80%;baseline-shift:sub;\">{}</tspan>",
                    format_svg_text(sub, math_mode)
                ));
            }
            if let Some(sup) = sup {
                s.push_str(&format!(
                    "<tspan style=\"font-size:80%;baseline-shift:super;\">{}</tspan>",
                    format_svg_text(sup, math_mode)
                ));
            }
            s
        }
        Txt::Sentence(list) => list
            .iter()
            .map(|t| format_svg_text(t, math_mode))
            .collect::<String>(),
    }
}

/// Java `TextFormatSVG.format`.
pub fn format_text_for_svg(text: &str, italic: bool) -> String {
    let parsed = parse_text(text);
    let t = match parsed {
        Some(t) => t,
        None => return text.to_string(),
    };
    let t = if italic {
        match &t {
            Txt::Decorate {
                style: DecStyle::Math,
                ..
            } => t,
            _ => Txt::Decorate {
                style: DecStyle::Math,
                content: Box::new(t),
            },
        }
    } else {
        t
    };
    format_svg_text(&t, false)
}

// ---------------------------------------------------------------------------
// Bounding box and SVG writer
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, Default)]
pub struct MinMaxGraphic {
    min: Option<(i32, i32)>,
    max: Option<(i32, i32)>,
}

impl MinMaxGraphic {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn check(&mut self, p: Vec2) {
        let x = java_round_f32(p.x);
        let y = java_round_f32(p.y);
        match (&mut self.min, &mut self.max) {
            (Some(mn), Some(mx)) => {
                mn.0 = mn.0.min(x);
                mn.1 = mn.1.min(y);
                mx.0 = mx.0.max(x);
                mx.1 = mx.1.max(y);
            }
            _ => {
                self.min = Some((x, y));
                self.max = Some((x, y));
            }
        }
    }

    pub fn min_max(&self) -> Option<(Vec2, Vec2)> {
        match (self.min, self.max) {
            (Some(mn), Some(mx)) => Some((
                Vec2::new(mn.0 as f32, mn.1 as f32),
                Vec2::new(mx.0 as f32, mx.1 as f32),
            )),
            _ => None,
        }
    }
}

/// Java `GraphicMinMax.approxTextSize`.
pub fn approx_text_size(
    mm: &mut MinMaxGraphic,
    p1: Vec2,
    p2: Vec2,
    p3: Vec2,
    text: &str,
    orient: Orientation,
    style: &Style,
) {
    if text.is_empty() {
        return;
    }
    let delta = p2.sub(p1).norm();
    let height = Vec2::new(delta.y, -delta.x).mul(style.font_size as f32);
    let text_width = get_text_width(text, style.font_size as f32, style.italic) as f32;
    let width = delta.mul(text_width);
    let mut p = p1;
    if orient.x != 0 {
        p = p.sub(width.mul(orient.x as f32).div(2.0));
    }
    let oy = mirror_y_orientation(orient, p1, p2, p3);
    if oy != 0 {
        p = p.sub(height.mul(oy as f32).div(2.0));
    } else {
        p = p.sub(height.div(4.0));
    }
    for q in [p, p.add(width), p.add(width).add(height), p.add(height)] {
        mm.check(q);
    }
}

impl Graphic for MinMaxGraphic {
    fn draw_line(&mut self, p1: Vec2, p2: Vec2, _style: &Style) {
        self.check(p1);
        self.check(p2);
    }

    fn draw_polygon(&mut self, poly: &Polygon, _style: &Style) {
        let mut points = Vec::new();
        poly.traverse_points(&mut |p| points.push(p));
        for p in points {
            self.check(p);
        }
    }

    fn draw_circle(&mut self, p1: Vec2, p2: Vec2, _style: &Style) {
        self.check(p1);
        self.check(p2);
    }

    fn draw_text(
        &mut self,
        p1: Vec2,
        p2: Vec2,
        p3: Vec2,
        text: &str,
        orientation: Orientation,
        style: &Style,
    ) {
        approx_text_size(self, p1, p2, p3, text, orientation, style);
    }
}

pub struct SvgGraphic {
    out: String,
    started: bool,
}

impl SvgGraphic {
    pub fn new() -> Self {
        SvgGraphic {
            out: String::new(),
            started: false,
        }
    }

    pub fn finish(mut self) -> String {
        if self.started {
            self.out.push_str("</g>\n</svg>");
        }
        self.out
    }

    fn color(style: &Style) -> String {
        style.color.hex()
    }

    fn stroke_width(style: &Style) -> String {
        java_float64(style.thickness as f64)
    }
}

impl Default for SvgGraphic {
    fn default() -> Self {
        Self::new()
    }
}

impl Graphic for SvgGraphic {
    fn set_bounding_box(&mut self, min: Vec2, max: Vec2) {
        self.started = true;
        let width = (max.x - min.x + 4.0) as f64 * 15.0 / 100.0;
        let height = (max.y - min.y + 4.0) as f64 * 15.0 / 100.0;
        let line_corr = 2.0f32;
        self.out
            .push_str("<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"no\"?>\n");
        self.out
            .push_str("<!-- Created with Digital by H.Neemann -->\n");
        self.out.push_str("<!-- created: Digital-RS -->\n");
        self.out.push('\n');
        self.out.push_str("<svg\n");
        self.out
            .push_str("   xmlns:svg=\"http://www.w3.org/2000/svg\"\n");
        self.out
            .push_str("   xmlns=\"http://www.w3.org/2000/svg\"\n");
        self.out
            .push_str(&format!("   width=\"{}mm\"\n", java_float64(width)));
        self.out
            .push_str(&format!("   height=\"{}mm\"\n", java_float64(height)));
        self.out.push_str(&format!(
            "   viewBox=\"{} {} {} {}\">\n",
            (min.x - line_corr) as i64,
            (min.y - line_corr) as i64,
            (max.x - min.x + 4.0) as i64,
            (max.y - min.y + 4.0) as i64
        ));
        self.out.push_str("<g stroke-linecap=\"square\">\n");
    }

    fn draw_line(&mut self, p1: Vec2, p2: Vec2, style: &Style) {
        self.out.push_str(&format!(
            "<line x1=\"{}\" y1=\"{}\" x2=\"{}\" y2=\"{}\" stroke=\"{}\" stroke-linecap=\"square\" stroke-width=\"{}\" />\n",
            java_float(p1.x),
            java_float(p1.y),
            java_float(p2.x),
            java_float(p2.y),
            Self::color(style),
            Self::stroke_width(style)
        ));
    }

    fn draw_polygon(&mut self, poly: &Polygon, style: &Style) {
        self.out
            .push_str(&format!("<path d=\"{}\"", poly.to_path_string()));
        let color = Self::color(style);
        let sw = Self::stroke_width(style);
        if style.filled && poly.closed {
            self.out.push_str(&format!(
                " stroke=\"{color}\" stroke-width=\"{sw}\" fill=\"{color}\" fill-opacity=\"1.0\"/>\n"
            ));
        } else {
            self.out.push_str(&format!(
                " stroke=\"{color}\" stroke-width=\"{sw}\" fill=\"none\"/>\n"
            ));
        }
    }

    fn draw_circle(&mut self, p1: Vec2, p2: Vec2, style: &Style) {
        let c = p1.add(p2).div(2.0);
        let r = (p2.x - p1.x).abs() as f64 / 2.0;
        let color = Self::color(style);
        let sw = Self::stroke_width(style);
        if style.filled {
            self.out.push_str(&format!(
                "<circle cx=\"{}\" cy=\"{}\" r=\"{}\" stroke=\"{color}\" stroke-width=\"{sw}\" fill=\"{color}\" />\n",
                java_float(c.x),
                java_float(c.y),
                java_float64(r)
            ));
        } else {
            self.out.push_str(&format!(
                "<circle cx=\"{}\" cy=\"{}\" r=\"{}\" stroke=\"{color}\" stroke-width=\"{sw}\" fill=\"none\" />\n",
                java_float(c.x),
                java_float(c.y),
                java_float64(r)
            ));
        }
    }

    fn draw_text(
        &mut self,
        p1: Vec2,
        p2: Vec2,
        p3: Vec2,
        text: &str,
        mut orientation: Orientation,
        style: &Style,
    ) {
        if text.is_empty() {
            return;
        }
        let formatted = format_text_for_svg(text, style.italic);
        let mut rotate_text = false;
        if p1.y == p2.y {
            if p1.x > p2.x {
                orientation = orientation.rot(2);
            }
        } else {
            if p1.y < p2.y {
                orientation = orientation.rot(2);
            } else {
                orientation = orientation.rot(0);
            }
            rotate_text = true;
        }
        let mut p = p1;
        let oy = mirror_y_orientation(orientation, p1, p2, p3);
        let fs = style.font_size as f32;
        match oy {
            1 => p = p.add_xy(0.0, fs / 2.0 - fs / 8.0),
            2 => p = p.add_xy(0.0, fs * 3.0 / 4.0),
            _ => {}
        }
        let anchor = match orientation.x {
            1 => "middle",
            2 => "end",
            _ => "start",
        };
        let color = Self::color(style);
        if rotate_text {
            self.out.push_str(&format!(
                "<text text-anchor=\"{anchor}\" x=\"{}\" y=\"{}\" fill=\"{color}\" style=\"font-size:{}px\" transform=\"rotate(-90,{},{})\" >{formatted}</text>\n",
                java_float(p.x),
                java_float(p.y),
                style.font_size,
                java_float(p1.x),
                java_float(p1.y)
            ));
        } else {
            self.out.push_str(&format!(
                "<text text-anchor=\"{anchor}\" x=\"{}\" y=\"{}\" fill=\"{color}\" style=\"font-size:{}px\">{formatted}</text>\n",
                java_float(p.x),
                java_float(p.y),
                style.font_size
            ));
        }
    }
}

/// Exports an FSM diagram to SVG using the same layout as `FSMFrame`'s export.
pub fn fsm_to_svg(fsm: &Fsm) -> String {
    let mut mm = MinMaxGraphic::new();
    fsm.draw_to(&mut mm);
    let (min, max) = mm
        .min_max()
        .unwrap_or((Vec2::new(0.0, 0.0), Vec2::new(0.0, 0.0)));
    let mut svg = SvgGraphic::new();
    svg.set_bounding_box(min, max);
    fsm.draw_to(&mut svg);
    svg.finish()
}
