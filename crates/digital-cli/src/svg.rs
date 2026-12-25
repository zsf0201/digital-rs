//! SVG export mirroring Digital v0.31 `CLI svg` / `GraphicSVG` / `Export`.
//!
//! The drawing model follows the Java pipeline: shapes are drawn in local
//! coordinates, transformed by the element position/rotation/mirror, measured
//! with `GraphicMinMax`, wire/element lines are merged by a port of
//! `GraphicLineCollector`, and the result is serialized like `GraphicSVG`.

use crate::svg_metrics::*;
use digital_components::pins::{self, PinDir};
use digital_core::attrs::AttrValue;
use digital_formats::{CircuitData, DigElement, Library};

const SIZE: i64 = 20;
const SIZE2: i64 = 10;
const MAXLINETHICK: f64 = 4.0;

#[derive(Clone, Copy, Debug, Default)]
pub struct SvgOptions {
    pub ieee: bool,
    pub latex: bool,
    pub pins_in_math_mode: bool,
    pub hide_test: bool,
    pub no_shape_filling: bool,
    pub small_io: bool,
    pub no_pin_marker: bool,
    pub thinner_lines: bool,
    pub high_contrast: bool,
    pub monochrome: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Default)]
struct Pt {
    x: f64,
    y: f64,
}

impl Pt {
    fn new(x: f64, y: f64) -> Self {
        Pt { x, y }
    }
    fn add(self, o: Pt) -> Pt {
        Pt::new(self.x + o.x, self.y + o.y)
    }
    fn sub(self, o: Pt) -> Pt {
        Pt::new(self.x - o.x, self.y - o.y)
    }
    fn mul(self, f: f64) -> Pt {
        Pt::new(self.x * f, self.y * f)
    }
    fn div(self, f: f64) -> Pt {
        Pt::new(self.x / f, self.y / f)
    }
    fn dot(self, o: Pt) -> f64 {
        self.x * o.x + self.y * o.y
    }
    fn orthogonal(self) -> Pt {
        Pt::new(self.y, -self.x)
    }
    fn norm(self) -> Pt {
        let l = (self.x * self.x + self.y * self.y).sqrt();
        Pt::new(self.x / l, self.y / l)
    }
    fn round_i(self) -> (i64, i64) {
        (self.x.round() as i64, self.y.round() as i64)
    }
    fn eq_pt(self, o: Pt) -> bool {
        self.x == o.x && self.y == o.y
    }
}

type MinMax = Option<((i64, i64), (i64, i64))>;
type LabeledPin = (String, Pt);
type LocalPins = (Vec<LabeledPin>, Vec<LabeledPin>, i64);

#[derive(Clone, Copy, Debug)]
struct Xf {
    origin: Pt,
    rot: i64,
    mirror: bool,
}

