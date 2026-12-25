//! Self-contained regression tests for the M1 slice-5 element batch and the
//! `dig/test` runner behaviors (no external corpus paths required).
use digital_components::create_model;
use digital_components::pins::{ElemPin, PinDir, element_pins};
use digital_core::attrs::{AttrValue, Attrs};
use digital_core::testing_executor::{TestResult, run_test};
use digital_core::testing_parser::parse_test;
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

    fn gnd_at(&mut self, target: (i64, i64)) -> usize {
        let pos = (target.0 - 60, target.1);
        let g = self.add("Ground", pos, vec![]);
        self.w(pos, target);
        g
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

    fn model(&self) -> digital_core::model::Model {
        let file = DigFile::parse(&self.xml(), None).unwrap();
        create_model(&file.circuit()).unwrap()
    }

    fn run(&self, data: &str) -> TestResult {
        let model = self.model();
        let parsed = parse_test(data).unwrap();
        run_test("t", &parsed, model, false, Some(1)).unwrap()
    }

    fn assert_pass(&self, data: &str) {
        let tr = self.run(data);
        assert!(
            tr.all_passed(),
            "expected pass, got table:/n{}",
            tr.value_table()
        );
    }
}

#[test]
fn relay_coil_and_relay_dt_changeover() {
    let mut c = C::default();
    let r = c.add("Relay", (200, 200), vec![]);
    c.in_at("K", c.p(r, "in1"), None);
    c.gnd_at(c.p(r, "in2"));
    c.in_at("D", c.p(r, "A1"), None);
    c.out_at("Y", c.p(r, "B1"), None);
    // closed = in1 ^ in2 (coil input is 1-bit In; use 0/1 values).
    c.assert_pass("K D Y\n0 1 z\n1 1 1\n1 0 0\n0 0 z\n");

    let mut c = C::default();
    let r = c.add("RelayDT", (200, 200), vec![]);
    c.in_at("S", c.p(r, "in1"), None);
    c.gnd_at(c.p(r, "in2"));
    c.in_at("D", c.p(r, "A1"), None);
    c.out_at("B", c.p(r, "B1"), None);
    c.out_at("C", c.p(r, "C1"), None);
    c.assert_pass("S D B C\n1 1 1 z\n1 0 0 z\n0 1 z 1\n0 0 z 0\n");
}

#[test]
fn switch_acts_as_input_registers_test_input() {
    let mut c = C::default();
    let s = c.add(
        "Switch",
        (200, 200),
        vec![
            ("switchActsAsInput", "boolean", "true"),
            ("Label", "string", "K"),
        ],
    );
    let both: Vec<_> = c.elems[s]
        .pins
        .iter()
        .filter(|p| p.dir == PinDir::Both)
        .map(|p| p.pos)
        .collect();
    assert_eq!(both.len(), 2);
    c.in_at("D", both[0], None);
    c.out_at("Y", both[1], None);
    c.assert_pass("K D Y\n0 1 z\n1 1 1\n1 0 0\n");
}

#[test]
fn jk_ff_as_async_set_wins_over_clr() {
    let mut c = C::default();
    let f = c.add("JK_FF_AS", (200, 200), vec![]);
    c.in_at("S", c.p(f, "Set"), None);
    c.in_at("R", c.p(f, "Clr"), None);
    for pin in ["J", "C", "K"] {
        let pp = c.p(f, pin);
        c.gnd_at(pp);
    }
    c.out_at("Q", c.p(f, "Q"), None);
    c.assert_pass("S R Q\n1 1 1\n0 1 0\n0 0 0\n1 0 1\n");
}

