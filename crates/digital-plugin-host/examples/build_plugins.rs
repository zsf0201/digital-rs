//! Builds the official example plugins from their WAT sources.
//!
//! Usage:
//!   cargo run -p digital-plugin-host --example build_plugins -- [OUT_DIR]
//!
//! Writes `<OUT_DIR>/<id>/{plugin.toml,plugin.wasm}` for every example in
//! [`digital_plugin_host::EXAMPLES`] and validates each module by loading it
//! in the sandbox before writing it out.  `OUT_DIR` defaults to `plugins-dist`.

use digital_plugin_host::examples::EXAMPLES;
use digital_plugin_host::{CapabilitySet, LoadedPlugin, RuntimeConfig, parse_manifest};
use std::path::PathBuf;

fn main() {
    let out = std::env::args()
        .nth(1)
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("plugins-dist"));
    for example in EXAMPLES {
        let manifest = parse_manifest(example.manifest_toml)
            .unwrap_or_else(|e| panic!("{}: invalid manifest: {e}", example.id));
        let wasm = wat::parse_str(example.wat)
            .unwrap_or_else(|e| panic!("{}: invalid WAT: {e}", example.id));
        LoadedPlugin::load(
            manifest.clone(),
            wasm.clone(),
            &CapabilitySet::new(),
            RuntimeConfig::default(),
        )
        .unwrap_or_else(|e| panic!("{}: failed to load: {e}", example.id));
        let dir = out.join(example.id);
        std::fs::create_dir_all(&dir).unwrap_or_else(|e| panic!("{}: {e}", dir.display()));
        std::fs::write(dir.join("plugin.toml"), example.manifest_toml)
            .unwrap_or_else(|e| panic!("{}: {e}", dir.display()));
        std::fs::write(dir.join("plugin.wasm"), &wasm)
            .unwrap_or_else(|e| panic!("{}: {e}", dir.display()));
        println!(
            "built {} ({}) -> {}",
            example.id,
            manifest.name,
            dir.display()
        );
    }
}
