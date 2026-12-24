//! Pan/zoom camera mapping world coordinates to canvas pixels.

use crate::geom::{Rect, Vec2};

/// World-to-screen camera.
///
/// * `center` is the world point shown at the middle of the viewport.
/// * `zoom` is measured in screen pixels per world unit.
/// * `viewport_w` / `viewport_h` are the canvas dimensions in pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Camera {
    pub center: Vec2,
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
    /// Smallest allowed zoom factor.
    pub const MIN_ZOOM: f32 = 0.05;
    /// Largest allowed zoom factor.
    pub const MAX_ZOOM: f32 = 8.0;

    /// Projects a world point to screen pixels.
    pub fn world_to_screen(&self, p: Vec2) -> Vec2 {
        Vec2::new(
            (p.x - self.center.x) * self.zoom + self.viewport_w * 0.5,
            (p.y - self.center.y) * self.zoom + self.viewport_h * 0.5,
        )
    }

    /// Unprojects screen pixels to world coordinates.
    pub fn screen_to_world(&self, p: Vec2) -> Vec2 {
        let zoom = if self.zoom.abs() < f32::EPSILON {
            f32::EPSILON
        } else {
            self.zoom
        };
        Vec2::new(
            (p.x - self.viewport_w * 0.5) / zoom + self.center.x,
            (p.y - self.viewport_h * 0.5) / zoom + self.center.y,
        )
    }

    /// Zooms by `factor` (new zoom = old zoom * factor, clamped to
    /// [`Self::MIN_ZOOM`]..=[`Self::MAX_ZOOM`]) while keeping the world point
    /// under `screen` fixed.
    pub fn zoom_at(&mut self, screen: Vec2, factor: f32) {
        if !factor.is_finite() || factor <= 0.0 || !screen.is_finite() {
            return;
        }
        let before = self.screen_to_world(screen);
        self.zoom = (self.zoom * factor).clamp(Self::MIN_ZOOM, Self::MAX_ZOOM);
        let after = self.screen_to_world(screen);
        self.center += before - after;
    }

    /// Pans the camera by a pointer delta in screen pixels: the content
    /// follows the pointer (dragging right moves the world to the right).
    pub fn pan_by_pixels(&mut self, dx: f32, dy: f32) {
        let zoom = if self.zoom.abs() < f32::EPSILON {
            f32::EPSILON
        } else {
            self.zoom
        };
        if dx.is_finite() {
            self.center.x -= dx / zoom;
        }
        if dy.is_finite() {
            self.center.y -= dy / zoom;
        }
    }

    /// Updates the viewport size in pixels. The world point at the viewport
    /// center stays centered.
    pub fn set_viewport(&mut self, w: f32, h: f32) {
        self.viewport_w = if w.is_finite() { w.max(0.0) } else { 0.0 };
        self.viewport_h = if h.is_finite() { h.max(0.0) } else { 0.0 };
    }

    /// The world-space rectangle currently visible in the viewport.
    pub fn visible_world_rect(&self) -> Rect {
        let tl = self.screen_to_world(Vec2::ZERO);
        let br = self.screen_to_world(Vec2::new(self.viewport_w, self.viewport_h));
        Rect::from_two(tl, br)
    }

    /// Fits `bounds` into the viewport with `margin_px` pixels of padding on
    /// every side, clamped to the zoom limits. Degenerate bounds are treated
    /// as one world unit so a single wire or point still gets a usable view.
    pub fn fit(&mut self, bounds: Rect, margin_px: f32) {
        self.center = bounds.center();
        if self.viewport_w <= 0.0 || self.viewport_h <= 0.0 {
            return;
        }
        let margin = if margin_px.is_finite() {
            margin_px.max(0.0)
        } else {
            0.0
        };
        let avail_w = (self.viewport_w - 2.0 * margin).max(1.0);
        let avail_h = (self.viewport_h - 2.0 * margin).max(1.0);
        let bw = if bounds.w.is_finite() {
            bounds.w.max(1.0)
        } else {
            1.0
        };
        let bh = if bounds.h.is_finite() {
            bounds.h.max(1.0)
        } else {
            1.0
        };
        self.zoom = (avail_w / bw)
            .min(avail_h / bh)
            .clamp(Self::MIN_ZOOM, Self::MAX_ZOOM);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn approx(a: f32, b: f32) {
        assert!((a - b).abs() < 1e-3, "expected {b}, got {a}");
    }

    fn approx_pt(a: Vec2, b: Vec2) {
        approx(a.x, b.x);
        approx(a.y, b.y);
    }

    fn cam() -> Camera {
        Camera {
            center: Vec2::new(100.0, 50.0),
            zoom: 2.0,
            viewport_w: 800.0,
            viewport_h: 600.0,
        }
    }

    #[test]
    fn default_camera_is_identity_at_origin() {
        let c = Camera::default();
        assert_eq!(c.center, Vec2::ZERO);
        assert_eq!(c.zoom, 1.0);
        assert_eq!(c.viewport_w, 0.0);
        assert_eq!(c.viewport_h, 0.0);
        assert_eq!(
            c.world_to_screen(Vec2::new(3.0, -4.0)),
            Vec2::new(3.0, -4.0)
        );
    }

    #[test]
    fn world_screen_round_trip() {
        let c = cam();
        assert_eq!(
            c.world_to_screen(Vec2::new(100.0, 50.0)),
            Vec2::new(400.0, 300.0)
        );
        assert_eq!(
            c.world_to_screen(Vec2::new(110.0, 30.0)),
            Vec2::new(420.0, 260.0)
        );
        for p in [
            Vec2::new(0.0, 0.0),
            Vec2::new(-123.5, 77.25),
            Vec2::new(400.0, 300.0),
        ] {
            approx_pt(c.screen_to_world(c.world_to_screen(p)), p);
            approx_pt(c.world_to_screen(c.screen_to_world(p)), p);
        }
    }

    #[test]
    fn zoom_at_keeps_anchor_fixed() {
        let mut c = cam();
        let screen = Vec2::new(612.0, 143.0);
        let before = c.screen_to_world(screen);
        c.zoom_at(screen, 1.7);
        approx(c.zoom, 3.4);
        approx_pt(c.screen_to_world(screen), before);
        approx_pt(c.world_to_screen(before), screen);

        // Zooming out keeps the same anchor as well.
        let before2 = c.screen_to_world(screen);
        c.zoom_at(screen, 0.5);
        approx(c.zoom, 1.7);
        approx_pt(c.screen_to_world(screen), before2);
    }

    #[test]
    fn zoom_at_clamps_to_limits_and_ignores_invalid_factors() {
        let mut c = cam();
        let screen = Vec2::new(100.0, 100.0);
        let anchor = c.screen_to_world(screen);
        c.zoom_at(screen, 1e9);
        assert_eq!(c.zoom, Camera::MAX_ZOOM);
        approx_pt(c.screen_to_world(screen), anchor);
        c.zoom_at(screen, 1e-9);
        assert_eq!(c.zoom, Camera::MIN_ZOOM);
        approx_pt(c.screen_to_world(screen), anchor);

        let snapshot = c;
        c.zoom_at(screen, 0.0);
        c.zoom_at(screen, -2.0);
        c.zoom_at(screen, f32::NAN);
        assert_eq!(c, snapshot);
    }

    #[test]
    fn pan_by_pixels_moves_content_with_pointer() {
        let mut c = cam();
        let world = c.screen_to_world(Vec2::new(200.0, 200.0));
        c.pan_by_pixels(40.0, -20.0);
        // The world point that was at (200,200) is now at (240,180).
        approx_pt(c.world_to_screen(world), Vec2::new(240.0, 180.0));
        approx(c.center.x, 100.0 - 20.0);
        approx(c.center.y, 50.0 + 10.0);
    }

    #[test]
    fn set_viewport_and_visible_rect() {
        let mut c = Camera::default();
        c.set_viewport(1000.0, 500.0);
        c.center = Vec2::new(0.0, 0.0);
        c.zoom = 2.0;
        assert_eq!(c.viewport_w, 1000.0);
        assert_eq!(c.viewport_h, 500.0);
        let r = c.visible_world_rect();
        approx(r.x, -250.0);
        approx(r.y, -125.0);
        approx(r.w, 500.0);
        approx(r.h, 250.0);
        c.set_viewport(-10.0, f32::NAN);
        assert_eq!(c.viewport_w, 0.0);
        assert_eq!(c.viewport_h, 0.0);
    }

    #[test]
    fn fit_centers_and_scales_with_margin() {
        let mut c = Camera::default();
        c.set_viewport(1000.0, 800.0);
        let bounds = Rect::new(100.0, 200.0, 200.0, 100.0);
        c.fit(bounds, 40.0);
        // Available: 920 x 720; width-limited: 920 / 200 = 4.6 < 720 / 100.
        approx(c.zoom, 4.6);
        approx_pt(c.center, Vec2::new(200.0, 250.0));
        let r = c.visible_world_rect();
        assert!(r.x <= bounds.x && r.right() >= bounds.right());
        assert!(r.y <= bounds.y && r.bottom() >= bounds.bottom());

        // Height-limited case.
        let tall = Rect::new(0.0, 0.0, 100.0, 2000.0);
        c.fit(tall, 50.0);
        approx(c.zoom, (800.0 - 100.0) / 2000.0);
        approx_pt(c.center, Vec2::new(50.0, 1000.0));
    }

    #[test]
    fn fit_degenerate_bounds_and_zoom_clamp() {
        let mut c = Camera::default();
        c.set_viewport(800.0, 600.0);
        c.fit(Rect::new(10.0, 20.0, 0.0, 0.0), 20.0);
        assert_eq!(c.center, Vec2::new(10.0, 20.0));
        assert_eq!(c.zoom, Camera::MAX_ZOOM);

        // Very large bounds clamp at MIN_ZOOM instead of collapsing to zero.
        c.fit(Rect::new(0.0, 0.0, 1_000_000.0, 1_000_000.0), 20.0);
        assert_eq!(c.zoom, Camera::MIN_ZOOM);
        assert_eq!(c.center, Vec2::new(500_000.0, 500_000.0));
    }
}
