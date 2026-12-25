//! HDL parity tests (S23): golden outputs extracted from the Java reference
//! tests (`VHDLGeneratorTest`, `VerilogGeneratorTest`, `DescriptionTest`,
//! `ClockTest`, `VHDLRenamingTest`, `VerilogRenamingTest`), structural checks
//! on representative v0.31 examples, a corpus export smoke test over the
//! reference `dig/test/vhdl` + `dig/hdl` fixtures, and optional real
//! compilation/simulation with GHDL and Icarus Verilog when those tools are
//! installed.

use digital_formats::{CircuitData, DigFile, Library};
use digital_hdl::model::{ClockIntegratorGeneric, Renaming};
use digital_hdl::printer::CodePrinter;
use digital_hdl::toolchain::{
    compile_and_simulate_verilog, compile_and_simulate_vhdl, find_ghdl, find_iverilog, find_vvp,
    ghdl_analyze, ghdl_elaborate,
};
use digital_hdl::verilog::VerilogCreator;
use digital_hdl::vhdl::VhdlCreator;
use digital_hdl::{
    HDLModel, VHDLRenaming, VerilogRenaming, export_verilog, export_vhdl, generate_verilog,
    generate_vhdl,
};
use std::path::{Path, PathBuf};

fn data_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data")
}

fn golden(name: &str) -> String {
    let path = data_dir().join("golden").join(name);
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("read {}: {e}", path.display()))
}

fn load(rel: &str) -> CircuitData {
    let path = data_dir().join(rel);
    DigFile::read(&path)
        .unwrap_or_else(|e| panic!("read {}: {e}", path.display()))
        .circuit()
}

fn load_with_lib(rel: &str, lib_rel: &str) -> (CircuitData, Library) {
    let lib = Library::scan(&data_dir().join(lib_rel));
    (load(rel), lib)
}

fn assert_golden(actual: &str, expected: &str, label: &str) {
    if actual != expected {
        let mut diff = String::new();
        for (i, (a, e)) in actual.lines().zip(expected.lines()).enumerate() {
            if a != e {
                diff.push_str(&format!(
                    "line {}:\n  actual:   {a:?}\n  expected: {e:?}\n",
                    i + 1
                ));
                if diff.lines().count() > 12 {
                    break;
                }
            }
        }
        panic!(
            "{label}: generated HDL differs from Java golden output\n{diff}\n--- actual ---\n{actual}\n--- expected ---\n{expected}"
        );
    }
}

// ---------------------------------------------------------------------------
// Golden parity: VHDL (Java VHDLGeneratorTest)
// ---------------------------------------------------------------------------

#[test]
fn vhdl_golden_comb() {
    let (circuit, lib) = load_with_lib("hdl/model2/comb.dig", "hdl");
    let vhdl = export_vhdl(&circuit, &lib).unwrap();
    assert_golden(&vhdl, &golden("vhdl_comb.golden"), "comb.vhdl");
}

#[test]
fn vhdl_golden_splitters() {
    let lib = Library::scan(&data_dir().join("hdl"));
    let cases = [
        ("hdl/model2/splitter3.dig", "vhdl_splitter3.golden"),
        ("hdl/model2/splitter2.dig", "vhdl_splitter2.golden"),
        ("hdl/splitter2.dig", "vhdl_splitter2_input.golden"),
    ];
    for (rel, g) in cases {
        let circuit = load(rel);
        let vhdl = export_vhdl(&circuit, &lib).unwrap();
        assert_golden(&vhdl, &golden(g), rel);
    }
}

#[test]
fn vhdl_golden_skip_and_names() {
    let (circuit, lib) = load_with_lib("hdl_skip/skipOuter.dig", "hdl_skip");
    let vhdl = export_vhdl(&circuit, &lib).unwrap();
    assert_golden(&vhdl, &golden("vhdl_skip.golden"), "skipOuter.vhdl");

    let (circuit, lib) = load_with_lib("hdl_names/main.dig", "hdl_names");
    let vhdl = export_vhdl(&circuit, &lib).unwrap();
    assert_golden(&vhdl, &golden("vhdl_names.golden"), "names.vhdl");
}