impl Xf {
    fn apply(&self, p: Pt) -> Pt {
        let (mut x, mut y) = (p.x, p.y);
        if self.mirror {
            y = -y;
        }
        let (rx, ry) = match self.rot.rem_euclid(4) {
            0 => (x, y),
            1 => (y, -x),
            2 => (-x, -y),
            _ => (-y, x),
        };
        x = rx + self.origin.x;
        y = ry + self.origin.y;
        Pt::new(x, y)
    }
    /// Java transforms `VectorFloat` polygon points with single precision
    /// (`TransformTranslate`/`TransformRotate`/`TransformMatrix` on floats).
    fn apply_f32(&self, p: Pt) -> Pt {
        let (x, mut y) = (p.x as f32, p.y as f32);
        if self.mirror {
            y = -y;
        }
        let (ox, oy) = (self.origin.x as f32, self.origin.y as f32);
        let (rx, ry) = match self.rot.rem_euclid(4) {
            0 => (x + ox, y + oy),
            1 => (y + ox, -x + oy),
            2 => (-x + ox, -y + oy),
            _ => (-y + ox, x + oy),
        };
        Pt::new(rx as f64, ry as f64)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Role {
    Main,
    Wire,
    WireOut,
    Pins,
    Testcase,
    Disabled,
}

#[derive(Clone, Copy, Debug)]
struct Style {
    thickness: f32,
    filled: bool,
    role: Role,
    dash: Option<[f32; 2]>,
    font_size: f32,
    italic: bool,
    inout: bool,
    matters: bool,
    custom: Option<(u8, u8, u8, u8)>,
}

impl Style {
    fn normal() -> Self {
        Style {
            thickness: 4.0,
            filled: false,
            role: Role::Main,
            dash: None,
            font_size: 24.0,
            italic: false,
            inout: false,
            matters: false,
            custom: None,
        }
    }
    fn fill_custom(c: (u8, u8, u8, u8)) -> Self {
        Style {
            thickness: 0.0,
            filled: true,
            custom: Some(c),
            ..Self::normal()
        }
    }
    fn inout() -> Self {
        Style {
            italic: true,
            inout: true,
            ..Self::normal()
        }
    }
    fn thin() -> Self {
        Style {
            thickness: 2.0,
            ..Self::normal()
        }
    }
    fn thin_filled() -> Self {
        Style {
            thickness: 2.0,
            filled: true,
            ..Self::normal()
        }
    }
    fn thick() -> Self {
        Style {
            thickness: 6.0,
            ..Self::normal()
        }
    }
    fn dash() -> Self {
        Style {
            thickness: 1.0,
            dash: Some([4.0, 4.0]),
            ..Self::normal()
        }
    }
    fn wire() -> Self {
        Style {
            thickness: 4.0,
            filled: true,
            role: Role::Wire,
            ..Self::normal()
        }
    }
    fn wire_out() -> Self {
        Style {
            role: Role::WireOut,
            ..Self::wire()
        }
    }
    fn filled() -> Self {
        Style {
            filled: true,
            ..Self::normal()
        }
    }
    fn teststyle() -> Self {
        Style {
            thickness: 0.0,
            filled: true,
            role: Role::Testcase,
            ..Self::normal()
        }
    }
    fn disabled() -> Self {
        Style {
            role: Role::Disabled,
            ..Self::normal()
        }
    }
    fn shape_pin() -> Self {
        Style {
            thickness: 2.0,
            role: Role::Pins,
            font_size: 18.0,
            ..Self::normal()
        }
    }
    fn shape_splitter() -> Self {
        Style {
            font_size: 12.0,
            ..Self::shape_pin()
        }
    }
    fn derive_font(&self, font_size: f32, matters: bool) -> Self {
        Style {
            font_size,
            matters,
            ..*self
        }
    }
    fn color(&self, opts: &SvgOptions) -> (u8, u8, u8, u8) {
        if let Some((r, g, b, a)) = self.custom {
            return if opts.monochrome {
                let c = ((r as u16 + g as u16 + b as u16) / 3) as u8;
                (c, c, c, a)
            } else {
                (r, g, b, a)
            };
        }
        let role =
            if opts.high_contrast && matches!(self.role, Role::Wire | Role::WireOut | Role::Pins) {
                Role::Main
            } else {
                self.role
            };
        let (r, g, b, a) = match role {
            Role::Main => (0, 0, 0, 255),
            Role::Wire => (0, 0, 255, 255),
            Role::WireOut => (250, 165, 0, 255),
            Role::Pins => (128, 128, 128, 255),
            Role::Testcase => (180, 255, 180, 200),
            Role::Disabled => (192, 192, 192, 255),
        };
        if opts.monochrome {
            let c = ((r as u16 + g as u16 + b as u16) / 3) as u8;
            (c, c, c, a)
        } else {
            (r, g, b, a)
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Orient {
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

impl Orient {
    fn xy(self) -> (i32, i32) {
        match self {
            Orient::LeftBottom => (0, 0),
            Orient::CenterBottom => (1, 0),
            Orient::RightBottom => (2, 0),
            Orient::RightCenter => (2, 1),
            Orient::RightTop => (2, 2),
            Orient::CenterTop => (1, 2),
            Orient::LeftTop => (0, 2),
            Orient::LeftCenter => (0, 1),
            Orient::CenterCenter => (1, 1),
        }
    }
    fn rot(self, n: i32) -> Orient {
        const ALL: [Orient; 9] = [
            Orient::LeftBottom,
            Orient::CenterBottom,
            Orient::RightBottom,
            Orient::RightCenter,
            Orient::RightTop,
            Orient::CenterTop,
            Orient::LeftTop,
            Orient::LeftCenter,
            Orient::CenterCenter,
        ];
        if self == Orient::CenterCenter {
            return self;
        }
        let idx = ALL.iter().position(|o| *o == self).unwrap() as i32;
        let p = (idx + n * 2).rem_euclid(8);
        ALL[p as usize]
    }
}

#[derive(Clone, Debug)]
enum PathEl {
    Move(Pt),
    Line(Pt),
    Curve(Pt, Pt, Pt),
    Quad(Pt, Pt),
}

#[derive(Clone, Debug)]
struct Poly {
    els: Vec<PathEl>,
    closed: bool,
    even_odd: bool,
}

impl Poly {
    fn new(closed: bool) -> Self {
        Poly {
            els: Vec::new(),
            closed,
            even_odd: false,
        }
    }
    fn add(&mut self, x: f64, y: f64) -> &mut Self {
        let p = Pt::new(x, y);
        if self.els.is_empty() {
            self.els.push(PathEl::Move(p));
        } else {
            self.els.push(PathEl::Line(p));
        }
        self
    }
    fn add_pt(&mut self, p: Pt) -> &mut Self {
        if self.els.is_empty() {
            self.els.push(PathEl::Move(p));
        } else {
            self.els.push(PathEl::Line(p));
        }
        self
    }
    fn curve(&mut self, c1: Pt, c2: Pt, p: Pt) -> &mut Self {
        self.els.push(PathEl::Curve(c1, c2, p));
        self
    }
    fn first(&self) -> Pt {
        match &self.els[0] {
            PathEl::Move(p) | PathEl::Line(p) => *p,
            PathEl::Curve(_, _, p) | PathEl::Quad(_, p) => *p,
        }
    }
    fn last(&self) -> Pt {
        match self.els.last().unwrap() {
            PathEl::Move(p) | PathEl::Line(p) => *p,
            PathEl::Curve(_, _, p) | PathEl::Quad(_, p) => *p,
        }
    }
    fn add_line(&mut self, p1: Pt, p2: Pt) -> bool {
        self.check_line(p1, p2) || self.check_line(p2, p1)
    }
    fn check_line(&mut self, p1: Pt, p2: Pt) -> bool {
        if self.closed {
            return false;
        }
        if p1.eq_pt(self.first()) {
            if p2.eq_pt(self.last()) {
                self.closed = true;
            } else {
                // Java Polygon.removeInitialMoveTo: turn the leading MoveTo into
                // a LineTo, then prepend the new start point.
                let first = self.first();
                self.els[0] = PathEl::Line(first);
                self.els.insert(0, PathEl::Move(p2));
            }
            true
        } else if p1.eq_pt(self.last()) {
            if p2.eq_pt(self.first()) {
                self.closed = true;
            } else {
                self.els.push(PathEl::Line(p2));
            }
            true
        } else {
            false
        }
    }
    fn append(&mut self, p2: &Poly) {
        if p2.last().eq_pt(self.first()) {
            for el in &p2.els[1..p2.els.len() - 1] {
                if let PathEl::Line(p) | PathEl::Move(p) = el {
                    self.els.push(PathEl::Line(*p));
                }
            }
            self.closed = true;
        } else {
            for el in &p2.els[1..] {
                if let PathEl::Line(p) | PathEl::Move(p) = el {
                    self.els.push(PathEl::Line(*p));
                }
            }
        }
    }
    fn reverse(&self) -> Poly {
        let mut p = Poly::new(self.closed);
        for el in self.els.iter().rev() {
            let pt = match el {
                PathEl::Move(p) | PathEl::Line(p) => *p,
                PathEl::Curve(_, _, p) | PathEl::Quad(_, p) => *p,
            };
            if p.els.is_empty() {
                p.els.push(PathEl::Move(pt));
            } else {
                p.els.push(PathEl::Line(pt));
            }
        }
        p.even_odd = self.even_odd;
        p
    }
    fn transform(&self, xf: &Xf) -> Poly {
        let mut p = Poly::new(self.closed);
        p.even_odd = self.even_odd;
        for el in &self.els {
            match el {
                PathEl::Move(pt) => p.els.push(PathEl::Move(xf.apply_f32(*pt))),
                PathEl::Line(pt) => p.els.push(PathEl::Line(xf.apply_f32(*pt))),
                PathEl::Curve(a, b, c) => p.els.push(PathEl::Curve(
                    xf.apply_f32(*a),
                    xf.apply_f32(*b),
                    xf.apply_f32(*c),
                )),
                PathEl::Quad(a, b) => p.els.push(PathEl::Quad(xf.apply_f32(*a), xf.apply_f32(*b))),
            }
        }
        p
    }
    fn to_path_string(&self) -> String {
        let mut s = String::new();
        for el in &self.els {
            if !s.is_empty() {
                s.push(' ');
            }
            match el {
                PathEl::Move(p) => s.push_str(&format!("M {}", path_str(*p))),
                PathEl::Line(p) => s.push_str(&format!("L {}", path_str(*p))),
                PathEl::Curve(a, b, c) => s.push_str(&format!(
                    "C {} {} {}",
                    path_str(*a),
                    path_str(*b),
                    path_str(*c)
                )),
                PathEl::Quad(a, b) => s.push_str(&format!("Q {} {}", path_str(*a), path_str(*b))),
            }
        }
        if self.closed {
            s.push_str(" Z");
        }
        s
    }
    fn traverse<F: FnMut(Pt)>(&self, f: &mut F) {
        let mut start: Option<Pt> = None;
        for el in &self.els {
            match el {
                PathEl::Move(p) | PathEl::Line(p) => {
                    f(*p);
                    start = Some(*p);
                }
                PathEl::Curve(c1, c2, p) => {
                    let s = start.unwrap_or(*p);
                    for t in [0.25f64, 0.5, 0.75] {
                        let omt = 1.0 - t;
                        let q = s
                            .mul(omt * omt * omt)
                            .add(c1.mul(3.0 * t * omt * omt))
                            .add(c2.mul(3.0 * t * t * omt))
                            .add(p.mul(t * t * t));
                        f(q);
                    }
                    f(*p);
                    start = Some(*p);
                }
                PathEl::Quad(c, p) => {
                    let s = start.unwrap_or(*p);
                    let t = 0.5;
                    let omt = 1.0 - t;
                    let q = s.mul(omt * omt).add(c.mul(2.0 * t * omt)).add(p.mul(t * t));
                    f(q);
                    f(*p);
                    start = Some(*p);
                }
            }
        }
    }
}

#[derive(Clone, Debug)]
enum Prim {
    Line {
        p1: Pt,
        p2: Pt,
        style: Style,
    },
    Poly {
        poly: Poly,
        style: Style,
    },
    Circle {
        p1: Pt,
        p2: Pt,
        style: Style,
    },
    Text {
        p1: Pt,
        p2: Pt,
        p3: Pt,
        text: String,
        orient: Orient,
        style: Style,
    },
}

// ---------------------------------------------------------------------------
// Text parser / measurement / SVG formatting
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
                    Some(list.into_iter().next().unwrap())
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
            .unwrap_or(Txt::Sentence(vec![])))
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

fn char_width(c: char, size: f32, italic: bool) -> i32 {
    let tables = metrics_tables(size, italic);
    if c.is_ascii_graphic() || c == ' ' {
        tables[(c as usize) - 32] as i32
    } else if let Some(w) = unicode_char_width(c, size, italic) {
        w
    } else if (c as u32) >= 0x2e80 {
        (size * 1.0).round() as i32
    } else {
        (size * 0.6).round() as i32
    }
}

fn metrics_tables(size: f32, italic: bool) -> &'static [u8; 95] {
    let s24 = 24.0f32;
    let s17 = s24 / 1.4;
    let s20 = 20.0f32;
    let s14 = s20 / 1.4;
    let s18 = 18.0f32;
    let s13 = s18 / 1.4;
    let s12 = 12.0f32;
    let s9 = s12 / 1.4;
    let s12b = s24 / 1.4 / 1.4;
    let near = |a: f32, b: f32| (a - b).abs() < 0.02;
    if near(size, s24) {
        if italic { &W24_ITALIC } else { &W24_PLAIN }
    } else if near(size, s17) {
        if italic { &W17_ITALIC } else { &W17_PLAIN }
    } else if near(size, s20) {
        if italic { &W20_ITALIC } else { &W20_PLAIN }
    } else if near(size, s14) {
        if italic { &W14_ITALIC } else { &W14_PLAIN }
    } else if near(size, s18) {
        if italic { &W18_ITALIC } else { &W18_PLAIN }
    } else if near(size, s13) {
        if italic { &W13_ITALIC } else { &W13_PLAIN }
    } else if near(size, s12) {
        if italic { &W12_ITALIC } else { &W12_PLAIN }
    } else if near(size, s9) {
        if italic { &W9_ITALIC } else { &W9_PLAIN }
    } else if near(size, s12b) {
        if italic { &W12B_ITALIC } else { &W12B_PLAIN }
    } else {
        if italic { &W24_ITALIC } else { &W24_PLAIN }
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
            // GraphicMinMax's FontSizer measures every fragment with the base
            // style font, so sub/superscripts use the base size here.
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
        Txt::Decorate { style, content } => {
            let _ = style;
            fragment_width(content, size, italic)
        }
    }
}

fn get_text_width(text: &str, style: &Style) -> i32 {
    match parse_text(text) {
        Some(t) => fragment_width(&t, style.font_size, style.italic),
        None => string_width(text, style.font_size, style.italic),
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

fn format_text_for_svg(text: &str, style: &Style) -> String {
    let parsed = parse_text(text);
    let t = match parsed {
        Some(t) => t,
        None => return escape_xml_text(text),
    };
    let t = if style.italic {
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

fn escape_xml_text(text: &str) -> String {
    text.chars().map(escape_xml_char).collect()
}

fn format_latex_text(t: &Txt, math_mode: bool) -> String {
    match t {
        Txt::Simple(s) => s.clone(),
        Txt::Blank => " ".into(),
        Txt::Char(c) => match *c {
            '\u{00AC}' => {
                if math_mode {
                    "\\neg{}".into()
                } else {
                    "$\\neg{}$".into()
                }
            }
            '\u{2265}' => {
                if math_mode {
                    "\\geq\\!\\!{}".into()
                } else {
                    "$\\geq\\!\\!{}$".into()
                }
            }
            '<' => {
                if math_mode {
                    "<".into()
                } else {
                    "\\textless{}".into()
                }
            }
            '>' => {
                if math_mode {
                    ">".into()
                } else {
                    "\\textgreater{}".into()
                }
            }
            '&' => {
                if math_mode {
                    "\\ &\\ ".into()
                } else {
                    "\\&".into()
                }
            }
            '|' => {
                if math_mode {
                    "\\ |\\ ".into()
                } else {
                    "|".into()
                }
            }
            '_' => "\\_".into(),
            '\\' => "\\\\".into(),
            '∑' => {
                if math_mode {
                    "\\sum ".into()
                } else {
                    "$\\sum$".into()
                }
            }
            '∏' => {
                if math_mode {
                    "\\prod ".into()
                } else {
                    "$\\prod$".into()
                }
            }
            '∧' => {
                if math_mode {
                    "\\wedge ".into()
                } else {
                    "$\\wedge$".into()
                }
            }
            '∨' => {
                if math_mode {
                    "\\vee ".into()
                } else {
                    "$\\vee$".into()
                }
            }
            other => other.to_string(),
        },
        Txt::Decorate { style, content } => match style {
            DecStyle::Math => {
                if math_mode {
                    format_latex_text(content, true)
                } else {
                    format!("${}$", format_latex_text(content, true))
                }
            }
            DecStyle::Overline => {
                if math_mode {
                    format!("\\overline{{{}}}", format_latex_text(content, true))
                } else if matches!(**content, Txt::Index { .. }) {
                    format!("$\\overline{{{}}}$", format_latex_text(content, true))
                } else {
                    format!(
                        "$\\overline{{\\mbox{{{}}}}}$",
                        format_latex_text(content, true)
                    )
                }
            }
            DecStyle::Normal => format_latex_text(content, math_mode),
        },
        Txt::Index { var, sub, sup } => {
            let mut s = format_latex_text(var, true);
            if let Some(sup) = sup {
                s.push('^');
                s.push_str(&latex_brace(&format_latex_text(sup, true)));
            }
            if let Some(sub) = sub {
                s.push('_');
                s.push_str(&latex_brace(&format_latex_text(sub, true)));
            }
            if math_mode { s } else { format!("${s}$") }
        }
        Txt::Sentence(list) => list
            .iter()
            .map(|t| format_latex_text(t, math_mode))
            .collect::<String>(),
    }
}

fn latex_brace(s: &str) -> String {
    if s.chars().count() == 1 {
        s.to_string()
    } else {
        format!("{{{s}}}")
    }
}

fn latex_font_size_name(font_size: f32) -> &'static str {
    const SIZES: [(&str, i32); 10] = [
        ("tiny", 35),
        ("scriptsize", 46),
        ("footnotesize", 52),
        ("small", 58),
        ("normalsize", 63),
        ("large", 69),
        ("Large", 83),
        ("LARGE", 100),
        ("huge", 120),
        ("Huge", 143),
    ];
    let fs = font_size as i32;
    let mut best = "normalsize";
    let mut diff = i32::MAX;
    for (name, raw) in SIZES {
        let size = (raw * 24) / 63;
        let d = (fs - size).abs();
        if d < diff {
            diff = d;
            best = name;
        }
    }
    best
}

fn format_text_for_latex(text: &str, style: &Style, opts: &SvgOptions) -> String {
    let parsed = parse_text(text);
    let mut out = match parsed {
        Some(t) => {
            let mut decorate = style.italic;
            let is_shape_pin = style.role == Role::Pins
                && style.font_size == 18.0
                && style.thickness == 2.0
                && !style.italic
                && style.custom.is_none();
            if style.inout && !opts.pins_in_math_mode {
                decorate = false;
            } else if is_shape_pin && opts.pins_in_math_mode {
                decorate = true;
            }
            let t = if decorate {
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
            format_latex_text(&t, false)
        }
        None => text.to_string(),
    };
    if (style.font_size - 24.0).abs() > f32::EPSILON {
        let name = latex_font_size_name(style.font_size);
        if name != "normalsize" {
            out = format!("{{\\{name} {out}}}");
        }
    }
    escape_xml_text(&out)
}

// ---------------------------------------------------------------------------
// Drawing builder
// ---------------------------------------------------------------------------

struct GroupDraw {
    prims: Vec<Prim>,
    xf: Xf,
}

impl GroupDraw {
    fn new(xf: Xf) -> Self {
        GroupDraw {
            prims: Vec::new(),
            xf,
        }
    }
    fn line(&mut self, x1: f64, y1: f64, x2: f64, y2: f64, style: Style) {
        self.prims.push(Prim::Line {
            p1: self.xf.apply(Pt::new(x1, y1)),
            p2: self.xf.apply(Pt::new(x2, y2)),
            style,
        });
    }
    fn poly(&mut self, p: Poly, style: Style) {
        self.prims.push(Prim::Poly {
            poly: p.transform(&self.xf),
            style,
        });
    }
    fn circle(&mut self, p1: Pt, p2: Pt, style: Style) {
        self.prims.push(Prim::Circle {
            p1: self.xf.apply(p1),
            p2: self.xf.apply(p2),
            style,
        });
    }
    fn text(&mut self, pos: (f64, f64), text: &str, orient: Orient, style: Style) {
        let p1 = Pt::new(pos.0, pos.1);
        let p2 = p1.add(Pt::new(1.0, 0.0));
        let p3 = p1.add(Pt::new(0.0, -1.0));
        self.prims.push(Prim::Text {
            p1: self.xf.apply(p1),
            p2: self.xf.apply(p2),
            p3: self.xf.apply(p3),
            text: text.to_string(),
            orient,
            style,
        });
    }
    fn text_dir(&mut self, p1: Pt, p2: Pt, text: &str, orient: Orient, style: Style) {
        let p3 = p1.add(p2.sub(p1).orthogonal());
        self.prims.push(Prim::Text {
            p1: self.xf.apply(p1),
            p2: self.xf.apply(p2),
            p3: self.xf.apply(p3),
            text: text.to_string(),
            orient,
            style,
        });
    }
}

struct CircuitDraw {
    groups: Vec<Vec<Prim>>,
}

fn approx_text_minmax(
    minmax: &mut MinMax,
    p1: Pt,
    p2: Pt,
    p3: Pt,
    text: &str,
    orient: Orient,
    style: &Style,
) {
    if text.is_empty() {
        return;
    }
    let delta = p2.sub(p1).norm();
    let height = Pt::new(delta.y, -delta.x).mul(style.font_size as f64);
    let text_width = get_text_width(text, style) as f64;
    let width = delta.mul(text_width);
    // Java's approxTextSize combines Vector (int) with VectorFloat offsets via
    // Vector.add/sub, which round each offset with Math.round.
    let r = |p: Pt| Pt::new((p.x + 0.5).floor(), (p.y + 0.5).floor());
    let (ox, _oy) = orient.xy();
    let mut p = p1;
    if ox != 0 {
        p = p.sub(r(width.mul(ox as f64).div(2.0)));
    }
    let oy = mirror_y_orientation(orient, p1, p2, p3);
    if oy != 0 {
        p = p.sub(r(height.mul(oy as f64).div(2.0)));
    } else {
        p = p.sub(r(height.div(4.0)));
    }
    let w = r(width);
    let h = r(height);
    for q in [p, p.add(w), p.add(w).add(h), p.add(h)] {
        check_mm(minmax, q);
    }
}

fn mirror_y_orientation(orient: Orient, p1: Pt, p2: Pt, p3: Pt) -> i32 {
    let (_, mut oy) = orient.xy();
    let d0 = p2.sub(p1).orthogonal();
    let d1 = p3.sub(p1);
    if d0.dot(d1) < 0.0 {
        oy = 2 - oy;
    }
    oy
}

fn check_mm(mm: &mut MinMax, p: Pt) {
    let (x, y) = p.round_i();
    match mm {
        None => *mm = Some(((x, y), (x, y))),
        Some((mn, mx)) => {
            mn.0 = mn.0.min(x);
            mn.1 = mn.1.min(y);
            mx.0 = mx.0.max(x);
            mx.1 = mx.1.max(y);
        }
    }
}

fn compute_minmax(groups: &[Vec<Prim>]) -> MinMax {
    let mut mm: MinMax = None;
    for group in groups {
        for prim in group {
            match prim {
                Prim::Line { p1, p2, .. } => {
                    check_mm(&mut mm, *p1);
                    check_mm(&mut mm, *p2);
                }
                Prim::Poly { poly, .. } => {
                    let mut f = |p: Pt| check_mm(&mut mm, p);
                    poly.traverse(&mut f);
                }
                Prim::Circle { p1, p2, .. } => {
                    check_mm(&mut mm, *p1);
                    check_mm(&mut mm, *p2);
                }
                Prim::Text {
                    p1,
                    p2,
                    p3,
                    text,
                    orient,
                    style,
                } => {
                    approx_text_minmax(&mut mm, *p1, *p2, *p3, text, *orient, style);
                }
            }
        }
    }
    mm
}

// ---------------------------------------------------------------------------
// Line merging (GraphicLineCollector)
// ---------------------------------------------------------------------------

struct PolygonSet {
    style: Style,
    polys: Vec<Poly>,
}

impl PolygonSet {
    fn add(&mut self, p1: Pt, p2: Pt) {
        for i in 0..self.polys.len() {
            if self.polys[i].add_line(p1, p2) {
                self.try_merge(i);
                return;
            }
        }
        let mut p = Poly::new(false);
        p.add_pt(p1);
        p.add_pt(p2);
        self.polys.push(p);
    }
    fn try_merge(&mut self, idx: usize) {
        let mut j = 0;
        while j < self.polys.len() {
            if j == idx || self.polys[idx].closed || self.polys[j].closed {
                j += 1;
                continue;
            }
            if self.polys[idx].last().eq_pt(self.polys[j].first()) {
                let other = self.polys.remove(j);
                let target = if j < idx { idx - 1 } else { idx };
                self.polys[target].append(&other);
                return;
            } else if self.polys[j].last().eq_pt(self.polys[idx].first()) {
                // Java: p2.append(p1); polyList.remove(p1) — p2 keeps its slot.
                let p1 = self.polys.remove(idx);
                let target = if j > idx { j - 1 } else { j };
                self.polys[target].append(&p1);
                return;
            } else if self.polys[idx].last().eq_pt(self.polys[j].last()) {
                let other = self.polys.remove(j).reverse();
                let target = if j < idx { idx - 1 } else { idx };
                self.polys[target].append(&other);
                return;
            } else if self.polys[idx].first().eq_pt(self.polys[j].first()) {
                let p1 = self.polys.remove(idx);
                let jj = if j > idx { j - 1 } else { j };
                let p2 = self.polys.remove(jj);
                let mut merged = p1.reverse();
                merged.append(&p2);
                self.polys.push(merged);
                return;
            }
            j += 1;
        }
    }
}

fn collect_lines(groups: &[Vec<Prim>]) -> Vec<(Poly, Style)> {
    let mut sets: Vec<PolygonSet> = Vec::new();
    for group in groups {
        for prim in group {
            if let Prim::Line { p1, p2, style } = prim {
                if let Some(set) = sets.iter_mut().find(|s| s.style_eq(style)) {
                    set.add(*p1, *p2);
                } else {
                    let mut set = PolygonSet {
                        style: *style,
                        polys: Vec::new(),
                    };
                    set.add(*p1, *p2);
                    sets.push(set);
                }
            }
        }
    }
    let mut out = Vec::new();
    for set in sets {
        for p in set.polys {
            out.push((p, set.style));
        }
    }
    out
}

impl PolygonSet {
    fn style_eq(&self, s: &Style) -> bool {
        self.style.role == s.role
            && self.style.thickness == s.thickness
            && self.style.filled == s.filled
            && self.style.dash == s.dash
            && self.style.font_size == s.font_size
            && self.style.italic == s.italic
            && self.style.matters == s.matters
            && self.style.custom == s.custom
    }
}

// ---------------------------------------------------------------------------
// Shape drawing
// ---------------------------------------------------------------------------

fn short_name(name: &str) -> &str {
    match name {
        "LookUpTable" => "LUT",
        "ScopeTrigger" => "Scope",
        "PriorityEncoder" => "Priority",
        "RS_FF_AS" => "RS",
        "RS_FF" => "RS",
        "JK_FF" => "JK",
        "D_FF" => "D",
        "T_FF" => "T",
        "JK_FF_AS" => "JK-AS",
        "D_FF_AS" => "D-AS",
        "Monoflop" => "Mono",
        "Register" => "Reg",
        "ROMDualPort" => "ROM",
        "RAMDualPort" => "RAM",
        "BlockRAMDualPort" => "RAM",
        "EEPROMDualPort" => "EEPROM",
        "RAMSinglePort" => "RAM",
        "RAMSinglePortSel" => "RAM",
        "GraphicCard" => "Gr-RAM",
        "RAMDualAccess" => "RAM",
        "RegisterFile" => "Register",
        "Counter" => "Counter",
        "CounterPreset" => "Counter",
        "Comparator" => "",
        "Add" => "Add",
        "Sub" => "Sub",
        "Mul" => "Mul",
        "Div" => "Div",
        "BarrelShifter" => "Shift",
        "Neg" => "Neg",
        "BitExtender" => "SignEx",
        "BitCount" => "Bit count",
        other => other,
    }
}

fn color_attr(a: &digital_core::attrs::Attrs, key: &str) -> Option<(u8, u8, u8, u8)> {
    let v = a.get(key)?;
    let kids = v.children();
    if kids.len() >= 3 {
        let ch = |i: usize, d: u8| -> u8 {
            kids.get(i)
                .and_then(|c| c.as_text().trim().parse::<i32>().ok())
                .map(|x| x.clamp(0, 255) as u8)
                .unwrap_or(d)
        };
        return Some((ch(0, 0), ch(1, 0), ch(2, 0), ch(3, 255)));
    }
    None
}

fn attr_label(a: &digital_core::attrs::Attrs) -> String {
    let l = a.label();
    if l == "-" { String::new() } else { l }
}

fn is_clock_pin(el: &DigElement, pin_name: &str) -> bool {
    let name = el.element_name.as_str();
    match pin_name {
        "C" => matches!(
            name,
            "PRNG"
                | "D_FF"
                | "D_FF_AS"
                | "JK_FF"
                | "JK_FF_AS"
                | "RS_FF"
                | "T_FF"
                | "Monoflop"
                | "MIDI"
                | "Telnet"
                | "BlockRAMDualPort"
                | "Counter"
                | "CounterPreset"
                | "EEPROMDualPort"
                | "RAMDualAccess"
                | "RAMDualPort"
                | "RAMSinglePort"
                | "Register"
                | "RegisterFile"
                | "GraphicCard"
                | "VGA"
                | "Keyboard"
                | "Terminal"
        ),
        "WE" => name == "EEPROM",
        "T" => name == "ScopeTrigger",
        _ => false,
    }
}

fn split_pins(el: &DigElement) -> (Vec<String>, Vec<String>) {
    let mut inputs = Vec::new();
    let mut outputs = Vec::new();
    if let Ok(pins) = pins::element_pins(el) {
        for p in pins {
            match p.dir {
                PinDir::Input => inputs.push(p.name),
                PinDir::Output => outputs.push(p.name),
                PinDir::Both => outputs.push(p.name),
            }
        }
    }
    (inputs, outputs)
}

fn generic_local_pins(
    inputs: &[String],
    outputs: &[String],
    invert: bool,
    wide: bool,
    inverter_config: &[String],
    show_labels: bool,
    explicit_width: i64,
) -> LocalPins {
    let mut width = if show_labels {
        explicit_width
    } else if inputs.len() == 1 && outputs.len() == 1 {
        1
    } else {
        3
    };
    if wide && !show_labels {
        width += 1;
    }
    let symmetric = outputs.len() == 1;
    let offs = if symmetric {
        (inputs.len() as i64 / 2) * SIZE
    } else {
        0
    };
    let mut in_pins = Vec::new();
    for (i, name) in inputs.iter().enumerate() {
        let mut correct = 0i64;
        if symmetric && inputs.len().is_multiple_of(2) && i >= inputs.len() / 2 {
            correct = SIZE;
        }
        let dx = if inverter_config.iter().any(|n| n == name) {
            -SIZE
        } else {
            0
        };
        in_pins.push((
            name.clone(),
            Pt::new(dx as f64, (i as i64 * SIZE + correct) as f64),
        ));
    }
    let mut out_pins = Vec::new();
    for (i, name) in outputs.iter().enumerate() {
        let x = if invert {
            SIZE * (width + 1)
        } else {
            SIZE * width
        };
        out_pins.push((
            name.clone(),
            Pt::new(x as f64, (i as i64 * SIZE + offs) as f64),
        ));
    }
    (in_pins, out_pins, width)
}

#[allow(clippy::too_many_arguments)]
fn draw_generic_shape(
    g: &mut GroupDraw,
    name: &str,
    inputs: &[String],
    outputs: &[String],
    label: &str,
    show_pin_labels: bool,
    explicit_width: i64,
    invert: bool,
    wide: bool,
    inverter_config: &[String],
    top_bottom_border: i64,
    el: Option<&DigElement>,
    clock_pins: &[String],
    background: Option<(u8, u8, u8, u8)>,
) {
    let (in_pins, out_pins, width) = generic_local_pins(
        inputs,
        outputs,
        invert,
        wide,
        inverter_config,
        show_pin_labels,
        explicit_width,
    );
    let max = inputs.len().max(outputs.len()) as i64;
    let mut y_bottom = (max - 1) * SIZE + top_bottom_border;
    if outputs.len() == 1 && !inputs.is_empty() && inputs.len().is_multiple_of(2) {
        y_bottom += SIZE;
    }
    let mut poly = Poly::new(true);
    poly.add(1.0, -top_bottom_border as f64)
        .add((SIZE * width - 1) as f64, -top_bottom_border as f64)
        .add((SIZE * width - 1) as f64, y_bottom as f64)
        .add(1.0, y_bottom as f64);
    match background {
        Some(bg) if bg != (255, 255, 255, 255) => {
            g.poly(poly.clone(), Style::fill_custom(bg));
        }
        _ => {}
    }
    g.poly(poly.clone(), Style::normal());
    if invert {
        let offs = if outputs.len() == 1 {
            (inputs.len() as i64 / 2) * SIZE
        } else {
            0
        };
        for i in 0..outputs.len() {
            let x1 = (SIZE * width + 1) as f64;
            let y1 = (i as i64 * SIZE - SIZE2 + 1 + offs) as f64;
            let x2 = (SIZE * (width + 1) - 1) as f64;
            let y2 = (i as i64 * SIZE + SIZE2 - 1 + offs) as f64;
            g.circle(Pt::new(x1, y1), Pt::new(x2, y2), Style::normal());
        }
    }
    if !label.is_empty() {
        g.text(
            ((SIZE2 * width) as f64, (-top_bottom_border - 8) as f64),
            label,
            Orient::CenterBottom,
            Style::normal(),
        );
    }
    if show_pin_labels {
        for (pname, pos) in &in_pins {
            let mut dx = 4i64;
            if inverter_config.iter().any(|n| n == pname) {
                dx += SIZE;
            }
            let is_clock = clock_pins.iter().any(|n| n == pname)
                || el.map(|e| is_clock_pin(e, pname)).unwrap_or(false);
            if is_clock {
                let triangle = SIZE2 / 2 + 2;
                let mut tri = Poly::new(false);
                tri.add(pos.x + (dx - 3) as f64, pos.y + triangle as f64)
                    .add(pos.x + (dx + triangle - 3) as f64, pos.y)
                    .add(pos.x + (dx - 3) as f64, pos.y - triangle as f64);
                g.poly(tri, Style::thin());
                dx += triangle;
            }
            g.text(
                (pos.x + dx as f64, pos.y),
                pname,
                Orient::LeftCenter,
                Style::shape_pin(),
            );
        }
        for (pname, pos) in &out_pins {
            g.text(
                (pos.x - 4.0, pos.y),
                pname,
                Orient::RightCenter,
                Style::shape_pin(),
            );
        }
    }
    if !name.is_empty() {
        if name.chars().count() <= 3 && !show_pin_labels {
            g.text(
                ((SIZE2 * width) as f64, (-top_bottom_border + 4) as f64),
                name,
                Orient::CenterTop,
                Style::normal(),
            );
        } else {
            g.text(
                ((SIZE2 * width) as f64, (y_bottom + 4) as f64),
                name,
                Orient::CenterTop,
                Style::shape_pin(),
            );
        }
    }
    for (pname, pos) in &in_pins {
        if inverter_config.iter().any(|n| n == pname) {
            g.circle(
                Pt::new(pos.x + 2.0, pos.y + (-SIZE2 + 2) as f64),
                Pt::new(pos.x + (SIZE - 2) as f64, pos.y + (SIZE2 - 2) as f64),
                Style::normal(),
            );
        }
    }
}

fn draw_gate(g: &mut GroupDraw, el: &DigElement, opts: &SvgOptions) {
    let a = &el.attributes;
    let name = el.element_name.as_str();
    let wide = a.bool_or("wideShape", false);
    let inv = a.inverter_config();
    let (inputs, outputs) = split_pins(el);
    let invert = matches!(name, "NAnd" | "NOr" | "XNOr" | "Not");
    if opts.ieee {
        draw_ieee_gate(g, el, name, &inputs, &outputs, invert, wide, &inv, a);
    } else {
        let sym = match name {
            "And" | "NAnd" => "&",
            "Or" | "NOr" => "≥1",
            "XOr" | "XNOr" => "=1",
            "Not" if wide => "1",
            _ => "",
        };
        draw_generic_shape(
            g,
            sym,
            &inputs,
            &outputs,
            "",
            false,
            0,
            invert,
            wide,
            &inv,
            if name == "Not" && wide { SIZE } else { SIZE2 },
            Some(el),
            &[],
            None,
        );
    }
}

fn draw_demuxer_shape(g: &mut GroupDraw, el: &DigElement) {
    let a = &el.attributes;
    let sel_bits = a.int_or("Selector Bits", 1).max(0);
    let output_count = 1i64 << sel_bits;
    let (inputs, _) = split_pins(el);
    let has_input = inputs.len() > 1;
    let height = if has_input || output_count <= 2 {
        output_count * SIZE
    } else {
        (output_count - 1) * SIZE
    };
    let mut p = Poly::new(true);
    p.add(1.0, 5.0)
        .add(39.0, -4.0)
        .add(39.0, (height + 4) as f64)
        .add(1.0, (height - 5) as f64);
    g.poly(p, Style::normal());
    g.text((37.0, 2.0), "0", Orient::RightTop, Style::shape_pin());
}

fn draw_muxer_shape(g: &mut GroupDraw, el: &DigElement) {
    let (inputs, _) = split_pins(el);
    let input_count = (inputs.len() as i64 - 1).max(0);
    let mut p = Poly::new(true);
    p.add(1.0, -4.0)
        .add(39.0, 5.0)
        .add(39.0, (input_count * SIZE - 5) as f64)
        .add(1.0, (input_count * SIZE + 4) as f64);
    g.poly(p, Style::normal());
    g.text((3.0, 2.0), "0", Orient::LeftTop, Style::shape_pin());
}

fn ieee_offs(inputs: &[String]) -> i64 {
    ((inputs.len() as i64) / 2 - 1) * SIZE
}

#[allow(clippy::too_many_arguments)]
fn draw_ieee_gate(
    g: &mut GroupDraw,
    el: &DigElement,
    name: &str,
    inputs: &[String],
    outputs: &[String],
    invert: bool,
    wide: bool,
    inv: &[String],
    _a: &digital_core::attrs::Attrs,
) {
    if name == "Not" {
        if wide {
            let mut p = Poly::new(true);
            p.add(1.0, (-SIZE - 2) as f64)
                .add((SIZE * 2 - 1) as f64, 0.0)
                .add(1.0, (SIZE + 2) as f64);
            g.poly(p, Style::normal());
            g.circle(
                Pt::new((SIZE * 2 + 1) as f64, (-SIZE2 + 1) as f64),
                Pt::new((SIZE * 3 - 1) as f64, (SIZE2 - 1) as f64),
                Style::normal(),
            );
        } else {
            let mut p = Poly::new(true);
            p.add(1.0, (-SIZE2 - 2) as f64)
                .add((SIZE - 1) as f64, 0.0)
                .add(1.0, (SIZE2 + 2) as f64);
            g.poly(p, Style::normal());
            g.circle(
                Pt::new((SIZE + 1) as f64, (-SIZE2 + 1) as f64),
                Pt::new((SIZE * 2 - 1) as f64, (SIZE2 - 1) as f64),
                Style::normal(),
            );
        }
        return;
    }
    let offs = ieee_offs(inputs);
    if offs > 0 {
        g.line(1.0, 0.0, 1.0, (offs - SIZE2 - 1) as f64, Style::normal());
        let h = (inputs.len() as i64 / 2) * SIZE * 2;
        g.line(
            1.0,
            h as f64,
            1.0,
            (h - offs + SIZE2 + 1) as f64,
            Style::normal(),
        );
    }
    let draw_xf = Xf {
        origin: Pt::new(0.0, offs as f64),
        rot: 0,
        mirror: false,
    };
    let _ = draw_xf;
    // Draw the gate body shifted by `offs` (IEEEGenericShape wraps in TransformTranslate).
    let body = |g: &mut GroupDraw, p: Poly, style: Style| {
        let mut q = Poly::new(p.closed);
        for el in &p.els {
            match el {
                PathEl::Move(pt) => q.els.push(PathEl::Move(Pt::new(pt.x, pt.y + offs as f64))),
                PathEl::Line(pt) => q.els.push(PathEl::Line(Pt::new(pt.x, pt.y + offs as f64))),
                PathEl::Curve(a, b, c) => q.els.push(PathEl::Curve(
                    Pt::new(a.x, a.y + offs as f64),
                    Pt::new(b.x, b.y + offs as f64),
                    Pt::new(c.x, c.y + offs as f64),
                )),
                PathEl::Quad(a, b) => q.els.push(PathEl::Quad(
                    Pt::new(a.x, a.y + offs as f64),
                    Pt::new(b.x, b.y + offs as f64),
                )),
            }
        }
        g.poly(q, style);
    };
    match name {
        "And" | "NAnd" => {
            let mut p = Poly::new(true);
            if wide {
                p.add((SIZE * 2 + SIZE2) as f64, (SIZE * 2 + SIZE2) as f64)
                    .add(1.0, (SIZE * 2 + SIZE2) as f64)
                    .add(1.0, -SIZE2 as f64)
                    .add((SIZE * 2 + SIZE2) as f64, -SIZE2 as f64)
                    .curve(
                        Pt::new((SIZE * 3) as f64, -SIZE2 as f64),
                        Pt::new((SIZE * 4) as f64, 0.0),
                        Pt::new((SIZE * 4 - 1) as f64, SIZE as f64),
                    )
                    .curve(
                        Pt::new((SIZE * 4 - 1) as f64, (SIZE * 2) as f64),
                        Pt::new((SIZE * 3) as f64, (SIZE * 2 + SIZE2) as f64),
                        Pt::new((SIZE * 2 + SIZE2) as f64, (SIZE * 2 + SIZE2) as f64),
                    );
            } else {
                p.add((SIZE + SIZE2) as f64, (SIZE * 2 + SIZE2) as f64)
                    .add(1.0, (SIZE * 2 + SIZE2) as f64)
                    .add(1.0, -SIZE2 as f64)
                    .add((SIZE + SIZE2) as f64, -SIZE2 as f64)
                    .curve(
                        Pt::new((SIZE * 2) as f64, -SIZE2 as f64),
                        Pt::new((SIZE * 3) as f64, 0.0),
                        Pt::new((SIZE * 3 - 1) as f64, SIZE as f64),
                    )
                    .curve(
                        Pt::new((SIZE * 3 - 1) as f64, (SIZE * 2) as f64),
                        Pt::new((SIZE * 2) as f64, (SIZE * 2 + SIZE2) as f64),
                        Pt::new((SIZE + SIZE2) as f64, (SIZE * 2 + SIZE2) as f64),
                    );
            }
            body(g, p, Style::normal());
        }
        "Or" | "NOr" => {
            let oy = offs as f64;
            g.line(0.0, oy, 4.0, oy, Style::wire());
            g.line(
                0.0,
                oy + (SIZE * 2) as f64,
                4.0,
                oy + (SIZE * 2) as f64,
                Style::wire(),
            );
            if !inputs.len().is_multiple_of(2) {
                g.line(0.0, oy + SIZE as f64, 7.0, oy + SIZE as f64, Style::wire());
            }
            let mut p = Poly::new(true);
            if wide {
                p.add((SIZE + SIZE2) as f64, (SIZE * 2 + SIZE2) as f64)
                    .add(0.0, (SIZE * 2 + SIZE2) as f64)
                    .curve(
                        Pt::new(SIZE2 as f64, (SIZE2 * 3 + 4) as f64),
                        Pt::new(SIZE2 as f64, 6.0),
                        Pt::new(0.0, -SIZE2 as f64),
                    )
                    .add(SIZE as f64, -SIZE2 as f64)
                    .curve(
                        Pt::new((SIZE * 2 + SIZE2) as f64, -SIZE2 as f64),
                        Pt::new((SIZE * 3 + SIZE2) as f64, 0.0),
                        Pt::new((SIZE * 4) as f64, SIZE as f64),
                    )
                    .curve(
                        Pt::new((SIZE * 3 + SIZE2) as f64, (SIZE * 2) as f64),
                        Pt::new((SIZE * 2 + SIZE2) as f64, (SIZE * 2 + SIZE2) as f64),
                        Pt::new((SIZE + SIZE2) as f64, (SIZE * 2 + SIZE2) as f64),
                    );
            } else {
                p.add(SIZE2 as f64, (SIZE * 2 + SIZE2) as f64)
                    .add(0.0, (SIZE * 2 + SIZE2) as f64)
                    .curve(
                        Pt::new(SIZE2 as f64, (SIZE * 2) as f64),
                        Pt::new(SIZE2 as f64, 0.0),
                        Pt::new(0.0, -SIZE2 as f64),
                    )
                    .add(SIZE2 as f64, -SIZE2 as f64)
                    .curve(
                        Pt::new(SIZE as f64, -SIZE2 as f64),
                        Pt::new((SIZE * 2) as f64, 0.0),
                        Pt::new((SIZE * 3) as f64, SIZE as f64),
                    )
                    .curve(
                        Pt::new((SIZE * 2) as f64, (SIZE * 2) as f64),
                        Pt::new(SIZE as f64, (SIZE * 2 + SIZE2) as f64),
                        Pt::new(SIZE2 as f64, (SIZE * 2 + SIZE2) as f64),
                    );
            }
            body(g, p, Style::normal());
        }
        "XOr" | "XNOr" => {
            let oy = offs as f64;
            g.line(0.0, oy, (4 + SIZE2) as f64, oy, Style::wire());
            g.line(
                0.0,
                oy + (SIZE * 2) as f64,
                (4 + SIZE2) as f64,
                oy + (SIZE * 2) as f64,
                Style::wire(),
            );
            if !inputs.len().is_multiple_of(2) {
                g.line(
                    0.0,
                    oy + SIZE as f64,
                    (7 + SIZE2) as f64,
                    oy + SIZE as f64,
                    Style::wire(),
                );
            }
            let mut p = Poly::new(true);
            if wide {
                p.add((SIZE + SIZE2) as f64, (SIZE * 2 + SIZE2) as f64)
                    .add(SIZE2 as f64, (SIZE * 2 + SIZE2) as f64)
                    .curve(
                        Pt::new((SIZE2 + SIZE2) as f64, (SIZE2 * 3 + 4) as f64),
                        Pt::new((SIZE2 + SIZE2) as f64, 6.0),
                        Pt::new(SIZE2 as f64, -SIZE2 as f64),
                    )
                    .add((SIZE + SIZE2) as f64, -SIZE2 as f64)
                    .curve(
                        Pt::new((SIZE * 2 + SIZE2) as f64, -SIZE2 as f64),
                        Pt::new((SIZE * 3 + SIZE2) as f64, 0.0),
                        Pt::new((SIZE * 4) as f64, SIZE as f64),
                    )
                    .curve(
                        Pt::new((SIZE * 3 + SIZE2) as f64, (SIZE * 2) as f64),
                        Pt::new((SIZE * 2 + SIZE2) as f64, (SIZE * 2 + SIZE2) as f64),
                        Pt::new((SIZE + SIZE2) as f64, (SIZE * 2 + SIZE2) as f64),
                    );
            } else {
                p.add((SIZE2 + 1) as f64, (SIZE * 2 + SIZE2) as f64)
                    .curve(
                        Pt::new(SIZE as f64, (SIZE * 2) as f64),
                        Pt::new(SIZE as f64, 0.0),
                        Pt::new((SIZE2 + 1) as f64, -SIZE2 as f64),
                    )
                    .curve(
                        Pt::new(SIZE as f64, -SIZE2 as f64),
                        Pt::new((SIZE * 2) as f64, 0.0),
                        Pt::new((SIZE * 3) as f64, SIZE as f64),
                    )
                    .curve(
                        Pt::new((SIZE * 2) as f64, (SIZE * 2) as f64),
                        Pt::new(SIZE as f64, (SIZE * 2 + SIZE2) as f64),
                        Pt::new((SIZE2 + 1) as f64, (SIZE * 2 + SIZE2) as f64),
                    );
            }
            body(g, p, Style::normal());
            let mut p2 = Poly::new(false);
            p2.add(0.0, (SIZE * 2 + SIZE2) as f64).curve(
                Pt::new(SIZE2 as f64, (SIZE * 2) as f64),
                Pt::new(SIZE2 as f64, 0.0),
                Pt::new(0.0, -SIZE2 as f64),
            );
            body(g, p2, Style::normal());
        }
        _ => {}
    }
    if let Ok(pins) = pins::element_pins(el) {
        for p in pins {
            if p.dir == PinDir::Input && inv.iter().any(|n| n == &p.name) {
                let px = (p.pos.0 - el.pos.0) as f64;
                let py = (p.pos.1 - el.pos.1) as f64;
                g.circle(
                    Pt::new(px + 2.0, py - 8.0),
                    Pt::new(px + 18.0, py + 8.0),
                    Style::normal(),
                );
            }
        }
    }
    if invert {
        let o = (inputs.len() as i64 / 2) * SIZE;
        let pos = 3 + if wide { 1 } else { 0 };
        for i in 0..outputs.len() {
            g.circle(
                Pt::new(
                    (SIZE * pos + 1) as f64,
                    (i as i64 * SIZE - SIZE2 + 1 + o) as f64,
                ),
                Pt::new(
                    (SIZE * (pos + 1) - 1) as f64,
                    (i as i64 * SIZE + SIZE2 - 1 + o) as f64,
                ),
                Style::normal(),
            );
        }
    }
}

fn draw_input(g: &mut GroupDraw, el: &DigElement, opts: &SvgOptions) {
    let a = &el.attributes;
    let mut label = attr_label(a);
    let pn = a.string("pinNumber");
    if !pn.is_empty() {
        label = format!("{label} ({pn})");
    }
    if opts.small_io {
        let c = Pt::new(-4.0, 0.0);
        g.circle(
            c.sub(Pt::new(4.0, 4.0)),
            c.add(Pt::new(4.0, 4.0)),
            Style::normal(),
        );
        g.text(
            ((-SIZE2 - 4) as f64, 0.0),
            &label,
            Orient::RightCenter,
            Style::inout(),
        );
        return;
    }
    let out_size = 15.0;
    let mut boxp = Poly::new(true);
    boxp.add(-out_size * 2.0 - 1.0, -out_size)
        .add(-1.0, -out_size)
        .add(-1.0, out_size)
        .add(-out_size * 2.0 - 1.0, out_size);
    g.poly(boxp.clone(), Style::normal());
    let center = Pt::new(-1.0 - out_size, 0.0);
    let rad = 9.0;
    g.circle(
        center.sub(Pt::new(rad, rad)),
        center.add(Pt::new(rad, rad)),
        Style::normal(),
    );
    g.text(
        (-out_size * 3.0, 0.0),
        &label,
        Orient::RightCenter,
        Style::inout(),
    );
}

fn draw_output(g: &mut GroupDraw, el: &DigElement, opts: &SvgOptions) {
    let a = &el.attributes;
    let mut label = attr_label(a);
    let pn = a.string("pinNumber");
    if !pn.is_empty() {
        label = format!("{label} ({pn})");
    }
    if opts.small_io {
        let c = Pt::new(4.0, 0.0);
        g.circle(
            c.sub(Pt::new(4.0, 4.0)),
            c.add(Pt::new(4.0, 4.0)),
            Style::normal(),
        );
        g.text(
            ((SIZE2 + 4) as f64, 0.0),
            &label,
            Orient::LeftCenter,
            Style::inout(),
        );
        return;
    }
    let out_size = 15.0;
    let radl = Pt::new(out_size, out_size);
    let rad = 9.0;
    let center = Pt::new(1.0 + out_size, 0.0);
    g.circle(
        center.sub(Pt::new(rad, rad)),
        center.add(Pt::new(rad, rad)),
        Style::normal(),
    );
    g.circle(center.sub(radl), center.add(radl), Style::normal());
    g.text(
        (out_size * 3.0, 0.0),
        &label,
        Orient::LeftCenter,
        Style::inout(),
    );
}

fn draw_clock(g: &mut GroupDraw, el: &DigElement, opts: &SvgOptions) {
    let a = &el.attributes;
    let mut label = attr_label(a);
    let pn = a.string("pinNumber");
    if !pn.is_empty() {
        label = format!("{label} ({pn})");
    }
    let out_size = 15.0;
    let wave_size = out_size / 3.0;
    let wave_pos = if opts.small_io {
        let center = Pt::new(-4.0, 0.0);
        g.circle(
            center.sub(Pt::new(4.0, 4.0)),
            center.add(Pt::new(4.0, 4.0)),
            Style::normal(),
        );
        g.text(
            ((-SIZE2 - 4) as f64, 0.0),
            &label,
            Orient::RightCenter,
            Style::inout(),
        );
        center.sub(Pt::new(2.0 * wave_size, 4.0 + wave_size + 1.0))
    } else {
        let mut p = Poly::new(true);
        p.add(-out_size * 2.0 - 1.0, -out_size)
            .add(-1.0, -out_size)
            .add(-1.0, out_size)
            .add(-out_size * 2.0 - 1.0, out_size);
        g.poly(p, Style::normal());
        g.text(
            (-out_size * 3.0, 0.0),
            &label,
            Orient::RightCenter,
            Style::inout(),
        );
        Pt::new(-out_size - wave_size * 2.0, wave_size)
    };
    let mut wave = Poly::new(false);
    wave.add_pt(wave_pos)
        .add_pt(wave_pos.add(Pt::new(wave_size, 0.0)))
        .add_pt(wave_pos.add(Pt::new(wave_size, -wave_size * 2.0)))
        .add_pt(wave_pos.add(Pt::new(2.0 * wave_size, -wave_size * 2.0)))
        .add_pt(wave_pos.add(Pt::new(2.0 * wave_size, 0.0)))
        .add_pt(wave_pos.add(Pt::new(3.0 * wave_size, 0.0)))
        .add_pt(wave_pos.add(Pt::new(3.0 * wave_size, -wave_size * 2.0)))
        .add_pt(wave_pos.add(Pt::new(4.0 * wave_size, -wave_size * 2.0)));
    g.poly(wave, Style::thin());
}

fn to_short_hex(value: u64) -> String {
    if value == 0 {
        return "0".to_string();
    }
    let mut digits = Vec::new();
    let mut v = value;
    let mut was_char = false;
    while v != 0 {
        let d = (v & 0xf) as u8;
        if d >= 10 {
            was_char = true;
        }
        digits.push(char::from_digit(d as u32, 16).unwrap().to_ascii_uppercase());
        v >>= 4;
    }
    digits.reverse();
    let s: String = digits.into_iter().collect();
    if was_char || s.len() == 1 {
        s
    } else {
        format!("0x{s}")
    }
}

fn format_const_value(a: &digital_core::attrs::Attrs, bits: u32, value: u64) -> String {
    let fmt = a.string("intFormat");
    match fmt.trim() {
        "dec" => value.to_string(),
        "decSigned" => {
            let signed = if bits == 0 {
                0i64
            } else if bits < 64 {
                let mask = (1u64 << bits) - 1;
                let v = value & mask;
                if (v & (1u64 << (bits - 1))) != 0 {
                    (v | !mask) as i64
                } else {
                    v as i64
                }
            } else {
                value as i64
            };
            signed.to_string()
        }
        "hex" => {
            let num_chars = if bits == 0 {
                1
            } else {
                ((bits - 1) / 4 + 1) as usize
            };
            let mut s = String::from("0x");
            for i in (0..num_chars).rev() {
                let d = ((value >> (i * 4)) & 0xf) as u32;
                s.push(char::from_digit(d, 16).unwrap().to_ascii_uppercase());
            }
            s
        }
        "bin" => {
            let mut s = String::from("0b");
            for i in (0..bits).rev() {
                s.push(if (value >> i) & 1 != 0 { '1' } else { '0' });
            }
            s
        }
        "oct" => {
            let num_chars = if bits == 0 {
                1
            } else {
                ((bits - 1) / 3 + 1) as usize
            };
            let mut s = String::from("0");
            for i in (0..num_chars).rev() {
                let d = ((value >> (i * 3)) & 0x7) as u32;
                s.push(char::from_digit(d, 8).unwrap());
            }
            s
        }
        "ascii" => {
            let c = char::from_u32((value & 0xffff) as u32).unwrap_or('\0');
            format!("'{c}'")
        }
        "fixed" | "fixedSigned" => {
            let fp = a.int_or("fixedPoint", 0).max(0) as u32;
            let divisor = 2f64.powi(fp as i32);
            let v = if fmt.trim() == "fixedSigned" {
                let signed = if bits == 0 {
                    0i64
                } else if bits < 64 {
                    let mask = (1u64 << bits) - 1;
                    let x = value & mask;
                    if (x & (1u64 << (bits - 1))) != 0 {
                        (x | !mask) as i64
                    } else {
                        x as i64
                    }
                } else {
                    value as i64
                };
                signed as f64
            } else {
                value as f64
            };
            format!("{}", v / divisor)
        }
        "floating" => match bits {
            32 => format!("{}", f32::from_bits(value as u32)),
            64 => format!("{}", f64::from_bits(value)),
            _ => {
                let num_chars = if bits == 0 {
                    1
                } else {
                    ((bits - 1) / 4 + 1) as usize
                };
                let mut s = String::from("0x");
                for i in (0..num_chars).rev() {
                    let d = ((value >> (i * 4)) & 0xf) as u32;
                    s.push(char::from_digit(d, 16).unwrap().to_ascii_uppercase());
                }
                s
            }
        },
        _ => to_short_hex(value),
    }
}

fn draw_const(g: &mut GroupDraw, el: &DigElement) {
    let a = &el.attributes;
    let bits = a.bits();
    let v = a.int_or("Value", 1) as u64;
    let mask = if bits >= 64 {
        u64::MAX
    } else {
        (1u64 << bits) - 1
    };
    let val = v & mask;
    let text = format_const_value(a, bits, val);
    g.text((-3.0, 0.0), &text, Orient::RightCenter, Style::normal());
}

fn draw_ground(g: &mut GroupDraw, el: &DigElement) {
    g.line((-SIZE2) as f64, 0.0, SIZE2 as f64, 0.0, Style::thick());
    let label = attr_label(&el.attributes);
    if !label.is_empty() {
        g.text(
            (0.0, SIZE2 as f64),
            &label,
            Orient::CenterTop,
            Style::shape_pin(),
        );
    }
}

fn draw_vdd(g: &mut GroupDraw, el: &DigElement) {
    let downshift = 4.0;
    let top = downshift - ((SIZE * 2) / 3) as f64;
    let mut p = Poly::new(false);
    p.add(-SIZE2 as f64, downshift)
        .add(0.0, top)
        .add(SIZE2 as f64, downshift);
    g.poly(p, Style::normal());
    g.line(0.0, (-SIZE2) as f64 + downshift, 0.0, 0.0, Style::normal());
    let label = attr_label(&el.attributes);
    if !label.is_empty() {
        g.text(
            (0.0, top - SIZE2 as f64),
            &label,
            Orient::CenterBottom,
            Style::shape_pin(),
        );
    }
}

fn draw_pullup(g: &mut GroupDraw) {
    let width2 = (SIZE2 - 3) as f64;
    let height = (SIZE + SIZE / 3) as f64;
    let mut p = Poly::new(true);
    p.add(-width2, -1.0)
        .add(-width2, -height)
        .add(width2, -height)
        .add(width2, -1.0);
    g.poly(p, Style::normal());
    g.line(
        0.0,
        -height,
        0.0,
        (4 - SIZE * 2 - SIZE2) as f64,
        Style::normal(),
    );
    let mut tri = Poly::new(false);
    tri.add(-SIZE2 as f64, (4 - SIZE * 2) as f64)
        .add(0.0, (4 - SIZE * 2 - SIZE * 2 / 3) as f64)
        .add(SIZE2 as f64, (4 - SIZE * 2) as f64);
    g.poly(tri, Style::normal());
}

fn draw_pulldown(g: &mut GroupDraw) {
    let width2 = (SIZE2 - 3) as f64;
    let height = (SIZE + SIZE / 3) as f64;
    let mut p = Poly::new(true);
    p.add(-width2, 1.0)
        .add(-width2, height)
        .add(width2, height)
        .add(width2, 1.0);
    g.poly(p, Style::normal());
    g.line(0.0, height, 0.0, (SIZE * 2) as f64, Style::normal());
    g.line(
        (-SIZE2) as f64,
        (SIZE * 2) as f64,
        SIZE2 as f64,
        (SIZE * 2) as f64,
        Style::thick(),
    );
}

fn draw_tunnel(g: &mut GroupDraw, el: &DigElement) {
    let height = (SIZE2 - 2) as f64;
    let width = (height * 3.0f64.sqrt()).round();
    let mut p = Poly::new(true);
    p.add(0.0, 0.0).add(width, height).add(width, -height);
    g.poly(p, Style::normal());
    let label = el.attributes.string("NetName");
    g.text(
        (width + (SIZE2 / 2) as f64, 0.0),
        &label,
        Orient::LeftCenter,
        Style::shape_pin(),
    );
}

fn draw_testcase(g: &mut GroupDraw, el: &DigElement, opts: &SvgOptions) {
    if opts.hide_test {
        return;
    }
    let enabled = el.attributes.bool_or("enabled", true);
    let mut p = Poly::new(true);
    p.add(SIZE2 as f64, SIZE2 as f64)
        .add((SIZE2 + SIZE * 4) as f64, SIZE2 as f64)
        .add((SIZE2 + SIZE * 4) as f64, (SIZE * 2 + SIZE2) as f64)
        .add(SIZE2 as f64, (SIZE * 2 + SIZE2) as f64);
    let mut text_style = Style::normal();
    if enabled {
        g.poly(p.clone(), Style::teststyle());
        g.poly(p, Style::thin());
    } else {
        g.poly(p, Style::disabled());
        text_style = Style::disabled();
    }
    g.text(
        ((SIZE2 + SIZE * 2) as f64, (SIZE + SIZE2) as f64),
        "Test",
        Orient::CenterCenter,
        text_style,
    );
    let label = el.attributes.label();
    if !label.is_empty() {
        g.text(
            ((SIZE2 + SIZE * 2) as f64, 0.0),
            &label,
            Orient::CenterBottom,
            text_style,
        );
    }
}

fn draw_rect(g: &mut GroupDraw, el: &DigElement) {
    let a = &el.attributes;
    let label = match a.label() {
        s if s.is_empty() => "Text".to_string(),
        s if s == "-" => String::new(),
        s => eval_multilingual(&s),
    };
    let width = a.int_or("RectWidth", 3);
    let height = a.int_or("RectHeight", 3);
    let inside = a.bool_or("RectInside", false);
    let bottom = a.bool_or("RectBottom", false);
    let right = a.bool_or("RectRight", false);
    let font_size = a.int_or("textFontSize", 20) as f32;
    let mut ofs = -3.0;
    let mut orient = if right {
        Orient::RightBottom
    } else {
        Orient::LeftBottom
    };
    if inside ^ bottom {
        ofs = -ofs;
        orient = if right {
            Orient::RightTop
        } else {
            Orient::LeftTop
        };
    }
    let mut pos = Pt::new(2.0, ofs);
    if right {
        pos = pos.add(Pt::new((width * SIZE - 4) as f64, 0.0));
    }
    if bottom {
        pos = pos.add(Pt::new(0.0, (height * SIZE) as f64));
    }
    let style = Style::normal().derive_font(font_size, true);
    if !label.is_empty() {
        g.text((pos.x, pos.y), &label, orient, style);
    }
    let mut p = Poly::new(true);
    p.add(0.0, 0.0)
        .add((width * SIZE) as f64, 0.0)
        .add((width * SIZE) as f64, (height * SIZE) as f64)
        .add(0.0, (height * SIZE) as f64);
    g.poly(p, Style::dash());
}

fn eval_multilingual(text: &str) -> String {
    let Some(mut pos) = text.find("{{") else {
        return text.to_string();
    };
    let mut def = text[..pos].trim().to_string();
    loop {
        let bytes = text.as_bytes();
        let mut p2 = pos + 1;
        let mut count = 1i32;
        while count > 0 {
            if p2 >= bytes.len() {
                p2 = 1;
                break;
            }
            let c = bytes[p2];
            if c == b'{' {
                count += 1;
            } else if c == b'}' {
                count -= 1;
            }
            p2 += 1;
            if p2 == bytes.len() && count > 0 {
                p2 = 1;
                break;
            }
        }
        let p2 = p2.saturating_sub(2);
        if p2 > pos + 3 {
            let l = &text[pos + 2..pos + 4];
            if l.eq_ignore_ascii_case("en") && def.is_empty() {
                def = text[pos + 4..p2].trim().to_string();
            }
            match text[p2..].find("{{") {
                Some(rel) => pos = p2 + rel,
                None => break,
            }
        } else {
            return def;
        }
    }
    def
}

fn draw_text(g: &mut GroupDraw, el: &DigElement) {
    let a = &el.attributes;
    let mut text = match a.get("Description") {
        Some(AttrValue::Text(t)) => t.clone(),
        Some(v) => v.deep_text(),
        None => String::new(),
    };
    text = eval_multilingual(&text);
    if text.is_empty() {
        text = "Text".into();
    }
    let font_size = a.int_or("textFontSize", 24) as f32;
    let orient = match a.string("textOrientation").to_ascii_uppercase().as_str() {
        "RIGHT" => Orient::RightCenter,
        "LEFT" => Orient::LeftCenter,
        "CENTER" => Orient::CenterCenter,
        "LEFTBOTTOM" => Orient::LeftBottom,
        "LEFTTOP" => Orient::LeftTop,
        "CENTERBOTTOM" => Orient::CenterBottom,
        "CENTERTOP" => Orient::CenterTop,
        "RIGHTBOTTOM" => Orient::RightBottom,
        "RIGHTTOP" => Orient::RightTop,
        _ => Orient::LeftTop,
    };
    let style = Style::normal().derive_font(font_size, true);
    let dy = ((font_size as i64) * 20 / 16) as f64;
    let mut y = 0.0;
    let mut line = String::new();
    for c in text.chars() {
        if c == '\n' {
            if !line.is_empty() {
                g.text((0.0, y), &line, orient, style);
                line.clear();
            }
            y += dy;
        } else {
            line.push(c);
        }
    }
    if !line.is_empty() {
        g.text((0.0, y), &line, orient, style);
    }
}

fn draw_probe(g: &mut GroupDraw, el: &DigElement) {
    let label = el.attributes.label();
    let (mut dy, mut orient) = (-1.0, Orient::LeftCenter);
    if !label.is_empty() {
        g.text((2.0, -4.0), &label, Orient::LeftBottom, Style::normal());
        dy = 4.0;
        orient = Orient::LeftTop;
    }
    g.text((2.0, dy), "?", orient, Style::normal());
}

fn draw_switch(g: &mut GroupDraw, el: &DigElement) {
    let a = &el.attributes;
    let closed = a.bool_or("Closed", a.bool_or("closed", false));
    let poles = a.int_or("poles", 1).max(1);
    let label = a.label();
    let y3: i64 = if closed {
        for i in 0..poles {
            g.line(0.0, (40 * i) as f64, 40.0, (40 * i) as f64, Style::normal());
        }
        0
    } else {
        for i in 0..poles {
            g.line(
                0.0,
                (40 * i) as f64,
                36.0,
                (40 * i - 10) as f64,
                Style::normal(),
            );
        }
        5
    };
    g.line(
        20.0,
        (-y3 + (poles - 1) * 2 * 20) as f64,
        20.0,
        (-y3 - 20) as f64,
        Style::dash(),
    );
    g.line(
        10.0,
        (-y3 - 20) as f64,
        30.0,
        (-y3 - 20) as f64,
        Style::thin(),
    );
    if !label.is_empty() {
        g.text(
            (20.0, (4 + (poles - 1) * 2 * 20) as f64),
            &label,
            Orient::CenterTop,
            Style::shape_pin(),
        );
    }
}

fn draw_splitter(g: &mut GroupDraw, el: &DigElement) {
    let a = &el.attributes;
    let (inputs, outputs) = split_pins(el);
    let spreading = a
        .int_or("splitterSpreading", a.int_or("spreading", 1))
        .max(1);
    let length = ((inputs.len().max(outputs.len()) as i64 - 1) * spreading * SIZE + 2) as f64;
    for (i, name) in inputs.iter().enumerate() {
        let y = (i as i64 * spreading * SIZE) as f64;
        g.text(
            (-2.0, y - 3.0),
            name,
            Orient::RightBottom,
            Style::shape_splitter(),
        );
        g.line(0.0, y, SIZE2 as f64, y, Style::normal());
    }
    for (i, name) in outputs.iter().enumerate() {
        let y = (i as i64 * spreading * SIZE) as f64;
        g.text(
            ((SIZE + 2) as f64, y - 3.0),
            name,
            Orient::LeftBottom,
            Style::shape_splitter(),
        );
        g.line(SIZE as f64, y, SIZE2 as f64, y, Style::normal());
    }
    let mut p = Poly::new(true);
    p.add((SIZE2 - 2) as f64, -2.0)
        .add((SIZE2 + 2) as f64, -2.0)
        .add((SIZE2 + 2) as f64, length)
        .add((SIZE2 - 2) as f64, length);
    g.poly(p, Style::filled());
}

fn find_child<'a>(v: &'a AttrValue, tag: &str) -> Option<&'a AttrValue> {
    v.children().iter().find(|c| c.tag() == Some(tag))
}

fn parse_color_value(v: &AttrValue) -> (u8, u8, u8, u8) {
    let kids = v.children();
    let ch = |i: usize, d: u8| -> u8 {
        kids.get(i)
            .and_then(|c| c.as_text().trim().parse::<i32>().ok())
            .map(|x| x.clamp(0, 255) as u8)
            .unwrap_or(d)
    };
    (ch(0, 0), ch(1, 0), ch(2, 0), ch(3, 255))
}

fn parse_xy(v: &AttrValue) -> Pt {
    let x = v
        .attr("x")
        .and_then(|s| s.trim().parse::<f64>().ok())
        .unwrap_or(0.0);
    let y = v
        .attr("y")
        .and_then(|s| s.trim().parse::<f64>().ok())
        .unwrap_or(0.0);
    Pt::new(x, y)
}

fn parse_orientation(s: &str) -> Orient {
    match s.trim() {
        "LEFTBOTTOM" => Orient::LeftBottom,
        "CENTERBOTTOM" => Orient::CenterBottom,
        "RIGHTBOTTOM" => Orient::RightBottom,
        "RIGHTCENTER" => Orient::RightCenter,
        "RIGHTTOP" => Orient::RightTop,
        "CENTERTOP" => Orient::CenterTop,
        "LEFTTOP" => Orient::LeftTop,
        "LEFTCENTER" => Orient::LeftCenter,
        _ => Orient::CenterCenter,
    }
}

fn parse_path_data(data: &str) -> Poly {
    let mut poly = Poly::new(false);
    let tokens: Vec<&str> = data.split_whitespace().collect();
    let mut i = 0;
    let parse_pair = |s: &str| -> Pt {
        let mut it = s.split(',');
        let x = it.next().and_then(|v| v.parse::<f64>().ok()).unwrap_or(0.0);
        let y = it.next().and_then(|v| v.parse::<f64>().ok()).unwrap_or(0.0);
        Pt::new(x, y)
    };
    while i < tokens.len() {
        match tokens[i] {
            "M" => {
                if i + 1 < tokens.len() {
                    let p = parse_pair(tokens[i + 1]);
                    if poly.els.is_empty() {
                        poly.els.push(PathEl::Move(p));
                    } else {
                        poly.els.push(PathEl::Line(p));
                    }
                    i += 2;
                } else {
                    break;
                }
            }
            "L" => {
                if i + 1 < tokens.len() {
                    poly.els.push(PathEl::Line(parse_pair(tokens[i + 1])));
                    i += 2;
                } else {
                    break;
                }
            }
            "Q" => {
                if i + 2 < tokens.len() {
                    poly.els.push(PathEl::Quad(
                        parse_pair(tokens[i + 1]),
                        parse_pair(tokens[i + 2]),
                    ));
                    i += 3;
                } else {
                    break;
                }
            }
            "C" => {
                if i + 3 < tokens.len() {
                    poly.els.push(PathEl::Curve(
                        parse_pair(tokens[i + 1]),
                        parse_pair(tokens[i + 2]),
                        parse_pair(tokens[i + 3]),
                    ));
                    i += 4;
                } else {
                    break;
                }
            }
            "Z" | "z" => {
                poly.closed = true;
                i += 1;
            }
            _ => i += 1,
        }
    }
    poly
}

fn custom_shape_type(el: &DigElement, child: &CircuitData) -> String {
    let local = el.attributes.string("shapeType");
    let local = local.trim();
    if !local.is_empty() && local != "DEFAULT" {
        return local.to_string();
    }
    let global = child.attributes.string("shapeType");
    let global = global.trim();
    if global.is_empty() {
        "DEFAULT".to_string()
    } else {
        global.to_string()
    }
}

fn navigate_attr<'a>(root: &'a AttrValue, path: &[usize]) -> Option<&'a AttrValue> {
    let mut node = root;
    for &idx in path {
        node = node.children().get(idx)?;
    }
    Some(node)
}

fn resolve_drawable_ref<'a>(
    shape: &'a AttrValue,
    drawables_idx: usize,
    drawable_idx: usize,
    child_idx: usize,
    reference: &str,
) -> Option<&'a AttrValue> {
    let mut path = vec![drawables_idx, drawable_idx, child_idx];
    for seg in reference.split('/') {
        if seg.is_empty() {
            continue;
        }
        if seg == ".." {
            path.pop()?;
            continue;
        }
        let (tag, occ) = match seg.find('[') {
            Some(open) if seg.ends_with(']') => {
                let idx = seg[open + 1..seg.len() - 1].parse::<usize>().ok()?;
                (&seg[..open], idx.saturating_sub(1))
            }
            _ => (seg, 0),
        };
        let parent = navigate_attr(shape, &path)?;
        let mut seen = 0usize;
        let mut found = None;
        for (i, c) in parent.children().iter().enumerate() {
            if c.tag() == Some(tag) {
                if seen == occ {
                    found = Some(i);
                    break;
                }
                seen += 1;
            }
        }
        path.push(found?);
    }
    navigate_attr(shape, &path)
}

fn drawable_first_child<'a>(
    shape: &'a AttrValue,
    drawables_idx: usize,
    drawable_idx: usize,
    d: &'a AttrValue,
) -> Option<&'a AttrValue> {
    let first = d.children().first()?;
    if let Some(r) = first.attr("reference") {
        resolve_drawable_ref(shape, drawables_idx, drawable_idx, 0, r).or(Some(first))
    } else {
        Some(first)
    }
}

