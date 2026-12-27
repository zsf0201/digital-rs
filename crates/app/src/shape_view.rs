//! Custom shape editor view controller (EDIT-15 / EDIT-19).
//!
//! Edits a subcircuit's `customShape` attribute (drawables: poly / line /
//! circle / text, pins and the label holder) and emits the edited
//! [`CustomShapeData`] so the shell can write it back to the `.dig` file.
//!
//! The data model mirrors Java `CustomShapeDescription` and the XStream
//! layout used by `.dig` files:
//!
//! ```xml
//! <shape>
//!   <pins><entry><string>A</string><pin><pos x="0" y="0"/><showLabel>false</showLabel></pin></entry></pins>
//!   <drawables>
//!     <poly><poly path="M 0,0 L 80,0 Z" evenOdd="false"/><thickness>4</thickness>…</poly>
//!     <line><p1 …/><p2 …/><thickness>4</thickness><color>…</color></line>
//!     <circle><p1 …/><p2 …/><thickness>4</thickness><color>…</color><filled>false</filled></circle>
//!     <text><p1 …/><p2 …/><text>…</text><orientation>LEFTBOTTOM</orientation><size>18</size><color>…</color></text>
//!   </drawables>
//!   <label>…</label>
//! </shape>
//! ```
//!
//! `AttrValue` collapses leaf XML elements to [`AttrValue::Text`] when a
//! document is parsed, so [`CustomShapeData::from_attr`] accepts both parsed
//! and write-ready values. [`CustomShapeData::to_attr`] returns a write-ready
//! value whose leaf nodes are `Tagged { tag, text }` so the document writer
//! emits the original XStream tags (`<thickness>4</thickness>`,
//! `<showLabel>false</showLabel>`, …) instead of `<string>`.

use std::cell::RefCell;
use std::rc::Rc;

use digital_core::attrs::{AttrValue, Attrs};
use digital_formats::CircuitData;
use digital_ui::widgets::{self, ButtonSize, ButtonVariant, ControlState, space};
use digital_ui::{Language, Theme, format_placeholders, t};
use gpui::{
    App, BorderStyle, Bounds, ClickEvent, Context, CursorStyle, Div, ElementId, EventEmitter,
    FocusHandle, Focusable, Font, FontWeight, Hsla, IntoElement, KeyDownEvent, LineCap, LineJoin,
    ParentElement, PathBuilder, PathStyle, Pixels, Point, Render, Rgba, SharedString,
    StrokeOptions, TextRun, Window, canvas, div, font, point, prelude::*, px, quad, size,
    transparent_black,
};

use crate::skin;

/// Attribute key holding the custom shape description.
pub const CUSTOM_SHAPE_KEY: &str = "customShape";
/// Attribute key selecting the circuit shape type.
pub const SHAPE_TYPE_KEY: &str = "shapeType";
/// Shape type value that activates the custom shape.
pub const SHAPE_TYPE_CUSTOM: &str = "CUSTOM";

/// Overlay width as a multiple of `layout.palette_width`.
const SHAPE_WIDTH_SCALE: f32 = 1.9;
/// Overlay height in `layout.row` units.
const SHAPE_HEIGHT_ROWS: f32 = 24.0;
/// Extra width added to `layout.left_panel` for the editor sidebar.
const SIDEBAR_EXTRA: f32 = 140.0;
/// Preview canvas padding in logical pixels.
const PREVIEW_MARGIN: f32 = 24.0;
/// World grid step (matches Java `GenericShape.SIZE`).
const GRID_STEP: f32 = 20.0;
/// Every Nth grid line is drawn with the major grid token.
const GRID_MAJOR_EVERY: i64 = 5;
/// Arrow-key nudge step in world units.
const NUDGE_STEP: i64 = 20;
/// Hit radius around pins in logical pixels.
const PIN_HIT_RADIUS: f32 = 8.0;
/// Radius of the pin marker in logical pixels.
const PIN_MARKER_RADIUS: f32 = 4.0;
/// Maximum allowed stroke thickness.
const MAX_THICKNESS: i64 = 64;
/// Minimum allowed font size.
const MIN_FONT_SIZE: i64 = 1;
/// Maximum allowed font size.
const MAX_FONT_SIZE: i64 = 200;
/// Maximum length of an edited text buffer.
const MAX_EDIT_LEN: usize = 512;
/// Minimum preview scale.
const MIN_SCALE: f32 = 0.1;
/// Maximum preview scale.
const MAX_SCALE: f32 = 20.0;
/// Fallback bounds when the shape is empty.
const EMPTY_BOUNDS: (f32, f32, f32, f32) = (-20.0, -20.0, 100.0, 100.0);

// ---------------------------------------------------------------------------
// Data model
// ---------------------------------------------------------------------------

/// An sRGB colour with alpha, matching Java `java.awt.Color` serialization.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ShapeColor {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

impl ShapeColor {
    /// Opaque black (Java default for shape drawables).
    pub const BLACK: Self = Self {
        r: 0,
        g: 0,
        b: 0,
        a: 255,
    };
    /// Default colour for newly created text drawables (matches corpus text).
    pub const TEXT: Self = Self {
        r: 128,
        g: 128,
        b: 128,
        a: 255,
    };

    pub const fn new(r: u8, g: u8, b: u8, a: u8) -> Self {
        Self { r, g, b, a }
    }

    /// Parses `#RRGGBB` or `#RRGGBBAA` (the leading `#` is optional).
    pub fn from_hex(text: &str) -> Option<Self> {
        let hex = text.trim().trim_start_matches('#');
        if hex.len() != 6 && hex.len() != 8 {
            return None;
        }
        if !hex.chars().all(|c| c.is_ascii_hexdigit()) {
            return None;
        }
        let byte = |range: std::ops::Range<usize>| -> Option<u8> {
            u8::from_str_radix(hex.get(range)?, 16).ok()
        };
        Some(Self {
            r: byte(0..2)?,
            g: byte(2..4)?,
            b: byte(4..6)?,
            a: if hex.len() == 8 { byte(6..8)? } else { 255 },
        })
    }

    /// Formats as `#RRGGBB` (opaque) or `#RRGGBBAA` (translucent).
    pub fn to_hex(self) -> String {
        if self.a == 255 {
            format!("#{:02X}{:02X}{:02X}", self.r, self.g, self.b)
        } else {
            format!("#{:02X}{:02X}{:02X}{:02X}", self.r, self.g, self.b, self.a)
        }
    }

    /// Converts to a GPUI colour for canvas previews.
    pub fn to_rgba(self) -> Rgba {
        Rgba {
            r: self.r as f32 / 255.0,
            g: self.g as f32 / 255.0,
            b: self.b as f32 / 255.0,
            a: self.a as f32 / 255.0,
        }
    }

    /// Parses `<color><red>…</red><green>…</green><blue>…</blue><alpha>…</alpha></color>`.
    ///
    /// Parsed documents collapse the leaf elements to text nodes, so the four
    /// values are read positionally; write-ready tagged leaves are also
    /// accepted.
    pub fn from_attr(value: &AttrValue) -> Option<Self> {
        let children = value.children();
        if children.is_empty() {
            return None;
        }
        let mut channels = [0u8, 0, 0, 255];
        let names = ["red", "green", "blue", "alpha"];
        for (index, name) in names.iter().enumerate() {
            let child = children
                .iter()
                .find(|c| c.tag() == Some(*name))
                .or_else(|| children.get(index));
            if let Some(child) = child
                && let Ok(parsed) = child.as_text().trim().parse::<u8>()
            {
                channels[index] = parsed;
            }
        }
        Some(Self {
            r: channels[0],
            g: channels[1],
            b: channels[2],
            a: channels[3],
        })
    }

    /// Serializes as a write-ready `<color>` value.
    pub fn to_attr(self) -> AttrValue {
        AttrValue::Tagged {
            tag: "color".to_string(),
            attrs: Vec::new(),
            children: vec![
                leaf("red", self.r.to_string()),
                leaf("green", self.g.to_string()),
                leaf("blue", self.b.to_string()),
                leaf("alpha", self.a.to_string()),
            ],
            text: String::new(),
        }
    }
}

/// Text anchor orientation (Java `Orientation`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TextOrientation {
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

impl TextOrientation {
    /// All orientations in Java enum order.
    pub const ALL: [Self; 9] = [
        Self::LeftBottom,
        Self::CenterBottom,
        Self::RightBottom,
        Self::RightCenter,
        Self::RightTop,
        Self::CenterTop,
        Self::LeftTop,
        Self::LeftCenter,
        Self::CenterCenter,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::LeftBottom => "LEFTBOTTOM",
            Self::CenterBottom => "CENTERBOTTOM",
            Self::RightBottom => "RIGHTBOTTOM",
            Self::RightCenter => "RIGHTCENTER",
            Self::RightTop => "RIGHTTOP",
            Self::CenterTop => "CENTERTOP",
            Self::LeftTop => "LEFTTOP",
            Self::LeftCenter => "LEFTCENTER",
            Self::CenterCenter => "CENTERCENTER",
        }
    }

    #[allow(clippy::should_implement_trait)]
    pub fn from_str(text: &str) -> Option<Self> {
        let trimmed = text.trim();
        Self::ALL
            .into_iter()
            .find(|orientation| orientation.as_str().eq_ignore_ascii_case(trimmed))
    }

    /// Next orientation in enum order (wraps).
    pub fn next(self) -> Self {
        let index = Self::ALL.iter().position(|o| *o == self).unwrap_or(0);
        Self::ALL[(index + 1) % Self::ALL.len()]
    }

    /// Previous orientation in enum order (wraps).
    pub fn prev(self) -> Self {
        let index = Self::ALL.iter().position(|o| *o == self).unwrap_or(0);
        Self::ALL[(index + Self::ALL.len() - 1) % Self::ALL.len()]
    }

    /// Anchor fractions `(x, y)` in `0..=1` used for preview placement.
    pub fn anchor(self) -> (f32, f32) {
        match self {
            Self::LeftBottom => (0.0, 0.0),
            Self::CenterBottom => (0.5, 0.0),
            Self::RightBottom => (1.0, 0.0),
            Self::RightCenter => (1.0, 0.5),
            Self::RightTop => (1.0, 1.0),
            Self::CenterTop => (0.5, 1.0),
            Self::LeftTop => (0.0, 1.0),
            Self::LeftCenter => (0.0, 0.5),
            Self::CenterCenter => (0.5, 0.5),
        }
    }
}

/// A text holder used for both text drawables and the label holder.
#[derive(Clone, Debug, PartialEq)]
pub struct ShapeText {
    pub p1: (i64, i64),
    pub p2: (i64, i64),
    pub text: String,
    pub orientation: TextOrientation,
    pub size: i64,
    pub color: ShapeColor,
}

impl ShapeText {
    pub fn new(p1: (i64, i64), text: impl Into<String>) -> Self {
        Self {
            p1,
            p2: (p1.0 + 1, p1.1),
            text: text.into(),
            orientation: TextOrientation::LeftBottom,
            size: 18,
            color: ShapeColor::TEXT,
        }
    }

    /// Default label holder (Java `CustomShapeDescription.Builder.setLabel`).
    pub fn label() -> Self {
        Self {
            p1: (0, -20),
            p2: (1, -20),
            text: String::new(),
            orientation: TextOrientation::CenterBottom,
            size: 24,
            color: ShapeColor::BLACK,
        }
    }

    pub fn from_attr(value: &AttrValue) -> Self {
        let p1 = child_tag(value, "p1").map(pos_from_attr).unwrap_or((0, 0));
        let p2 = child_tag(value, "p2")
            .map(pos_from_attr)
            .unwrap_or((p1.0 + 1, p1.1));
        let text = child_tag(value, "text")
            .map(|c| c.as_text().to_string())
            .or_else(|| child_text_at(value, 2))
            .unwrap_or_default();
        let orientation = child_tag(value, "orientation")
            .map(|c| c.as_text().to_string())
            .or_else(|| child_text_at(value, 3))
            .and_then(|s| TextOrientation::from_str(&s))
            .unwrap_or_default();
        let size = child_tag(value, "size")
            .map(|c| c.as_text().to_string())
            .or_else(|| child_text_at(value, 4))
            .and_then(|s| s.trim().parse::<i64>().ok())
            .unwrap_or(18);
        let color = child_tag(value, "color")
            .and_then(ShapeColor::from_attr)
            .unwrap_or(ShapeColor::BLACK);
        Self {
            p1,
            p2,
            text,
            orientation,
            size,
            color,
        }
    }

    pub fn to_attr(&self, tag: &str) -> AttrValue {
        AttrValue::Tagged {
            tag: tag.to_string(),
            attrs: Vec::new(),
            children: vec![
                pos_attr("p1", self.p1),
                pos_attr("p2", self.p2),
                leaf("text", self.text.clone()),
                leaf("orientation", self.orientation.as_str()),
                leaf("size", self.size.to_string()),
                self.color.to_attr(),
            ],
            text: String::new(),
        }
    }

    /// Approximate bounding box `(min_x, min_y, max_x, max_y)` in world units.
    pub fn bounds(&self, placeholder: &str) -> (f32, f32, f32, f32) {
        let text = if self.text.is_empty() {
            placeholder
        } else {
            self.text.as_str()
        };
        let width = text.chars().count() as f32 * self.size as f32 * 0.6;
        let height = self.size as f32;
        let (ax, ay) = self.orientation.anchor();
        let left = self.p1.0 as f32 - ax * width;
        let top = self.p1.1 as f32 - (1.0 - ay) * height;
        (left, top, left + width, top + height)
    }

    pub fn translate(&mut self, dx: i64, dy: i64) {
        self.p1 = (self.p1.0 + dx, self.p1.1 + dy);
        self.p2 = (self.p2.0 + dx, self.p2.1 + dy);
    }
}

/// One pin of a custom shape.
#[derive(Clone, Debug, PartialEq)]
pub struct ShapePin {
    pub name: String,
    pub pos: (i64, i64),
    pub show_label: bool,
}

impl ShapePin {
    pub fn new(name: impl Into<String>, pos: (i64, i64)) -> Self {
        Self {
            name: name.into(),
            pos,
            show_label: false,
        }
    }

    pub fn from_attr(name: String, value: &AttrValue) -> Self {
        let pos = child_tag(value, "pos").map(pos_from_attr).unwrap_or((0, 0));
        let show_label = child_tag(value, "showLabel")
            .map(|c| parse_bool(c.as_text()))
            .or_else(|| child_text_at(value, 1).map(|s| parse_bool(&s)))
            .unwrap_or(false);
        Self {
            name,
            pos,
            show_label,
        }
    }

    pub fn to_attr(&self) -> AttrValue {
        AttrValue::Tagged {
            tag: "pin".to_string(),
            attrs: Vec::new(),
            children: vec![
                pos_attr("pos", self.pos),
                leaf("showLabel", self.show_label.to_string()),
            ],
            text: String::new(),
        }
    }
}

/// Kind of a custom shape drawable.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShapeDrawableKind {
    Poly,
    Line,
    Circle,
    Text,
}

impl ShapeDrawableKind {
    pub const ALL: [Self; 4] = [Self::Poly, Self::Line, Self::Circle, Self::Text];

    pub fn label_key(self) -> &'static str {
        match self {
            Self::Poly => "shape.drawable.poly",
            Self::Line => "shape.drawable.line",
            Self::Circle => "shape.drawable.circle",
            Self::Text => "shape.drawable.text",
        }
    }
}

/// One drawable of a custom shape (Java `LineHolder` / `CircleHolder` /
/// `PolygonHolder` / `TextHolder`).
#[derive(Clone, Debug, PartialEq)]
pub enum ShapeDrawable {
    Poly {
        path: String,
        even_odd: bool,
        thickness: i64,
        filled: bool,
        color: ShapeColor,
    },
    Line {
        p1: (i64, i64),
        p2: (i64, i64),
        thickness: i64,
        color: ShapeColor,
    },
    Circle {
        p1: (i64, i64),
        p2: (i64, i64),
        thickness: i64,
        color: ShapeColor,
        filled: bool,
    },
    Text(ShapeText),
}

impl ShapeDrawable {
    pub fn kind(&self) -> ShapeDrawableKind {
        match self {
            Self::Poly { .. } => ShapeDrawableKind::Poly,
            Self::Line { .. } => ShapeDrawableKind::Line,
            Self::Circle { .. } => ShapeDrawableKind::Circle,
            Self::Text(_) => ShapeDrawableKind::Text,
        }
    }

    /// Default drawable for the "add" toolbar buttons.
    pub fn default_for(kind: ShapeDrawableKind) -> Self {
        match kind {
            ShapeDrawableKind::Poly => Self::Poly {
                path: "M 0,0 L 80,0 L 80,80 L 0,80 Z".to_string(),
                even_odd: false,
                thickness: 4,
                filled: false,
                color: ShapeColor::BLACK,
            },
            ShapeDrawableKind::Line => Self::Line {
                p1: (0, 0),
                p2: (80, 0),
                thickness: 4,
                color: ShapeColor::BLACK,
            },
            ShapeDrawableKind::Circle => Self::Circle {
                p1: (0, 0),
                p2: (40, 40),
                thickness: 4,
                color: ShapeColor::BLACK,
                filled: false,
            },
            ShapeDrawableKind::Text => Self::Text(ShapeText::new((0, 0), "Text")),
        }
    }

