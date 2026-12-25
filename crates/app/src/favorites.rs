//! View bookmarks (EDIT-14): save/restore camera views in slots `0..=9`.
//!
//! The bookmarks are stored as Digital-compatible circuit attributes
//! `view0`..`view9` whose value is a `TransformHolder`
//! (`<transform><matrix><double>…</double>…</matrix></transform>`), so files
//! saved by Digital-RS can be opened by Digital and vice versa. The matrix is
//! the Java `AffineTransform` layout `[scaleX, shearY, shearX, scaleY, tx, ty]`
//! mapping world coordinates to screen pixels:
//!
//! `screen = zoom * world + (tx, ty)`
//!
//! which is exactly the mapping used by [`digital_scene::Camera`] with
//! `tx = viewport_w / 2 - center.x * zoom` and
//! `ty = viewport_h / 2 - center.y * zoom`.

use digital_core::attrs::{AttrValue, Attrs};
use digital_formats::CircuitData;
use digital_scene::{Camera, Vec2};

use crate::document::SchematicDocument;

/// Number of view bookmark slots (`Ctrl+0`..`Ctrl+9` / `0`..`9`).
pub const MAX_FAVORITES: usize = 10;

/// Prefix of the circuit attribute keys (`view0`..`view9`).
pub const FAVORITE_KEY_PREFIX: &str = "view";

/// A saved camera view in Digital's `TransformHolder` matrix layout.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ViewBookmark {
    matrix: [f64; 6],
}

impl ViewBookmark {
    /// Builds a bookmark from a raw `AffineTransform` matrix. Returns `None`
    /// for non-finite values or non-positive scales.
    pub fn from_matrix(matrix: [f64; 6]) -> Option<Self> {
        if !matrix.iter().all(|v| v.is_finite()) {
            return None;
        }
        if matrix[0] <= 0.0 || matrix[3] <= 0.0 {
            return None;
        }
        Some(Self { matrix })
    }

    /// Raw `[scaleX, shearY, shearX, scaleY, tx, ty]` matrix.
    pub fn matrix(&self) -> [f64; 6] {
        self.matrix
    }

    /// Captures the current camera view.
    pub fn from_camera(camera: &Camera) -> Self {
        let zoom = sanitize_zoom(camera.zoom);
        let center = sanitize_center(camera.center);
        let vw = sanitize_len(camera.viewport_w);
        let vh = sanitize_len(camera.viewport_h);
        Self::from_parts(center, zoom, vw, vh)
    }

    /// Builds a bookmark from a world-space center, zoom and viewport size.
    pub fn from_center_zoom(center: Vec2, zoom: f32, viewport_w: f32, viewport_h: f32) -> Self {
        Self::from_parts(
            sanitize_center(center),
            sanitize_zoom(zoom),
            sanitize_len(viewport_w),
            sanitize_len(viewport_h),
        )
    }

    fn from_parts(center: Vec2, zoom: f64, viewport_w: f64, viewport_h: f64) -> Self {
        let tx = viewport_w * 0.5 - center.x as f64 * zoom;
        let ty = viewport_h * 0.5 - center.y as f64 * zoom;
        Self {
            matrix: [zoom, 0.0, 0.0, zoom, tx, ty],
        }
    }

    /// Converts the matrix back to `(center, zoom)` for the given viewport.
    pub fn center_zoom(&self, viewport_w: f32, viewport_h: f32) -> Option<(Vec2, f32)> {
        let zoom = self.matrix[0];
        if !zoom.is_finite() || zoom <= 0.0 {
            return None;
        }
        let vw = sanitize_len(viewport_w);
        let vh = sanitize_len(viewport_h);
        let cx = (vw * 0.5 - self.matrix[4]) / zoom;
        let cy = (vh * 0.5 - self.matrix[5]) / zoom;
        if !cx.is_finite() || !cy.is_finite() {
            return None;
        }
        Some((Vec2::new(cx as f32, cy as f32), zoom as f32))
    }