#[test]
fn vhdl_golden_description_comments() {
    let (circuit, lib) = load_with_lib("hdl/model2/naming.dig", "hdl");
    let mut model = HDLModel::create(&circuit, &lib, None).unwrap();
    let main = model.main;
    let mut out = CodePrinter::new();
    VhdlCreator::new(&mut out)
        .print_hdl_circuit(&mut model, main)
        .unwrap();
    assert_golden(
        out.as_str(),
        &golden("vhdl_description.golden"),
        "naming.vhdl",
    );
}

#[test]
fn vhdl_golden_clock_integrator() {
    let (circuit, lib) = load_with_lib("hdl/model2/clock.dig", "hdl");
    let mut ci = ClockIntegratorGeneric::new(10.0);
    let mut model = HDLModel::create(&circuit, &lib, Some(&mut ci)).unwrap();
    let main = model.main;
    let mut out = CodePrinter::new();
    VhdlCreator::new(&mut out)
        .print_hdl_circuit(&mut model, main)
        .unwrap();
    assert_golden(out.as_str(), &golden("vhdl_clock.golden"), "clock.vhdl");
}

// ---------------------------------------------------------------------------
// Golden parity: Verilog (Java VerilogGeneratorTest)
// ---------------------------------------------------------------------------

#[test]
fn verilog_golden_comb() {
    let (circuit, lib) = load_with_lib("hdl/model2/comb.dig", "hdl");
    let verilog = export_verilog(&circuit, &lib).unwrap();
    assert_golden(&verilog, &golden("verilog_comb.golden"), "comb.v");
}

#[test]
fn verilog_golden_splitters() {
    let lib = Library::scan(&data_dir().join("hdl"));
    let cases = [
        ("hdl/model2/splitter3.dig", "verilog_splitter3.golden"),
        ("hdl/model2/splitter2.dig", "verilog_splitter2.golden"),
        ("hdl/splitter2.dig", "verilog_splitter2_input.golden"),
    ];
    for (rel, g) in cases {
        let circuit = load(rel);
        let verilog = export_verilog(&circuit, &lib).unwrap();
        assert_golden(&verilog, &golden(g), rel);
    }
}

#[test]
fn verilog_golden_skip_and_names() {
    let (circuit, lib) = load_with_lib("hdl_skip/skipOuter.dig", "hdl_skip");
    let verilog = export_verilog(&circuit, &lib).unwrap();
    assert_golden(&verilog, &golden("verilog_skip.golden"), "skipOuter.v");

    let (circuit, lib) = load_with_lib("hdl_names/main.dig", "hdl_names");
    let verilog = export_verilog(&circuit, &lib).unwrap();
    assert_golden(&verilog, &golden("verilog_names.golden"), "names.v");
}

#[test]
fn verilog_golden_description_comments() {
    let (circuit, lib) = load_with_lib("hdl/model2/naming.dig", "hdl");
    let mut model = HDLModel::create(&circuit, &lib, None).unwrap();
    let main = model.main;
    let mut out = CodePrinter::new();
    VerilogCreator::new(&mut out)
        .print_hdl_circuit(&mut model, main, "naming")
        .unwrap();
    assert_golden(
        out.as_str(),
        &golden("verilog_description.golden"),
        "naming.v",
    );
}

// ---------------------------------------------------------------------------
// Golden parity: generic circuits (Java HDLModel generic resolution)
// ---------------------------------------------------------------------------

