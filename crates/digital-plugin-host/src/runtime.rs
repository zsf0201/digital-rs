//! Sandboxed wasmi runtime for ABI 1 plugins.
//!
//! Each plugin instance owns a `wasmi::Store` with:
//! - a deterministic fuel budget per host call (`RuntimeConfig::fuel`);
//! - a wall-clock epoch deadline checked at every WASM call boundary
//!   (`RuntimeConfig::timeout_ms`), since wasmi 1.x has no native epoch
//!   interruption;
//! - a linear-memory cap enforced by `StoreLimits` with trap-on-grow-failure
//!   (`RuntimeConfig::memory_limit_bytes`).
//!
//! ABI 1 exposes no host imports, so a plugin cannot perform filesystem,
//! network or clock syscalls at all; any import is rejected at load time.

use crate::abi::*;
use crate::error::{PluginError, PluginResult, TimeoutKind};
use crate::manifest::{CapabilitySet, PluginManifest};
use sha2::{Digest, Sha256};
use std::fmt;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use wasmi::errors::{ErrorKind, HostError, InstantiationError, MemoryError};
use wasmi::{
    CallHook, Config, Engine, Error as WasmiError, Instance, Linker, Memory, Module, Store,
    StoreLimits, StoreLimitsBuilder, TrapCode, TypedFunc, WasmParams, WasmResults,
};

/// Default per-call fuel budget.
pub const DEFAULT_FUEL: u64 = 1_000_000;
/// Default wall-clock timeout per call in milliseconds.
pub const DEFAULT_TIMEOUT_MS: u64 = 100;
/// Default linear-memory limit (64 MiB).
pub const DEFAULT_MEMORY_LIMIT_BYTES: usize = 64 * 1024 * 1024;
/// Calibrated wasmi fuel budget per millisecond of wall-clock timeout.
///
/// wasmi 1.x has no native epoch interruption, so the host enforces the
/// wall-clock deadline by capping the fuel budget to `timeout_ms * FUEL_PER_MS`
/// and checking the deadline when fuel runs out.  The value is deliberately
/// conservative (about 50M fuel/s on the development machine) so a timeout
/// is reached after the requested deadline rather than before it.
pub const FUEL_PER_MS: u64 = 500_000;

/// Sandbox limits applied to every plugin instance.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RuntimeConfig {
    /// Maximum wasmi fuel consumed by one host-invoked call.
    pub fuel: u64,
    /// Wall-clock deadline for one host-invoked call.
    pub timeout_ms: u64,
    /// Maximum linear memory size in bytes.
    pub memory_limit_bytes: usize,
}

impl Default for RuntimeConfig {
    fn default() -> Self {
        Self {
            fuel: DEFAULT_FUEL,
            timeout_ms: DEFAULT_TIMEOUT_MS,
            memory_limit_bytes: DEFAULT_MEMORY_LIMIT_BYTES,
        }
    }
}

impl RuntimeConfig {
    pub fn new(fuel: u64, timeout_ms: u64, memory_limit_bytes: usize) -> Self {
        Self {
            fuel,
            timeout_ms,
            memory_limit_bytes,
        }
    }

    pub fn with_fuel(mut self, fuel: u64) -> Self {
        self.fuel = fuel;
        self
    }

    pub fn with_timeout_ms(mut self, timeout_ms: u64) -> Self {
        self.timeout_ms = timeout_ms;
        self
    }

    pub fn with_memory_limit_bytes(mut self, memory_limit_bytes: usize) -> Self {
        self.memory_limit_bytes = memory_limit_bytes;
        self
    }
}

/// Computes the lowercase hexadecimal SHA-256 digest of `bytes`.
pub fn sha256_hex(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    let digest = hasher.finalize();
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(64);
    for byte in digest {
        out.push(HEX[(byte >> 4) as usize] as char);
        out.push(HEX[(byte & 0x0F) as usize] as char);
    }
    out
}

#[derive(Debug)]
struct EpochState {
    deadline: Instant,
    expired: AtomicBool,
}

impl EpochState {
    fn new(timeout: Duration) -> Self {
        Self {
            deadline: Instant::now() + timeout,
            expired: AtomicBool::new(false),
        }
    }

    fn reset(&mut self, timeout: Duration) {
        self.deadline = Instant::now() + timeout;
        self.expired.store(false, Ordering::SeqCst);
    }

