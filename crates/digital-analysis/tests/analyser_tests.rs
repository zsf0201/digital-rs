use digital_analysis::{ModelAnalyser, ThreeStateValue, TruthTable, analyse_truth_table};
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

fn analyse(name: &str) -> TruthTable {
    let (circuit, library) = load(name);
    analyse_truth_table(&circuit, &library).unwrap()
}

fn check_table(table: &digital_analysis::BoolTable, expected: &[ThreeStateValue]) {
    assert_eq!(expected.len(), table.size(), "wrong table size");
    for (i, e) in expected.iter().enumerate() {
        assert_eq!(*e, table.get(i), "wrong value {i}");
    }
}

fn check_2bit_counter(tt: &TruthTable) {
    assert_eq!(4, tt.rows());
    assert_eq!(4, tt.get_cols());
    assert_eq!(0, tt.get_value(0, 2));
    assert_eq!(1, tt.get_value(1, 2));
    assert_eq!(1, tt.get_value(2, 2));
    assert_eq!(0, tt.get_value(3, 2));
    assert_eq!(1, tt.get_value(0, 3));
    assert_eq!(0, tt.get_value(1, 3));
    assert_eq!(1, tt.get_value(2, 3));
    assert_eq!(0, tt.get_value(3, 3));
}

fn check_ident(tt: &TruthTable) {
    check_table(
        tt.get_result_by_name("B_1").unwrap(),
        &[
            ThreeStateValue::Zero,
            ThreeStateValue::Zero,
            ThreeStateValue::One,
            ThreeStateValue::One,
        ],
    );
    check_table(
        tt.get_result_by_name("B_0").unwrap(),
        &[
            ThreeStateValue::Zero,
            ThreeStateValue::One,
            ThreeStateValue::Zero,
            ThreeStateValue::One,
        ],
    );
}

#[test]
fn analyzer_xor() {
    let tt = analyse("analyzeTest.dig");
    assert_eq!(4, tt.rows());
    assert_eq!(3, tt.get_cols());
    assert_eq!(0, tt.get_value(0, 2));
    assert_eq!(1, tt.get_value(1, 2));
    assert_eq!(1, tt.get_value(2, 2));
    assert_eq!(0, tt.get_value(3, 2));
    assert_eq!(
        "A\tB\tY\t\n0\t0\t0\t\n0\t1\t1\t\n1\t0\t1\t\n1\t1\t0\t\n",
        tt.to_java_string()
    );
}

#[test]
fn analyzer_dff() {
    check_2bit_counter(&analyse("analyzeTestDFF.dig"));
}

#[test]
fn analyzer_dff_inv_in() {
    check_2bit_counter(&analyse("analyzeTestDFFInvIn.dig"));
}

#[test]
fn analyzer_jkff() {
    check_2bit_counter(&analyse("analyzeTestJKFF.dig"));
}

#[test]
fn analyzer_jkff_nested() {
    check_2bit_counter(&analyse("analyzeTestJKFFNested.dig"));
}

#[test]
fn analyzer_jkff_inv_in() {
    check_2bit_counter(&analyse("analyzeTestJKFFInvIn.dig"));
}

#[test]
fn analyzer_tff() {
    check_2bit_counter(&analyse("analyzeTestTFF.dig"));
}

#[test]
fn analyzer_tff_enable() {
    check_2bit_counter(&analyse("analyzeTestTFFEnable.dig"));
}

#[test]
fn analyzer_tff_enable_inv_in() {
    check_2bit_counter(&analyse("analyzeTestTFFEnableInvIn.dig"));
}

#[test]
fn analyzer_counter() {
    check_2bit_counter(&analyse("analyzeTestCounter.dig"));
}

#[test]
fn analyzer_counter_inv_inputs() {
    check_2bit_counter(&analyse("analyzeTestCounterInvIn.dig"));
}

#[test]
fn analyzer_counter_preset() {
    check_2bit_counter(&analyse("analyzeTestCounterPreset.dig"));
}

#[test]
fn analyzer_register() {
    check_2bit_counter(&analyse("analyzeTestRegister.dig"));
}