    pub fn from_attr(value: &AttrValue) -> Option<Self> {
        match value.tag()? {
            "poly" => {
                let inner = child_tag(value, "poly");
                let path = inner.and_then(|p| p.attr("path")).unwrap_or("").to_string();
                let even_odd = inner
                    .and_then(|p| p.attr("evenOdd"))
                    .map(parse_bool)
                    .unwrap_or(false);
                let thickness = child_tag(value, "thickness")
                    .map(|c| c.as_text().to_string())
                    .or_else(|| child_text_at(value, 1))
                    .and_then(|s| s.trim().parse::<i64>().ok())
                    .unwrap_or(4);
                let filled = child_tag(value, "filled")
                    .map(|c| parse_bool(c.as_text()))
                    .or_else(|| child_text_at(value, 2).map(|s| parse_bool(&s)))
                    .unwrap_or(false);
                let color = child_tag(value, "color")
                    .and_then(ShapeColor::from_attr)
                    .unwrap_or(ShapeColor::BLACK);
                Some(Self::Poly {
                    path,
                    even_odd,
                    thickness,
                    filled,
                    color,
                })
            }
            "line" => {
                let p1 = child_tag(value, "p1").map(pos_from_attr).unwrap_or((0, 0));
                let p2 = child_tag(value, "p2").map(pos_from_attr).unwrap_or((0, 0));
                let thickness = child_tag(value, "thickness")
                    .map(|c| c.as_text().to_string())
                    .or_else(|| child_text_at(value, 2))
                    .and_then(|s| s.trim().parse::<i64>().ok())
                    .unwrap_or(4);
                let color = child_tag(value, "color")
                    .and_then(ShapeColor::from_attr)
                    .unwrap_or(ShapeColor::BLACK);
                Some(Self::Line {
                    p1,
                    p2,
                    thickness,
                    color,
                })
            }
            "circle" => {
                let p1 = child_tag(value, "p1").map(pos_from_attr).unwrap_or((0, 0));
                let p2 = child_tag(value, "p2").map(pos_from_attr).unwrap_or((0, 0));
                let thickness = child_tag(value, "thickness")
                    .map(|c| c.as_text().to_string())
                    .or_else(|| child_text_at(value, 2))
                    .and_then(|s| s.trim().parse::<i64>().ok())
                    .unwrap_or(4);
                let color = child_tag(value, "color")
                    .and_then(ShapeColor::from_attr)
                    .unwrap_or(ShapeColor::BLACK);
                let filled = child_tag(value, "filled")
                    .map(|c| parse_bool(c.as_text()))
                    .or_else(|| child_text_at(value, 4).map(|s| parse_bool(&s)))
                    .unwrap_or(false);
                Some(Self::Circle {
                    p1,
                    p2,
                    thickness,
                    color,
                    filled,
                })
            }
            "text" => Some(Self::Text(ShapeText::from_attr(value))),
            _ => None,
        }
    }

    pub fn to_attr(&self) -> AttrValue {
        match self {
            Self::Poly {
                path,
                even_odd,
                thickness,
                filled,
                color,
            } => AttrValue::Tagged {
                tag: "poly".to_string(),
                attrs: Vec::new(),
                children: vec![
                    AttrValue::Tagged {
                        tag: "poly".to_string(),
                        attrs: vec![
                            ("path".to_string(), path.clone()),
                            ("evenOdd".to_string(), even_odd.to_string()),
                        ],
                        children: Vec::new(),
                        text: String::new(),
                    },
                    leaf("thickness", thickness.to_string()),
                    leaf("filled", filled.to_string()),
                    color.to_attr(),
                ],
                text: String::new(),
            },
            Self::Line {
                p1,
                p2,
                thickness,
                color,
            } => AttrValue::Tagged {
                tag: "line".to_string(),
                attrs: Vec::new(),
                children: vec![
                    pos_attr("p1", *p1),
                    pos_attr("p2", *p2),
                    leaf("thickness", thickness.to_string()),
                    color.to_attr(),
                ],
                text: String::new(),
            },
            Self::Circle {
                p1,
                p2,
                thickness,
                color,
                filled,
            } => AttrValue::Tagged {
                tag: "circle".to_string(),
                attrs: Vec::new(),
                children: vec![
                    pos_attr("p1", *p1),
                    pos_attr("p2", *p2),
                    leaf("thickness", thickness.to_string()),
                    color.to_attr(),
                    leaf("filled", filled.to_string()),
                ],
                text: String::new(),
            },
            Self::Text(text) => text.to_attr("text"),
        }
    }

    pub fn thickness(&self) -> Option<i64> {
        match self {
            Self::Poly { thickness, .. }
            | Self::Line { thickness, .. }
            | Self::Circle { thickness, .. } => Some(*thickness),
            Self::Text(_) => None,
        }
    }

    pub fn color(&self) -> ShapeColor {
        match self {
            Self::Poly { color, .. } | Self::Line { color, .. } | Self::Circle { color, .. } => {
                *color
            }
            Self::Text(text) => text.color,
        }
    }

    pub fn filled(&self) -> Option<bool> {
        match self {
            Self::Poly { filled, .. } | Self::Circle { filled, .. } => Some(*filled),
            _ => None,
        }
    }

    pub fn translate(&mut self, dx: i64, dy: i64) {
        match self {
            Self::Poly { .. } => {}
            Self::Line { p1, p2, .. } | Self::Circle { p1, p2, .. } => {
                *p1 = (p1.0 + dx, p1.1 + dy);
                *p2 = (p2.0 + dx, p2.1 + dy);
            }
            Self::Text(text) => text.translate(dx, dy),
        }
    }

    /// Bounding box `(min_x, min_y, max_x, max_y)` in world units.
    pub fn bounds(&self) -> Option<(f32, f32, f32, f32)> {
        match self {
            Self::Poly { path, .. } => {
                let segments = parse_poly_path(path).ok()?;
                let mut bounds: Option<(f32, f32, f32, f32)> = None;
                for segment in segments {
                    match segment {
                        PathSegment::Move(p) | PathSegment::Line(p) => {
                            include_point(&mut bounds, p.0, p.1);
                        }
                        PathSegment::Cubic { c1, c2, to } => {
                            include_point(&mut bounds, c1.0, c1.1);
                            include_point(&mut bounds, c2.0, c2.1);
                            include_point(&mut bounds, to.0, to.1);
                        }
                        PathSegment::Quad { ctrl, to } => {
                            include_point(&mut bounds, ctrl.0, ctrl.1);
                            include_point(&mut bounds, to.0, to.1);
                        }
                        PathSegment::Close => {}
                    }
                }
                bounds
            }
            Self::Line { p1, p2, .. } | Self::Circle { p1, p2, .. } => Some((
                p1.0.min(p2.0) as f32,
                p1.1.min(p2.1) as f32,
                p1.0.max(p2.0) as f32,
                p1.1.max(p2.1) as f32,
            )),
            Self::Text(text) => Some(text.bounds("Text")),
        }
    }

    /// Short summary shown in the drawable list.
    pub fn summary(&self) -> String {
        match self {
            Self::Poly { path, .. } => truncate_chars(path, 28),
            Self::Line { p1, p2, .. } => format!("({},{}) -> ({},{})", p1.0, p1.1, p2.0, p2.1),
            Self::Circle { p1, p2, .. } => format!("({},{}) - ({},{})", p1.0, p1.1, p2.0, p2.1),
            Self::Text(text) => truncate_chars(&text.text, 28),
        }
    }
}

/// The editable custom shape description.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CustomShapeData {
    pub pins: Vec<ShapePin>,
    pub drawables: Vec<ShapeDrawable>,
    pub label: Option<ShapeText>,
}

impl CustomShapeData {
    pub fn new() -> Self {
        Self::default()
    }

    /// Java `CustomShapeDescription.isEmpty`: empty drawables and pins.
    pub fn is_empty(&self) -> bool {
        self.drawables.is_empty() && self.pins.is_empty()
    }

    /// Parses a `<shape>` attribute value (parsed or write-ready form).
    pub fn from_attr(value: &AttrValue) -> Option<Self> {
        let tag = value.tag()?;
        if tag != "shape" && tag != "customShape" {
            return None;
        }
        let mut shape = Self::new();
        if let Some(pins_node) = child_tag(value, "pins") {
            for entry in pins_node.children() {
                let children = entry.children();
                if children.len() < 2 {
                    continue;
                }
                let name = children[0].as_text().to_string();
                let pin_value = children
                    .iter()
                    .find(|c| c.tag() == Some("pin"))
                    .or_else(|| children.get(1));
                if let Some(pin_value) = pin_value {
                    shape.pins.push(ShapePin::from_attr(name, pin_value));
                }
            }
        }
        if let Some(drawables_node) = child_tag(value, "drawables") {
            for drawable in drawables_node.children() {
                if let Some(parsed) = ShapeDrawable::from_attr(drawable) {
                    shape.drawables.push(parsed);
                }
            }
        }
        if let Some(label_node) = child_tag(value, "label") {
            shape.label = Some(ShapeText::from_attr(label_node));
        }
        Some(shape)
    }

    /// Serializes as a write-ready `<shape>` value.
    pub fn to_attr(&self) -> AttrValue {
        let pins = AttrValue::Tagged {
            tag: "pins".to_string(),
            attrs: Vec::new(),
            children: self
                .pins
                .iter()
                .map(|pin| AttrValue::Tagged {
                    tag: "entry".to_string(),
                    attrs: Vec::new(),
                    children: vec![leaf("string", pin.name.clone()), pin.to_attr()],
                    text: String::new(),
                })
                .collect(),
            text: String::new(),
        };
        let drawables = AttrValue::Tagged {
            tag: "drawables".to_string(),
            attrs: Vec::new(),
            children: self.drawables.iter().map(ShapeDrawable::to_attr).collect(),
            text: String::new(),
        };
        let mut children = vec![pins, drawables];
        if let Some(label) = &self.label {
            children.push(label.to_attr("label"));
        }
        AttrValue::Tagged {
            tag: "shape".to_string(),
            attrs: Vec::new(),
            children,
            text: String::new(),
        }
    }

    /// Converts an imported SVG custom shape (EDIT-15 SVG import) into the
    /// editable shape model.
    pub fn from_svg_shape(shape: &digital_formats::SvgCustomShape) -> Self {
        fn color(c: Option<digital_formats::SvgColor>, fallback: ShapeColor) -> ShapeColor {
            match c {
                Some(c) => ShapeColor::new(c.r, c.g, c.b, c.a),
                None => fallback,
            }
        }
        fn text(t: &digital_formats::SvgText) -> ShapeText {
            ShapeText {
                p1: t.p1,
                p2: t.p2,
                text: t.text.clone(),
                orientation: TextOrientation::from_str(t.orientation.as_str())
                    .unwrap_or(TextOrientation::LeftBottom),
                size: t.size,
                color: color(t.color, ShapeColor::TEXT),
            }
        }
        let pins = shape
            .pins
            .iter()
            .map(|pin| ShapePin {
                name: pin.name.clone(),
                pos: pin.pos,
                show_label: pin.show_label,
            })
            .collect();
        let drawables = shape
            .drawables
            .iter()
            .map(|d| match d {
                digital_formats::SvgDrawable::Line {
                    p1,
                    p2,
                    thickness,
                    color: c,
                } => ShapeDrawable::Line {
                    p1: *p1,
                    p2: *p2,
                    thickness: *thickness,
                    color: color(*c, ShapeColor::BLACK),
                },
                digital_formats::SvgDrawable::Circle {
                    p1,
                    p2,
                    thickness,
                    color: c,
                    filled,
                } => ShapeDrawable::Circle {
                    p1: *p1,
                    p2: *p2,
                    thickness: *thickness,
                    color: color(*c, ShapeColor::BLACK),
                    filled: *filled,
                },
                digital_formats::SvgDrawable::Polygon {
                    polygon,
                    thickness,
                    color: c,
                    filled,
                } => ShapeDrawable::Poly {
                    path: polygon.to_path_string(),
                    even_odd: polygon.even_odd,
                    thickness: *thickness,
                    filled: *filled,
                    color: color(*c, ShapeColor::BLACK),
                },
                digital_formats::SvgDrawable::Text(t) => ShapeDrawable::Text(text(t)),
            })
            .collect();
        Self {
            pins,
            drawables,
            label: shape.label.as_ref().map(text),
        }
    }

    /// Reads the `customShape` attribute from a circuit attribute map.
    pub fn from_attrs(attrs: &Attrs) -> Option<Self> {
        attrs.get(CUSTOM_SHAPE_KEY).and_then(Self::from_attr)
    }

    /// Writes `customShape` and `shapeType=CUSTOM` into an attribute map.
    pub fn apply_to_attrs(&self, attrs: &mut Attrs) {
        attrs.insert(CUSTOM_SHAPE_KEY, self.to_attr());
        attrs.insert(SHAPE_TYPE_KEY, shape_type_attr());
    }

    pub fn find_pin(&self, name: &str) -> Option<&ShapePin> {
        self.pins.iter().find(|pin| pin.name == name)
    }

    pub fn pin_names(&self) -> Vec<String> {
        self.pins.iter().map(|pin| pin.name.clone()).collect()
    }

    /// Bounding box `(min_x, min_y, max_x, max_y)` of all pins, drawables and
    /// the label holder.
    pub fn bounds(&self) -> Option<(f32, f32, f32, f32)> {
        let mut bounds: Option<(f32, f32, f32, f32)> = None;
        for pin in &self.pins {
            include_point(&mut bounds, pin.pos.0 as f32, pin.pos.1 as f32);
        }
        for drawable in &self.drawables {
            if let Some((x0, y0, x1, y1)) = drawable.bounds() {
                include_point(&mut bounds, x0, y0);
                include_point(&mut bounds, x1, y1);
            }
        }
        if let Some(label) = &self.label {
            let (x0, y0, x1, y1) = label.bounds("Label");
            include_point(&mut bounds, x0, y0);
            include_point(&mut bounds, x1, y1);
        }
        bounds
    }

    /// Validates the shape (pin names, drawable fields, label size).
    pub fn validate(&self) -> Result<(), ShapeError> {
        let mut seen: Vec<&str> = Vec::with_capacity(self.pins.len());
        for (index, pin) in self.pins.iter().enumerate() {
            let name = pin.name.trim();
            if name.is_empty() {
                return Err(ShapeError::EmptyPinName(index));
            }
            if seen.contains(&name) {
                return Err(ShapeError::DuplicatePin(name.to_string()));
            }
            seen.push(name);
        }
        for (index, drawable) in self.drawables.iter().enumerate() {
            match drawable {
                ShapeDrawable::Poly {
                    path, thickness, ..
                } => {
                    if path.trim().is_empty() {
                        return Err(ShapeError::EmptyPolyPath(index));
                    }
                    if !(0..=MAX_THICKNESS).contains(thickness) {
                        return Err(ShapeError::InvalidThickness(index));
                    }
                    if parse_poly_path(path).is_err() {
                        return Err(ShapeError::InvalidPath(index));
                    }
                }
                ShapeDrawable::Line { thickness, .. } | ShapeDrawable::Circle { thickness, .. } => {
                    if !(0..=MAX_THICKNESS).contains(thickness) {
                        return Err(ShapeError::InvalidThickness(index));
                    }
                }
                ShapeDrawable::Text(text) => {
                    if text.text.trim().is_empty() {
                        return Err(ShapeError::EmptyText(index));
                    }
                    if !(MIN_FONT_SIZE..=MAX_FONT_SIZE).contains(&text.size) {
                        return Err(ShapeError::InvalidSize(index));
                    }
                }
            }
        }
        if let Some(label) = &self.label
            && !(MIN_FONT_SIZE..=MAX_FONT_SIZE).contains(&label.size)
        {
            return Err(ShapeError::InvalidLabelSize);
        }
        Ok(())
    }

    /// Java `CustomShapeDescription.checkCompatibility`: every circuit pin
    /// must be defined and no extra pins may exist.
    pub fn check_compatibility(
        &self,
        inputs: &[String],
        outputs: &[String],
    ) -> Result<(), ShapeError> {
        for name in outputs.iter().chain(inputs.iter()) {
            if self.find_pin(name).is_none() {
                return Err(ShapeError::MissingPin(name.clone()));
            }
        }
        if self.pins.len() != inputs.len() + outputs.len() {
            return Err(ShapeError::ExtraPin);
        }
        Ok(())
    }
}

/// Write-ready `<shapeType>CUSTOM</shapeType>` value.
pub fn shape_type_attr() -> AttrValue {
    leaf(SHAPE_TYPE_KEY, SHAPE_TYPE_CUSTOM)
}

/// Validation failure of a custom shape.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ShapeError {
    EmptyPinName(usize),
    DuplicatePin(String),
    EmptyPolyPath(usize),
    InvalidPath(usize),
    EmptyText(usize),
    InvalidThickness(usize),
    InvalidSize(usize),
    InvalidLabelSize,
    MissingPin(String),
    ExtraPin,
}

impl ShapeError {
    /// Localized message for the shell toast.
    pub fn message(&self, lang: Language) -> String {
        match self {
            Self::EmptyPinName(index) => {
                format!("{} ({})", t(lang, "shape.err.pin_name"), index + 1)
            }
            Self::DuplicatePin(name) => {
                format_placeholders(t(lang, "shape.err.pin_duplicate"), &[name])
            }
            Self::EmptyPolyPath(index) => {
                format!("{} ({})", t(lang, "shape.err.poly_path"), index + 1)
            }
            Self::InvalidPath(index) => {
                format!("{} ({})", t(lang, "shape.err.path"), index + 1)
            }
            Self::EmptyText(index) => {
                format!("{} ({})", t(lang, "shape.err.text"), index + 1)
            }
            Self::InvalidThickness(index) => format!(
                "{} ({})",
                format_placeholders(
                    t(lang, "shape.err.thickness"),
                    &["0", &MAX_THICKNESS.to_string()]
                ),
                index + 1
            ),
            Self::InvalidSize(index) => format!(
                "{} ({})",
                format_placeholders(
                    t(lang, "shape.err.size"),
                    &[&MIN_FONT_SIZE.to_string(), &MAX_FONT_SIZE.to_string()]
                ),
                index + 1
            ),
            Self::InvalidLabelSize => format_placeholders(
                t(lang, "shape.err.size"),
                &[&MIN_FONT_SIZE.to_string(), &MAX_FONT_SIZE.to_string()],
            ),
            Self::MissingPin(name) => {
                format_placeholders(t(lang, "err_customShapeHasNoPin_N"), &[name])
            }
            Self::ExtraPin => t(lang, "err_morePinsDefinedInSVGAsNeeded").to_string(),
        }
    }
}