#[test]
fn rs_ff_clocked_set_reset_hold() {
    let mut c = C::default();
    let f = c.add("RS_FF", (200, 200), vec![]);
    c.in_at("S", c.p(f, "S"), None);
    c.in_at("C", c.p(f, "C"), None);
    c.in_at("R", c.p(f, "R"), None);
    c.out_at("Q", c.p(f, "Q"), None);
    c.out_at("NQ", c.p(f, "~Q"), None);
    c.assert_pass(
        "S C R Q NQ\n\
         1 0 0 0 1\n\
         1 1 0 1 0\n\
         0 1 0 1 0\n\
         0 0 0 1 0\n\
         0 1 1 0 1\n\
         0 1 0 0 1\n\
         1 0 0 0 1\n\
         1 1 0 1 0\n",
    );

    let mut c = C::default();
    let f = c.add("RS_FF", (200, 200), vec![("Default", "int", "1")]);
    c.in_at("S", c.p(f, "S"), None);
    c.in_at("C", c.p(f, "C"), None);
    c.in_at("R", c.p(f, "R"), None);
    c.out_at("Q", c.p(f, "Q"), None);
    c.out_at("NQ", c.p(f, "~Q"), None);
    c.assert_pass("S C R Q NQ\n0 0 0 1 0\n0 1 1 0 1\n");
}

#[test]
fn rs_ff_as_level_sensitive_set_reset_both() {
    let mut c = C::default();
    let f = c.add("RS_FF_AS", (200, 200), vec![]);
    c.in_at("S", c.p(f, "S"), None);
    c.in_at("R", c.p(f, "R"), None);
    c.out_at("Q", c.p(f, "Q"), None);
    c.out_at("NQ", c.p(f, "~Q"), None);
    c.assert_pass(
        "S R Q NQ\n\
         0 0 0 1\n\
         1 0 1 0\n\
         0 0 1 0\n\
         0 1 0 1\n\
         1 1 0 0\n",
    );
}

#[test]
fn bit_count_and_seven_seg_displays() {
    let mut c = C::default();
    let b = c.add("BitCount", (200, 200), vec![("Bits", "int", "4")]);
    c.in_at("X", c.p(b, "in"), Some("4"));
    c.out_at("Y", c.p(b, "out"), Some("3"));
    c.assert_pass("X Y\n0 0\n1 1\n3 2\n7 3\n15 4\n");

    let mut c = C::default();
    let s = c.add("Seven-Seg", (400, 400), vec![("Label", "string", "SEG")]);
    let a = c.p(s, "a");
    c.add("In", (a.0, a.1 - 60), vec![("Label", "string", "A")]);
    c.w((a.0, a.1 - 60), a);
    for pin in ["b", "c", "d"] {
        let p = c.p(s, pin);
        c.add("Ground", (p.0, p.1 - 60), vec![]);
        c.w((p.0, p.1 - 60), p);
    }
    for pin in ["e", "f", "g", "dp"] {
        let p = c.p(s, pin);
        c.add("Ground", (p.0, p.1 + 60), vec![]);
        c.w((p.0, p.1 + 60), p);
    }
    c.assert_pass("A SEG\n0 0\n1 1\n");

    let mut c = C::default();
    let s = c.add(
        "Seven-Seg-Hex",
        (400, 400),
        vec![("Label", "string", "HEX")],
    );
    let d = c.p(s, "d");
    c.add(
        "In",
        (d.0, d.1 + 60),
        vec![("Label", "string", "D"), ("Bits", "int", "4")],
    );
    c.w((d.0, d.1 + 60), d);
    let dp = c.p(s, "dp");
    c.add("Ground", (dp.0, dp.1 + 60), vec![]);
    c.w((dp.0, dp.1 + 60), dp);
    c.assert_pass("D HEX\n0 0\n5 5\n15 15\n");
}