#[test]
fn analyzer_unique_names() {
    let (circuit, library) = load("uniqueNames.dig");
    assert!(ModelAnalyser::new(&circuit, &library).is_err());
}

#[test]
fn analyzer_unique_names2() {
    let (circuit, library) = load("uniqueNames2.dig");
    let analyser = ModelAnalyser::new(&circuit, &library).unwrap();
    let ins = analyser.inputs();
    assert_eq!(2, ins.len());
    assert_eq!("Q_0n", ins[0].name);
    assert_eq!("Q_01n", ins[1].name);
}

#[test]
fn analyzer_unique_names3() {
    let (circuit, library) = load("uniqueNames3.dig");
    let analyser = ModelAnalyser::new(&circuit, &library).unwrap();
    let ins = analyser.inputs();
    assert_eq!(2, ins.len());
    assert_eq!("Z^n", ins[0].name);
    assert_eq!("Z_1^n", ins[1].name);
}

#[test]
fn analyzer_unique_names4() {
    let (circuit, library) = load("uniqueNames4.dig");
    let analyser = ModelAnalyser::new(&circuit, &library).unwrap();
    let ins = analyser.inputs();
    assert_eq!(2, ins.len());
    assert_eq!("B^n", ins[0].name);
    assert_eq!("A^n", ins[1].name);
}

#[test]
fn analyzer_multi_bit_counter() {
    let tt = analyse("multiBitCounter.dig");
    check_table(
        tt.get_result_by_name("Q_0^{n+1}").unwrap(),
        &[
            ThreeStateValue::One,
            ThreeStateValue::Zero,
            ThreeStateValue::One,
            ThreeStateValue::Zero,
        ],
    );
    check_table(
        tt.get_result_by_name("Q_1^{n+1}").unwrap(),
        &[
            ThreeStateValue::Zero,
            ThreeStateValue::One,
            ThreeStateValue::One,
            ThreeStateValue::Zero,
        ],
    );
    assert_eq!("Y_1", tt.get_result_name(2));
    assert_eq!("Y_0", tt.get_result_name(3));
    let y1 = tt.get_result(2);
    let y0 = tt.get_result(3);
    for i in 0..4 {
        assert_eq!((i & 1) > 0, y0.get(i).invert().as_bool());
        assert_eq!((i & 2) > 0, y1.get(i).invert().as_bool());
    }
}

#[test]
fn analyzer_multi_bit_in_out() {
    let mut tt = analyse("multiBitInOut.dig");
    check_ident(&tt);
    let p = tt.model_analyzer_info_mut().unwrap().pins();
    assert_eq!(Some(&"i1".to_string()), p.get("A_0"));
    assert_eq!(Some(&"i2".to_string()), p.get("A_1"));
    assert_eq!(Some(&"o1".to_string()), p.get("B_0"));
    assert_eq!(Some(&"o2".to_string()), p.get("B_1"));
}

#[test]
fn analyzer_multi_bit_in_out_def() {
    check_ident(&analyse("multiBitInOutDef.dig"));
}

#[test]
fn analyzer_multi_bit_pins() {
    let tt = analyse("multiBitInOutXOr.dig");
    let info = tt.model_analyzer_info().unwrap();
    assert_eq!(2, info.input_bus_list().len());
    let a = &info.input_bus_list()[0];
    assert_eq!("A", a.name);
    assert_eq!(vec!["A_0", "A_1", "A_2", "A_3"], a.signals);
    let b = &info.input_bus_list()[1];
    assert_eq!("B", b.name);
    assert_eq!(vec!["B_0", "B_1", "B_2", "B_3"], b.signals);
    assert_eq!(1, info.output_bus_list().len());
    let s = &info.output_bus_list()[0];
    assert_eq!("S", s.name);
    assert_eq!(vec!["S_0", "S_1", "S_2", "S_3"], s.signals);
}

fn check_remaining(table: &digital_analysis::BoolTable, vars: &[&str]) {
    assert!(table.is_expanded());
    assert_eq!(vars, table.expanded_vars().unwrap());
}