// ---------------------------------------------------------------------------
// Polygon path parsing (subset of Java PolygonParser used by previews)
// ---------------------------------------------------------------------------

/// One segment of an SVG-like polygon path.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PathSegment {
    Move((f32, f32)),
    Line((f32, f32)),
    Cubic {
        c1: (f32, f32),
        c2: (f32, f32),
        to: (f32, f32),
    },
    Quad {
        ctrl: (f32, f32),
        to: (f32, f32),
    },
    Close,
}

/// Parses an SVG path string (`M/L/H/V/C/Q/S/T/A/Z`, absolute and relative).
///
/// Arcs are accepted and approximated by a line to their end point; the
/// editor only needs the path for previews and bounds.
#[allow(clippy::result_unit_err)]
pub fn parse_poly_path(path: &str) -> Result<Vec<PathSegment>, ()> {
    let mut parser = PathParser::new(path);
    parser.parse()
}

struct PathParser<'a> {
    src: &'a [u8],
    pos: usize,
    x: f32,
    y: f32,
    start: (f32, f32),
    last_cubic_ctrl: Option<(f32, f32)>,
    last_quad_ctrl: Option<(f32, f32)>,
    command: Option<char>,
}

impl<'a> PathParser<'a> {
    fn new(path: &'a str) -> Self {
        Self {
            src: path.as_bytes(),
            pos: 0,
            x: 0.0,
            y: 0.0,
            start: (0.0, 0.0),
            last_cubic_ctrl: None,
            last_quad_ctrl: None,
            command: None,
        }
    }

    fn skip_separators(&mut self) {
        while let Some(&b) = self.src.get(self.pos) {
            if b.is_ascii_whitespace() || b == b',' {
                self.pos += 1;
            } else {
                break;
            }
        }
    }

    fn read_number(&mut self) -> Result<f32, ()> {
        self.skip_separators();
        let start = self.pos;
        if matches!(self.src.get(self.pos), Some(b'+') | Some(b'-')) {
            self.pos += 1;
        }
        let mut digits = false;
        while matches!(self.src.get(self.pos), Some(b) if b.is_ascii_digit()) {
            self.pos += 1;
            digits = true;
        }
        if matches!(self.src.get(self.pos), Some(b'.')) {
            self.pos += 1;
            while matches!(self.src.get(self.pos), Some(b) if b.is_ascii_digit()) {
                self.pos += 1;
                digits = true;
            }
        }
        if !digits {
            return Err(());
        }
        if matches!(self.src.get(self.pos), Some(b'e') | Some(b'E')) {
            let save = self.pos;
            self.pos += 1;
            if matches!(self.src.get(self.pos), Some(b'+') | Some(b'-')) {
                self.pos += 1;
            }
            let mut exp_digits = false;
            while matches!(self.src.get(self.pos), Some(b) if b.is_ascii_digit()) {
                self.pos += 1;
                exp_digits = true;
            }
            if !exp_digits {
                self.pos = save;
            }
        }
        let text = std::str::from_utf8(&self.src[start..self.pos]).map_err(|_| ())?;
        text.parse::<f32>().map_err(|_| ())
    }

    fn read_pair(&mut self) -> Result<(f32, f32), ()> {
        let x = self.read_number()?;
        let y = self.read_number()?;
        Ok((x, y))
    }

    fn parse(&mut self) -> Result<Vec<PathSegment>, ()> {
        let mut segments = Vec::new();
        loop {
            self.skip_separators();
            let Some(&b) = self.src.get(self.pos) else {
                break;
            };
            if b.is_ascii_alphabetic() {
                let command = b as char;
                self.pos += 1;
                self.command = Some(command);
                if matches!(command, 'Z' | 'z') {
                    segments.push(PathSegment::Close);
                    self.x = self.start.0;
                    self.y = self.start.1;
                    self.last_cubic_ctrl = None;
                    self.last_quad_ctrl = None;
                    continue;
                }
            } else if self.command.is_none() {
                return Err(());
            }
            let command = self.command.ok_or(())?;
            match command {
                'M' | 'm' => {
                    let (x, y) = self.read_pair()?;
                    if command == 'm' {
                        self.x += x;
                        self.y += y;
                    } else {
                        self.x = x;
                        self.y = y;
                    }
                    self.start = (self.x, self.y);
                    segments.push(PathSegment::Move((self.x, self.y)));
                    self.last_cubic_ctrl = None;
                    self.last_quad_ctrl = None;
                    // Subsequent coordinate pairs are implicit line-tos.
                    self.command = Some(if command == 'm' { 'l' } else { 'L' });
                }
                'L' | 'l' => {
                    let (x, y) = self.read_pair()?;
                    if command == 'l' {
                        self.x += x;
                        self.y += y;
                    } else {
                        self.x = x;
                        self.y = y;
                    }
                    segments.push(PathSegment::Line((self.x, self.y)));
                    self.last_cubic_ctrl = None;
                    self.last_quad_ctrl = None;
                }
                'H' | 'h' => {
                    let x = self.read_number()?;
                    if command == 'h' {
                        self.x += x;
                    } else {
                        self.x = x;
                    }
                    segments.push(PathSegment::Line((self.x, self.y)));
                    self.last_cubic_ctrl = None;
                    self.last_quad_ctrl = None;
                }
                'V' | 'v' => {
                    let y = self.read_number()?;
                    if command == 'v' {
                        self.y += y;
                    } else {
                        self.y = y;
                    }
                    segments.push(PathSegment::Line((self.x, self.y)));
                    self.last_cubic_ctrl = None;
                    self.last_quad_ctrl = None;
                }
                'C' | 'c' => {
                    let (c1x, c1y) = self.read_pair()?;
                    let (c2x, c2y) = self.read_pair()?;
                    let (x, y) = self.read_pair()?;
                    let (c1, c2, to) = if command == 'c' {
                        (
                            (self.x + c1x, self.y + c1y),
                            (self.x + c2x, self.y + c2y),
                            (self.x + x, self.y + y),
                        )
                    } else {
                        ((c1x, c1y), (c2x, c2y), (x, y))
                    };
                    segments.push(PathSegment::Cubic { c1, c2, to });
                    self.x = to.0;
                    self.y = to.1;
                    self.last_cubic_ctrl = Some(c2);
                    self.last_quad_ctrl = None;
                }
                'S' | 's' => {
                    let (c2x, c2y) = self.read_pair()?;
                    let (x, y) = self.read_pair()?;
                    let c1 = self
                        .last_cubic_ctrl
                        .map(|(cx, cy)| (2.0 * self.x - cx, 2.0 * self.y - cy))
                        .unwrap_or((self.x, self.y));
                    let (c2, to) = if command == 's' {
                        ((self.x + c2x, self.y + c2y), (self.x + x, self.y + y))
                    } else {
                        ((c2x, c2y), (x, y))
                    };
                    segments.push(PathSegment::Cubic { c1, c2, to });
                    self.x = to.0;
                    self.y = to.1;
                    self.last_cubic_ctrl = Some(c2);
                    self.last_quad_ctrl = None;
                }
                'Q' | 'q' => {
                    let (cx, cy) = self.read_pair()?;
                    let (x, y) = self.read_pair()?;
                    let (ctrl, to) = if command == 'q' {
                        ((self.x + cx, self.y + cy), (self.x + x, self.y + y))
                    } else {
                        ((cx, cy), (x, y))
                    };
                    segments.push(PathSegment::Quad { ctrl, to });
                    self.x = to.0;
                    self.y = to.1;
                    self.last_quad_ctrl = Some(ctrl);
                    self.last_cubic_ctrl = None;
                }
                'T' | 't' => {
                    let (x, y) = self.read_pair()?;
                    let ctrl = self
                        .last_quad_ctrl
                        .map(|(cx, cy)| (2.0 * self.x - cx, 2.0 * self.y - cy))
                        .unwrap_or((self.x, self.y));
                    let to = if command == 't' {
                        (self.x + x, self.y + y)
                    } else {
                        (x, y)
                    };
                    segments.push(PathSegment::Quad { ctrl, to });
                    self.x = to.0;
                    self.y = to.1;
                    self.last_quad_ctrl = Some(ctrl);
                    self.last_cubic_ctrl = None;
                }
                'A' | 'a' => {
                    let _rx = self.read_number()?;
                    let _ry = self.read_number()?;
                    let _rot = self.read_number()?;
                    let _large = self.read_number()?;
                    let _sweep = self.read_number()?;
                    let (x, y) = self.read_pair()?;
                    let to = if command == 'a' {
                        (self.x + x, self.y + y)
                    } else {
                        (x, y)
                    };
                    segments.push(PathSegment::Line(to));
                    self.x = to.0;
                    self.y = to.1;
                    self.last_cubic_ctrl = None;
                    self.last_quad_ctrl = None;
                }
                _ => return Err(()),
            }
        }
        Ok(segments)
    }
}

// ---------------------------------------------------------------------------
// Editor state (pure, unit-testable)
// ---------------------------------------------------------------------------

/// Selection inside the shape editor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShapeSelection {
    Drawable(usize),
    Pin(usize),
    Label,
}

/// Editable property of the selected item.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShapeField {
    PolyPath,
    EvenOdd,
    Thickness,
    Filled,
    Color,
    P1X,
    P1Y,
    P2X,
    P2Y,
    Text,
    Orientation,
    Size,
    PinName,
    ShowLabel,
}

/// Kind of a property row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PropertyKind {
    Text,
    Int { min: i64, max: i64 },
    Bool,
    Choice,
    Color,
}

/// One editable property row of the selected item.
#[derive(Clone, Debug, PartialEq)]
pub struct ShapeProperty {
    pub field: ShapeField,
    pub label_key: &'static str,
    pub value: String,
    pub kind: PropertyKind,
}

/// Pure editor state; [`ShapeEditorView`] wraps it with GPUI focus/notify.
#[derive(Clone, Debug, Default)]
pub struct ShapeEditorState {
    pub shape: CustomShapeData,
    pub selected: Option<ShapeSelection>,
    pub editing: Option<ShapeField>,
    pub edit_buffer: String,
    pub expected_inputs: Vec<String>,
    pub expected_outputs: Vec<String>,
    pub expected_pins_known: bool,
    pub dirty: bool,
}

impl ShapeEditorState {
    pub fn new(shape: CustomShapeData) -> Self {
        Self {
            shape,
            ..Self::default()
        }
    }

    pub fn set_shape(&mut self, shape: CustomShapeData) {
        self.shape = shape;
        self.selected = None;
        self.editing = None;
        self.edit_buffer.clear();
        self.dirty = false;
    }

    pub fn set_expected_pins(&mut self, inputs: Vec<String>, outputs: Vec<String>) {
        self.expected_inputs = inputs;
        self.expected_outputs = outputs;
        self.expected_pins_known = true;
    }

    fn selection_valid(&self, selection: ShapeSelection) -> bool {
        match selection {
            ShapeSelection::Drawable(index) => index < self.shape.drawables.len(),
            ShapeSelection::Pin(index) => index < self.shape.pins.len(),
            ShapeSelection::Label => self.shape.label.is_some(),
        }
    }

    pub fn select(&mut self, selection: Option<ShapeSelection>) {
        self.commit_edit();
        self.selected = selection.filter(|sel| self.selection_valid(*sel));
    }

    pub fn add_drawable(&mut self, kind: ShapeDrawableKind) -> usize {
        self.commit_edit();
        let index = self.shape.drawables.len();
        self.shape.drawables.push(ShapeDrawable::default_for(kind));
        self.selected = Some(ShapeSelection::Drawable(index));
        self.dirty = true;
        index
    }

    pub fn add_pin(&mut self) -> usize {
        self.commit_edit();
        let index = self.shape.pins.len();
        let name = next_pin_name(&self.shape);
        let pos = (0, index as i64 * 20);
        self.shape.pins.push(ShapePin::new(name, pos));
        self.selected = Some(ShapeSelection::Pin(index));
        self.dirty = true;
        index
    }

    pub fn add_label(&mut self) {
        self.commit_edit();
        if self.shape.label.is_none() {
            self.shape.label = Some(ShapeText::label());
            self.dirty = true;
        }
        self.selected = Some(ShapeSelection::Label);
    }

    pub fn remove_selected(&mut self) -> bool {
        self.editing = None;
        self.edit_buffer.clear();
        match self.selected {
            Some(ShapeSelection::Drawable(index)) if index < self.shape.drawables.len() => {
                self.shape.drawables.remove(index);
                self.selected = if self.shape.drawables.is_empty() {
                    None
                } else {
                    Some(ShapeSelection::Drawable(
                        index.min(self.shape.drawables.len() - 1),
                    ))
                };
                self.dirty = true;
                true
            }
            Some(ShapeSelection::Pin(index)) if index < self.shape.pins.len() => {
                self.shape.pins.remove(index);
                self.selected = if self.shape.pins.is_empty() {
                    None
                } else {
                    Some(ShapeSelection::Pin(index.min(self.shape.pins.len() - 1)))
                };
                self.dirty = true;
                true
            }
            Some(ShapeSelection::Label) if self.shape.label.is_some() => {
                self.shape.label = None;
                self.selected = None;
                self.dirty = true;
                true
            }
            _ => false,
        }
    }

    pub fn update_drawable(&mut self, index: usize, drawable: ShapeDrawable) -> bool {
        let Some(slot) = self.shape.drawables.get_mut(index) else {
            return false;
        };
        if *slot == drawable {
            return false;
        }
        *slot = drawable;
        self.dirty = true;
        true
    }

    pub fn update_pin(&mut self, index: usize, pin: ShapePin) -> bool {
        let Some(slot) = self.shape.pins.get_mut(index) else {
            return false;
        };
        if *slot == pin {
            return false;
        }
        *slot = pin;
        self.dirty = true;
        true
    }

    pub fn set_label(&mut self, label: Option<ShapeText>) -> bool {
        if self.shape.label == label {
            return false;
        }
        self.shape.label = label;
        if self.shape.label.is_none() && self.selected == Some(ShapeSelection::Label) {
            self.selected = None;
        }
        self.dirty = true;
        true
    }

    pub fn nudge_selected(&mut self, dx: i64, dy: i64) -> bool {
        if dx == 0 && dy == 0 {
            return false;
        }
        match self.selected {
            Some(ShapeSelection::Drawable(index)) => {
                let Some(drawable) = self.shape.drawables.get_mut(index) else {
                    return false;
                };
                if matches!(drawable, ShapeDrawable::Poly { .. }) {
                    return false;
                }
                drawable.translate(dx, dy);
            }
            Some(ShapeSelection::Pin(index)) => {
                let Some(pin) = self.shape.pins.get_mut(index) else {
                    return false;
                };
                pin.pos = (pin.pos.0 + dx, pin.pos.1 + dy);
            }
            Some(ShapeSelection::Label) => {
                let Some(label) = self.shape.label.as_mut() else {
                    return false;
                };
                label.translate(dx, dy);
            }
            None => return false,
        }
        self.dirty = true;
        true
    }

    pub fn toggle_filled(&mut self) -> bool {
        let Some(selection) = self.selected else {
            return false;
        };
        let changed = match selection {
            ShapeSelection::Drawable(index) => match self.shape.drawables.get_mut(index) {
                Some(ShapeDrawable::Poly { filled, .. })
                | Some(ShapeDrawable::Circle { filled, .. }) => {
                    *filled = !*filled;
                    true
                }
                _ => false,
            },
            _ => false,
        };
        if changed {
            self.dirty = true;
        }
        changed
    }

    pub fn toggle_even_odd(&mut self) -> bool {
        let Some(ShapeSelection::Drawable(index)) = self.selected else {
            return false;
        };
        let Some(ShapeDrawable::Poly { even_odd, .. }) = self.shape.drawables.get_mut(index) else {
            return false;
        };
        *even_odd = !*even_odd;
        self.dirty = true;
        true
    }

    pub fn toggle_show_label(&mut self) -> bool {
        let Some(ShapeSelection::Pin(index)) = self.selected else {
            return false;
        };
        let Some(pin) = self.shape.pins.get_mut(index) else {
            return false;
        };
        pin.show_label = !pin.show_label;
        self.dirty = true;
        true
    }

    pub fn cycle_orientation(&mut self, forward: bool) -> bool {
        let changed = match self.selected {
            Some(ShapeSelection::Drawable(index)) => match self.shape.drawables.get_mut(index) {
                Some(ShapeDrawable::Text(text)) => {
                    text.orientation = if forward {
                        text.orientation.next()
                    } else {
                        text.orientation.prev()
                    };
                    true
                }
                _ => false,
            },
            Some(ShapeSelection::Label) => {
                if let Some(label) = self.shape.label.as_mut() {
                    label.orientation = if forward {
                        label.orientation.next()
                    } else {
                        label.orientation.prev()
                    };
                    true
                } else {
                    false
                }
            }
            _ => false,
        };
        if changed {
            self.dirty = true;
        }
        changed
    }

