//! Integration tests for the WASM plugin host.  Test plugins are built from
//! WAT fixtures so no binary artifacts are needed.

use digital_core::model::Model;
use digital_plugin_host::*;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

fn wat_escape(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        match b {
            b'\\' => out.push_str("\\\\"),
            b'"' => out.push_str("\\\""),
            b'\n' => out.push_str("\\n"),
            b'\r' => out.push_str("\\r"),
            b'\t' => out.push_str("\\t"),
            0x20..=0x7e => out.push(b as char),
            _ => out.push_str(&format!("\\{b:02x}")),
        }
    }
    out
}

fn pins_json(name: &str, inputs: &[(&str, u32)], outputs: &[(&str, u32)]) -> String {
    let ins: Vec<String> = inputs
        .iter()
        .map(|(n, b)| format!("{{\"name\":\"{n}\",\"bits\":{b}}}"))
        .collect();
    let outs: Vec<String> = outputs
        .iter()
        .map(|(n, b)| format!("{{\"name\":\"{n}\",\"bits\":{b}}}"))
        .collect();
    format!(
        "{{\"name\":\"{name}\",\"description\":\"test plugin\",\"inputs\":[{}],\"outputs\":[{}]}}",
        ins.join(","),
        outs.join(",")
    )
}

fn gate_pins(name: &str) -> String {
    pins_json(name, &[("a", 1), ("b", 1)], &[("y", 1)])
}

fn gate_eval_body(op: &str) -> &'static str {
    match op {
        "and" => "(i64.store (local.get $out) (i64.and (local.get $a) (local.get $b)))",
        "or" => "(i64.store (local.get $out) (i64.or (local.get $a) (local.get $b)))",
        "xor" => "(i64.store (local.get $out) (i64.xor (local.get $a) (local.get $b)))",
        "not" => "(i64.store (local.get $out) (i64.xor (local.get $a) (i64.const 1)))",
        other => panic!("unknown op {other}"),
    }
}

fn hdl_func(vhdl: &str, verilog: &str) -> String {
    let vhdl_len = vhdl.len();
    let verilog_len = verilog.len();
    format!(
        r#"
  (func (export "digital_hdl_template") (param $kind i32) (param $ptr i32) (param $cap i32) (result i32)
    (if (i32.eq (local.get $kind) (i32.const 0))
      (then
        (if (i32.lt_s (local.get $cap) (i32.const {vhdl_len}))
          (then (return (i32.const -2))))
        (memory.copy (local.get $ptr) (i32.const 4096) (i32.const {vhdl_len}))
        (return (i32.const {vhdl_len}))))
    (if (i32.eq (local.get $kind) (i32.const 1))
      (then
        (if (i32.lt_s (local.get $cap) (i32.const {verilog_len}))
          (then (return (i32.const -2))))
        (memory.copy (local.get $ptr) (i32.const 8192) (i32.const {verilog_len}))
        (return (i32.const {verilog_len}))))
    (i32.const -1))
"#
    )
}

/// Builds a WAT custom gate with two 1-bit inputs and one 1-bit output.
fn gate_wat(name: &str, op: &str, abi: i32, with_hdl: bool) -> String {
    let pins = gate_pins(name);
    let pins_len = pins.len();
    let vhdl =
        format!("entity {name} is port (a, b : in std_logic; y : out std_logic); end {name};");
    let verilog = format!("module {name}(input a, input b, output y); assign y = a & b; endmodule");
    let hdl = if with_hdl {
        hdl_func(&vhdl, &verilog)
    } else {
        String::new()
    };
    let eval_body = gate_eval_body(op);
    format!(
        r#"(module
  (memory (export "memory") 4)
  (global $heap (mut i32) (i32.const 32768))
  (data (i32.const 1024) "{pins}")
  (data (i32.const 4096) "{vhdl}")
  (data (i32.const 8192) "{verilog}")
  (func (export "digital_abi_version") (result i32) (i32.const {abi}))
  (func (export "digital_alloc") (param $size i32) (result i32)
    (local $ptr i32)
    (local.set $ptr (global.get $heap))
    (global.set $heap (i32.add (local.get $ptr) (local.get $size)))
    (local.get $ptr))
  (func (export "digital_pins") (param $ptr i32) (param $cap i32) (result i32)
    (if (i32.lt_s (local.get $cap) (i32.const {pins_len}))
      (then (return (i32.sub (i32.const 0) (i32.const {pins_len})))))
    (memory.copy (local.get $ptr) (i32.const 1024) (i32.const {pins_len}))
    (i32.const {pins_len}))
  (func (export "digital_eval") (param $in i32) (param $in_len i32) (param $out i32) (param $out_len i32) (result i32)
    (local $a i64) (local $b i64)
    (local.set $a (i64.load (local.get $in)))
    (local.set $b (i64.load (i32.add (local.get $in) (i32.const 8))))
    {eval_body}
    (i32.const 0))
  {hdl}
)"#,
        pins = wat_escape(&pins),
        vhdl = wat_escape(&vhdl),
        verilog = wat_escape(&verilog),
    )
}