#[test]
fn analyzer_backtrack() {
    let tt = analyse("analyzeBacktrack.dig");

    let y1 = tt.get_result_by_name("1Y").unwrap();
    check_remaining(y1, &["1A", "1B"]);
    check_table(
        &digital_analysis::BoolTable::ByteArray(y1.expanded_inner().unwrap().to_vec()),
        &[
            ThreeStateValue::Zero,
            ThreeStateValue::One,
            ThreeStateValue::One,
            ThreeStateValue::Zero,
        ],
    );

    let y2 = tt.get_result_by_name("2Y").unwrap();
    check_remaining(y2, &["2A", "2B"]);
    check_table(
        &digital_analysis::BoolTable::ByteArray(y2.expanded_inner().unwrap().to_vec()),
        &[
            ThreeStateValue::One,
            ThreeStateValue::Zero,
            ThreeStateValue::Zero,
            ThreeStateValue::One,
        ],
    );

    let y3 = tt.get_result_by_name("3Y").unwrap();
    check_remaining(y3, &["3A", "3B"]);
    check_table(
        &digital_analysis::BoolTable::ByteArray(y3.expanded_inner().unwrap().to_vec()),
        &[
            ThreeStateValue::Zero,
            ThreeStateValue::One,
            ThreeStateValue::One,
            ThreeStateValue::One,
        ],
    );

    let y4 = tt.get_result_by_name("4Y").unwrap();
    check_remaining(y4, &["4A", "4B", "4C"]);
    check_table(
        &digital_analysis::BoolTable::ByteArray(y4.expanded_inner().unwrap().to_vec()),
        &[
            ThreeStateValue::Zero,
            ThreeStateValue::Zero,
            ThreeStateValue::Zero,
            ThreeStateValue::Zero,
            ThreeStateValue::Zero,
            ThreeStateValue::Zero,
            ThreeStateValue::Zero,
            ThreeStateValue::One,
        ],
    );
}

#[test]
fn analyzer_unlabeled_dff_uses_output_name() {
    let mut clock_attrs = Attrs::new();
    clock_attrs.insert("Label", AttrValue::text("C"));
    let clock = DigElement {
        element_name: "Clock".to_string(),
        attributes: clock_attrs,
        pos: (0, 0),
    };
    let mut dff_attrs = Attrs::new();
    dff_attrs.insert("Default", AttrValue::text("1"));
    let dff = DigElement {
        element_name: "D_FF".to_string(),
        attributes: dff_attrs,
        pos: (200, 0),
    };
    let mut in_attrs = Attrs::new();
    in_attrs.insert("Label", AttrValue::text("D"));
    let in_el = DigElement {
        element_name: "In".to_string(),
        attributes: in_attrs,
        pos: (0, 100),
    };
    let mut y_attrs = Attrs::new();
    y_attrs.insert("Label", AttrValue::text("Y"));
    let y_el = DigElement {
        element_name: "Out".to_string(),
        attributes: y_attrs,
        pos: (400, 0),
    };
    let mut nq_attrs = Attrs::new();
    nq_attrs.insert("Label", AttrValue::text("NQ"));
    let nq_el = DigElement {
        element_name: "Out".to_string(),
        attributes: nq_attrs,
        pos: (400, 100),
    };
    let clock_pin = element_pins(&clock).unwrap()[0].pos;
    let dff_pins = element_pins(&dff).unwrap();
    let pin = |name: &str| dff_pins.iter().find(|p| p.name == name).unwrap().pos;
    let in_pin = element_pins(&in_el).unwrap()[0].pos;
    let y_pin = element_pins(&y_el).unwrap()[0].pos;
    let nq_pin = element_pins(&nq_el).unwrap()[0].pos;
    let circuit = CircuitData {
        version: "1".to_string(),
        attributes: Attrs::new(),
        elements: vec![clock, dff, in_el, y_el, nq_el],
        wires: vec![
            DigWire {
                p1: clock_pin,
                p2: pin("C"),
            },
            DigWire {
                p1: in_pin,
                p2: pin("D"),
            },
            DigWire {
                p1: pin("Q"),
                p2: y_pin,
            },
            DigWire {
                p1: pin("~Q"),
                p2: nq_pin,
            },
        ],
        origin: None,
    };
    let mut analyser = ModelAnalyser::new(&circuit, &Library::empty()).unwrap();
    let input_names: Vec<&str> = analyser.inputs().iter().map(|s| s.name.as_str()).collect();
    assert_eq!(vec!["D", "Y^n"], input_names);
    let output_names: Vec<&str> = analyser.outputs().iter().map(|s| s.name.as_str()).collect();
    assert_eq!(vec!["Y^{n+1}", "Y", "NQ"], output_names);
    assert_eq!(
        1,
        analyser
            .model_analyser_info()
            .get_sequential_init_value("Y^n")
    );
    let tt = analyser.analyse().unwrap();
    assert_eq!(vec!["D", "Y^n"], tt.get_var_names());
    check_table(
        tt.get_result_by_name("Y^{n+1}").unwrap(),
        &[
            ThreeStateValue::Zero,
            ThreeStateValue::Zero,
            ThreeStateValue::One,
            ThreeStateValue::One,
        ],
    );
    check_table(
        tt.get_result_by_name("Y").unwrap(),
        &[
            ThreeStateValue::Zero,
            ThreeStateValue::One,
            ThreeStateValue::Zero,
            ThreeStateValue::One,
        ],
    );
    check_table(
        tt.get_result_by_name("NQ").unwrap(),
        &[
            ThreeStateValue::One,
            ThreeStateValue::Zero,
            ThreeStateValue::One,
            ThreeStateValue::Zero,
        ],
    );
}