    /// Property rows for the current selection.
    pub fn properties(&self) -> Vec<ShapeProperty> {
        let Some(selection) = self.selected else {
            return Vec::new();
        };
        match selection {
            ShapeSelection::Drawable(index) => {
                let Some(drawable) = self.shape.drawables.get(index) else {
                    return Vec::new();
                };
                match drawable {
                    ShapeDrawable::Poly {
                        path,
                        even_odd,
                        thickness,
                        filled,
                        color,
                    } => vec![
                        prop(
                            ShapeField::PolyPath,
                            "shape.path",
                            path.clone(),
                            PropertyKind::Text,
                        ),
                        prop(
                            ShapeField::EvenOdd,
                            "shape.even_odd",
                            even_odd.to_string(),
                            PropertyKind::Bool,
                        ),
                        prop(
                            ShapeField::Thickness,
                            "shape.thickness",
                            thickness.to_string(),
                            PropertyKind::Int {
                                min: 0,
                                max: MAX_THICKNESS,
                            },
                        ),
                        prop(
                            ShapeField::Filled,
                            "shape.filled",
                            filled.to_string(),
                            PropertyKind::Bool,
                        ),
                        prop(
                            ShapeField::Color,
                            "shape.color",
                            color.to_hex(),
                            PropertyKind::Color,
                        ),
                    ],
                    ShapeDrawable::Line {
                        p1,
                        p2,
                        thickness,
                        color,
                    } => vec![
                        coord_prop(ShapeField::P1X, "shape.x1", p1.0),
                        coord_prop(ShapeField::P1Y, "shape.y1", p1.1),
                        coord_prop(ShapeField::P2X, "shape.x2", p2.0),
                        coord_prop(ShapeField::P2Y, "shape.y2", p2.1),
                        prop(
                            ShapeField::Thickness,
                            "shape.thickness",
                            thickness.to_string(),
                            PropertyKind::Int {
                                min: 0,
                                max: MAX_THICKNESS,
                            },
                        ),
                        prop(
                            ShapeField::Color,
                            "shape.color",
                            color.to_hex(),
                            PropertyKind::Color,
                        ),
                    ],
                    ShapeDrawable::Circle {
                        p1,
                        p2,
                        thickness,
                        color,
                        filled,
                    } => vec![
                        coord_prop(ShapeField::P1X, "shape.x1", p1.0),
                        coord_prop(ShapeField::P1Y, "shape.y1", p1.1),
                        coord_prop(ShapeField::P2X, "shape.x2", p2.0),
                        coord_prop(ShapeField::P2Y, "shape.y2", p2.1),
                        prop(
                            ShapeField::Thickness,
                            "shape.thickness",
                            thickness.to_string(),
                            PropertyKind::Int {
                                min: 0,
                                max: MAX_THICKNESS,
                            },
                        ),
                        prop(
                            ShapeField::Filled,
                            "shape.filled",
                            filled.to_string(),
                            PropertyKind::Bool,
                        ),
                        prop(
                            ShapeField::Color,
                            "shape.color",
                            color.to_hex(),
                            PropertyKind::Color,
                        ),
                    ],
                    ShapeDrawable::Text(text) => vec![
                        coord_prop(ShapeField::P1X, "shape.x1", text.p1.0),
                        coord_prop(ShapeField::P1Y, "shape.y1", text.p1.1),
                        coord_prop(ShapeField::P2X, "shape.x2", text.p2.0),
                        coord_prop(ShapeField::P2Y, "shape.y2", text.p2.1),
                        prop(
                            ShapeField::Text,
                            "shape.text",
                            text.text.clone(),
                            PropertyKind::Text,
                        ),
                        prop(
                            ShapeField::Orientation,
                            "shape.orientation",
                            text.orientation.as_str().to_string(),
                            PropertyKind::Choice,
                        ),
                        prop(
                            ShapeField::Size,
                            "shape.size",
                            text.size.to_string(),
                            PropertyKind::Int {
                                min: MIN_FONT_SIZE,
                                max: MAX_FONT_SIZE,
                            },
                        ),
                        prop(
                            ShapeField::Color,
                            "shape.color",
                            text.color.to_hex(),
                            PropertyKind::Color,
                        ),
                    ],
                }
            }
            ShapeSelection::Pin(index) => {
                let Some(pin) = self.shape.pins.get(index) else {
                    return Vec::new();
                };
                vec![
                    prop(
                        ShapeField::PinName,
                        "shape.pin_name",
                        pin.name.clone(),
                        PropertyKind::Text,
                    ),
                    coord_prop(ShapeField::P1X, "shape.x1", pin.pos.0),
                    coord_prop(ShapeField::P1Y, "shape.y1", pin.pos.1),
                    prop(
                        ShapeField::ShowLabel,
                        "shape.show_label",
                        pin.show_label.to_string(),
                        PropertyKind::Bool,
                    ),
                ]
            }
            ShapeSelection::Label => {
                let Some(label) = self.shape.label.as_ref() else {
                    return Vec::new();
                };
                vec![
                    coord_prop(ShapeField::P1X, "shape.x1", label.p1.0),
                    coord_prop(ShapeField::P1Y, "shape.y1", label.p1.1),
                    prop(
                        ShapeField::Orientation,
                        "shape.orientation",
                        label.orientation.as_str().to_string(),
                        PropertyKind::Choice,
                    ),
                    prop(
                        ShapeField::Size,
                        "shape.size",
                        label.size.to_string(),
                        PropertyKind::Int {
                            min: MIN_FONT_SIZE,
                            max: MAX_FONT_SIZE,
                        },
                    ),
                    prop(
                        ShapeField::Color,
                        "shape.color",
                        label.color.to_hex(),
                        PropertyKind::Color,
                    ),
                ]
            }
        }
    }

    pub fn property(&self, field: ShapeField) -> Option<ShapeProperty> {
        self.properties().into_iter().find(|p| p.field == field)
    }

    /// Applies a raw text value to `field` of the current selection.
    pub fn apply_property_text(&mut self, field: ShapeField, text: &str) -> bool {
        let Some(selection) = self.selected else {
            return false;
        };
        let changed = match selection {
            ShapeSelection::Drawable(index) => {
                let Some(drawable) = self.shape.drawables.get_mut(index) else {
                    return false;
                };
                apply_drawable_field(drawable, field, text)
            }
            ShapeSelection::Pin(index) => {
                let Some(pin) = self.shape.pins.get_mut(index) else {
                    return false;
                };
                apply_pin_field(pin, field, text)
            }
            ShapeSelection::Label => {
                let Some(label) = self.shape.label.as_mut() else {
                    return false;
                };
                apply_label_field(label, field, text)
            }
        };
        if changed {
            self.dirty = true;
        }
        changed
    }

    pub fn begin_edit(&mut self, field: ShapeField) -> bool {
        let Some(prop) = self.property(field) else {
            return false;
        };
        self.editing = Some(field);
        self.edit_buffer = prop.value;
        true
    }

    pub fn commit_edit(&mut self) -> bool {
        let Some(field) = self.editing.take() else {
            return false;
        };
        let buffer = std::mem::take(&mut self.edit_buffer);
        self.apply_property_text(field, &buffer)
    }

    pub fn cancel_edit(&mut self) {
        self.editing = None;
        self.edit_buffer.clear();
    }

    pub fn toggle_property(&mut self, field: ShapeField) -> bool {
        match field {
            ShapeField::Filled => self.toggle_filled(),
            ShapeField::EvenOdd => self.toggle_even_odd(),
            ShapeField::ShowLabel => self.toggle_show_label(),
            ShapeField::Orientation => self.cycle_orientation(true),
            _ => false,
        }
    }

    fn live_apply_edit(&mut self, field: ShapeField) {
        let Some(prop) = self.property(field) else {
            return;
        };
        match prop.kind {
            PropertyKind::Text | PropertyKind::Int { .. } | PropertyKind::Color => {
                let buffer = self.edit_buffer.clone();
                self.apply_property_text(field, &buffer);
            }
            PropertyKind::Bool | PropertyKind::Choice => {}
        }
    }

    /// Handles a key press while the editor root has focus.
    pub fn edit_key(&mut self, key: &str, key_char: Option<&str>) -> bool {
        if let Some(field) = self.editing {
            match key {
                "escape" => {
                    self.cancel_edit();
                    return true;
                }
                "enter" | "return" => {
                    self.commit_edit();
                    return true;
                }
                "backspace" => {
                    self.edit_buffer.pop();
                    self.live_apply_edit(field);
                    return true;
                }
                "up" | "down" => {
                    let Some(prop) = self.property(field) else {
                        return false;
                    };
                    let PropertyKind::Int { min, max } = prop.kind else {
                        return false;
                    };
                    let current = parse_int_text(&self.edit_buffer)
                        .or_else(|| parse_int_text(&prop.value))
                        .unwrap_or(0);
                    let delta = if key == "up" { 1 } else { -1 };
                    let next = current.saturating_add(delta).clamp(min, max);
                    self.edit_buffer = next.to_string();
                    let buffer = self.edit_buffer.clone();
                    self.apply_property_text(field, &buffer);
                    return true;
                }
                "left" | "right" => {
                    let Some(prop) = self.property(field) else {
                        return false;
                    };
                    if !matches!(prop.kind, PropertyKind::Choice) {
                        return false;
                    }
                    self.cycle_orientation(key == "right");
                    if let Some(prop) = self.property(field) {
                        self.edit_buffer = prop.value;
                    }
                    return true;
                }
                "space" => {
                    let Some(prop) = self.property(field) else {
                        return false;
                    };
                    if !matches!(prop.kind, PropertyKind::Bool) {
                        return false;
                    }
                    self.toggle_property(field);
                    if let Some(prop) = self.property(field) {
                        self.edit_buffer = prop.value;
                    }
                    return true;
                }
                _ => {
                    let Some(ch) = key_char.and_then(|s| s.chars().next()) else {
                        return false;
                    };
                    if ch.is_control() {
                        return false;
                    }
                    let Some(prop) = self.property(field) else {
                        return false;
                    };
                    let allowed = match prop.kind {
                        PropertyKind::Int { .. } => ch.is_ascii_digit() || ch == '-',
                        PropertyKind::Color => ch.is_ascii_hexdigit() || ch == '#',
                        PropertyKind::Text => true,
                        PropertyKind::Bool | PropertyKind::Choice => false,
                    };
                    if !allowed || self.edit_buffer.chars().count() >= MAX_EDIT_LEN {
                        return false;
                    }
                    self.edit_buffer.push(ch);
                    self.live_apply_edit(field);
                    return true;
                }
            }
        }
        match key {
            "delete" | "backspace" => self.remove_selected(),
            "left" | "right" | "up" | "down" => {
                let (dx, dy) = match key {
                    "left" => (-NUDGE_STEP, 0),
                    "right" => (NUDGE_STEP, 0),
                    "up" => (0, -NUDGE_STEP),
                    _ => (0, NUDGE_STEP),
                };
                self.nudge_selected(dx, dy)
            }
            _ => false,
        }
    }

    pub fn validate(&self) -> Result<(), ShapeError> {
        self.shape.validate()?;
        if self.expected_pins_known {
            self.shape
                .check_compatibility(&self.expected_inputs, &self.expected_outputs)?;
        }
        Ok(())
    }
}

fn prop(
    field: ShapeField,
    label_key: &'static str,
    value: String,
    kind: PropertyKind,
) -> ShapeProperty {
    ShapeProperty {
        field,
        label_key,
        value,
        kind,
    }
}

fn coord_prop(field: ShapeField, label_key: &'static str, value: i64) -> ShapeProperty {
    prop(
        field,
        label_key,
        value.to_string(),
        PropertyKind::Int {
            min: -10_000,
            max: 10_000,
        },
    )
}

fn apply_drawable_field(drawable: &mut ShapeDrawable, field: ShapeField, text: &str) -> bool {
    match (drawable, field) {
        (ShapeDrawable::Poly { path, .. }, ShapeField::PolyPath) => {
            if *path == text {
                return false;
            }
            *path = text.to_string();
            true
        }
        (ShapeDrawable::Poly { even_odd, .. }, ShapeField::EvenOdd) => {
            let Some(value) = parse_bool_text(text) else {
                return false;
            };
            if *even_odd == value {
                return false;
            }
            *even_odd = value;
            true
        }
        (
            ShapeDrawable::Poly { thickness, .. }
            | ShapeDrawable::Line { thickness, .. }
            | ShapeDrawable::Circle { thickness, .. },
            ShapeField::Thickness,
        ) => {
            let Some(value) = parse_int_text(text) else {
                return false;
            };
            let value = value.clamp(0, MAX_THICKNESS);
            if *thickness == value {
                return false;
            }
            *thickness = value;
            true
        }
        (
            ShapeDrawable::Poly { filled, .. } | ShapeDrawable::Circle { filled, .. },
            ShapeField::Filled,
        ) => {
            let Some(value) = parse_bool_text(text) else {
                return false;
            };
            if *filled == value {
                return false;
            }
            *filled = value;
            true
        }
        (
            ShapeDrawable::Poly { color, .. }
            | ShapeDrawable::Line { color, .. }
            | ShapeDrawable::Circle { color, .. },
            ShapeField::Color,
        ) => {
            let Some(value) = ShapeColor::from_hex(text) else {
                return false;
            };
            if *color == value {
                return false;
            }
            *color = value;
            true
        }
        (ShapeDrawable::Line { p1, .. } | ShapeDrawable::Circle { p1, .. }, ShapeField::P1X) => {
            set_i64(&mut p1.0, text)
        }
        (ShapeDrawable::Line { p1, .. } | ShapeDrawable::Circle { p1, .. }, ShapeField::P1Y) => {
            set_i64(&mut p1.1, text)
        }
        (ShapeDrawable::Line { p2, .. } | ShapeDrawable::Circle { p2, .. }, ShapeField::P2X) => {
            set_i64(&mut p2.0, text)
        }
        (ShapeDrawable::Line { p2, .. } | ShapeDrawable::Circle { p2, .. }, ShapeField::P2Y) => {
            set_i64(&mut p2.1, text)
        }
        (ShapeDrawable::Text(text_holder), field) => {
            apply_text_holder_field(text_holder, field, text)
        }
        _ => false,
    }
}

fn apply_text_holder_field(text_holder: &mut ShapeText, field: ShapeField, text: &str) -> bool {
    match field {
        ShapeField::P1X => set_i64(&mut text_holder.p1.0, text),
        ShapeField::P1Y => set_i64(&mut text_holder.p1.1, text),
        ShapeField::P2X => set_i64(&mut text_holder.p2.0, text),
        ShapeField::P2Y => set_i64(&mut text_holder.p2.1, text),
        ShapeField::Text => {
            if text_holder.text == text {
                return false;
            }
            text_holder.text = text.to_string();
            true
        }
        ShapeField::Orientation => {
            let Some(value) = TextOrientation::from_str(text) else {
                return false;
            };
            if text_holder.orientation == value {
                return false;
            }
            text_holder.orientation = value;
            true
        }
        ShapeField::Size => {
            let Some(value) = parse_int_text(text) else {
                return false;
            };
            let value = value.clamp(MIN_FONT_SIZE, MAX_FONT_SIZE);
            if text_holder.size == value {
                return false;
            }
            text_holder.size = value;
            true
        }
        ShapeField::Color => {
            let Some(value) = ShapeColor::from_hex(text) else {
                return false;
            };
            if text_holder.color == value {
                return false;
            }
            text_holder.color = value;
            true
        }
        _ => false,
    }
}

fn apply_pin_field(pin: &mut ShapePin, field: ShapeField, text: &str) -> bool {
    match field {
        ShapeField::PinName => {
            if pin.name == text {
                return false;
            }
            pin.name = text.to_string();
            true
        }
        ShapeField::P1X => set_i64(&mut pin.pos.0, text),
        ShapeField::P1Y => set_i64(&mut pin.pos.1, text),
        ShapeField::ShowLabel => {
            let Some(value) = parse_bool_text(text) else {
                return false;
            };
            if pin.show_label == value {
                return false;
            }
            pin.show_label = value;
            true
        }
        _ => false,
    }
}

fn apply_label_field(label: &mut ShapeText, field: ShapeField, text: &str) -> bool {
    match field {
        ShapeField::P1X
        | ShapeField::P1Y
        | ShapeField::Orientation
        | ShapeField::Size
        | ShapeField::Color => apply_text_holder_field(label, field, text),
        _ => false,
    }
}

fn set_i64(slot: &mut i64, text: &str) -> bool {
    let Some(value) = parse_int_text(text) else {
        return false;
    };
    if *slot == value {
        return false;
    }
    *slot = value;
    true
}

fn parse_int_text(text: &str) -> Option<i64> {
    text.trim().parse::<i64>().ok()
}

fn parse_bool_text(text: &str) -> Option<bool> {
    match text.trim().to_ascii_lowercase().as_str() {
        "true" | "1" | "yes" => Some(true),
        "false" | "0" | "no" => Some(false),
        _ => None,
    }
}

fn next_pin_name(shape: &CustomShapeData) -> String {
    for index in 1..=usize::MAX {
        let candidate = format!("pin{index}");
        if shape.find_pin(&candidate).is_none() {
            return candidate;
        }
    }
    "pin".to_string()
}

fn truncate_chars(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        return text.to_string();
    }
    let mut out: String = text.chars().take(max.saturating_sub(1)).collect();
    out.push('…');
    out
}

// ---------------------------------------------------------------------------
// AttrValue helpers
// ---------------------------------------------------------------------------

fn leaf(tag: &str, text: impl Into<String>) -> AttrValue {
    AttrValue::Tagged {
        tag: tag.to_string(),
        attrs: Vec::new(),
        children: Vec::new(),
        text: text.into(),
    }
}

