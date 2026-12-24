use digital_core::attrs::{AttrValue, Attrs};
use digital_formats::{DigFile, Library};
use digital_hdl::external::{
    ExternalSpec, PortDefinition, create_verilog, create_vhdl, ensure_consistency_verilog,
    ensure_consistency_vhdl, external_pins, format_values, parse_values,
};
use digital_hdl::model::{ClockIntegratorGeneric, Renaming};
use digital_hdl::template::{
    eval_verilog_template, eval_vhdl_template, format_verilog_generic, format_vhdl_generic,
};
use digital_hdl::toolchain::Configuration;
use digital_hdl::{
    export_verilog, export_vhdl, generate_verilog, generate_vhdl, write_verilog, write_vhdl,
};
use std::path::{Path, PathBuf};

fn data_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data")
}

fn load(name: &str) -> digital_formats::CircuitData {
    let p = data_dir().join(name);
    DigFile::read(&p).unwrap().circuit()
}

fn attrs(pairs: &[(&str, &str)]) -> Attrs {
    let mut a = Attrs::new();
    for (k, v) in pairs {
        a.insert(*k, AttrValue::text(*v));
    }
    a
}

#[test]
fn full_adder_vhdl_and_verilog() {
    let circuit = load("FullAdder.dig");
    let lib = Library::empty();
    let vhdl = export_vhdl(&circuit, &lib).unwrap();
    assert!(vhdl.contains("entity main is"), "{vhdl}");
    assert!(vhdl.contains("architecture Behavioral of main is"));
    assert!(vhdl.contains("A_i: in std_logic"));
    assert!(vhdl.contains("S_i: out std_logic"));
    assert!(vhdl.contains("C_i: out std_logic"));
    assert!(vhdl.contains("C_i_1: in std_logic"));
    assert!(vhdl.contains("end Behavioral;"));

    let verilog = export_verilog(&circuit, &lib).unwrap();
    assert!(verilog.contains("module FullAdder ("), "{verilog}");
    assert!(verilog.contains("input A_i"));
    assert!(verilog.contains("output S_i"));
    assert!(verilog.contains("endmodule"));

    let (_, model) = generate_vhdl(&circuit, &lib, None).unwrap();
    let benches =
        digital_hdl::vhdl::generate_vhdl_testbenches(&circuit, &model, "FullAdder.vhdl").unwrap();
    assert_eq!(benches.len(), 1);
    assert!(benches[0].0.ends_with("_tb.vhdl"));
    assert!(benches[0].1.contains("component main"));
    assert!(benches[0].1.contains("patterns"));
    assert!(benches[0].1.contains("assert std_match"));

    let (_, vmodel) = generate_verilog(&circuit, &lib, None, Some("FullAdder")).unwrap();
    let vbenches = digital_hdl::verilog::generate_verilog_testbenches(
        &circuit,
        &vmodel,
        "FullAdder",
        "FullAdder.v",
    )
    .unwrap();
    assert_eq!(vbenches.len(), 1);
    assert!(vbenches[0].1.contains("module FullAdder_tb"));
    assert!(vbenches[0].1.contains("patterns[0] ="));
    assert!(vbenches[0].1.contains("$display(\"All tests passed.\")"));
}

#[test]
fn model2_circuits_export() {
    let lib = Library::scan(&data_dir().join("hdl"));
    for name in [
        "model2/constMerge.dig",
        "model2/splitter.dig",
        "model2/splitter2.dig",
        "model2/splitter3.dig",
        "model2/splitter4.dig",
        "model2/inputInvert.dig",
        "model2/comb.dig",
        "model2/combBits.dig",
        "model2/naming.dig",
        "model2/avoidVarRangeMerge.dig",
        "dff.dig",
        "decoder.dig",
        "mux.dig",
        "neg.dig",
        "xor.dig",
    ] {
        let circuit = load(&format!("hdl/{name}"));
        let vhdl = export_vhdl(&circuit, &lib).unwrap_or_else(|e| panic!("{name} vhdl: {e}"));
        assert!(vhdl.contains("entity main is"), "{name}: {vhdl}");
        let verilog =
            export_verilog(&circuit, &lib).unwrap_or_else(|e| panic!("{name} verilog: {e}"));
        let stem = name.rsplit('/').next().unwrap().trim_end_matches(".dig");
        let top = digital_hdl::VerilogRenaming.check_name(stem);
        assert!(
            verilog.contains(&format!("module {top}")),
            "{name}: {verilog}"
        );
        assert!(verilog.contains("endmodule"), "{name}: {verilog}");
    }
}