#[test]
fn analyzer_multibit_dff_inverted_d() {
    let mut clock_attrs = Attrs::new();
    clock_attrs.insert("Label", AttrValue::text("C"));
    let clock = DigElement {
        element_name: "Clock".to_string(),
        attributes: clock_attrs,
        pos: (0, 0),
    };
    let mut dff_attrs = Attrs::new();
    dff_attrs.insert("Label", AttrValue::text("Q"));
    dff_attrs.insert("Bits", AttrValue::text("2"));
    dff_attrs.insert(
        "inverterConfig",
        AttrValue::Tagged {
            tag: "inverterConfig".to_string(),
            attrs: Vec::new(),
            children: vec![AttrValue::text("D")],
            text: String::new(),
        },
    );
    let dff = DigElement {
        element_name: "D_FF".to_string(),
        attributes: dff_attrs,
        pos: (200, 0),
    };
    let mut in_attrs = Attrs::new();
    in_attrs.insert("Label", AttrValue::text("D"));
    in_attrs.insert("Bits", AttrValue::text("2"));
    let in_el = DigElement {
        element_name: "In".to_string(),
        attributes: in_attrs,
        pos: (0, 100),
    };
    let mut y_attrs = Attrs::new();
    y_attrs.insert("Label", AttrValue::text("Y"));
    y_attrs.insert("Bits", AttrValue::text("2"));
    let y_el = DigElement {
        element_name: "Out".to_string(),
        attributes: y_attrs,
        pos: (400, 0),
    };
    let mut nq_attrs = Attrs::new();
    nq_attrs.insert("Label", AttrValue::text("NQ"));
    nq_attrs.insert("Bits", AttrValue::text("2"));
    let nq_el = DigElement {
        element_name: "Out".to_string(),
        attributes: nq_attrs,
        pos: (400, 100),
    };
    let clock_pin = element_pins(&clock).unwrap()[0].pos;
    let dff_pins = element_pins(&dff).unwrap();
    let pin = |name: &str| dff_pins.iter().find(|p| p.name == name).unwrap().pos;
    let in_pin = element_pins(&in_el).unwrap()[0].pos;
    let y_pin = element_pins(&y_el).unwrap()[0].pos;
    let nq_pin = element_pins(&nq_el).unwrap()[0].pos;
    let circuit = CircuitData {
        version: "1".to_string(),
        attributes: Attrs::new(),
        elements: vec![clock, dff, in_el, y_el, nq_el],
        wires: vec![
            DigWire {
                p1: clock_pin,
                p2: pin("C"),
            },
            DigWire {
                p1: in_pin,
                p2: pin("D"),
            },
            DigWire {
                p1: pin("Q"),
                p2: y_pin,
            },
            DigWire {
                p1: pin("~Q"),
                p2: nq_pin,
            },
        ],
        origin: None,
    };
    let mut analyser = ModelAnalyser::new(&circuit, &Library::empty()).unwrap();
    let input_names: Vec<&str> = analyser.inputs().iter().map(|s| s.name.as_str()).collect();
    assert_eq!(vec!["D_1", "D_0", "Q_1^n", "Q_0^n"], input_names);
    let tt = analyser.analyse().unwrap();
    assert_eq!(vec!["D_1", "D_0", "Q_1^n", "Q_0^n"], tt.get_var_names());
    // Next state is the inverted D input.
    let q1 = tt.get_result_by_name("Q_1^{n+1}").unwrap();
    let q0 = tt.get_result_by_name("Q_0^{n+1}").unwrap();
    for i in 0..16usize {
        let d1 = (i >> 3) & 1;
        let d0 = (i >> 2) & 1;
        assert_eq!((1 - d1) as u8, q1.get(i).as_int(), "Q_1 row {i}");
        assert_eq!((1 - d0) as u8, q0.get(i).as_int(), "Q_0 row {i}");
    }
}

