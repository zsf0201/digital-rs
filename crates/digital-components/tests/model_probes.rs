//! Integration tests for `ModelProbes` returned by
//! `create_model_with_library_and_probes`. All circuits are inline `.dig`
//! XML; the subcircuit test uses a temporary library directory.

use digital_components::pins::{custom_element_pins, element_pins, subcircuit_ports};
use digital_components::{
    ModelProbes, create_model_with_library, create_model_with_library_and_probes,
};
use digital_core::model::{Model, SignalId};
use digital_formats::{CircuitData, DigFile, Library};

fn parse(src: &str) -> CircuitData {
    DigFile::parse(src, None).unwrap().circuit()
}

fn input_id(model: &Model, name: &str) -> SignalId {
    model
        .inputs
        .iter()
        .find(|r| r.name == name)
        .unwrap_or_else(|| panic!("input {name} missing"))
        .id
}

fn output_id(model: &Model, name: &str) -> SignalId {
    model
        .outputs
        .iter()
        .find(|r| r.name == name)
        .unwrap_or_else(|| panic!("output {name} missing"))
        .id
}

fn assert_rows_match_builtin_pins(data: &CircuitData, probes: &ModelProbes) {
    assert_eq!(probes.element_pins.len(), data.elements.len());
    for (i, el) in data.elements.iter().enumerate() {
        if digital_components::pins::is_ignored_element(&el.element_name) {
            assert!(
                probes.element_pins[i].is_empty()
                    || probes.element_pins[i].iter().all(Option::is_none),
                "ignored element {i} has probes"
            );
        } else if el.element_name.ends_with(".dig") {
            // Subcircuit pin order is checked against `custom_element_pins`
            // by the caller that has the child circuit and library.
        } else {
            let pins = element_pins(el).unwrap();
            assert_eq!(
                probes.element_pins[i].len(),
                pins.len(),
                "row {i} pin count mismatch"
            );
        }
    }
}

#[test]
fn combinational_probes_follow_pins_wires_and_model_values() {
    let src = r#"<circuit><version>1</version><attributes/>
<visualElements>
<visualElement><elementName>In</elementName><elementAttributes><entry><string>Label</string><string>A</string></entry></elementAttributes><pos x="0" y="0"/></visualElement>
<visualElement><elementName>In</elementName><elementAttributes><entry><string>Label</string><string>B</string></entry></elementAttributes><pos x="0" y="40"/></visualElement>
<visualElement><elementName>And</elementName><elementAttributes/><pos x="100" y="0"/></visualElement>
<visualElement><elementName>XOr</elementName><elementAttributes/><pos x="100" y="80"/></visualElement>
<visualElement><elementName>Out</elementName><elementAttributes><entry><string>Label</string><string>Y</string></entry></elementAttributes><pos x="240" y="20"/></visualElement>
<visualElement><elementName>Out</elementName><elementAttributes><entry><string>Label</string><string>Z</string></entry></elementAttributes><pos x="240" y="100"/></visualElement>
</visualElements>
<wires>
<wire><p1 x="0" y="0"/><p2 x="100" y="0"/></wire>
<wire><p1 x="0" y="40"/><p2 x="100" y="40"/></wire>
<wire><p1 x="0" y="0"/><p2 x="100" y="80"/></wire>
<wire><p1 x="0" y="40"/><p2 x="100" y="120"/></wire>
<wire><p1 x="160" y="20"/><p2 x="240" y="20"/></wire>
<wire><p1 x="160" y="100"/><p2 x="240" y="100"/></wire>
</wires></circuit>"#;
    let data = parse(src);
    assert_eq!(data.elements.len(), 6);
    assert_eq!(data.wires.len(), 6);
    let (mut model, probes) =
        create_model_with_library_and_probes(&data, &Library::empty()).unwrap();

    assert_rows_match_builtin_pins(&data, &probes);
    assert_eq!(probes.wires.len(), data.wires.len());

    let a_pin = probes.element_pins[0][0].expect("In A pin");
    let b_pin = probes.element_pins[1][0].expect("In B pin");
    assert_eq!(a_pin, input_id(&model, "A"));
    assert_eq!(b_pin, input_id(&model, "B"));

    // And pins: In_1, In_2, out. XOr pins: In_1, In_2, out.
    assert_eq!(probes.element_pins[2][0], Some(a_pin));
    assert_eq!(probes.element_pins[2][1], Some(b_pin));
    let and_out = probes.element_pins[2][2].expect("And out pin");
    assert_eq!(probes.element_pins[3][0], Some(a_pin));
    assert_eq!(probes.element_pins[3][1], Some(b_pin));
    let xor_out = probes.element_pins[3][2].expect("XOr out pin");

    // Output pins / test outputs point at the resolved net signals.
    let y_id = output_id(&model, "Y");
    let z_id = output_id(&model, "Z");
    assert_eq!(probes.element_pins[4][0], Some(y_id));
    assert_eq!(probes.element_pins[5][0], Some(z_id));
    assert_eq!(y_id, and_out);
    assert_eq!(z_id, xor_out);

    // Wires map to the nets at their endpoints.
    let expected_wires = [
        Some(a_pin),
        Some(b_pin),
        Some(a_pin),
        Some(b_pin),
        Some(and_out),
        Some(xor_out),
    ];
    assert_eq!(probes.wires, expected_wires);
    for sig in probes.wires.iter().flatten() {
        assert!(!model.signals[*sig].name.is_empty());
    }

    // Signal IDs behave like the model's own signals during simulation.
    model.drive(input_id(&model, "A"), 1, 0).unwrap();
    model.drive(input_id(&model, "B"), 1, 0).unwrap();
    model.init_noise(false);
    assert_eq!(model.read_value(and_out).value(), 1);
    assert_eq!(model.read_value(xor_out).value(), 0);
    assert_eq!(model.read_value(y_id).value(), 1);
    assert_eq!(model.read_value(z_id).value(), 0);
    let and_sig = &model.signals[and_out];
    assert_eq!((and_sig.value, and_sig.high_z), (1, 0));

    model.drive(input_id(&model, "A"), 0, 0).unwrap();
    model.drive(input_id(&model, "B"), 1, 0).unwrap();
    model.do_step();
    assert_eq!(model.read_value(and_out).value(), 0);
    assert_eq!(model.read_value(xor_out).value(), 1);
    assert_eq!(model.read_value(y_id).value(), 0);
    assert_eq!(model.read_value(z_id).value(), 1);
    assert_eq!(model.signals[probes.wires[4].unwrap()].value, 0);
    assert_eq!(model.signals[probes.wires[5].unwrap()].value, 1);
}