/// Builds a WAT plugin whose `digital_eval` body is supplied verbatim.
fn custom_eval_wat(name: &str, eval_body: &str, extra_funcs: &str, memory_pages: u32) -> String {
    let pins = gate_pins(name);
    let pins_len = pins.len();
    format!(
        r#"(module
  (memory (export "memory") {memory_pages})
  (global $heap (mut i32) (i32.const 32768))
  (data (i32.const 1024) "{pins}")
  (func (export "digital_abi_version") (result i32) (i32.const 1))
  (func (export "digital_alloc") (param $size i32) (result i32)
    (local $ptr i32)
    (local.set $ptr (global.get $heap))
    (global.set $heap (i32.add (local.get $ptr) (local.get $size)))
    (local.get $ptr))
  (func (export "digital_pins") (param $ptr i32) (param $cap i32) (result i32)
    (if (i32.lt_s (local.get $cap) (i32.const {pins_len}))
      (then (return (i32.sub (i32.const 0) (i32.const {pins_len})))))
    (memory.copy (local.get $ptr) (i32.const 1024) (i32.const {pins_len}))
    (i32.const {pins_len}))
  {extra_funcs}
  (func (export "digital_eval") (param $in i32) (param $in_len i32) (param $out i32) (param $out_len i32) (result i32)
    {eval_body})
)"#,
        pins = wat_escape(&pins),
    )
}

fn wasm(wat_src: &str) -> Vec<u8> {
    wat::parse_str(wat_src).unwrap_or_else(|e| panic!("invalid WAT: {e}\n{wat_src}"))
}

fn manifest(name: &str) -> PluginManifest {
    PluginManifest::new(name, "0.1.0", "Digital-RS", 1).with_description("test plugin")
}

fn empty_caps() -> CapabilitySet {
    CapabilitySet::new()
}

fn load_gate(name: &str, op: &str, config: RuntimeConfig) -> Arc<LoadedPlugin> {
    let wasm = wasm(&gate_wat(name, op, 1, true));
    Arc::new(LoadedPlugin::load(manifest(name), wasm, &empty_caps(), config).expect("load gate"))
}

