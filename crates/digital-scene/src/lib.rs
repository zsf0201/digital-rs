//! Schematic scene geometry, hit testing and theme-driven draw lists.
//!
//! World coordinates use the `.dig` coordinate system (grid raster
//! [`GRID`] = 10 world units). The crate is UI-independent and never depends
//! on GPUI: [`build_draw_list`] emits screen-space primitives in packed
//! `0xRRGGBBAA` colours.

pub mod camera;
pub mod draw;
pub mod geom;
pub mod hit_test;
pub mod palette;
pub mod schematic;
mod shapes;
mod text;

#[cfg(test)]
mod integration_tests;

pub use camera::Camera;
pub use digital_components::pins::{ElemPin, PinDir};
pub use draw::{
    DrawCommand, DrawList, DrawOptions, GridStyle, TextAlign, build_draw_list, wire_level_color,
};
pub use geom::{Rect, Vec2};
pub use hit_test::{BoxSelectMode, Hit, Selection, box_select, hit_test};
pub use palette::Palette;
pub use schematic::{ElementShape, Schematic, SchematicElement};

/// Minor schematic grid spacing in world units (`.dig` pins mostly sit on
/// multiples of 20, which are also multiples of 10).
pub const GRID: f32 = 10.0;

/// Snaps a scalar coordinate to the nearest multiple of [`GRID`].
/// Non-finite inputs are returned unchanged.
pub fn snap_value(value: f32) -> f32 {
    if value.is_finite() {
        (value / GRID).round() * GRID
    } else {
        value
    }
}

/// Snaps both coordinates of `p` to the nearest [`GRID`] intersection.
pub fn snap_point(p: Vec2) -> Vec2 {
    Vec2::new(snap_value(p.x), snap_value(p.y))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn snap_helpers_round_to_grid() {
        assert_eq!(GRID, 10.0);
        assert_eq!(snap_value(14.9), 10.0);
        assert_eq!(snap_value(15.0), 20.0);
        assert_eq!(snap_value(-16.0), -20.0);
        assert_eq!(snap_point(Vec2::new(24.0, -7.0)), Vec2::new(20.0, -10.0));
        assert!(snap_value(f32::NAN).is_nan());
    }
}
