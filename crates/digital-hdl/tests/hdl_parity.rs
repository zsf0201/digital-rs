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
use digital_hdl::verilog::VerilogCreator;
use digital_hdl::vhdl::VhdlCreator;
use digital_hdl::{
    HDLModel, VHDLRenaming, VerilogRenaming, export_verilog, export_vhdl, generate_verilog,
    generate_vhdl,
};
use std::path::{Path, PathBuf};
use std::process::Command;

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

/// Reference corpus files that currently fail to export because the HDL model
/// builder does not yet evaluate generic circuits (`isGeneric` / `generic`
/// code) or ROMs created by generic code. Kept explicit so the test still
/// guards the remaining corpus and reports any new regression.
const KNOWN_GENERIC_EXPORT_FAILURES: &[&str] = &[
    "vhdl/barrelShifter/TestLeft32.dig",
    "vhdl/barrelShifter/TestLeft8.dig",
    "vhdl/barrelShifter/TestRight8.dig",
    "vhdl/barrelShifter/TestRightArith16.dig",
    "vhdl/barrelShifter/barrelShifter.dig",
    "vhdl/barrelShifter/shift-inc.dig",
    "vhdl/generics/mainMem.dig",
    "vhdl/generics/mainMem2.dig",
    "vhdl/generics/memNode.dig",
    "vhdl/generics/memNode2.dig",
    "vhdl/generics/modify/genAllBitsSet.dig",
    "vhdl/generics/modify/genAnd.dig",
    "vhdl/generics/modify/genReg.dig",
    "vhdl/romPreload/lut.dig",
];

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
    let unexpected: Vec<_> = failures
        .iter()
        .filter(|(key, _)| !KNOWN_GENERIC_EXPORT_FAILURES.contains(&key.as_str()))
        .collect();
    assert!(
        unexpected.is_empty(),
        "{} unexpected corpus export failures:\n{}",
        unexpected.len(),
        unexpected
            .iter()
            .map(|(k, e)| format!("{k}: {e}"))
            .collect::<Vec<_>>()
            .join("\n")
    );
    assert!(
        exported >= 95,
        "expected at least 95 of {total} corpus files to export, got {exported}"
    );
}

// ---------------------------------------------------------------------------
// Optional real compilation / simulation with GHDL and Icarus Verilog
// ---------------------------------------------------------------------------

fn find_tool(env_key: &str, candidates: &[&str]) -> Option<PathBuf> {
    if let Ok(p) = std::env::var(env_key) {
        let p = PathBuf::from(p);
        if p.is_file() {
            return Some(p);
        }
    }
    for name in candidates {
        let p = PathBuf::from(name);
        if p.is_file() {
            return Some(p);
        }
        if let Ok(path_var) = std::env::var("PATH") {
            for dir in std::env::split_paths(&path_var) {
                let cand = dir.join(name);
                if cand.is_file() {
                    return Some(cand);
                }
            }
        }
    }
    None
}

fn ghdl_binary() -> Option<PathBuf> {
    find_tool(
        "DIGITAL_RS_GHDL",
        &[
            "ghdl.exe",
            "ghdl",
            r"C:\Users\zhang\AppData\Local\Microsoft\WinGet\Packages\ghdl.ghdl.ucrt64.mcode_Microsoft.Winget.Source_8wekyb3d8bbwe\bin\ghdl.exe",
        ],
    )
}

fn iverilog_binary() -> Option<PathBuf> {
    find_tool(
        "DIGITAL_RS_IVERILOG",
        &[
            "iverilog.exe",
            "iverilog",
            r"E:\tools\iverilog\bin\iverilog.exe",
        ],
    )
}

fn vvp_binary() -> Option<PathBuf> {
    find_tool(
        "DIGITAL_RS_VVP",
        &["vvp.exe", "vvp", r"E:\tools\iverilog\bin\vvp.exe"],
    )
}

fn temp_workdir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("digital_hdl_sim_{name}_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn run_tool(tool: &Path, args: &[&str], cwd: &Path) -> (bool, String) {
    let out = Command::new(tool)
        .args(args)
        .current_dir(cwd)
        .output()
        .unwrap_or_else(|e| panic!("failed to run {}: {e}", tool.display()));
    let mut text = String::from_utf8_lossy(&out.stdout).into_owned();
    text.push_str(&String::from_utf8_lossy(&out.stderr));
    (out.status.success(), text)
}