fn pos_attr(tag: &str, pos: (i64, i64)) -> AttrValue {
    AttrValue::Tagged {
        tag: tag.to_string(),
        attrs: vec![
            ("x".to_string(), pos.0.to_string()),
            ("y".to_string(), pos.1.to_string()),
        ],
        children: Vec::new(),
        text: String::new(),
    }
}

fn child_tag<'a>(value: &'a AttrValue, tag: &str) -> Option<&'a AttrValue> {
    value.children().iter().find(|c| c.tag() == Some(tag))
}

fn child_text_at(value: &AttrValue, index: usize) -> Option<String> {
    value.children().get(index).map(|c| c.as_text().to_string())
}

fn pos_from_attr(value: &AttrValue) -> (i64, i64) {
    let x = value
        .attr("x")
        .and_then(|s| s.trim().parse::<i64>().ok())
        .unwrap_or(0);
    let y = value
        .attr("y")
        .and_then(|s| s.trim().parse::<i64>().ok())
        .unwrap_or(0);
    (x, y)
}

fn parse_bool(text: &str) -> bool {
    text.trim().eq_ignore_ascii_case("true")
}

fn include_point(bounds: &mut Option<(f32, f32, f32, f32)>, x: f32, y: f32) {
    match bounds {
        Some((min_x, min_y, max_x, max_y)) => {
            *min_x = min_x.min(x);
            *min_y = min_y.min(y);
            *max_x = max_x.max(x);
            *max_y = max_y.max(y);
        }
        None => *bounds = Some((x, y, x, y)),
    }
}

/// Collects the `In` / `Clock` / `Out` labels of a circuit.
pub fn circuit_pin_names(circuit: &CircuitData) -> (Vec<String>, Vec<String>) {
    let mut inputs = Vec::new();
    let mut outputs = Vec::new();
    for element in &circuit.elements {
        let label = element.attributes.label();
        if label.is_empty() {
            continue;
        }
        match element.element_name.as_str() {
            "In" | "Clock" => inputs.push(label),
            "Out" => outputs.push(label),
            _ => {}
        }
    }
    (inputs, outputs)
}

// ---------------------------------------------------------------------------
// View controller
// ---------------------------------------------------------------------------

/// Events emitted by [`ShapeEditorView`].
#[derive(Clone, Debug, PartialEq)]
pub enum ShapeEditorViewEvent {
    /// The editor was cancelled or closed.
    Close,
    /// Localized message for the shell toast.
    Toast(String),
    /// Validation passed; the edited shape to write back to the `.dig` file.
    Apply(CustomShapeData),
}

/// Modal custom shape editor.
pub struct ShapeEditorView {
    lang: Language,
    state: ShapeEditorState,
    focus_handle: FocusHandle,
    show_grid: bool,
}

impl EventEmitter<ShapeEditorViewEvent> for ShapeEditorView {}

impl Focusable for ShapeEditorView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl ShapeEditorView {
    pub fn new(lang: Language, cx: &mut Context<Self>) -> Self {
        Self::from_shape(CustomShapeData::new(), lang, cx)
    }

    pub fn from_shape(shape: CustomShapeData, lang: Language, cx: &mut Context<Self>) -> Self {
        Self {
            lang,
            state: ShapeEditorState::new(shape),
            focus_handle: cx.focus_handle(),
            show_grid: true,
        }
    }

    pub fn from_attr_value(value: &AttrValue, lang: Language, cx: &mut Context<Self>) -> Self {
        let shape = CustomShapeData::from_attr(value).unwrap_or_default();
        Self::from_shape(shape, lang, cx)
    }

    pub fn from_attrs(attrs: &Attrs, lang: Language, cx: &mut Context<Self>) -> Self {
        match attrs.get(CUSTOM_SHAPE_KEY) {
            Some(value) => Self::from_attr_value(value, lang, cx),
            None => Self::new(lang, cx),
        }
    }

    /// Builds an editor for the current circuit, pre-filling expected pins
    /// from its `In` / `Clock` / `Out` elements.
    pub fn from_circuit(circuit: &CircuitData, lang: Language, cx: &mut Context<Self>) -> Self {
        let mut view = Self::from_attrs(&circuit.attributes, lang, cx);
        let (inputs, outputs) = circuit_pin_names(circuit);
        view.state.set_expected_pins(inputs, outputs);
        view
    }

    pub fn set_language(&mut self, lang: Language, cx: &mut Context<Self>) {
        self.lang = lang;
        cx.notify();
    }

    pub fn shape(&self) -> &CustomShapeData {
        &self.state.shape
    }

    pub fn state(&self) -> &ShapeEditorState {
        &self.state
    }

    pub fn selected(&self) -> Option<ShapeSelection> {
        self.state.selected
    }

    pub fn editing(&self) -> Option<ShapeField> {
        self.state.editing
    }

    pub fn edit_buffer(&self) -> &str {
        &self.state.edit_buffer
    }

    pub fn is_dirty(&self) -> bool {
        self.state.dirty
    }

    pub fn set_shape(&mut self, shape: CustomShapeData, cx: &mut Context<Self>) {
        self.state.set_shape(shape);
        cx.notify();
    }

    pub fn set_expected_pins(
        &mut self,
        inputs: Vec<String>,
        outputs: Vec<String>,
        cx: &mut Context<Self>,
    ) {
        self.state.set_expected_pins(inputs, outputs);
        cx.notify();
    }

    pub fn select(&mut self, selection: Option<ShapeSelection>, cx: &mut Context<Self>) {
        self.state.select(selection);
        cx.notify();
    }

    pub fn add_drawable(&mut self, kind: ShapeDrawableKind, cx: &mut Context<Self>) {
        self.state.add_drawable(kind);
        cx.notify();
    }

    pub fn add_pin(&mut self, cx: &mut Context<Self>) {
        self.state.add_pin();
        cx.notify();
    }

    pub fn add_label(&mut self, cx: &mut Context<Self>) {
        self.state.add_label();
        cx.notify();
    }

    pub fn remove_selected(&mut self, cx: &mut Context<Self>) -> bool {
        let removed = self.state.remove_selected();
        cx.notify();
        removed
    }

    pub fn update_drawable(
        &mut self,
        index: usize,
        drawable: ShapeDrawable,
        cx: &mut Context<Self>,
    ) -> bool {
        let changed = self.state.update_drawable(index, drawable);
        cx.notify();
        changed
    }

    pub fn update_pin(&mut self, index: usize, pin: ShapePin, cx: &mut Context<Self>) -> bool {
        let changed = self.state.update_pin(index, pin);
        cx.notify();
        changed
    }

    pub fn set_label(&mut self, label: Option<ShapeText>, cx: &mut Context<Self>) -> bool {
        let changed = self.state.set_label(label);
        cx.notify();
        changed
    }

    pub fn nudge_selected(&mut self, dx: i64, dy: i64, cx: &mut Context<Self>) -> bool {
        let moved = self.state.nudge_selected(dx, dy);
        cx.notify();
        moved
    }

    pub fn toggle_filled(&mut self, cx: &mut Context<Self>) -> bool {
        let changed = self.state.toggle_filled();
        cx.notify();
        changed
    }

    pub fn toggle_even_odd(&mut self, cx: &mut Context<Self>) -> bool {
        let changed = self.state.toggle_even_odd();
        cx.notify();
        changed
    }

    pub fn toggle_show_label(&mut self, cx: &mut Context<Self>) -> bool {
        let changed = self.state.toggle_show_label();
        cx.notify();
        changed
    }

    pub fn cycle_orientation(&mut self, forward: bool, cx: &mut Context<Self>) -> bool {
        let changed = self.state.cycle_orientation(forward);
        cx.notify();
        changed
    }

    pub fn begin_edit(&mut self, field: ShapeField, cx: &mut Context<Self>) -> bool {
        let started = self.state.begin_edit(field);
        cx.notify();
        started
    }

    pub fn commit_edit(&mut self, cx: &mut Context<Self>) -> bool {
        let changed = self.state.commit_edit();
        cx.notify();
        changed
    }

    pub fn cancel_edit(&mut self, cx: &mut Context<Self>) {
        self.state.cancel_edit();
        cx.notify();
    }

    pub fn validate(&self) -> Result<(), ShapeError> {
        self.state.validate()
    }

    pub fn to_attr(&self) -> AttrValue {
        self.state.shape.to_attr()
    }

    pub fn apply_to_attrs(&self, attrs: &mut Attrs) {
        self.state.shape.apply_to_attrs(attrs);
    }

    /// Validates and emits [`ShapeEditorViewEvent::Apply`], or a toast on error.
    pub fn apply(&mut self, cx: &mut Context<Self>) {
        self.state.commit_edit();
        match self.state.validate() {
            Ok(()) => {
                self.state.dirty = false;
                cx.emit(ShapeEditorViewEvent::Apply(self.state.shape.clone()));
            }
            Err(error) => {
                cx.emit(ShapeEditorViewEvent::Toast(error.message(self.lang)));
            }
        }
        cx.notify();
    }

    fn on_key_down(&mut self, ev: &KeyDownEvent, _window: &mut Window, cx: &mut Context<Self>) {
        let ks = &ev.keystroke;
        let key = ks.key.as_str();
        let ctrl = ks.modifiers.control || ks.modifiers.platform;
        if key == "escape" {
            cx.stop_propagation();
            if self.state.editing.is_some() {
                self.state.cancel_edit();
                cx.notify();
            } else {
                cx.emit(ShapeEditorViewEvent::Close);
            }
            return;
        }
        if (key == "enter" || key == "return") && (ctrl || self.state.editing.is_none()) {
            cx.stop_propagation();
            self.apply(cx);
            return;
        }
        if self.state.edit_key(key, ks.key_char.as_deref()) {
            cx.stop_propagation();
            cx.notify();
        }
    }

    fn on_property_click(
        &mut self,
        field: ShapeField,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(prop) = self.state.property(field) else {
            return;
        };
        match prop.kind {
            PropertyKind::Bool | PropertyKind::Choice => {
                self.state.toggle_property(field);
            }
            _ => {
                self.state.begin_edit(field);
            }
        }
        window.focus(&self.focus_handle, cx);
        cx.notify();
    }

    fn on_preview_click(
        &mut self,
        position: Point<Pixels>,
        bounds: PreviewBounds,
        cx: &mut Context<Self>,
    ) {
        if bounds.width <= 0.0 || bounds.height <= 0.0 {
            return;
        }
        let local_x = position.x.as_f32() - bounds.origin_x;
        let local_y = position.y.as_f32() - bounds.origin_y;
        let transform = FitTransform::fit(&self.state.shape, bounds.width, bounds.height);
        let (world_x, world_y) = transform.screen_to_world(local_x, local_y);
        let radius = PIN_HIT_RADIUS / transform.scale.max(MIN_SCALE);
        let selection = hit_test(&self.state.shape, world_x, world_y, radius);
        if self.state.selected != selection || self.state.editing.is_some() {
            self.state.select(selection);
            cx.notify();
        }
    }

    fn render_header(&self, theme: &Theme, cx: &mut Context<Self>) -> Div {
        let tokens = &theme.tokens;
        let lang = self.lang;
        let pins = format_placeholders(
            t(lang, "shape.pin_count"),
            &[&self.state.shape.pins.len().to_string()],
        );
        let drawables = format_placeholders(
            t(lang, "shape.drawable_count"),
            &[&self.state.shape.drawables.len().to_string()],
        );
        let close = widgets::button(
            theme,
            "shape-view-close",
            t(lang, "view.close"),
            ButtonVariant::Ghost,
            ButtonSize::Sm,
            ControlState::new(),
            None,
        )
        .on_click(cx.listener(|_, _: &ClickEvent, _window, cx| {
            cx.emit(ShapeEditorViewEvent::Close);
        }));
        div()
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
                    .min_w(px(0.))
                    .child(
                        div()
                            .text_size(px(theme.sizes.sm))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(tokens.ink)
                            .whitespace_nowrap()
                            .child(t(lang, "shape.title")),
                    )
                    .child(
                        div()
                            .font_family(theme.fonts.mono.clone())
                            .text_size(px(theme.sizes.xs))
                            .text_color(tokens.ink3)
                            .whitespace_nowrap()
                            .child(format!("{pins} · {drawables}")),
                    ),
            )
            .child(close)
    }

    fn render_toolbar(&self, theme: &Theme, cx: &mut Context<Self>) -> Div {
        let tokens = &theme.tokens;
        let lang = self.lang;
        let mut bar = div()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(space::S1))
            .h(px(theme.layout.toolbar))
            .px(px(space::S3))
            .bg(tokens.bg)
            .border_b_1()
            .border_color(tokens.line);
        for kind in ShapeDrawableKind::ALL {
            let button = widgets::button(
                theme,
                ElementId::Name(format!("shape-add-{}", kind.label_key()).into()),
                t(lang, kind.label_key()),
                ButtonVariant::Secondary,
                ButtonSize::Sm,
                ControlState::new(),
                None,
            )
            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                this.add_drawable(kind, cx);
                window.focus(&this.focus_handle, cx);
            }));
            bar = bar.child(button);
        }
        let add_pin = widgets::button(
            theme,
            "shape-add-pin",
            t(lang, "shape.add_pin"),
            ButtonVariant::Secondary,
            ButtonSize::Sm,
            ControlState::new(),
            None,
        )
        .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
            this.add_pin(cx);
            window.focus(&this.focus_handle, cx);
        }));
        let add_label = widgets::button(
            theme,
            "shape-add-label",
            t(lang, "shape.add_label"),
            ButtonVariant::Secondary,
            ButtonSize::Sm,
            ControlState::new(),
            None,
        )
        .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
            this.add_label(cx);
            window.focus(&this.focus_handle, cx);
        }));
        let has_selection = self.state.selected.is_some();
        let delete = widgets::button(
            theme,
            "shape-delete",
            t(lang, "view.delete"),
            ButtonVariant::Ghost,
            ButtonSize::Sm,
            ControlState::new().with_disabled(!has_selection),
            None,
        );
        let delete = if has_selection {
            delete.on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                this.remove_selected(cx);
                window.focus(&this.focus_handle, cx);
            }))
        } else {
            delete
        };
        bar.child(add_pin)
            .child(add_label)
            .child(div().flex_1())
            .child(delete)
    }

    fn render_sidebar(&self, theme: &Theme, cx: &mut Context<Self>) -> Div {
        let tokens = &theme.tokens;
        let lang = self.lang;
        let mut list = div()
            .id("shape-list")
            .flex()
            .flex_col()
            .gap(px(space::S0))
            .flex_1()
            .min_h(px(0.))
            .overflow_y_scroll();
        list = list.child(section_label(theme, t(lang, "shape.drawables")));
        if self.state.shape.drawables.is_empty() {
            list = list.child(empty_hint(theme, t(lang, "view.empty")));
        }
        for (index, drawable) in self.state.shape.drawables.iter().enumerate() {
            let selected = self.state.selected == Some(ShapeSelection::Drawable(index));
            let label = t(lang, drawable.kind().label_key()).to_string();
            let summary = drawable.summary();
            let row = list_row(theme, selected, label, summary)
                .id(("shape-drawable-row", index))
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                    this.select(Some(ShapeSelection::Drawable(index)), cx);
                    window.focus(&this.focus_handle, cx);
                }));
            list = list.child(row);
        }
        list = list.child(section_label(theme, t(lang, "help.pins")));
        if self.state.shape.pins.is_empty() {
            list = list.child(empty_hint(theme, t(lang, "view.empty")));
        }
        for (index, pin) in self.state.shape.pins.iter().enumerate() {
            let selected = self.state.selected == Some(ShapeSelection::Pin(index));
            let summary = format!("({}, {})", pin.pos.0, pin.pos.1);
            let row = list_row(theme, selected, pin.name.clone(), summary)
                .id(("shape-pin-row", index))
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                    this.select(Some(ShapeSelection::Pin(index)), cx);
                    window.focus(&this.focus_handle, cx);
                }));
            list = list.child(row);
        }
        if let Some(label) = &self.state.shape.label {
            list = list.child(section_label(theme, t(lang, "shape.label")));
            let selected = self.state.selected == Some(ShapeSelection::Label);
            let summary = format!("({}, {})", label.p1.0, label.p1.1);
            let row = list_row(theme, selected, t(lang, "shape.label").to_string(), summary)
                .id("shape-label-row")
                .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                    this.select(Some(ShapeSelection::Label), cx);
                    window.focus(&this.focus_handle, cx);
                }));
            list = list.child(row);
        }

        let properties = self.render_properties(theme, cx);
        div()
            .flex()
            .flex_col()
            .w(px(theme.layout.left_panel + SIDEBAR_EXTRA))
            .flex_shrink_0()
            .min_h(px(0.))
            .border_r_1()
            .border_color(tokens.line)
            .child(div().flex_1().min_h(px(0.)).p(px(space::S2)).child(list))
            .child(div().h(px(widgets::HAIRLINE)).bg(tokens.line))
            .child(
                div()
                    .id("shape-properties")
                    .flex()
                    .flex_col()
                    .gap(px(space::S1))
                    .max_h(px(theme.layout.row * 11.0))
                    .overflow_y_scroll()
                    .p(px(space::S2))
                    .child(properties),
            )
    }

    fn render_properties(&self, theme: &Theme, cx: &mut Context<Self>) -> Div {
        let tokens = &theme.tokens;
        let lang = self.lang;
        let properties = self.state.properties();
        if properties.is_empty() {
            return div().child(empty_hint(theme, t(lang, "shape.no_selection")));
        }
        let mut panel = div().flex().flex_col().gap(px(space::S1));
        for prop in properties {
            let field = prop.field;
            let editing = self.state.editing == Some(field);
            let display = if editing {
                format!("{}|", self.state.edit_buffer)
            } else {
                prop.value.clone()
            };
            let value_color = if editing { tokens.accent } else { tokens.ink };
            let border = if editing {
                tokens.accent
            } else {
                tokens.line_control
            };
            let mut value_box = div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(space::S1))
                .flex_1()
                .min_w(px(0.))
                .h(px(theme.layout.control - space::S1))
                .px(px(space::S2))
                .rounded(px(theme.radii.sm))
                .border_1()
                .border_color(border)
                .bg(tokens.raised)
                .text_size(px(theme.sizes.xs))
                .font_family(theme.fonts.mono.clone())
                .text_color(value_color)
                .cursor_pointer()
                .child(div().flex_1().min_w(px(0.)).truncate().child(display));
            if matches!(prop.kind, PropertyKind::Color)
                && let Some(color) = ShapeColor::from_hex(&prop.value)
            {
                value_box = value_box.child(
                    div()
                        .w(px(theme.sizes.sm))
                        .h(px(theme.sizes.sm))
                        .flex_shrink_0()
                        .rounded(px(theme.radii.xs))
                        .border_1()
                        .border_color(tokens.line_control)
                        .bg(color.to_rgba()),
                );
            }
            let row = div()
                .id(("shape-prop", field as usize))
                .flex()
                .flex_row()
                .items_center()
                .gap(px(space::S2))
                .cursor_pointer()
                .child(
                    div()
                        .w(px(theme.layout.row * 3.0))
                        .flex_shrink_0()
                        .text_size(px(theme.sizes.xs))
                        .text_color(tokens.ink2)
                        .truncate()
                        .child(t(lang, prop.label_key)),
                )
                .child(value_box)
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                    this.on_property_click(field, window, cx);
                }));
            panel = panel.child(row);
        }
        panel
    }

    fn render_preview(&self, theme: &Theme, cx: &mut Context<Self>) -> Div {
        let tokens = &theme.tokens;
        let lang = self.lang;
        let bounds = Rc::new(RefCell::new(PreviewBounds::default()));
        let bounds_pre = bounds.clone();
        let data = ShapePaintData {
            theme: theme.clone(),
            shape: self.state.shape.clone(),
            selected: self.state.selected,
            lang,
            show_grid: self.show_grid,
            expected_inputs: self.state.expected_inputs.clone(),
            expected_outputs: self.state.expected_outputs.clone(),
        };
        let prepaint = move |b: Bounds<Pixels>, _window: &mut Window, _cx: &mut App| {
            *bounds_pre.borrow_mut() = PreviewBounds {
                origin_x: b.origin.x.as_f32(),
                origin_y: b.origin.y.as_f32(),
                width: b.size.width.as_f32(),
                height: b.size.height.as_f32(),
            };
            data
        };
        let paint =
            move |b: Bounds<Pixels>, data: ShapePaintData, window: &mut Window, cx: &mut App| {
                paint_shape_preview(b, &data, window, cx);
            };
        let bounds_click = bounds.clone();
        div()
            .relative()
            .flex_1()
            .min_w(px(0.))
            .min_h(px(0.))
            .overflow_hidden()
            .bg(tokens.bg)
            .cursor(CursorStyle::PointingHand)
            .child(
                canvas(prepaint, paint)
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full(),
            )
            .on_mouse_down(
                gpui::MouseButton::Left,
                cx.listener(move |this, event: &gpui::MouseDownEvent, window, cx| {
                    let b = *bounds_click.borrow();
                    this.on_preview_click(event.position, b, cx);
                    window.focus(&this.focus_handle, cx);
                }),
            )
    }

    fn render_footer(&self, theme: &Theme, cx: &mut Context<Self>) -> Div {
        let tokens = &theme.tokens;
        let lang = self.lang;
        let cancel = widgets::button(
            theme,
            "shape-cancel",
            t(lang, "view.cancel"),
            ButtonVariant::Secondary,
            ButtonSize::Sm,
            ControlState::new(),
            None,
        )
        .on_click(cx.listener(|_, _: &ClickEvent, _window, cx| {
            cx.emit(ShapeEditorViewEvent::Close);
        }));
        let apply = widgets::button(
            theme,
            "shape-apply",
            t(lang, "view.apply"),
            ButtonVariant::Primary,
            ButtonSize::Sm,
            ControlState::new(),
            None,
        )
        .on_click(cx.listener(|this, _: &ClickEvent, _window, cx| this.apply(cx)));
        div()
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .gap(px(space::S3))
            .h(px(theme.layout.toolbar))
            .px(px(space::S3))
            .bg(tokens.surface)
            .border_t_1()
            .border_color(tokens.line)
            .child(
                div()
                    .text_size(px(theme.sizes.xs))
                    .text_color(tokens.ink3)
                    .truncate()
                    .child(t(lang, "shape.hint")),
            )
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(space::S2))
                    .child(cancel)
                    .child(apply),
            )
    }
}