#[test]
fn skip_hdl_subcircuit() {
    let dir = data_dir().join("hdl_skip");
    let lib = Library::scan(&dir);
    let circuit = DigFile::read(&dir.join("skipOuter.dig")).unwrap().circuit();
    let vhdl = export_vhdl(&circuit, &lib).unwrap();
    assert!(vhdl.contains("entity main is"));
    assert!(!vhdl.contains("entity skipInner is"), "{vhdl}");
    assert!(vhdl.contains("entity work.skipInner"), "{vhdl}");
}

#[test]
fn clock_integrator_generic() {
    let circuit = load("hdl/model2/clock.dig");
    let lib = Library::scan(&data_dir().join("hdl"));
    let mut ci = ClockIntegratorGeneric::new(10.0);
    let vhdl = digital_hdl::export_vhdl_with_clock(&circuit, &lib, &mut ci).unwrap();
    assert!(vhdl.contains("entity DIG_simpleClockDivider is"), "{vhdl}");
    assert!(vhdl.contains("maxCounter"), "{vhdl}");
    let mut ci = ClockIntegratorGeneric::new(10.0);
    let verilog = digital_hdl::export_verilog_with_clock(&circuit, &lib, &mut ci).unwrap();
    assert!(
        verilog.contains("module DIG_simpleClockDivider"),
        "{verilog}"
    );
}

#[test]
fn processor_example_exports() {
    let dir = data_dir().join("processor");
    let lib = Library::scan(&dir);
    let circuit = DigFile::read(&dir.join("HDLExample.dig"))
        .unwrap()
        .circuit();
    let vhdl = export_vhdl(&circuit, &lib).unwrap();
    assert!(vhdl.contains("entity main is"), "{vhdl}");
    assert!(vhdl.contains("entity work."), "{vhdl}");
    let verilog = export_verilog(&circuit, &lib).unwrap();
    assert!(verilog.contains("module HDLExample ("), "{verilog}");
    assert!(verilog.contains("endmodule"));
}