    /// Applies the bookmark to `camera`, keeping its current viewport size.
    /// Returns `false` when the matrix cannot be applied.
    pub fn apply_to(&self, camera: &mut Camera) -> bool {
        let Some((center, zoom)) = self.center_zoom(camera.viewport_w, camera.viewport_h) else {
            return false;
        };
        camera.center = center;
        camera.zoom = zoom.clamp(Camera::MIN_ZOOM, Camera::MAX_ZOOM);
        true
    }

    /// True for Digital's default `TransformHolder` identity matrix
    /// (`[1, 0, 0, 1, 0, 0]`), which Digital treats as an unset bookmark.
    pub fn is_identity(&self) -> bool {
        const EPS: f64 = 1e-9;
        (self.matrix[0] - 1.0).abs() < EPS
            && self.matrix[1].abs() < EPS
            && self.matrix[2].abs() < EPS
            && (self.matrix[3] - 1.0).abs() < EPS
            && self.matrix[4].abs() < EPS
            && self.matrix[5].abs() < EPS
    }

    /// Serialises the bookmark as a Digital `TransformHolder` value
    /// (`<transform><matrix><double>…</double>…</matrix></transform>`).
    pub fn to_attr_value(&self) -> AttrValue {
        let doubles = self
            .matrix
            .iter()
            .map(|v| AttrValue::Tagged {
                tag: "double".to_string(),
                attrs: Vec::new(),
                children: Vec::new(),
                text: format_double(*v),
            })
            .collect();
        let matrix = AttrValue::Tagged {
            tag: "matrix".to_string(),
            attrs: Vec::new(),
            children: doubles,
            text: String::new(),
        };
        AttrValue::Tagged {
            tag: "transform".to_string(),
            attrs: Vec::new(),
            children: vec![matrix],
            text: String::new(),
        }
    }

    /// Parses a Digital `TransformHolder` value. Returns `None` for malformed
    /// values or non-positive scales.
    pub fn from_attr_value(value: &AttrValue) -> Option<Self> {
        let AttrValue::Tagged { tag, children, .. } = value else {
            return None;
        };
        if tag.as_str() != "transform" {
            return None;
        }
        let matrix = children.iter().find_map(|child| match child {
            AttrValue::Tagged { tag, children, .. } if tag.as_str() == "matrix" => Some(children),
            _ => None,
        })?;
        if matrix.len() != 6 {
            return None;
        }
        let mut out = [0.0f64; 6];
        for (i, child) in matrix.iter().enumerate() {
            out[i] = child.as_text().trim().parse::<f64>().ok()?;
        }
        Self::from_matrix(out)
    }
}

fn sanitize_zoom(zoom: f32) -> f64 {
    if zoom.is_finite() && zoom > 0.0 {
        zoom as f64
    } else {
        1.0
    }
}

fn sanitize_center(center: Vec2) -> Vec2 {
    Vec2::new(
        if center.x.is_finite() { center.x } else { 0.0 },
        if center.y.is_finite() { center.y } else { 0.0 },
    )
}

fn sanitize_len(value: f32) -> f64 {
    if value.is_finite() && value > 0.0 {
        value as f64
    } else {
        0.0
    }
}

fn format_double(value: f64) -> String {
    if value == 0.0 {
        "0.0".to_string()
    } else {
        format!("{value:?}")
    }
}

/// Ten view bookmark slots (`Ctrl+0`..`Ctrl+9` save, `0`..`9` restore).
#[derive(Clone, Debug, PartialEq)]
pub struct ViewFavorites {
    slots: [Option<ViewBookmark>; MAX_FAVORITES],
}

impl Default for ViewFavorites {
    fn default() -> Self {
        Self {
            slots: [None; MAX_FAVORITES],
        }
    }
}

impl ViewFavorites {
    pub fn new() -> Self {
        Self::default()
    }

