//! Integration tests for peripheral elements built from `.dig` circuits via
//! `create_model` (the builder path used by the CLI and app).

use digital_components::create_model;
use digital_components::peripherals::{
    PeripheralHandle, PeripheralInput, PeripheralKind, collect_peripherals,
};
use digital_components::pins::{ElemPin, PinDir, element_pins};
use digital_core::attrs::{AttrValue, Attrs};
use digital_core::model::{Model, SignalId};
use digital_formats::{DigElement, DigFile};

struct Placed {
    name: String,
    entries: Vec<(&'static str, &'static str, String)>,
    pos: (i64, i64),
    pins: Vec<ElemPin>,
}

#[derive(Default)]
struct C {
    elems: Vec<Placed>,
    wires: Vec<((i64, i64), (i64, i64))>,
}

impl C {
    fn add(
        &mut self,
        name: &str,
        pos: (i64, i64),
        entries: Vec<(&'static str, &'static str, &str)>,
    ) -> usize {
        let mut attrs = Attrs::new();
        for (k, _, v) in &entries {
            attrs.insert(*k, AttrValue::text(*v));
        }
        let el = DigElement {
            element_name: name.to_string(),
            attributes: attrs,
            pos,
        };
        let pins = element_pins(&el).unwrap();
        self.elems.push(Placed {
            name: name.to_string(),
            entries: entries
                .into_iter()
                .map(|(k, t, v)| (k, t, v.to_string()))
                .collect(),
            pos,
            pins,
        });
        self.elems.len() - 1
    }

    fn p(&self, idx: usize, pin: &str) -> (i64, i64) {
        self.elems[idx]
            .pins
            .iter()
            .find(|p| p.name == pin)
            .unwrap_or_else(|| panic!("pin {pin} missing on {}", self.elems[idx].name))
            .pos
    }

    fn w(&mut self, a: (i64, i64), b: (i64, i64)) {
        self.wires.push((a, b));
    }

    fn in_at(&mut self, label: &str, target: (i64, i64), bits: Option<&str>) -> usize {
        let pos = (target.0 - 60, target.1);
        let mut e = vec![("Label", "string", label)];
        if let Some(b) = bits {
            e.push(("Bits", "int", b));
        }
        let i = self.add("In", pos, e);
        self.w(pos, target);
        i
    }

    fn out_at(&mut self, label: &str, target: (i64, i64), bits: Option<&str>) -> usize {
        let pos = (target.0 + 60, target.1);
        let mut e = vec![("Label", "string", label)];
        if let Some(b) = bits {
            e.push(("Bits", "int", b));
        }
        let i = self.add("Out", pos, e);
        self.w(target, pos);
        i
    }

    fn xml(&self) -> String {
        let mut s = String::from("<circuit><version>1</version><visualElements>");
        for el in &self.elems {
            s.push_str("<visualElement><elementName>");
            s.push_str(&el.name);
            s.push_str("</elementName><elementAttributes>");
            for (k, tag, v) in &el.entries {
                s.push_str(&format!(
                    "<entry><string>{k}</string><{tag}>{v}</{tag}></entry>"
                ));
            }
            s.push_str(&format!(
                "</elementAttributes><pos x=\"{}\" y=\"{}\"/></visualElement>",
                el.pos.0, el.pos.1
            ));
        }
        s.push_str("</visualElements><wires>");
        for ((x1, y1), (x2, y2)) in &self.wires {
            s.push_str(&format!(
                "<wire><p1 x=\"{x1}\" y=\"{y1}\"/><p2 x=\"{x2}\" y=\"{y2}\"/></wire>"
            ));
        }
        s.push_str("</wires></circuit>");
        s
    }