    fn is_expired(&self) -> bool {
        self.expired.load(Ordering::SeqCst) || Instant::now() >= self.deadline
    }
}

#[derive(Debug)]
struct EpochExpired;

impl fmt::Display for EpochExpired {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("plugin epoch deadline exceeded")
    }
}

impl HostError for EpochExpired {}

struct HostState {
    limits: StoreLimits,
    epoch: EpochState,
}

fn effective_fuel(config: &RuntimeConfig) -> u64 {
    config
        .fuel
        .min(config.timeout_ms.saturating_mul(FUEL_PER_MS))
}

fn is_out_of_fuel(error: &WasmiError) -> bool {
    matches!(
        error.kind(),
        ErrorKind::TrapCode(TrapCode::OutOfFuel)
            | ErrorKind::Fuel(_)
            | ErrorKind::Memory(MemoryError::OutOfFuel { .. })
    )
}

fn map_wasmi_error(error: WasmiError, config: &RuntimeConfig) -> PluginError {
    if error.downcast_ref::<EpochExpired>().is_some() {
        return PluginError::Timeout(TimeoutKind::Epoch);
    }
    match error.kind() {
        ErrorKind::TrapCode(TrapCode::OutOfFuel) | ErrorKind::Fuel(_) => {
            PluginError::Timeout(TimeoutKind::Fuel)
        }
        ErrorKind::Memory(MemoryError::OutOfFuel { .. }) => PluginError::Timeout(TimeoutKind::Fuel),
        ErrorKind::TrapCode(TrapCode::GrowthOperationLimited)
        | ErrorKind::Memory(MemoryError::ResourceLimiterDeniedAllocation)
        | ErrorKind::Instantiation(InstantiationError::FailedToInstantiateMemory(
            MemoryError::ResourceLimiterDeniedAllocation,
        )) => PluginError::MemoryLimit {
            limit: config.memory_limit_bytes,
            message: "memory allocation was denied by the resource limiter".into(),
        },
        _ => PluginError::Trap(error.to_string()),
    }
}

fn get_typed<Params, Results>(
    instance: &Instance,
    store: &Store<HostState>,
    name: &str,
) -> PluginResult<TypedFunc<Params, Results>>
where
    Params: WasmParams,
    Results: WasmResults,
{
    if instance.get_export(store, name).is_none() {
        return Err(PluginError::MissingExport(name.to_string()));
    }
    instance
        .get_typed_func::<Params, Results>(store, name)
        .map_err(|e| {
            PluginError::InvalidAbi(format!("export `{name}` has an invalid signature: {e}"))
        })
}

struct RawInstance {
    store: Store<HostState>,
    instance: Instance,
    memory: Memory,
    alloc: TypedFunc<i32, i32>,
    pins: TypedFunc<(i32, i32), i32>,
    eval: TypedFunc<(i32, i32, i32, i32), i32>,
    hdl: Option<TypedFunc<(i32, i32, i32), i32>>,
}

impl RawInstance {
    fn new(engine: &Engine, module: &Module, config: &RuntimeConfig) -> PluginResult<Self> {
        let limits = StoreLimitsBuilder::new()
            .memory_size(config.memory_limit_bytes)
            .trap_on_grow_failure(true)
            .build();
        let mut store = Store::new(
            engine,
            HostState {
                limits,
                epoch: EpochState::new(Duration::from_millis(config.timeout_ms)),
            },
        );
        store.limiter(|state| &mut state.limits);
        store.call_hook(
            |state: &mut HostState, _hook: CallHook| -> Result<(), WasmiError> {
                if state.epoch.is_expired() {
                    Err(WasmiError::host(EpochExpired))
                } else {
                    Ok(())
                }
            },
        );
        store
            .set_fuel(effective_fuel(config))
            .map_err(|e| PluginError::Trap(e.to_string()))?;

        let linker = Linker::<HostState>::new(engine);
        let instance = linker
            .instantiate_and_start(&mut store, module)
            .map_err(|e| map_wasmi_error(e, config))?;

        let memory = instance
            .get_memory(&store, EXPORT_MEMORY)
            .ok_or_else(|| PluginError::MissingExport(EXPORT_MEMORY.to_string()))?;
        let size = memory.data_size(&store);
        if size > config.memory_limit_bytes {
            return Err(PluginError::MemoryLimit {
                limit: config.memory_limit_bytes,
                message: format!("initial memory is {size} bytes"),
            });
        }

        let alloc = get_typed::<i32, i32>(&instance, &store, EXPORT_ALLOC)?;
        let pins = get_typed::<(i32, i32), i32>(&instance, &store, EXPORT_PINS)?;
        let eval = get_typed::<(i32, i32, i32, i32), i32>(&instance, &store, EXPORT_EVAL)?;
        let hdl = if instance.get_export(&store, EXPORT_HDL_TEMPLATE).is_some() {
            Some(get_typed::<(i32, i32, i32), i32>(
                &instance,
                &store,
                EXPORT_HDL_TEMPLATE,
            )?)
        } else {
            None
        };

        Ok(Self {
            store,
            instance,
            memory,
            alloc,
            pins,
            eval,
            hdl,
        })
    }

