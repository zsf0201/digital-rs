//! NFR benchmark for the SUP-06 target scene size: 5000 elements + 5000 wires.
//!
//! Measures (and prints) the cost of:
//! 1. building a [`Schematic`] from a synthetic 5000/5000 [`CircuitData`];
//! 2. viewport culling (visible element/wire counts for a 1920x1080 view);
//! 3. [`build_draw_list`] for a 1920x1080 viewport at zoom 1.0 (culled) and
//!    fitted to the whole scene (LOD-simplified);
//! 4. 1000 mixed hit tests (element bodies, pins, wires, empty space).
//!
//! The bounds are deliberately generous regression guards (they catch
//! accidental O(n^2) blow-ups, not micro-benchmark noise); the measured
//! numbers are printed with `--nocapture` and recorded in
//! `E:/digital-rs-target/round5_nfr_report.md`.
//!
//! Run:
//!   cargo test -p digital-scene --test nfr_5000 -- --nocapture
//!   cargo test --release -p digital-scene --test nfr_5000 -- --nocapture

use std::time::Instant;

use digital_core::attrs::{AttrValue, Attrs};
use digital_formats::{CircuitData, DigElement, DigWire};
use digital_scene::{Camera, DrawOptions, Hit, Palette, Rect, Schematic, Vec2, build_draw_list};

const ELEMENTS: usize = 5000;
const WIRES: usize = 5000;
const COLS: usize = 100;
const COL_SPACING: i64 = 160;
const ROW_SPACING: i64 = 100;
const VIEW_W: f32 = 1920.0;
const VIEW_H: f32 = 1080.0;

/// Element kinds chosen so every body center is more than the 8 px pin pick
/// radius away from its own pins (keeps the hit-test expectations exact).
const KINDS: [&str; 9] = [
    "And", "Or", "XOr", "NAnd", "Not", "In", "Out", "LED", "Clock",
];

fn element_pos(i: usize) -> (i64, i64) {
    let col = (i % COLS) as i64;
    let row = (i / COLS) as i64;
    (col * COL_SPACING, row * ROW_SPACING)
}

fn build_circuit() -> CircuitData {
    let mut elements = Vec::with_capacity(ELEMENTS);
    for i in 0..ELEMENTS {
        let mut attrs = Attrs::new();
        attrs.insert("Label", AttrValue::text(format!("E{i}")));
        elements.push(DigElement {
            element_name: KINDS[i % KINDS.len()].to_string(),
            attributes: attrs,
            pos: element_pos(i),
        });
    }
    let mut wires = Vec::with_capacity(WIRES);
    for i in 0..WIRES {
        let (x, y) = element_pos(i);
        // Short wire in the gap between column `col` and `col + 1`, clear of
        // every element body and pin (see `KINDS` / `COL_SPACING`).
        wires.push(DigWire {
            p1: (x + 80, y + 20),
            p2: (x + 120, y + 20),
        });
    }
    CircuitData {
        version: "1".to_string(),
        attributes: Attrs::new(),
        elements,
        wires,
        origin: None,
    }
}

fn cull_counts(scene: &Schematic, view: Rect) -> (usize, usize) {
    let elements = scene
        .elements
        .iter()
        .filter(|el| el.body.intersects(view))
        .count();
    let wires = scene
        .wires
        .iter()
        .filter(|&&(a, b)| Rect::from_two(a, b).intersects(view))
        .count();
    (elements, wires)
}

fn ms(start: Instant) -> f64 {
    start.elapsed().as_secs_f64() * 1000.0
}