    /// Saves `camera` into `slot` (`0..=9`).
    pub fn save(&mut self, slot: usize, camera: &Camera) -> Result<(), String> {
        self.save_bookmark(slot, ViewBookmark::from_camera(camera))
    }

    /// Saves an already-built bookmark into `slot` (`0..=9`).
    pub fn save_bookmark(&mut self, slot: usize, bookmark: ViewBookmark) -> Result<(), String> {
        let Some(entry) = self.slots.get_mut(slot) else {
            return Err(format!(
                "favorite slot {slot} out of range (0..{MAX_FAVORITES})"
            ));
        };
        *entry = Some(bookmark);
        Ok(())
    }

    /// Returns the bookmark stored in `slot`.
    pub fn get(&self, slot: usize) -> Option<ViewBookmark> {
        self.slots.get(slot).copied().flatten()
    }

    /// Restores `slot` into `camera`. Returns `false` when the slot is empty
    /// or the stored matrix cannot be applied.
    pub fn restore(&self, slot: usize, camera: &mut Camera) -> bool {
        let Some(bookmark) = self.get(slot) else {
            return false;
        };
        bookmark.apply_to(camera)
    }

    /// Clears `slot`; returns `true` when a bookmark was removed.
    pub fn clear(&mut self, slot: usize) -> bool {
        let Some(entry) = self.slots.get_mut(slot) else {
            return false;
        };
        entry.take().is_some()
    }

    pub fn clear_all(&mut self) {
        self.slots = [None; MAX_FAVORITES];
    }

    pub fn is_empty(&self) -> bool {
        self.slots.iter().all(Option::is_none)
    }

    pub fn len(&self) -> usize {
        self.slots.iter().filter(|slot| slot.is_some()).count()
    }

    /// Occupied slot indices in ascending order.
    pub fn occupied(&self) -> Vec<usize> {
        self.slots
            .iter()
            .enumerate()
            .filter_map(|(slot, value)| value.is_some().then_some(slot))
            .collect()
    }

    /// Circuit attribute key for `slot` (`view0`..`view9`).
    pub fn attr_key(slot: usize) -> Option<String> {
        (slot < MAX_FAVORITES).then(|| format!("{FAVORITE_KEY_PREFIX}{slot}"))
    }

    /// Parses a `view0`..`view9` circuit attribute key.
    pub fn parse_attr_key(key: &str) -> Option<usize> {
        let rest = key.strip_prefix(FAVORITE_KEY_PREFIX)?;
        if rest.len() != 1 {
            return None;
        }
        let slot = rest.parse::<usize>().ok()?;
        (slot < MAX_FAVORITES).then_some(slot)
    }

    /// Loads bookmarks from circuit attributes. Identity matrices are treated
    /// as unset, matching Digital's `TransformHolder.isIdentity()` check.
    pub fn load_from_attrs(attrs: &Attrs) -> Self {
        let mut out = Self::new();
        for (slot, entry) in out.slots.iter_mut().enumerate() {
            let Some(key) = Self::attr_key(slot) else {
                continue;
            };
            let Some(value) = attrs.get(&key) else {
                continue;
            };
            let Some(bookmark) = ViewBookmark::from_attr_value(value) else {
                continue;
            };
            if bookmark.is_identity() {
                continue;
            }
            *entry = Some(bookmark);
        }
        out
    }

    pub fn load_from_circuit(circuit: &CircuitData) -> Self {
        Self::load_from_attrs(&circuit.attributes)
    }

    pub fn load_from_document(doc: &SchematicDocument) -> Self {
        Self::load_from_attrs(&doc.circuit().attributes)
    }