#[test]
fn bit_selector_and_priority_encoder() {
    let mut c = C::default();
    let b = c.add(
        "BitSelector",
        (200, 200),
        vec![("Selector Bits", "int", "2")],
    );
    c.in_at("X", c.p(b, "in"), Some("4"));
    c.in_at("S", c.p(b, "sel"), Some("2"));
    c.out_at("Y", c.p(b, "out"), None);
    c.assert_pass("X S Y\n5 0 1\n5 1 0\n5 2 1\n5 3 0\n10 1 1\n10 3 1\n");

    let mut c = C::default();
    let pe = c.add(
        "PriorityEncoder",
        (200, 200),
        vec![("Selector Bits", "int", "2")],
    );
    for i in 0..4 {
        c.in_at(&format!("A{i}"), c.p(pe, &format!("in{i}")), None);
    }
    c.out_at("N", c.p(pe, "num"), Some("2"));
    c.out_at("Any", c.p(pe, "any"), None);
    c.assert_pass(
        "A0 A1 A2 A3 N Any\n0 0 0 0 0 0\n1 0 0 0 0 1\n1 1 0 0 1 1\n0 1 1 0 2 1\n1 1 1 1 3 1\n",
    );
}

#[test]
fn lookup_table_comb_and_data_field() {
    let mut c = C::default();
    let lut = c.add(
        "LookUpTable",
        (200, 200),
        vec![
            ("Inputs", "int", "2"),
            ("Bits", "int", "1"),
            ("Data", "data", "0,1,1,0"),
        ],
    );
    c.in_at("A", c.p(lut, "0"), None);
    c.in_at("B", c.p(lut, "1"), None);
    c.out_at("Y", c.p(lut, "out"), None);
    c.assert_pass("A B Y\n0 0 0\n0 1 1\n1 0 1\n1 1 0\n");
}

#[test]
fn counter_preset_modulo_and_max_value() {
    let mut c = C::default();
    let cp = c.add(
        "CounterPreset",
        (200, 200),
        vec![("maxValue", "int", "2"), ("Bits", "int", "2")],
    );
    let en = c.add("VDD", (c.p(cp, "en").0 - 40, c.p(cp, "en").1), vec![]);
    c.w(c.p(en, "out"), c.p(cp, "en"));
    c.gnd_at(c.p(cp, "dir"));
    c.gnd_at(c.p(cp, "clr"));
    c.in_at("L", c.p(cp, "ld"), None);
    c.in_at("D", c.p(cp, "in"), Some("2"));
    c.in_at("CK", c.p(cp, "C"), None);
    c.out_at("Q", c.p(cp, "out"), Some("2"));
    c.out_at("O", c.p(cp, "ovf"), None);
    // Rising edges count 0->1->2 (ovf=1) ->0 (ovf=0). Load D=1 via ld.
    c.assert_pass(
        "L D CK Q O\n0 0 0 0 0\n0 0 1 1 0\n0 0 0 1 0\n0 0 1 2 1\n0 0 0 2 1\n0 0 1 0 0\n1 1 0 0 0\n1 1 1 1 0\n",
    );
}

#[test]
fn ram_async_and_block_ram_dual_port_timing() {
    let mut c = C::default();
    let r = c.add(
        "RAMAsync",
        (200, 200),
        vec![("AddrBits", "int", "2"), ("Bits", "int", "8")],
    );
    c.in_at("A", c.p(r, "A"), Some("2"));
    c.in_at("D", c.p(r, "D"), Some("8"));
    c.in_at("W", c.p(r, "we"), None);
    c.out_at("Q", c.p(r, "Q"), Some("8"));
    // RAMAsync writes then reads in the same readInputs pass.
    c.assert_pass("A D W Q\n1 0x5a 1 0x5a\n1 0x00 0 0x5a\n2 0x33 1 0x33\n1 0x00 0 0x5a\n");

    let mut c = C::default();
    let r = c.add(
        "BlockRAMDualPort",
        (200, 200),
        vec![("AddrBits", "int", "2"), ("Bits", "int", "8")],
    );
    c.in_at("A", c.p(r, "A"), Some("2"));
    c.in_at("Din", c.p(r, "Din"), Some("8"));
    c.in_at("S", c.p(r, "str"), None);
    c.in_at("CK", c.p(r, "C"), None);
    c.out_at("Q", c.p(r, "D"), Some("8"));
    // BlockRAMDualPort reads before writing on rising edge, holds otherwise.
    c.assert_pass("A Din S CK Q\n1 0x5a 1 0 0\n1 0x5a 1 1 0\n1 0x00 0 0 0\n1 0x00 0 1 0x5a\n");
}

