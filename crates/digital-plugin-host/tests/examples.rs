//! Build and load tests for the official example plugins (COMP-13 / EXT-06).
//!
//! The examples are shipped as WAT sources under `plugins/<id>/`; these tests
//! compile them with the dev-dependency `wat`, install them into a registry
//! and exercise them both directly and as `digital-core` model nodes.

use digital_core::model::Model;
use digital_plugin_host::examples::{EXAMPLES, ExamplePlugin, example};
use digital_plugin_host::{
    CapabilitySet, HdlKind, PluginError, PluginManifest, PluginNode, PluginRegistry, RuntimeConfig,
    parse_manifest,
};
use std::path::PathBuf;

fn build(example: &ExamplePlugin) -> (PluginManifest, Vec<u8>) {
    let manifest = parse_manifest(example.manifest_toml)
        .unwrap_or_else(|e| panic!("{}: invalid manifest: {e}", example.id));
    let wasm = wat::parse_str(example.wat)
        .unwrap_or_else(|e| panic!("{}: invalid WAT: {e}\n{}", example.id, example.wat));
    (manifest, wasm)
}

fn registry_with_examples() -> PluginRegistry {
    let mut registry = PluginRegistry::new(RuntimeConfig::default());
    for example in EXAMPLES {
        let (manifest, wasm) = build(example);
        registry
            .install(manifest, wasm, CapabilitySet::new())
            .unwrap_or_else(|e| panic!("{}: install failed: {e}", example.id));
    }
    registry
}