#[test]
fn subcircuit_instance_pins_map_to_internal_nets() {
    let dir = std::env::temp_dir().join(format!("digital_rs_probes_sub_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let child_src = r#"<circuit><version>1</version><attributes/>
<visualElements>
<visualElement><elementName>In</elementName><elementAttributes><entry><string>Label</string><string>A</string></entry></elementAttributes><pos x="0" y="0"/></visualElement>
<visualElement><elementName>In</elementName><elementAttributes><entry><string>Label</string><string>B</string></entry></elementAttributes><pos x="0" y="40"/></visualElement>
<visualElement><elementName>And</elementName><elementAttributes/><pos x="100" y="20"/></visualElement>
<visualElement><elementName>Out</elementName><elementAttributes><entry><string>Label</string><string>Y</string></entry></elementAttributes><pos x="240" y="40"/></visualElement>
</visualElements>
<wires>
<wire><p1 x="0" y="0"/><p2 x="100" y="20"/></wire>
<wire><p1 x="0" y="40"/><p2 x="100" y="60"/></wire>
<wire><p1 x="160" y="40"/><p2 x="240" y="40"/></wire>
</wires></circuit>"#;
    let parent_src = r#"<circuit><version>1</version><attributes/>
<visualElements>
<visualElement><elementName>In</elementName><elementAttributes><entry><string>Label</string><string>X</string></entry></elementAttributes><pos x="0" y="100"/></visualElement>
<visualElement><elementName>In</elementName><elementAttributes><entry><string>Label</string><string>Z</string></entry></elementAttributes><pos x="0" y="140"/></visualElement>
<visualElement><elementName>child.dig</elementName><elementAttributes/><pos x="100" y="100"/></visualElement>
<visualElement><elementName>Out</elementName><elementAttributes><entry><string>Label</string><string>Q</string></entry></elementAttributes><pos x="240" y="120"/></visualElement>
</visualElements>
<wires>
<wire><p1 x="0" y="100"/><p2 x="100" y="100"/></wire>
<wire><p1 x="0" y="140"/><p2 x="100" y="140"/></wire>
<wire><p1 x="160" y="120"/><p2 x="240" y="120"/></wire>
</wires></circuit>"#;
    std::fs::write(dir.join("child.dig"), child_src).unwrap();
    std::fs::write(dir.join("parent.dig"), parent_src).unwrap();
    let library = Library::scan(&dir);
    let child = parse(child_src);
    let data = parse(parent_src);
    let (mut model, probes) = create_model_with_library_and_probes(&data, &library).unwrap();

    assert_eq!(probes.element_pins.len(), 4);
    assert_eq!(probes.wires.len(), 3);
    assert_rows_match_builtin_pins(&data, &probes);

    let ports = subcircuit_ports(&child).unwrap();
    let expected_pins = custom_element_pins(&data.elements[2], &child, &ports).unwrap();
    let names: Vec<&str> = expected_pins.iter().map(|p| p.name.as_str()).collect();
    assert_eq!(names, vec!["A", "B", "Y"]);
    assert_eq!(expected_pins[0].pos, (100, 100));
    assert_eq!(expected_pins[1].pos, (100, 140));
    assert_eq!(expected_pins[2].pos, (160, 120));

    let child_row = &probes.element_pins[2];
    assert_eq!(child_row.len(), expected_pins.len());
    let x_pin = probes.element_pins[0][0].expect("In X pin");
    let z_pin = probes.element_pins[1][0].expect("In Z pin");
    let q_pin = probes.element_pins[3][0].expect("Out Q pin");
    // Parent pins connect to the nets of the child ports.
    assert_eq!(child_row, &vec![Some(x_pin), Some(z_pin), Some(q_pin)]);
    assert_eq!(probes.wires, vec![Some(x_pin), Some(z_pin), Some(q_pin)]);
    // The child output net is the same signal read by the parent output.
    let q_id = output_id(&model, "Q");
    assert_eq!(q_pin, q_id);

    model.drive(x_pin, 1, 0).unwrap();
    model.drive(z_pin, 1, 0).unwrap();
    model.init_noise(false);
    assert_eq!(model.read_value(q_id).value(), 1);
    assert_eq!(model.read_value(child_row[2].unwrap()).value(), 1);
    model.drive(z_pin, 0, 0).unwrap();
    model.do_step();
    assert_eq!(model.read_value(q_id).value(), 0);
    assert_eq!(model.read_value(child_row[2].unwrap()).value(), 0);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn ignored_elements_keep_row_alignment() {
    let src = r#"<circuit><version>1</version><attributes/>
<visualElements>
<visualElement><elementName>In</elementName><elementAttributes><entry><string>Label</string><string>A</string></entry></elementAttributes><pos x="0" y="0"/></visualElement>
<visualElement><elementName>Rectangle</elementName><elementAttributes/><pos x="0" y="100"/></visualElement>
<visualElement><elementName>Text</elementName><elementAttributes/><pos x="0" y="200"/></visualElement>
<visualElement><elementName>Testcase</elementName><elementAttributes/><pos x="0" y="300"/></visualElement>
<visualElement><elementName>Data</elementName><elementAttributes/><pos x="0" y="400"/></visualElement>
<visualElement><elementName>Const</elementName><elementAttributes><entry><string>Value</string><long>1</long></entry></elementAttributes><pos x="40" y="40"/></visualElement>
<visualElement><elementName>And</elementName><elementAttributes/><pos x="100" y="0"/></visualElement>
<visualElement><elementName>Out</elementName><elementAttributes><entry><string>Label</string><string>Y</string></entry></elementAttributes><pos x="240" y="20"/></visualElement>
<visualElement><elementName>GenericCode</elementName><elementAttributes/><pos x="0" y="500"/></visualElement>
<visualElement><elementName>ScopeTrigger</elementName><elementAttributes/><pos x="0" y="600"/></visualElement>
</visualElements>
<wires>
<wire><p1 x="0" y="0"/><p2 x="100" y="0"/></wire>
<wire><p1 x="40" y="40"/><p2 x="100" y="40"/></wire>
<wire><p1 x="160" y="20"/><p2 x="240" y="20"/></wire>
</wires></circuit>"#;
    let data = parse(src);
    assert_eq!(data.elements.len(), 10);
    let (mut model, probes) =
        create_model_with_library_and_probes(&data, &Library::empty()).unwrap();

    assert_eq!(probes.element_pins.len(), data.elements.len());
    assert_eq!(probes.wires.len(), data.wires.len());
    for i in [1usize, 2, 3, 4, 8, 9] {
        assert!(
            probes.element_pins[i].is_empty() || probes.element_pins[i].iter().all(Option::is_none),
            "ignored element index {i} must have no probes"
        );
    }
    assert_rows_match_builtin_pins(&data, &probes);

    let a_pin = probes.element_pins[0][0].expect("In A pin");
    let const_out = probes.element_pins[5][0].expect("Const out pin");
    let and_row = &probes.element_pins[6];
    assert_eq!(and_row.len(), 3);
    assert_eq!(and_row[0], Some(a_pin));
    assert_eq!(and_row[1], Some(const_out));
    let and_out = and_row[2].expect("And out pin");
    let y_pin = probes.element_pins[7][0].expect("Out Y pin");
    assert_eq!(y_pin, and_out);
    assert_eq!(
        probes.wires,
        vec![Some(a_pin), Some(const_out), Some(and_out)]
    );

    model.drive(a_pin, 1, 0).unwrap();
    model.init_noise(false);
    assert_eq!(model.read_value(and_out).value(), 1);
    assert_eq!(model.read_value(output_id(&model, "Y")).value(), 1);
    model.drive(a_pin, 0, 0).unwrap();
    model.do_step();
    assert_eq!(model.read_value(and_out).value(), 0);
    assert_eq!(model.read_value(output_id(&model, "Y")).value(), 0);
}

#[test]
fn switch_network_probes_are_stable_and_do_not_panic() {
    let src = r#"<circuit><version>1</version><attributes/>
<visualElements>
<visualElement><elementName>In</elementName><elementAttributes><entry><string>Label</string><string>A</string></entry></elementAttributes><pos x="0" y="100"/></visualElement>
<visualElement><elementName>In</elementName><elementAttributes><entry><string>Label</string><string>G</string></entry></elementAttributes><pos x="0" y="140"/></visualElement>
<visualElement><elementName>NFET</elementName><elementAttributes/><pos x="100" y="100"/></visualElement>
<visualElement><elementName>Out</elementName><elementAttributes><entry><string>Label</string><string>Y</string></entry></elementAttributes><pos x="200" y="140"/></visualElement>
</visualElements>
<wires>
<wire><p1 x="0" y="100"/><p2 x="120" y="100"/></wire>
<wire><p1 x="0" y="140"/><p2 x="100" y="140"/></wire>
<wire><p1 x="120" y="140"/><p2 x="200" y="140"/></wire>
</wires></circuit>"#;
    let data = parse(src);
    let (mut model, probes) =
        create_model_with_library_and_probes(&data, &Library::empty()).unwrap();
    assert_rows_match_builtin_pins(&data, &probes);

    // NFET pins are G (input), D (both), S (both); every pin resolves to a
    // switch-net signal instead of panicking or producing an index error.
    let a_row = &probes.element_pins[0];
    let g_row = &probes.element_pins[1];
    let nfet_row = &probes.element_pins[2];
    let y_row = &probes.element_pins[3];
    assert_eq!(nfet_row.len(), 3);
    let g_sig = nfet_row[0].expect("NFET gate net");
    let d_sig = nfet_row[1].expect("NFET drain net");
    let s_sig = nfet_row[2].expect("NFET source net");
    assert_eq!(a_row[0], Some(d_sig));
    assert_eq!(g_row[0], Some(g_sig));
    assert_eq!(y_row[0], Some(s_sig));
    assert_eq!(probes.wires, vec![Some(d_sig), Some(g_sig), Some(s_sig)]);

    let a_id = input_id(&model, "A");
    let g_id = input_id(&model, "G");
    let y_id = output_id(&model, "Y");
    assert_eq!(s_sig, y_id);
    assert_eq!(d_sig, probes.wires[0].unwrap());
    assert_eq!(g_sig, probes.wires[1].unwrap());

    model.drive(a_id, 1, 0).unwrap();
    model.drive(g_id, 1, 0).unwrap();
    model.init_noise(false);
    assert_eq!(model.read_value(y_id).value(), 1);
    assert_eq!(model.signals[s_sig].high_z, 0);
    assert_eq!(model.signals[d_sig].value, 1);

    model.drive(g_id, 0, 0).unwrap();
    model.do_step();
    assert_eq!(model.signals[s_sig].high_z, 1);
    assert_eq!(model.signals[d_sig].value, 1);
    assert_eq!(model.signals[d_sig].high_z, 0);

    model.drive(g_id, 1, 0).unwrap();
    model.do_step();
    assert_eq!(model.read_value(y_id).value(), 1);
    assert_eq!(model.signals[s_sig].high_z, 0);
}

#[test]
fn tunnel_led_clock_and_bidirectional_in_probes() {
    let src = r#"<circuit><version>1</version><attributes/>
<visualElements>
<visualElement><elementName>In</elementName><elementAttributes><entry><string>Label</string><string>A</string></entry></elementAttributes><pos x="0" y="0"/></visualElement>
<visualElement><elementName>Tunnel</elementName><elementAttributes><entry><string>NetName</string><string>sig</string></entry></elementAttributes><pos x="40" y="0"/></visualElement>
<visualElement><elementName>Tunnel</elementName><elementAttributes><entry><string>NetName</string><string>sig</string></entry></elementAttributes><pos x="100" y="100"/></visualElement>
<visualElement><elementName>Out</elementName><elementAttributes><entry><string>Label</string><string>Y</string></entry></elementAttributes><pos x="160" y="100"/></visualElement>
<visualElement><elementName>LED</elementName><elementAttributes><entry><string>Label</string><string>L</string></entry></elementAttributes><pos x="0" y="40"/></visualElement>
<visualElement><elementName>Clock</elementName><elementAttributes><entry><string>Label</string><string>CLK</string></entry></elementAttributes><pos x="300" y="0"/></visualElement>
<visualElement><elementName>Out</elementName><elementAttributes><entry><string>Label</string><string>CKO</string></entry></elementAttributes><pos x="400" y="0"/></visualElement>
<visualElement><elementName>In</elementName><elementAttributes><entry><string>Label</string><string>HZ</string></entry><entry><string>isHighZ</string><boolean>true</boolean></entry></elementAttributes><pos x="0" y="300"/></visualElement>
<visualElement><elementName>Out</elementName><elementAttributes><entry><string>Label</string><string>HZO</string></entry></elementAttributes><pos x="100" y="300"/></visualElement>
</visualElements>
<wires>
<wire><p1 x="0" y="0"/><p2 x="40" y="0"/></wire>
<wire><p1 x="100" y="100"/><p2 x="160" y="100"/></wire>
<wire><p1 x="0" y="0"/><p2 x="0" y="40"/></wire>
<wire><p1 x="300" y="0"/><p2 x="400" y="0"/></wire>
<wire><p1 x="0" y="300"/><p2 x="100" y="300"/></wire>
</wires></circuit>"#;
    let data = parse(src);
    let (mut model, probes) =
        create_model_with_library_and_probes(&data, &Library::empty()).unwrap();
    assert_rows_match_builtin_pins(&data, &probes);
    assert_eq!(probes.wires.len(), 5);

    let a_pin = probes.element_pins[0][0].expect("In A pin");
    let t1_pin = probes.element_pins[1][0].expect("Tunnel 1 pin");
    let t2_pin = probes.element_pins[2][0].expect("Tunnel 2 pin");
    let y_pin = probes.element_pins[3][0].expect("Out Y pin");
    let led_pin = probes.element_pins[4][0].expect("LED pin");
    assert_eq!(a_pin, input_id(&model, "A"));
    for pin in [t1_pin, t2_pin, y_pin, led_pin] {
        assert_eq!(pin, a_pin);
    }
    assert_eq!(
        probes.wires,
        vec![
            Some(a_pin),
            Some(a_pin),
            Some(a_pin),
            Some(model.clocks[0].id),
            Some(probes.element_pins[7][0].unwrap()),
        ]
    );

    let clock_pin = probes.element_pins[5][0].expect("Clock pin");
    let cko_pin = probes.element_pins[6][0].expect("Out CKO pin");
    assert_eq!(clock_pin, model.clocks[0].id);
    assert_eq!(cko_pin, model.clocks[0].id);

    let hz_pin = probes.element_pins[7][0].expect("In HZ pin");
    let hzo_pin = probes.element_pins[8][0].expect("Out HZO pin");
    assert_eq!(hz_pin, hzo_pin);
    assert_eq!(probes.wires[4], Some(hz_pin));

    model.drive(a_pin, 1, 0).unwrap();
    model.init_noise(false);
    assert_eq!(model.read_value(y_pin).value(), 1);
    assert_eq!(model.read_value(led_pin).value(), 1);
    assert_eq!(
        model.read_value(output_id(&model, "L")).value(),
        model.read_value(led_pin).value()
    );
}

#[test]
fn errors_match_create_model_with_library_for_unknown_elements() {
    let src = r#"<circuit><version>1</version><attributes/>
<visualElements>
<visualElement><elementName>UnknownElement</elementName><elementAttributes/><pos x="0" y="0"/></visualElement>
</visualElements>
<wires/></circuit>"#;
    let data = parse(src);
    let old_err = match create_model_with_library(&data, &Library::empty()) {
        Ok(_) => panic!("expected unsupported element error"),
        Err(e) => e,
    };
    let new_err = match create_model_with_library_and_probes(&data, &Library::empty()) {
        Ok(_) => panic!("expected unsupported element error"),
        Err(e) => e,
    };
    assert_eq!(new_err.message, old_err.message);
    assert!(new_err.message.contains("UnknownElement"));
}