fn raw_xml_navigate<'a>(
    root: &'a digital_formats::xml::XmlElement,
    path: &[String],
) -> Option<&'a digital_formats::xml::XmlElement> {
    let mut cur = root;
    for seg in path {
        let (name, nth) = match seg.find('[') {
            Some(open) if seg.ends_with(']') => {
                let n = seg[open + 1..seg.len() - 1].parse::<usize>().ok()?;
                (&seg[..open], n)
            }
            _ => (seg.as_str(), 0),
        };
        let mut count = 0usize;
        let mut found = None;
        for c in cur.element_children() {
            if c.name == name {
                count += 1;
                if nth == 0 || count == nth {
                    found = Some(c);
                    break;
                }
            }
        }
        cur = found?;
    }
    Some(cur)
}

/// Resolves an XStream `reference` on the first child of a custom shape
/// drawable from the raw `.dig` XML. The parsed `AttrValue` tree drops the
/// reference attribute when the reference path cannot be resolved there.
fn raw_custom_shape_first_attr(
    child: &CircuitData,
    drawable_idx: usize,
    attr_name: &str,
) -> Option<String> {
    let origin = child.origin.as_ref()?;
    let file = digital_formats::DigFile::read(origin).ok()?;
    let root = &file.root;
    let attrs = root.child("attributes")?;
    let mut entry_n = 0usize;
    let mut entry = None;
    for e in attrs.element_children() {
        if e.name == "entry" {
            entry_n += 1;
            let is_custom = e
                .element_children()
                .next()
                .map(|c| c.text().trim() == "customShape")
                .unwrap_or(false);
            if is_custom {
                entry = Some(e);
                break;
            }
        }
    }
    let entry = entry?;
    let shape = entry.element_children().find(|c| c.name == "shape")?;
    let drawables = shape.element_children().find(|c| c.name == "drawables")?;
    let drawable = drawables.element_children().nth(drawable_idx)?;
    let first = drawable.element_children().next()?;
    let r = first.attr("reference")?;
    let mut path = vec![
        "attributes[1]".to_string(),
        format!("entry[{entry_n}]"),
        "shape[1]".to_string(),
        "drawables[1]".to_string(),
    ];
    let mut dcount = 0usize;
    for (i, c) in drawables.element_children().enumerate() {
        if c.name == drawable.name {
            dcount += 1;
            if i == drawable_idx {
                break;
            }
        }
    }
    path.push(format!("{}[{}]", drawable.name, dcount));
    path.push(format!("{}[1]", first.name));
    for seg in r.split('/') {
        match seg {
            "" | "." => {}
            ".." => {
                path.pop();
            }
            other => path.push(other.to_string()),
        }
    }
    let target = raw_xml_navigate(root, &path)?;
    target.attr(attr_name).map(|s| s.to_string())
}

