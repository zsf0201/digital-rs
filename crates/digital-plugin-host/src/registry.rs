//! Plugin installation registry: install / enable / disable / uninstall,
//! capability grants, SHA-256 tracking and hot reload.

use crate::abi::{ElementSpec, HdlKind, HdlTemplate};
use crate::error::{PluginError, PluginResult};
use crate::manifest::{Capability, CapabilitySet, PluginManifest, load_manifest, parse_manifest};
use crate::runtime::{LoadedPlugin, PluginInstance, RuntimeConfig};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, RwLock};

const MANIFEST_FILE: &str = "plugin.toml";
const WASM_FILE: &str = "plugin.wasm";
const STATE_FILE: &str = "state.toml";

#[derive(Clone)]
struct HandleState {
    manifest: PluginManifest,
    loaded: Option<Arc<LoadedPlugin>>,
    sha256: String,
    enabled: bool,
}

/// A handle to an installed plugin.  Clones share the same state, so a hot
/// reload performed through the registry is visible to every existing handle.
#[derive(Clone)]
pub struct PluginHandle {
    id: String,
    state: Arc<RwLock<HandleState>>,
}

impl PluginHandle {
    pub fn id(&self) -> &str {
        &self.id
    }

    pub fn manifest(&self) -> PluginManifest {
        self.state
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .manifest
            .clone()
    }

    pub fn sha256(&self) -> String {
        self.state
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .sha256
            .clone()
    }

    pub fn is_enabled(&self) -> bool {
        self.state.read().unwrap_or_else(|e| e.into_inner()).enabled
    }

    /// Returns the currently loaded plugin, or `Disabled` / `NotFound`.
    pub fn loaded(&self) -> PluginResult<Arc<LoadedPlugin>> {
        let state = self.state.read().unwrap_or_else(|e| e.into_inner());
        if !state.enabled {
            return Err(PluginError::Disabled(self.id.clone()));
        }
        state
            .loaded
            .clone()
            .ok_or_else(|| PluginError::NotFound(self.id.clone()))
    }

    pub fn spec(&self) -> PluginResult<ElementSpec> {
        Ok(self.loaded()?.spec().clone())
    }

    /// Creates a fresh sandboxed instance of the current plugin revision.
    pub fn instantiate(&self) -> PluginResult<PluginInstance> {
        let loaded = self.loaded()?;
        loaded.instantiate()
    }

    /// Convenience helper: instantiate, evaluate once and drop the instance.
    pub fn eval_once(&self, inputs: &[u64]) -> PluginResult<Vec<u64>> {
        let mut instance = self.instantiate()?;
        instance.eval(inputs)
    }

    /// Convenience helper: instantiate and request an HDL template.
    pub fn hdl_template(&self, kind: HdlKind) -> PluginResult<HdlTemplate> {
        let mut instance = self.instantiate()?;
        instance.hdl_template(kind)
    }
}

/// Public metadata of an installed plugin (used by the plugin manager UI).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PluginInfo {
    pub id: String,
    pub name: String,
    pub version: String,
    pub author: String,
    pub description: String,
    pub abi: u32,
    pub sha256: String,
    pub enabled: bool,
    pub capabilities: CapabilitySet,
    pub granted: CapabilitySet,
    pub element: Option<ElementSpec>,
}

struct RegistryEntry {
    handle: PluginHandle,
    granted: CapabilitySet,
    wasm: Vec<u8>,
}

/// Registry of installed plugins.  With a directory it persists each plugin
/// as `<dir>/<id>/{plugin.toml,plugin.wasm,state.toml}`; without one it is
/// purely in-memory.
pub struct PluginRegistry {
    dir: Option<PathBuf>,
    config: RuntimeConfig,
    entries: BTreeMap<String, RegistryEntry>,
    load_errors: Vec<(String, PluginError)>,
}

impl PluginRegistry {
    /// Creates an in-memory registry.
    pub fn new(config: RuntimeConfig) -> Self {
        Self {
            dir: None,
            config,
            entries: BTreeMap::new(),
            load_errors: Vec::new(),
        }
    }