    fn prepare_call(&mut self, config: &RuntimeConfig) -> PluginResult<()> {
        self.store
            .set_fuel(effective_fuel(config))
            .map_err(|e| PluginError::Trap(e.to_string()))?;
        self.store
            .data_mut()
            .epoch
            .reset(Duration::from_millis(config.timeout_ms));
        Ok(())
    }

    fn map_call_error(&self, error: WasmiError, config: &RuntimeConfig) -> PluginError {
        if is_out_of_fuel(&error) && self.store.data().epoch.is_expired() {
            return PluginError::Timeout(TimeoutKind::Epoch);
        }
        map_wasmi_error(error, config)
    }

    fn check_range(&self, ptr: i32, len: usize) -> PluginResult<usize> {
        if ptr < 0 {
            return Err(PluginError::InvalidAbi(format!("negative pointer {ptr}")));
        }
        let start = ptr as usize;
        let end = start
            .checked_add(len)
            .ok_or_else(|| PluginError::InvalidAbi("pointer overflow".into()))?;
        let size = self.memory.data_size(&self.store);
        if end > size {
            return Err(PluginError::InvalidAbi(format!(
                "memory range {start}..{end} is out of bounds (memory size {size})"
            )));
        }
        Ok(start)
    }

    fn call_alloc(&mut self, size: i32, config: &RuntimeConfig) -> PluginResult<i32> {
        if size < 0 {
            return Err(PluginError::InvalidAbi(format!(
                "negative allocation size {size}"
            )));
        }
        self.prepare_call(config)?;
        let ptr = self
            .alloc
            .call(&mut self.store, size)
            .map_err(|e| self.map_call_error(e, config))?;
        if ptr <= 0 {
            return Err(PluginError::InvalidAbi(format!(
                "digital_alloc({size}) returned {ptr}"
            )));
        }
        Ok(ptr)
    }

    fn call_abi_version(&mut self, config: &RuntimeConfig) -> PluginResult<u32> {
        let func = get_typed::<(), i32>(&self.instance, &self.store, EXPORT_ABI_VERSION)?;
        self.prepare_call(config)?;
        let version = func
            .call(&mut self.store, ())
            .map_err(|e| self.map_call_error(e, config))?;
        if version < 0 {
            return Err(PluginError::InvalidAbi(format!(
                "digital_abi_version returned {version}"
            )));
        }
        Ok(version as u32)
    }

    fn read_pins(&mut self, config: &RuntimeConfig) -> PluginResult<ElementSpec> {
        let mut cap = 4096usize;
        loop {
            let ptr = self.call_alloc(cap as i32, config)?;
            let start = self.check_range(ptr, cap)?;
            self.prepare_call(config)?;
            let n = self
                .pins
                .call(&mut self.store, (ptr, cap as i32))
                .map_err(|e| self.map_call_error(e, config))?;
            if n < 0 {
                let needed = n.unsigned_abs() as usize;
                if needed == 0 || needed > 1024 * 1024 {
                    return Err(PluginError::InvalidPins(format!(
                        "digital_pins requested {needed} bytes"
                    )));
                }
                if needed <= cap {
                    return Err(PluginError::InvalidPins(
                        "digital_pins returned an inconsistent required size".into(),
                    ));
                }
                cap = needed;
                continue;
            }
            let n = n as usize;
            if n == 0 {
                return Err(PluginError::InvalidPins("empty pin description".into()));
            }
            if n > cap {
                cap = n;
                continue;
            }
            let mut buf = vec![0u8; n];
            self.memory
                .read(&self.store, start, &mut buf)
                .map_err(|e| PluginError::InvalidAbi(format!("reading pins failed: {e}")))?;
            return ElementSpec::from_json(&buf);
        }
    }