fn draw_custom_shape(g: &mut GroupDraw, el: &DigElement, child: &CircuitData) {
    let Some(shape) = child.attributes.get("customShape") else {
        return;
    };
    let Some(drawables) = find_child(shape, "drawables") else {
        return;
    };
    let drawables_idx = shape
        .children()
        .iter()
        .position(|c| c.tag() == Some("drawables"))
        .unwrap_or(0);
    for (di, d) in drawables.children().iter().enumerate() {
        match d.tag() {
            Some("poly") => {
                let kids = d.children();
                let first = drawable_first_child(shape, drawables_idx, di, d);
                let mut path = first.and_then(|c| c.attr("path")).unwrap_or("").to_string();
                let mut even_odd = first
                    .map(|c| c.attr("evenOdd") == Some("true"))
                    .unwrap_or(false);
                if path.is_empty() {
                    if let Some(p) = raw_custom_shape_first_attr(child, di, "path") {
                        path = p;
                    }
                    if let Some(e) = raw_custom_shape_first_attr(child, di, "evenOdd") {
                        even_odd |= e == "true";
                    }
                }
                let mut poly = parse_path_data(&path);
                poly.even_odd |= even_odd;
                let thickness = kids
                    .get(1)
                    .and_then(|c| c.as_text().trim().parse::<f32>().ok())
                    .unwrap_or(4.0);
                let filled = kids
                    .get(2)
                    .map(|c| c.as_text().trim() == "true")
                    .unwrap_or(false);
                let color = kids.get(3).map(parse_color_value).unwrap_or((0, 0, 0, 255));
                let style = Style {
                    thickness,
                    filled,
                    custom: Some(color),
                    ..Style::normal()
                };
                g.poly(poly, style);
            }
            Some("line") => {
                let kids = d.children();
                let p1 = drawable_first_child(shape, drawables_idx, di, d)
                    .map(parse_xy)
                    .unwrap_or_default();
                let p2 = kids.get(1).map(parse_xy).unwrap_or_default();
                let thickness = kids
                    .get(2)
                    .and_then(|c| c.as_text().trim().parse::<f32>().ok())
                    .unwrap_or(4.0);
                let color = kids.get(3).map(parse_color_value).unwrap_or((0, 0, 0, 255));
                let style = Style {
                    thickness,
                    filled: false,
                    custom: Some(color),
                    ..Style::normal()
                };
                g.line(p1.x, p1.y, p2.x, p2.y, style);
            }
            Some("circle") => {
                let kids = d.children();
                let p1 = drawable_first_child(shape, drawables_idx, di, d)
                    .map(parse_xy)
                    .unwrap_or_default();
                let p2 = kids.get(1).map(parse_xy).unwrap_or_default();
                let thickness = kids
                    .get(2)
                    .and_then(|c| c.as_text().trim().parse::<f32>().ok())
                    .unwrap_or(4.0);
                let color = kids.get(3).map(parse_color_value).unwrap_or((0, 0, 0, 255));
                let filled = kids
                    .get(4)
                    .map(|c| c.as_text().trim() == "true")
                    .unwrap_or(false);
                let style = Style {
                    thickness,
                    filled,
                    custom: Some(color),
                    ..Style::normal()
                };
                g.circle(p1, p2, style);
            }
            Some("text") => {
                let kids = d.children();
                let p1 = drawable_first_child(shape, drawables_idx, di, d)
                    .map(parse_xy)
                    .unwrap_or_default();
                let p2 = kids.get(1).map(parse_xy).unwrap_or_default();
                let text = kids
                    .get(2)
                    .map(|c| c.as_text().to_string())
                    .unwrap_or_default();
                let orient = kids
                    .get(3)
                    .map(|c| parse_orientation(c.as_text()))
                    .unwrap_or(Orient::CenterCenter);
                let size = kids
                    .get(4)
                    .and_then(|c| c.as_text().trim().parse::<f32>().ok())
                    .unwrap_or(18.0);
                let color = kids.get(5).map(parse_color_value).unwrap_or((0, 0, 0, 255));
                let style = Style {
                    font_size: size,
                    italic: false,
                    matters: true,
                    custom: Some(color),
                    ..Style::normal()
                };
                g.prims.push(Prim::Text {
                    p1: g.xf.apply(p1),
                    p2: g.xf.apply(p2),
                    p3: g.xf.apply(p1.add(p2.sub(p1).orthogonal())),
                    text,
                    orient,
                    style,
                });
            }
            _ => {}
        }
    }
    let _ = el;
}