#[test]
fn ram_dual_access_and_register_file() {
    let mut c = C::default();
    let r = c.add(
        "RAMDualAccess",
        (200, 200),
        vec![("AddrBits", "int", "2"), ("Bits", "int", "8")],
    );
    c.in_at("S", c.p(r, "str"), None);
    c.in_at("CK", c.p(r, "C"), None);
    c.in_at("L", c.p(r, "ld"), None);
    c.in_at("A1", c.p(r, "1A"), Some("2"));
    c.in_at("D1", c.p(r, "1Din"), Some("8"));
    c.in_at("A2", c.p(r, "2A"), Some("2"));
    c.out_at("Z", c.p(r, "1D"), Some("8"));
    c.out_at("O", c.p(r, "2D"), Some("8"));
    // 1D is Z while ld=0; write at addr 1 on rising CK; then ld=1 reads latched addr1.
    c.assert_pass(
        "S CK L A1 D1 A2 Z O\n1 0 0 1 0x44 0 z 0\n1 1 0 1 0x44 1 z 0x44\n0 0 1 1 0 1 0x44 0x44\n",
    );

    let mut c = C::default();
    let rf = c.add(
        "RegisterFile",
        (200, 200),
        vec![("AddrBits", "int", "2"), ("Bits", "int", "8")],
    );
    c.in_at("Din", c.p(rf, "Din"), Some("8"));
    c.in_at("W", c.p(rf, "we"), None);
    c.in_at("Rw", c.p(rf, "Rw"), Some("2"));
    c.in_at("CK", c.p(rf, "C"), None);
    c.in_at("Ra", c.p(rf, "Ra"), Some("2"));
    c.in_at("Rb", c.p(rf, "Rb"), Some("2"));
    c.out_at("Da", c.p(rf, "Da"), Some("8"));
    c.out_at("Db", c.p(rf, "Db"), Some("8"));
    c.assert_pass(
        "Din W Rw CK Ra Rb Da Db\n0x11 1 2 0 2 0 0 0\n0x11 1 2 1 2 0 0x11 0\n0x22 1 1 0 1 2 0 0x11\n0x22 1 1 1 1 2 0x22 0x11\n",
    );
}

#[test]
fn prng_matches_java_random_sequence() {
    let mut c = C::default();
    let p = c.add("PRNG", (200, 200), vec![("Bits", "int", "8")]);
    c.in_at("S", c.p(p, "S"), Some("8"));
    c.in_at("SE", c.p(p, "se"), None);
    c.in_at("NE", c.p(p, "ne"), None);
    c.in_at("CK", c.p(p, "C"), None);
    c.out_at("R", c.p(p, "R"), Some("8"));
    // java.util.Random(1).nextLong() & 0xff -> 0xd8 (216), 0x92 (146).
    c.assert_pass("S SE NE CK R\n1 1 1 0 216\n1 1 1 1 216\n1 0 1 0 216\n1 0 1 1 146\n");
}

#[test]
fn pin_control_and_probe_value() {
    let mut c = C::default();
    let pc = c.add("PinControl", (200, 200), vec![]);
    c.in_at("W", c.p(pc, "wr"), None);
    c.in_at("E", c.p(pc, "oe"), None);
    // pin net connected to an Out so we can observe what is driven on the bus.
    c.out_at("P", c.p(pc, "pin"), None);
    c.out_at("R", c.p(pc, "rd"), None);
    c.assert_pass("W E P R\n1 1 1 1\n0 1 0 0\n");

    let mut c = C::default();
    let n = c.add("Not", (200, 200), vec![]);
    c.in_at("A", c.p(n, "in"), None);
    c.out_at("Y", c.p(n, "out"), None);
    let pr = c.add(
        "Probe",
        (c.p(n, "in").0 + 20, c.p(n, "in").1 + 40),
        vec![("Label", "string", "P")],
    );
    // Wire probe input onto the In A -> Not input net midpoint.
    c.w(c.p(pr, "in"), c.p(n, "in"));
    c.assert_pass("A P Y\n0 0 1\n1 1 0\n");
}