fn temp_dir(tag: &str) -> PathBuf {
    let unique = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!(
        "digital-plugin-host-{tag}-{}-{unique}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

// ---------------------------------------------------------------------------
// Manifest and hashing
// ---------------------------------------------------------------------------

#[test]
fn sha256_known_vectors() {
    assert_eq!(
        sha256_hex(b""),
        "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
    );
    assert_eq!(
        sha256_hex(b"abc"),
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
}

#[test]
fn manifest_parse_validate_and_roundtrip() {
    let src = r#"
[plugin]
name = "Custom Gate"
version = "0.1.0"
author = "Digital-RS"
description = "demo plugin"
abi = 1
capabilities = ["clock", "net"]
"#;
    let m = parse_manifest(src).unwrap();
    assert_eq!(m.name, "Custom Gate");
    assert_eq!(m.id(), "custom-gate");
    assert_eq!(m.version, "0.1.0");
    assert_eq!(m.author, "Digital-RS");
    assert_eq!(m.description, "demo plugin");
    assert_eq!(m.abi, 1);
    assert!(m.capabilities.contains(Capability::Clock));
    assert!(m.capabilities.contains(Capability::Network));
    assert!(!m.capabilities.contains(Capability::Filesystem));

    let roundtrip = parse_manifest(&m.to_toml()).unwrap();
    assert_eq!(roundtrip, m);

    // Top-level keys without a [plugin] table are accepted too.
    let root = parse_manifest("name = \"Root\"\nversion = \"1.0\"\nabi = 1\n").unwrap();
    assert_eq!(root.name, "Root");
    assert!(root.author.is_empty());
    assert!(root.capabilities.is_empty());

    assert_eq!(
        parse_manifest(
            "[plugin]\nname = \"X\"\nversion = \"1\"\nabi = 1\ncapabilities = [\"gpu\"]\n"
        ),
        Err(ManifestError::UnknownCapability("gpu".into()))
    );
    assert_eq!(
        parse_manifest("[plugin]\nversion = \"1\"\nabi = 1\n"),
        Err(ManifestError::MissingField("name"))
    );
    assert_eq!(
        parse_manifest("[plugin]\nname = \"X\"\nversion = \"1\"\n"),
        Err(ManifestError::MissingField("abi"))
    );
    assert!(matches!(
        parse_manifest("[plugin]\nname = \"../evil\"\nversion = \"1\"\nabi = 1\n"),
        Err(ManifestError::InvalidField { field: "name", .. })
    ));
    assert!(matches!(
        parse_manifest("[plugin]\nname = \"X\"\nversion = \"\"\nabi = 1\n"),
        Err(ManifestError::InvalidField {
            field: "version",
            ..
        })
    ));
    assert!(matches!(
        parse_manifest("[plugin]\nname = \"X\"\nversion = \"1\"\nabi = -1\n"),
        Err(ManifestError::InvalidField { field: "abi", .. })
    ));
    assert!(matches!(
        parse_manifest("not toml = ["),
        Err(ManifestError::Parse(_))
    ));
}

// ---------------------------------------------------------------------------
// Evaluation and HDL templates
// ---------------------------------------------------------------------------

#[test]
fn custom_gate_evaluates_and_provides_hdl_templates() {
    let wasm_bytes = wasm(&gate_wat("CustomAnd", "and", 1, true));
    let loaded = Arc::new(
        LoadedPlugin::load(
            manifest("Custom And"),
            wasm_bytes.clone(),
            &empty_caps(),
            RuntimeConfig::default(),
        )
        .unwrap(),
    );
    assert_eq!(loaded.sha256(), sha256_hex(&wasm_bytes));
    assert_eq!(loaded.spec().name, "CustomAnd");
    assert_eq!(loaded.spec().inputs.len(), 2);
    assert_eq!(loaded.spec().outputs.len(), 1);
    assert_eq!(loaded.spec().inputs[0].name, "a");
    assert_eq!(loaded.spec().outputs[0].bits, 1);

    let mut instance = loaded.instantiate().unwrap();
    assert_eq!(instance.eval(&[0, 0]).unwrap(), vec![0]);
    assert_eq!(instance.eval(&[0, 1]).unwrap(), vec![0]);
    assert_eq!(instance.eval(&[1, 0]).unwrap(), vec![0]);
    assert_eq!(instance.eval(&[1, 1]).unwrap(), vec![1]);
    assert!(matches!(
        instance.eval(&[1]),
        Err(PluginError::InvalidArgument(_))
    ));

    let vhdl = instance.hdl_template(HdlKind::Vhdl).unwrap();
    assert_eq!(vhdl.kind, HdlKind::Vhdl);
    assert!(vhdl.template.contains("entity CustomAnd"));
    let verilog = instance.hdl_template(HdlKind::Verilog).unwrap();
    assert_eq!(verilog.kind, HdlKind::Verilog);
    assert!(verilog.template.contains("module CustomAnd"));
}

#[test]
fn gate_operations_match_truth_tables() {
    for (op, expected) in [
        ("and", [0u64, 0, 0, 1]),
        ("or", [0, 1, 1, 1]),
        ("xor", [0, 1, 1, 0]),
    ] {
        let loaded = load_gate("Gate", op, RuntimeConfig::default());
        let mut instance = loaded.instantiate().unwrap();
        let inputs = [[0u64, 0], [0, 1], [1, 0], [1, 1]];
        for (i, pair) in inputs.iter().enumerate() {
            assert_eq!(
                instance.eval(pair).unwrap(),
                vec![expected[i]],
                "op {op} inputs {pair:?}"
            );
        }
    }
}

#[test]
fn hdl_unsupported_when_export_missing() {
    let wasm_bytes = wasm(&gate_wat("NoHdl", "and", 1, false));
    let loaded = Arc::new(
        LoadedPlugin::load(
            manifest("No HDL"),
            wasm_bytes,
            &empty_caps(),
            RuntimeConfig::default(),
        )
        .unwrap(),
    );
    let mut instance = loaded.instantiate().unwrap();
    assert_eq!(instance.eval(&[1, 1]).unwrap(), vec![1]);
    assert_eq!(
        instance.hdl_template(HdlKind::Vhdl),
        Err(PluginError::HdlUnsupported)
    );
}

// ---------------------------------------------------------------------------
// Sandbox: ABI, capabilities, imports, timeouts, memory
// ---------------------------------------------------------------------------

#[test]
fn abi_mismatch_is_rejected() {
    // Manifest declares ABI 2.
    let wasm_bytes = wasm(&gate_wat("Gate", "and", 1, true));
    let mut m = manifest("Gate");
    m.abi = 2;
    assert_eq!(
        LoadedPlugin::load(m, wasm_bytes, &empty_caps(), RuntimeConfig::default())
            .err()
            .unwrap(),
        PluginError::AbiMismatch {
            expected: 1,
            found: 2
        }
    );

    // Manifest declares ABI 1 but the module reports ABI 2.
    let wasm_bytes = wasm(&gate_wat("Gate", "and", 2, true));
    assert_eq!(
        LoadedPlugin::load(
            manifest("Gate"),
            wasm_bytes,
            &empty_caps(),
            RuntimeConfig::default()
        )
        .err()
        .unwrap(),
        PluginError::AbiMismatch {
            expected: 1,
            found: 2
        }
    );
}

#[test]
fn capability_escalation_is_rejected() {
    let wasm_bytes = wasm(&gate_wat("Net Gate", "and", 1, true));
    let mut m = manifest("Net Gate");
    m.capabilities.insert(Capability::Network);

    // Not granted at all.
    assert_eq!(
        LoadedPlugin::load(
            m.clone(),
            wasm_bytes.clone(),
            &empty_caps(),
            RuntimeConfig::default()
        )
        .err()
        .unwrap(),
        PluginError::CapabilityDenied {
            capability: Capability::Network
        }
    );

    // Only a different capability granted.
    let mut clock_only = CapabilitySet::new();
    clock_only.insert(Capability::Clock);
    assert_eq!(
        LoadedPlugin::load(
            m.clone(),
            wasm_bytes.clone(),
            &clock_only,
            RuntimeConfig::default()
        )
        .err()
        .unwrap(),
        PluginError::CapabilityDenied {
            capability: Capability::Network
        }
    );

    // Missing one of two declared capabilities.
    let mut both = manifest("Net Gate");
    both.capabilities.insert(Capability::Network);
    both.capabilities.insert(Capability::Filesystem);
    let mut net_only = CapabilitySet::new();
    net_only.insert(Capability::Network);
    assert_eq!(
        LoadedPlugin::load(
            both.clone(),
            wasm_bytes.clone(),
            &net_only,
            RuntimeConfig::default()
        )
        .err()
        .unwrap(),
        PluginError::CapabilityDenied {
            capability: Capability::Filesystem
        }
    );
    assert_eq!(
        both.capabilities.missing_from(&net_only),
        vec![Capability::Filesystem]
    );
    assert!(!both.capabilities.is_subset_of(&net_only));

    // Granted: loads and evaluates.
    let mut granted = CapabilitySet::new();
    granted.insert(Capability::Network);
    let loaded =
        Arc::new(LoadedPlugin::load(m, wasm_bytes, &granted, RuntimeConfig::default()).unwrap());
    let mut instance = loaded.instantiate().unwrap();
    assert_eq!(instance.eval(&[1, 1]).unwrap(), vec![1]);
}

#[test]
fn forbidden_imports_are_rejected() {
    let wat_src = r#"(module
  (import "wasi_snapshot_preview1" "fd_write" (func $fd_write (param i32 i32 i32 i32) (result i32)))
  (memory (export "memory") 1)
  (func (export "digital_abi_version") (result i32) (i32.const 1))
)"#;
    let wasm_bytes = wasm(wat_src);
    let mut granted = CapabilitySet::new();
    granted.insert(Capability::Filesystem);
    granted.insert(Capability::Network);
    granted.insert(Capability::Clock);
    assert_eq!(
        LoadedPlugin::load(
            manifest("Importer"),
            wasm_bytes,
            &granted,
            RuntimeConfig::default()
        )
        .err()
        .unwrap(),
        PluginError::UnknownImport {
            module: "wasi_snapshot_preview1".into(),
            name: "fd_write".into()
        }
    );
}

#[test]
fn infinite_loop_is_aborted_by_fuel() {
    let wat_src = custom_eval_wat("Loop", "(loop $l (br $l)) (i32.const 0)", "", 1);
    let wasm_bytes = wasm(&wat_src);
    let config = RuntimeConfig::default()
        .with_fuel(100_000)
        .with_timeout_ms(5_000);
    let loaded =
        Arc::new(LoadedPlugin::load(manifest("Loop"), wasm_bytes, &empty_caps(), config).unwrap());
    let mut instance = loaded.instantiate().unwrap();
    let start = Instant::now();
    let result = instance.eval(&[0, 0]);
    let elapsed = start.elapsed();
    assert_eq!(result, Err(PluginError::Timeout(TimeoutKind::Fuel)));
    assert!(
        elapsed < Duration::from_secs(2),
        "fuel timeout took too long: {elapsed:?}"
    );
}

#[test]
fn call_loop_is_aborted_by_epoch_deadline() {
    let wat_src = custom_eval_wat(
        "Spin",
        "(loop $l (drop (call $spin)) (br $l)) (i32.const 0)",
        "(func $spin (result i32) (i32.const 1))",
        1,
    );
    let wasm_bytes = wasm(&wat_src);
    let config = RuntimeConfig::default()
        .with_fuel(1_000_000_000)
        .with_timeout_ms(20);
    let loaded =
        Arc::new(LoadedPlugin::load(manifest("Spin"), wasm_bytes, &empty_caps(), config).unwrap());
    let mut instance = loaded.instantiate().unwrap();
    let start = Instant::now();
    let result = instance.eval(&[0, 0]);
    let elapsed = start.elapsed();
    assert_eq!(result, Err(PluginError::Timeout(TimeoutKind::Epoch)));
    assert!(
        elapsed >= Duration::from_millis(10),
        "epoch timeout fired too early: {elapsed:?}"
    );
    assert!(
        elapsed < Duration::from_secs(2),
        "epoch timeout took too long: {elapsed:?}"
    );
}

#[test]
fn memory_growth_beyond_limit_is_rejected() {
    let wat_src = custom_eval_wat(
        "Grow",
        "(loop $l (drop (memory.grow (i32.const 1))) (br $l)) (i32.const 0)",
        "",
        1,
    );
    let wasm_bytes = wasm(&wat_src);
    let config = RuntimeConfig::default()
        .with_fuel(10_000_000)
        .with_timeout_ms(5_000)
        .with_memory_limit_bytes(128 * 1024);
    let loaded =
        Arc::new(LoadedPlugin::load(manifest("Grow"), wasm_bytes, &empty_caps(), config).unwrap());
    let mut instance = loaded.instantiate().unwrap();
    let result = instance.eval(&[0, 0]);
    assert!(
        matches!(result, Err(PluginError::MemoryLimit { limit, .. }) if limit == 128 * 1024),
        "unexpected result: {result:?}"
    );
}

#[test]
fn oversized_initial_memory_is_rejected() {
    let wat_src = custom_eval_wat("Big", "(i32.const 0)", "", 100);
    let wasm_bytes = wasm(&wat_src);
    let config = RuntimeConfig::default().with_memory_limit_bytes(1024 * 1024);
    let result = LoadedPlugin::load(manifest("Big"), wasm_bytes, &empty_caps(), config);
    assert!(
        matches!(result, Err(PluginError::MemoryLimit { limit, .. }) if limit == 1024 * 1024),
        "unexpected result: {:?}",
        result.err()
    );
}

#[test]
fn invalid_pin_descriptions_are_rejected() {
    for (name, pins) in [
        (
            "ZeroBits",
            r#"{"name":"Bad","inputs":[{"name":"a","bits":0}],"outputs":[]}"#,
        ),
        (
            "Duplicate",
            r#"{"name":"Bad","inputs":[{"name":"a","bits":1}],"outputs":[{"name":"a","bits":1}]}"#,
        ),
        ("NotJson", "this is not json"),
        ("NoPins", r#"{"name":"Bad","inputs":[],"outputs":[]}"#),
    ] {
        let pins_len = pins.len();
        let wat_src = format!(
            r#"(module
  (memory (export "memory") 1)
  (global $heap (mut i32) (i32.const 32768))
  (data (i32.const 1024) "{pins}")
  (func (export "digital_abi_version") (result i32) (i32.const 1))
  (func (export "digital_alloc") (param $size i32) (result i32)
    (local $ptr i32)
    (local.set $ptr (global.get $heap))
    (global.set $heap (i32.add (local.get $ptr) (local.get $size)))
    (local.get $ptr))
  (func (export "digital_pins") (param $ptr i32) (param $cap i32) (result i32)
    (memory.copy (local.get $ptr) (i32.const 1024) (i32.const {pins_len}))
    (i32.const {pins_len}))
  (func (export "digital_eval") (param i32 i32 i32 i32) (result i32) (i32.const 0))
)"#,
            pins = wat_escape(pins),
        );
        let wasm_bytes = wasm(&wat_src);
        let result = LoadedPlugin::load(
            manifest(name),
            wasm_bytes,
            &empty_caps(),
            RuntimeConfig::default(),
        );
        assert!(
            matches!(result, Err(PluginError::InvalidPins(_))),
            "{name}: unexpected result {:?}",
            result.err()
        );
    }
}

#[test]
fn missing_exports_are_reported() {
    let wat_src = r#"(module
  (memory (export "memory") 1)
  (func (export "digital_abi_version") (result i32) (i32.const 1))
  (func (export "digital_alloc") (param i32) (result i32) (i32.const 1024))
  (func (export "digital_pins") (param i32 i32) (result i32) (i32.const 0))
)"#;
    let wasm_bytes = wasm(wat_src);
    let result = LoadedPlugin::load(
        manifest("Missing"),
        wasm_bytes,
        &empty_caps(),
        RuntimeConfig::default(),
    );
    assert_eq!(
        result.err(),
        Some(PluginError::MissingExport("digital_eval".into()))
    );
}

// ---------------------------------------------------------------------------
// Registry: install / enable / disable / uninstall / hot reload
// ---------------------------------------------------------------------------

#[test]
fn registry_install_enable_disable_uninstall_and_persist() {
    let dir = temp_dir("registry");
    let mut registry = PluginRegistry::open(&dir, RuntimeConfig::default());
    let wasm_bytes = wasm(&gate_wat("CustomAnd", "and", 1, true));
    let m = manifest("Custom And");

    let handle = registry
        .install(m.clone(), wasm_bytes.clone(), empty_caps())
        .unwrap();
    assert_eq!(handle.id(), "custom-and");
    assert_eq!(registry.len(), 1);
    assert_eq!(registry.ids(), vec!["custom-and".to_string()]);
    assert_eq!(handle.sha256(), sha256_hex(&wasm_bytes));
    assert_eq!(handle.eval_once(&[1, 1]).unwrap(), vec![1]);
    assert_eq!(handle.eval_once(&[1, 0]).unwrap(), vec![0]);
    assert_eq!(handle.spec().unwrap().name, "CustomAnd");

    let info = &registry.list()[0];
    assert_eq!(info.id, "custom-and");
    assert_eq!(info.name, "Custom And");
    assert_eq!(info.version, "0.1.0");
    assert_eq!(info.author, "Digital-RS");
    assert_eq!(info.abi, 1);
    assert!(info.enabled);
    assert_eq!(info.sha256, sha256_hex(&wasm_bytes));
    assert_eq!(info.element.as_ref().unwrap().name, "CustomAnd");

    // Duplicate install is rejected.
    assert_eq!(
        registry
            .install(m.clone(), wasm_bytes.clone(), empty_caps())
            .err(),
        Some(PluginError::AlreadyInstalled("custom-and".into()))
    );

    // Disable: handles report Disabled and element lookup skips the plugin.
    registry.disable("custom-and").unwrap();
    assert!(!handle.is_enabled());
    assert_eq!(
        handle.instantiate().err(),
        Some(PluginError::Disabled("custom-and".into()))
    );
    assert_eq!(
        handle.eval_once(&[1, 1]).err(),
        Some(PluginError::Disabled("custom-and".into()))
    );
    assert!(registry.find_element("CustomAnd").is_none());

    // Enable again.
    registry.enable("custom-and").unwrap();
    assert!(handle.is_enabled());
    assert_eq!(handle.eval_once(&[1, 1]).unwrap(), vec![1]);
    assert!(registry.find_element("CustomAnd").is_some());

    // Reopen from disk: plugin, state and SHA-256 survive.
    let reopened = PluginRegistry::open(&dir, RuntimeConfig::default());
    assert!(reopened.load_errors().is_empty());
    assert_eq!(reopened.len(), 1);
    let reopened_handle = reopened.get("custom-and").unwrap();
    assert!(reopened_handle.is_enabled());
    assert_eq!(reopened_handle.sha256(), sha256_hex(&wasm_bytes));
    assert_eq!(reopened_handle.eval_once(&[1, 0]).unwrap(), vec![0]);
    assert!(dir.join("custom-and").join("plugin.toml").exists());
    assert!(dir.join("custom-and").join("plugin.wasm").exists());
    assert!(dir.join("custom-and").join("state.toml").exists());

    // Uninstall removes the entry and the directory.
    registry.uninstall("custom-and").unwrap();
    assert!(registry.is_empty());
    assert!(!dir.join("custom-and").exists());
    assert_eq!(
        registry.uninstall("custom-and").err(),
        Some(PluginError::NotFound("custom-and".into()))
    );
    assert_eq!(
        handle.instantiate().err(),
        Some(PluginError::Disabled("custom-and".into()))
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn registry_install_from_files_and_dir() {
    let dir = temp_dir("files");
    let src = temp_dir("src");
    std::fs::create_dir_all(&src).unwrap();
    let wasm_bytes = wasm(&gate_wat("FileGate", "or", 1, true));
    let m = manifest("File Gate");
    std::fs::write(src.join("plugin.toml"), m.to_toml()).unwrap();
    std::fs::write(src.join("plugin.wasm"), &wasm_bytes).unwrap();

    let mut registry = PluginRegistry::open(&dir, RuntimeConfig::default());
    let handle = registry
        .install_from_files(
            &src.join("plugin.toml"),
            &src.join("plugin.wasm"),
            empty_caps(),
        )
        .unwrap();
    assert_eq!(handle.eval_once(&[1, 0]).unwrap(), vec![1]);

    let mut registry2 = PluginRegistry::new(RuntimeConfig::default());
    let handle2 = registry2.install_from_dir(&src, empty_caps()).unwrap();
    assert_eq!(handle2.eval_once(&[0, 0]).unwrap(), vec![0]);

    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_dir_all(&src);
}

#[test]
fn registry_capability_grants_and_revocation() {
    let dir = temp_dir("caps");
    let mut registry = PluginRegistry::open(&dir, RuntimeConfig::default());
    let wasm_bytes = wasm(&gate_wat("Net Gate", "and", 1, true));
    let mut m = manifest("Net Gate");
    m.capabilities.insert(Capability::Network);

    // Installing without the declared capability is rejected.
    assert_eq!(
        registry
            .install(m.clone(), wasm_bytes.clone(), empty_caps())
            .err(),
        Some(PluginError::CapabilityDenied {
            capability: Capability::Network
        })
    );
    assert!(registry.is_empty());

    let mut granted = CapabilitySet::new();
    granted.insert(Capability::Network);
    let handle = registry
        .install(m.clone(), wasm_bytes.clone(), granted)
        .unwrap();
    assert_eq!(handle.eval_once(&[1, 1]).unwrap(), vec![1]);

    // Revoking a required capability fails and keeps the old grant.
    assert_eq!(
        registry.revoke("net-gate", [Capability::Network]).err(),
        Some(PluginError::CapabilityDenied {
            capability: Capability::Network
        })
    );
    assert_eq!(handle.eval_once(&[1, 1]).unwrap(), vec![1]);

    // Granting an extra capability succeeds and persists.
    let handle = registry.grant("net-gate", [Capability::Clock]).unwrap();
    let info = &registry.list()[0];
    assert!(info.granted.contains(Capability::Network));
    assert!(info.granted.contains(Capability::Clock));
    assert_eq!(handle.eval_once(&[1, 0]).unwrap(), vec![0]);

    let reopened = PluginRegistry::open(&dir, RuntimeConfig::default());
    let info = &reopened.list()[0];
    assert!(info.granted.contains(Capability::Network));
    assert!(info.granted.contains(Capability::Clock));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn registry_hot_reload_swaps_module_atomically() {
    let dir = temp_dir("reload");
    let mut registry = PluginRegistry::open(&dir, RuntimeConfig::default());
    let and_wasm = wasm(&gate_wat("CustomAnd", "and", 1, true));
    let or_wasm = wasm(&gate_wat("CustomAnd", "or", 1, true));
    let xor_wasm = wasm(&gate_wat("CustomAnd", "xor", 1, true));
    let handle = registry
        .install(manifest("Custom And"), and_wasm.clone(), empty_caps())
        .unwrap();
    let old_sha = handle.sha256();
    assert_eq!(handle.eval_once(&[1, 0]).unwrap(), vec![0]);

    // An instance created before the reload keeps the old revision.
    let mut old_instance = handle.instantiate().unwrap();

    // Hot reload with new bytes.
    let handle2 = registry
        .replace_wasm("custom-and", or_wasm.clone())
        .unwrap();
    assert_eq!(handle2.sha256(), sha256_hex(&or_wasm));
    assert_ne!(handle2.sha256(), old_sha);
    assert_eq!(handle.eval_once(&[1, 0]).unwrap(), vec![1]);
    assert_eq!(handle.eval_once(&[0, 0]).unwrap(), vec![0]);
    assert_eq!(old_instance.eval(&[1, 0]).unwrap(), vec![0]);

    // Reload from disk after replacing plugin.wasm.
    let wasm_path = dir.join("custom-and").join("plugin.wasm");
    std::fs::write(&wasm_path, &xor_wasm).unwrap();
    let handle3 = registry.reload("custom-and").unwrap();
    assert_eq!(handle3.sha256(), sha256_hex(&xor_wasm));
    assert_eq!(handle.eval_once(&[1, 1]).unwrap(), vec![0]);
    assert_eq!(handle.eval_once(&[1, 0]).unwrap(), vec![1]);

    // A failed reload keeps the previous revision active.
    std::fs::write(&wasm_path, b"not a wasm module").unwrap();
    assert!(matches!(
        registry.reload("custom-and"),
        Err(PluginError::InvalidModule(_))
    ));
    assert_eq!(handle.eval_once(&[1, 0]).unwrap(), vec![1]);

    // Repeated hot reloads stay stable.
    for i in 0..10 {
        let next = if i % 2 == 0 { &and_wasm } else { &or_wasm };
        let h = registry.replace_wasm("custom-and", next.clone()).unwrap();
        assert_eq!(h.sha256(), sha256_hex(next));
        assert_eq!(h.eval_once(&[1, 1]).unwrap(), vec![1]);
    }
    let _ = std::fs::remove_dir_all(&dir);
}

// ---------------------------------------------------------------------------
// digital-core node integration
// ---------------------------------------------------------------------------

#[test]
fn plugin_node_participates_in_model_simulation() {
    let mut registry = PluginRegistry::new(RuntimeConfig::default());
    let handle = registry
        .install(
            manifest("Custom And"),
            wasm(&gate_wat("CustomAnd", "and", 1, true)),
            empty_caps(),
        )
        .unwrap();

    let mut model = Model::new();
    let a = model.new_signal("a", 1);
    let b = model.new_signal("b", 1);
    let y = model.new_signal("y", 1);
    let node = PluginNode::new(&handle, vec![a, b], vec![y]).unwrap();
    assert_eq!(node.spec().name, "CustomAnd");
    model.add_node(&[a, b], Box::new(node));
    model.init_noise(false);

    model.drive(a, 1, 0).unwrap();
    model.drive(b, 1, 0).unwrap();
    model.do_step();
    assert_eq!(model.signals[y].value, 1);

    model.drive(b, 0, 0).unwrap();
    model.do_step();
    assert_eq!(model.signals[y].value, 0);

    model.drive(a, 0, 0).unwrap();
    model.drive(b, 1, 0).unwrap();
    model.do_step();
    assert_eq!(model.signals[y].value, 0);
}

#[test]
fn plugin_node_records_errors_and_keeps_model_running() {
    let mut registry = PluginRegistry::new(
        RuntimeConfig::default()
            .with_fuel(100_000)
            .with_timeout_ms(5_000),
    );
    let handle = registry
        .install(
            manifest("Loop"),
            wasm(&custom_eval_wat(
                "Loop",
                "(loop $l (br $l)) (i32.const 0)",
                "",
                1,
            )),
            empty_caps(),
        )
        .unwrap();

    let mut model = Model::new();
    let a = model.new_signal("a", 1);
    let b = model.new_signal("b", 1);
    let y = model.new_signal("y", 1);
    let node = PluginNode::new(&handle, vec![a, b], vec![y]).unwrap();
    let errors = node.errors();
    model.add_node(&[a, b], Box::new(node));
    model.init_noise(false);

    model.drive(a, 1, 0).unwrap();
    model.drive(b, 1, 0).unwrap();
    model.do_step();
    assert_eq!(model.signals[y].value, 0);
    assert!(model.is_running());
    let log = errors.lock().unwrap();
    assert!(!log.is_empty());
    let last = log.last().unwrap();
    assert!(last.contains("timed out"), "unexpected error: {last}");
}

#[test]
fn plugin_node_rejects_wrong_pin_count() {
    let mut registry = PluginRegistry::new(RuntimeConfig::default());
    let handle = registry
        .install(
            manifest("Custom And"),
            wasm(&gate_wat("CustomAnd", "and", 1, true)),
            empty_caps(),
        )
        .unwrap();
    let mut model = Model::new();
    let a = model.new_signal("a", 1);
    let y = model.new_signal("y", 1);
    assert!(matches!(
        PluginNode::new(&handle, vec![a], vec![y]),
        Err(PluginError::InvalidArgument(_))
    ));
}

#[test]
fn runtime_config_defaults_are_sane() {
    let config = RuntimeConfig::default();
    assert_eq!(config.fuel, DEFAULT_FUEL);
    assert_eq!(config.timeout_ms, DEFAULT_TIMEOUT_MS);
    assert_eq!(config.memory_limit_bytes, DEFAULT_MEMORY_LIMIT_BYTES);
    let custom = RuntimeConfig::new(10, 20, 30);
    assert_eq!(
        (custom.fuel, custom.timeout_ms, custom.memory_limit_bytes),
        (10, 20, 30)
    );
    assert_eq!(custom.clone().with_fuel(1).fuel, 1);
    assert_eq!(custom.clone().with_timeout_ms(2).timeout_ms, 2);
    assert_eq!(custom.with_memory_limit_bytes(3).memory_limit_bytes, 3);
}

#[test]
fn plugin_handle_manifest_and_paths() {
    let dir = temp_dir("handle");
    let mut registry = PluginRegistry::open(&dir, RuntimeConfig::default());
    let wasm_bytes = wasm(&gate_wat("CustomAnd", "and", 1, true));
    let handle = registry
        .install(manifest("Custom And"), wasm_bytes, empty_caps())
        .unwrap();
    assert_eq!(handle.manifest().name, "Custom And");
    assert_eq!(handle.manifest().id(), "custom-and");
    assert_eq!(handle.id(), "custom-and");
    assert_eq!(registry.dir().unwrap(), dir.as_path());
    assert_eq!(registry.config().fuel, DEFAULT_FUEL);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn load_manifest_from_file() {
    let dir = temp_dir("manifest");
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("plugin.toml");
    let m = manifest("File Manifest");
    std::fs::write(&path, m.to_toml()).unwrap();
    let loaded = load_manifest(&path).unwrap();
    assert_eq!(loaded, m);
    assert!(matches!(
        load_manifest(&dir.join("missing.toml")),
        Err(ManifestError::Io(_))
    ));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn registry_skips_invalid_plugin_directories() {
    let dir = temp_dir("invalid");
    let bad = dir.join("broken");
    std::fs::create_dir_all(&bad).unwrap();
    std::fs::write(bad.join("plugin.toml"), "not valid toml = [").unwrap();
    std::fs::write(bad.join("plugin.wasm"), b"junk").unwrap();
    let registry = PluginRegistry::open(&dir, RuntimeConfig::default());
    assert!(registry.is_empty());
    assert_eq!(registry.load_errors().len(), 1);
    assert_eq!(registry.load_errors()[0].0, "broken");
    let _ = std::fs::remove_dir_all(&dir);
}
