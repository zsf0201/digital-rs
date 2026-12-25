//! NFR startup / open-path timings (SUP-06 cold open proxy, SUP-16 startup).
//!
//! Mirrors the headless part of `Shell::new` / `open_document_path`:
//! `SchematicDocument::open` (XML parse + typed circuit) -> library scan ->
//! `Simulation::new` (model build + `init()` + probes) -> scene build
//! (`Schematic::from_circuit_with` with subcircuit pin resolution) -> first
//! draw list for a 1920x1080 viewport.
//!
//! When the reference corpus is present on this machine the test measures
//! `Conway.dig` (6,010 visual elements / 14,554 wires) and `FullAdder.dig`;
//! otherwise it falls back to an embedded sample circuit so the test still
//! runs on a clean checkout. Measured values are printed with `--nocapture`
//! and recorded in `E:/digital-rs-target/round5_nfr_report.md`.
//!
//! Run:
//!   cargo test -p digital-rs --test nfr_startup -- --nocapture
//!   cargo test --release -p digital-rs --test nfr_startup -- --nocapture

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Instant;

use digital_components::create_model_with_library_and_probes;
use digital_components::pins::{custom_element_pins, element_pins, subcircuit_ports};
use digital_formats::{CircuitData, Library};
use digital_rs::document::SchematicDocument;
use digital_rs::simulation::Simulation;
use digital_scene::{Camera, DrawOptions, Palette, Schematic, build_draw_list};

const CONWAY_CANDIDATES: [&str; 2] = [
    "D:/digital-ref/Digital/src/main/dig/sequential/conway/Conway.dig",
    "D:/digital-ref/Digital-v0.31/Digital/examples/sequential/conway/Conway.dig",
];
const FULL_ADDER_CANDIDATES: [&str; 2] = [
    "D:/digital-ref/Digital-v0.31/Digital/examples/combinatorial/FullAdder.dig",
    "D:/digital-ref/Digital/src/main/dig/combinatorial/FullAdder.dig",
];
const REF_LIB: &str = "D:/digital-ref/Digital-v0.31/Digital/lib";

const SAMPLE_XML: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<circuit><version>1</version><attributes/><visualElements>
  <visualElement><elementName>In</elementName><elementAttributes><entry><string>Label</string><string>A</string></entry></elementAttributes><pos x="0" y="0"/></visualElement>
  <visualElement><elementName>In</elementName><elementAttributes><entry><string>Label</string><string>B</string></entry></elementAttributes><pos x="0" y="40"/></visualElement>
  <visualElement><elementName>In</elementName><elementAttributes><entry><string>Label</string><string>C</string></entry></elementAttributes><pos x="0" y="100"/></visualElement>
  <visualElement><elementName>And</elementName><elementAttributes><entry><string>Label</string><string>G1</string></entry></elementAttributes><pos x="80" y="0"/></visualElement>
  <visualElement><elementName>XOr</elementName><elementAttributes><entry><string>Label</string><string>G2</string></entry></elementAttributes><pos x="80" y="60"/></visualElement>
  <visualElement><elementName>Out</elementName><elementAttributes><entry><string>Label</string><string>Y</string></entry></elementAttributes><pos x="200" y="80"/></visualElement>
</visualElements><wires>
  <wire><p1 x="0" y="0"/><p2 x="80" y="0"/></wire>
  <wire><p1 x="0" y="40"/><p2 x="80" y="40"/></wire>
  <wire><p1 x="0" y="40"/><p2 x="0" y="60"/></wire>
  <wire><p1 x="0" y="60"/><p2 x="80" y="60"/></wire>
  <wire><p1 x="0" y="100"/><p2 x="80" y="100"/></wire>
  <wire><p1 x="140" y="80"/><p2 x="200" y="80"/></wire>
</wires></circuit>"#;

struct Timings {
    label: &'static str,
    parse_ms: f64,
    library_ms: f64,
    model_build_ms: f64,
    sim_new_ms: f64,
    scene_ms: f64,
    draw_ms: f64,
    total_ms: f64,
    elements: usize,
    wires: usize,
    draw_commands: usize,
    model_ok: bool,
    subcircuit_instances: usize,
    pin_names_replica_ms: f64,
}

fn ms(start: Instant) -> f64 {
    start.elapsed().as_secs_f64() * 1000.0
}

fn find_existing(candidates: &[&str]) -> Option<PathBuf> {
    candidates.iter().map(PathBuf::from).find(|p| p.is_file())
}