    /// Serialises occupied, non-identity slots as `(key, value)` pairs.
    pub fn to_attr_entries(&self) -> Vec<(String, AttrValue)> {
        let mut out = Vec::new();
        for (slot, bookmark) in self.slots.iter().enumerate() {
            let Some(bookmark) = bookmark else {
                continue;
            };
            if bookmark.is_identity() {
                continue;
            }
            let Some(key) = Self::attr_key(slot) else {
                continue;
            };
            out.push((key, bookmark.to_attr_value()));
        }
        out
    }

    /// Writes occupied, non-identity slots into `attrs` (existing keys for
    /// empty slots are left untouched; use [`Self::save_to_document`] to
    /// remove stale entries from a document).
    pub fn save_to_attrs(&self, attrs: &mut Attrs) {
        for (key, value) in self.to_attr_entries() {
            attrs.insert(key, value);
        }
    }

    /// Persists the bookmarks into the document's circuit attributes
    /// (`view0`..`view9`), removing entries for empty or identity slots.
    /// Circuit attributes stay editable while the circuit is locked.
    pub fn save_to_document(&self, doc: &mut SchematicDocument) -> Result<(), String> {
        for (slot, bookmark) in self.slots.iter().enumerate() {
            let Some(key) = Self::attr_key(slot) else {
                continue;
            };
            match bookmark {
                Some(bookmark) if !bookmark.is_identity() => {
                    doc.set_circuit_attribute(&key, bookmark.to_attr_value())?;
                }
                _ => {
                    doc.remove_circuit_attribute(&key)?;
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn camera(center: Vec2, zoom: f32, w: f32, h: f32) -> Camera {
        Camera {
            center,
            zoom,
            viewport_w: w,
            viewport_h: h,
        }
    }

    fn approx(a: f32, b: f32) {
        assert!((a - b).abs() < 1e-3, "expected {b}, got {a}");
    }

    #[test]
    fn save_and_restore_roundtrip() {
        let cam = camera(Vec2::new(120.0, -40.0), 1.5, 800.0, 600.0);
        let mut favorites = ViewFavorites::new();
        favorites.save(0, &cam).unwrap();
        assert_eq!(favorites.len(), 1);
        assert_eq!(favorites.occupied(), vec![0]);

        let mut restored = camera(Vec2::ZERO, 1.0, 800.0, 600.0);
        assert!(favorites.restore(0, &mut restored));
        approx(restored.center.x, 120.0);
        approx(restored.center.y, -40.0);
        approx(restored.zoom, 1.5);
    }

    #[test]
    fn slots_are_bounded_and_clearable() {
        let cam = camera(Vec2::new(10.0, 20.0), 2.0, 800.0, 600.0);
        let mut favorites = ViewFavorites::new();
        assert!(favorites.save(MAX_FAVORITES, &cam).is_err());
        assert!(favorites.get(MAX_FAVORITES).is_none());
        assert!(!favorites.restore(MAX_FAVORITES, &mut camera(Vec2::ZERO, 1.0, 800.0, 600.0)));
        assert!(!favorites.clear(MAX_FAVORITES));

        favorites.save(0, &cam).unwrap();
        assert!(favorites.clear(0));
        assert!(!favorites.clear(0));
        assert!(favorites.is_empty());
    }

    #[test]
    fn all_ten_slots_can_be_used() {
        let mut favorites = ViewFavorites::new();
        for slot in 0..MAX_FAVORITES {
            let cam = camera(
                Vec2::new(slot as f32 * 10.0, slot as f32 * -5.0),
                1.0 + slot as f32 * 0.1,
                800.0,
                600.0,
            );
            favorites.save(slot, &cam).unwrap();
        }
        assert_eq!(favorites.len(), MAX_FAVORITES);
        assert_eq!(favorites.occupied(), (0..MAX_FAVORITES).collect::<Vec<_>>());
        favorites.clear_all();
        assert!(favorites.is_empty());
    }

    #[test]
    fn restore_missing_slot_leaves_camera_untouched() {
        let favorites = ViewFavorites::new();
        let mut cam = camera(Vec2::new(5.0, 6.0), 1.5, 800.0, 600.0);
        assert!(!favorites.restore(3, &mut cam));
        assert_eq!(cam.center, Vec2::new(5.0, 6.0));
        assert_eq!(cam.zoom, 1.5);
    }

    #[test]
    fn matrix_roundtrip_and_identity() {
        let bookmark = ViewBookmark::from_center_zoom(Vec2::new(50.0, -25.0), 2.0, 800.0, 600.0);
        let matrix = bookmark.matrix();
        assert_eq!(matrix[0], 2.0);
        assert_eq!(matrix[1], 0.0);
        assert_eq!(matrix[2], 0.0);
        assert_eq!(matrix[3], 2.0);
        assert_eq!(matrix[4], 400.0 - 100.0);
        assert_eq!(matrix[5], 300.0 + 50.0);

        let (center, zoom) = bookmark.center_zoom(800.0, 600.0).unwrap();
        approx(center.x, 50.0);
        approx(center.y, -25.0);
        approx(zoom, 2.0);

        let identity = ViewBookmark::from_matrix([1.0, 0.0, 0.0, 1.0, 0.0, 0.0]).unwrap();
        assert!(identity.is_identity());
        assert!(!bookmark.is_identity());
        assert!(ViewBookmark::from_matrix([0.0, 0.0, 0.0, 1.0, 0.0, 0.0]).is_none());
        assert!(ViewBookmark::from_matrix([f64::NAN, 0.0, 0.0, 1.0, 0.0, 0.0]).is_none());
    }

    #[test]
    fn apply_to_clamps_zoom_and_rejects_invalid() {
        let mut cam = camera(Vec2::ZERO, 1.0, 800.0, 600.0);
        let high = ViewBookmark::from_center_zoom(Vec2::ZERO, 100.0, 800.0, 600.0);
        assert!(high.apply_to(&mut cam));
        assert_eq!(cam.zoom, Camera::MAX_ZOOM);
        let low = ViewBookmark::from_center_zoom(Vec2::ZERO, 0.001, 800.0, 600.0);
        assert!(low.apply_to(&mut cam));
        assert_eq!(cam.zoom, Camera::MIN_ZOOM);

        let invalid = ViewBookmark { matrix: [0.0; 6] };
        let before = cam;
        assert!(!invalid.apply_to(&mut cam));
        assert_eq!(cam, before);
    }

    #[test]
    fn transform_holder_attr_value_roundtrip() {
        let bookmark = ViewBookmark::from_center_zoom(Vec2::new(50.0, -25.0), 2.0, 800.0, 600.0);
        let value = bookmark.to_attr_value();
        match &value {
            AttrValue::Tagged { tag, children, .. } => {
                assert_eq!(tag, "transform");
                assert_eq!(children.len(), 1);
                match &children[0] {
                    AttrValue::Tagged { tag, children, .. } => {
                        assert_eq!(tag, "matrix");
                        assert_eq!(children.len(), 6);
                        assert_eq!(children[0].as_text(), "2.0");
                        assert_eq!(children[4].as_text(), "300.0");
                    }
                    other => panic!("expected matrix, got {other:?}"),
                }
            }
            other => panic!("expected transform, got {other:?}"),
        }
        let parsed = ViewBookmark::from_attr_value(&value).unwrap();
        assert_eq!(parsed.matrix(), bookmark.matrix());

        assert!(ViewBookmark::from_attr_value(&AttrValue::text("x")).is_none());
        let bad_matrix = AttrValue::Tagged {
            tag: "transform".to_string(),
            attrs: Vec::new(),
            children: vec![AttrValue::Tagged {
                tag: "matrix".to_string(),
                attrs: Vec::new(),
                children: vec![AttrValue::text("1.0")],
                text: String::new(),
            }],
            text: String::new(),
        };
        assert!(ViewBookmark::from_attr_value(&bad_matrix).is_none());
    }

    #[test]
    fn load_and_save_circuit_attributes() {
        let bm0 = ViewBookmark::from_center_zoom(Vec2::new(10.0, 20.0), 1.5, 800.0, 600.0);
        let bm2 = ViewBookmark::from_center_zoom(Vec2::new(-30.0, 40.0), 0.75, 800.0, 600.0);
        let identity = ViewBookmark::from_matrix([1.0, 0.0, 0.0, 1.0, 0.0, 0.0]).unwrap();

        let mut attrs = Attrs::new();
        attrs.insert("view0", bm0.to_attr_value());
        attrs.insert("view2", bm2.to_attr_value());
        attrs.insert("view3", identity.to_attr_value());
        attrs.insert("view10", bm0.to_attr_value());

        let favorites = ViewFavorites::load_from_attrs(&attrs);
        assert_eq!(favorites.len(), 2);
        assert_eq!(favorites.get(0).unwrap().matrix(), bm0.matrix());
        assert_eq!(favorites.get(2).unwrap().matrix(), bm2.matrix());
        assert!(favorites.get(3).is_none());
        assert!(favorites.get(10).is_none());

        let mut out = Attrs::new();
        favorites.save_to_attrs(&mut out);
        assert!(out.get("view0").is_some());
        assert!(out.get("view2").is_some());
        assert!(out.get("view3").is_none());
    }

    #[test]
    fn attr_key_helpers() {
        assert_eq!(ViewFavorites::attr_key(0).as_deref(), Some("view0"));
        assert_eq!(ViewFavorites::attr_key(9).as_deref(), Some("view9"));
        assert_eq!(ViewFavorites::attr_key(10), None);
        assert_eq!(ViewFavorites::parse_attr_key("view0"), Some(0));
        assert_eq!(ViewFavorites::parse_attr_key("view9"), Some(9));
        assert_eq!(ViewFavorites::parse_attr_key("view10"), None);
        assert_eq!(ViewFavorites::parse_attr_key("view"), None);
        assert_eq!(ViewFavorites::parse_attr_key("other0"), None);
    }

    #[test]
    fn document_roundtrip_and_locked_save() {
        let mut doc = SchematicDocument::new_empty();
        let mut favorites = ViewFavorites::new();
        favorites
            .save(1, &camera(Vec2::new(100.0, 200.0), 1.25, 800.0, 600.0))
            .unwrap();
        favorites.save_to_document(&mut doc).unwrap();
        assert!(doc.circuit().attributes.get("view1").is_some());
        let xml = doc.to_xml();
        assert!(xml.contains("<transform>"));
        assert!(xml.contains("<matrix>"));
        assert!(xml.contains("<double>"));

        let loaded = ViewFavorites::load_from_document(&doc);
        assert_eq!(
            loaded.get(1).unwrap().matrix(),
            favorites.get(1).unwrap().matrix()
        );

        favorites.clear(1);
        favorites.save_to_document(&mut doc).unwrap();
        assert!(doc.circuit().attributes.get("view1").is_none());

        // Saving bookmarks is a circuit-attribute edit and works while locked.
        doc.set_locked(true).unwrap();
        favorites
            .save(0, &camera(Vec2::new(10.0, 20.0), 2.0, 800.0, 600.0))
            .unwrap();
        favorites.save_to_document(&mut doc).unwrap();
        assert!(doc.circuit().attributes.get("view0").is_some());
    }

    #[test]
    fn identity_bookmark_is_not_written_to_document() {
        let mut doc = SchematicDocument::new_empty();
        let mut favorites = ViewFavorites::new();
        let identity_cam = camera(Vec2::new(400.0, 300.0), 1.0, 800.0, 600.0);
        favorites.save(0, &identity_cam).unwrap();
        assert!(favorites.get(0).unwrap().is_identity());
        favorites.save_to_document(&mut doc).unwrap();
        assert!(doc.circuit().attributes.get("view0").is_none());
    }
}
