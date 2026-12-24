//! Basic 2D geometry shared by the schematic scene and the draw list.
//!
//! All values are plain `f32`; world coordinates use the `.dig` raster
//! (see [`crate::GRID`]) and screen coordinates are pixels relative to the
//! canvas top-left corner.

use std::ops::{Add, AddAssign, Mul, Neg, Sub, SubAssign};

/// A 2D point or vector.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Vec2 {
    pub x: f32,
    pub y: f32,
}

impl Vec2 {
    /// The origin `(0, 0)`.
    pub const ZERO: Self = Self { x: 0.0, y: 0.0 };

    /// Creates a vector from `x` and `y`.
    pub const fn new(x: f32, y: f32) -> Self {
        Self { x, y }
    }

    /// The zero vector (same as [`Vec2::ZERO`]).
    pub const fn zero() -> Self {
        Self::ZERO
    }

    /// Scales both components by `s`.
    pub fn scale(self, s: f32) -> Self {
        Self::new(self.x * s, self.y * s)
    }

    /// Euclidean length.
    pub fn length(self) -> f32 {
        self.x.hypot(self.y)
    }

    /// Squared Euclidean length (avoids a square root).
    pub fn length_sq(self) -> f32 {
        self.x * self.x + self.y * self.y
    }

    /// Euclidean distance to `other`.
    pub fn distance(self, other: Self) -> f32 {
        (self - other).length()
    }

    /// Dot product with `other`.
    pub fn dot(self, other: Self) -> f32 {
        self.x * other.x + self.y * other.y
    }

    /// Returns the unit vector, or `None` when the vector is (nearly) zero.
    pub fn normalized(self) -> Option<Self> {
        let len = self.length();
        if len > 1e-6 && len.is_finite() {
            Some(self.scale(1.0 / len))
        } else {
            None
        }
    }

    /// True when both components are finite.
    pub fn is_finite(self) -> bool {
        self.x.is_finite() && self.y.is_finite()
    }
}

impl Add for Vec2 {
    type Output = Self;

    fn add(self, rhs: Self) -> Self {
        Self::new(self.x + rhs.x, self.y + rhs.y)
    }
}

impl AddAssign for Vec2 {
    fn add_assign(&mut self, rhs: Self) {
        self.x += rhs.x;
        self.y += rhs.y;
    }
}

impl Sub for Vec2 {
    type Output = Self;

    fn sub(self, rhs: Self) -> Self {
        Self::new(self.x - rhs.x, self.y - rhs.y)
    }
}

impl SubAssign for Vec2 {
    fn sub_assign(&mut self, rhs: Self) {
        self.x -= rhs.x;
        self.y -= rhs.y;
    }
}

impl Mul<f32> for Vec2 {
    type Output = Self;

    fn mul(self, rhs: f32) -> Self {
        self.scale(rhs)
    }
}

impl Neg for Vec2 {
    type Output = Self;

    fn neg(self) -> Self {
        Self::new(-self.x, -self.y)
    }
}

