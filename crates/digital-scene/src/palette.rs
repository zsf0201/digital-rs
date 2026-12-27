//! UI-independent colour palette for the schematic draw list.
//!
//! Every colour is a packed `0xRRGGBBAA` `u32` so `digital-scene` never has
//! to depend on GPUI or any other UI crate. The application maps the active
//! [`ThemeTokens`] onto these fields (with the 260 ms theme transition
//! applied before packing).

/// Packed `0xRRGGBBAA` colours used by [`crate::build_draw_list`].
///
/// The names mirror the design tokens and canvas layer roles. `Default`
/// provides a dark (graphite-like) palette suitable for tests and previews.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Palette {
    /// Canvas background (`bg`).
    pub canvas_bg: u32,
    /// Minor grid lines / dot pattern colour (`canvasGrid`).
    pub grid_minor: u32,
    /// Major grid lines every 50 world units (`canvasGridMajor`).
    pub grid_major: u32,
    /// Wire colour for logic high (`wireHi`).
    pub wire_high: u32,
    /// Wire colour for logic low (`wireLo`); also the default wire colour.
    pub wire_low: u32,
    /// Wire colour for high impedance (`wireZ`).
    pub wire_z: u32,
    /// Wire colour for unknown/conflict (`wireX`).
    pub wire_x: u32,
    /// Bus colour when no simulation state is supplied (`bus`).
    pub bus: u32,
    /// Fill of component bodies (`raised`/`surface`).
    pub body_fill: u32,
    /// Reserved alternate body fill for selected elements. Selection never
    /// changes the fill (see [`crate::build_draw_list`]), so the draw list
    /// keeps using `body_fill`.
    pub body_fill_selected: u32,
    /// Outline of component bodies (`ink`).
    pub body_stroke: u32,
    /// Outline of selected component bodies (`accent`).
    pub body_stroke_selected: u32,
    /// Pin stub / pin symbol colour (`ink`).
    pub pin: u32,
    /// Pin colour for selected or hovered pins (`accent`).
    pub pin_selected: u32,
    /// Pin name text (`ink2`).
    pub pin_text: u32,
    /// Primary element label text (`ink`).
    pub label: u32,
    /// De-emphasised text: refdes, bus width annotations (`ink3`).
    pub label_muted: u32,
    /// Primary accent (`accent`): selection frame, handles, wire preview.
    pub accent: u32,
    /// Translucent accent (`accentSoft`).
    pub accent_soft: u32,
    /// Hover outline colour (translucent accent).
    pub hover: u32,
    /// Rubber-band selection fill (translucent accent).
    pub rubber_fill: u32,
    /// Rubber-band selection border.
    pub rubber_stroke: u32,
    /// Fill of the four selection handles (`overlay`).
    pub handle_fill: u32,
    /// Raised surface colour.
    pub raised: u32,
    /// Default pin/junction connection dot colour.
    pub dot: u32,
    /// Lit LED body fill (`wireX` red).
    pub led_on: u32,
    /// Soft glow around a lit LED (`wireX` with low alpha).
    pub led_on_soft: u32,
    /// Glyph colour drawn on a lit LED body.
    pub led_glyph_on: u32,
    /// Body fill of an `In` element whose output is logic high.
    pub input_high: u32,
    /// Marker colour for dangling (unconnected) wire endpoints.
    pub dangling: u32,
    /// Soft elevation shadow under dragged elements (`dragShadow`).
    pub drag_shadow: u32,
}

impl Default for Palette {
    /// Dark graphite-like palette (see `docs/design/tokens.json`).
    fn default() -> Self {
        Self {
            canvas_bg: 0x16181BFF,
            grid_minor: 0x262B31FF,
            grid_major: 0x30363EFF,
            wire_high: 0x63C98EFF,
            wire_low: 0x7C8794FF,
            wire_z: 0xD9A441FF,
            wire_x: 0xE56F63FF,
            bus: 0xD9DDE2FF,
            body_fill: 0x24282DFF,
            body_fill_selected: 0x2D333AFF,
            body_stroke: 0xE9E6E0FF,
            body_stroke_selected: 0xD68E58FF,
            pin: 0xE9E6E0FF,
            pin_selected: 0xD68E58FF,
            pin_text: 0xB0B0ACFF,
            label: 0xE9E6E0FF,
            label_muted: 0x8E949CFF,
            accent: 0xD68E58FF,
            accent_soft: 0xD68E5826,
            hover: 0xD68E5899,
            rubber_fill: 0xD68E5826,
            rubber_stroke: 0xD68E58CC,
            handle_fill: 0x282C32FF,
            raised: 0x24282DFF,
            dot: 0x7C8794FF,
            led_on: 0xFF5A50FF,
            led_on_soft: 0xFF5A5040,
            led_glyph_on: 0xFFFFFFFF,
            input_high: 0x63C98E38,
            dangling: 0xE56F63FF,
            drag_shadow: 0x0F172A47,
        }
    }
}