impl Render for ShapeEditorView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = Theme::of(cx).clone();
        let (overlay_w, overlay_h) = skin::fit_overlay_size(
            window,
            theme.layout.palette_width * SHAPE_WIDTH_SCALE,
            theme.layout.row * SHAPE_HEIGHT_ROWS,
        );
        skin::glass_overlay(&theme)
            .flex()
            .flex_col()
            .w(px(overlay_w))
            .h(px(overlay_h))
            .overflow_hidden()
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(Self::on_key_down))
            .child(self.render_header(&theme, cx))
            .child(self.render_toolbar(&theme, cx))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .flex_1()
                    .min_h(px(0.))
                    .child(self.render_sidebar(&theme, cx))
                    .child(self.render_preview(&theme, cx)),
            )
            .child(self.render_footer(&theme, cx))
    }
}

// ---------------------------------------------------------------------------
// Preview painting
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, Default)]
struct PreviewBounds {
    origin_x: f32,
    origin_y: f32,
    width: f32,
    height: f32,
}

#[derive(Clone, Copy, Debug)]
struct FitTransform {
    scale: f32,
    offset_x: f32,
    offset_y: f32,
}

impl FitTransform {
    fn fit(shape: &CustomShapeData, width: f32, height: f32) -> Self {
        let (min_x, min_y, max_x, max_y) = shape.bounds().unwrap_or(EMPTY_BOUNDS);
        let world_w = (max_x - min_x).max(1.0);
        let world_h = (max_y - min_y).max(1.0);
        let avail_w = (width - PREVIEW_MARGIN * 2.0).max(1.0);
        let avail_h = (height - PREVIEW_MARGIN * 2.0).max(1.0);
        let scale = (avail_w / world_w)
            .min(avail_h / world_h)
            .clamp(MIN_SCALE, MAX_SCALE);
        let offset_x = PREVIEW_MARGIN + (avail_w - world_w * scale) * 0.5 - min_x * scale;
        let offset_y = PREVIEW_MARGIN + (avail_h - world_h * scale) * 0.5 - min_y * scale;
        Self {
            scale,
            offset_x,
            offset_y,
        }
    }

    fn world_to_screen(&self, x: f32, y: f32) -> (f32, f32) {
        (
            self.offset_x + x * self.scale,
            self.offset_y + y * self.scale,
        )
    }

    fn screen_to_world(&self, x: f32, y: f32) -> (f32, f32) {
        (
            (x - self.offset_x) / self.scale,
            (y - self.offset_y) / self.scale,
        )
    }
}

#[derive(Clone)]
struct ShapePaintData {
    theme: Theme,
    shape: CustomShapeData,
    selected: Option<ShapeSelection>,
    lang: Language,
    show_grid: bool,
    expected_inputs: Vec<String>,
    expected_outputs: Vec<String>,
}

fn paint_shape_preview(
    bounds: Bounds<Pixels>,
    data: &ShapePaintData,
    window: &mut Window,
    cx: &mut App,
) {
    let theme = &data.theme;
    let tokens = &theme.tokens;
    let width = bounds.size.width.as_f32();
    let height = bounds.size.height.as_f32();
    if width <= 0.0 || height <= 0.0 {
        return;
    }
    let origin = bounds.origin;
    paint_rect(window, bounds, Some(tokens.bg), None, 0.0);
    let transform = FitTransform::fit(&data.shape, width, height);
    let to_screen = |x: f32, y: f32| -> (f32, f32) {
        let (sx, sy) = transform.world_to_screen(x, y);
        (origin.x.as_f32() + sx, origin.y.as_f32() + sy)
    };

    if data.show_grid {
        let (vis_min_x, vis_min_y) = transform.screen_to_world(0.0, 0.0);
        let (vis_max_x, vis_max_y) = transform.screen_to_world(width, height);
        let start_x = (vis_min_x / GRID_STEP).floor() as i64;
        let end_x = (vis_max_x / GRID_STEP).ceil() as i64;
        let start_y = (vis_min_y / GRID_STEP).floor() as i64;
        let end_y = (vis_max_y / GRID_STEP).ceil() as i64;
        for gy in start_y..=end_y {
            for gx in start_x..=end_x {
                let (sx, sy) = to_screen(gx as f32 * GRID_STEP, gy as f32 * GRID_STEP);
                let major = gx % GRID_MAJOR_EVERY == 0 && gy % GRID_MAJOR_EVERY == 0;
                let color = if major {
                    tokens.canvas_grid_major
                } else {
                    tokens.canvas_grid
                };
                paint_circle(window, point(px(sx), px(sy)), space::PX, Some(color), None);
            }
        }
    }

    for (index, drawable) in data.shape.drawables.iter().enumerate() {
        paint_drawable(window, cx, theme, drawable, &to_screen, transform.scale);
        if data.selected == Some(ShapeSelection::Drawable(index))
            && let Some((x0, y0, x1, y1)) = drawable.bounds()
        {
            let (sx0, sy0) = to_screen(x0, y0);
            let (sx1, sy1) = to_screen(x1, y1);
            paint_selection_box(window, sx0, sy0, sx1, sy1, tokens.accent);
        }
    }

    if let Some(label) = &data.shape.label {
        let placeholder = t(data.lang, "shape.label_preview");
        let text = if label.text.trim().is_empty() {
            placeholder
        } else {
            label.text.as_str()
        };
        let color = if label.text.trim().is_empty() {
            tokens.ink3
        } else {
            label.color.to_rgba()
        };
        let (sx, sy) = to_screen(label.p1.0 as f32, label.p1.1 as f32);
        let size_px = (label.size as f32 * transform.scale).clamp(6.0, 200.0);
        paint_text(
            window,
            cx,
            text,
            sx,
            sy,
            size_px,
            color,
            &theme.fonts.ui,
            FontWeight::MEDIUM,
            label.orientation,
        );
        if data.selected == Some(ShapeSelection::Label) {
            let (x0, y0, x1, y1) = label.bounds(placeholder);
            let (sx0, sy0) = to_screen(x0, y0);
            let (sx1, sy1) = to_screen(x1, y1);
            paint_selection_box(window, sx0, sy0, sx1, sy1, tokens.accent);
        }
    }

    for (index, pin) in data.shape.pins.iter().enumerate() {
        let (sx, sy) = to_screen(pin.pos.0 as f32, pin.pos.1 as f32);
        let color = if data.expected_outputs.iter().any(|n| n == &pin.name) {
            tokens.wire_hi
        } else if data.expected_inputs.iter().any(|n| n == &pin.name) {
            tokens.wire_lo
        } else {
            tokens.accent
        };
        let selected = data.selected == Some(ShapeSelection::Pin(index));
        paint_circle(
            window,
            point(px(sx), px(sy)),
            PIN_MARKER_RADIUS,
            Some(color),
            Some((widgets::HAIRLINE, tokens.bg)),
        );
        if selected {
            paint_circle(
                window,
                point(px(sx), px(sy)),
                PIN_MARKER_RADIUS + 3.0,
                None,
                Some((widgets::ACCENT_STROKE, tokens.accent)),
            );
        }
        if pin.show_label || selected {
            paint_text(
                window,
                cx,
                &pin.name,
                sx + PIN_MARKER_RADIUS + space::S1,
                sy,
                theme.sizes.xs,
                tokens.ink2,
                &theme.fonts.mono,
                FontWeight::MEDIUM,
                TextOrientation::LeftCenter,
            );
        }
    }
}

fn paint_drawable(
    window: &mut Window,
    cx: &mut App,
    theme: &Theme,
    drawable: &ShapeDrawable,
    to_screen: &impl Fn(f32, f32) -> (f32, f32),
    scale: f32,
) {
    match drawable {
        ShapeDrawable::Poly {
            path,
            even_odd: _,
            thickness,
            filled,
            color,
        } => {
            let Ok(segments) = parse_poly_path(path) else {
                return;
            };
            let color = color.to_rgba();
            if *filled
                && let Some(pb) = build_path(&segments, to_screen, false)
                && let Ok(path) = pb.build()
            {
                window.paint_path(path, color);
            }
            if *thickness > 0
                && let Some(pb) = build_path(&segments, to_screen, true)
            {
                let width = (*thickness as f32 * scale).max(0.5);
                let pb = pb.with_style(PathStyle::Stroke(StrokeOptions {
                    line_width: width,
                    line_cap: LineCap::Butt,
                    line_join: LineJoin::Miter,
                    miter_limit: 4.0,
                }));
                if let Ok(path) = pb.build() {
                    window.paint_path(path, color);
                }
            }
        }
        ShapeDrawable::Line {
            p1,
            p2,
            thickness,
            color,
        } => {
            let (x1, y1) = to_screen(p1.0 as f32, p1.1 as f32);
            let (x2, y2) = to_screen(p2.0 as f32, p2.1 as f32);
            let width = (*thickness as f32 * scale).max(0.5);
            paint_line(
                window,
                point(px(x1), px(y1)),
                point(px(x2), px(y2)),
                color.to_rgba(),
                width,
            );
        }
        ShapeDrawable::Circle {
            p1,
            p2,
            thickness,
            color,
            filled,
        } => {
            let (x1, y1) = to_screen(p1.0 as f32, p1.1 as f32);
            let (x2, y2) = to_screen(p2.0 as f32, p2.1 as f32);
            let left = x1.min(x2);
            let top = y1.min(y2);
            let right = x1.max(x2);
            let bottom = y1.max(y2);
            let rx = (right - left) * 0.5;
            let ry = (bottom - top) * 0.5;
            if rx <= 0.0 || ry <= 0.0 {
                return;
            }
            let center = ((left + right) * 0.5, (top + bottom) * 0.5);
            let color = color.to_rgba();
            if *filled {
                let mut pb = PathBuilder::fill();
                add_ellipse(&mut pb, center, rx, ry);
                if let Ok(path) = pb.build() {
                    window.paint_path(path, color);
                }
            }
            if *thickness > 0 {
                let width = (*thickness as f32 * scale).max(0.5);
                let mut pb =
                    PathBuilder::stroke(px(width)).with_style(PathStyle::Stroke(StrokeOptions {
                        line_width: width,
                        line_cap: LineCap::Butt,
                        line_join: LineJoin::Miter,
                        miter_limit: 4.0,
                    }));
                add_ellipse(&mut pb, center, rx, ry);
                if let Ok(path) = pb.build() {
                    window.paint_path(path, color);
                }
            }
        }
        ShapeDrawable::Text(text) => {
            let (sx, sy) = to_screen(text.p1.0 as f32, text.p1.1 as f32);
            let size_px = (text.size as f32 * scale).clamp(6.0, 200.0);
            paint_text(
                window,
                cx,
                &text.text,
                sx,
                sy,
                size_px,
                text.color.to_rgba(),
                &theme.fonts.ui,
                FontWeight::NORMAL,
                text.orientation,
            );
        }
    }
}

fn build_path(
    segments: &[PathSegment],
    to_screen: &impl Fn(f32, f32) -> (f32, f32),
    stroke: bool,
) -> Option<PathBuilder> {
    let mut pb = if stroke {
        PathBuilder::stroke(px(1.0))
    } else {
        PathBuilder::fill()
    };
    let mut has_move = false;
    for segment in segments {
        match *segment {
            PathSegment::Move(p) => {
                let (x, y) = to_screen(p.0, p.1);
                pb.move_to(point(px(x), px(y)));
                has_move = true;
            }
            PathSegment::Line(p) => {
                let (x, y) = to_screen(p.0, p.1);
                if !has_move {
                    pb.move_to(point(px(x), px(y)));
                    has_move = true;
                } else {
                    pb.line_to(point(px(x), px(y)));
                }
            }
            PathSegment::Cubic { c1, c2, to } => {
                let (x1, y1) = to_screen(c1.0, c1.1);
                let (x2, y2) = to_screen(c2.0, c2.1);
                let (x, y) = to_screen(to.0, to.1);
                pb.cubic_bezier_to(
                    point(px(x), px(y)),
                    point(px(x1), px(y1)),
                    point(px(x2), px(y2)),
                );
            }
            PathSegment::Quad { ctrl, to } => {
                let (cx, cy) = to_screen(ctrl.0, ctrl.1);
                let (x, y) = to_screen(to.0, to.1);
                pb.curve_to(point(px(x), px(y)), point(px(cx), px(cy)));
            }
            PathSegment::Close => pb.close(),
        }
    }
    has_move.then_some(pb)
}