#[test]
fn vhdl_golden_generics() {
    let cases = [
        ("vhdl/generics/mainMem.dig", "vhdl_generic_mem.golden"),
        (
            "vhdl/generics/modify/genAnd.dig",
            "vhdl_generic_genAnd.golden",
        ),
        ("vhdl/romPreload/lut.dig", "vhdl_generic_lut.golden"),
        (
            "vhdl/barrelShifter/TestLeft8.dig",
            "vhdl_generic_barrel.golden",
        ),
    ];
    for (rel, g) in cases {
        let lib = Library::scan(&data_dir().join("vhdl"));
        let circuit = load(rel);
        let vhdl = export_vhdl(&circuit, &lib).unwrap();
        assert_golden(&vhdl, &golden(g), rel);
    }
}

#[test]
fn verilog_golden_generics() {
    let cases = [
        ("vhdl/generics/mainMem.dig", "verilog_generic_mem.golden"),
        (
            "vhdl/generics/modify/genAnd.dig",
            "verilog_generic_genAnd.golden",
        ),
        ("vhdl/romPreload/lut.dig", "verilog_generic_lut.golden"),
        (
            "vhdl/barrelShifter/TestLeft8.dig",
            "verilog_generic_barrel.golden",
        ),
    ];
    for (rel, g) in cases {
        let lib = Library::scan(&data_dir().join("vhdl"));
        let circuit = load(rel);
        let verilog = export_verilog(&circuit, &lib).unwrap();
        assert_golden(&verilog, &golden(g), rel);
    }
}

// ---------------------------------------------------------------------------
// Renaming parity (Java VHDLRenamingTest / VerilogRenamingTest)
// ---------------------------------------------------------------------------

#[test]
fn vhdl_renaming_matches_java() {
    let r = VHDLRenaming;
    let cases = [
        ("a", "a"),
        ("0a", "n0a"),
        ("in", "p_in"),
        ("a&u(in", "a_u_in"),
        ("a&ü(in", "a_in"),
        ("a\"o\"o", "a_o_o"),
        ("\"o\"", "o"),
        ("_o_", "o"),
        ("/Q", "notQ"),
        ("!Q", "notQ"),
        ("~Q", "notQ"),
        ("a<b", "aleb"),
        ("a>b", "agrb"),
        ("a=b", "aeqb"),
        ("a\\_b", "a_b"),
        ("a\\^b", "a_b"),
    ];
    for (input, expected) in cases {
        assert_eq!(r.check_name(input), expected, "VHDL rename {input:?}");
    }
}

#[test]
fn verilog_renaming_matches_java() {
    let r = VerilogRenaming;
    let cases = [
        ("a", "a"),
        ("0a", "\\0a "),
        ("input", "\\input "),
        ("a&u(in", "\\a&u(in "),
        ("a&ü(in", "\\a&ü(in "),
        ("a\"o\"o", "\\a\"o\"o "),
        ("\"o\"", "\\\"o\" "),
        ("_o_", "_o_"),
        ("/Q", "\\/Q "),
        ("!Q", "\\!Q "),
        ("~Q", "\\~Q "),
        ("a<b", "\\a<b "),
        ("a>b", "\\a>b "),
        ("a=b", "\\a=b "),
        ("a\\_b", "a_b"),
        ("a\\^b", "\\a^b "),
    ];
    for (input, expected) in cases {
        assert_eq!(r.check_name(input), expected, "Verilog rename {input:?}");
    }
}

// ---------------------------------------------------------------------------
// Structural assertions on representative v0.31 examples
// ---------------------------------------------------------------------------

fn examples_dir() -> Option<PathBuf> {
    let p = PathBuf::from(r"D:/digital-ref/Digital-v0.31/Digital/examples");
    p.is_dir().then_some(p)
}

fn v031_lib() -> Option<PathBuf> {
    let p = PathBuf::from(r"D:/digital-ref/Digital-v0.31/Digital/lib");
    p.is_dir().then_some(p)
}

fn examples_library(examples: &Path) -> Library {
    let mut lib = Library::scan(examples);
    if let Some(p) = v031_lib() {
        lib.merge(Library::scan(&p));
    }
    lib
}