#[test]
fn write_files_and_testbenches() {
    let circuit = load("FullAdder.dig");
    let lib = Library::empty();
    let dir = std::env::temp_dir().join(format!("digital_hdl_write_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let vfile = dir.join("FullAdder.vhdl");
    let benches = write_vhdl(&circuit, &lib, &vfile).unwrap();
    assert!(vfile.exists());
    assert_eq!(benches.len(), 1);
    assert!(benches[0].exists());
    let vvfile = dir.join("FullAdder.v");
    let vbenches = write_verilog(&circuit, &lib, &vvfile).unwrap();
    assert!(vvfile.exists());
    assert_eq!(vbenches.len(), 1);
    assert!(vbenches[0].exists());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn hgs_templates_evaluate() {
    let mut vm = digital_hgs::Vm::new();
    let add = attrs(&[("Bits", "4")]);
    let v = eval_vhdl_template("Add", &add, None, &mut vm).unwrap();
    assert!(v.code.contains("entity DIG_Add is"));
    assert!(v.code.contains("generic ( Bits: integer )"));
    assert_eq!(v.entity_name, "DIG_Add");
    assert_eq!(
        v.generics,
        vec![("Bits".to_string(), "integer".to_string())]
    );
    assert_eq!(format_vhdl_generic(&add, "Bits", "integer").unwrap(), "4");

    let v = eval_verilog_template("Add", &add, None, &mut vm, &[], &[]).unwrap();
    assert!(v.code.contains("module DIG_Add"));
    assert_eq!(v.generics, vec!["Bits".to_string()]);
    assert_eq!(format_verilog_generic(&add, "Bits").unwrap(), "4");

    let dff = attrs(&[("Bits", "8"), ("Default", "3")]);
    let v = eval_vhdl_template("D_FF", &dff, None, &mut vm).unwrap();
    assert_eq!(v.entity_name, "DIG_D_FF_BUS");
    assert!(v.code.contains("DIG_D_FF_BUS"));
    let v = eval_verilog_template("D_FF", &dff, None, &mut vm, &[], &[]).unwrap();
    assert_eq!(v.module_name, "DIG_D_FF_Nbit");
    assert_eq!(v.generics, vec!["Bits".to_string(), "Default".to_string()]);

    let one = attrs(&[("Bits", "1")]);
    let err = eval_vhdl_template("Counter", &one, None, &mut vm).unwrap_err();
    assert!(err.0.contains("Counter needs at least 2 bits"), "{err}");
    let two = attrs(&[("Bits", "2")]);
    let v = eval_vhdl_template("Counter", &two, None, &mut vm).unwrap();
    assert!(v.code.contains("entity DIG_Counter is"));

    let rom = attrs(&[
        ("Bits", "4"),
        ("AddrBits", "2"),
        ("Label", "my rom"),
        ("Data", "1,2,3,4"),
    ]);
    let v = eval_vhdl_template("ROM", &rom, None, &mut vm).unwrap();
    assert!(v.entity_name.contains("DIG_ROM_"));
    assert!(v.code.contains("\"0001\""));
    let v = eval_verilog_template("ROM", &rom, None, &mut vm, &[], &[]).unwrap();
    assert!(v.code.contains("my_rom[0] = 4'h1;"));
}

#[test]
fn external_ports_and_consistency() {
    let ghdl = load("external/ghdl/ghdl.dig");
    let el = ghdl
        .elements
        .iter()
        .find(|e| e.element_name == "External")
        .unwrap();
    let pins = external_pins(el).unwrap();
    assert!(!pins.is_empty());
    let mut a = el.attributes.clone();
    assert!(ensure_consistency_vhdl(&mut a, None));
    assert!(!a.label().is_empty());
    assert!(!a.string("externalInputs").is_empty());
    assert!(!a.string("externalOutputs").is_empty());

    let verilog = load("external/verilog/verilog.dig");
    let el = verilog
        .elements
        .iter()
        .find(|e| e.element_name == "External")
        .unwrap();
    let mut a = el.attributes.clone();
    assert!(ensure_consistency_verilog(&mut a, None));
    assert!(!a.label().is_empty());
    assert!(!a.string("externalInputs").is_empty());
    assert!(!a.string("externalOutputs").is_empty());

    let mut a = Attrs::new();
    a.insert(
        "Code",
        AttrValue::text("module foo(input [3:0] a, input b, output [7:0] y);\nendmodule\n"),
    );
    assert!(ensure_consistency_verilog(&mut a, None));
    assert_eq!(a.label(), "foo");
    assert_eq!(a.string("externalInputs"), "a:4,b");
    assert_eq!(a.string("externalOutputs"), "y:8");

    let mut a = Attrs::new();
    a.insert(
        "Code",
        AttrValue::text(
            "entity bar is port (a, b : in std_logic; y : out std_logic_vector(7 downto 0)); end bar;",
        ),
    );
    assert!(ensure_consistency_vhdl(&mut a, None));
    assert_eq!(a.label(), "bar");
    assert_eq!(a.string("externalInputs"), "a,b");
    assert_eq!(a.string("externalOutputs"), "y:8");
}

#[test]
fn stdio_protocol_and_wrappers() {
    let values = vec![(0b101u64, 0u64, 3u32), (0u64, 0b10u64, 2u32)];
    let line = format_values(&values);
    assert_eq!(line, "1010Z\n");
    let parsed = parse_values("Digital:1010Z", &[3, 2]).unwrap();
    assert_eq!(parsed, vec![(0b101, 0), (0, 0b10)]);
    assert!(parse_values("Digital:10", &[3]).is_err());
    assert!(parse_values("nope", &[1]).is_err());

    let inputs = PortDefinition::parse("a:4,b");
    let outputs = PortDefinition::parse("y:8");
    let vhdl = create_vhdl(
        "foo",
        "entity foo is port (a : in std_logic_vector(3 downto 0); b : in std_logic; y : out std_logic_vector(7 downto 0)); end foo;",
        &inputs,
        &outputs,
        None,
    )
    .unwrap();
    assert!(vhdl.contains("entity stdIOInterface is end;"));
    assert!(vhdl.contains("component foo"));
    assert!(vhdl.contains("a => in_a"));
    let verilog = create_verilog(
        "foo",
        "module foo(input [3:0] a, input b, output [7:0] y); endmodule",
        &inputs,
        &outputs,
        None,
    )
    .unwrap();
    assert!(verilog.contains("module stdIOInterface;"));
    assert!(verilog.contains("foo foo_inst"));
    assert!(verilog.contains(".a(in_a)"));

    let mut spec = ExternalSpec::from_attrs(
        &attrs(&[
            ("Label", "x"),
            ("Code", "entity x is end;"),
            ("applicationType", "GHDL"),
        ]),
        None,
    )
    .unwrap();
    spec.ghdl_path = Some(PathBuf::from("definitely_missing_ghdl_binary"));
    let err = spec.start(None).err().unwrap();
    assert!(err.0.contains("GHDL is not installed"), "{err}");
    let mut spec = ExternalSpec::from_attrs(
        &attrs(&[
            ("Label", "x"),
            ("Code", "module x; endmodule"),
            ("applicationType", "IVERILOG"),
        ]),
        None,
    )
    .unwrap();
    spec.iverilog_path = Some(PathBuf::from("definitely_missing_iverilog_binary"));
    let err = spec.start(None).err().unwrap();
    assert!(err.0.contains("Icarus Verilog is not installed"), "{err}");
}

#[test]
fn toolchain_configs_load_and_create_files() {
    let dir = data_dir();
    let basys = Configuration::load(&dir.join("BASYS3.config")).unwrap();
    assert_eq!(basys.name, "BASYS3");
    assert_eq!(basys.clock_generator.as_deref(), Some("clockGenerator"));
    assert_eq!(basys.commands.len(), 4);
    assert!(basys.command("Export VHDL").unwrap().needs_hdl());
    assert_eq!(
        basys.command("Export VHDL").unwrap().hdl().as_deref(),
        Some("vhdl")
    );
    assert_eq!(basys.params.len(), 2);
    assert_eq!(basys.files.len(), 3);
    assert!(
        basys.files[0]
            .content
            .as_ref()
            .unwrap()
            .contains("clockGenerator")
    );

    let tiny = Configuration::load(&dir.join("TinyFPGA_BX.config")).unwrap();
    assert_eq!(tiny.name, "TinyFPGA BX");
    assert_eq!(tiny.frequency, 16_000_000);
    assert_eq!(tiny.files.len(), 2);

    let vce = Configuration::load(&dir.join("VerilogClockExample.config")).unwrap();
    assert_eq!(vce.name, "VerilogClockExample");
    assert_eq!(vce.files.len(), 2);
    assert_eq!(vce.files[1].look_at.as_deref(), Some("BASYS3.config"));

    let tmp = std::env::temp_dir().join(format!("digital_hdl_tc_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).unwrap();
    let dig = tmp.join("FullAdder.dig");
    std::fs::write(&dig, "").unwrap();
    let written = tiny.create_files(&dig, None, None, Some(&tmp)).unwrap();
    assert_eq!(written.len(), 2);
    let makefile = std::fs::read_to_string(tmp.join("Makefile")).unwrap();
    assert!(makefile.contains("PROJ = FullAdder"), "{makefile}");
    assert!(tmp.join("pins.pcf").exists());

    // ref/lookAt resolution across config files
    let tc = data_dir().join("toolchain");
    for f in ["main.xml", "inc.xml", "inc2.xml"] {
        std::fs::copy(tc.join(f), tmp.join(f)).unwrap();
    }
    let main = Configuration::load(&tmp.join("main.xml")).unwrap();
    let written = main.create_files(&dig, None, None, Some(&tmp)).unwrap();
    assert_eq!(written.len(), 2);
    assert_eq!(
        std::fs::read_to_string(tmp.join("test1.txt")).unwrap(),
        "Test content"
    );
    assert_eq!(
        std::fs::read_to_string(tmp.join("test2.txt")).unwrap(),
        "deep content"
    );

    let cmd = basys.command("Export VHDL & Start Vivado").unwrap();
    let args = basys.command_args(cmd, &dig, None).unwrap();
    assert_eq!(args[0], "vivado");
    assert_eq!(args[1], "vivado/FullAdder.xpr");
    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn toolchain_write_hdl_file() {
    let circuit = load("FullAdder.dig");
    let lib = Library::empty();
    let tmp = std::env::temp_dir().join(format!("digital_hdl_tc_hdl_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).unwrap();
    let dig = tmp.join("FullAdder.dig");
    std::fs::write(&dig, "").unwrap();
    let (vhdl_file, _) =
        digital_hdl::toolchain::write_hdl_file("vhdl", &dig, &circuit, &lib, None).unwrap();
    assert!(vhdl_file.exists());
    assert!(vhdl_file.with_file_name("FullAdder_tb.vhdl").exists());
    let (v_file, _) =
        digital_hdl::toolchain::write_hdl_file("verilog", &dig, &circuit, &lib, None).unwrap();
    assert!(v_file.exists());
    assert!(v_file.with_file_name("FullAdder_tb.v").exists());
    let _ = std::fs::remove_dir_all(&tmp);
}