#[test]
fn in_high_z_registers_bidirectional_reader_for_out_suffix() {
    let mut c = C::default();
    let i = c.add(
        "In",
        (100, 100),
        vec![("Label", "string", "D"), ("isHighZ", "boolean", "true")],
    );
    let out_pos = c.p(i, "out");
    c.out_at("Y", out_pos, None);
    c.assert_pass("D D_out Y\n0 0 0\n1 1 1\n");
}

#[test]
fn not_connected_drives_high_z() {
    let mut c = C::default();
    let nc = c.add("NotConnected", (200, 200), vec![]);
    c.out_at("Y", c.p(nc, "out"), None);
    let ia = c.in_at("A", (400, 400), None);
    c.out_at("B", (400, 400), None);
    c.w(c.p(ia, "out"), (400, 400));
    c.assert_pass("A B Y\n0 0 z\n1 1 z\n");
}

#[test]
fn monoflop_needs_one_clock_and_times_out() {
    let mut c = C::default();
    let m = c.add("Monoflop", (200, 200), vec![("timerDelay", "int", "2")]);
    c.in_at("S", c.p(m, "C"), None);
    c.gnd_at(c.p(m, "R"));
    c.out_at("Q", c.p(m, "Q"), None);
    let f = DigFile::parse(&c.xml(), None).unwrap();
    let err = create_model(&f.circuit())
        .err()
        .expect("monoflop must require one clock");
    assert_eq!(
        err.message,
        "If a monoflop is used, there must be exactly one clock component!"
    );

    let mut c = C::default();
    let m = c.add("Monoflop", (200, 200), vec![("timerDelay", "int", "2")]);
    c.in_at("S", c.p(m, "C"), None);
    c.gnd_at(c.p(m, "R"));
    let ck = c.add("Clock", (400, 400), vec![("Label", "string", "G")]);
    let _ = ck;
    c.out_at("Q", c.p(m, "Q"), None);
    let mut model = c.model();
    model.init_noise(false);
    let s = model.inputs.iter().find(|i| i.name == "S").unwrap().id;
    let g = model.clocks[0].id;
    let q = model
        .test_outputs
        .iter()
        .find(|o| o.name == "Q")
        .unwrap()
        .id;
    model.drive(s, 1, 0).unwrap();
    model.do_step();
    assert_eq!(model.read_value(q).value(), 1);
    // First global clock rising edge decrements 2 -> 1 (still high).
    model.drive(g, 1, 0).unwrap();
    model.do_step();
    assert_eq!(model.read_value(q).value(), 1);
    model.drive(g, 0, 0).unwrap();
    model.do_step();
    // Second global clock rising edge decrements 1 -> 0 (output drops).
    model.drive(g, 1, 0).unwrap();
    model.do_step();
    assert_eq!(model.read_value(q).value(), 0);
}

