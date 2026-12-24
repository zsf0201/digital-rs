//! Golden CLI integration tests for `test` / `svg` / `stats` / `run`,
//! exit codes, localization and SUP-14 extensions.

use digital_cli::{
    FolderStatus, SvgOptions, export_png, export_svg_file, export_zip_file, run_cli_with_env,
    run_folder_tests,
};
use digital_formats::{DigFile, Library};
use std::path::{Path, PathBuf};

fn temp_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "digital_rs_cli_{tag}_{}_{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn run(args: &[&str]) -> (i32, String) {
    let v: Vec<String> = args.iter().map(|s| s.to_string()).collect();
    run_cli_with_env(&v, None)
}

fn xor_circuit(test_cases: &[(&str, &str)]) -> String {
    let mut tcs = String::new();
    for (label, data) in test_cases {
        let label_entry = if label.is_empty() {
            String::new()
        } else {
            format!("<entry><string>Label</string><string>{label}</string></entry>")
        };
        tcs.push_str(&format!(
            r#"<visualElement><elementName>Testcase</elementName><elementAttributes>{label_entry}<entry><string>Testdata</string><testData><dataString>{data}</dataString></testData></entry></elementAttributes><pos x="420" y="220"/></visualElement>"#
        ));
    }
    format!(
        r#"<?xml version="1.0" encoding="utf-8"?>
<circuit>
  <version>1</version>
  <attributes/>
  <visualElements>
    <visualElement><elementName>In</elementName><elementAttributes><entry><string>Label</string><string>A</string></entry></elementAttributes><pos x="180" y="120"/></visualElement>
    <visualElement><elementName>Or</elementName><elementAttributes/><pos x="260" y="120"/></visualElement>
    <visualElement><elementName>NAnd</elementName><elementAttributes/><pos x="260" y="200"/></visualElement>
    <visualElement><elementName>And</elementName><elementAttributes/><pos x="400" y="160"/></visualElement>
    <visualElement><elementName>In</elementName><elementAttributes><entry><string>Label</string><string>B</string></entry></elementAttributes><pos x="180" y="240"/></visualElement>
    <visualElement><elementName>Out</elementName><elementAttributes><entry><string>Label</string><string>Y</string></entry></elementAttributes><pos x="520" y="180"/></visualElement>
    {tcs}
  </visualElements>
  <wires>
    <wire><p1 x="200" y="160"/><p2 x="240" y="200"/></wire>
    <wire><p1 x="200" y="200"/><p2 x="240" y="160"/></wire>
    <wire><p1 x="240" y="160"/><p2 x="260" y="160"/></wire>
    <wire><p1 x="360" y="160"/><p2 x="400" y="160"/></wire>
    <wire><p1 x="180" y="240"/><p2 x="200" y="240"/></wire>
    <wire><p1 x="200" y="240"/><p2 x="260" y="240"/></wire>
    <wire><p1 x="460" y="180"/><p2 x="520" y="180"/></wire>
    <wire><p1 x="180" y="120"/><p2 x="200" y="120"/></wire>
    <wire><p1 x="200" y="120"/><p2 x="260" y="120"/></wire>
    <wire><p1 x="360" y="200"/><p2 x="400" y="200"/></wire>
    <wire><p1 x="240" y="200"/><p2 x="260" y="200"/></wire>
    <wire><p1 x="340" y="220"/><p2 x="360" y="220"/></wire>
    <wire><p1 x="320" y="140"/><p2 x="360" y="140"/></wire>
    <wire><p1 x="200" y="120"/><p2 x="200" y="160"/></wire>
    <wire><p1 x="200" y="200"/><p2 x="200" y="240"/></wire>
    <wire><p1 x="360" y="200"/><p2 x="360" y="220"/></wire>
    <wire><p1 x="360" y="140"/><p2 x="360" y="160"/></wire>
  </wires>
</circuit>"#
    )
}

const PASS_DATA: &str = "A B Y\n0 0 0\n0 1 1\n1 0 1\n1 1 0\n";
const FAIL_DATA: &str = "A B Y\n0 0 0\n0 1 0\n1 0 0\n1 1 0\n";

fn write_circuit(dir: &Path, name: &str, test_cases: &[(&str, &str)]) -> PathBuf {
    let path = dir.join(name);
    std::fs::write(&path, xor_circuit(test_cases)).unwrap();
    path
}

