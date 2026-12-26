//! End-to-end tests for `External` / `ExternalFile` co-simulation
//! (HDL-07, EXT-01/02/04).
//!
//! Generic processes are exercised with a small PowerShell/shell echo script
//! that implements the `Digital:` stdio protocol; GHDL and Icarus Verilog
//! tests run only when the corresponding tool is installed.

use digital_components::create_model_with_library;
use digital_components::external::{
    ApplicationType, ExternalConfig, StdIoProcess, find_ghdl, find_iverilog, format_values,
    parse_values, start_external,
};
use digital_core::attrs::{AttrValue, Attrs};
use digital_core::model::Model;
use digital_formats::{DigFile, Library};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

fn temp_dir(tag: &str) -> PathBuf {
    let unique = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!(
        "digital-external-{tag}-{}-{unique}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// Returns a directory path without spaces for command lines split on spaces.
fn script_dir(tag: &str) -> PathBuf {
    let dir = temp_dir(tag);
    if dir.to_string_lossy().contains(' ') {
        let fallback = std::env::current_dir()
            .unwrap()
            .join(format!(".test-tmp-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&fallback);
        std::fs::create_dir_all(&fallback).unwrap();
        let _ = std::fs::remove_dir_all(&dir);
        return fallback;
    }
    dir
}

fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

fn circuit_xml(element_name: &str, attrs: &[(&str, &str)], two_inputs: bool) -> String {
    let mut entries = String::new();
    for (k, v) in attrs {
        entries.push_str(&format!(
            "<entry><string>{}</string><string>{}</string></entry>",
            xml_escape(k),
            xml_escape(v)
        ));
    }
    let (in_b, out_y) = if two_inputs {
        (
            "<visualElement><elementName>In</elementName><elementAttributes><entry><string>Label</string><string>B</string></entry></elementAttributes><pos x=\"40\" y=\"40\"/></visualElement>",
            "<visualElement><elementName>Out</elementName><elementAttributes><entry><string>Label</string><string>Y</string></entry></elementAttributes><pos x=\"220\" y=\"20\"/></visualElement>",
        )
    } else {
        (
            "",
            "<visualElement><elementName>Out</elementName><elementAttributes><entry><string>Label</string><string>Y</string></entry></elementAttributes><pos x=\"220\" y=\"0\"/></visualElement>",
        )
    };
    let wires = if two_inputs {
        "<wire><p1 x=\"40\" y=\"0\"/><p2 x=\"100\" y=\"0\"/></wire><wire><p1 x=\"40\" y=\"40\"/><p2 x=\"100\" y=\"40\"/></wire><wire><p1 x=\"160\" y=\"20\"/><p2 x=\"220\" y=\"20\"/></wire>"
    } else {
        "<wire><p1 x=\"40\" y=\"0\"/><p2 x=\"100\" y=\"0\"/></wire><wire><p1 x=\"160\" y=\"0\"/><p2 x=\"220\" y=\"0\"/></wire>"
    };
    format!(
        r#"<circuit><version>1</version><attributes/>
<visualElements>
<visualElement><elementName>In</elementName><elementAttributes><entry><string>Label</string><string>A</string></entry></elementAttributes><pos x="40" y="0"/></visualElement>
{in_b}
<visualElement><elementName>{element_name}</elementName><elementAttributes>{entries}</elementAttributes><pos x="100" y="0"/></visualElement>
{out_y}
</visualElements>
<wires>{wires}</wires></circuit>"#
    )
}

fn input_id(model: &Model, name: &str) -> digital_core::model::SignalId {
    model
        .inputs
        .iter()
        .find(|r| r.name == name)
        .unwrap_or_else(|| panic!("input {name} missing"))
        .id
}

fn output_id(model: &Model, name: &str) -> digital_core::model::SignalId {
    model
        .outputs
        .iter()
        .find(|r| r.name == name)
        .unwrap_or_else(|| panic!("output {name} missing"))
        .id
}

fn write_echo_script(dir: &Path) -> String {
    #[cfg(windows)]
    {
        let path = dir.join("echo.ps1");
        std::fs::write(
            &path,
            "while ($null -ne ($line = [Console]::In.ReadLine())) {\r\n    [Console]::Out.WriteLine(\"Digital:$line\")\r\n}\r\n",
        )
        .unwrap();
        format!(
            "powershell -NoProfile -ExecutionPolicy Bypass -File {}",
            path.display()
        )
    }
    #[cfg(not(windows))]
    {
        let path = dir.join("echo.sh");
        std::fs::write(
            &path,
            "while IFS= read -r line; do printf 'Digital:%s\\n' \"$line\"; done\n",
        )
        .unwrap();
        format!("sh {}", path.display())
    }
}

#[test]
fn generic_external_roundtrips_values_in_model() {
    let dir = script_dir("generic");
    let code = write_echo_script(&dir);
    let src = circuit_xml(
        "External",
        &[
            ("Label", "ext"),
            ("applicationType", "Generic"),
            ("Code", &code),
            ("externalInputs", "a"),
            ("externalOutputs", "y"),
        ],
        false,
    );
    let data = DigFile::parse(&src, None).unwrap().circuit();
    let mut model = create_model_with_library(&data, &Library::empty()).unwrap();
    model.init_noise(false);
    let a = input_id(&model, "A");
    let y = output_id(&model, "Y");
    assert_eq!(model.signals[y].value, 0);
    model.drive(a, 1, 0).unwrap();
    model.do_step();
    assert_eq!(model.signals[y].value, 1);
    model.drive(a, 0, 0).unwrap();
    model.do_step();
    assert_eq!(model.signals[y].value, 0);
    model.close();
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn external_file_resolves_code_relative_to_circuit() {
    let dir = script_dir("file");
    let code = write_echo_script(&dir);
    std::fs::write(dir.join("echo.txt"), &code).unwrap();
    let src = circuit_xml(
        "ExternalFile",
        &[
            ("Label", "ext"),
            ("applicationType", "Generic"),
            ("CodeFile", "echo.txt"),
            ("externalInputs", "a"),
            ("externalOutputs", "y"),
        ],
        false,
    );
    let dig_path = dir.join("circuit.dig");
    let data = DigFile::parse(&src, Some(&dig_path)).unwrap().circuit();
    let mut model = create_model_with_library(&data, &Library::empty()).unwrap();
    model.init_noise(false);
    let a = input_id(&model, "A");
    let y = output_id(&model, "Y");
    model.drive(a, 1, 0).unwrap();
    model.do_step();
    assert_eq!(model.signals[y].value, 1);
    model.close();

    // Missing code file reports a readable error.
    let src = circuit_xml(
        "ExternalFile",
        &[
            ("Label", "ext"),
            ("applicationType", "Generic"),
            ("CodeFile", "missing.txt"),
            ("externalInputs", "a"),
            ("externalOutputs", "y"),
        ],
        false,
    );
    let data = DigFile::parse(&src, Some(&dig_path)).unwrap().circuit();
    let err = create_model_with_library(&data, &Library::empty())
        .err()
        .expect("expected model error");
    assert!(
        err.message.contains("Error loading the HDL file"),
        "{}",
        err.message
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn missing_generic_program_reports_readable_error() {
    let src = circuit_xml(
        "External",
        &[
            ("Label", "ext"),
            ("applicationType", "Generic"),
            ("Code", "digital_rs_no_such_program_xyz"),
            ("externalInputs", "a"),
            ("externalOutputs", "y"),
        ],
        false,
    );
    let data = DigFile::parse(&src, None).unwrap().circuit();
    let err = create_model_with_library(&data, &Library::empty())
        .err()
        .expect("expected model error");
    assert!(
        err.message
            .contains("Could not create the external process!"),
        "{}",
        err.message
    );
    assert!(
        err.message.contains("Could not start process"),
        "{}",
        err.message
    );
}

#[test]
fn empty_label_is_reported() {
    let src = circuit_xml(
        "External",
        &[
            ("Label", ""),
            ("applicationType", "Generic"),
            ("Code", "cmd /C exit 0"),
            ("externalInputs", "a"),
            ("externalOutputs", "y"),
        ],
        false,
    );
    let data = DigFile::parse(&src, None).unwrap().circuit();
    let err = create_model_with_library(&data, &Library::empty())
        .err()
        .expect("expected model error");
    assert!(
        err.message.contains("A empty label is not allowed!"),
        "{}",
        err.message
    );
}

#[test]
fn stdio_timeout_and_unexpected_termination_are_reported() {
    #[cfg(windows)]
    let (sleep_cmd, exit_cmd) = (
        vec![
            "powershell",
            "-NoProfile",
            "-Command",
            "Start-Sleep",
            "-Seconds",
            "5",
        ],
        vec!["cmd", "/C", "exit", "0"],
    );
    #[cfg(not(windows))]
    let (sleep_cmd, exit_cmd) = (vec!["sleep", "5"], vec!["sh", "-c", "exit 0"]);

    let child = Command::new(sleep_cmd[0])
        .args(&sleep_cmd[1..])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut process = StdIoProcess::with_timeout(child, Duration::from_millis(200)).unwrap();
    let err = process.read_values(&[1]).unwrap_err();
    assert!(err.contains("Timeout reading data"), "{err}");
    process.close().unwrap();

    let child = Command::new(exit_cmd[0])
        .args(&exit_cmd[1..])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut process = StdIoProcess::new(child).unwrap();
    let err = process.read_values(&[1]).unwrap_err();
    assert!(
        err.contains("The process has terminated unexpected!"),
        "{err}"
    );
}

#[test]
fn stdio_process_exchanges_high_z_and_bits() {
    let dir = script_dir("stdio");
    let code = write_echo_script(&dir);
    let parts: Vec<&str> = code.split(' ').collect();
    let child = Command::new(parts[0])
        .args(&parts[1..])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut process = StdIoProcess::new(child).unwrap();
    let values = vec![(0b101u64, 0u64, 3u32), (0u64, 0b10u64, 2u32)];
    assert_eq!(format_values(&values), "1010Z\n");
    process.write_values(&values).unwrap();
    let got = process.read_values(&[3, 2]).unwrap();
    assert_eq!(got, vec![(0b101, 0), (0, 0b10)]);
    assert_eq!(parse_values("Digital:1010Z", &[3, 2]).unwrap(), got);
    process.close().unwrap();
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn ghdl_external_simulates_in_model_when_installed() {
    if find_ghdl().is_none() {
        return;
    }
    let vhdl = "library ieee;\nuse ieee.std_logic_1164.all;\nentity and2 is\n  port (a : in std_logic; b : in std_logic; y : out std_logic);\nend and2;\narchitecture rtl of and2 is\nbegin\n  y <= a and b;\nend rtl;\n";
    let src = circuit_xml(
        "External",
        &[
            ("Label", "and2"),
            ("applicationType", "GHDL"),
            ("Code", vhdl),
            ("externalInputs", "a,b"),
            ("externalOutputs", "y"),
        ],
        true,
    );
    let data = DigFile::parse(&src, None).unwrap().circuit();
    let mut model = create_model_with_library(&data, &Library::empty()).unwrap();
    model.init_noise(false);
    let a = input_id(&model, "A");
    let b = input_id(&model, "B");
    let y = output_id(&model, "Y");
    model.drive(a, 1, 0).unwrap();
    model.drive(b, 1, 0).unwrap();
    model.do_step();
    assert_eq!(model.signals[y].value, 1);
    model.drive(b, 0, 0).unwrap();
    model.do_step();
    assert_eq!(model.signals[y].value, 0);
    model.close();
}

#[test]
fn iverilog_external_simulates_in_model_when_installed() {
    if find_iverilog().is_none() {
        return;
    }
    let verilog = "module and2(input a, input b, output y);\n  assign y = a & b;\nendmodule\n";
    let src = circuit_xml(
        "External",
        &[
            ("Label", "and2"),
            ("applicationType", "IVERILOG"),
            ("Code", verilog),
            ("externalInputs", "a,b"),
            ("externalOutputs", "y"),
        ],
        true,
    );
    let data = DigFile::parse(&src, None).unwrap().circuit();
    let mut model = create_model_with_library(&data, &Library::empty()).unwrap();
    model.init_noise(false);
    let a = input_id(&model, "A");
    let b = input_id(&model, "B");
    let y = output_id(&model, "Y");
    model.drive(a, 1, 0).unwrap();
    model.drive(b, 1, 0).unwrap();
    model.do_step();
    assert_eq!(model.signals[y].value, 1);
    model.drive(a, 0, 0).unwrap();
    model.do_step();
    assert_eq!(model.signals[y].value, 0);
    model.close();
}

#[test]
fn external_file_ghdl_simulates_when_installed() {
    if find_ghdl().is_none() {
        return;
    }
    let dir = temp_dir("ghdlfile");
    let vhdl = "library ieee;\nuse ieee.std_logic_1164.all;\nentity inv1 is\n  port (a : in std_logic; y : out std_logic);\nend inv1;\narchitecture rtl of inv1 is\nbegin\n  y <= not a;\nend rtl;\n";
    std::fs::write(dir.join("inv1.vhdl"), vhdl).unwrap();
    let src = circuit_xml(
        "ExternalFile",
        &[
            ("Label", "inv1"),
            ("applicationType", "GHDL"),
            ("CodeFile", "inv1.vhdl"),
            ("externalInputs", "a"),
            ("externalOutputs", "y"),
        ],
        false,
    );
    let dig_path = dir.join("circuit.dig");
    let data = DigFile::parse(&src, Some(&dig_path)).unwrap().circuit();
    let mut model = create_model_with_library(&data, &Library::empty()).unwrap();
    model.init_noise(false);
    let a = input_id(&model, "A");
    let y = output_id(&model, "Y");
    model.drive(a, 0, 0).unwrap();
    model.do_step();
    assert_eq!(model.signals[y].value, 1);
    model.drive(a, 1, 0).unwrap();
    model.do_step();
    assert_eq!(model.signals[y].value, 0);
    model.close();
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn external_config_defaults_and_missing_tool_errors() {
    let mut attrs = Attrs::new();
    attrs.insert("Label", AttrValue::text("x"));
    attrs.insert("Code", AttrValue::text("entity x is end;"));
    attrs.insert("applicationType", AttrValue::text("GHDL"));
    let mut cfg = ExternalConfig::from_attrs(&attrs, None).unwrap();
    assert_eq!(cfg.app_type, ApplicationType::Ghdl);
    cfg.ghdl_path = Some(PathBuf::from("definitely_missing_ghdl_binary"));
    let err = start_external(&cfg).err().unwrap();
    assert!(err.contains("GHDL is not installed"), "{err}");

    let mut attrs = Attrs::new();
    attrs.insert("Label", AttrValue::text("x"));
    attrs.insert("Code", AttrValue::text("module x; endmodule"));
    attrs.insert("applicationType", AttrValue::text("IVERILOG"));
    let mut cfg = ExternalConfig::from_attrs(&attrs, None).unwrap();
    cfg.iverilog_path = Some(PathBuf::from("definitely_missing_iverilog_binary"));
    let err = start_external(&cfg).err().unwrap();
    assert!(err.contains("Icarus Verilog is not installed"), "{err}");
}