fn draw_custom_shape_labels(
    g: &mut GroupDraw,
    el: &DigElement,
    child: &CircuitData,
    ports: Option<&pins::Ports>,
) {
    let Some(shape) = child.attributes.get("customShape") else {
        return;
    };
    // Custom shape label placeholder (if defined and element label non-empty).
    let label = el.attributes.label();
    match find_child(shape, "label") {
        Some(lbl) if !label.is_empty() => {
            let kids = lbl.children();
            let p1 = kids.first().map(parse_xy).unwrap_or_default();
            let p2 = kids.get(1).map(parse_xy).unwrap_or_default();
            let orient = kids
                .get(3)
                .map(|c| parse_orientation(c.as_text()))
                .unwrap_or(Orient::CenterCenter);
            let size = kids
                .get(4)
                .and_then(|c| c.as_text().trim().parse::<f32>().ok())
                .unwrap_or(18.0);
            let color = kids
                .get(5)
                .map(parse_color_value)
                .unwrap_or((128, 128, 128, 255));
            let style = Style {
                font_size: size,
                matters: true,
                custom: Some(color),
                ..Style::normal()
            };
            g.prims.push(Prim::Text {
                p1: g.xf.apply(p1),
                p2: g.xf.apply(p2),
                p3: g.xf.apply(p1.add(p2.sub(p1).orthogonal())),
                text: label,
                orient,
                style,
            });
        }
        _ => {}
    }
    // Pin labels where showLabel is true, in Java CustomShape.getPins order
    // (outputs first, then inputs).
    let Some(pin_map) = find_child(shape, "pins") else {
        return;
    };
    let lookup = |name: &str| -> Option<(Pt, bool)> {
        for entry in pin_map.children() {
            let ch = entry.children();
            if ch.len() < 2 || ch[0].as_text() != name {
                continue;
            }
            let pin = &ch[1];
            let show = pin
                .children()
                .get(1)
                .map(|c| c.as_text().trim() == "true")
                .unwrap_or(false);
            let pos = find_child(pin, "pos").map(parse_xy).unwrap_or_default();
            return Some((pos, show));
        }
        None
    };
    let mut ordered: Vec<(String, bool)> = Vec::new();
    if let Some(ports) = ports {
        for p in &ports.outputs {
            ordered.push((p.name.clone(), false));
        }
        for p in &ports.inputs {
            ordered.push((p.name.clone(), true));
        }
    } else {
        for entry in pin_map.children() {
            let ch = entry.children();
            if ch.len() >= 2 {
                ordered.push((ch[0].as_text().to_string(), false));
            }
        }
    }
    for (pname, is_input) in ordered {
        let Some((pos, show)) = lookup(&pname) else {
            continue;
        };
        if !show {
            continue;
        }
        if is_input {
            g.text(
                (pos.x + 4.0, pos.y),
                &pname,
                Orient::LeftCenter,
                Style::shape_pin(),
            );
        } else {
            g.text(
                (pos.x - 4.0, pos.y),
                &pname,
                Orient::RightCenter,
                Style::shape_pin(),
            );
        }
    }
}