/// An axis-aligned rectangle. `w` and `h` are expected to be non-negative.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    /// The degenerate rectangle at the origin.
    pub const ZERO: Self = Self {
        x: 0.0,
        y: 0.0,
        w: 0.0,
        h: 0.0,
    };

    /// Creates a rectangle from its top-left corner and its size.
    pub const fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }

    /// Creates a normalized rectangle spanning two corner points.
    pub fn from_two(a: Vec2, b: Vec2) -> Self {
        let x = a.x.min(b.x);
        let y = a.y.min(b.y);
        Self::new(x, y, (a.x - b.x).abs(), (a.y - b.y).abs())
    }

    /// Tight bounding box of `points`, or `None` when the slice is empty.
    pub fn from_points(points: &[Vec2]) -> Option<Self> {
        let first = *points.first()?;
        let mut min = first;
        let mut max = first;
        for &p in &points[1..] {
            min.x = min.x.min(p.x);
            min.y = min.y.min(p.y);
            max.x = max.x.max(p.x);
            max.y = max.y.max(p.y);
        }
        Some(Self::new(min.x, min.y, max.x - min.x, max.y - min.y))
    }

    /// Builds a rectangle from its center and size.
    pub fn from_center(center: Vec2, w: f32, h: f32) -> Self {
        Self::new(center.x - w * 0.5, center.y - h * 0.5, w, h)
    }

    /// The right edge (`x + w`).
    pub fn right(&self) -> f32 {
        self.x + self.w
    }

    /// The bottom edge (`y + h`).
    pub fn bottom(&self) -> f32 {
        self.y + self.h
    }

    /// The center point.
    pub fn center(&self) -> Vec2 {
        Vec2::new(self.x + self.w * 0.5, self.y + self.h * 0.5)
    }

    /// The top-left corner.
    pub fn min(&self) -> Vec2 {
        Vec2::new(self.x, self.y)
    }

    /// The bottom-right corner.
    pub fn max(&self) -> Vec2 {
        Vec2::new(self.right(), self.bottom())
    }

    /// The four corners in clockwise order starting at the top-left.
    pub fn corners(&self) -> [Vec2; 4] {
        [
            Vec2::new(self.x, self.y),
            Vec2::new(self.right(), self.y),
            Vec2::new(self.right(), self.bottom()),
            Vec2::new(self.x, self.bottom()),
        ]
    }

    /// Inclusive point containment: points on the boundary count as inside.
    pub fn contains(&self, p: Vec2) -> bool {
        p.x >= self.x && p.x <= self.right() && p.y >= self.y && p.y <= self.bottom()
    }

    /// Inclusive rectangle overlap: rectangles that only touch along an edge
    /// (or a degenerate point/line rectangle lying on the boundary) count as
    /// intersecting.
    pub fn intersects(&self, other: Rect) -> bool {
        self.x <= other.right()
            && other.x <= self.right()
            && self.y <= other.bottom()
            && other.y <= self.bottom()
    }

    /// Smallest rectangle containing both `self` and `other`.
    pub fn union(&self, other: Rect) -> Rect {
        let x = self.x.min(other.x);
        let y = self.y.min(other.y);
        let r = self.right().max(other.right());
        let b = self.bottom().max(other.bottom());
        Rect::new(x, y, r - x, b - y)
    }

    /// Grows the rectangle by `pad` on every side. The resulting width and
    /// height are clamped at zero for negative padding.
    pub fn expand(&self, pad: f32) -> Rect {
        let w = (self.w + 2.0 * pad).max(0.0);
        let h = (self.h + 2.0 * pad).max(0.0);
        Rect::new(self.x - pad, self.y - pad, w, h)
    }

    /// Translates the rectangle by `delta`.
    pub fn translate(&self, delta: Vec2) -> Rect {
        Rect::new(self.x + delta.x, self.y + delta.y, self.w, self.h)
    }

    /// True when the rectangle has no finite extent or non-finite bounds.
    pub fn is_empty(&self) -> bool {
        !(self.w.is_finite() && self.h.is_finite() && self.x.is_finite() && self.y.is_finite())
            || self.w <= 0.0
            || self.h <= 0.0
    }
}

/// Shortest distance from `p` to the line segment `a`–`b`.
pub fn point_segment_distance(p: Vec2, a: Vec2, b: Vec2) -> f32 {
    let ab = b - a;
    let len_sq = ab.length_sq();
    if len_sq <= 1e-12 {
        return p.distance(a);
    }
    let t = ((p - a).dot(ab) / len_sq).clamp(0.0, 1.0);
    p.distance(a + ab.scale(t))
}

/// True when `p` lies on the segment `a`–`b` within `eps` world units.
pub(crate) fn point_on_segment(p: Vec2, a: Vec2, b: Vec2, eps: f32) -> bool {
    point_segment_distance(p, a, b) <= eps
}