#[test]
fn structural_assertions_on_v031_examples() {
    let Some(examples) = examples_dir() else {
        eprintln!("skipping: v0.31 examples not present");
        return;
    };
    let lib = examples_library(&examples);

    // FullAdder: 1-bit ports A_i, B_i, C_i_1 -> S_i, C_i (VHDL entity main,
    // Verilog module FullAdder).
    let fa = DigFile::read(&examples.join("combinatorial/FullAdder.dig"))
        .unwrap()
        .circuit();
    let vhdl = export_vhdl(&fa, &lib).unwrap();
    assert!(vhdl.contains("entity main is"), "{vhdl}");
    assert!(vhdl.contains("A_i: in std_logic;"), "{vhdl}");
    assert!(vhdl.contains("B_i: in std_logic;"), "{vhdl}");
    assert!(vhdl.contains("C_i_1: in std_logic;"), "{vhdl}");
    assert!(vhdl.contains("S_i: out std_logic;"), "{vhdl}");
    assert!(vhdl.contains("C_i: out std_logic"), "{vhdl}");
    assert!(vhdl.contains("end Behavioral;"), "{vhdl}");
    let verilog = export_verilog(&fa, &lib).unwrap();
    assert!(verilog.contains("module FullAdder ("), "{verilog}");
    assert!(verilog.contains("input A_i,"), "{verilog}");
    assert!(verilog.contains("output S_i,"), "{verilog}");
    assert!(verilog.contains("endmodule"), "{verilog}");

    // Adder8bit: 8-bit buses.
    let adder = DigFile::read(&examples.join("combinatorial/Adder8bit.dig"))
        .unwrap()
        .circuit();
    let vhdl = export_vhdl(&adder, &lib).unwrap();
    assert!(
        vhdl.contains("std_logic_vector(7 downto 0)"),
        "8-bit port expected:\n{vhdl}"
    );
    let verilog = export_verilog(&adder, &lib).unwrap();
    assert!(verilog.contains("[7:0]"), "8-bit port expected:\n{verilog}");
    assert!(verilog.contains("module Adder8bit ("), "{verilog}");

    // Multiply8Bit: 8-bit inputs, 16-bit product.
    let mul = DigFile::read(&examples.join("combinatorial/Multiply8Bit.dig"))
        .unwrap()
        .circuit();
    let verilog = export_verilog(&mul, &lib).unwrap();
    assert!(verilog.contains("[7:0]"), "{verilog}");
    assert!(verilog.contains("[15:0]"), "{verilog}");
    assert!(verilog.contains("endmodule"), "{verilog}");

    // Processor HDLExample: hierarchical design with subcircuits.
    let proc = DigFile::read(&examples.join("processor/HDLExample.dig"))
        .unwrap()
        .circuit();
    let vhdl = export_vhdl(&proc, &lib).unwrap();
    assert!(vhdl.contains("entity main is"), "{vhdl}");
    assert!(vhdl.contains("entity work."), "{vhdl}");
    let verilog = export_verilog(&proc, &lib).unwrap();
    assert!(verilog.contains("module HDLExample ("), "{verilog}");
    assert!(verilog.contains("endmodule"), "{verilog}");
}

#[test]
fn testbench_generation_for_examples() {
    let Some(examples) = examples_dir() else {
        eprintln!("skipping: v0.31 examples not present");
        return;
    };
    let lib = v031_lib()
        .map(|p| Library::scan(&p))
        .unwrap_or_else(Library::empty);
    let fa = DigFile::read(&examples.join("combinatorial/FullAdder.dig"))
        .unwrap()
        .circuit();
    let (_, vmodel) = generate_vhdl(&fa, &lib, None).unwrap();
    let benches =
        digital_hdl::vhdl::generate_vhdl_testbenches(&fa, &vmodel, "FullAdder.vhdl").unwrap();
    assert_eq!(benches.len(), 1);
    assert!(benches[0].0.ends_with("_tb.vhdl"));
    assert!(benches[0].1.contains("component main"));
    assert!(benches[0].1.contains("assert std_match"));

    let (_, vmodel) = generate_verilog(&fa, &lib, None, Some("FullAdder")).unwrap();
    let benches = digital_hdl::verilog::generate_verilog_testbenches(
        &fa,
        &vmodel,
        "FullAdder",
        "FullAdder.v",
    )
    .unwrap();
    assert_eq!(benches.len(), 1);
    assert!(benches[0].1.contains("module FullAdder_tb"));
    assert!(benches[0].1.contains("$display(\"All tests passed.\")"));
}