fn custom_short_name(el_name: &str, child: &CircuitData) -> String {
    let label = child.attributes.label();
    if !label.is_empty() {
        return label;
    }
    let file = child
        .origin
        .as_ref()
        .and_then(|p| p.file_name())
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| el_name.rsplit('/').next().unwrap_or(el_name).to_string());
    if let Some(stem) = file.strip_suffix(".dig") {
        stem.replace('_', "\\_")
    } else {
        file
    }
}

const SEVEN_FRAME: &[(f64, f64)] = &[(-10.0, 1.0), (70.0, 1.0), (70.0, 139.0), (-10.0, 139.0)];

const SEVEN_POLYS: [&[(f64, f64)]; 7] = [
    &[
        (12.04, 5.0),
        (52.8, 5.0),
        (58.15, 10.61),
        (52.28, 16.22),
        (11.52, 16.22),
        (6.17, 10.61),
    ],
    &[
        (59.49, 12.01),
        (64.84, 17.62),
        (62.74, 62.99),
        (56.87, 68.6),
        (51.52, 62.99),
        (53.62, 17.62),
    ],
    &[
        (56.74, 71.4),
        (62.09, 77.01),
        (60.0, 122.38),
        (54.13, 127.99),
        (48.78, 122.38),
        (50.88, 77.01),
    ],
    &[
        (6.55, 123.78),
        (47.32, 123.78),
        (52.67, 129.39),
        (46.8, 135.0),
        (6.04, 135.0),
        (0.69, 129.39),
    ],
    &[
        (1.96, 71.4),
        (7.31, 77.01),
        (5.22, 122.38),
        (-0.64, 127.99),
        (-5.99, 122.38),
        (-3.9, 77.01),
    ],
    &[
        (4.7, 12.01),
        (10.05, 17.62),
        (7.96, 62.99),
        (2.09, 68.6),
        (-3.25, 62.99),
        (-1.15, 17.62),
    ],
    &[
        (9.3, 64.39),
        (50.06, 64.39),
        (55.41, 70.0),
        (49.54, 75.61),
        (8.78, 75.61),
        (3.43, 70.0),
    ],
];

fn seven_seg_pt(p: (f64, f64), size: i64) -> Pt {
    if size == 2 {
        return Pt::new(p.0, p.1);
    }
    let s = (2 + size) as f32 / 4.0;
    let xoff = 70.0f32 - 70.0f32 * s;
    let yoff = 139.0f32 - 139.0f32 * s;
    Pt::new(
        (p.0 as f32 * s + p.1 as f32 * 0.0 + xoff) as f64,
        (p.0 as f32 * 0.0 + p.1 as f32 * s + yoff) as f64,
    )
}

fn seven_seg_int_pt(x: f32, y: f32, size: i64) -> Pt {
    if size == 2 {
        return Pt::new(x as f64, y as f64);
    }
    let s = (2 + size) as f32 / 4.0;
    let xoff = 70.0f32 - 70.0f32 * s;
    let yoff = 139.0f32 - 139.0f32 * s;
    Pt::new(
        (x * s + y * 0.0 + xoff) as i64 as f64,
        (x * 0.0 + y * s + yoff) as i64 as f64,
    )
}

fn draw_seven_seg(g: &mut GroupDraw, el: &DigElement, hex: bool) {
    let a = &el.attributes;
    let size = a.int_or("segSize", 2);
    let color = color_attr(a, "Color").unwrap_or((255, 0, 0, 255));
    let on = Style::fill_custom(color);
    let mut frame = Poly::new(true);
    for &p in SEVEN_FRAME {
        let q = seven_seg_pt(p, size);
        frame.add(q.x, q.y);
    }
    g.poly(frame, Style::normal());
    for poly in SEVEN_POLYS {
        let mut p = Poly::new(true);
        for &q in poly {
            let t = seven_seg_pt(q, size);
            p.add(t.x, t.y);
        }
        g.poly(p, on);
    }
    let d1 = seven_seg_int_pt(58.0, 127.0, size);
    let d2 = seven_seg_int_pt(66.0, 135.0, size);
    g.circle(d1, d2, on);
    if !hex && a.bool_or("commonCathode", false) {
        g.line(70.0, 139.0, 80.0, 139.0, Style::normal());
    }
}

fn draw_light_bulb(g: &mut GroupDraw, el: &DigElement) {
    let a = &el.attributes;
    let rad = ((SIZE - 2 * 2) * 707 / 1000) as f64;
    g.line(-rad, 20.0 - rad, rad, 20.0 + rad, Style::normal());
    g.line(-rad, 20.0 + rad, rad, 20.0 - rad, Style::normal());
    let label = a.label();
    g.text((30.0, 20.0), &label, Orient::LeftCenter, Style::normal());
    g.circle(Pt::new(-18.0, 2.0), Pt::new(18.0, 38.0), Style::normal());
}

fn draw_led(g: &mut GroupDraw, el: &DigElement) {
    let a = &el.attributes;
    let s = a.int_or("Size", 1);
    let size = if s > 0 { s * 15 } else { SIZE2 };
    let color = color_attr(a, "Color").unwrap_or((255, 0, 0, 255));
    let center = Pt::new((1 + size) as f64, 0.0);
    let radl = Pt::new(size as f64, size as f64);
    g.circle(center.sub(radl), center.add(radl), Style::filled());
    let rad = Pt::new((size - 2) as f64, (size - 2) as f64);
    g.circle(center.sub(rad), center.add(rad), Style::fill_custom(color));
    let label = a.label();
    g.text(
        ((2 * size + 15) as f64, 0.0),
        &label,
        Orient::LeftCenter,
        Style::normal(),
    );
}