/// Mirrors `app.rs::build_sim_library` using only public APIs: the circuit's
/// own folder first, then `DIGITAL_RS_LIB`, then the reference lib folder.
fn build_library(origin: Option<&Path>) -> Library {
    let mut lib = origin
        .and_then(|p| p.parent())
        .map(Library::scan)
        .unwrap_or_else(Library::empty);
    if let Some(env_lib) = std::env::var_os("DIGITAL_RS_LIB") {
        for dir in std::env::split_paths(&env_lib) {
            if dir.is_dir() {
                lib.merge(Library::scan(&dir));
            }
        }
    }
    let ref_lib = Path::new(REF_LIB);
    if ref_lib.is_dir() {
        lib.merge(Library::scan(ref_lib));
    }
    lib
}

/// Mirrors `app.rs::build_scene`: resolve subcircuit pins through the library
/// with a per-name cache.
fn build_scene(circuit: &CircuitData, library: &Library) -> Schematic {
    let cache: Rc<RefCell<HashMap<String, Option<CircuitData>>>> =
        Rc::new(RefCell::new(HashMap::new()));
    Schematic::from_circuit_with(circuit, |el| {
        if el.element_name.ends_with(".dig") || element_pins(el).is_err() {
            let child = {
                let mut map = cache.borrow_mut();
                if let Some(entry) = map.get(&el.element_name) {
                    entry.clone()
                } else {
                    let loaded = library.load(&el.element_name).ok();
                    map.insert(el.element_name.clone(), loaded.clone());
                    loaded
                }
            }?;
            let ports = subcircuit_ports(&child).ok()?;
            custom_element_pins(el, &child, &ports).ok()
        } else {
            None
        }
    })
}

fn measure(label: &'static str, path: Option<&Path>, xml: Option<&str>) -> Timings {
    // 1. Parse + typed circuit.
    let start = Instant::now();
    let doc = match (path, xml) {
        (Some(p), _) => SchematicDocument::open(p).expect("reference .dig must open"),
        (None, Some(text)) => SchematicDocument::from_xml(text).expect("sample XML must parse"),
        (None, None) => unreachable!(),
    };
    let parse_ms = ms(start);

    // 2. Library scan (part of the app's open path).
    let start = Instant::now();
    let library = build_library(doc.path.as_deref());
    let library_ms = ms(start);

    // 3a. Pure model build + init (what the CLI stats/test paths pay).
    let start = Instant::now();
    let model_build = create_model_with_library_and_probes(doc.circuit(), &library);
    let model_build_ok = match model_build {
        Ok((mut model, _probes)) => {
            model.init();
            true
        }
        Err(_) => false,
    };
    let model_build_ms = ms(start);

    // 3b. Full `Simulation::new` (model + probes + pin names + recorder
    //     specs + peripherals), which is what `Shell::new` calls.
    let start = Instant::now();
    let sim = Simulation::new(doc.circuit(), &library);
    let sim_new_ms = ms(start);
    let model_ok = model_build_ok && sim.is_ok();
    drop(sim);

    // 4. Scene build with subcircuit pin resolution.
    let start = Instant::now();
    let scene = build_scene(doc.circuit(), &library);
    let scene_ms = ms(start);

    // Diagnostic: `Simulation::new` -> `compute_pin_names` reloads the child
    // `.dig` for every subcircuit instance without caching. Replicate that
    // loop (same public calls) to attribute the `Simulation::new` overhead.
    let subcircuit_instances = doc
        .circuit()
        .elements
        .iter()
        .filter(|el| el.element_name.ends_with(".dig"))
        .count();
    let start = Instant::now();
    let mut replica_pins = 0usize;
    for el in &doc.circuit().elements {
        if (el.element_name.ends_with(".dig") || library.resolve(&el.element_name).is_some())
            && let Ok(child) = library.load(&el.element_name)
            && let Ok(ports) = subcircuit_ports(&child)
            && let Ok(pins) = custom_element_pins(el, &child, &ports)
        {
            replica_pins += pins.len();
        }
    }
    let pin_names_replica_ms = ms(start);
    let _ = replica_pins;

    // 5. First draw list for a 1920x1080 viewport fitted to the scene.
    let mut cam = Camera {
        viewport_w: 1920.0,
        viewport_h: 1080.0,
        ..Camera::default()
    };
    cam.fit(scene.bbox, 20.0);
    let start = Instant::now();
    let draw = build_draw_list(&scene, &cam, &Palette::default(), &DrawOptions::default());
    let draw_ms = ms(start);

    Timings {
        label,
        parse_ms,
        library_ms,
        model_build_ms,
        sim_new_ms,
        scene_ms,
        draw_ms,
        total_ms: parse_ms + library_ms + sim_new_ms + scene_ms + draw_ms,
        elements: scene.elements.len(),
        wires: scene.wires.len(),
        draw_commands: draw.len(),
        model_ok,
        subcircuit_instances,
        pin_names_replica_ms,
    }
}