// ---------------------------------------------------------------------------
// Corpus export smoke test (reference dig/test/vhdl + dig/hdl + pinControl)
// ---------------------------------------------------------------------------

fn collect_dig_files(root: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let p = entry.path();
            if p.is_dir() {
                stack.push(p);
            } else if p.extension().and_then(|s| s.to_str()) == Some("dig") {
                out.push(p);
            }
        }
    }
    out.sort();
    out
}

#[test]
fn corpus_exports_vhdl_and_verilog() {
    let roots = [
        ("vhdl", data_dir().join("vhdl")),
        ("hdl", data_dir().join("hdl")),
        ("pinControl", data_dir().join("pinControl")),
    ];
    let mut total = 0usize;
    let mut exported = 0usize;
    let mut failures: Vec<(String, String)> = Vec::new();
    for (label, root) in &roots {
        let mut lib = Library::scan(root);
        let bundled = data_dir().join("lib");
        if bundled.is_dir() {
            lib.merge(Library::scan(&bundled));
        }
        if let Some(p) = v031_lib() {
            lib.merge(Library::scan(&p));
        }
        for path in collect_dig_files(root) {
            let rel = path
                .strip_prefix(root)
                .unwrap_or(&path)
                .to_string_lossy()
                .replace('\\', "/");
            let key = format!("{label}/{rel}");
            let circuit = match DigFile::read(&path) {
                Ok(f) => f.circuit(),
                Err(e) => {
                    failures.push((key, format!("read: {e}")));
                    continue;
                }
            };
            total += 1;
            let mut ok = true;
            match export_vhdl(&circuit, &lib) {
                Ok(vhdl) => {
                    if !vhdl.contains("entity ") || !vhdl.contains("end Behavioral;") {
                        failures.push((key.clone(), "VHDL missing entity/architecture".into()));
                        ok = false;
                    }
                }
                Err(e) => {
                    failures.push((key.clone(), format!("VHDL: {e}")));
                    ok = false;
                }
            }
            match export_verilog(&circuit, &lib) {
                Ok(verilog) => {
                    if !verilog.contains("module ") || !verilog.contains("endmodule") {
                        failures.push((key.clone(), "Verilog missing module/endmodule".into()));
                        ok = false;
                    }
                }
                Err(e) => {
                    failures.push((key.clone(), format!("Verilog: {e}")));
                    ok = false;
                }
            }
            if ok {
                exported += 1;
            }
        }
    }
    assert!(
        total >= 120,
        "expected the full reference HDL corpus, got {total}"
    );
    assert!(
        failures.is_empty(),
        "{} corpus export failures:\n{}",
        failures.len(),
        failures
            .iter()
            .map(|(k, e)| format!("{k}: {e}"))
            .collect::<Vec<_>>()
            .join("\n")
    );
    assert_eq!(
        exported, total,
        "expected all {total} corpus files to export, got {exported}"
    );
}

// ---------------------------------------------------------------------------
// Optional real compilation / simulation with GHDL and Icarus Verilog
// ---------------------------------------------------------------------------