    fn read_hdl(&mut self, kind: HdlKind, config: &RuntimeConfig) -> PluginResult<String> {
        let Some(func) = self.hdl else {
            return Err(PluginError::HdlUnsupported);
        };
        let cap = 64 * 1024usize;
        let ptr = self.call_alloc(cap as i32, config)?;
        let start = self.check_range(ptr, cap)?;
        self.prepare_call(config)?;
        let n = func
            .call(&mut self.store, (kind.code(), ptr, cap as i32))
            .map_err(|e| self.map_call_error(e, config))?;
        if n == HDL_UNSUPPORTED || n == 0 {
            return Err(PluginError::HdlUnsupported);
        }
        if n < 0 {
            return Err(PluginError::InvalidAbi(format!(
                "digital_hdl_template returned {n}"
            )));
        }
        let n = n as usize;
        if n > cap {
            return Err(PluginError::InvalidAbi(format!(
                "HDL template of {n} bytes exceeds the {cap} byte buffer"
            )));
        }
        let mut buf = vec![0u8; n];
        self.memory
            .read(&self.store, start, &mut buf)
            .map_err(|e| PluginError::InvalidAbi(format!("reading HDL template failed: {e}")))?;
        String::from_utf8(buf)
            .map_err(|e| PluginError::InvalidAbi(format!("HDL template is not UTF-8: {e}")))
    }

    fn eval(
        &mut self,
        in_ptr: i32,
        inputs: &[u64],
        out_ptr: i32,
        outputs: usize,
        config: &RuntimeConfig,
    ) -> PluginResult<Vec<u64>> {
        let in_start = self.check_range(in_ptr, inputs.len() * 8)?;
        let out_start = self.check_range(out_ptr, outputs * 8)?;
        for (i, value) in inputs.iter().enumerate() {
            self.memory
                .write(&mut self.store, in_start + i * 8, &value.to_le_bytes())
                .map_err(|e| PluginError::InvalidAbi(format!("writing inputs failed: {e}")))?;
        }
        let zeros = [0u8; 8];
        for i in 0..outputs {
            self.memory
                .write(&mut self.store, out_start + i * 8, &zeros)
                .map_err(|e| PluginError::InvalidAbi(format!("clearing outputs failed: {e}")))?;
        }
        self.prepare_call(config)?;
        let code = self
            .eval
            .call(
                &mut self.store,
                (in_ptr, inputs.len() as i32, out_ptr, outputs as i32),
            )
            .map_err(|e| self.map_call_error(e, config))?;
        if code != 0 {
            return Err(PluginError::EvalFailed(code));
        }
        if self.store.data().epoch.is_expired() {
            return Err(PluginError::Timeout(TimeoutKind::Epoch));
        }
        let mut result = Vec::with_capacity(outputs);
        for i in 0..outputs {
            let mut buf = [0u8; 8];
            self.memory
                .read(&self.store, out_start + i * 8, &mut buf)
                .map_err(|e| PluginError::InvalidAbi(format!("reading outputs failed: {e}")))?;
            result.push(u64::from_le_bytes(buf));
        }
        Ok(result)
    }
}

/// A validated, compiled plugin.  Cloning the `Arc` is cheap; each
/// [`PluginInstance`] gets its own `Store` and linear memory.
pub struct LoadedPlugin {
    manifest: PluginManifest,
    wasm: Vec<u8>,
    sha256: String,
    spec: ElementSpec,
    engine: Engine,
    module: Module,
    config: RuntimeConfig,
}