fn add_ellipse(pb: &mut PathBuilder, center: (f32, f32), rx: f32, ry: f32) {
    const KAPPA: f32 = 0.552_284_8;
    let (cx, cy) = center;
    let kx = rx * KAPPA;
    let ky = ry * KAPPA;
    pb.move_to(point(px(cx + rx), px(cy)));
    pb.cubic_bezier_to(
        point(px(cx), px(cy + ry)),
        point(px(cx + rx), px(cy + ky)),
        point(px(cx + kx), px(cy + ry)),
    );
    pb.cubic_bezier_to(
        point(px(cx - rx), px(cy)),
        point(px(cx - kx), px(cy + ry)),
        point(px(cx - rx), px(cy + ky)),
    );
    pb.cubic_bezier_to(
        point(px(cx), px(cy - ry)),
        point(px(cx - rx), px(cy - ky)),
        point(px(cx - kx), px(cy - ry)),
    );
    pb.cubic_bezier_to(
        point(px(cx + rx), px(cy)),
        point(px(cx + kx), px(cy - ry)),
        point(px(cx + rx), px(cy - ky)),
    );
    pb.close();
}

fn paint_selection_box(window: &mut Window, x0: f32, y0: f32, x1: f32, y1: f32, color: Rgba) {
    let pad = space::S1;
    let left = x0.min(x1) - pad;
    let top = y0.min(y1) - pad;
    let width = (x1 - x0).abs() + pad * 2.0;
    let height = (y1 - y0).abs() + pad * 2.0;
    paint_rect(
        window,
        Bounds::new(point(px(left), px(top)), size(px(width), px(height))),
        None,
        Some((widgets::ACCENT_STROKE, color)),
        space::S1,
    );
}

fn paint_rect(
    window: &mut Window,
    bounds: Bounds<Pixels>,
    fill: Option<Rgba>,
    border: Option<(f32, Rgba)>,
    radius: f32,
) {
    let bg: Hsla = fill.map(Hsla::from).unwrap_or_else(transparent_black);
    let (bw, bc) = match border {
        Some((width, color)) => (px(width.max(0.0)), Hsla::from(color)),
        None => (px(0.0), transparent_black()),
    };
    window.paint_quad(quad(
        bounds,
        px(radius.max(0.0)),
        bg,
        bw,
        bc,
        BorderStyle::Solid,
    ));
}

fn paint_line(
    window: &mut Window,
    from: Point<Pixels>,
    to: Point<Pixels>,
    color: Rgba,
    width: f32,
) {
    let mut pb =
        PathBuilder::stroke(px(width.max(0.5))).with_style(PathStyle::Stroke(StrokeOptions {
            line_width: width.max(0.5),
            line_cap: LineCap::Butt,
            line_join: LineJoin::Miter,
            miter_limit: 4.0,
        }));
    pb.move_to(from);
    pb.line_to(to);
    if let Ok(path) = pb.build() {
        window.paint_path(path, color);
    }
}

fn paint_circle(
    window: &mut Window,
    center: Point<Pixels>,
    radius: f32,
    fill: Option<Rgba>,
    border: Option<(f32, Rgba)>,
) {
    let r = radius.max(0.5);
    let bounds = Bounds::new(
        point(px(center.x.as_f32() - r), px(center.y.as_f32() - r)),
        size(px(r * 2.0), px(r * 2.0)),
    );
    paint_rect(window, bounds, fill, border, r);
}