    fn model(&self) -> Model {
        let file = DigFile::parse(&self.xml(), None).unwrap();
        create_model(&file.circuit()).unwrap()
    }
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

fn drive(model: &mut Model, id: SignalId, value: u64) {
    model.drive(id, value, 0).unwrap();
}

fn drive_hz(model: &mut Model, id: SignalId, value: u64, high_z: u64) {
    model.drive(id, value, high_z).unwrap();
}

#[test]
fn stepper_motor_unipolar_steps_and_limit_switch_through_builder() {
    let mut c = C::default();
    let m = c.add(
        "StepperMotorUnipolar",
        (200, 200),
        vec![("invertOutput", "boolean", "false")],
    );
    for pin in ["P0", "P1", "P2", "P3", "com"] {
        c.in_at(pin, c.p(m, pin), None);
    }
    c.out_at("S0", c.p(m, "S0"), None);
    c.out_at("S1", c.p(m, "S1"), None);

    let mut model = c.model();
    model.init_noise(false);
    let p = [
        input_id(&model, "P0"),
        input_id(&model, "P1"),
        input_id(&model, "P2"),
        input_id(&model, "P3"),
    ];
    let s0 = output_id(&model, "S0");
    let s1 = output_id(&model, "S1");

    // Position 0: the home limit switch S0 is active.
    assert_eq!(model.signals[s0].value, 1);
    assert_eq!(model.signals[s1].value, 0);

    // Wave sequence 1 -> 2 -> 4 -> 8 -> 1 advances by two steps per
    // transition after the initial state.
    let mut cur = 0usize;
    drive(&mut model, p[cur], 1);
    model.do_step();
    assert_eq!(model.signals[s0].value, 1);
    assert_eq!(model.signals[s1].value, 0);

    for _ in 0..18 {
        let next = (cur + 1) % 4;
        drive(&mut model, p[cur], 0);
        drive(&mut model, p[next], 1);
        model.do_step();
        cur = next;
    }
    // 18 transitions * 2 steps = position 36, the middle limit switch S1.
    assert_eq!(model.signals[s0].value, 0);
    assert_eq!(model.signals[s1].value, 1);

    // One more transition moves past the middle switch.
    let next = (cur + 1) % 4;
    drive(&mut model, p[cur], 0);
    drive(&mut model, p[next], 1);
    model.do_step();
    assert_eq!(model.signals[s1].value, 0);
    assert!(model.error().is_none());
}

#[test]
fn stepper_motor_unipolar_defaults_to_inverted_outputs() {
    let mut c = C::default();
    let m = c.add("StepperMotorUnipolar", (200, 200), vec![]);
    for pin in ["P0", "P1", "P2", "P3", "com"] {
        c.in_at(pin, c.p(m, pin), None);
    }
    c.out_at("S0", c.p(m, "S0"), None);
    c.out_at("S1", c.p(m, "S1"), None);

    let mut model = c.model();
    model.init_noise(false);
    let p0 = input_id(&model, "P0");
    let p1 = input_id(&model, "P1");
    let s0 = output_id(&model, "S0");
    let s1 = output_id(&model, "S1");

    // Java `Keys.INVERT_OUTPUT` defaults to true: S0/S1 are inverted.
    assert_eq!(model.signals[s0].value, 0);
    assert_eq!(model.signals[s1].value, 1);

    drive(&mut model, p0, 1);
    model.do_step();
    assert_eq!(model.signals[s0].value, 0);

    drive(&mut model, p0, 0);
    drive(&mut model, p1, 1);
    model.do_step();
    // Position 2: non-inverted S0 is low, so inverted S0 is high.
    assert_eq!(model.signals[s0].value, 1);
    assert_eq!(model.signals[s1].value, 1);
    assert!(model.error().is_none());
}

#[test]
fn stepper_motor_bipolar_steps_with_default_invert_output() {
    let mut c = C::default();
    let m = c.add("StepperMotorBipolar", (200, 200), vec![]);
    for pin in ["A+", "A-", "B+", "B-"] {
        c.in_at(pin, c.p(m, pin), None);
    }
    c.out_at("S0", c.p(m, "S0"), None);
    c.out_at("S1", c.p(m, "S1"), None);

    let mut model = c.model();
    model.init_noise(false);
    let ap = input_id(&model, "A+");
    let am = input_id(&model, "A-");
    let bp = input_id(&model, "B+");
    let s0 = output_id(&model, "S0");
    let s1 = output_id(&model, "S1");

    assert_eq!(model.signals[s0].value, 0);
    assert_eq!(model.signals[s1].value, 1);

    drive(&mut model, ap, 1);
    model.do_step();
    assert_eq!(model.signals[s0].value, 0);

    drive(&mut model, bp, 1);
    model.do_step();
    assert_eq!(model.signals[s0].value, 0);

    drive(&mut model, ap, 0);
    drive(&mut model, am, 1);
    model.do_step();
    // Position 3: non-inverted S0 is low, so inverted S0 is high.
    assert_eq!(model.signals[s0].value, 1);
    assert_eq!(model.signals[s1].value, 1);
    assert!(model.error().is_none());
}

#[test]
fn rot_encoder_outputs_initial_gray_code_through_builder() {
    let mut c = C::default();
    let r = c.add("RotEncoder", (200, 200), vec![]);
    c.out_at("A", c.p(r, "A"), None);
    c.out_at("B", c.p(r, "B"), None);

    let mut model = c.model();
    model.init_noise(false);
    let a = output_id(&model, "A");
    let b = output_id(&model, "B");
    assert_eq!(model.signals[a].value, 0);
    assert_eq!(model.signals[b].value, 0);
    assert_eq!(model.signals[a].high_z, 0);
    assert_eq!(model.signals[b].high_z, 0);
    assert!(model.error().is_none());
}

#[test]
fn keyboard_outputs_data_and_avail_through_builder() {
    let mut c = C::default();
    let k = c.add("Keyboard", (200, 200), vec![]);
    c.in_at("C", c.p(k, "C"), None);
    c.in_at("en", c.p(k, "en"), None);
    c.out_at("D", c.p(k, "D"), Some("16"));
    c.out_at("av", c.p(k, "av"), None);

    let mut model = c.model();
    model.init_noise(false);
    let clk = input_id(&model, "C");
    let en = input_id(&model, "en");
    let d = output_id(&model, "D");
    let av = output_id(&model, "av");

    // Disabled: D is high-Z, no key available.
    assert_ne!(model.signals[d].high_z, 0);
    assert_eq!(model.signals[av].value, 0);

    drive(&mut model, en, 1);
    model.do_step();
    assert_eq!(model.signals[d].high_z, 0);
    assert_eq!(model.signals[d].value, 0);
    assert_eq!(model.signals[av].value, 0);

    drive(&mut model, clk, 1);
    model.do_step();
    assert_eq!(model.signals[d].value, 0);
    assert_eq!(model.signals[av].value, 0);
    assert!(model.error().is_none());
}

#[test]
fn graphic_card_write_and_read_through_builder() {
    let mut c = C::default();
    let g = c.add(
        "GraphicCard",
        (200, 200),
        vec![
            ("graphicWidth", "int", "2"),
            ("graphicHeight", "int", "2"),
            ("Bits", "int", "8"),
        ],
    );
    c.in_at("A", c.p(g, "A"), Some("3"));
    c.in_at("str", c.p(g, "str"), None);
    c.in_at("C", c.p(g, "C"), None);
    c.in_at("ld", c.p(g, "ld"), None);
    c.in_at("B", c.p(g, "B"), None);
    // D is bidirectional: place the In/Out elements clear of the card's
    // left-hand pins so their wires do not overlap the other inputs.
    let d_pin = c.p(g, "D");
    let din_pos = (d_pin.0 - 100, d_pin.1);
    c.add(
        "In",
        din_pos,
        vec![("Label", "string", "D"), ("Bits", "int", "8")],
    );
    c.w(din_pos, d_pin);
    let q_pos = (d_pin.0 + 100, d_pin.1);
    c.add(
        "Out",
        q_pos,
        vec![("Label", "string", "Q"), ("Bits", "int", "8")],
    );
    c.w(d_pin, q_pos);

    let mut model = c.model();
    model.init_noise(false);
    let addr = input_id(&model, "A");
    let str_in = input_id(&model, "str");
    let clk = input_id(&model, "C");
    let ld = input_id(&model, "ld");
    let bank = input_id(&model, "B");
    let din = input_id(&model, "D");
    let q = output_id(&model, "Q");

    // With the external data input high-Z and no read enable, D is high-Z.
    drive_hz(&mut model, din, 0, 0xFF);
    model.do_step();
    assert_ne!(model.signals[q].high_z, 0);

    // Write 0x2a to address 1 on a rising clock edge.
    drive(&mut model, addr, 1);
    drive(&mut model, bank, 0);
    drive(&mut model, din, 0x2a);
    drive(&mut model, str_in, 1);
    drive(&mut model, clk, 0);
    model.do_step();
    drive(&mut model, clk, 1);
    model.do_step();
    drive(&mut model, clk, 0);
    drive(&mut model, str_in, 0);
    drive_hz(&mut model, din, 0, 0xFF);
    model.do_step();

    // Read it back with ld high.
    drive(&mut model, ld, 1);
    model.do_step();
    assert_eq!(model.signals[q].high_z, 0);
    assert_eq!(model.signals[q].value, 0x2a);

    drive(&mut model, ld, 0);
    model.do_step();
    assert_ne!(model.signals[q].high_z, 0);
    assert!(model.error().is_none());
}

#[test]
fn graphic_card_ram_interface_uses_label() {
    let mut c = C::default();
    let g = c.add(
        "GraphicCard",
        (200, 200),
        vec![
            ("Label", "string", "G"),
            ("graphicWidth", "int", "2"),
            ("graphicHeight", "int", "2"),
            ("Bits", "int", "8"),
        ],
    );
    c.in_at("A", c.p(g, "A"), Some("3"));
    c.in_at("str", c.p(g, "str"), None);
    c.in_at("C", c.p(g, "C"), None);
    c.in_at("ld", c.p(g, "ld"), None);
    c.in_at("B", c.p(g, "B"), None);
    c.out_at("Q", c.p(g, "D"), Some("8"));

    let mut model = c.model();
    model.init_noise(false);
    let nodes = model.ram_nodes("G");
    assert_eq!(nodes.len(), 1);
    model.set_ram_word(nodes[0], 1, 0x2a);
    let addr = input_id(&model, "A");
    let ld = input_id(&model, "ld");
    let q = output_id(&model, "Q");
    drive(&mut model, addr, 1);
    drive(&mut model, ld, 1);
    model.do_step();
    assert_eq!(model.signals[q].high_z, 0);
    assert_eq!(model.signals[q].value, 0x2a);
    assert!(model.error().is_none());
}

#[test]
fn terminal_builds_and_runs_through_builder() {
    let mut c = C::default();
    let t = c.add(
        "Terminal",
        (200, 200),
        vec![("termWidth", "int", "10"), ("termHeight", "int", "5")],
    );
    c.in_at("D", c.p(t, "D"), Some("8"));
    c.in_at("C", c.p(t, "C"), None);
    c.in_at("en", c.p(t, "en"), None);

    let mut model = c.model();
    model.init_noise(false);
    assert!(model.stats_entries.iter().any(|e| e.name == "Terminal"));
    let data = input_id(&model, "D");
    let clk = input_id(&model, "C");
    let en = input_id(&model, "en");

    drive(&mut model, en, 1);
    drive(&mut model, data, u64::from(b'H'));
    drive(&mut model, clk, 0);
    model.do_step();
    drive(&mut model, clk, 1);
    model.do_step();
    drive(&mut model, clk, 0);
    model.do_step();
    assert!(model.error().is_none());
}

#[test]
fn led_matrix_vga_midi_and_telnet_build_through_builder() {
    // LedMatrix.
    let mut c = C::default();
    let m = c.add(
        "LedMatrix",
        (200, 200),
        vec![("rowDataBits", "int", "8"), ("colAddrBits", "int", "3")],
    );
    c.in_at("r-data", c.p(m, "r-data"), Some("8"));
    c.in_at("c-addr", c.p(m, "c-addr"), Some("3"));
    let mut model = c.model();
    model.init_noise(false);
    assert!(model.stats_entries.iter().any(|e| e.name == "LedMatrix"));
    let row = input_id(&model, "r-data");
    let col = input_id(&model, "c-addr");
    drive(&mut model, row, 0b1010_0101);
    drive(&mut model, col, 2);
    model.do_step();
    assert!(model.error().is_none());

    // VGA.
    let mut c = C::default();
    let v = c.add("VGA", (200, 200), vec![]);
    for pin in ["R", "G", "B"] {
        c.in_at(pin, c.p(v, pin), Some("3"));
    }
    for pin in ["H", "V", "C"] {
        c.in_at(pin, c.p(v, pin), None);
    }
    let mut model = c.model();
    model.init_noise(false);
    assert!(model.stats_entries.iter().any(|e| e.name == "VGA"));
    let clk = input_id(&model, "C");
    drive(&mut model, clk, 1);
    model.do_step();
    drive(&mut model, clk, 0);
    model.do_step();
    assert!(model.error().is_none());

    // MIDI.
    let mut c = C::default();
    let m = c.add("MIDI", (200, 200), vec![]);
    c.in_at("N", c.p(m, "N"), Some("7"));
    c.in_at("V", c.p(m, "V"), Some("7"));
    c.in_at("OnOff", c.p(m, "OnOff"), None);
    c.in_at("en", c.p(m, "en"), None);
    c.in_at("C", c.p(m, "C"), None);
    let mut model = c.model();
    model.init_noise(false);
    assert!(model.stats_entries.iter().any(|e| e.name == "MIDI"));
    let n = input_id(&model, "N");
    let vol = input_id(&model, "V");
    let on_off = input_id(&model, "OnOff");
    let en = input_id(&model, "en");
    let clk = input_id(&model, "C");
    drive(&mut model, n, 60);
    drive(&mut model, vol, 100);
    drive(&mut model, on_off, 1);
    drive(&mut model, en, 1);
    drive(&mut model, clk, 1);
    model.do_step();
    assert!(model.error().is_none());

    // Telnet.
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    drop(listener);
    let port_s = port.to_string();
    let mut c = C::default();
    let t = c.add("Telnet", (200, 200), vec![("port", "int", port_s.as_str())]);
    c.in_at("in", c.p(t, "in"), Some("8"));
    c.in_at("C", c.p(t, "C"), None);
    c.in_at("wr", c.p(t, "wr"), None);
    c.in_at("rd", c.p(t, "rd"), None);
    c.out_at("out", c.p(t, "out"), Some("8"));
    c.out_at("av", c.p(t, "av"), None);
    let mut model = c.model();
    model.init_noise(false);
    assert!(model.stats_entries.iter().any(|e| e.name == "Telnet"));
    let clk = input_id(&model, "C");
    drive(&mut model, clk, 1);
    model.do_step();
    assert!(model.error().is_none());
}

#[test]
fn rot_encoder_has_no_inputs_and_drives_outputs_through_builder() {
    let mut c = C::default();
    let r = c.add("RotEncoder", (200, 200), vec![("Label", "string", "enc")]);
    let pins = element_pins(&DigElement {
        element_name: "RotEncoder".into(),
        attributes: Attrs::new(),
        pos: (200, 200),
    })
    .unwrap();
    assert_eq!(pins.len(), 2);
    assert!(pins.iter().all(|p| p.dir == PinDir::Output));
    assert_eq!(pins[0].name, "A");
    assert_eq!(pins[1].name, "B");
    c.out_at("A", c.p(r, "A"), None);
    c.out_at("B", c.p(r, "B"), None);

    let (mut model, instances) = collect_peripherals(|| c.model());
    model.init_noise(false);
    let a = output_id(&model, "A");
    let b = output_id(&model, "B");
    assert_eq!((model.signals[a].value, model.signals[b].value), (0, 0));
    assert_eq!(instances.len(), 1);
    assert_eq!(instances[0].kind, PeripheralKind::RotEncoder);
    assert_eq!(instances[0].label, "enc");
    assert!(matches!(
        instances[0].handle,
        PeripheralHandle::RotEncoder(_)
    ));

    // Java's shape sets the output values directly; `drive_model` mirrors it.
    assert!(instances[0].apply_input(&PeripheralInput::RotEncoder {
        label: "enc".into(),
        delta: 1,
    }));
    assert!(instances[0].drive_model(&mut model).unwrap());
    model.do_step();
    assert_eq!((model.signals[a].value, model.signals[b].value), (0, 1));

    assert!(instances[0].apply_input(&PeripheralInput::RotEncoder {
        label: "enc".into(),
        delta: 1,
    }));
    assert!(instances[0].drive_model(&mut model).unwrap());
    model.do_step();
    assert_eq!((model.signals[a].value, model.signals[b].value), (1, 1));
    assert!(model.error().is_none());
}