impl LoadedPlugin {
    /// Validates the manifest, capabilities and module, then probes the
    /// plugin's ABI version and pin description.
    pub fn load(
        manifest: PluginManifest,
        wasm: Vec<u8>,
        granted: &CapabilitySet,
        config: RuntimeConfig,
    ) -> PluginResult<Self> {
        manifest.validate()?;
        if manifest.abi != ABI_VERSION {
            return Err(PluginError::AbiMismatch {
                expected: ABI_VERSION,
                found: manifest.abi,
            });
        }
        if let Some(capability) = manifest
            .capabilities
            .missing_from(granted)
            .into_iter()
            .next()
        {
            return Err(PluginError::CapabilityDenied { capability });
        }

        let sha256 = sha256_hex(&wasm);
        let mut engine_config = Config::default();
        engine_config.consume_fuel(true);
        let engine = Engine::new(&engine_config);
        let module =
            Module::new(&engine, &wasm).map_err(|e| PluginError::InvalidModule(e.to_string()))?;

        if let Some(import) = module.imports().next() {
            return Err(PluginError::UnknownImport {
                module: import.module().to_string(),
                name: import.name().to_string(),
            });
        }

        let mut raw = RawInstance::new(&engine, &module, &config)?;
        let version = raw.call_abi_version(&config)?;
        if version != ABI_VERSION {
            return Err(PluginError::AbiMismatch {
                expected: ABI_VERSION,
                found: version,
            });
        }
        let spec = raw.read_pins(&config)?;

        Ok(Self {
            manifest,
            wasm,
            sha256,
            spec,
            engine,
            module,
            config,
        })
    }

    pub fn manifest(&self) -> &PluginManifest {
        &self.manifest
    }

    pub fn wasm(&self) -> &[u8] {
        &self.wasm
    }

    pub fn sha256(&self) -> &str {
        &self.sha256
    }

    pub fn spec(&self) -> &ElementSpec {
        &self.spec
    }

    pub fn config(&self) -> &RuntimeConfig {
        &self.config
    }

    /// Creates a fresh sandboxed instance of this plugin.
    pub fn instantiate(self: &Arc<Self>) -> PluginResult<PluginInstance> {
        PluginInstance::new(self.clone())
    }
}

/// One sandboxed plugin instance with its own linear memory and fuel/epoch
/// state.
pub struct PluginInstance {
    loaded: Arc<LoadedPlugin>,
    raw: RawInstance,
    in_ptr: i32,
    out_ptr: i32,
}

impl PluginInstance {
    pub fn new(loaded: Arc<LoadedPlugin>) -> PluginResult<Self> {
        let config = &loaded.config;
        let mut raw = RawInstance::new(&loaded.engine, &loaded.module, config)?;
        let version = raw.call_abi_version(config)?;
        if version != ABI_VERSION {
            return Err(PluginError::AbiMismatch {
                expected: ABI_VERSION,
                found: version,
            });
        }
        let spec = raw.read_pins(config)?;
        if spec != loaded.spec {
            return Err(PluginError::InvalidPins(
                "pin description changed between instantiations".into(),
            ));
        }
        let in_ptr = if spec.inputs.is_empty() {
            0
        } else {
            raw.call_alloc((spec.inputs.len() * 8) as i32, config)?
        };
        let out_ptr = if spec.outputs.is_empty() {
            0
        } else {
            raw.call_alloc((spec.outputs.len() * 8) as i32, config)?
        };
        if !spec.inputs.is_empty() {
            raw.check_range(in_ptr, spec.inputs.len() * 8)?;
        }
        if !spec.outputs.is_empty() {
            raw.check_range(out_ptr, spec.outputs.len() * 8)?;
        }
        Ok(Self {
            loaded,
            raw,
            in_ptr,
            out_ptr,
        })
    }

    pub fn spec(&self) -> &ElementSpec {
        &self.loaded.spec
    }

    pub fn manifest(&self) -> &PluginManifest {
        &self.loaded.manifest
    }

    pub fn sha256(&self) -> &str {
        &self.loaded.sha256
    }

    pub fn config(&self) -> &RuntimeConfig {
        &self.loaded.config
    }

    /// Evaluates the plugin element.  `inputs` must contain one value per
    /// input pin; the returned vector contains one value per output pin.
    pub fn eval(&mut self, inputs: &[u64]) -> PluginResult<Vec<u64>> {
        if inputs.len() != self.loaded.spec.inputs.len() {
            return Err(PluginError::InvalidArgument(format!(
                "expected {} input values, got {}",
                self.loaded.spec.inputs.len(),
                inputs.len()
            )));
        }
        self.raw.eval(
            self.in_ptr,
            inputs,
            self.out_ptr,
            self.loaded.spec.outputs.len(),
            &self.loaded.config,
        )
    }

    /// Requests an HDL template (`VHDL` or `Verilog`) from the plugin.
    pub fn hdl_template(&mut self, kind: HdlKind) -> PluginResult<HdlTemplate> {
        let template = self.raw.read_hdl(kind, &self.loaded.config)?;
        Ok(HdlTemplate::new(kind, template))
    }
}