#[allow(clippy::too_many_arguments)]
fn paint_text(
    window: &mut Window,
    cx: &mut App,
    text: &str,
    x: f32,
    y: f32,
    size_px: f32,
    color: Rgba,
    family: &str,
    weight: FontWeight,
    orientation: TextOrientation,
) {
    if text.is_empty() {
        return;
    }
    let run = TextRun {
        len: text.len(),
        font: Font {
            weight,
            ..font(family.to_owned())
        },
        color: Hsla::from(color),
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    let line = window.text_system().shape_line(
        SharedString::from(text.to_owned()),
        px(size_px),
        &[run],
        None,
    );
    let width = line.width().as_f32();
    let (ax, ay) = orientation.anchor();
    let left = x - ax * width;
    let top = y - (1.0 - ay) * size_px;
    let _ = line.paint(
        point(px(left), px(top)),
        px(size_px * 1.25),
        gpui::TextAlign::Left,
        None,
        window,
        cx,
    );
}

fn hit_test(
    shape: &CustomShapeData,
    world_x: f32,
    world_y: f32,
    radius: f32,
) -> Option<ShapeSelection> {
    for (index, pin) in shape.pins.iter().enumerate() {
        let dx = pin.pos.0 as f32 - world_x;
        let dy = pin.pos.1 as f32 - world_y;
        if dx * dx + dy * dy <= radius * radius {
            return Some(ShapeSelection::Pin(index));
        }
    }
    if let Some(label) = &shape.label {
        let (x0, y0, x1, y1) = label.bounds("Label");
        if world_x >= x0 - radius
            && world_x <= x1 + radius
            && world_y >= y0 - radius
            && world_y <= y1 + radius
        {
            return Some(ShapeSelection::Label);
        }
    }
    for (index, drawable) in shape.drawables.iter().enumerate().rev() {
        if let Some((x0, y0, x1, y1)) = drawable.bounds()
            && world_x >= x0 - radius
            && world_x <= x1 + radius
            && world_y >= y0 - radius
            && world_y <= y1 + radius
        {
            return Some(ShapeSelection::Drawable(index));
        }
    }
    None
}

// ---------------------------------------------------------------------------
// Small UI helpers
// ---------------------------------------------------------------------------

fn section_label(theme: &Theme, text: impl Into<SharedString>) -> Div {
    div()
        .px(px(space::S1))
        .pt(px(space::S2))
        .pb(px(space::S0))
        .text_size(px(theme.sizes.xs))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(theme.tokens.ink3)
        .child(text.into())
}

fn empty_hint(theme: &Theme, text: impl Into<SharedString>) -> Div {
    div()
        .px(px(space::S2))
        .py(px(space::S1))
        .text_size(px(theme.sizes.xs))
        .text_color(theme.tokens.ink3)
        .child(text.into())
}

fn list_row(theme: &Theme, selected: bool, label: String, summary: String) -> Div {
    let tokens = &theme.tokens;
    div()
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .gap(px(space::S2))
        .min_h(px(theme.layout.row))
        .px(px(space::S2))
        .rounded(px(theme.radii.sm))
        .bg(if selected {
            tokens.selection
        } else {
            skin::alpha(tokens.raised, 0.0)
        })
        .cursor_pointer()
        .hover(|style| {
            style.bg(if selected {
                skin::mix(tokens.selection, tokens.glass_rim, 0.35)
            } else {
                tokens.hover
            })
        })
        .child(
            div()
                .text_size(px(theme.sizes.xs))
                .font_weight(if selected {
                    FontWeight::SEMIBOLD
                } else {
                    FontWeight::MEDIUM
                })
                .text_color(if selected { tokens.accent } else { tokens.ink })
                .truncate()
                .child(label),
        )
        .child(
            div()
                .font_family(theme.fonts.mono.clone())
                .text_size(px(theme.sizes.xs))
                .text_color(tokens.ink3)
                .truncate()
                .child(summary),
        )
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use digital_formats::DigFile;

    const FULL_ADDER_SHAPE: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<circuit>
  <version>1</version>
  <attributes>
    <entry>
      <string>shapeType</string>
      <shapeType>CUSTOM</shapeType>
    </entry>
    <entry>
      <string>customShape</string>
      <shape>
        <pins>
          <entry>
            <string>A_i</string>
            <pin>
              <pos x="20" y="0"/>
              <showLabel>false</showLabel>
            </pin>
          </entry>
          <entry>
            <string>C_{i-1}</string>
            <pin>
              <pos x="0" y="40"/>
              <showLabel>true</showLabel>
            </pin>
          </entry>
          <entry>
            <string>C_i</string>
            <pin>
              <pos x="80" y="40"/>
              <showLabel>false</showLabel>
            </pin>
          </entry>
        </pins>
        <drawables>
          <poly>
            <poly path="M 0,0 L 80,0 L 80,80 L 0,80 Z" evenOdd="false"/>
            <thickness>4</thickness>
            <filled>false</filled>
            <color>
              <red>0</red>
              <green>0</green>
              <blue>0</blue>
              <alpha>255</alpha>
            </color>
          </poly>
          <circle>
            <p1 x="21" y="-9"/>
            <p2 x="38" y="9"/>
            <thickness>4</thickness>
            <color>
              <red>0</red>
              <green>0</green>
              <blue>0</blue>
              <alpha>255</alpha>
            </color>
            <filled>false</filled>
          </circle>
          <text>
            <p1 x="10" y="21"/>
            <p2 x="11" y="21"/>
            <text>A_i</text>
            <orientation>LEFTBOTTOM</orientation>
            <size>18</size>
            <color>
              <red>128</red>
              <green>128</green>
              <blue>128</blue>
              <alpha>255</alpha>
            </color>
          </text>
        </drawables>
        <label>
          <p1 x="22" y="-21"/>
          <p2 x="23" y="-21"/>
          <text></text>
          <orientation>CENTERBOTTOM</orientation>
          <size>24</size>
          <color>
            <red>0</red>
            <green>0</green>
            <blue>0</blue>
            <alpha>255</alpha>
          </color>
        </label>
      </shape>
    </entry>
  </attributes>
  <visualElements/>
  <wires/>
</circuit>"#;

    fn parsed_shape() -> CustomShapeData {
        let file = DigFile::parse(FULL_ADDER_SHAPE, None).unwrap();
        let circuit = file.circuit();
        CustomShapeData::from_attrs(&circuit.attributes).expect("customShape present")
    }

    fn sample_shape() -> CustomShapeData {
        CustomShapeData {
            pins: vec![
                ShapePin::new("A", (0, 0)),
                ShapePin {
                    name: "Y".to_string(),
                    pos: (80, 20),
                    show_label: true,
                },
            ],
            drawables: vec![
                ShapeDrawable::Poly {
                    path: "M 0,0 L 80,0 L 80,40 L 0,40 Z".to_string(),
                    even_odd: true,
                    thickness: 4,
                    filled: true,
                    color: ShapeColor::new(255, 255, 180, 200),
                },
                ShapeDrawable::Line {
                    p1: (0, 20),
                    p2: (80, 20),
                    thickness: 2,
                    color: ShapeColor::BLACK,
                },
                ShapeDrawable::Circle {
                    p1: (20, 10),
                    p2: (40, 30),
                    thickness: 3,
                    color: ShapeColor::new(10, 20, 30, 255),
                    filled: false,
                },
                ShapeDrawable::Text(ShapeText {
                    p1: (10, 20),
                    p2: (11, 20),
                    text: "A".to_string(),
                    orientation: TextOrientation::RightCenter,
                    size: 16,
                    color: ShapeColor::TEXT,
                }),
            ],
            label: Some(ShapeText::label()),
        }
    }

    #[test]
    fn parses_full_adder_custom_shape_from_dig() {
        let shape = parsed_shape();
        assert_eq!(shape.pins.len(), 3);
        assert_eq!(shape.pins[0].name, "A_i");
        assert_eq!(shape.pins[0].pos, (20, 0));
        assert!(!shape.pins[0].show_label);
        assert_eq!(shape.pins[1].name, "C_{i-1}");
        assert_eq!(shape.pins[1].pos, (0, 40));
        assert!(shape.pins[1].show_label);
        assert_eq!(shape.drawables.len(), 3);
        match &shape.drawables[0] {
            ShapeDrawable::Poly {
                path,
                even_odd,
                thickness,
                filled,
                color,
            } => {
                assert_eq!(path, "M 0,0 L 80,0 L 80,80 L 0,80 Z");
                assert!(!even_odd);
                assert_eq!(*thickness, 4);
                assert!(!filled);
                assert_eq!(*color, ShapeColor::BLACK);
            }
            other => panic!("expected poly, got {other:?}"),
        }
        match &shape.drawables[1] {
            ShapeDrawable::Circle {
                p1,
                p2,
                thickness,
                filled,
                ..
            } => {
                assert_eq!(*p1, (21, -9));
                assert_eq!(*p2, (38, 9));
                assert_eq!(*thickness, 4);
                assert!(!filled);
            }
            other => panic!("expected circle, got {other:?}"),
        }
        match &shape.drawables[2] {
            ShapeDrawable::Text(text) => {
                assert_eq!(text.text, "A_i");
                assert_eq!(text.orientation, TextOrientation::LeftBottom);
                assert_eq!(text.size, 18);
                assert_eq!(text.color, ShapeColor::TEXT);
            }
            other => panic!("expected text, got {other:?}"),
        }
        let label = shape.label.as_ref().expect("label");
        assert_eq!(label.p1, (22, -21));
        assert_eq!(label.orientation, TextOrientation::CenterBottom);
        assert_eq!(label.size, 24);
        assert!(label.text.is_empty());
        assert!(!shape.is_empty());
    }

    #[test]
    fn attr_roundtrip_preserves_every_drawable_kind() {
        let shape = sample_shape();
        let attr = shape.to_attr();
        assert_eq!(attr.tag(), Some("shape"));
        let parsed = CustomShapeData::from_attr(&attr).expect("roundtrip");
        assert_eq!(parsed, shape);
        // Parsed documents collapse leaves to text; the same parser accepts them.
        let collapsed = collapse_leaves(&attr);
        let parsed_collapsed = CustomShapeData::from_attr(&collapsed).expect("collapsed");
        assert_eq!(parsed_collapsed, shape);
    }

    #[test]
    fn to_attr_uses_xstream_leaf_tags() {
        let attr = sample_shape().to_attr();
        let pins = child_tag(&attr, "pins").unwrap();
        let entry = &pins.children()[0];
        assert_eq!(entry.children()[0].tag(), Some("string"));
        assert_eq!(entry.children()[0].as_text(), "A");
        let pin = child_tag(entry, "pin").unwrap();
        assert_eq!(child_tag(pin, "pos").unwrap().attr("x"), Some("0"));
        assert_eq!(child_tag(pin, "showLabel").unwrap().as_text(), "false");

        let drawables = child_tag(&attr, "drawables").unwrap();
        let poly = &drawables.children()[0];
        assert_eq!(poly.tag(), Some("poly"));
        let inner = child_tag(poly, "poly").unwrap();
        assert_eq!(inner.attr("path"), Some("M 0,0 L 80,0 L 80,40 L 0,40 Z"));
        assert_eq!(inner.attr("evenOdd"), Some("true"));
        assert_eq!(child_tag(poly, "thickness").unwrap().as_text(), "4");
        assert_eq!(child_tag(poly, "filled").unwrap().as_text(), "true");
        let color = child_tag(poly, "color").unwrap();
        assert_eq!(child_tag(color, "red").unwrap().as_text(), "255");
        assert_eq!(child_tag(color, "alpha").unwrap().as_text(), "200");

        let line = &drawables.children()[1];
        assert_eq!(line.tag(), Some("line"));
        assert_eq!(child_tag(line, "p1").unwrap().attr("y"), Some("20"));
        assert_eq!(child_tag(line, "thickness").unwrap().as_text(), "2");

        let circle = &drawables.children()[2];
        assert_eq!(circle.tag(), Some("circle"));
        assert_eq!(child_tag(circle, "filled").unwrap().as_text(), "false");

        let text = &drawables.children()[3];
        assert_eq!(text.tag(), Some("text"));
        assert_eq!(child_tag(text, "text").unwrap().as_text(), "A");
        assert_eq!(
            child_tag(text, "orientation").unwrap().as_text(),
            "RIGHTCENTER"
        );
        assert_eq!(child_tag(text, "size").unwrap().as_text(), "16");

        let label = child_tag(&attr, "label").unwrap();
        assert_eq!(label.tag(), Some("label"));
        assert_eq!(child_tag(label, "text").unwrap().as_text(), "");
        assert_eq!(
            child_tag(label, "orientation").unwrap().as_text(),
            "CENTERBOTTOM"
        );
    }

    #[test]
    fn shape_type_attr_is_write_ready() {
        let attr = shape_type_attr();
        assert_eq!(attr.tag(), Some("shapeType"));
        assert_eq!(attr.as_text(), "CUSTOM");
        let mut attrs = Attrs::new();
        sample_shape().apply_to_attrs(&mut attrs);
        assert_eq!(attrs.string(SHAPE_TYPE_KEY), "CUSTOM");
        assert!(attrs.get(CUSTOM_SHAPE_KEY).is_some());
        assert_eq!(CustomShapeData::from_attrs(&attrs), Some(sample_shape()));
    }

    #[test]
    fn write_back_through_document_preserves_xstream_tags() {
        use crate::document::SchematicDocument;
        let mut doc = SchematicDocument::from_xml(FULL_ADDER_SHAPE).unwrap();
        let shape = parsed_shape();
        doc.set_circuit_attribute(CUSTOM_SHAPE_KEY, shape.to_attr())
            .unwrap();
        doc.set_circuit_attribute(SHAPE_TYPE_KEY, shape_type_attr())
            .unwrap();
        let xml = doc.to_xml();
        assert!(xml.contains("<shapeType>CUSTOM</shapeType>"));
        assert!(xml.contains("<thickness>4</thickness>"));
        assert!(xml.contains("<showLabel>false</showLabel>"));
        assert!(xml.contains("<showLabel>true</showLabel>"));
        assert!(xml.contains("<poly path=\"M 0,0 L 80,0 L 80,80 L 0,80 Z\" evenOdd=\"false\"/>"));
        assert!(xml.contains("<orientation>LEFTBOTTOM</orientation>"));
        assert!(xml.contains("<orientation>CENTERBOTTOM</orientation>"));
        assert!(!xml.contains("<string>4</string>"));
        assert!(!xml.contains("<string>false</string>"));
        let reopened = DigFile::parse(&xml, None).unwrap();
        let reparsed = CustomShapeData::from_attrs(&reopened.circuit().attributes).unwrap();
        assert_eq!(reparsed, shape);
    }

    #[test]
    fn color_hex_and_attr_roundtrip() {
        assert_eq!(
            ShapeColor::from_hex("#112233"),
            Some(ShapeColor::new(0x11, 0x22, 0x33, 255))
        );
        assert_eq!(
            ShapeColor::from_hex("11223344"),
            Some(ShapeColor::new(0x11, 0x22, 0x33, 0x44))
        );
        assert_eq!(ShapeColor::from_hex("#12345"), None);
        assert_eq!(ShapeColor::from_hex("#GGGGGG"), None);
        assert_eq!(ShapeColor::new(1, 2, 3, 255).to_hex(), "#010203");
        assert_eq!(ShapeColor::new(1, 2, 3, 4).to_hex(), "#01020304");
        let color = ShapeColor::new(10, 20, 30, 40);
        assert_eq!(ShapeColor::from_attr(&color.to_attr()), Some(color));
        let collapsed = collapse_leaves(&color.to_attr());
        assert_eq!(ShapeColor::from_attr(&collapsed), Some(color));
    }

    #[test]
    fn orientation_cycles_and_parses() {
        assert_eq!(TextOrientation::ALL.len(), 9);
        assert_eq!(TextOrientation::default(), TextOrientation::LeftBottom);
        assert_eq!(
            TextOrientation::LeftBottom.next(),
            TextOrientation::CenterBottom
        );
        assert_eq!(
            TextOrientation::LeftBottom.prev(),
            TextOrientation::CenterCenter
        );
        for orientation in TextOrientation::ALL {
            assert_eq!(
                TextOrientation::from_str(orientation.as_str()),
                Some(orientation)
            );
            assert_eq!(
                TextOrientation::from_str(&orientation.as_str().to_lowercase()),
                Some(orientation)
            );
        }
        assert_eq!(TextOrientation::from_str("nope"), None);
        assert_eq!(TextOrientation::CenterCenter.anchor(), (0.5, 0.5));
        assert_eq!(TextOrientation::RightTop.anchor(), (1.0, 1.0));
    }

    #[test]
    fn path_parser_handles_absolute_relative_and_curves() {
        let segments = parse_poly_path("M 0,0 L 80,0 L 80,80 L 0,80 Z").unwrap();
        assert_eq!(
            segments,
            vec![
                PathSegment::Move((0.0, 0.0)),
                PathSegment::Line((80.0, 0.0)),
                PathSegment::Line((80.0, 80.0)),
                PathSegment::Line((0.0, 80.0)),
                PathSegment::Close,
            ]
        );
        let relative = parse_poly_path("m 10 10 l 20 0 v 10 h -20 z").unwrap();
        assert_eq!(
            relative,
            vec![
                PathSegment::Move((10.0, 10.0)),
                PathSegment::Line((30.0, 10.0)),
                PathSegment::Line((30.0, 20.0)),
                PathSegment::Line((10.0, 20.0)),
                PathSegment::Close,
            ]
        );
        let curves = parse_poly_path("M 0,0 C 1,2 3,4 5,6 Q 7,8 9,10").unwrap();
        assert_eq!(
            curves,
            vec![
                PathSegment::Move((0.0, 0.0)),
                PathSegment::Cubic {
                    c1: (1.0, 2.0),
                    c2: (3.0, 4.0),
                    to: (5.0, 6.0),
                },
                PathSegment::Quad {
                    ctrl: (7.0, 8.0),
                    to: (9.0, 10.0),
                },
            ]
        );
        assert!(parse_poly_path("M 0,0 L").is_err());
        assert!(parse_poly_path("X 1,2").is_err());
        assert!(parse_poly_path("").is_ok());
    }

    #[test]
    fn bounds_cover_pins_drawables_and_label() {
        let shape = sample_shape();
        let (min_x, min_y, max_x, max_y) = shape.bounds().unwrap();
        assert!(min_x <= 0.0);
        assert!(min_y <= -20.0);
        assert!(max_x >= 80.0);
        assert!(max_y >= 40.0);
        assert_eq!(CustomShapeData::new().bounds(), None);
    }

    #[test]
    fn validation_reports_shape_errors() {
        let mut shape = CustomShapeData::new();
        shape.pins.push(ShapePin::new("", (0, 0)));
        assert_eq!(shape.validate(), Err(ShapeError::EmptyPinName(0)));

        let mut shape = CustomShapeData::new();
        shape.pins.push(ShapePin::new("A", (0, 0)));
        shape.pins.push(ShapePin::new("A", (20, 0)));
        assert_eq!(
            shape.validate(),
            Err(ShapeError::DuplicatePin("A".to_string()))
        );

        let mut shape = CustomShapeData::new();
        shape.drawables.push(ShapeDrawable::Poly {
            path: "  ".to_string(),
            even_odd: false,
            thickness: 4,
            filled: false,
            color: ShapeColor::BLACK,
        });
        assert_eq!(shape.validate(), Err(ShapeError::EmptyPolyPath(0)));

        let mut shape = CustomShapeData::new();
        shape.drawables.push(ShapeDrawable::Poly {
            path: "M 0,0 L".to_string(),
            even_odd: false,
            thickness: 4,
            filled: false,
            color: ShapeColor::BLACK,
        });
        assert_eq!(shape.validate(), Err(ShapeError::InvalidPath(0)));

        let mut shape = CustomShapeData::new();
        shape.drawables.push(ShapeDrawable::Line {
            p1: (0, 0),
            p2: (10, 0),
            thickness: 999,
            color: ShapeColor::BLACK,
        });
        assert_eq!(shape.validate(), Err(ShapeError::InvalidThickness(0)));

        let mut shape = CustomShapeData::new();
        shape
            .drawables
            .push(ShapeDrawable::Text(ShapeText::new((0, 0), " ")));
        assert_eq!(shape.validate(), Err(ShapeError::EmptyText(0)));

        let mut shape = CustomShapeData::new();
        let mut text = ShapeText::new((0, 0), "A");
        text.size = 0;
        shape.drawables.push(ShapeDrawable::Text(text));
        assert_eq!(shape.validate(), Err(ShapeError::InvalidSize(0)));

        let mut shape = CustomShapeData::new();
        let mut label = ShapeText::label();
        label.size = 999;
        shape.label = Some(label);
        assert_eq!(shape.validate(), Err(ShapeError::InvalidLabelSize));

        assert_eq!(sample_shape().validate(), Ok(()));
    }

    #[test]
    fn compatibility_matches_java_custom_shape_rules() {
        let shape = sample_shape();
        let inputs = vec!["A".to_string()];
        let outputs = vec!["Y".to_string()];
        assert_eq!(shape.check_compatibility(&inputs, &outputs), Ok(()));

        let missing = vec!["B".to_string()];
        assert_eq!(
            shape.check_compatibility(&missing, &outputs),
            Err(ShapeError::MissingPin("B".to_string()))
        );
        let message = ShapeError::MissingPin("B".to_string()).message(Language::En);
        assert!(message.contains('B'));

        let extra_inputs = vec!["A".to_string(), "B".to_string()];
        assert_eq!(
            shape.check_compatibility(&extra_inputs, &outputs),
            Err(ShapeError::MissingPin("B".to_string()))
        );
        let mut extra_shape = shape.clone();
        extra_shape.pins.push(ShapePin::new("Z", (40, 0)));
        assert_eq!(
            extra_shape.check_compatibility(&inputs, &outputs),
            Err(ShapeError::ExtraPin)
        );
        let extra_message = ShapeError::ExtraPin.message(Language::En);
        assert!(!extra_message.is_empty());
    }

    #[test]
    fn editor_state_adds_selects_and_removes_items() {
        let mut state = ShapeEditorState::default();
        assert!(state.shape.is_empty());
        let poly = state.add_drawable(ShapeDrawableKind::Poly);
        assert_eq!(poly, 0);
        assert_eq!(state.selected, Some(ShapeSelection::Drawable(0)));
        let line = state.add_drawable(ShapeDrawableKind::Line);
        assert_eq!(line, 1);
        let circle = state.add_drawable(ShapeDrawableKind::Circle);
        assert_eq!(circle, 2);
        let text = state.add_drawable(ShapeDrawableKind::Text);
        assert_eq!(text, 3);
        assert_eq!(state.shape.drawables.len(), 4);
        assert!(state.dirty);

        let pin = state.add_pin();
        assert_eq!(pin, 0);
        assert_eq!(state.shape.pins[0].name, "pin1");
        assert_eq!(state.selected, Some(ShapeSelection::Pin(0)));
        let pin2 = state.add_pin();
        assert_eq!(state.shape.pins[pin2].name, "pin2");

        state.add_label();
        assert_eq!(state.selected, Some(ShapeSelection::Label));
        assert!(state.shape.label.is_some());

        assert!(state.remove_selected());
        assert!(state.shape.label.is_none());
        assert_eq!(state.selected, None);

        state.select(Some(ShapeSelection::Drawable(3)));
        assert!(state.remove_selected());
        assert_eq!(state.shape.drawables.len(), 3);
        assert_eq!(state.selected, Some(ShapeSelection::Drawable(2)));

        state.select(Some(ShapeSelection::Drawable(99)));
        assert_eq!(state.selected, None);
    }

    #[test]
    fn editor_state_edits_properties_via_text_and_keys() {
        let mut state = ShapeEditorState::new(sample_shape());
        state.select(Some(ShapeSelection::Drawable(0)));
        let props = state.properties();
        assert_eq!(props.len(), 5);
        assert_eq!(props[0].field, ShapeField::PolyPath);
        assert_eq!(props[0].value, "M 0,0 L 80,0 L 80,40 L 0,40 Z");
        assert_eq!(props[1].field, ShapeField::EvenOdd);
        assert_eq!(props[1].value, "true");

        assert!(state.apply_property_text(ShapeField::Thickness, "7"));
        assert_eq!(state.shape.drawables[0].thickness(), Some(7));
        assert!(!state.apply_property_text(ShapeField::Thickness, "abc"));
        assert_eq!(state.shape.drawables[0].thickness(), Some(7));
        assert!(state.apply_property_text(ShapeField::Color, "#FF0000"));
        assert_eq!(
            state.shape.drawables[0].color(),
            ShapeColor::new(255, 0, 0, 255)
        );
        assert!(!state.apply_property_text(ShapeField::Color, "#zzzzzz"));

        assert!(state.begin_edit(ShapeField::PolyPath));
        assert_eq!(state.editing, Some(ShapeField::PolyPath));
        assert!(state.edit_key("backspace", None));
        assert!(state.edit_key("Z", Some("Z")));
        assert!(state.edit_key("enter", None));
        assert_eq!(state.editing, None);
        match &state.shape.drawables[0] {
            ShapeDrawable::Poly { path, .. } => assert!(path.ends_with('Z')),
            other => panic!("expected poly, got {other:?}"),
        }

        // Bool and choice properties toggle without entering edit mode.
        state.select(Some(ShapeSelection::Drawable(0)));
        assert!(state.toggle_property(ShapeField::Filled));
        assert_eq!(state.shape.drawables[0].filled(), Some(false));
        assert!(state.toggle_property(ShapeField::EvenOdd));
        assert_eq!(state.shape.drawables[0].filled(), Some(false));

        state.select(Some(ShapeSelection::Drawable(3)));
        let before = match &state.shape.drawables[3] {
            ShapeDrawable::Text(text) => text.orientation,
            _ => unreachable!(),
        };
        assert!(state.toggle_property(ShapeField::Orientation));
        let after = match &state.shape.drawables[3] {
            ShapeDrawable::Text(text) => text.orientation,
            _ => unreachable!(),
        };
        assert_eq!(after, before.next());

        state.select(Some(ShapeSelection::Pin(1)));
        assert!(state.toggle_property(ShapeField::ShowLabel));
        assert!(!state.shape.pins[1].show_label);
        assert!(state.apply_property_text(ShapeField::PinName, "OUT"));
        assert_eq!(state.shape.pins[1].name, "OUT");
        assert!(state.apply_property_text(ShapeField::P1X, "120"));
        assert_eq!(state.shape.pins[1].pos, (120, 20));
    }

    #[test]
    fn editor_state_nudges_and_edits_label() {
        let mut state = ShapeEditorState::new(sample_shape());
        state.select(Some(ShapeSelection::Pin(0)));
        assert!(state.nudge_selected(20, -20));
        assert_eq!(state.shape.pins[0].pos, (20, -20));

        state.select(Some(ShapeSelection::Drawable(1)));
        assert!(state.nudge_selected(0, 20));
        match &state.shape.drawables[1] {
            ShapeDrawable::Line { p1, p2, .. } => {
                assert_eq!(*p1, (0, 40));
                assert_eq!(*p2, (80, 40));
            }
            other => panic!("expected line, got {other:?}"),
        }

        state.select(Some(ShapeSelection::Label));
        assert!(state.nudge_selected(10, 0));
        assert_eq!(state.shape.label.as_ref().unwrap().p1, (10, -20));
        assert!(state.apply_property_text(ShapeField::Size, "30"));
        assert_eq!(state.shape.label.as_ref().unwrap().size, 30);
        assert!(state.apply_property_text(ShapeField::Color, "#102030"));
        assert_eq!(
            state.shape.label.as_ref().unwrap().color,
            ShapeColor::new(0x10, 0x20, 0x30, 255)
        );
        assert!(state.cycle_orientation(true));
        assert_eq!(
            state.shape.label.as_ref().unwrap().orientation,
            TextOrientation::CenterBottom.next()
        );

        // Polygons cannot be nudged (their path is edited as text).
        state.select(Some(ShapeSelection::Drawable(0)));
        assert!(!state.nudge_selected(20, 0));
    }

    #[test]
    fn editor_state_delete_key_removes_selection() {
        let mut state = ShapeEditorState::new(sample_shape());
        state.select(Some(ShapeSelection::Drawable(2)));
        assert!(state.edit_key("delete", None));
        assert_eq!(state.shape.drawables.len(), 3);
        assert_eq!(state.selected, Some(ShapeSelection::Drawable(2)));
        assert!(state.edit_key("backspace", None));
        assert_eq!(state.shape.drawables.len(), 2);
    }

    #[test]
    fn editor_state_validates_expected_pins() {
        let mut state = ShapeEditorState::new(sample_shape());
        assert_eq!(state.validate(), Ok(()));
        state.set_expected_pins(vec!["A".to_string()], vec!["Y".to_string()]);
        assert_eq!(state.validate(), Ok(()));
        state.set_expected_pins(
            vec!["A".to_string(), "B".to_string()],
            vec!["Y".to_string()],
        );
        assert_eq!(
            state.validate(),
            Err(ShapeError::MissingPin("B".to_string()))
        );
    }

    #[test]
    fn circuit_pin_names_collects_in_out_and_clock() {
        let xml = r#"<?xml version="1.0" encoding="utf-8"?>
<circuit>
  <version>1</version>
  <attributes/>
  <visualElements>
    <visualElement><elementName>In</elementName><elementAttributes><entry><string>Label</string><string>A</string></entry></elementAttributes><pos x="0" y="0"/></visualElement>
    <visualElement><elementName>Clock</elementName><elementAttributes><entry><string>Label</string><string>CLK</string></entry></elementAttributes><pos x="0" y="20"/></visualElement>
    <visualElement><elementName>Out</elementName><elementAttributes><entry><string>Label</string><string>Y</string></entry></elementAttributes><pos x="80" y="0"/></visualElement>
    <visualElement><elementName>And</elementName><elementAttributes><entry><string>Label</string><string>G1</string></entry></elementAttributes><pos x="40" y="0"/></visualElement>
  </visualElements>
  <wires/>
</circuit>"#;
        let file = DigFile::parse(xml, None).unwrap();
        let (inputs, outputs) = circuit_pin_names(&file.circuit());
        assert_eq!(inputs, vec!["A".to_string(), "CLK".to_string()]);
        assert_eq!(outputs, vec!["Y".to_string()]);
    }

    #[test]
    fn hit_test_prefers_pins_then_label_then_drawables() {
        let shape = sample_shape();
        assert_eq!(
            hit_test(&shape, 0.0, 0.0, 5.0),
            Some(ShapeSelection::Pin(0))
        );
        assert_eq!(
            hit_test(&shape, 80.0, 20.0, 5.0),
            Some(ShapeSelection::Pin(1))
        );
        assert_eq!(
            hit_test(&shape, 40.0, 20.0, 5.0),
            Some(ShapeSelection::Drawable(2))
        );
        assert_eq!(hit_test(&shape, 500.0, 500.0, 5.0), None);
    }

    #[test]
    fn fit_transform_maps_world_and_screen() {
        let shape = sample_shape();
        let transform = FitTransform::fit(&shape, 400.0, 300.0);
        let (sx, sy) = transform.world_to_screen(40.0, 20.0);
        let (wx, wy) = transform.screen_to_world(sx, sy);
        assert!((wx - 40.0).abs() < 1e-4);
        assert!((wy - 20.0).abs() < 1e-4);
        assert!(transform.scale > 0.0);
    }

    /// Simulates the parsed-document representation where leaf elements
    /// collapse to `AttrValue::Text`.
    fn collapse_leaves(value: &AttrValue) -> AttrValue {
        match value {
            AttrValue::Text(text) => AttrValue::Text(text.clone()),
            AttrValue::Tagged {
                tag,
                attrs,
                children,
                text,
            } => {
                if children.is_empty() && attrs.is_empty() {
                    AttrValue::Text(text.clone())
                } else {
                    AttrValue::Tagged {
                        tag: tag.clone(),
                        attrs: attrs.clone(),
                        children: children.iter().map(collapse_leaves).collect(),
                        text: text.clone(),
                    }
                }
            }
        }
    }
}