fn draw_diode(g: &mut GroupDraw, el: &DigElement, forward: bool) {
    let a = &el.attributes;
    let style = if a.bool_or("Blown", false) {
        Style::dash()
    } else {
        Style::normal()
    };
    let mut p = Poly::new(true);
    if forward {
        p.add(-10.0, 1.0).add(10.0, 1.0).add(0.0, 19.0);
        g.poly(p, style);
        g.line(-10.0, 19.0, 10.0, 19.0, style);
    } else {
        p.add(-10.0, -19.0).add(10.0, -19.0).add(0.0, -1.0);
        g.poly(p, style);
        g.line(-10.0, -1.0, 10.0, -1.0, style);
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum FetKind {
    N,
    P,
    FgN,
    FgP,
}

fn draw_fet(g: &mut GroupDraw, el: &DigElement, kind: FetKind) {
    let a = &el.attributes;
    let fg = matches!(kind, FetKind::FgN | FetKind::FgP);
    let x_offs = if fg { SIZE2 + 1 } else { SIZE2 - 2 };
    let gap = SIZE2 / 2;
    let mut p = Poly::new(false);
    p.add(SIZE as f64, 0.0)
        .add(x_offs as f64, 0.0)
        .add(x_offs as f64, (SIZE2 - gap) as f64);
    g.poly(p, Style::normal());
    let mut p = Poly::new(false);
    p.add(SIZE as f64, (SIZE * 2) as f64)
        .add(x_offs as f64, (SIZE * 2) as f64)
        .add(x_offs as f64, (SIZE * 2 - SIZE2 + gap) as f64);
    g.poly(p, Style::normal());
    g.line(
        x_offs as f64,
        (SIZE2 + gap) as f64,
        x_offs as f64,
        (SIZE + SIZE2 - gap) as f64,
        Style::normal(),
    );
    g.line(1.0, 0.0, 1.0, (SIZE * 2) as f64, Style::normal());
    let label = a.label();
    if !label.is_empty() {
        g.text(
            ((SIZE + SIZE2) as f64, (SIZE * 2) as f64),
            &label,
            Orient::LeftBottom,
            Style::shape_pin(),
        );
    }
    if fg {
        let style = if a.bool_or("Blown", false) {
            Style {
                thickness: 6.0,
                filled: false,
                custom: Some((255, 0, 0, 255)),
                ..Style::normal()
            }
        } else {
            Style::thin()
        };
        g.line(6.0, (2 * SIZE - 4) as f64, 6.0, 4.0, style);
    }
    match kind {
        FetKind::N => {
            g.line(
                (SIZE2 + 5) as f64,
                SIZE as f64,
                SIZE as f64,
                SIZE as f64,
                Style::thin(),
            );
            let mut t = Poly::new(true);
            t.add((SIZE2 + 2) as f64, SIZE as f64)
                .add((SIZE - SIZE2 / 3) as f64, (SIZE - SIZE2 / 4) as f64)
                .add((SIZE - SIZE2 / 3) as f64, (SIZE + SIZE2 / 4) as f64);
            g.poly(t, Style::thin_filled());
        }
        FetKind::P => {
            g.line(
                (SIZE2 - 2) as f64,
                SIZE as f64,
                (SIZE2 + 4) as f64,
                SIZE as f64,
                Style::thin(),
            );
            let mut t = Poly::new(true);
            t.add((SIZE - SIZE2 / 3 + 2) as f64, SIZE as f64)
                .add((SIZE2 + 4) as f64, (SIZE - SIZE2 / 4) as f64)
                .add((SIZE2 + 4) as f64, (SIZE + SIZE2 / 4) as f64);
            g.poly(t, Style::thin_filled());
        }
        FetKind::FgN => {
            g.line(
                (SIZE2 + 8) as f64,
                SIZE as f64,
                (SIZE + 3) as f64,
                SIZE as f64,
                Style::thin(),
            );
            let mut t = Poly::new(true);
            t.add((SIZE2 + 5) as f64, SIZE as f64)
                .add((SIZE - SIZE2 / 3 + 3) as f64, (SIZE - SIZE2 / 4) as f64)
                .add((SIZE - SIZE2 / 3 + 3) as f64, (SIZE + SIZE2 / 4) as f64);
            g.poly(t, Style::thin_filled());
        }
        FetKind::FgP => {
            g.line(
                (SIZE2 + 1) as f64,
                SIZE as f64,
                (SIZE2 + 7) as f64,
                SIZE as f64,
                Style::thin(),
            );
            let mut t = Poly::new(true);
            t.add((SIZE - SIZE2 / 3 + 5) as f64, SIZE as f64)
                .add((SIZE2 + 7) as f64, (SIZE - SIZE2 / 4) as f64)
                .add((SIZE2 + 7) as f64, (SIZE + SIZE2 / 4) as f64);
            g.poly(t, Style::thin_filled());
        }
    }
}

fn draw_delay(g: &mut GroupDraw) {
    let mut p = Poly::new(true);
    p.add(1.0, -SIZE2 as f64)
        .add((SIZE * 2 - 1) as f64, -SIZE2 as f64)
        .add((SIZE * 2 - 1) as f64, SIZE2 as f64)
        .add(1.0, SIZE2 as f64);
    g.poly(p, Style::normal());
    g.line(
        SIZE2 as f64,
        0.0,
        (SIZE * 2 - SIZE2) as f64,
        0.0,
        Style::thin(),
    );
    let bar = SIZE2 / 2;
    g.line(
        SIZE2 as f64,
        bar as f64,
        SIZE2 as f64,
        -bar as f64,
        Style::thin(),
    );
    g.line(
        (SIZE * 2 - SIZE2) as f64,
        bar as f64,
        (SIZE * 2 - SIZE2) as f64,
        -bar as f64,
        Style::thin(),
    );
}

fn draw_driver(g: &mut GroupDraw, el: &DigElement, inverted_input: bool) {
    let a = &el.attributes;
    let bottom = a.bool_or("flipSelPos", false);
    let inverted_output = a.bool_or("invertDriverOutput", false);
    let mut p = Poly::new(true);
    p.add((-SIZE + 1) as f64, (-SIZE2 - 2) as f64)
        .add((SIZE - 1) as f64, 0.0)
        .add((-SIZE + 1) as f64, (SIZE2 + 2) as f64);
    g.poly(p, Style::normal());
    if bottom {
        if inverted_input {
            g.circle(
                Pt::new((-SIZE2 + 4) as f64, SIZE as f64),
                Pt::new((SIZE2 - 4) as f64, 8.0),
                Style::normal(),
            );
        } else {
            g.line(0.0, SIZE as f64, 0.0, 7.0, Style::normal());
        }
    } else if inverted_input {
        g.circle(
            Pt::new((-SIZE2 + 4) as f64, -SIZE as f64),
            Pt::new((SIZE2 - 4) as f64, -8.0),
            Style::normal(),
        );
    } else {
        g.line(0.0, -SIZE as f64, 0.0, -7.0, Style::normal());
    }
    if inverted_output {
        g.circle(
            Pt::new((SIZE + 1) as f64, (4 - SIZE2) as f64),
            Pt::new((SIZE + 1 + (SIZE2 - 4) * 2) as f64, (SIZE2 - 4) as f64),
            Style::normal(),
        );
        g.line(
            (SIZE + 1 + (SIZE2 - 4) * 2) as f64,
            0.0,
            (SIZE * 2) as f64,
            0.0,
            Style::normal(),
        );
    }
}

fn draw_fuse(g: &mut GroupDraw, el: &DigElement) {
    let blown = el.attributes.bool_or("Blown", false);
    let bez = 3.0;
    if blown {
        let mut p = Poly::new(false);
        p.add(0.0, 0.0)
            .curve(Pt::new(0.0, -bez), Pt::new(2.0, -5.0), Pt::new(5.0, -5.0));
        g.poly(p, Style::thin());
        let mut p = Poly::new(false);
        p.add(15.0, 5.0)
            .curve(Pt::new(18.0, 5.0), Pt::new(20.0, 2.0), Pt::new(20.0, 0.0));
        g.poly(p, Style::thin());
    } else {
        let mut p = Poly::new(false);
        p.add(0.0, 0.0)
            .curve(Pt::new(0.0, -bez), Pt::new(2.0, -5.0), Pt::new(5.0, -5.0))
            .curve(Pt::new(8.0, -5.0), Pt::new(10.0, -2.0), Pt::new(10.0, 0.0))
            .curve(Pt::new(10.0, 3.0), Pt::new(12.0, 5.0), Pt::new(15.0, 5.0))
            .curve(Pt::new(18.0, 5.0), Pt::new(20.0, 2.0), Pt::new(20.0, 0.0));
        g.poly(p, Style::thin());
    }
}

fn draw_break(g: &mut GroupDraw, el: &DigElement) {
    let a = &el.attributes;
    let enabled = a.bool_or("enabled", true);
    let style = if enabled {
        Style::normal()
    } else {
        Style::disabled()
    };
    let center = Pt::new(17.0, 0.0);
    let rad = Pt::new(15.0, 15.0);
    g.circle(center.sub(rad), center.add(rad), style);
    g.line(10.0, 7.0, 24.0, -7.0, style);
    g.line(10.0, -7.0, 24.0, 7.0, style);
    let label = a.label();
    g.text((45.0, 0.0), &label, Orient::LeftCenter, style);
}

fn draw_reset(g: &mut GroupDraw, el: &DigElement) {
    let a = &el.attributes;
    let inv_out = a.bool_or("invertOutput", true);
    let x = if inv_out { -19.0 } else { 0.0 };
    if inv_out {
        g.circle(Pt::new(-19.0, -9.0), Pt::new(-1.0, 9.0), Style::normal());
    }
    let mut p = Poly::new(true);
    p.add(x - 32.0, -15.0)
        .add(x - 2.0, -15.0)
        .add(x - 2.0, 15.0)
        .add(x - 32.0, 15.0);
    g.poly(p, Style::normal());
    g.text((x - 28.0, -13.0), "R", Orient::LeftTop, Style::shape_pin());
    let label = a.label();
    g.text(
        (x - 45.0, 0.0),
        &label,
        Orient::RightCenter,
        Style::normal(),
    );
}

fn draw_trans_gate(g: &mut GroupDraw) {
    let mut top = Poly::new(true);
    top.add(0.0, 0.0)
        .add(0.0, -SIZE as f64)
        .add((SIZE * 2) as f64, 0.0)
        .add((SIZE * 2) as f64, -SIZE as f64)
        .add(0.0, 0.0);
    g.poly(top, Style::normal());
    let mut bottom = Poly::new(true);
    bottom
        .add(0.0, 0.0)
        .add(0.0, SIZE as f64)
        .add((SIZE * 2) as f64, 0.0)
        .add((SIZE * 2) as f64, SIZE as f64)
        .add(0.0, 0.0);
    g.poly(bottom, Style::normal());
    g.line(
        SIZE as f64,
        -SIZE as f64,
        SIZE as f64,
        -SIZE2 as f64,
        Style::normal(),
    );
    g.circle(
        Pt::new((SIZE - 4) as f64, (SIZE - 5 - 4) as f64),
        Pt::new((SIZE + 4) as f64, (SIZE - 5 + 4) as f64),
        Style::normal(),
    );
}

fn draw_data(g: &mut GroupDraw) {
    let text_width = 32i64;
    let size = 25i64;
    let sep = 10i64;
    let border = 10i64;
    let sep2 = 5i64;
    let signals = 3i64;
    let data_area_width = size * 2;
    let y_text_offs = 12i64;
    let mut y = border;
    for name in ["A", "B", "C"] {
        g.text(
            ((text_width - 2) as f64, (y + y_text_offs) as f64),
            name,
            Orient::RightCenter,
            Style::normal(),
        );
        g.line(
            text_width as f64,
            (y - sep2) as f64,
            (text_width + data_area_width) as f64,
            (y - sep2) as f64,
            Style::dash(),
        );
        y += size + sep;
    }
    g.line(
        text_width as f64,
        (y - sep2) as f64,
        (text_width + data_area_width) as f64,
        (y - sep2) as f64,
        Style::dash(),
    );
    let rows: [[i64; 3]; 2] = [[0, 0, 0], [0, 1, 0]];
    let max = [0i64, 1, 0];
    let mut last_y = [0i64; 3];
    let mut last_value = [0i64; 3];
    let mut first = true;
    let mut pos = 0i64;
    for row in rows {
        let mut x1 = pos + text_width;
        let mut x2 = pos + text_width + size;
        if x2 > text_width && x1 < text_width + data_area_width {
            if x1 < text_width {
                x1 = text_width;
            }
            if x2 > text_width + data_area_width {
                x2 = text_width + data_area_width;
            }
            g.line(
                x1 as f64,
                (border - sep2) as f64,
                x1 as f64,
                ((size + sep) * signals + border - sep2) as f64,
                Style::dash(),
            );
            let mut y = border;
            for i in 0..3 {
                let width = if max[i] == 0 { 1 } else { max[i] };
                let value = row[i];
                let ry = size - (size * value) / width;
                g.line(
                    x1 as f64,
                    (y + ry) as f64,
                    x2 as f64,
                    (y + ry) as f64,
                    Style::normal(),
                );
                if !first && ry != last_y[i] {
                    g.line(
                        x1 as f64,
                        (y + last_y[i]) as f64,
                        x1 as f64,
                        (y + ry) as f64,
                        Style::normal(),
                    );
                }
                if !first && value != last_value[i] && (ry - last_y[i]).abs() < sep2 {
                    g.line(
                        x1 as f64,
                        (y + ry - sep2) as f64,
                        x1 as f64,
                        (y + ry + sep2) as f64,
                        Style::normal(),
                    );
                }
                last_y[i] = ry;
                last_value[i] = value;
                y += size + sep;
            }
            first = false;
        }
        pos += size;
    }
    g.line(
        (text_width + data_area_width) as f64,
        (border - sep2) as f64,
        (text_width + data_area_width) as f64,
        ((size + sep) * signals + border - sep2) as f64,
        Style::dash(),
    );
}

fn draw_dil_shape(g: &mut GroupDraw, el: &DigElement, child: &CircuitData, ports: &pins::Ports) {
    let info = pins::dil_info(child, ports);
    let short = custom_short_name(el.element_name.as_str(), child);
    let label = el.attributes.label();
    let dp = 2 * SIZE;
    let pin = dp / 4;
    let x = info.width * SIZE;
    let h = (info.pin_count / 2) * dp - SIZE;
    let get_text = |i: i64| -> String { info.names.get(&i).cloned().unwrap_or_default() };
    for i in 0..info.pin_count / 2 {
        let y = i * dp;
        let mut p = Poly::new(false);
        p.add(pin as f64, (y - pin) as f64)
            .add(2.0, (y - pin) as f64)
            .add(2.0, (y + pin) as f64)
            .add(pin as f64, (y + pin) as f64);
        g.poly(p, Style::normal());
        g.text(
            ((pin + SIZE2 / 2) as f64, y as f64),
            &get_text(i + 1),
            Orient::LeftCenter,
            Style::shape_pin(),
        );
        let mut p = Poly::new(false);
        p.add((x - pin) as f64, (y - pin) as f64)
            .add((x - 2) as f64, (y - pin) as f64)
            .add((x - 2) as f64, (y + pin) as f64)
            .add((x - pin) as f64, (y + pin) as f64);
        g.poly(p, Style::normal());
        g.text(
            ((x - pin - SIZE2 / 2) as f64, y as f64),
            &get_text(info.pin_count - i),
            Orient::RightCenter,
            Style::shape_pin(),
        );
    }
    let rad = 10i64;
    let bez = 6i64;
    let mut body = Poly::new(true);
    body.add(pin as f64, (-SIZE) as f64)
        .add((x / 2 - rad) as f64, (-SIZE) as f64)
        .curve(
            Pt::new((x / 2 - rad) as f64, (-SIZE + bez) as f64),
            Pt::new((x / 2 - bez) as f64, (-SIZE + rad) as f64),
            Pt::new((x / 2) as f64, (-SIZE + rad) as f64),
        )
        .curve(
            Pt::new((x / 2 + bez) as f64, (-SIZE + rad) as f64),
            Pt::new((x / 2 + rad) as f64, (-SIZE + bez) as f64),
            Pt::new((x / 2 + rad) as f64, (-SIZE) as f64),
        )
        .add((x - pin) as f64, (-SIZE) as f64)
        .add((x - pin) as f64, h as f64)
        .add(pin as f64, h as f64);
    g.poly(body, Style::normal());
    g.text_dir(
        Pt::new((x / 2) as f64, SIZE2 as f64),
        Pt::new((x / 2) as f64, (SIZE * 2) as f64),
        &short,
        Orient::LeftCenter,
        Style::normal().derive_font(24.0, true),
    );
    if !label.is_empty() {
        g.text(
            ((x / 2) as f64, (h + SIZE2) as f64),
            &label,
            Orient::CenterTop,
            Style::normal().derive_font(24.0, true),
        );
    }
}

fn draw_layout_shape(g: &mut GroupDraw, el: &DigElement, child: &CircuitData, ports: &pins::Ports) {
    let Ok(info) = pins::layout_info(el, child, ports) else {
        return;
    };
    let bg = color_attr(&child.attributes, "backgroundColor").unwrap_or((255, 255, 180, 200));
    let mut poly = Poly::new(true);
    poly.add(0.0, 0.0)
        .add((info.width * SIZE) as f64, 0.0)
        .add((info.width * SIZE) as f64, (info.height * SIZE) as f64)
        .add(0.0, (info.height * SIZE) as f64);
    g.poly(poly.clone(), Style::fill_custom(bg));
    g.poly(poly, Style::normal());
    let cx = (info.width * SIZE / 2) as f64;
    if info.bottom.is_empty() {
        g.text(
            (cx, (info.height * SIZE + 4) as f64),
            &info.name,
            Orient::CenterTop,
            Style::shape_pin(),
        );
    } else if info.top.is_empty() {
        g.text(
            (cx, -4.0),
            &info.name,
            Orient::CenterBottom,
            Style::shape_pin(),
        );
    } else {
        g.text(
            (cx, (info.height * SIZE / 2) as f64),
            &info.name,
            Orient::CenterCenter,
            Style::shape_pin(),
        );
    }
    for p in &info.left {
        g.text(
            ((p.pos.0 + 4) as f64, p.pos.1 as f64),
            &p.label,
            Orient::LeftCenter,
            Style::shape_pin(),
        );
    }
    for p in &info.right {
        g.text(
            ((p.pos.0 - 4) as f64, p.pos.1 as f64),
            &p.label,
            Orient::RightCenter,
            Style::shape_pin(),
        );
    }
    for p in &info.top {
        g.text_dir(
            Pt::new(p.pos.0 as f64, (p.pos.1 + 4) as f64),
            Pt::new(p.pos.0 as f64, (p.pos.1 + 3) as f64),
            &p.label,
            Orient::RightCenter,
            Style::shape_pin(),
        );
    }
    for p in &info.bottom {
        g.text_dir(
            Pt::new(p.pos.0 as f64, (p.pos.1 - 4) as f64),
            Pt::new(p.pos.0 as f64, (p.pos.1 - 3) as f64),
            &p.label,
            Orient::RightCenter,
            Style::shape_pin(),
        );
    }
}

fn draw_bus_splitter(g: &mut GroupDraw, el: &DigElement) {
    let a = &el.attributes;
    let (inputs, outputs) = split_pins(el);
    let spreading = a
        .int_or("splitterSpreading", a.int_or("spreading", 1))
        .max(1);
    let max_pins = (inputs.len() + 1).max(outputs.len().saturating_sub(1));
    let length = ((max_pins as i64 - 1).max(0) * spreading * SIZE + 2) as f64;
    if let Some(out0) = outputs.first() {
        g.text(
            (-2.0, -3.0),
            out0,
            Orient::RightBottom,
            Style::shape_splitter(),
        );
        g.line(0.0, 0.0, SIZE2 as f64, 0.0, Style::normal());
    }
    if let Some(in0) = inputs.first() {
        g.text(
            (-2.0, (SIZE - 3) as f64),
            in0,
            Orient::RightBottom,
            Style::shape_splitter(),
        );
        g.line(0.0, SIZE as f64, SIZE2 as f64, SIZE as f64, Style::normal());
    }
    for (i, name) in outputs.iter().skip(1).enumerate() {
        let y = (i as i64 * spreading * SIZE) as f64;
        g.text(
            ((SIZE + 2) as f64, y - 3.0),
            name,
            Orient::LeftBottom,
            Style::shape_splitter(),
        );
        g.line(SIZE as f64, y, SIZE2 as f64, y, Style::normal());
    }
    let mut p = Poly::new(true);
    p.add((SIZE2 - 2) as f64, -2.0)
        .add((SIZE2 + 2) as f64, -2.0)
        .add((SIZE2 + 2) as f64, length)
        .add((SIZE2 - 2) as f64, length);
    g.poly(p, Style::filled());
}

fn draw_element(el: &DigElement, opts: &SvgOptions, lib: &Library) -> Vec<Prim> {
    let xf = Xf {
        origin: Pt::new(el.pos.0 as f64, el.pos.1 as f64),
        rot: el.attributes.rotation(),
        mirror: el.attributes.mirror(),
    };
    let mut g = GroupDraw::new(xf);
    let name = el.element_name.as_str();
    let mut sub_pins: Option<Vec<pins::ElemPin>> = None;
    match name {
        "And" | "NAnd" | "Or" | "NOr" | "XOr" | "XNOr" | "Not" => draw_gate(&mut g, el, opts),
        "In" => draw_input(&mut g, el, opts),
        "Out" => draw_output(&mut g, el, opts),
        "LED" => draw_led(&mut g, el),
        "LightBulb" => draw_light_bulb(&mut g, el),
        "Seven-Seg" => draw_seven_seg(&mut g, el, false),
        "Seven-Seg-Hex" => draw_seven_seg(&mut g, el, true),
        "Diode" | "DiodeBackward" => draw_diode(&mut g, el, false),
        "DiodeForward" => draw_diode(&mut g, el, true),
        "NFET" => draw_fet(&mut g, el, FetKind::N),
        "PFET" => draw_fet(&mut g, el, FetKind::P),
        "FGNFET" => draw_fet(&mut g, el, FetKind::FgN),
        "FGPFET" => draw_fet(&mut g, el, FetKind::FgP),
        "Delay" => draw_delay(&mut g),
        "Data" => draw_data(&mut g),
        "Driver" => draw_driver(&mut g, el, false),
        "DriverInvSel" => draw_driver(&mut g, el, true),
        "Fuse" => draw_fuse(&mut g, el),
        "Break" => draw_break(&mut g, el),
        "Reset" => draw_reset(&mut g, el),
        "TransGate" => draw_trans_gate(&mut g),
        "Clock" => draw_clock(&mut g, el, opts),
        "Const" => draw_const(&mut g, el),
        "Ground" => draw_ground(&mut g, el),
        "VDD" => draw_vdd(&mut g, el),
        "PullUp" => draw_pullup(&mut g),
        "PullDown" => draw_pulldown(&mut g),
        "Tunnel" => draw_tunnel(&mut g, el),
        "TestCase" | "Testcase" => draw_testcase(&mut g, el, opts),
        "Rectangle" => draw_rect(&mut g, el),
        "Text" => draw_text(&mut g, el),
        "Probe" => draw_probe(&mut g, el),
        "Switch" => draw_switch(&mut g, el),
        "Splitter" => draw_splitter(&mut g, el),
        "BusSplitter" => draw_bus_splitter(&mut g, el),
        "Decoder" | "Demultiplexer" => draw_demuxer_shape(&mut g, el),
        "Multiplexer" => draw_muxer_shape(&mut g, el),
        _ => {
            let inv = el.attributes.inverter_config();
            let label = attr_label(&el.attributes);
            let child = if name.ends_with(".dig") || lib.resolve(name).is_some() {
                lib.load(name).ok()
            } else {
                None
            };
            if let Some(child) = child {
                let ports = pins::subcircuit_ports(&child).ok();
                if let Some(ports) = ports.as_ref() {
                    sub_pins = pins::custom_element_pins(el, &child, ports).ok();
                }
                let st = custom_shape_type(el, &child);
                let has_custom_drawables = child
                    .attributes
                    .get("customShape")
                    .and_then(|s| find_child(s, "drawables"))
                    .map(|d| !d.children().is_empty())
                    .unwrap_or(false);
                let has_custom_pins = child
                    .attributes
                    .get("customShape")
                    .and_then(|s| find_child(s, "pins"))
                    .map(|p| !p.children().is_empty())
                    .unwrap_or(false);
                if st == "CUSTOM" && (has_custom_drawables || has_custom_pins) {
                    draw_custom_shape(&mut g, el, &child);
                    draw_custom_shape_labels(&mut g, el, &child, ports.as_ref());
                } else if st == "DIL" {
                    if let Some(ports) = ports.as_ref() {
                        draw_dil_shape(&mut g, el, &child, ports);
                        if let Some(sp) = sub_pins.as_mut() {
                            let info = pins::dil_info(&child, ports);
                            let mut num_of: std::collections::HashMap<&str, i64> =
                                std::collections::HashMap::new();
                            for (n, pname) in &info.names {
                                num_of.insert(pname.as_str(), *n);
                            }
                            sp.sort_by_key(|p| num_of.get(p.name.as_str()).copied().unwrap_or(0));
                        }
                    }
                } else if st == "LAYOUT" {
                    if let Some(ports) = ports.as_ref() {
                        draw_layout_shape(&mut g, el, &child, ports);
                    }
                } else {
                    let short = custom_short_name(name, &child);
                    let bg = color_attr(&child.attributes, "backgroundColor")
                        .unwrap_or((255, 255, 180, 200));
                    let sub_width = child.attributes.int_or("Width", 3);
                    let (inputs, outputs) = match ports.as_ref() {
                        Some(p) => (
                            p.inputs.iter().map(|x| x.name.clone()).collect::<Vec<_>>(),
                            p.outputs.iter().map(|x| x.name.clone()).collect::<Vec<_>>(),
                        ),
                        None => split_pins(el),
                    };
                    let clock_pins: Vec<String> = ports
                        .as_ref()
                        .map(|p| {
                            p.inputs
                                .iter()
                                .filter(|x| x.is_clock)
                                .map(|x| x.name.clone())
                                .collect()
                        })
                        .unwrap_or_default();
                    draw_generic_shape(
                        &mut g,
                        &short,
                        &inputs,
                        &outputs,
                        &label,
                        true,
                        sub_width,
                        false,
                        false,
                        &inv,
                        SIZE2 + MAXLINETHICK as i64,
                        None,
                        &clock_pins,
                        Some(bg),
                    );
                }
            } else {
                let (inputs, outputs) = split_pins(el);
                let width = el.attributes.int_or("Width", 3);
                draw_generic_shape(
                    &mut g,
                    short_name(name),
                    &inputs,
                    &outputs,
                    &label,
                    true,
                    width,
                    false,
                    false,
                    &inv,
                    SIZE2,
                    Some(el),
                    &[],
                    None,
                );
            }
        }
    }
    // Pin markers (VisualElement.drawShape)
    if !opts.no_pin_marker {
        let marker_pins = match sub_pins {
            Some(p) => Some(p),
            None => pins::element_pins(el).ok(),
        };
        if let Some(pins) = marker_pins {
            for p in pins {
                let c = Pt::new(p.pos.0 as f64, p.pos.1 as f64);
                let style = match p.dir {
                    PinDir::Input => Style::wire(),
                    PinDir::Output | PinDir::Both => Style::wire_out(),
                };
                g.prims.push(Prim::Circle {
                    p1: c.add(Pt::new(-2.0, -2.0)),
                    p2: c.add(Pt::new(2.0, 2.0)),
                    style,
                });
            }
        }
    }
    g.prims
}

fn build_draw(data: &CircuitData, opts: &SvgOptions, lib: &Library) -> CircuitDraw {
    let mut groups: Vec<Vec<Prim>> = Vec::new();
    // Dots (DotCreator): count endpoint occurrences, dot belongs to the first
    // wire that encountered the point, only when count > 2.
    let mut counts: std::collections::HashMap<(i64, i64), (usize, usize)> =
        std::collections::HashMap::new();
    for (wi, w) in data.wires.iter().enumerate() {
        for pt in [w.p1, w.p2] {
            counts.entry(pt).and_modify(|e| e.1 += 1).or_insert((wi, 1));
        }
    }
    let mut wire_dots: Vec<(bool, bool)> = vec![(false, false); data.wires.len()];
    for (pt, (wi, count)) in &counts {
        if *count > 2 {
            let w = &data.wires[*wi];
            if w.p1 == *pt {
                wire_dots[*wi].0 = true;
            } else if w.p2 == *pt {
                wire_dots[*wi].1 = true;
            }
        }
    }
    let mut wire_group = Vec::new();
    for (wi, w) in data.wires.iter().enumerate() {
        let p1 = Pt::new(w.p1.0 as f64, w.p1.1 as f64);
        let p2 = Pt::new(w.p2.0 as f64, w.p2.1 as f64);
        wire_group.push(Prim::Line {
            p1,
            p2,
            style: Style::wire(),
        });
        let (d1, d2) = wire_dots[wi];
        let r = 4.0;
        if d1 {
            wire_group.push(Prim::Circle {
                p1: p1.add(Pt::new(-r, -r)),
                p2: p1.add(Pt::new(r, r)),
                style: Style::wire(),
            });
        }
        if d2 {
            wire_group.push(Prim::Circle {
                p1: p2.add(Pt::new(-r, -r)),
                p2: p2.add(Pt::new(r, r)),
                style: Style::wire(),
            });
        }
    }
    groups.push(wire_group);
    for el in &data.elements {
        groups.push(draw_element(el, opts, lib));
    }
    CircuitDraw { groups }
}

// ---------------------------------------------------------------------------
// SVG serialization
// ---------------------------------------------------------------------------

fn path_num(f: f64) -> String {
    if f == f.round() {
        format!("{}", f.round() as i64)
    } else {
        java_float(f as f32)
    }
}

fn path_str(p: Pt) -> String {
    format!("{},{}", path_num(p.x), path_num(p.y))
}

fn java_float(f: f32) -> String {
    if f.is_finite() && f == f.trunc() {
        format!("{:.1}", f)
    } else {
        format!("{}", f)
    }
}

fn java_float64(f: f64) -> String {
    if f.is_finite() && f == f.trunc() {
        format!("{:.1}", f)
    } else {
        format!("{}", f)
    }
}

fn hex_color(c: (u8, u8, u8, u8)) -> String {
    let argb = ((c.3 as u32) << 24) | ((c.0 as u32) << 16) | ((c.1 as u32) << 8) | c.2 as u32;
    let s = format!("{argb:x}");
    if s.len() >= 2 {
        format!("#{}", &s[2..])
    } else {
        format!("#{s}")
    }
}

fn stroke_width(style: &Style, opts: &SvgOptions) -> f64 {
    if opts.thinner_lines {
        style.thickness as f64 * 0.7
    } else {
        style.thickness as f64
    }
}

fn write_polygon(out: &mut String, p: &Poly, style: &Style, opts: &SvgOptions) {
    out.push_str(&format!("<path d=\"{}\"", p.to_path_string()));
    if let Some(d) = style.dash {
        out.push_str(&format!(
            " stroke-dasharray=\"{},{}\"",
            java_float(d[0]),
            java_float(d[1])
        ));
    }
    if p.even_odd && style.filled {
        out.push_str(" fill-rule=\"evenodd\"");
    }
    let color = hex_color(style.color(opts));
    let raw = style.color(opts);
    let sw = stroke_width(style, opts);
    if style.filled && p.closed && !opts.no_shape_filling {
        let op = raw.3 as f64 / 255.0;
        out.push_str(&format!(
            " stroke=\"{color}\" stroke-width=\"{}\" fill=\"{color}\" fill-opacity=\"{}\"/>\n",
            java_float64(sw),
            java_float64(op)
        ));
    } else {
        let mut sw = sw;
        if sw == 0.0 {
            sw = stroke_width(&Style::thin(), opts);
        }
        out.push_str(&format!(
            " stroke=\"{color}\" stroke-width=\"{}\" fill=\"none\"/>\n",
            java_float64(sw)
        ));
    }
}

fn write_circle(out: &mut String, p1: Pt, p2: Pt, style: &Style, opts: &SvgOptions) {
    let c = p1.add(p2).div(2.0);
    let r = (p2.sub(p1).x).abs() / 2.0;
    let color = hex_color(style.color(opts));
    let sw = java_float64(stroke_width(style, opts));
    if style.filled {
        out.push_str(&format!(
            "<circle cx=\"{}\" cy=\"{}\" r=\"{}\" stroke=\"{color}\" stroke-width=\"{sw}\" fill=\"{color}\" />\n",
            java_float(c.x as f32),
            java_float(c.y as f32),
            java_float(r as f32)
        ));
    } else {
        out.push_str(&format!(
            "<circle cx=\"{}\" cy=\"{}\" r=\"{}\" stroke=\"{color}\" stroke-width=\"{sw}\" fill=\"none\"",
            java_float(c.x as f32),
            java_float(c.y as f32),
            java_float(r as f32)
        ));
        if let Some(d) = style.dash {
            out.push_str(&format!(
                " stroke-dasharray=\"{},{}\"",
                java_float(d[0]),
                java_float(d[1])
            ));
        }
        out.push_str(" />\n");
    }
}

#[allow(clippy::too_many_arguments)]
fn write_text(
    out: &mut String,
    p1: Pt,
    p2: Pt,
    p3: Pt,
    text: &str,
    mut orient: Orient,
    style: &Style,
    opts: &SvgOptions,
) {
    if text.is_empty() {
        return;
    }
    let formatted = if opts.latex {
        format_text_for_latex(text, style, opts)
    } else {
        format_text_for_svg(text, style)
    };
    let mut rotate = false;
    if p1.y == p2.y {
        if p1.x > p2.x {
            orient = orient.rot(2);
        }
    } else {
        if p1.y < p2.y {
            orient = orient.rot(2);
        } else {
            orient = orient.rot(0);
        }
        rotate = true;
    }
    let mut p = p1;
    let oy = mirror_y_orientation(orient, p1, p2, p3);
    let fs = style.font_size;
    match oy {
        1 => p = p.add(Pt::new(0.0, (fs / 2.0 - fs / 8.0) as f64)),
        2 => p = p.add(Pt::new(0.0, (fs * 3.0 / 4.0) as f64)),
        _ => {}
    }
    let anchor = match orient.xy().0 {
        1 => "middle",
        2 => "end",
        _ => "start",
    };
    let color = hex_color(style.color(opts));
    let fs_str = if fs == fs.round() {
        format!("{}", fs as i64)
    } else {
        format!("{}", fs)
    };
    if rotate {
        out.push_str(&format!(
            "<text text-anchor=\"{anchor}\" x=\"{}\" y=\"{}\" fill=\"{color}\" style=\"font-size:{fs_str}px\" transform=\"rotate(-90,{},{})\" >{formatted}</text>\n",
            java_float(p.x as f32),
            java_float(p.y as f32),
            java_float(p1.x as f32),
            java_float(p1.y as f32)
        ));
    } else {
        out.push_str(&format!(
            "<text text-anchor=\"{anchor}\" x=\"{}\" y=\"{}\" fill=\"{color}\" style=\"font-size:{fs_str}px\">{formatted}</text>\n",
            java_float(p.x as f32),
            java_float(p.y as f32)
        ));
    }
}

fn export_svg_impl(
    data: &CircuitData,
    lib: &Library,
    opts: &SvgOptions,
    source: Option<&str>,
    margin: f64,
    pixel_size: bool,
) -> Result<(String, u32, u32), String> {
    let draw = build_draw(data, opts, lib);
    let Some((min, max)) = compute_minmax(&draw.groups) else {
        return Err("Circuit contains no components!".to_string());
    };
    let width = (max.0 - min.0) as f64 + margin * 2.0;
    let height = (max.1 - min.1) as f64 + margin * 2.0;
    let width_px = width.round().max(1.0) as u32;
    let height_px = height.round().max(1.0) as u32;
    let mut out = String::new();
    out.push_str("<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"no\"?>\n");
    out.push_str("<!-- Created with Digital by H.Neemann -->\n");
    out.push_str("<!-- created: Digital-RS -->\n");
    if let Some(src) = source {
        out.push_str(&format!("<!-- source: {src} -->\n"));
    }
    out.push('\n');
    out.push_str("<svg\n");
    out.push_str("   xmlns:svg=\"http://www.w3.org/2000/svg\"\n");
    out.push_str("   xmlns=\"http://www.w3.org/2000/svg\"\n");
    if pixel_size {
        out.push_str(&format!("   width=\"{width_px}\"\n"));
        out.push_str(&format!("   height=\"{height_px}\"\n"));
    } else {
        out.push_str(&format!(
            "   width=\"{}mm\"\n",
            java_float((width * 15.0 / 100.0) as f32)
        ));
        out.push_str(&format!(
            "   height=\"{}mm\"\n",
            java_float((height * 15.0 / 100.0) as f32)
        ));
    }
    out.push_str(&format!(
        "   viewBox=\"{} {} {} {}\">\n",
        min.0 - margin as i64,
        min.1 - margin as i64,
        width.round() as i64,
        height.round() as i64
    ));
    out.push_str("<g stroke-linecap=\"square\">\n");

    // Pass 2: merged lines
    for (poly, style) in collect_lines(&draw.groups) {
        write_polygon(&mut out, &poly, &style, opts);
    }
    // Pass 3: groups without lines
    for group in &draw.groups {
        out.push_str("<g>\n");
        for prim in group {
            match prim {
                Prim::Line { .. } => {}
                Prim::Poly { poly, style } => write_polygon(&mut out, poly, style, opts),
                Prim::Circle { p1, p2, style } => write_circle(&mut out, *p1, *p2, style, opts),
                Prim::Text {
                    p1,
                    p2,
                    p3,
                    text,
                    orient,
                    style,
                } => write_text(&mut out, *p1, *p2, *p3, text, *orient, style, opts),
            }
        }
        out.push_str("</g>\n");
    }
    out.push_str("</g>\n");
    out.push_str("</svg>");
    Ok((out, width_px, height_px))
}

pub fn export_svg(
    data: &CircuitData,
    lib: &Library,
    opts: &SvgOptions,
    source: Option<&str>,
) -> Result<String, String> {
    export_svg_impl(data, lib, opts, source, MAXLINETHICK / 2.0, false).map(|(s, _, _)| s)
}

/// SVG variant used for PNG export: pixel dimensions and the 4 px margin of
/// Java `GraphicsImage` (`Style.MAXLINETHICK`).
pub fn export_svg_png(
    data: &CircuitData,
    lib: &Library,
    opts: &SvgOptions,
    source: Option<&str>,
) -> Result<(String, u32, u32), String> {
    export_svg_impl(data, lib, opts, source, MAXLINETHICK, true)
}