    /// Opens (or creates on first install) a persistent registry directory.
    /// Invalid plugin directories are skipped and reported by
    /// [`PluginRegistry::load_errors`].
    pub fn open(dir: impl Into<PathBuf>, config: RuntimeConfig) -> Self {
        let dir = dir.into();
        let mut registry = Self {
            dir: Some(dir.clone()),
            config,
            entries: BTreeMap::new(),
            load_errors: Vec::new(),
        };
        let Ok(read_dir) = fs::read_dir(&dir) else {
            return registry;
        };
        let mut paths: Vec<PathBuf> = read_dir
            .filter_map(|entry| entry.ok().map(|e| e.path()))
            .collect();
        paths.sort();
        for path in paths {
            if !path.is_dir() {
                continue;
            }
            let Some(id) = path
                .file_name()
                .and_then(|n| n.to_str())
                .map(str::to_string)
            else {
                continue;
            };
            if let Err(error) = registry.load_dir_entry(&path, &id) {
                registry.load_errors.push((id, error));
            }
        }
        registry
    }

    pub fn dir(&self) -> Option<&Path> {
        self.dir.as_deref()
    }

    pub fn config(&self) -> &RuntimeConfig {
        &self.config
    }

    pub fn load_errors(&self) -> &[(String, PluginError)] {
        &self.load_errors
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn ids(&self) -> Vec<String> {
        self.entries.keys().cloned().collect()
    }

    pub fn get(&self, id: &str) -> Option<PluginHandle> {
        self.entries.get(id).map(|e| e.handle.clone())
    }

    pub fn is_enabled(&self, id: &str) -> bool {
        self.entries
            .get(id)
            .map(|e| e.handle.is_enabled())
            .unwrap_or(false)
    }

    pub fn list(&self) -> Vec<PluginInfo> {
        self.entries
            .iter()
            .map(|(id, entry)| {
                let state = entry.handle.state.read().unwrap_or_else(|e| e.into_inner());
                PluginInfo {
                    id: id.clone(),
                    name: state.manifest.name.clone(),
                    version: state.manifest.version.clone(),
                    author: state.manifest.author.clone(),
                    description: state.manifest.description.clone(),
                    abi: state.manifest.abi,
                    sha256: state.sha256.clone(),
                    enabled: state.enabled,
                    capabilities: state.manifest.capabilities.clone(),
                    granted: entry.granted.clone(),
                    element: state.loaded.as_ref().map(|l| l.spec().clone()),
                }
            })
            .collect()
    }

    /// Finds an enabled plugin whose element description matches `name`.
    pub fn find_element(&self, name: &str) -> Option<PluginHandle> {
        for entry in self.entries.values() {
            let state = entry.handle.state.read().unwrap_or_else(|e| e.into_inner());
            if state.enabled
                && state
                    .loaded
                    .as_ref()
                    .is_some_and(|loaded| loaded.spec().name == name)
            {
                return Some(entry.handle.clone());
            }
        }
        None
    }

    /// Installs a plugin from a parsed manifest and wasm bytes.
    pub fn install(
        &mut self,
        manifest: PluginManifest,
        wasm: Vec<u8>,
        granted: CapabilitySet,
    ) -> PluginResult<PluginHandle> {
        let id = manifest.id();
        if self.entries.contains_key(&id) {
            return Err(PluginError::AlreadyInstalled(id));
        }
        let loaded = Arc::new(LoadedPlugin::load(
            manifest.clone(),
            wasm.clone(),
            &granted,
            self.config.clone(),
        )?);
        let sha256 = loaded.sha256().to_string();
        if let Some(dir) = &self.dir {
            write_plugin_files(dir, &id, &manifest, &wasm, true, &granted)?;
        }
        let handle = PluginHandle {
            id: id.clone(),
            state: Arc::new(RwLock::new(HandleState {
                manifest,
                loaded: Some(loaded),
                sha256,
                enabled: true,
            })),
        };
        self.entries.insert(
            id,
            RegistryEntry {
                handle: handle.clone(),
                granted,
                wasm,
            },
        );
        Ok(handle)
    }

    /// Installs a plugin from a `plugin.toml` and a `.wasm` file.
    pub fn install_from_files(
        &mut self,
        manifest_path: &Path,
        wasm_path: &Path,
        granted: CapabilitySet,
    ) -> PluginResult<PluginHandle> {
        let manifest = load_manifest(manifest_path)?;
        let wasm = fs::read(wasm_path)
            .map_err(|e| PluginError::Io(format!("{}: {e}", wasm_path.display())))?;
        self.install(manifest, wasm, granted)
    }

    /// Installs a plugin from a directory containing `plugin.toml` and
    /// `plugin.wasm`.
    pub fn install_from_dir(
        &mut self,
        plugin_dir: &Path,
        granted: CapabilitySet,
    ) -> PluginResult<PluginHandle> {
        self.install_from_files(
            &plugin_dir.join(MANIFEST_FILE),
            &plugin_dir.join(WASM_FILE),
            granted,
        )
    }

    pub fn enable(&mut self, id: &str) -> PluginResult<()> {
        let entry = self
            .entries
            .get(id)
            .ok_or_else(|| PluginError::NotFound(id.to_string()))?;
        let needs_load = entry
            .handle
            .state
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .loaded
            .is_none();
        if needs_load {
            let manifest = entry.handle.manifest();
            let loaded = Arc::new(LoadedPlugin::load(
                manifest,
                entry.wasm.clone(),
                &entry.granted,
                self.config.clone(),
            )?);
            let mut state = entry
                .handle
                .state
                .write()
                .unwrap_or_else(|e| e.into_inner());
            state.sha256 = loaded.sha256().to_string();
            state.loaded = Some(loaded);
        }
        {
            let mut state = entry
                .handle
                .state
                .write()
                .unwrap_or_else(|e| e.into_inner());
            state.enabled = true;
        }
        if let Some(dir) = &self.dir {
            write_state(&dir.join(id), true, &entry.granted)?;
        }
        Ok(())
    }

    pub fn disable(&mut self, id: &str) -> PluginResult<()> {
        let entry = self
            .entries
            .get(id)
            .ok_or_else(|| PluginError::NotFound(id.to_string()))?;
        {
            let mut state = entry
                .handle
                .state
                .write()
                .unwrap_or_else(|e| e.into_inner());
            state.enabled = false;
        }
        if let Some(dir) = &self.dir {
            write_state(&dir.join(id), false, &entry.granted)?;
        }
        Ok(())
    }

    pub fn uninstall(&mut self, id: &str) -> PluginResult<()> {
        if !self.entries.contains_key(id) {
            return Err(PluginError::NotFound(id.to_string()));
        }
        if let Some(dir) = &self.dir {
            let plugin_dir = dir.join(id);
            match fs::remove_dir_all(&plugin_dir) {
                Ok(()) => {}
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(e) => {
                    return Err(PluginError::Io(format!("{}: {e}", plugin_dir.display())));
                }
            }
        }
        let entry = self.entries.remove(id).expect("checked above");
        let mut state = entry
            .handle
            .state
            .write()
            .unwrap_or_else(|e| e.into_inner());
        state.loaded = None;
        state.enabled = false;
        Ok(())
    }

    /// Re-reads `plugin.toml` / `plugin.wasm` from disk and swaps the loaded
    /// module atomically.  On failure the previous revision stays active.
    pub fn reload(&mut self, id: &str) -> PluginResult<PluginHandle> {
        let entry = self
            .entries
            .get(id)
            .ok_or_else(|| PluginError::NotFound(id.to_string()))?;
        let (manifest, wasm) = if let Some(dir) = &self.dir {
            let plugin_dir = dir.join(id);
            let manifest_path = plugin_dir.join(MANIFEST_FILE);
            let wasm_path = plugin_dir.join(WASM_FILE);
            if manifest_path.exists() && wasm_path.exists() {
                let manifest = load_manifest(&manifest_path)?;
                if manifest.id() != id {
                    return Err(PluginError::InvalidArgument(format!(
                        "manifest id `{}` does not match installed id `{id}`",
                        manifest.id()
                    )));
                }
                let wasm = fs::read(&wasm_path)
                    .map_err(|e| PluginError::Io(format!("{}: {e}", wasm_path.display())))?;
                (manifest, wasm)
            } else {
                (entry.handle.manifest(), entry.wasm.clone())
            }
        } else {
            (entry.handle.manifest(), entry.wasm.clone())
        };
        let loaded = Arc::new(LoadedPlugin::load(
            manifest.clone(),
            wasm.clone(),
            &entry.granted,
            self.config.clone(),
        )?);
        let sha256 = loaded.sha256().to_string();
        let entry = self.entries.get_mut(id).expect("checked above");
        entry.wasm = wasm;
        let mut state = entry
            .handle
            .state
            .write()
            .unwrap_or_else(|e| e.into_inner());
        state.manifest = manifest;
        state.loaded = Some(loaded);
        state.sha256 = sha256;
        Ok(entry.handle.clone())
    }

    /// Replaces the wasm bytes of an installed plugin and hot-reloads it.
    pub fn replace_wasm(&mut self, id: &str, wasm: Vec<u8>) -> PluginResult<PluginHandle> {
        let entry = self
            .entries
            .get(id)
            .ok_or_else(|| PluginError::NotFound(id.to_string()))?;
        let manifest = entry.handle.manifest();
        let loaded = Arc::new(LoadedPlugin::load(
            manifest,
            wasm.clone(),
            &entry.granted,
            self.config.clone(),
        )?);
        let sha256 = loaded.sha256().to_string();
        if let Some(dir) = &self.dir {
            let plugin_dir = dir.join(id);
            fs::create_dir_all(&plugin_dir)
                .map_err(|e| PluginError::Io(format!("{}: {e}", plugin_dir.display())))?;
            let wasm_path = plugin_dir.join(WASM_FILE);
            fs::write(&wasm_path, &wasm)
                .map_err(|e| PluginError::Io(format!("{}: {e}", wasm_path.display())))?;
        }
        let entry = self.entries.get_mut(id).expect("checked above");
        entry.wasm = wasm;
        let mut state = entry
            .handle
            .state
            .write()
            .unwrap_or_else(|e| e.into_inner());
        state.loaded = Some(loaded);
        state.sha256 = sha256;
        Ok(entry.handle.clone())
    }

    /// Replaces the granted capability set.  Fails with `CapabilityDenied`
    /// when the manifest requires a capability that is no longer granted.
    pub fn set_granted(&mut self, id: &str, granted: CapabilitySet) -> PluginResult<PluginHandle> {
        let entry = self
            .entries
            .get(id)
            .ok_or_else(|| PluginError::NotFound(id.to_string()))?;
        let manifest = entry.handle.manifest();
        if let Some(capability) = manifest
            .capabilities
            .missing_from(&granted)
            .into_iter()
            .next()
        {
            return Err(PluginError::CapabilityDenied { capability });
        }
        let loaded = Arc::new(LoadedPlugin::load(
            manifest,
            entry.wasm.clone(),
            &granted,
            self.config.clone(),
        )?);
        let sha256 = loaded.sha256().to_string();
        let entry = self.entries.get_mut(id).expect("checked above");
        entry.granted = granted.clone();
        {
            let mut state = entry
                .handle
                .state
                .write()
                .unwrap_or_else(|e| e.into_inner());
            state.loaded = Some(loaded);
            state.sha256 = sha256;
        }
        if let Some(dir) = &self.dir {
            let enabled = entry.handle.is_enabled();
            write_state(&dir.join(id), enabled, &granted)?;
        }
        Ok(entry.handle.clone())
    }

    pub fn grant(
        &mut self,
        id: &str,
        capabilities: impl IntoIterator<Item = Capability>,
    ) -> PluginResult<PluginHandle> {
        let entry = self
            .entries
            .get(id)
            .ok_or_else(|| PluginError::NotFound(id.to_string()))?;
        let mut granted = entry.granted.clone();
        for capability in capabilities {
            granted.insert(capability);
        }
        self.set_granted(id, granted)
    }

    pub fn revoke(
        &mut self,
        id: &str,
        capabilities: impl IntoIterator<Item = Capability>,
    ) -> PluginResult<PluginHandle> {
        let entry = self
            .entries
            .get(id)
            .ok_or_else(|| PluginError::NotFound(id.to_string()))?;
        let mut granted = entry.granted.clone();
        for capability in capabilities {
            granted.remove(capability);
        }
        self.set_granted(id, granted)
    }

    fn load_dir_entry(&mut self, path: &Path, id: &str) -> PluginResult<()> {
        let manifest_path = path.join(MANIFEST_FILE);
        let wasm_path = path.join(WASM_FILE);
        let manifest = load_manifest(&manifest_path)?;
        let wasm = fs::read(&wasm_path)
            .map_err(|e| PluginError::Io(format!("{}: {e}", wasm_path.display())))?;
        let (enabled, granted) = read_state(path)?;
        let loaded = Arc::new(LoadedPlugin::load(
            manifest.clone(),
            wasm.clone(),
            &granted,
            self.config.clone(),
        )?);
        let sha256 = loaded.sha256().to_string();
        let handle = PluginHandle {
            id: id.to_string(),
            state: Arc::new(RwLock::new(HandleState {
                manifest,
                loaded: Some(loaded),
                sha256,
                enabled,
            })),
        };
        self.entries.insert(
            id.to_string(),
            RegistryEntry {
                handle,
                granted,
                wasm,
            },
        );
        Ok(())
    }
}

fn write_plugin_files(
    dir: &Path,
    id: &str,
    manifest: &PluginManifest,
    wasm: &[u8],
    enabled: bool,
    granted: &CapabilitySet,
) -> PluginResult<()> {
    let plugin_dir = dir.join(id);
    fs::create_dir_all(&plugin_dir)
        .map_err(|e| PluginError::Io(format!("{}: {e}", plugin_dir.display())))?;
    let manifest_path = plugin_dir.join(MANIFEST_FILE);
    fs::write(&manifest_path, manifest.to_toml())
        .map_err(|e| PluginError::Io(format!("{}: {e}", manifest_path.display())))?;
    let wasm_path = plugin_dir.join(WASM_FILE);
    fs::write(&wasm_path, wasm)
        .map_err(|e| PluginError::Io(format!("{}: {e}", wasm_path.display())))?;
    write_state(&plugin_dir, enabled, granted)
}

fn write_state(plugin_dir: &Path, enabled: bool, granted: &CapabilitySet) -> PluginResult<()> {
    fs::create_dir_all(plugin_dir)
        .map_err(|e| PluginError::Io(format!("{}: {e}", plugin_dir.display())))?;
    let caps: Vec<String> = granted
        .iter()
        .map(|c| format!("\"{}\"", c.as_str()))
        .collect();
    let content = format!("enabled = {enabled}\ngranted = [{}]\n", caps.join(", "));
    let state_path = plugin_dir.join(STATE_FILE);
    fs::write(&state_path, content)
        .map_err(|e| PluginError::Io(format!("{}: {e}", state_path.display())))
}

fn read_state(plugin_dir: &Path) -> PluginResult<(bool, CapabilitySet)> {
    let state_path = plugin_dir.join(STATE_FILE);
    let source = match fs::read_to_string(&state_path) {
        Ok(source) => source,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return Ok((true, CapabilitySet::new()));
        }
        Err(e) => {
            return Err(PluginError::Io(format!("{}: {e}", state_path.display())));
        }
    };
    let value: toml::Value = source
        .parse()
        .map_err(|e: toml::de::Error| PluginError::Io(format!("{}: {e}", state_path.display())))?;
    let table = value.as_table().ok_or_else(|| {
        PluginError::Io(format!("{}: state must be a table", state_path.display()))
    })?;
    let enabled = table
        .get("enabled")
        .and_then(toml::Value::as_bool)
        .unwrap_or(true);
    let mut granted = CapabilitySet::new();
    if let Some(value) = table.get("granted") {
        let items = value.as_array().ok_or_else(|| {
            PluginError::Io(format!(
                "{}: `granted` must be an array",
                state_path.display()
            ))
        })?;
        for item in items {
            let s = item.as_str().ok_or_else(|| {
                PluginError::Io(format!(
                    "{}: `granted` entries must be strings",
                    state_path.display()
                ))
            })?;
            granted.insert(Capability::parse(s)?);
        }
    }
    Ok((enabled, granted))
}

/// Parses a manifest from a string (re-exported for convenience).
pub fn parse_manifest_str(source: &str) -> PluginResult<PluginManifest> {
    Ok(parse_manifest(source)?)
}