/// Inclusive segment/rectangle intersection using the Liang–Barsky clipping
/// algorithm. Degenerate rectangles (points/lines) are supported.
pub(crate) fn segment_intersects_rect(a: Vec2, b: Vec2, rect: Rect) -> bool {
    // Quick reject on bounding boxes (inclusive).
    let min_x = a.x.min(b.x);
    let max_x = a.x.max(b.x);
    let min_y = a.y.min(b.y);
    let max_y = a.y.max(b.y);
    if max_x < rect.x || min_x > rect.right() || max_y < rect.y || min_y > rect.bottom() {
        return false;
    }

    let dx = b.x - a.x;
    let dy = b.y - a.y;
    let mut t0 = 0.0f32;
    let mut t1 = 1.0f32;
    let checks = [
        (-dx, a.x - rect.x),
        (dx, rect.right() - a.x),
        (-dy, a.y - rect.y),
        (dy, rect.bottom() - a.y),
    ];
    for (p, q) in checks {
        if p == 0.0 {
            if q < 0.0 {
                return false;
            }
        } else {
            let r = q / p;
            if p < 0.0 {
                if r > t1 {
                    return false;
                }
                if r > t0 {
                    t0 = r;
                }
            } else {
                if r < t0 {
                    return false;
                }
                if r < t1 {
                    t1 = r;
                }
            }
        }
    }
    t0 <= t1
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vec2_arithmetic() {
        let a = Vec2::new(3.0, 4.0);
        assert_eq!(a.length(), 5.0);
        assert_eq!(a + Vec2::new(1.0, -1.0), Vec2::new(4.0, 3.0));
        assert_eq!(a - Vec2::new(1.0, -1.0), Vec2::new(2.0, 5.0));
        assert_eq!(a.scale(2.0), Vec2::new(6.0, 8.0));
        assert_eq!(a * 0.5, Vec2::new(1.5, 2.0));
        assert_eq!(-a, Vec2::new(-3.0, -4.0));
        assert_eq!(Vec2::default(), Vec2::ZERO);
        assert_eq!(Vec2::zero(), Vec2::ZERO);
        assert_eq!(a.normalized().unwrap().length(), 1.0);
        assert!(Vec2::ZERO.normalized().is_none());
    }

    #[test]
    fn rect_basics() {
        let r = Rect::new(10.0, 20.0, 100.0, 50.0);
        assert_eq!(r.right(), 110.0);
        assert_eq!(r.bottom(), 70.0);
        assert_eq!(r.center(), Vec2::new(60.0, 45.0));
        assert!(r.contains(Vec2::new(10.0, 20.0)));
        assert!(r.contains(Vec2::new(110.0, 70.0)));
        assert!(!r.contains(Vec2::new(110.1, 70.0)));
        assert!(r.intersects(Rect::new(110.0, 20.0, 10.0, 10.0)));
        assert!(!r.intersects(Rect::new(110.1, 20.0, 10.0, 10.0)));
    }

    #[test]
    fn rect_from_points_union_expand() {
        let pts = [
            Vec2::new(5.0, 8.0),
            Vec2::new(-2.0, 4.0),
            Vec2::new(7.0, -1.0),
        ];
        let r = Rect::from_points(&pts).unwrap();
        assert_eq!(r, Rect::new(-2.0, -1.0, 9.0, 9.0));
        assert!(Rect::from_points(&[]).is_none());

        let u = Rect::new(0.0, 0.0, 10.0, 10.0).union(Rect::new(20.0, -5.0, 5.0, 5.0));
        assert_eq!(u, Rect::new(0.0, -5.0, 25.0, 15.0));

        let e = Rect::new(10.0, 10.0, 20.0, 10.0).expand(5.0);
        assert_eq!(e, Rect::new(5.0, 5.0, 30.0, 20.0));
        let shrunk = Rect::new(0.0, 0.0, 4.0, 4.0).expand(-10.0);
        assert_eq!(shrunk.w, 0.0);
        assert_eq!(shrunk.h, 0.0);

        assert_eq!(
            Rect::from_two(Vec2::new(30.0, 40.0), Vec2::new(10.0, 0.0)),
            Rect::new(10.0, 0.0, 20.0, 40.0)
        );
        assert_eq!(
            Rect::from_center(Vec2::new(0.0, 0.0), 10.0, 20.0),
            Rect::new(-5.0, -10.0, 10.0, 20.0)
        );
    }

    #[test]
    fn segment_rect_intersection() {
        let rect = Rect::new(0.0, 0.0, 100.0, 100.0);
        assert!(segment_intersects_rect(
            Vec2::new(-10.0, 50.0),
            Vec2::new(110.0, 50.0),
            rect
        ));
        assert!(segment_intersects_rect(
            Vec2::new(50.0, 50.0),
            Vec2::new(60.0, 60.0),
            rect
        ));
        assert!(!segment_intersects_rect(
            Vec2::new(-10.0, -10.0),
            Vec2::new(110.0, -1.0),
            rect
        ));
        assert!(!segment_intersects_rect(
            Vec2::new(-10.0, 150.0),
            Vec2::new(50.0, 110.0),
            rect
        ));
        // Diagonal clipping through a corner region.
        assert!(segment_intersects_rect(
            Vec2::new(-10.0, 10.0),
            Vec2::new(10.0, -10.0),
            rect
        ));
        assert!(!segment_intersects_rect(
            Vec2::new(-10.0, 5.0),
            Vec2::new(5.0, -10.0),
            rect
        ));
        // Zero-size rectangle (rubber band click).
        assert!(segment_intersects_rect(
            Vec2::new(-5.0, 0.0),
            Vec2::new(5.0, 0.0),
            Rect::new(0.0, 0.0, 0.0, 0.0)
        ));
        // Segment touching an edge counts.
        assert!(segment_intersects_rect(
            Vec2::new(100.0, -10.0),
            Vec2::new(100.0, 10.0),
            rect
        ));
        // Horizontal segment collinear with the bottom edge.
        assert!(segment_intersects_rect(
            Vec2::new(10.0, 100.0),
            Vec2::new(50.0, 100.0),
            rect
        ));
    }

    #[test]
    fn point_segment_distance_works() {
        let a = Vec2::new(0.0, 0.0);
        let b = Vec2::new(100.0, 0.0);
        assert_eq!(point_segment_distance(Vec2::new(50.0, 7.0), a, b), 7.0);
        assert_eq!(point_segment_distance(Vec2::new(-10.0, 0.0), a, b), 10.0);
        assert_eq!(point_segment_distance(Vec2::new(110.0, 0.0), a, b), 10.0);
        assert_eq!(point_segment_distance(Vec2::new(3.0, 4.0), a, a), 5.0);
    }
}