fn print_timings(t: &Timings) {
    eprintln!(
        "NFR startup [{}] ({}):",
        t.label,
        if cfg!(debug_assertions) {
            "debug"
        } else {
            "release"
        }
    );
    eprintln!("  parse_ms       = {:.3}", t.parse_ms);
    eprintln!("  library_ms     = {:.3}", t.library_ms);
    eprintln!(
        "  model_build_ms = {:.3} (create_model_with_library_and_probes + init)",
        t.model_build_ms
    );
    eprintln!(
        "  sim_new_ms     = {:.3} (Simulation::new; ok={}, overhead {:.3} ms)",
        t.sim_new_ms,
        t.model_ok,
        t.sim_new_ms - t.model_build_ms
    );
    eprintln!(
        "  scene_ms       = {:.3} ({} elements / {} wires)",
        t.scene_ms, t.elements, t.wires
    );
    eprintln!(
        "  draw_ms        = {:.3} ({} commands)",
        t.draw_ms, t.draw_commands
    );
    eprintln!("  total_ms       = {:.3}", t.total_ms);
    eprintln!(
        "  pin_names_replica_ms = {:.3} ({} subcircuit instances; replicates Simulation::new -> compute_pin_names, which reloads the child .dig per instance)",
        t.pin_names_replica_ms, t.subcircuit_instances
    );
}

#[test]
fn nfr_startup_open_conway_parse_scene_model() {
    let conway = find_existing(&CONWAY_CANDIDATES);
    let full_adder = find_existing(&FULL_ADDER_CANDIDATES);

    let conway_t = match &conway {
        Some(path) => measure("Conway.dig", Some(path), None),
        None => measure(
            "embedded sample (Conway.dig not found)",
            None,
            Some(SAMPLE_XML),
        ),
    };
    print_timings(&conway_t);

    // Conway.dig has 6,010 visual elements and 14,554 wires; the scene skips
    // non-drawing elements (Testcase etc.) so assert a lower bound.
    if conway.is_some() {
        assert!(
            conway_t.elements >= 5000,
            "Conway scene unexpectedly small: {} elements",
            conway_t.elements
        );
        assert!(
            conway_t.wires >= 10_000,
            "Conway scene unexpectedly small: {} wires",
            conway_t.wires
        );
        assert!(conway_t.model_ok, "Conway model build failed");
    } else {
        assert!(conway_t.elements >= 4);
        assert!(conway_t.wires >= 3);
        assert!(conway_t.model_ok, "sample model build failed");
    }
    assert!(conway_t.draw_commands > 0);

    if let Some(path) = &full_adder {
        let fa_t = measure("FullAdder.dig", Some(path), None);
        print_timings(&fa_t);
        assert!(fa_t.elements >= 3);
        assert!(fa_t.model_ok, "FullAdder model build failed");
        assert!(fa_t.draw_commands > 0);
        // A small circuit must be much cheaper to open than Conway.
        assert!(
            fa_t.total_ms < conway_t.total_ms.max(1.0),
            "FullAdder open ({:.1} ms) should be faster than Conway ({:.1} ms)",
            fa_t.total_ms,
            conway_t.total_ms
        );
    } else {
        let sample_t = measure("embedded sample", None, Some(SAMPLE_XML));
        print_timings(&sample_t);
        assert!(sample_t.model_ok);
        assert!(sample_t.draw_commands > 0);
    }

    // Regression bounds for the headless open path (parse + library + model +
    // scene + first draw list). SUP-06 targets cold open <= 500 ms; the
    // release bound is a generous regression guard, not the acceptance test
    // (window creation / GPU first frame are not covered headlessly).
    let (total_limit, parse_limit, model_limit, scene_limit, draw_limit) = if cfg!(debug_assertions)
    {
        (8_000.0, 2_000.0, 5_000.0, 2_000.0, 1_000.0)
    } else {
        (3_000.0, 800.0, 2_000.0, 800.0, 500.0)
    };
    assert!(
        conway_t.total_ms <= total_limit,
        "Conway open path {:.1} ms exceeds {total_limit} ms",
        conway_t.total_ms
    );
    assert!(
        conway_t.parse_ms <= parse_limit,
        "Conway parse {:.1} ms exceeds {parse_limit} ms",
        conway_t.parse_ms
    );
    assert!(
        conway_t.sim_new_ms <= model_limit,
        "Conway Simulation::new {:.1} ms exceeds {model_limit} ms",
        conway_t.sim_new_ms
    );
    assert!(
        conway_t.scene_ms <= scene_limit,
        "Conway scene {:.1} ms exceeds {scene_limit} ms",
        conway_t.scene_ms
    );
    assert!(
        conway_t.draw_ms <= draw_limit,
        "Conway first draw list {:.1} ms exceeds {draw_limit} ms",
        conway_t.draw_ms
    );
}
