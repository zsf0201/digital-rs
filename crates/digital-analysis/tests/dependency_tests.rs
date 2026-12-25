use digital_analysis::{ModelAnalyser, analyse_truth_table};
use digital_components::pins::element_pins;
use digital_core::attrs::{AttrValue, Attrs};
use digital_formats::{CircuitData, DigElement, DigFile, DigWire, Library};
use std::path::PathBuf;

fn analyze_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/resources/analyze")
}

fn load(name: &str) -> (CircuitData, Library) {
    let dir = analyze_dir();
    let file = DigFile::read(&dir.join(name)).unwrap();
    (file.circuit(), Library::scan(&dir))
}

fn pin_pos(pins: &[digital_components::pins::ElemPin], name: &str) -> (i64, i64) {
    pins.iter().find(|p| p.name == name).unwrap().pos
}

#[test]
fn dependency_backtrack() {
    let (circuit, library) = load("analyzeBacktrack.dig");
    let mut analyser = ModelAnalyser::new(&circuit, &library).unwrap();
    let da = analyser.dependency_analyser();
    let inputs: Vec<_> = analyser
        .inputs()
        .iter()
        .map(|s| (s.id, s.name.clone()))
        .collect();
    let get = |out_name: &str| -> Vec<String> {
        let out = analyser
            .outputs()
            .iter()
            .find(|s| s.name == out_name)
            .unwrap();
        da.get_inputs(out.id, &inputs)
    };
    assert_eq!(vec!["1A", "1B"], get("1Y"));
    assert_eq!(vec!["2A", "2B"], get("2Y"));
    assert_eq!(vec!["3A", "3B"], get("3Y"));
    assert_eq!(vec!["4A", "4B", "4C"], get("4Y"));
    let outputs: Vec<_> = analyser.outputs().iter().map(|s| (s.id, ())).collect();
    assert_eq!(20, da.get_required_steps(&outputs));
    let _ = analyser.analyse().unwrap();
}

#[test]
fn dependency_bus_xor() {
    let (circuit, library) = load("multiBitInOutXOr.dig");
    let analyser = ModelAnalyser::new(&circuit, &library).unwrap();
    let da = analyser.dependency_analyser();
    let outputs: Vec<_> = analyser.outputs().iter().map(|s| (s.id, ())).collect();
    // The bus-level XOr is a single node, so every output bit depends on all
    // eight input bits (same coarse dependency as Java's DependencyAnalyser).
    assert_eq!(1024, da.get_required_steps(&outputs));
}

#[test]
fn path_len_xor() {
    let (circuit, library) = load("analyzeTest.dig");
    let analyser = ModelAnalyser::new(&circuit, &library).unwrap();
    assert_eq!(3, analyser.calc_max_path_len().unwrap());
}

#[test]
fn cycle_detection() {
    let mut in_attrs = Attrs::new();
    in_attrs.insert("Label", AttrValue::text("A"));
    let in_el = DigElement {
        element_name: "In".to_string(),
        attributes: in_attrs,
        pos: (0, 0),
    };
    let mut and_attrs = Attrs::new();
    and_attrs.insert("Inputs", AttrValue::text("2"));
    let and_el = DigElement {
        element_name: "And".to_string(),
        attributes: and_attrs,
        pos: (200, 0),
    };
    let mut out_attrs = Attrs::new();
    out_attrs.insert("Label", AttrValue::text("Y"));
    let out_el = DigElement {
        element_name: "Out".to_string(),
        attributes: out_attrs,
        pos: (400, 0),
    };
    let in_pins = element_pins(&in_el).unwrap();
    let and_pins = element_pins(&and_el).unwrap();
    let out_pins = element_pins(&out_el).unwrap();
    let a_out = in_pins[0].pos;
    let in1 = pin_pos(&and_pins, "In_1");
    let in2 = pin_pos(&and_pins, "In_2");
    let and_out = pin_pos(&and_pins, "out");
    let y_in = out_pins[0].pos;
    let circuit = CircuitData {
        version: "1".to_string(),
        attributes: Attrs::new(),
        elements: vec![in_el, and_el, out_el],
        wires: vec![
            DigWire { p1: a_out, p2: in1 },
            DigWire {
                p1: and_out,
                p2: y_in,
            },
            DigWire {
                p1: and_out,
                p2: in2,
            },
        ],
        origin: None,
    };
    let mut analyser = ModelAnalyser::new(&circuit, &Library::empty()).unwrap();
    let err = analyser.analyse().unwrap_err();
    assert_eq!(
        "The circuit contains cycles. It's not possible to analyze such a circuit.",
        err.message
    );
    let err = analyse_truth_table(&circuit, &Library::empty()).unwrap_err();
    assert_eq!(
        "The circuit contains cycles. It's not possible to analyze such a circuit.",
        err.message
    );
}