fn temp_dir(tag: &str) -> PathBuf {
    let unique = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!(
        "digital-plugin-host-examples-{tag}-{}-{unique}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

#[test]
fn example_lookup_and_manifests() {
    assert_eq!(EXAMPLES.len(), 2);
    assert_eq!(example("and-gate").map(|e| e.name), Some("AND Gate"));
    assert_eq!(example("counter").map(|e| e.name), Some("Counter"));
    assert!(example("missing").is_none());

    for example in EXAMPLES {
        let manifest =
            parse_manifest(example.manifest_toml).unwrap_or_else(|e| panic!("{}: {e}", example.id));
        assert_eq!(manifest.id(), example.id);
        assert_eq!(manifest.name, example.name);
        assert_eq!(manifest.abi, 1);
        assert!(manifest.capabilities.is_empty());
        assert!(!manifest.version.is_empty());
        assert!(!manifest.author.is_empty());
    }
}

#[test]
fn and_gate_example_evaluates_and_provides_hdl_templates() {
    let registry = registry_with_examples();
    let handle = registry.get("and-gate").expect("and-gate installed");
    let spec = handle.spec().unwrap();
    assert_eq!(spec.name, "AndGate");
    assert_eq!(spec.inputs.len(), 2);
    assert_eq!(spec.outputs.len(), 1);
    assert_eq!(spec.inputs[0].name, "a");
    assert_eq!(spec.inputs[1].name, "b");
    assert_eq!(spec.outputs[0].name, "y");

    for (a, b, expected) in [(0, 0, 0), (0, 1, 0), (1, 0, 0), (1, 1, 1)] {
        assert_eq!(
            handle.eval_once(&[a, b]).unwrap(),
            vec![expected],
            "a={a} b={b}"
        );
    }

    let vhdl = handle.hdl_template(HdlKind::Vhdl).unwrap();
    assert!(
        vhdl.template.contains("entity AndGate is"),
        "{}",
        vhdl.template
    );
    assert!(vhdl.template.contains("y <= a and b;"), "{}", vhdl.template);
    let verilog = handle.hdl_template(HdlKind::Verilog).unwrap();
    assert!(
        verilog.template.contains("module AndGate"),
        "{}",
        verilog.template
    );
    assert!(
        verilog.template.contains("assign y = a & b;"),
        "{}",
        verilog.template
    );
}

#[test]
fn counter_example_counts_rising_edges_and_wraps() {
    let registry = registry_with_examples();
    let handle = registry.get("counter").expect("counter installed");
    let spec = handle.spec().unwrap();
    assert_eq!(spec.name, "Counter");
    assert_eq!(spec.inputs.len(), 3);
    assert_eq!(spec.outputs.len(), 1);
    assert_eq!(spec.outputs[0].bits, 8);

    let mut instance = handle.instantiate().unwrap();
    // clk, en, rst
    assert_eq!(instance.eval(&[0, 1, 0]).unwrap(), vec![0]);
    assert_eq!(instance.eval(&[1, 1, 0]).unwrap(), vec![1]);
    // Holding clk high does not count again.
    assert_eq!(instance.eval(&[1, 1, 0]).unwrap(), vec![1]);
    assert_eq!(instance.eval(&[0, 1, 0]).unwrap(), vec![1]);
    assert_eq!(instance.eval(&[1, 1, 0]).unwrap(), vec![2]);
    // Enable low: rising edge does not increment.
    assert_eq!(instance.eval(&[0, 0, 0]).unwrap(), vec![2]);
    assert_eq!(instance.eval(&[1, 0, 0]).unwrap(), vec![2]);
    // Reset has priority on a rising edge.
    assert_eq!(instance.eval(&[0, 1, 1]).unwrap(), vec![2]);
    assert_eq!(instance.eval(&[1, 1, 1]).unwrap(), vec![0]);
    // Wrap around after 255.
    for expected in 1..=255u64 {
        assert_eq!(instance.eval(&[0, 1, 0]).unwrap(), vec![expected - 1]);
        assert_eq!(instance.eval(&[1, 1, 0]).unwrap(), vec![expected]);
    }
    assert_eq!(instance.eval(&[0, 1, 0]).unwrap(), vec![255]);
    assert_eq!(instance.eval(&[1, 1, 0]).unwrap(), vec![0]);
}

#[test]
fn counter_example_has_no_hdl_template() {
    let registry = registry_with_examples();
    let handle = registry.get("counter").unwrap();
    assert_eq!(
        handle.hdl_template(HdlKind::Vhdl).unwrap_err(),
        PluginError::HdlUnsupported
    );
    assert_eq!(
        handle.hdl_template(HdlKind::Verilog).unwrap_err(),
        PluginError::HdlUnsupported
    );
}

#[test]
fn examples_install_from_built_directories() {
    let dir = temp_dir("dist");
    for example in EXAMPLES {
        let (manifest, wasm) = build(example);
        let plugin_dir = dir.join(example.id);
        std::fs::create_dir_all(&plugin_dir).unwrap();
        std::fs::write(plugin_dir.join("plugin.toml"), example.manifest_toml).unwrap();
        std::fs::write(plugin_dir.join("plugin.wasm"), &wasm).unwrap();
        assert_eq!(manifest.id(), example.id);
    }

    let registry = PluginRegistry::open(&dir, RuntimeConfig::default());
    assert!(
        registry.load_errors().is_empty(),
        "{:?}",
        registry.load_errors()
    );
    assert_eq!(registry.len(), 2);
    assert_eq!(registry.ids(), vec!["and-gate", "counter"]);

    let and = registry.find_element("AndGate").expect("AndGate element");
    assert_eq!(and.eval_once(&[1, 1]).unwrap(), vec![1]);
    let counter = registry.find_element("Counter").expect("Counter element");
    assert_eq!(counter.eval_once(&[0, 1, 0]).unwrap(), vec![0]);
    assert_eq!(counter.eval_once(&[1, 1, 0]).unwrap(), vec![1]);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn example_plugins_run_as_model_nodes() {
    let registry = registry_with_examples();

    let and_handle = registry.get("and-gate").unwrap();
    let mut model = Model::new();
    let a = model.new_signal("a", 1);
    let b = model.new_signal("b", 1);
    let y = model.new_signal("y", 1);
    let node = PluginNode::new(&and_handle, vec![a, b], vec![y]).unwrap();
    model.add_node(&[a, b], Box::new(node));
    model.init_noise(false);
    model.drive(a, 1, 0).unwrap();
    model.drive(b, 1, 0).unwrap();
    model.do_step();
    assert_eq!(model.signals[y].value, 1);
    model.drive(b, 0, 0).unwrap();
    model.do_step();
    assert_eq!(model.signals[y].value, 0);

    let counter_handle = registry.get("counter").unwrap();
    let mut model = Model::new();
    let clk = model.new_signal("clk", 1);
    let en = model.new_signal("en", 1);
    let rst = model.new_signal("rst", 1);
    let q = model.new_signal("q", 8);
    let node = PluginNode::new(&counter_handle, vec![clk, en, rst], vec![q]).unwrap();
    model.add_node(&[clk, en, rst], Box::new(node));
    model.init_noise(false);
    model.drive(en, 1, 0).unwrap();
    model.drive(clk, 1, 0).unwrap();
    model.do_step();
    assert_eq!(model.signals[q].value, 1);
    model.drive(clk, 0, 0).unwrap();
    model.do_step();
    model.drive(clk, 1, 0).unwrap();
    model.do_step();
    assert_eq!(model.signals[q].value, 2);
    model.drive(rst, 1, 0).unwrap();
    model.drive(clk, 0, 0).unwrap();
    model.do_step();
    model.drive(clk, 1, 0).unwrap();
    model.do_step();
    assert_eq!(model.signals[q].value, 0);
}