#[test]
fn nfr_5000_scene_build_cull_draw_and_hit_test() {
    let circuit = build_circuit();
    assert_eq!(circuit.elements.len(), ELEMENTS);
    assert_eq!(circuit.wires.len(), WIRES);

    // 1. Scene build.
    let start = Instant::now();
    let scene = Schematic::from_circuit(&circuit);
    let build_ms = ms(start);
    assert_eq!(scene.elements.len(), ELEMENTS);
    assert_eq!(scene.wires.len(), WIRES);
    assert!(scene.bbox.w.is_finite() && scene.bbox.h.is_finite());
    assert!(scene.bbox.w >= (COLS as f32 - 1.0) * COL_SPACING as f32);
    assert!(scene.bbox.h >= 49.0 * ROW_SPACING as f32);

    // 2. Viewport culling for a 1920x1080 view at zoom 1.0, centred on the
    //    middle of the grid.
    let cam = Camera {
        center: Vec2::new(
            (COLS as f32 - 1.0) * COL_SPACING as f32 * 0.5,
            24.5 * ROW_SPACING as f32,
        ),
        zoom: 1.0,
        viewport_w: VIEW_W,
        viewport_h: VIEW_H,
    };
    let view = cam.visible_world_rect().expand(20.0);
    let start = Instant::now();
    let (visible_elements, visible_wires) = cull_counts(&scene, view);
    let cull_ms = ms(start);
    assert!(visible_elements > 0 && visible_elements < ELEMENTS / 4);
    assert!(visible_wires > 0 && visible_wires < WIRES / 4);

    // 3a. Draw list for the culled 1920x1080 view at zoom 1.0.
    let palette = Palette::default();
    let opts = DrawOptions::default();
    let start = Instant::now();
    let culled_draw = build_draw_list(&scene, &cam, &palette, &opts);
    let draw_culled_ms = ms(start);
    assert!(!culled_draw.is_empty());
    assert!(
        culled_draw.len() < 20_000,
        "culled draw list unexpectedly large: {}",
        culled_draw.len()
    );

    // 3b. Draw list fitted to the whole scene (all 5000 elements visible, LOD
    //     simplified because zoom < 0.4).
    let mut fit_cam = Camera {
        viewport_w: VIEW_W,
        viewport_h: VIEW_H,
        ..Camera::default()
    };
    fit_cam.fit(scene.bbox, 20.0);
    assert!(
        fit_cam.zoom < 0.4,
        "fit zoom {} should use LOD",
        fit_cam.zoom
    );
    let start = Instant::now();
    let fit_draw = build_draw_list(&scene, &fit_cam, &palette, &opts);
    let draw_fit_ms = ms(start);
    assert!(
        fit_draw.len() > culled_draw.len(),
        "fit-all draw list ({}) should exceed culled ({})",
        fit_draw.len(),
        culled_draw.len()
    );
    assert!(
        fit_draw.len() < 100_000,
        "fit-all draw list unexpectedly large: {}",
        fit_draw.len()
    );

    // 4. 1000 mixed hit tests at zoom 1.0.
    let mut element_centers = Vec::with_capacity(400);
    for i in 0..400 {
        let idx = (i * 13) % ELEMENTS;
        element_centers.push(scene.elements[idx].body.center());
    }
    let mut pin_points = Vec::with_capacity(300);
    for i in 0..300 {
        let idx = (i * 17) % ELEMENTS;
        let el = &scene.elements[idx];
        let pin = el.pins.first().expect("synthetic element has pins");
        pin_points.push(Vec2::new(pin.pos.0 as f32, pin.pos.1 as f32));
    }
    let mut wire_points = Vec::with_capacity(200);
    for i in 0..200 {
        let idx = (i * 23) % WIRES;
        let (a, b) = scene.wires[idx];
        wire_points.push(Vec2::new((a.x + b.x) * 0.5, (a.y + b.y) * 0.5));
    }
    let mut empty_points = Vec::with_capacity(100);
    for i in 0..100 {
        let (x, y) = element_pos((i * 29) % ELEMENTS);
        empty_points.push(Vec2::new(x as f32 + 100.0, y as f32 + 70.0));
    }
    assert_eq!(
        element_centers.len() + pin_points.len() + wire_points.len() + empty_points.len(),
        1000
    );

    let start = Instant::now();
    let mut element_hits = 0usize;
    let mut pin_hits = 0usize;
    let mut wire_hits = 0usize;
    let mut none_hits = 0usize;
    for p in &element_centers {
        match scene.hit_test(*p, 1.0) {
            Some(Hit::Element(_)) => element_hits += 1,
            other => panic!("expected Element hit at {p:?}, got {other:?}"),
        }
    }
    for p in &pin_points {
        match scene.hit_test(*p, 1.0) {
            Some(Hit::Pin { .. }) => pin_hits += 1,
            other => panic!("expected Pin hit at {p:?}, got {other:?}"),
        }
    }
    for p in &wire_points {
        match scene.hit_test(*p, 1.0) {
            Some(Hit::Wire(_)) => wire_hits += 1,
            other => panic!("expected Wire hit at {p:?}, got {other:?}"),
        }
    }
    for p in &empty_points {
        match scene.hit_test(*p, 1.0) {
            None => none_hits += 1,
            other => panic!("expected no hit at {p:?}, got {other:?}"),
        }
    }
    let hit_1000_ms = ms(start);
    assert_eq!(element_hits, 400);
    assert_eq!(pin_hits, 300);
    assert_eq!(wire_hits, 200);
    assert_eq!(none_hits, 100);

    let per_hit_us = hit_1000_ms * 1000.0 / 1000.0;
    eprintln!(
        "NFR-5000 scene ({} elements / {} wires, {}):",
        scene.elements.len(),
        scene.wires.len(),
        if cfg!(debug_assertions) {
            "debug"
        } else {
            "release"
        }
    );
    eprintln!("  scene_build_ms      = {build_ms:.3}");
    eprintln!(
        "  cull_ms             = {cull_ms:.3} (visible {} elements / {} wires of {}/{}; {:.1}% elements)",
        visible_elements,
        visible_wires,
        ELEMENTS,
        WIRES,
        visible_elements as f64 * 100.0 / ELEMENTS as f64
    );
    eprintln!(
        "  draw_culled_ms      = {draw_culled_ms:.3} ({} commands, zoom {:.2})",
        culled_draw.len(),
        cam.zoom
    );
    eprintln!(
        "  draw_fit_all_ms     = {draw_fit_ms:.3} ({} commands, zoom {:.3})",
        fit_draw.len(),
        fit_cam.zoom
    );
    eprintln!(
        "  hit_test_1000_ms    = {hit_1000_ms:.3} ({per_hit_us:.2} us/hit; {element_hits} element, {pin_hits} pin, {wire_hits} wire, {none_hits} miss)"
    );

    // Regression bounds: generous enough for debug builds and slow CI, tight
    // enough to catch accidental O(n^2) scans or per-frame full rebuilds.
    let (build_limit, cull_limit, draw_limit, hit_limit) = if cfg!(debug_assertions) {
        (1_000.0, 100.0, 1_000.0, 3_000.0)
    } else {
        (300.0, 30.0, 300.0, 1_500.0)
    };
    assert!(
        build_ms <= build_limit,
        "scene build {build_ms:.1} ms exceeds {build_limit} ms"
    );
    assert!(
        cull_ms <= cull_limit,
        "culling {cull_ms:.1} ms exceeds {cull_limit} ms"
    );
    assert!(
        draw_culled_ms <= draw_limit,
        "culled draw list {draw_culled_ms:.1} ms exceeds {draw_limit} ms"
    );
    assert!(
        draw_fit_ms <= draw_limit,
        "fit-all draw list {draw_fit_ms:.1} ms exceeds {draw_limit} ms"
    );
    assert!(
        hit_1000_ms <= hit_limit,
        "1000 hit tests {hit_1000_ms:.1} ms exceeds {hit_limit} ms"
    );
}