#[test]
fn rom_file_locator_recovers_basename_beside_circuit() {
    let dir = std::env::temp_dir().join(format!("digital_rs_rom_loc_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("rom_A.hex"), "v2.0 raw\n11 22\n").unwrap();
    let dig_path = dir.join("main.dig");

    let rom_attrs: Vec<(&str, &str, &str)> = vec![
        ("Label", "string", "R"),
        ("AddrBits", "int", "1"),
        ("Bits", "int", "8"),
    ];
    let mut attrs = Attrs::new();
    for (k, _, v) in &rom_attrs {
        attrs.insert(*k, AttrValue::text(*v));
    }
    let rom_pins = element_pins(&DigElement {
        element_name: "ROM".into(),
        attributes: attrs,
        pos: (100, 100),
    })
    .unwrap();
    let rpos = |n: &str| rom_pins.iter().find(|p| p.name == n).unwrap().pos;
    let (pa, psel, pd) = (rpos("A"), rpos("sel"), rpos("D"));
    let xml = format!(
        r#"<circuit><version>1</version><attributes>
<entry><string>romContent</string><romList><roms><entry><string>R</string><romFile><romFile>/home/sula/x/rom_A.hex</romFile><bigEndian>false</bigEndian></romFile></entry></roms></romList></entry>
</attributes><visualElements>
<visualElement><elementName>In</elementName><elementAttributes><entry><string>Label</string><string>A</string></entry></elementAttributes><pos x="{}" y="{}"/></visualElement>
<visualElement><elementName>In</elementName><elementAttributes><entry><string>Label</string><string>sel</string></entry></elementAttributes><pos x="{}" y="{}"/></visualElement>
<visualElement><elementName>ROM</elementName><elementAttributes><entry><string>Label</string><string>R</string></entry><entry><string>AddrBits</string><int>1</int></entry><entry><string>Bits</string><int>8</int></entry></elementAttributes><pos x="100" y="100"/></visualElement>
<visualElement><elementName>Out</elementName><elementAttributes><entry><string>Label</string><string>Y</string></entry></elementAttributes><pos x="{}" y="{}"/></visualElement>
</visualElements><wires>
<wire><p1 x="{}" y="{}" /><p2 x="{}" y="{}"/></wire><wire><p1 x="{}" y="{}" /><p2 x="{}" y="{}"/></wire><wire><p1 x="{}" y="{}" /><p2 x="{}" y="{}"/></wire>
</wires></circuit>"#,
        pa.0 - 60,
        pa.1,
        psel.0 - 60,
        psel.1,
        pd.0 + 60,
        pd.1,
        pa.0 - 60,
        pa.1,
        pa.0,
        pa.1,
        psel.0 - 60,
        psel.1,
        psel.0,
        psel.1,
        pd.0,
        pd.1,
        pd.0 + 60,
        pd.1
    );
    std::fs::write(&dig_path, &xml).unwrap();
    let file = DigFile::parse(&xml, Some(&dig_path)).unwrap();
    let mut model = create_model(&file.circuit()).unwrap();
    let a = model.inputs.iter().find(|i| i.name == "A").unwrap().id;
    let sel = model.inputs.iter().find(|i| i.name == "sel").unwrap().id;
    model.drive(a, 1, 0).unwrap();
    model.drive(sel, 1, 0).unwrap();
    model.init_noise(false);
    assert_eq!(model.read_value(model.test_outputs[0].id).value(), 0x22);
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn div_unsigned_and_signed_remainder() {
    let mut c = C::default();
    let d = c.add("Div", (200, 200), vec![("Bits", "int", "4")]);
    c.in_at("A", c.p(d, "a"), Some("4"));
    c.in_at("B", c.p(d, "b"), Some("4"));
    c.out_at("Q", c.p(d, "q"), Some("4"));
    c.out_at("R", c.p(d, "r"), Some("4"));
    c.assert_pass("A B Q R\n7 2 3 1\n15 3 5 0\n7 0 7 0\n9 4 2 1\n");

    let mut c = C::default();
    let d = c.add(
        "Div",
        (200, 200),
        vec![
            ("Bits", "int", "4"),
            ("Signed", "boolean", "true"),
            ("remainderPositive", "boolean", "true"),
        ],
    );
    c.in_at("A", c.p(d, "a"), Some("4"));
    c.in_at("B", c.p(d, "b"), Some("4"));
    c.out_at("Q", c.p(d, "q"), Some("4"));
    c.out_at("R", c.p(d, "r"), Some("4"));
    // -7 / 2 = -4 rem 1 (positive remainder); -7 / -2 = 4 rem 1.
    c.assert_pass("A B Q R\n9 2 12 1\n9 14 4 1\n7 2 3 1\n");

    let mut c = C::default();
    let d = c.add(
        "Div",
        (200, 200),
        vec![
            ("Bits", "int", "4"),
            ("Signed", "boolean", "true"),
            ("remainderPositive", "boolean", "false"),
        ],
    );
    c.in_at("A", c.p(d, "a"), Some("4"));
    c.in_at("B", c.p(d, "b"), Some("4"));
    c.out_at("Q", c.p(d, "q"), Some("4"));
    c.out_at("R", c.p(d, "r"), Some("4"));
    // -7 / 2 = -3 rem -1 (two's complement 13 / 15).
    c.assert_pass("A B Q R\n9 2 13 15\n");
}

#[test]
fn barrel_shifter_modes_and_directions() {
    let mut c = C::default();
    let b = c.add("BarrelShifter", (200, 200), vec![("Bits", "int", "8")]);
    c.in_at("X", c.p(b, "in"), Some("8"));
    c.in_at("S", c.p(b, "shift"), Some("4"));
    c.out_at("Y", c.p(b, "out"), Some("8"));
    c.assert_pass("X S Y\n129 1 2\n129 2 4\n255 4 240\n129 8 0\n");

    let mut c = C::default();
    let b = c.add(
        "BarrelShifter",
        (200, 200),
        vec![("Bits", "int", "8"), ("direction", "string", "right")],
    );
    c.in_at("X", c.p(b, "in"), Some("8"));
    c.in_at("S", c.p(b, "shift"), Some("4"));
    c.out_at("Y", c.p(b, "out"), Some("8"));
    c.assert_pass("X S Y\n129 1 64\n129 2 32\n255 4 15\n");

    let mut c = C::default();
    let b = c.add(
        "BarrelShifter",
        (200, 200),
        vec![
            ("Bits", "int", "8"),
            ("barrelShifterMode", "string", "rotate"),
        ],
    );
    c.in_at("X", c.p(b, "in"), Some("8"));
    c.in_at("S", c.p(b, "shift"), Some("4"));
    c.out_at("Y", c.p(b, "out"), Some("8"));
    c.assert_pass("X S Y\n129 1 3\n129 2 6\n129 8 129\n");

    let mut c = C::default();
    let b = c.add(
        "BarrelShifter",
        (200, 200),
        vec![
            ("Bits", "int", "8"),
            ("direction", "string", "right"),
            ("barrelShifterMode", "string", "arithmetic"),
        ],
    );
    c.in_at("X", c.p(b, "in"), Some("8"));
    c.in_at("S", c.p(b, "shift"), Some("4"));
    c.out_at("Y", c.p(b, "out"), Some("8"));
    c.assert_pass("X S Y\n129 1 192\n129 2 224\n127 1 63\n");

    let mut c = C::default();
    let b = c.add(
        "BarrelShifter",
        (200, 200),
        vec![
            ("Bits", "int", "8"),
            ("direction", "string", "right"),
            ("barrelSigned", "boolean", "true"),
        ],
    );
    c.in_at("X", c.p(b, "in"), Some("8"));
    c.in_at("S", c.p(b, "shift"), Some("5"));
    c.out_at("Y", c.p(b, "out"), Some("8"));
    // shift = -1 (31 in 5 bits) with direction right -> shift left by 1.
    c.assert_pass("X S Y\n129 31 2\n");
}

#[test]
fn rom_dual_port_reads_and_high_z() {
    let mut c = C::default();
    let r = c.add(
        "ROMDualPort",
        (200, 200),
        vec![
            ("Bits", "int", "8"),
            ("AddrBits", "int", "2"),
            ("Data", "data", "1,2,3,4"),
        ],
    );
    c.in_at("A1", c.p(r, "A1"), Some("2"));
    c.in_at("S1", c.p(r, "s1"), None);
    c.in_at("A2", c.p(r, "A2"), Some("2"));
    c.in_at("S2", c.p(r, "s2"), None);
    c.out_at("D1", c.p(r, "D1"), Some("8"));
    c.out_at("D2", c.p(r, "D2"), Some("8"));
    c.assert_pass("A1 S1 A2 S2 D1 D2\n1 1 3 1 2 4\n0 0 2 1 z 3\n2 1 0 0 3 z\n");
}

#[test]
fn switch_dt_connects_a_to_c_when_open() {
    let mut c = C::default();
    let s = c.add("SwitchDT", (200, 200), vec![]);
    c.in_at("A", c.p(s, "A1"), None);
    c.out_at("B", c.p(s, "B1"), None);
    c.out_at("C", c.p(s, "C1"), None);
    c.assert_pass("A B C\n1 z 1\n0 z 0\n");
}

#[test]
fn button_dip_switch_and_leds() {
    let mut c = C::default();
    let b = c.add("Button", (200, 200), vec![]);
    c.out_at("Y", c.p(b, "out"), None);
    let i = c.add("In", (200, 300), vec![("Label", "string", "X")]);
    c.out_at("Z", c.p(i, "out"), None);
    c.assert_pass("X Y Z\n0 0 0\n1 0 1\n");

    let mut c = C::default();
    let b = c.add("Button", (200, 200), vec![("activeLow", "boolean", "true")]);
    c.out_at("Y", c.p(b, "out"), None);
    let i = c.add("In", (200, 300), vec![("Label", "string", "X")]);
    c.out_at("Z", c.p(i, "out"), None);
    c.assert_pass("X Y Z\n0 1 0\n1 1 1\n");

    let mut c = C::default();
    let d = c.add("DipSwitch", (200, 200), vec![]);
    c.out_at("Y", c.p(d, "out"), None);
    let i = c.add("In", (200, 300), vec![("Label", "string", "X")]);
    c.out_at("Z", c.p(i, "out"), None);
    c.assert_pass("X Y Z\n0 0 0\n1 0 1\n");

    let mut c = C::default();
    let d = c.add(
        "DipSwitch",
        (200, 200),
        vec![("dipDefault", "boolean", "true")],
    );
    c.out_at("Y", c.p(d, "out"), None);
    let i = c.add("In", (200, 300), vec![("Label", "string", "X")]);
    c.out_at("Z", c.p(i, "out"), None);
    c.assert_pass("X Y Z\n0 1 0\n1 1 1\n");

    let mut c = C::default();
    let l = c.add(
        "PolarityAwareLED",
        (200, 200),
        vec![("Label", "string", "LED")],
    );
    c.in_at("A", c.p(l, "A"), None);
    c.in_at("C", c.p(l, "C"), None);
    c.assert_pass("A C LED\n1 0 1\n0 1 0\n");

    let mut c = C::default();
    let l = c.add("ButtonLED", (200, 200), vec![("Label", "string", "BTN")]);
    c.in_at("L", c.p(l, "in"), None);
    c.out_at("Y", c.p(l, "out"), None);
    c.assert_pass("L Y\n0 0\n1 0\n");

    let mut c = C::default();
    let l = c.add(
        "ButtonLED",
        (200, 200),
        vec![("activeLow", "boolean", "true")],
    );
    c.in_at("L", c.p(l, "in"), None);
    c.out_at("Y", c.p(l, "out"), None);
    c.assert_pass("L Y\n0 1\n1 1\n");

    let mut c = C::default();
    let l = c.add("RGBLED", (200, 200), vec![("Bits", "int", "4")]);
    c.in_at("R", c.p(l, "R"), Some("4"));
    c.in_at("G", c.p(l, "G"), Some("4"));
    c.in_at("B", c.p(l, "B"), Some("4"));
    let _ = c.model();
}