#[test]
fn test_passes_exit_0() {
    let dir = temp_dir("pass");
    let path = write_circuit(&dir, "xor.dig", &[("", PASS_DATA)]);
    let (code, out) = run(&["test", "-circ", &path.to_string_lossy()]);
    assert_eq!(code, 0, "{out}");
    assert_eq!(out, "unnamed: passed\n");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn test_failure_verbose_exit_1() {
    let dir = temp_dir("fail");
    let path = write_circuit(&dir, "xor.dig", &[("Failing", FAIL_DATA)]);
    let (code, out) = run(&["test", "-circ", &path.to_string_lossy(), "-verbose"]);
    assert_eq!(code, 1, "{out}");
    assert!(out.starts_with("Failing: failed (50%)\n"), "{out}");
    assert!(out.contains("A B Y\n"), "{out}");
    assert!(out.contains("E: 0 / F: 1"), "{out}");
    assert!(out.ends_with("Tests have failed.\n"), "{out}");
    assert!(!out.contains("Options:"), "{out}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn test_no_test_cases_exit_1() {
    let dir = temp_dir("notests");
    let path = write_circuit(&dir, "xor.dig", &[]);
    let (code, out) = run(&["test", "-circ", &path.to_string_lossy()]);
    assert_eq!(code, 1, "{out}");
    assert_eq!(out, "no test cases given\nTests have failed.\n");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn test_tests_file_and_allow_missing_inputs() {
    let dir = temp_dir("testsfile");
    let circ = write_circuit(&dir, "xor.dig", &[]);
    let tests = write_circuit(
        &dir,
        "tests.dig",
        &[("", "A B Y\n0 0 0\n0 1 1\n1 0 1\n1 1 0\n")],
    );
    let (code, out) = run(&[
        "test",
        "-circ",
        &circ.to_string_lossy(),
        "-tests",
        &tests.to_string_lossy(),
    ]);
    assert_eq!(code, 0, "{out}");
    assert_eq!(out, "unnamed: passed\n");

    let extra = write_circuit(
        &dir,
        "extra.dig",
        &[("", "A B C Y\n0 0 0 0\n0 1 1 1\n1 0 0 1\n1 1 1 0\n")],
    );
    let (code, out) = run(&[
        "test",
        "-circ",
        &circ.to_string_lossy(),
        "-tests",
        &extra.to_string_lossy(),
        "-allowMissingInputs",
    ]);
    assert_eq!(code, 0, "{out}");
    assert_eq!(out, "unnamed: passed\n");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn test_missing_file_exit_200() {
    let (code, out) = run(&["test", "-circ", "does_not_exist_12345.dig"]);
    assert_eq!(code, 200, "{out}");
    assert!(
        out.starts_with(
            "An error has occurred during the execution of the tests.\ndoes_not_exist_12345.dig (The system cannot find the file specified)\n\n"
        ),
        "{out}"
    );
    assert!(out.contains("digital-rs CLI\n"), "{out}");
}

#[test]
fn svg_writes_file_and_default_name() {
    let dir = temp_dir("svg");
    let path = write_circuit(&dir, "xor.dig", &[("", PASS_DATA)]);
    let out_path = dir.join("out.svg");
    let (code, out) = run(&[
        "svg",
        "-dig",
        &path.to_string_lossy(),
        "-svg",
        &out_path.to_string_lossy(),
    ]);
    assert_eq!(code, 0, "{out}");
    assert!(out.is_empty(), "{out}");
    let svg = std::fs::read_to_string(&out_path).unwrap();
    assert!(svg.starts_with("<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"no\"?>"));
    assert!(svg.contains("<svg\n"));
    assert!(svg.contains("viewBox=\""), "{svg}");
    assert!(svg.contains("<path d=\""), "{svg}");

    let (code, out) = run(&["svg", "-dig", &path.to_string_lossy()]);
    assert_eq!(code, 0, "{out}");
    let default_out = PathBuf::from(format!("{}.svg", path.display()));
    assert!(default_out.is_file());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn svg_empty_circuit_and_write_error_exit_200() {
    let dir = temp_dir("svgerr");
    let empty = dir.join("empty.dig");
    std::fs::write(
        &empty,
        "<circuit><version>1</version><attributes/><visualElements/><wires/></circuit>",
    )
    .unwrap();
    let (code, out) = run(&["svg", "-dig", &empty.to_string_lossy()]);
    assert_eq!(code, 200, "{out}");
    assert!(
        out.starts_with(
            "Error while creating the SVG file!\nThe circuit contains no components!\n\n"
        ),
        "{out}"
    );

    let path = write_circuit(&dir, "xor.dig", &[("", PASS_DATA)]);
    let out_dir = dir.join("existing_dir");
    std::fs::create_dir_all(&out_dir).unwrap();
    let (code, out) = run(&[
        "svg",
        "-dig",
        &path.to_string_lossy(),
        "-svg",
        &out_dir.to_string_lossy(),
    ]);
    assert_eq!(code, 200, "{out}");
    assert!(
        out.starts_with("Error while creating the SVG file!\n"),
        "{out}"
    );
    assert!(out.contains("Error writing file "), "{out}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn stats_stdout_csv_and_missing_file() {
    let dir = temp_dir("stats");
    let path = write_circuit(&dir, "xor.dig", &[("", PASS_DATA)]);
    let (code, out) = run(&["stats", "-dig", &path.to_string_lossy()]);
    assert_eq!(code, 0, "{out}");
    assert!(
        out.starts_with("Component,Inputs,Bits,Addr. Bits,Number\n"),
        "{out}"
    );
    assert!(out.contains("And,2,1,,1\n"), "{out}");
    assert!(out.contains("NAnd,2,1,,1\n"), "{out}");
    assert!(out.contains("Or,2,1,,1\n"), "{out}");

    let csv = dir.join("stats.csv");
    let (code, out) = run(&[
        "stats",
        "-dig",
        &path.to_string_lossy(),
        "-csv",
        &csv.to_string_lossy(),
    ]);
    assert_eq!(code, 0, "{out}");
    assert!(out.is_empty(), "{out}");
    assert_eq!(
        std::fs::read_to_string(&csv).unwrap(),
        "Component,Inputs,Bits,Addr. Bits,Number\nAnd,2,1,,1\nNAnd,2,1,,1\nOr,2,1,,1\n"
    );

    let (code, out) = run(&["stats", "-dig", "does_not_exist_12345.dig"]);
    assert_eq!(code, 200, "{out}");
    assert!(
        out.starts_with("Error while creating the stats file!\n"),
        "{out}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn run_no_clock_and_missing_file_exit_200() {
    let dir = temp_dir("run");
    let empty = dir.join("empty.dig");
    std::fs::write(
        &empty,
        "<circuit><version>1</version><attributes/><visualElements/><wires/></circuit>",
    )
    .unwrap();
    let (code, out) = run(&["run", "-dig", &empty.to_string_lossy()]);
    assert_eq!(code, 200, "{out}");
    assert!(
        out.starts_with("Error running the circuit!\nNo running clock found in circuit!\n\n"),
        "{out}"
    );
    let (code, out) = run(&["run", "-dig", "does_not_exist_12345.dig"]);
    assert_eq!(code, 200, "{out}");
    assert!(out.starts_with("Error running the circuit!\n"), "{out}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn exit_codes_100_101_104_105() {
    let (code, out) = run(&[]);
    assert_eq!(code, 100);
    assert!(out.starts_with("There are not enough arguments.\n\n"));
    assert!(out.contains("digital-rs CLI\n"));

    let (code, out) = run(&["test", "-circ"]);
    assert_eq!(code, 100);
    assert!(out.starts_with("There are not enough arguments.\n\n"));

    let (code, out) = run(&["bogus"]);
    assert_eq!(code, 101);
    assert!(out.starts_with("The command digital-rs CLI has no sub-command bogus.\n\n"));

    let (code, out) = run(&["test", "-circ", "a.dig", "-bogus"]);
    assert_eq!(code, 104);
    assert!(out.starts_with("The argument bogus is not defined.\n\n"));

    let (code, out) = run(&["test", "-verbose"]);
    assert_eq!(code, 105);
    assert!(out.starts_with("The non-optional argument -circ [String] is missing.\n\n"));

    let (code, out) = run(&["test", "a.dig", "b.dig"]);
    assert_eq!(code, 105);
    assert!(out.starts_with("There are too many arguments.\n\n"));
}

#[test]
fn lang_zh_and_env_override() {
    let (code, out) = run(&["--lang", "zh"]);
    assert_eq!(code, 100);
    assert!(out.starts_with("缺少参数\n\n"), "{out}");
    assert!(out.contains("选项\n"), "{out}");
    assert!(out.contains("待测文件的文件名"), "{out}");

    let (code, out) = run(&["--lang", "zh", "test"]);
    assert_eq!(code, 105);
    assert!(
        out.starts_with("缺少非可选参数 -circ [String]\n\n"),
        "{out}"
    );

    let v: Vec<String> = vec!["bogus".to_string()];
    let (code, out) = run_cli_with_env(&v, Some("zh"));
    assert_eq!(code, 101);
    assert!(
        out.starts_with("digital-rs CLI 没有子命令 bogus\n\n"),
        "{out}"
    );

    let (code, out) = run_cli_with_env(&v, Some("en"));
    assert_eq!(code, 101);
    assert!(out.starts_with("The command digital-rs CLI has no sub-command bogus.\n\n"));

    // `--lang` overrides `DIGITAL_LANG`.
    let v: Vec<String> = vec!["--lang".into(), "en".into(), "bogus".into()];
    let (code, out) = run_cli_with_env(&v, Some("zh"));
    assert_eq!(code, 101);
    assert!(out.starts_with("The command digital-rs CLI has no sub-command bogus.\n\n"));
}

#[test]
fn sup14_parallel_matches_serial_and_default() {
    let dir = temp_dir("sup14");
    let path = write_circuit(
        &dir,
        "multi.dig",
        &[
            ("t1", PASS_DATA),
            ("t2", PASS_DATA),
            ("t3", FAIL_DATA),
            ("t4", PASS_DATA),
        ],
    );
    let p = path.to_string_lossy().to_string();
    let (c1, o1) = run(&["test", "-circ", &p, "--jobs", "1"]);
    let (c4, o4) = run(&["test", "-circ", &p, "--jobs", "4"]);
    let (cd, od) = run(&["test", "-circ", &p]);
    assert_eq!(c1, 1, "{o1}");
    assert_eq!(c4, c1);
    assert_eq!(cd, c1);
    assert_eq!(o4, o1);
    assert_eq!(od, o1);
    assert!(o1.contains("t1: passed\n"), "{o1}");
    assert!(o1.contains("t3: failed (50%)\n"), "{o1}");
    assert!(o1.contains("t4: passed\n"), "{o1}");
    assert!(o1.ends_with("Tests have failed.\n"), "{o1}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn sup14_fail_fast_stops_after_first_failure() {
    let dir = temp_dir("sup14ff");
    let path = write_circuit(
        &dir,
        "multi.dig",
        &[("t1", PASS_DATA), ("t2", FAIL_DATA), ("t3", PASS_DATA)],
    );
    let p = path.to_string_lossy().to_string();
    let (c1, o1) = run(&["test", "-circ", &p, "--jobs", "1", "--fail-fast"]);
    let (c4, o4) = run(&["test", "-circ", &p, "--jobs", "4", "--fail-fast"]);
    assert_eq!(c1, 1, "{o1}");
    assert_eq!(c4, 1, "{o4}");
    assert_eq!(o1, "t1: passed\nt2: failed (50%)\nTests have failed.\n");
    assert_eq!(o4, o1);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn sup14_reports_json_junit_and_file() {
    let dir = temp_dir("sup14rep");
    let path = write_circuit(&dir, "multi.dig", &[("t1", PASS_DATA), ("t2", FAIL_DATA)]);
    let p = path.to_string_lossy().to_string();
    let (code, out) = run(&["test", "-circ", &p, "--report=json"]);
    assert_eq!(code, 1, "{out}");
    assert!(out.starts_with("{\n"), "{out}");
    assert!(out.contains("\"total\": 2"), "{out}");
    assert!(out.contains("\"passed\": 1"), "{out}");
    assert!(out.contains("\"failed\": 1"), "{out}");
    assert!(out.contains("\"status\": \"passed\""), "{out}");
    assert!(out.contains("\"status\": \"failed\""), "{out}");
    assert!(!out.contains("Tests have failed."), "{out}");

    let (code, out) = run(&["test", "-circ", &p, "--report=junit"]);
    assert_eq!(code, 1, "{out}");
    assert!(
        out.starts_with("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n"),
        "{out}"
    );
    assert!(out.contains("<testsuite "), "{out}");
    assert!(out.contains("<failure "), "{out}");
    assert!(!out.contains("Tests have failed."), "{out}");

    let report_file = dir.join("report.json");
    let spec = format!("--report=json:{}", report_file.display());
    let (code, out) = run(&["test", "-circ", &p, &spec]);
    assert_eq!(code, 1, "{out}");
    assert!(out.contains("t1: passed\n"), "{out}");
    assert!(out.ends_with("Tests have failed.\n"), "{out}");
    let text = std::fs::read_to_string(&report_file).unwrap();
    assert!(text.contains("\"total\": 2"), "{text}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn sup14_invalid_extension_values() {
    let dir = temp_dir("sup14bad");
    let path = write_circuit(&dir, "xor.dig", &[("", PASS_DATA)]);
    let p = path.to_string_lossy().to_string();
    let (code, out) = run(&["test", "-circ", &p, "--jobs", "0"]);
    assert_eq!(code, 200, "{out}");
    assert!(out.contains("Invalid value for --jobs: 0"), "{out}");
    let (code, out) = run(&["test", "-circ", &p, "--timeout", "-1"]);
    assert_eq!(code, 200, "{out}");
    assert!(out.contains("Invalid value for --timeout: -1"), "{out}");
    let (code, out) = run(&["test", "-circ", &p, "--report=xml"]);
    assert_eq!(code, 200, "{out}");
    assert!(out.contains("Invalid value for --report: xml"), "{out}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn sup14_folder_runner_and_directory_mode() {
    let dir = temp_dir("sup14folder");
    write_circuit(&dir, "a_pass.dig", &[("", PASS_DATA)]);
    write_circuit(&dir, "b_fail.dig", &[("", FAIL_DATA)]);
    let r1 = run_folder_tests(&dir, 1, None);
    let r2 = run_folder_tests(&dir, 2, None);
    assert_eq!(r1.len(), 2);
    assert_eq!(r2.len(), 2);
    for (a, b) in r1.iter().zip(r2.iter()) {
        assert_eq!(a.name, b.name);
        assert_eq!(a.status, b.status);
        assert_eq!(a.message, b.message);
        assert_eq!(a.row_count, b.row_count);
    }
    assert_eq!(r1[0].status, FolderStatus::Passed);
    assert_eq!(r1[0].message, "4 test rows passed");
    assert_eq!(r1[1].status, FolderStatus::Failed);
    assert_eq!(r1[1].message, "unnamed failed");

    let (code, out) = run(&["test", "-circ", &dir.to_string_lossy(), "--jobs", "2"]);
    assert_eq!(code, 1, "{out}");
    assert!(out.contains("a_pass.dig: 4 test rows passed\n"), "{out}");
    assert!(out.contains("b_fail.dig: unnamed failed\n"), "{out}");
    assert!(out.ends_with("Tests have failed.\n"), "{out}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn export_helpers_png_svg_zip() {
    let dir = temp_dir("export");
    let path = write_circuit(&dir, "xor.dig", &[("", PASS_DATA)]);
    let file = DigFile::read(&path).unwrap();
    let data = file.circuit();
    let lib = Library::scan(&dir);
    let opts = SvgOptions::default();

    let png1 = export_png(&data, &lib, &opts, 1.0).unwrap();
    let png2 = export_png(&data, &lib, &opts, 2.0).unwrap();
    assert_eq!(&png1[..8], b"\x89PNG\r\n\x1a\n");
    assert_eq!(&png2[..8], b"\x89PNG\r\n\x1a\n");
    let w1 = u32::from_be_bytes(png1[16..20].try_into().unwrap());
    let h1 = u32::from_be_bytes(png1[20..24].try_into().unwrap());
    let w2 = u32::from_be_bytes(png2[16..20].try_into().unwrap());
    let h2 = u32::from_be_bytes(png2[20..24].try_into().unwrap());
    assert_eq!(w2, w1 * 2);
    assert_eq!(h2, h1 * 2);

    let svg_path = dir.join("out.svg");
    export_svg_file(&data, &lib, &opts, &svg_path).unwrap();
    assert!(
        std::fs::read_to_string(&svg_path)
            .unwrap()
            .contains("<svg\n")
    );

    let zip_path = dir.join("out.zip");
    export_zip_file(&path, &lib, &zip_path).unwrap();
    let zip = std::fs::read(&zip_path).unwrap();
    assert_eq!(&zip[..4], b"PK\x03\x04");
    let _ = std::fs::remove_dir_all(&dir);
}