fn temp_workdir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("digital_hdl_sim_{name}_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// Representative v0.31 examples and generic circuits compiled and elaborated
/// with GHDL when installed. Set `DIGITAL_RS_GHDL` or put `ghdl` on PATH;
/// skipped otherwise.
#[test]
fn ghdl_compiles_representative_designs() {
    let Some(ghdl) = find_ghdl() else {
        eprintln!("skipping: ghdl not installed");
        return;
    };
    let Some(examples) = examples_dir() else {
        eprintln!("skipping: v0.31 examples not present");
        return;
    };
    let lib = examples_library(&examples);
    let cases = [
        "combinatorial/FullAdder.dig",
        "combinatorial/Adder8bit.dig",
        "combinatorial/CompRC.dig",
        "combinatorial/mux.dig",
        "combinatorial/Multiply8Bit.dig",
        "combinatorial/FullAdderCLA.dig",
        "sequential/D.dig",
    ];
    let mut compiled = 0usize;
    for rel in cases {
        let path = examples.join(rel);
        if !path.is_file() {
            continue;
        }
        let circuit = DigFile::read(&path).unwrap().circuit();
        let (vhdl, _model) = generate_vhdl(&circuit, &lib, None).unwrap();
        let dir = temp_workdir(&format!("ghdl_{compiled}"));
        std::fs::write(dir.join("design.vhdl"), &vhdl).unwrap();
        ghdl_analyze(&ghdl, "design.vhdl", &dir)
            .unwrap_or_else(|e| panic!("{rel}: ghdl -a failed:\n{e}\n--- vhdl ---\n{vhdl}"));
        ghdl_elaborate(&ghdl, "main", &dir)
            .unwrap_or_else(|e| panic!("{rel}: ghdl -e failed:\n{e}"));
        compiled += 1;
        let _ = std::fs::remove_dir_all(&dir);
    }
    let vhdl_lib = Library::scan(&data_dir().join("vhdl"));
    for rel in [
        "vhdl/generics/modify/genAnd.dig",
        "vhdl/generics/mainMem.dig",
    ] {
        let circuit = load(rel);
        let (vhdl, _model) = generate_vhdl(&circuit, &vhdl_lib, None).unwrap();
        let dir = temp_workdir(&format!("ghdl_gen_{compiled}"));
        std::fs::write(dir.join("design.vhdl"), &vhdl).unwrap();
        ghdl_analyze(&ghdl, "design.vhdl", &dir)
            .unwrap_or_else(|e| panic!("{rel}: ghdl -a failed:\n{e}"));
        ghdl_elaborate(&ghdl, "main", &dir)
            .unwrap_or_else(|e| panic!("{rel}: ghdl -e failed:\n{e}"));
        compiled += 1;
        let _ = std::fs::remove_dir_all(&dir);
    }
    assert!(
        compiled >= 5,
        "expected to compile representative circuits, got {compiled}"
    );
}

/// Compiles and runs the generated VHDL test benches with GHDL.
#[test]
fn ghdl_simulates_representative_testbenches() {
    let Some(ghdl) = find_ghdl() else {
        eprintln!("skipping: ghdl not installed");
        return;
    };
    let Some(examples) = examples_dir() else {
        eprintln!("skipping: v0.31 examples not present");
        return;
    };
    let lib = examples_library(&examples);
    let cases = [
        "combinatorial/FullAdder.dig",
        "combinatorial/Adder8bit.dig",
        "combinatorial/CompRC.dig",
        "combinatorial/mux.dig",
        "combinatorial/Multiply8Bit.dig",
        "sequential/D.dig",
    ];
    let mut simulated = 0usize;
    for rel in cases {
        let path = examples.join(rel);
        if !path.is_file() {
            continue;
        }
        let circuit = DigFile::read(&path).unwrap().circuit();
        let (vhdl, model) = generate_vhdl(&circuit, &lib, None).unwrap();
        let benches =
            digital_hdl::vhdl::generate_vhdl_testbenches(&circuit, &model, "design.vhdl").unwrap();
        if benches.is_empty() {
            continue;
        }
        let dir = temp_workdir(&format!("ghdl_tb_{simulated}"));
        compile_and_simulate_vhdl(&ghdl, &vhdl, "main", &benches, &dir)
            .unwrap_or_else(|e| panic!("{rel}: {e}"));
        simulated += 1;
        let _ = std::fs::remove_dir_all(&dir);
    }
    let vhdl_lib = Library::scan(&data_dir().join("vhdl"));
    let circuit = load("vhdl/romPreload/lutTest.dig");
    let (vhdl, model) = generate_vhdl(&circuit, &vhdl_lib, None).unwrap();
    let benches =
        digital_hdl::vhdl::generate_vhdl_testbenches(&circuit, &model, "design.vhdl").unwrap();
    let dir = temp_workdir(&format!("ghdl_tb_gen_{simulated}"));
    compile_and_simulate_vhdl(&ghdl, &vhdl, "main", &benches, &dir)
        .unwrap_or_else(|e| panic!("vhdl/romPreload/lutTest.dig: {e}"));
    simulated += 1;
    let _ = std::fs::remove_dir_all(&dir);
    assert!(
        simulated >= 4,
        "expected to simulate representative circuits, got {simulated}"
    );
}

/// Representative circuits compiled and simulated with Icarus Verilog when
/// installed. Set `DIGITAL_RS_IVERILOG`/`DIGITAL_RS_VVP` or put them on PATH.
#[test]
fn iverilog_compiles_and_simulates_representative_circuits() {
    let (Some(iverilog), Some(vvp)) = (find_iverilog(), find_vvp()) else {
        eprintln!("skipping: iverilog/vvp not installed");
        return;
    };
    let Some(examples) = examples_dir() else {
        eprintln!("skipping: v0.31 examples not present");
        return;
    };
    let lib = examples_library(&examples);
    let cases = [
        "combinatorial/FullAdder.dig",
        "combinatorial/Adder8bit.dig",
        "combinatorial/CompRC.dig",
        "combinatorial/mux.dig",
        "combinatorial/Multiply8Bit.dig",
        "sequential/D.dig",
    ];
    let mut compiled = 0usize;
    for rel in cases {
        let path = examples.join(rel);
        if !path.is_file() {
            continue;
        }
        let circuit = DigFile::read(&path).unwrap().circuit();
        let stem = path.file_stem().unwrap().to_string_lossy().to_string();
        let top = VerilogRenaming.check_name(&stem);
        let (verilog, model) = generate_verilog(&circuit, &lib, None, Some(&top)).unwrap();
        let benches =
            digital_hdl::verilog::generate_verilog_testbenches(&circuit, &model, &top, "design.v")
                .unwrap();
        if benches.is_empty() {
            continue;
        }
        let dir = temp_workdir(&format!("iverilog_{compiled}"));
        let text = compile_and_simulate_verilog(&iverilog, &vvp, &verilog, &benches, &dir)
            .unwrap_or_else(|e| panic!("{rel}: {e}"));
        assert!(
            !text.contains("FAILED") && !text.contains("ERROR"),
            "{rel}: testbench reported failure:\n{text}"
        );
        compiled += 1;
        let _ = std::fs::remove_dir_all(&dir);
    }
    let vhdl_lib = Library::scan(&data_dir().join("vhdl"));
    let circuit = load("vhdl/romPreload/lutTest.dig");
    let (verilog, model) = generate_verilog(&circuit, &vhdl_lib, None, Some("lutTest")).unwrap();
    let benches =
        digital_hdl::verilog::generate_verilog_testbenches(&circuit, &model, "lutTest", "design.v")
            .unwrap();
    let dir = temp_workdir(&format!("iverilog_gen_{compiled}"));
    let text = compile_and_simulate_verilog(&iverilog, &vvp, &verilog, &benches, &dir)
        .unwrap_or_else(|e| panic!("vhdl/romPreload/lutTest.dig: {e}"));
    assert!(
        !text.contains("FAILED") && !text.contains("ERROR"),
        "vhdl/romPreload/lutTest.dig: testbench reported failure:\n{text}"
    );
    compiled += 1;
    let _ = std::fs::remove_dir_all(&dir);
    assert!(
        compiled >= 4,
        "expected to compile representative circuits, got {compiled}"
    );
}