#[test]
fn analyzer_dff_d_net_also_output() {
    let mut clock_attrs = Attrs::new();
    clock_attrs.insert("Label", AttrValue::text("C"));
    let clock = DigElement {
        element_name: "Clock".to_string(),
        attributes: clock_attrs,
        pos: (0, 0),
    };
    let mut dff_attrs = Attrs::new();
    dff_attrs.insert("Label", AttrValue::text("Q"));
    let dff = DigElement {
        element_name: "D_FF".to_string(),
        attributes: dff_attrs,
        pos: (200, 0),
    };
    let mut in_attrs = Attrs::new();
    in_attrs.insert("Label", AttrValue::text("D"));
    let in_el = DigElement {
        element_name: "In".to_string(),
        attributes: in_attrs,
        pos: (0, 100),
    };
    let mut y_attrs = Attrs::new();
    y_attrs.insert("Label", AttrValue::text("Y"));
    let y_el = DigElement {
        element_name: "Out".to_string(),
        attributes: y_attrs,
        pos: (400, 0),
    };
    let mut next_attrs = Attrs::new();
    next_attrs.insert("Label", AttrValue::text("NEXT"));
    let next_el = DigElement {
        element_name: "Out".to_string(),
        attributes: next_attrs,
        pos: (400, 100),
    };
    let clock_pin = element_pins(&clock).unwrap()[0].pos;
    let dff_pins = element_pins(&dff).unwrap();
    let pin = |name: &str| dff_pins.iter().find(|p| p.name == name).unwrap().pos;
    let in_pin = element_pins(&in_el).unwrap()[0].pos;
    let y_pin = element_pins(&y_el).unwrap()[0].pos;
    let next_pin = element_pins(&next_el).unwrap()[0].pos;
    let circuit = CircuitData {
        version: "1".to_string(),
        attributes: Attrs::new(),
        elements: vec![clock, dff, in_el, y_el, next_el],
        wires: vec![
            DigWire {
                p1: clock_pin,
                p2: pin("C"),
            },
            DigWire {
                p1: in_pin,
                p2: pin("D"),
            },
            DigWire {
                p1: pin("D"),
                p2: next_pin,
            },
            DigWire {
                p1: pin("Q"),
                p2: y_pin,
            },
        ],
        origin: None,
    };
    let mut analyser = ModelAnalyser::new(&circuit, &Library::empty()).unwrap();
    let output_names: Vec<&str> = analyser.outputs().iter().map(|s| s.name.as_str()).collect();
    assert_eq!(vec!["Q^{n+1}", "Y", "NEXT"], output_names);
    let tt = analyser.analyse().unwrap();
    check_table(
        tt.get_result_by_name("Q^{n+1}").unwrap(),
        &[
            ThreeStateValue::Zero,
            ThreeStateValue::Zero,
            ThreeStateValue::One,
            ThreeStateValue::One,
        ],
    );
    check_table(
        tt.get_result_by_name("NEXT").unwrap(),
        &[
            ThreeStateValue::Zero,
            ThreeStateValue::Zero,
            ThreeStateValue::One,
            ThreeStateValue::One,
        ],
    );
}