/// Representative circuits compiled and elaborated with GHDL when installed.
/// Set `DIGITAL_RS_GHDL` or put `ghdl` on PATH; skipped otherwise.
#[test]
fn ghdl_compiles_representative_designs() {
    let Some(ghdl) = ghdl_binary() else {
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
        "sequential/counter/Counter4Bit.dig",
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
        let design = dir.join("design.vhdl");
        std::fs::write(&design, &vhdl).unwrap();
        let (ok, text) = run_tool(
            &ghdl,
            &["-a", "--std=02", "--ieee=synopsys", "design.vhdl"],
            &dir,
        );
        assert!(ok, "{rel}: ghdl -a failed:\n{text}\n--- vhdl ---\n{vhdl}");
        let (ok, text) = run_tool(&ghdl, &["-e", "--std=02", "--ieee=synopsys", "main"], &dir);
        assert!(ok, "{rel}: ghdl -e failed:\n{text}");
        compiled += 1;
        let _ = std::fs::remove_dir_all(&dir);
    }
    assert!(
        compiled >= 3,
        "expected to compile representative circuits, got {compiled}"
    );
}

/// Compiles and runs the generated VHDL test benches with GHDL.
#[test]
fn ghdl_simulates_representative_testbenches() {
    let Some(ghdl) = ghdl_binary() else {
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
        "sequential/counter/Counter4Bit.dig",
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
        let dir = temp_workdir(&format!("ghdl_tb_{simulated}"));
        std::fs::write(dir.join("design.vhdl"), &vhdl).unwrap();
        let (ok, text) = run_tool(
            &ghdl,
            &["-a", "--std=02", "--ieee=synopsys", "design.vhdl"],
            &dir,
        );
        assert!(ok, "{rel}: ghdl -a failed:\n{text}");
        let (ok, text) = run_tool(&ghdl, &["-e", "--std=02", "--ieee=synopsys", "main"], &dir);
        assert!(ok, "{rel}: ghdl -e failed:\n{text}");
        for (name, content) in &benches {
            std::fs::write(dir.join(name), content).unwrap();
            let (ok, text) = run_tool(&ghdl, &["-a", "--std=02", "--ieee=synopsys", name], &dir);
            assert!(
                ok,
                "{rel}: ghdl -a {name} failed:\n{text}\n--- tb ---\n{content}"
            );
            let module = name.trim_end_matches(".vhdl");
            let (ok, text) = run_tool(&ghdl, &["-e", "--std=02", "--ieee=synopsys", module], &dir);
            assert!(ok, "{rel}: ghdl -e {module} failed:\n{text}");
            let (ok, text) = run_tool(&ghdl, &["-r", "--std=02", "--ieee=synopsys", module], &dir);
            assert!(
                ok && !text.contains("(assertion error)"),
                "{rel}: ghdl testbench {module} failed:\n{text}"
            );
        }
        simulated += 1;
        let _ = std::fs::remove_dir_all(&dir);
    }
    assert!(
        simulated >= 3,
        "expected to simulate representative circuits, got {simulated}"
    );
}

/// Representative circuits compiled and simulated with Icarus Verilog when
/// installed. Set `DIGITAL_RS_IVERILOG`/`DIGITAL_RS_VVP` or put them on PATH.
#[test]
fn iverilog_compiles_and_simulates_representative_circuits() {
    let (Some(iverilog), Some(vvp)) = (iverilog_binary(), vvp_binary()) else {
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
        "sequential/counter/Counter4Bit.dig",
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
        let dir = temp_workdir(&format!("iverilog_{compiled}"));
        std::fs::write(dir.join("design.v"), &verilog).unwrap();
        let mut sources = vec!["design.v".to_string()];
        for (name, content) in &benches {
            std::fs::write(dir.join(name), content).unwrap();
            sources.push(name.clone());
        }
        let mut args: Vec<&str> = vec!["-g2012", "-o", "sim.vvp"];
        args.extend(sources.iter().map(|s| s.as_str()));
        let (ok, text) = run_tool(&iverilog, &args, &dir);
        assert!(
            ok,
            "{rel}: iverilog failed:\n{text}\n--- verilog ---\n{verilog}"
        );
        let (ok, text) = run_tool(&vvp, &["sim.vvp"], &dir);
        assert!(ok, "{rel}: vvp failed:\n{text}");
        assert!(
            !text.contains("FAILED") && !text.contains("ERROR"),
            "{rel}: testbench reported failure:\n{text}"
        );
        compiled += 1;
        let _ = std::fs::remove_dir_all(&dir);
    }
    assert!(
        compiled >= 3,
        "expected to compile representative circuits, got {compiled}"
    );
}
