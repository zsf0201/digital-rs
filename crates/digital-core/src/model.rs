//! Event-driven simulation kernel.
//!
//! Semantics follow `de.neemann.digital.core.Model` / `ObservableValue`:
//! - every node stores its inputs, `read()` snapshots them and `write()`
//!   publishes outputs (two-phase micro step, like the Java implementation);
//! - changes mark observer nodes dirty for the next micro step (each node at
//!   most once per step counter);
//! - `do_step()` loops micro steps until stable, with optional random order
//!   ("noise") and oscillation detection;
//! - multiple drivers / pull resistors on one net are resolved by a `Bus`
//!   that recalculates synchronously when a driver changes; a conflicting
//!   drive is reported once the model is stable (`BurnException` semantics).

use crate::bits::Value;
use std::fmt;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

pub type SignalId = usize;
pub type NodeId = usize;
pub type BusId = usize;

/// Metadata of a model input / output / test output (Java `Signal` wrapper).
#[derive(Clone, Debug)]
pub struct SignalRef {
    pub id: SignalId,
    pub name: String,
    pub bits: u32,
    pub pin_number: Option<String>,
    /// For bidirectional inputs: the value read back from the net.
    pub reader: Option<SignalId>,
    /// True for switches that act as an input.
    pub switch: bool,
}

/// Metadata of a clock (Java `Clock`).
#[derive(Clone, Debug)]
pub struct ClockRef {
    pub id: SignalId,
    pub label: String,
    pub pin_number: Option<String>,
    pub frequency: u32,
    pub run_real_time: bool,
}

/// Async sequential clock metadata (Java `AsyncSeq` / `Model.asyncInfos`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AsyncInfo {
    /// Clock frequency in Hz; `0` when `run_real_time` is false (Java
    /// `AsyncSeq.getFrequency()`).
    pub frequency: u32,
    /// Whether the `runRealTime` attribute was set.
    pub run_real_time: bool,
}

/// A `Break` element registered on the model (Java `core.wiring.Break`).
///
/// `cycles` is the timeout in clock cycles (Java `Keys.CYCLES`, default
/// `100000`); `run_to_break*` reports an error after `cycles * 2` half cycles
/// without a rising edge on `input`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BreakRef {
    /// Signal observed for a rising edge (the `brk` input pin).
    pub input: SignalId,
    /// Break point label used in status and timeout messages.
    pub label: String,
    /// Timeout cycles (`0` means the first check times out).
    pub cycles: u32,
    /// Disabled breaks are not registered on the model (Java
    /// `Model.addBreak` only adds enabled breaks).
    pub enabled: bool,
}

/// Result of [`Model::run_to_break`] / [`Model::run_to_break_micro`]
/// (Java `Model.BreakInfo`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BreakInfo {
    /// Number of half cycles (detector checks) needed to reach the break.
    pub steps: u32,
    /// Label of the reached break point (`None` on timeout).
    pub label: Option<String>,
    /// Whether the timeout expired before a break was detected.
    pub timeout: bool,
}

impl BreakInfo {
    /// Java `BreakInfo.getSteps`.
    pub fn steps(&self) -> u32 {
        self.steps
    }

    /// Java `BreakInfo.getLabel`.
    pub fn label(&self) -> Option<&str> {
        self.label.as_deref()
    }

    /// Java `BreakInfo.isTimeout`.
    pub fn is_timeout(&self) -> bool {
        self.timeout
    }
}

/// Snapshot of one global named value (Java `GlobalValues` +
/// `ObservableValue`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GlobalValue {
    /// Registered name (e.g. a `Probe` label).
    pub name: String,
    /// Model that published the value.
    pub model_id: u64,
    /// Model signal backing the value.
    pub signal: SignalId,
    /// Signal bit width.
    pub bits: u32,
    /// Raw value with high-Z bits cleared.
    pub value: u64,
    /// High-Z mask.
    pub high_z: u64,
}

impl GlobalValue {
    /// Value with high-Z bits cleared (Java `ObservableValue.getValue()` is
    /// approximated by [`GlobalValue::get_value`]).
    pub fn value_high_z_zero(&self) -> u64 {
        self.value
    }

    /// Whether any bit is high-Z.
    pub fn is_high_z(&self) -> bool {
        self.high_z != 0
    }

    /// Java `ObservableValue.getValue()`: high-Z bits are replaced by a
    /// stable pseudo-random pattern.
    pub fn get_value(&self) -> u64 {
        if self.high_z == 0 {
            self.value
        } else {
            self.value | (mix64(self.value ^ 0x9E37_79B9_7F4A_7C15) & self.high_z)
        }
    }
}

/// Listener notified when a model publishes a global value (Java
/// `GlobalValues.GlobalValueListener`).
pub trait GlobalValueListener: Send {
    /// Called once per registered value (Java `valueCreated`).
    fn value_created(&mut self, name: &str, value: &GlobalValue);
}

/// Process-wide registry of global named values (Java `GlobalValues`
/// singleton). Used by the FSM view to follow the active state and by
/// expressions / `P` programming to read named probe values.
#[derive(Default)]
pub struct GlobalValues {
    values: Vec<GlobalValue>,
    listeners: Vec<(u64, Box<dyn GlobalValueListener>)>,
    next_listener_id: u64,
}

impl GlobalValues {
    pub fn new() -> Self {
        Self::default()
    }

    /// Registers a value and notifies all listeners (Java
    /// `GlobalValues.register`).
    pub fn register(&mut self, value: GlobalValue) {
        self.update(value.clone());
        for (_, listener) in &mut self.listeners {
            listener.value_created(&value.name, &value);
        }
    }

    /// Updates an existing value (or inserts it) without notifying listeners.
    pub fn update(&mut self, value: GlobalValue) {
        if let Some(existing) = self
            .values
            .iter_mut()
            .find(|v| v.model_id == value.model_id && v.name == value.name)
        {
            *existing = value;
        } else {
            self.values.push(value);
        }
    }

    /// Adds a listener and returns its id for [`GlobalValues::remove_listener`].
    pub fn add_listener(&mut self, listener: Box<dyn GlobalValueListener>) -> u64 {
        let id = self.next_listener_id;
        self.next_listener_id = self.next_listener_id.wrapping_add(1);
        self.listeners.push((id, listener));
        id
    }

    /// Removes a listener by id.
    pub fn remove_listener(&mut self, id: u64) -> bool {
        let before = self.listeners.len();
        self.listeners.retain(|(lid, _)| *lid != id);
        self.listeners.len() != before
    }

    /// Returns the value registered under `name` (first match).
    pub fn get(&self, name: &str) -> Option<&GlobalValue> {
        self.values.iter().find(|v| v.name == name)
    }

    /// Returns the numeric value registered under `name`.
    pub fn value(&self, name: &str) -> Option<u64> {
        self.get(name).map(GlobalValue::get_value)
    }

    /// All registered values.
    pub fn values(&self) -> &[GlobalValue] {
        &self.values
    }

    /// Removes all values (listeners stay registered).
    pub fn clear(&mut self) {
        self.values.clear();
    }

    /// Removes all values published by `model_id`.
    pub fn clear_model(&mut self, model_id: u64) {
        self.values.retain(|v| v.model_id != model_id);
    }
}

static GLOBAL_VALUES: OnceLock<Mutex<GlobalValues>> = OnceLock::new();
static NEXT_MODEL_ID: AtomicU64 = AtomicU64::new(1);

/// The process-wide [`GlobalValues`] registry (Java
/// `GlobalValues.getInstance()`).
pub fn global_values() -> &'static Mutex<GlobalValues> {
    GLOBAL_VALUES.get_or_init(|| Mutex::new(GlobalValues::new()))
}

/// How a named signal can be set by a test initializer (`init X=value;`),
/// mirroring the optional `Signal.Setter` of the Java implementation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SignalSetter {
    /// The signal exists but is read-only (Probe, Out, Clock, ...): Java
    /// returns a `Signal` with a null setter, which is reported as
    /// "not found" by the initializer.
    None,
    /// `In` port: `output::set`, i.e. drive the signal directly.
    Drive,
    /// A node registered a probe signal with a setter callback
    /// (`Register`, `D_FF`, `Counter`, ...).
    Node(NodeId),
}

/// One named signal registered on the model (Java `Model.signals` list).
/// Kept in registration order because `Model.getSignalSetter(name)` returns
/// the setter of the first matching signal (which may be read-only).
#[derive(Clone, Debug)]
pub struct SignalRegistration {
    pub name: String,
    pub id: SignalId,
    pub setter: SignalSetter,
    /// Java `Signal.isShowInGraph`: whether the signal appears in the
    /// measurement graph (`addValueToGraph` attribute, SIM-07).
    pub show_in_graph: bool,
}

/// A `Reset` element: its output is cleared to `invert_out` once the model
/// has stabilized during `init()` (Java `Model.resets` / `Reset.clearReset`).
#[derive(Clone, Debug)]
pub struct ResetRef {
    pub id: SignalId,
    pub invert_out: bool,
}

fn normalize_signal_name(name: &str) -> String {
    name.trim().replace(' ', "_")
}

/// A simulation level error (Java `NodeException` / `BurnException` / `PinException`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CoreError {
    pub message: String,
}

impl CoreError {
    pub fn new(message: impl Into<String>) -> Self {
        CoreError {
            message: message.into(),
        }
    }
}

impl fmt::Display for CoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for CoreError {}

pub type CoreResult<T> = Result<T, CoreError>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pull {
    None,
    PullUp,
    PullDown,
    Both,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BurnState {
    Ok,
    Burn,
    Both,
}

/// One observable value (Java `ObservableValue`).
#[derive(Clone, Debug)]
pub struct Signal {
    pub name: String,
    pub bits: u32,
    pub value: u64,
    pub high_z: u64,
    pub mask: u64,
    pub is_constant: bool,
    pub pull: Pull,
    pub bidirectional: bool,
    pub pin_number: Option<String>,
    pub test_output: bool,
    pub show_in_graph: bool,
    pub is_clock: bool,
    pub observers: Vec<NodeId>,
    pub bus: Option<BusId>,
}

impl Signal {
    pub fn new(name: impl Into<String>, bits: u32) -> Self {
        let mask = crate::bits::mask(bits);
        Signal {
            name: name.into(),
            bits,
            value: 0,
            high_z: 0,
            mask,
            is_constant: false,
            pull: Pull::None,
            bidirectional: false,
            pin_number: None,
            test_output: false,
            show_in_graph: true,
            is_clock: false,
            observers: Vec::new(),
            bus: None,
        }
    }

    pub fn constant(mut self) -> Self {
        self.is_constant = true;
        self
    }

    pub fn mask(&self) -> u64 {
        self.mask
    }

    /// Applies value/high-Z with Java `ObservableValue.set` change detection.
    /// Returns true if the effective value changed.
    fn apply(&mut self, value: u64, high_z: u64) -> CoreResult<bool> {
        let value = value & self.mask;
        let high_z = high_z & self.mask;
        if high_z != self.high_z || ((!high_z & (value ^ self.value)) != 0) {
            if self.is_constant {
                return Err(CoreError::new("tried to modify a constant value!"));
            }
            self.high_z = high_z;
            self.value = value & !high_z;
            Ok(true)
        } else {
            Ok(false)
        }
    }

    /// Public variant of [`Signal::apply`] for node-owned probe setters
    /// (Java `ObservableValue.set(value, highZ)` called from a `Signal.Setter`).
    pub fn set_value_hz(&mut self, value: u64, high_z: u64) -> CoreResult<bool> {
        self.apply(value, high_z)
    }

    pub fn value_high_z_zero(&self) -> u64 {
        self.value
    }

    pub fn high_z(&self) -> u64 {
        self.high_z
    }

    pub fn is_high_z(&self) -> bool {
        self.high_z != 0
    }

    /// Java `ObservableValue.getValue()`: high-Z bits are replaced by random
    /// bits. We use a stable pseudo-random mix so runs remain reproducible.
    pub fn get_value(&self) -> u64 {
        if self.high_z == 0 {
            self.value
        } else {
            self.value | (mix64(self.value ^ 0x9E37_79B9_7F4A_7C15) & self.high_z)
        }
    }

    pub fn get_bool(&self) -> bool {
        self.get_value() != 0
    }

    pub fn snapshot(&self) -> Value {
        Value::from_parts(self.get_value(), self.high_z, self.bits)
    }
}

fn mix64(mut x: u64) -> u64 {
    x ^= x >> 30;
    x = x.wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x ^= x >> 27;
    x = x.wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^ (x >> 31)
}

/// SplitMix64 PRNG used for deterministic noise mode (SUP-02).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SplitMix64 {
    state: u64,
}

impl SplitMix64 {
    pub const fn new(seed: u64) -> Self {
        Self { state: seed }
    }

    pub fn next_u64(&mut self) -> u64 {
        self.state = self.state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        mix64(self.state)
    }

    pub fn state(&self) -> u64 {
        self.state
    }
}

/// Last-value summary of one signal in an [`OscillationReport`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SignalValueSummary {
    pub signal: SignalId,
    pub name: String,
    pub bits: u32,
    pub value: u64,
    pub high_z: u64,
    pub formatted: String,
}

/// Structured oscillation diagnosis attached to the model when
/// `Logic seems to oscillate.` is raised (SUP-02).
///
/// The default error message and detection threshold are unchanged; this
/// report is additional information for the GUI / diagnostics.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OscillationReport {
    /// Configured oscillation detection threshold (micro steps).
    pub detection_counter: u32,
    /// Number of micro steps observed during the collecting phase.
    pub samples: u32,
    /// Smallest state repetition period (in micro steps) found in the tail
    /// of the collecting window, if any.
    pub period: Option<u32>,
    /// Stable ring members: intersection of the per-period active-node
    /// unions (denoised); without a detected period, nodes active in every
    /// collecting step.
    pub cycle_nodes: Vec<NodeId>,
    /// Union of all nodes active during the collecting phase (the original
    /// `oscillatingNodes` set).
    pub oscillating_nodes: Vec<NodeId>,
    /// Nodes that joined the active set after the first collecting step and
    /// stayed active until detection (monotonically growing membership).
    pub growing_nodes: Vec<NodeId>,
    /// Signals whose values changed monotonically (strictly increasing or
    /// decreasing) during the collecting phase.
    pub monotonic_signals: Vec<SignalId>,
    /// Last value of every signal observed by the oscillating nodes.
    pub last_values: Vec<SignalValueSummary>,
}

#[derive(Clone, Debug)]
struct MonoTracker {
    prev_value: u64,
    prev_high_z: u64,
    up: bool,
    down: bool,
    changes: u32,
}

impl MonoTracker {
    fn new(value: u64, high_z: u64) -> Self {
        Self {
            prev_value: value,
            prev_high_z: high_z,
            up: true,
            down: true,
            changes: 0,
        }
    }

    fn observe(&mut self, value: u64, high_z: u64) {
        if value == self.prev_value && high_z == self.prev_high_z {
            return;
        }
        self.changes += 1;
        if high_z != self.prev_high_z {
            self.up = false;
            self.down = false;
        } else if value > self.prev_value {
            self.down = false;
        } else if value < self.prev_value {
            self.up = false;
        } else {
            self.up = false;
            self.down = false;
        }
        self.prev_value = value;
        self.prev_high_z = high_z;
    }

    fn is_monotonic(&self) -> bool {
        self.changes >= 2 && (self.up || self.down)
    }
}

/// Java `Model.BreakDetector`: detects a rising edge on a break input and
/// enforces the `Cycles` timeout.
#[derive(Clone, Debug)]
struct BreakDetector {
    input: SignalId,
    label: String,
    count: u32,
    last_in: bool,
    c: u32,
}

impl BreakDetector {
    fn new(b: &BreakRef, signals: &[Signal]) -> Self {
        Self {
            input: b.input,
            label: b.label.clone(),
            count: b.cycles.saturating_mul(2),
            last_in: signals.get(b.input).is_some_and(Signal::get_bool),
            c: 0,
        }
    }

    fn detected(&mut self, signals: &[Signal]) -> CoreResult<bool> {
        self.c = self.c.saturating_add(1);
        if self.c >= self.count {
            return Err(CoreError::new(format!(
                "No break detected after {} cycles at break point '{}'.\n        Possibly the number of timeout cycles in the break component should be increased.",
                self.c, self.label
            )));
        }
        let akt_in = signals.get(self.input).is_some_and(Signal::get_bool);
        let hit = !self.last_in && akt_in;
        self.last_in = akt_in;
        Ok(hit)
    }

    fn create_info(&self) -> BreakInfo {
        BreakInfo {
            steps: self.c,
            label: Some(self.label.clone()),
            timeout: false,
        }
    }
}

/// A bus resolves several outputs connected to the same net.
#[derive(Clone, Debug)]
pub struct Bus {
    pub bits: u32,
    pub drivers: Vec<SignalId>,
    pub out: SignalId,
    pub resistor: Pull,
    pub burn: BurnState,
    added_version: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ModelState {
    Building,
    Initializing,
    Running,
    Closed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ModelEventType {
    Started,
    Closed,
    Step,
    MicroStep,
    CheckBurn,
    ErrorOccurred,
}

/// A simulation node (Java `Node`).
///
/// `read` must only read inputs and cache values; `write` must only publish
/// outputs via [`WriteCtx`].
pub trait Node {
    fn read(&mut self, signals: &[Signal]) -> CoreResult<()>;
    fn write(&mut self, signals: &mut [Signal], ctx: &mut WriteCtx) -> CoreResult<()>;
    fn has_state(&self) -> bool {
        false
    }
    /// Whether the model should call [`Node::check_stable`] when all pending
    /// updates are done (Java `ModelEvent.STEP` checks).
    fn wants_stable_check(&self) -> bool {
        false
    }
    /// Called when the model is stable; used for deferred burn/error checks
    /// (short circuits, invalid transmission gate control states).
    fn check_stable(&mut self) -> CoreResult<()> {
        Ok(())
    }

    /// Java `ProgramMemory.isProgramMemory`: whether `program(...)` may
    /// replace this node's memory contents.
    fn is_program_memory(&self) -> bool {
        false
    }

    /// Java `ProgramMemory.setProgramMemory(DataField)` / `DataField.setDataFrom`.
    fn set_program_memory(&mut self, _data: &[u64]) {}

    /// Java `RAMInterface.getLabel()`: `Some(label)` for RAM-like nodes that
    /// can be addressed by `memory <label>(addr) = value;` initializers.
    fn ram_label(&self) -> Option<&str> {
        None
    }

    /// Java `RAMInterface.getMemory().setData(addr, value)`.
    fn set_ram_word(&mut self, _addr: usize, _value: u64) {}

    /// Java `Signal.Setter.set(value, highZ)` for probe signals
    /// (`valueIsProbe` on `Register`, `D_FF`, `Counter`, ...). The node
    /// updates its internal state and publishes its outputs through
    /// [`Signal::set_value_hz`]; the returned signal ids are the changed
    /// outputs whose observers are notified by the model.
    fn set_probe_value(
        &mut self,
        _signals: &mut [Signal],
        _value: u64,
        _high_z: u64,
    ) -> CoreResult<Vec<SignalId>> {
        Ok(Vec::new())
    }
}

/// Collected output writes of the current micro step.
pub struct WriteCtx {
    step: u32,
    changed: Vec<SignalId>,
    retrigger: bool,
    stop_requested: bool,
}

impl WriteCtx {
    /// Requests the model to close after the current micro step (`Stop`
    /// element, Java `Model.close()`).
    pub fn request_stop(&mut self) {
        self.stop_requested = true;
    }

    pub fn set_raw(
        &mut self,
        signals: &mut [Signal],
        id: SignalId,
        value: u64,
        high_z: u64,
    ) -> CoreResult<()> {
        if signals[id].apply(value, high_z)? {
            self.changed.push(id);
        }
        Ok(())
    }

    pub fn set(&mut self, signals: &mut [Signal], id: SignalId, value: u64) -> CoreResult<()> {
        self.set_raw(signals, id, value, 0)
    }

    pub fn set_value(
        &mut self,
        signals: &mut [Signal],
        id: SignalId,
        value: u64,
    ) -> CoreResult<()> {
        self.set(signals, id, value)
    }

    pub fn set_high_z(&mut self, signals: &mut [Signal], id: SignalId) -> CoreResult<()> {
        self.set_raw(signals, id, 0, u64::MAX)
    }

    pub fn set_bool(&mut self, signals: &mut [Signal], id: SignalId, v: bool) -> CoreResult<()> {
        self.set(signals, id, if v { 1 } else { 0 })
    }

    pub fn step(&self) -> u32 {
        self.step
    }

    /// Java `Node.hasChanged()` inside `writeOutputs`: schedules this node
    /// for the next micro step even when no external input changed (Delay).
    pub fn retrigger(&mut self) {
        self.retrigger = true;
    }
}

/// The model (Java `Model`): owns signals, nodes and buses.
/// One Java `Statistics` row contribution: a model node's class simple name and
/// its `Countable` metadata (zeros when the node is not countable).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StatsEntry {
    pub name: String,
    pub data_bits: u32,
    pub inputs: u32,
    pub addr_bits: u32,
}

impl StatsEntry {
    pub fn countable(name: &str, data_bits: u32, inputs: u32, addr_bits: u32) -> Self {
        Self {
            name: name.to_string(),
            data_bits,
            inputs,
            addr_bits,
        }
    }

    pub fn plain(name: &str) -> Self {
        Self::countable(name, 0, 0, 0)
    }
}

/// Runtime handle of a `ScopeTrigger` element (SIM-07).
///
/// The node sets `triggered` and bumps `count` whenever the configured clock
/// edge occurs; the GUI polls the handle to open the measurement graph.
#[derive(Clone, Debug)]
pub struct ScopeTriggerHandle {
    pub label: String,
    pub trigger: String,
    pub triggered: Arc<AtomicBool>,
    pub count: Arc<AtomicUsize>,
}

impl ScopeTriggerHandle {
    pub fn new(label: impl Into<String>, trigger: impl Into<String>) -> Self {
        Self {
            label: label.into(),
            trigger: trigger.into(),
            triggered: Arc::new(AtomicBool::new(false)),
            count: Arc::new(AtomicUsize::new(0)),
        }
    }

    /// True once the trigger edge has occurred (sticky until [`Self::clear`]).
    pub fn is_triggered(&self) -> bool {
        self.triggered.load(Ordering::Relaxed)
    }

    /// Number of trigger edges seen so far.
    pub fn count(&self) -> usize {
        self.count.load(Ordering::Relaxed)
    }

    /// Clears the sticky trigger flag.
    pub fn clear(&self) {
        self.triggered.store(false, Ordering::Relaxed);
    }
}

pub struct Model {
    pub signals: Vec<Signal>,
    nodes: Vec<Option<Box<dyn Node>>>,
    node_version: Vec<u32>,
    stable_nodes: Vec<NodeId>,
    next: Vec<NodeId>,
    act: Vec<NodeId>,
    pub buses: Vec<Bus>,
    bus_checks: Vec<BusId>,
    bus_version: u64,
    pub step_counter: u32,
    state: ModelState,
    pub oscillation_detection_counter: u32,
    pub inputs: Vec<SignalRef>,
    pub outputs: Vec<SignalRef>,
    pub test_outputs: Vec<SignalRef>,
    pub clocks: Vec<ClockRef>,
    /// Async sequential clock info (`AsyncSeq` element), if present.
    pub async_info: Option<AsyncInfo>,
    /// Java `Model.asyncMode`: set when an `AsyncSeq` element is present.
    pub async_mode: bool,
    /// All named signals in registration order (Java `Model.signals`).
    pub registered_signals: Vec<SignalRegistration>,
    /// Java `Statistics` node contributions recorded while building.
    pub stats_entries: Vec<StatsEntry>,
    /// `Reset` elements whose output is released after the first init step.
    pub resets: Vec<ResetRef>,
    /// Enabled `Break` elements (Java `Model.breaks`).
    pub breaks: Vec<BreakRef>,
    /// `ScopeTrigger` elements registered while building (SIM-07).
    pub scope_triggers: Vec<ScopeTriggerHandle>,
    /// `Button` elements mapped to keyboard keys (`mapToKey`, COMP-08):
    /// (key label, output signal).
    pub button_keys: Vec<(String, SignalId)>,
    br_val: Option<Vec<BreakDetector>>,
    /// Java `Model.recoverFromOscillation`: use noise during the oscillation
    /// collecting phase to try to break the loop.
    pub recover_from_oscillation: bool,
    oscillation_recovered: bool,
    /// Java `Model.allowGlobalValues`: publish probe values to
    /// [`global_values`].
    pub allow_global_values: bool,
    global_value_refs: Vec<(String, SignalId)>,
    /// Optional micro-step cap per `do_step` (`0` = unlimited).
    pub max_step_count: u32,
    /// Unique id of this model instance (used by [`GlobalValues`]).
    pub model_id: u64,
    error: Option<CoreError>,
    error_event: bool,
    rng_state: u64,
    pub closed_event: bool,
    /// Optional noise seed (SUP-02): when set, shuffling is reproducible.
    pub noise_seed: Option<u64>,
    noise_rng: Option<SplitMix64>,
    oscillation_report: Option<OscillationReport>,
}

impl Default for Model {
    fn default() -> Self {
        Self::new()
    }
}

impl Model {
    pub fn new() -> Self {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos() as u64)
            .unwrap_or(0x1234_5678_9ABC_DEF0);
        Model {
            signals: Vec::new(),
            nodes: Vec::new(),
            node_version: Vec::new(),
            stable_nodes: Vec::new(),
            next: Vec::new(),
            act: Vec::new(),
            buses: Vec::new(),
            bus_checks: Vec::new(),
            bus_version: 0,
            step_counter: 0,
            state: ModelState::Building,
            oscillation_detection_counter: 1000,
            inputs: Vec::new(),
            outputs: Vec::new(),
            test_outputs: Vec::new(),
            clocks: Vec::new(),
            async_info: None,
            async_mode: false,
            registered_signals: Vec::new(),
            stats_entries: Vec::new(),
            resets: Vec::new(),
            breaks: Vec::new(),
            br_val: None,
            recover_from_oscillation: false,
            oscillation_recovered: false,
            allow_global_values: false,
            global_value_refs: Vec::new(),
            max_step_count: 0,
            model_id: NEXT_MODEL_ID.fetch_add(1, Ordering::Relaxed),
            error: None,
            error_event: false,
            rng_state: nanos | 1,
            closed_event: false,
            noise_seed: None,
            noise_rng: None,
            oscillation_report: None,
            scope_triggers: Vec::new(),
            button_keys: Vec::new(),
        }
    }

    /// Enables deterministic noise mode (SUP-02): when `Some(seed)`, node
    /// shuffling uses SplitMix64 seeded with `seed`, so repeated runs with
    /// the same seed are identical. `None` restores the default unseeded
    /// behaviour (the original implementation).
    pub fn set_noise_seed(&mut self, seed: Option<u64>) -> &mut Self {
        self.noise_seed = seed;
        self.noise_rng = seed.map(SplitMix64::new);
        self
    }

    /// The configured deterministic noise seed, if any.
    pub fn noise_seed(&self) -> Option<u64> {
        self.noise_seed
    }

    /// Structured diagnosis of the last oscillation error, if any.
    pub fn oscillation_report(&self) -> Option<&OscillationReport> {
        self.oscillation_report.as_ref()
    }

    /// Takes the structured oscillation diagnosis out of the model.
    pub fn take_oscillation_report(&mut self) -> Option<OscillationReport> {
        self.oscillation_report.take()
    }

    pub fn add_signal(&mut self, sig: Signal) -> SignalId {
        let id = self.signals.len();
        self.signals.push(sig);
        id
    }

    /// Creates a plain `ObservableValue`-style signal.
    pub fn new_signal(&mut self, name: &str, bits: u32) -> SignalId {
        self.add_signal(Signal::new(name, bits))
    }

    /// Records one Java `Statistics` node contribution.
    pub fn add_stats(&mut self, entry: StatsEntry) {
        self.stats_entries.push(entry);
    }

    /// Registers a node and subscribes it to the given input signals.
    pub fn add_node(&mut self, inputs: &[SignalId], node: Box<dyn Node>) -> NodeId {
        let id = self.nodes.len();
        if node.wants_stable_check() {
            self.stable_nodes.push(id);
        }
        self.nodes.push(Some(node));
        self.node_version.push(0);
        for &i in inputs {
            let obs = &mut self.signals[i].observers;
            if !obs.contains(&id) {
                obs.push(id);
            }
        }
        id
    }

    pub fn start_node(&mut self, node: Box<dyn Node>) -> NodeId {
        self.add_node(&[], node)
    }

    /// Adds an entry to the named signal list (Java `Model.signals`).
    pub fn register_signal(&mut self, id: SignalId, name: &str, setter: SignalSetter) -> bool {
        let name = normalize_signal_name(name);
        if name.is_empty() {
            return false;
        }
        self.registered_signals.push(SignalRegistration {
            name,
            id,
            setter,
            show_in_graph: true,
        });
        true
    }

    /// Java `Signal.setShowInGraph`: excludes a signal from the measurement
    /// graph when `addValueToGraph` is false.
    pub fn set_show_in_graph(&mut self, id: SignalId, show: bool) {
        for reg in &mut self.registered_signals {
            if reg.id == id {
                reg.show_in_graph = show;
            }
        }
    }

    /// Registers an input signal (Java `Model.addInput`, ignores empty names).
    /// The `In` element passes `output::set` as setter, so test initializers
    /// may set input signals by name.
    pub fn add_input(&mut self, id: SignalId, name: &str, pin_number: Option<String>) {
        let name = normalize_signal_name(name);
        if name.is_empty() {
            return;
        }
        self.register_signal(id, &name, SignalSetter::Drive);
        self.add_input_ref(SignalRef {
            id,
            name,
            bits: self.signals[id].bits,
            pin_number,
            reader: None,
            switch: false,
        });
    }

    pub fn add_input_ref(&mut self, r: SignalRef) {
        if !self.inputs.iter().any(|x| x.id == r.id) {
            self.inputs.push(r);
        }
    }

    /// Registers an output (Java `Model.addOutput`: also a test output).
    pub fn add_output(&mut self, id: SignalId, name: &str, pin_number: Option<String>) {
        let name = normalize_signal_name(name);
        if name.is_empty() {
            return;
        }
        self.register_signal(id, &name, SignalSetter::None);
        let r = SignalRef {
            id,
            name,
            bits: self.signals[id].bits,
            pin_number,
            reader: None,
            switch: false,
        };
        if !self
            .outputs
            .iter()
            .any(|x| x.id == r.id && x.name == r.name)
        {
            self.outputs.push(r.clone());
        }
        if !self
            .test_outputs
            .iter()
            .any(|x| x.id == r.id && x.name == r.name)
        {
            self.test_outputs.push(r);
        }
    }

    /// Registers a test output without adding it to the display outputs (Probe).
    pub fn add_test_output(&mut self, id: SignalId, name: &str, pin_number: Option<String>) {
        let name = normalize_signal_name(name);
        if name.is_empty() {
            return;
        }
        self.register_signal(id, &name, SignalSetter::None);
        if !self
            .test_outputs
            .iter()
            .any(|x| x.id == id && x.name == name)
        {
            self.test_outputs.push(SignalRef {
                id,
                name,
                bits: self.signals[id].bits,
                pin_number,
                reader: None,
                switch: false,
            });
        }
    }

    /// Registers a test-driven input without a setter (Java `Switch` with
    /// `switchActsAsInput`: `new Signal(label, value).setSwitch(true)` +
    /// `model.addInput`).
    pub fn add_switch_input(&mut self, id: SignalId, name: &str) {
        let name = normalize_signal_name(name);
        if name.is_empty() {
            return;
        }
        self.register_signal(id, &name, SignalSetter::None);
        let r = SignalRef {
            id,
            name,
            bits: self.signals[id].bits,
            pin_number: None,
            reader: None,
            switch: true,
        };
        self.add_input_ref(r);
    }

    /// Registers a probe signal with a node setter (Java
    /// `Register`/`D_FF`/`Counter` `registerNodes`: `new Signal(label, q,
    /// setter).setTestOutput()`).
    pub fn add_probe_signal(
        &mut self,
        id: SignalId,
        name: &str,
        node: NodeId,
        pin_number: Option<String>,
    ) {
        let name = normalize_signal_name(name);
        if name.is_empty() {
            return;
        }
        self.register_signal(id, &name, SignalSetter::Node(node));
        if !self
            .test_outputs
            .iter()
            .any(|x| x.id == id && x.name == name)
        {
            self.test_outputs.push(SignalRef {
                id,
                name,
                bits: self.signals[id].bits,
                pin_number,
                reader: None,
                switch: false,
            });
        }
    }

    /// Registers a `Reset` element (Java `Model.addReset`).
    pub fn add_reset(&mut self, id: SignalId, invert_out: bool) {
        self.resets.push(ResetRef { id, invert_out });
    }

    pub fn add_clock(
        &mut self,
        id: SignalId,
        label: &str,
        pin_number: Option<String>,
        frequency: u32,
        run_real_time: bool,
    ) {
        self.signals[id].is_clock = true;
        self.register_signal(id, label, SignalSetter::None);
        if !self.clocks.iter().any(|c| c.id == id) {
            self.clocks.push(ClockRef {
                id,
                label: label.to_string(),
                pin_number,
                frequency,
                run_real_time,
            });
        }
    }

    /// Registers a `Break` element (Java `Model.addBreak`; disabled breaks
    /// are ignored).
    pub fn add_break(&mut self, input: SignalId, label: &str, cycles: u32, enabled: bool) {
        if enabled {
            self.breaks.push(BreakRef {
                input,
                label: label.to_string(),
                cycles,
                enabled,
            });
        }
    }

    /// Registers a `ScopeTrigger` handle (SIM-07).
    pub fn add_scope_trigger(&mut self, handle: ScopeTriggerHandle) {
        self.scope_triggers.push(handle);
    }

    /// Maps a keyboard key label to a `Button` output signal (COMP-08).
    pub fn add_button_key(&mut self, key: impl Into<String>, id: SignalId) {
        let key = key.into();
        if !key.trim().is_empty() {
            self.button_keys.push((key, id));
        }
    }

    /// Removes all registered breaks and resets the cached break detectors.
    pub fn clear_breaks(&mut self) {
        self.breaks.clear();
        self.br_val = None;
    }

    /// Java `Model.isRunToBreakAllowed`: exactly one clock and at least one
    /// break point.
    pub fn is_run_to_break_allowed(&self) -> bool {
        self.clocks.len() == 1 && !self.breaks.is_empty()
    }

    /// Java `Model.runToBreak()`: toggles the single clock and runs full
    /// steps until a rising edge at a break point is detected.
    pub fn run_to_break(&mut self) -> Option<BreakInfo> {
        self.run_to_break_extra(&[], -1)
    }

    /// Java `Model.runToBreak(int timeout)`.
    pub fn run_to_break_timeout(&mut self, timeout: i32) -> Option<BreakInfo> {
        self.run_to_break_extra(&[], timeout)
    }

    /// Java `Model.runToBreak(int)` with additional break points (used by the
    /// interactive GUI breakpoints).
    pub fn run_to_break_extra(&mut self, extra: &[BreakRef], timeout: i32) -> Option<BreakInfo> {
        if self.br_val.is_none() {
            let mut detectors = Vec::new();
            for b in self.breaks.iter().chain(extra.iter()) {
                detectors.push(BreakDetector::new(b, &self.signals));
            }
            self.br_val = Some(detectors);
        }
        let has_breaks = self.br_val.as_ref().is_some_and(|d| !d.is_empty());
        if !has_breaks {
            self.do_step();
            return None;
        }
        let clk = self.clocks.first().map(|c| c.id)?;
        let mut timeout = timeout;
        while self.state != ModelState::Closed {
            let v = !self.signals[clk].get_bool();
            let _ = self.drive(clk, u64::from(v), 0);
            self.do_step();
            let mut hit: Option<BreakInfo> = None;
            if let Some(detectors) = self.br_val.as_mut() {
                for bd in detectors.iter_mut() {
                    match bd.detected(&self.signals) {
                        Ok(true) => hit = Some(bd.create_info()),
                        Ok(false) => {}
                        Err(e) => {
                            self.error_occurred(e);
                            return None;
                        }
                    }
                }
            }
            if let Some(info) = hit {
                self.br_val = None;
                return Some(info);
            }
            if timeout > 0 {
                timeout -= 1;
                if timeout == 0 {
                    return Some(BreakInfo {
                        steps: 0,
                        label: None,
                        timeout: true,
                    });
                }
            }
        }
        None
    }

    /// Java `Model.runToBreakMicro()`: runs micro steps until a rising edge
    /// at a break point is detected.
    pub fn run_to_break_micro(&mut self) -> Option<BreakInfo> {
        self.run_to_break_micro_extra(&[], -1)
    }

    /// Java `Model.runToBreakMicro(int timeout)`.
    pub fn run_to_break_micro_timeout(&mut self, timeout: i32) -> Option<BreakInfo> {
        self.run_to_break_micro_extra(&[], timeout)
    }

    /// Java `Model.runToBreakMicro(int)` with additional break points.
    pub fn run_to_break_micro_extra(
        &mut self,
        extra: &[BreakRef],
        timeout: i32,
    ) -> Option<BreakInfo> {
        if self.br_val.is_none() {
            let mut detectors = Vec::new();
            for b in self.breaks.iter().chain(extra.iter()) {
                detectors.push(BreakDetector::new(b, &self.signals));
            }
            self.br_val = Some(detectors);
        }
        let has_breaks = self.br_val.as_ref().is_some_and(|d| !d.is_empty());
        if !has_breaks {
            self.do_step();
            return None;
        }
        let clk = if self.clocks.len() == 1 {
            Some(self.clocks[0].id)
        } else {
            None
        };
        let mut timeout = timeout;
        while self.state != ModelState::Closed {
            if !self.needs_update() {
                if let Some(clk) = clk {
                    let v = !self.signals[clk].get_bool();
                    let _ = self.drive(clk, u64::from(v), 0);
                } else {
                    break;
                }
            }
            let mut detectors = self.br_val.take().unwrap_or_default();
            let mut was_break: Option<BreakInfo> = None;
            {
                let mut check = |m: &Model| -> CoreResult<bool> {
                    for bd in detectors.iter_mut() {
                        if bd.detected(&m.signals)? {
                            was_break = Some(bd.create_info());
                        }
                    }
                    Ok(m.needs_update() && was_break.is_none())
                };
                self.step_with_condition(false, &mut check);
            }
            if let Some(info) = was_break {
                self.br_val = None;
                return Some(info);
            }
            self.br_val = Some(detectors);
            if timeout > 0 {
                timeout -= 1;
                if timeout == 0 {
                    return Some(BreakInfo {
                        steps: 0,
                        label: None,
                        timeout: true,
                    });
                }
            }
        }
        None
    }

    /// Java `Model.setRecoverFromOscillation`.
    pub fn set_recover_from_oscillation(&mut self, recover: bool) -> &mut Self {
        self.recover_from_oscillation = recover;
        self
    }

    /// Whether oscillation recovery (noise during the collecting phase) is
    /// enabled.
    pub fn recover_from_oscillation(&self) -> bool {
        self.recover_from_oscillation
    }

    /// Whether the last `do_step` recovered from an oscillation by using
    /// noise during the collecting phase.
    pub fn recovered_from_oscillation(&self) -> bool {
        self.oscillation_recovered
    }

    /// Sets the maximum number of micro steps one `do_step` may execute
    /// (`0` = unlimited). Exceeding the limit closes the model with an error.
    pub fn set_max_step_count(&mut self, max: u32) -> &mut Self {
        self.max_step_count = max;
        self
    }

    /// The configured micro-step cap (`0` = unlimited).
    pub fn max_step_count(&self) -> u32 {
        self.max_step_count
    }

    /// Java `Model.setAllowGlobalValues`.
    pub fn set_allow_global_values(&mut self, allow: bool) -> &mut Self {
        self.allow_global_values = allow;
        self
    }

    /// Whether global values are published.
    pub fn allow_global_values(&self) -> bool {
        self.allow_global_values
    }

    /// Unique id of this model instance.
    pub fn model_id(&self) -> u64 {
        self.model_id
    }

    /// Java `Model.registerGlobalValue(name, value)`: publishes the signal
    /// under `name` when [`Model::allow_global_values`] is set.
    pub fn register_global_value(&mut self, name: &str, signal: SignalId) {
        if !self.allow_global_values || signal >= self.signals.len() {
            return;
        }
        if let Some(existing) = self.global_value_refs.iter_mut().find(|(n, _)| n == name) {
            existing.1 = signal;
        } else {
            self.global_value_refs.push((name.to_string(), signal));
        }
        let value = self.global_value_snapshot(name, signal);
        if let Ok(mut registry) = global_values().lock() {
            registry.register(value);
        }
    }

    fn global_value_snapshot(&self, name: &str, signal: SignalId) -> GlobalValue {
        let s = &self.signals[signal];
        GlobalValue {
            name: name.to_string(),
            model_id: self.model_id,
            signal,
            bits: s.bits,
            value: s.value_high_z_zero(),
            high_z: s.high_z(),
        }
    }

    /// Refreshes the process-wide registry with the current signal values.
    pub fn refresh_global_values(&mut self) {
        let snapshots: Vec<GlobalValue> = self
            .global_value_refs
            .iter()
            .filter(|(_, sig)| *sig < self.signals.len())
            .map(|(name, sig)| self.global_value_snapshot(name, *sig))
            .collect();
        if snapshots.is_empty() {
            return;
        }
        if let Ok(mut registry) = global_values().lock() {
            for value in snapshots {
                registry.update(value);
            }
        }
    }

    /// Current snapshot of the global value `name` (live signal read).
    pub fn global_value(&self, name: &str) -> Option<GlobalValue> {
        let (_, signal) = self.global_value_refs.iter().find(|(n, _)| n == name)?;
        if *signal >= self.signals.len() {
            return None;
        }
        Some(self.global_value_snapshot(name, *signal))
    }

    /// Current snapshots of all global values published by this model.
    pub fn global_values(&self) -> Vec<GlobalValue> {
        self.global_value_refs
            .iter()
            .filter(|(_, sig)| *sig < self.signals.len())
            .map(|(name, sig)| self.global_value_snapshot(name, *sig))
            .collect()
    }

    /// Names of all global values published by this model.
    pub fn global_value_names(&self) -> Vec<String> {
        self.global_value_refs
            .iter()
            .map(|(name, _)| name.clone())
            .collect()
    }

    /// Numeric value of the global value `name` (for expressions / `P`
    /// programming).
    pub fn global_value_u64(&self, name: &str) -> Option<u64> {
        self.global_value(name).map(|v| v.get_value())
    }

    /// Java `Model.setAsyncInfos(AsyncSeq)`: records the async sequential
    /// clock element's configuration.
    pub fn set_async_infos(&mut self, info: AsyncInfo) {
        self.async_info = Some(info);
    }

    /// Java `Model.getAsyncInfos()`.
    pub fn async_infos(&self) -> Option<&AsyncInfo> {
        self.async_info.as_ref()
    }

    /// Java `Model.setAsyncMode()`: the circuit is not expected to reach a
    /// stable state after the reset gates are released.
    pub fn set_async_mode(&mut self) -> &mut Self {
        self.async_mode = true;
        self
    }

    /// Whether async mode was enabled (Java `Model.asyncMode`).
    pub fn is_async_mode(&self) -> bool {
        self.async_mode
    }

    /// True when an `AsyncSeq` element requests a real-time async clock
    /// (`frequency > 0`), i.e. Java `Main` starts `AsyncSequentialClock`.
    pub fn has_async_clock(&self) -> bool {
        self.async_info.is_some_and(|i| i.frequency > 0)
    }

    /// The async clock frequency in Hz (`0` when absent or not real time).
    pub fn async_frequency(&self) -> u32 {
        self.async_info.map(|i| i.frequency).unwrap_or(0)
    }

    /// Java `Model.getSignalSetter(name)` + `Signal.Setter.set(value, highZ)`.
    /// Returns `Ok(false)` when no signal with that name exists or the first
    /// matching signal has no setter.
    pub fn set_signal_by_name(&mut self, name: &str, value: u64, high_z: u64) -> CoreResult<bool> {
        // Java `Model.getSignalSetter(name)` compares the query with the
        // stored (already normalized) signal name; the query is not trimmed.
        let Some(reg) = self
            .registered_signals
            .iter()
            .find(|r| r.name == name)
            .cloned()
        else {
            return Ok(false);
        };
        match reg.setter {
            SignalSetter::None => Ok(false),
            SignalSetter::Drive => {
                self.drive(reg.id, value, high_z)?;
                Ok(true)
            }
            SignalSetter::Node(nid) => {
                let Some(mut node) = self.nodes[nid].take() else {
                    return Ok(false);
                };
                let changed = node.set_probe_value(&mut self.signals, value, high_z);
                self.nodes[nid] = Some(node);
                let changed = changed?;
                let step = self.step_counter;
                for sid in changed {
                    self.notify_changed(vec![sid], step);
                }
                Ok(true)
            }
        }
    }

    /// Nodes flagged as program memory (Java `findNode(n -> n instanceof
    /// ProgramMemory && isProgramMemory())`).
    pub fn program_memory_nodes(&self) -> Vec<NodeId> {
        (0..self.nodes.len())
            .filter(|&i| {
                self.nodes[i]
                    .as_ref()
                    .is_some_and(|n| n.is_program_memory())
            })
            .collect()
    }

    pub fn set_program_memory(&mut self, node: NodeId, data: &[u64]) {
        if let Some(n) = self.nodes[node].as_mut() {
            n.set_program_memory(data);
        }
    }

    /// RAM nodes whose label equals `label` (Java `findNode(n -> n
    /// instanceof RAMInterface && getLabel().equals(label))`).
    pub fn ram_nodes(&self, label: &str) -> Vec<NodeId> {
        (0..self.nodes.len())
            .filter(|&i| {
                self.nodes[i]
                    .as_ref()
                    .and_then(|n| n.ram_label())
                    .is_some_and(|l| l == label)
            })
            .collect()
    }

    pub fn set_ram_word(&mut self, node: NodeId, addr: usize, value: u64) {
        if let Some(n) = self.nodes[node].as_mut() {
            n.set_ram_word(addr, value);
        }
    }

    /// Creates a bus for a multi-driver net (Java `DataBus`).
    ///
    /// The effective pull resistor is derived from the drivers themselves
    /// (PullUp/PullDown elements carry a pull mode on their output signal).
    pub fn add_bus(&mut self, drivers: Vec<SignalId>, name: &str) -> CoreResult<SignalId> {
        if drivers.is_empty() {
            return Err(CoreError::new("no driver connected to bus"));
        }
        let bits = self.signals[drivers[0]].bits;
        let mut res = Pull::None;
        for &d in &drivers {
            let s = &self.signals[d];
            if s.bits != bits {
                return Err(CoreError::new(
                    "Not all connected outputs have the same bit count",
                ));
            }
            match s.pull {
                Pull::PullDown => {
                    if res == Pull::PullUp {
                        return Err(CoreError::new(
                            "It's not allowed to connect a pull up and a pull down resistor to a single wire.",
                        ));
                    }
                    res = Pull::PullDown;
                }
                Pull::PullUp => {
                    if res == Pull::PullDown {
                        return Err(CoreError::new(
                            "It's not allowed to connect a pull up and a pull down resistor to a single wire.",
                        ));
                    }
                    res = Pull::PullUp;
                }
                Pull::Both => res = Pull::Both,
                Pull::None => {}
            }
        }
        let mut out = Signal::new(name, bits);
        out.high_z = if res == Pull::None { out.mask } else { 0 };
        let out_id = self.add_signal(out);
        let bus_id = self.buses.len();
        self.buses.push(Bus {
            bits,
            drivers: drivers.clone(),
            out: out_id,
            resistor: res,
            burn: BurnState::Ok,
            added_version: u64::MAX,
        });
        for &d in &drivers {
            self.signals[d].bus = Some(bus_id);
        }
        // Recalculation immediately propagates the initial bus state.
        self.recompute_bus(bus_id);
        // Any node that already observes the bus output must be re-evaluated;
        // during model construction nodes observe after nets are resolved, so
        // only the initial init() list matters here.
        Ok(out_id)
    }

    fn recompute_bus(&mut self, bus_id: BusId) {
        let (drivers, resistor) = {
            let b = &self.buses[bus_id];
            (b.drivers.clone(), b.resistor)
        };
        let mut value = 0u64;
        let mut high_z = u64::MAX;
        for &d in &drivers {
            let s = &self.signals[d];
            high_z &= s.high_z;
            value |= s.value;
        }
        high_z &= self.signals[drivers[0]].mask;
        let mut burn = BurnState::Ok;
        if resistor == Pull::Both {
            burn = BurnState::Both;
        } else {
            for &d in &drivers {
                let s = &self.signals[d];
                let both_define = !(high_z | s.high_z);
                if (value & both_define) != (s.value & both_define) {
                    burn = BurnState::Burn;
                    break;
                }
            }
        }
        let (v, hz) = match resistor {
            Pull::Both => (0, u64::MAX),
            Pull::PullUp => (value | high_z, 0),
            Pull::PullDown => (value, 0),
            Pull::None => (value, high_z),
        };
        let out = self.buses[bus_id].out;
        // The common bus output is allowed to be written directly here.
        let _ = self.signals[out].apply(v, hz);
        self.buses[bus_id].burn = burn;
        if burn != BurnState::Ok && self.buses[bus_id].added_version != self.bus_version {
            self.buses[bus_id].added_version = self.bus_version;
            self.bus_checks.push(bus_id);
        }
    }

    /// Recomputes every bus from its current driver signal values. Used by
    /// the builder to establish consistent initial values before `init()`.
    pub fn resync_buses(&mut self) {
        for bus_id in 0..self.buses.len() {
            self.recompute_bus(bus_id);
        }
    }

    /// Runs dynamic net nodes (switch network / stable-check nodes) once in
    /// deterministic order to establish their initial outputs before `init()`.
    pub fn resync_dynamic_nets(&mut self) {
        let ids = self.stable_nodes.clone();
        for id in ids {
            let Some(mut node) = self.nodes[id].take() else {
                continue;
            };
            let _ = node.read(&self.signals);
            let mut ctx = WriteCtx {
                step: 0,
                changed: Vec::new(),
                retrigger: false,
                stop_requested: false,
            };
            let _ = node.write(&mut self.signals, &mut ctx);
            self.nodes[id] = Some(node);
        }
    }

    /// Cheap bit-count and state accessors.
    pub fn signal(&self, id: SignalId) -> &Signal {
        &self.signals[id]
    }

    /// Drives a signal from outside the model (interactive input, test
    /// vector or clock): updates the value, recalculates attached buses and
    /// schedules observing nodes, like `ObservableValue.set` + `Node.hasChanged`.
    pub fn drive(&mut self, id: SignalId, value: u64, high_z: u64) -> CoreResult<()> {
        if self.signals[id].apply(value, high_z)? {
            let step = self.step_counter;
            self.notify_changed(vec![id], step);
        }
        Ok(())
    }

    /// Recalculates buses affected by changed driver signals and marks all
    /// observing nodes dirty for the next micro step.
    fn notify_changed(&mut self, changed: Vec<SignalId>, step: u32) {
        let mut queue = changed;
        let mut qi = 0;
        let mut all_changed: Vec<SignalId> = Vec::new();
        while qi < queue.len() {
            let sid = queue[qi];
            qi += 1;
            all_changed.push(sid);
            if let Some(bus_id) = self.signals[sid].bus {
                let out = self.buses[bus_id].out;
                let before = (self.signals[out].value, self.signals[out].high_z);
                self.recompute_bus(bus_id);
                if (self.signals[out].value, self.signals[out].high_z) != before {
                    queue.push(out);
                }
            }
        }
        // filtered by node version, like Node.hasChanged
        for sid in all_changed {
            let obs = self.signals[sid].observers.clone();
            for n in obs {
                if self.node_version[n] != step {
                    self.node_version[n] = step;
                    self.next.push(n);
                }
            }
        }
    }

    pub fn read_value(&self, id: SignalId) -> Value {
        self.signals[id].snapshot()
    }

    /// Java `Model.init()` with noise enabled.
    pub fn init(&mut self) {
        self.init_noise(true)
    }

    pub fn init_noise(&mut self, noise: bool) {
        // Registers initial bus state (Java DataBus ctor calls hasChanged()).
        for bus_id in 0..self.buses.len() {
            self.recompute_bus(bus_id);
        }
        self.next.clear();
        self.next.extend(0..self.nodes.len());
        self.state = ModelState::Initializing;
        self.do_step_internal(noise);
        // state is CLOSED if an error during the first doStep has occurred
        if self.state != ModelState::Closed {
            if !self.resets.is_empty() {
                let resets = self.resets.clone();
                for reset in resets {
                    let value = u64::from(reset.invert_out);
                    let _ = self.drive(reset.id, value, 0);
                }
                if self.async_mode {
                    self.do_micro_step(false);
                } else {
                    self.do_step_internal(false);
                }
            }
            self.state = ModelState::Running;
        }
    }

    pub fn close(&mut self) {
        if self.state != ModelState::Closed {
            self.state = ModelState::Closed;
            self.closed_event = true;
        }
    }

    pub fn is_running(&self) -> bool {
        self.state != ModelState::Closed
    }

    pub fn state(&self) -> ModelState {
        self.state
    }

    pub fn needs_update(&self) -> bool {
        !self.next.is_empty()
    }

    /// Java `Model.errorOccurred`.
    pub fn error_occurred(&mut self, err: CoreError) {
        if self.state != ModelState::Closed {
            self.error = Some(err);
            self.error_event = true;
        }
        self.close();
    }

    pub fn error(&self) -> Option<&CoreError> {
        self.error.as_ref()
    }

    pub fn is_error_occurred(&self) -> bool {
        self.error_event
    }

    /// Java `TestExecutor` attaches its `ERROR_OCCURRED` observer (and the CLI's
    /// `ErrorDetector`) only *after* `model.init()`. Errors raised during `init()`
    /// therefore close the model without reaching those observers. Calling this
    /// right after `init()` drops the init-phase error notification while keeping
    /// the model closed, matching Java's post-init behavior.
    pub fn clear_init_error_notification(&mut self) {
        self.error = None;
        self.error_event = false;
    }

    /// Java `Model.doStep()`.
    pub fn do_step(&mut self) {
        self.do_step_internal(false);
    }

    fn do_step_internal(&mut self, noise: bool) {
        self.step_with_condition(noise, |m| Ok(m.needs_update()));
    }

    /// Java `Model.stepWithCondition`: runs micro steps while `cond` holds,
    /// with oscillation detection and optional recovery.
    fn step_with_condition<F>(&mut self, noise: bool, mut cond: F)
    where
        F: FnMut(&Model) -> CoreResult<bool>,
    {
        if self.state == ModelState::Closed {
            return;
        }
        self.oscillation_recovered = false;
        let first = match cond(self) {
            Ok(v) => v,
            Err(e) => {
                self.error_occurred(e);
                return;
            }
        };
        if first {
            let mut counter: i32 = 0;
            let mut oscillating: Vec<NodeId> = Vec::new();
            let mut collecting = false;
            let mut step_nodes: Vec<Vec<NodeId>> = Vec::new();
            let mut step_hashes: Vec<u64> = Vec::new();
            let mut monotonic: Vec<MonoTracker> = Vec::new();
            loop {
                let next = match cond(self) {
                    Ok(v) => v,
                    Err(e) => {
                        self.error_occurred(e);
                        return;
                    }
                };
                if !next || self.state == ModelState::Closed {
                    break;
                }
                let c = counter;
                counter += 1;
                if c > self.oscillation_detection_counter as i32 {
                    if !collecting {
                        collecting = true;
                        oscillating.clear();
                        step_nodes.clear();
                        step_hashes.clear();
                        monotonic = self
                            .signals
                            .iter()
                            .map(|s| MonoTracker::new(s.value, s.high_z))
                            .collect();
                    }
                    if counter > self.oscillation_detection_counter as i32 + 100 {
                        let report = self.build_oscillation_report(
                            &oscillating,
                            &step_nodes,
                            &step_hashes,
                            &monotonic,
                        );
                        self.oscillation_report = Some(report);
                        self.error_occurred(CoreError::new("Logic seems to oscillate."));
                        return;
                    }
                    for &n in &self.next {
                        if !oscillating.contains(&n) {
                            oscillating.push(n);
                        }
                    }
                    step_nodes.push(self.next.clone());
                    step_hashes.push(self.state_hash());
                    for (tracker, signal) in monotonic.iter_mut().zip(self.signals.iter()) {
                        tracker.observe(signal.value, signal.high_z);
                    }
                    self.do_micro_step(noise || self.recover_from_oscillation);
                } else {
                    self.do_micro_step(noise);
                }
                if self.max_step_count > 0 && counter >= self.max_step_count as i32 {
                    self.error_occurred(CoreError::new(format!(
                        "Maximum number of steps ({}) exceeded.",
                        self.max_step_count
                    )));
                    return;
                }
            }
            if collecting && self.state != ModelState::Closed && !self.needs_update() {
                self.oscillation_recovered = true;
            }
        } else if self.state != ModelState::Closed {
            // Java fires CHECKBURN here to detect shorts on directly connected inputs.
            self.bus_version += 1;
            if let Err(e) = self.check_burn() {
                self.error_occurred(e);
            } else if let Err(e) = self.run_stable_checks() {
                self.error_occurred(e);
            }
        }
    }

    fn run_stable_checks(&mut self) -> CoreResult<()> {
        let ids = self.stable_nodes.clone();
        for id in ids {
            let Some(mut node) = self.nodes[id].take() else {
                continue;
            };
            let r = node.check_stable();
            self.nodes[id] = Some(node);
            r?;
        }
        Ok(())
    }

    fn check_burn(&mut self) -> CoreResult<()> {
        let checks = std::mem::take(&mut self.bus_checks);
        for id in checks {
            match self.buses[id].burn {
                BurnState::Burn => {
                    return Err(CoreError::new(
                        "More than one output is active on a wire, causing a short circuit.",
                    ));
                }
                BurnState::Both => {
                    return Err(CoreError::new(
                        "It is not allowed to connect a pull-up and pull-down resistor to the same net.",
                    ));
                }
                BurnState::Ok => {}
            }
        }
        Ok(())
    }

    /// Java `Model.doMicroStep(noise)`.
    pub fn do_micro_step(&mut self, noise: bool) {
        if self.state == ModelState::Closed {
            return;
        }
        self.step_counter = self.step_counter.wrapping_add(1);
        let step = self.step_counter;
        // Swap the lists first, then clear the recycled buffer (Java order).
        std::mem::swap(&mut self.next, &mut self.act);
        self.next.clear();
        if noise && self.act.len() > 1 {
            // Fisher-Yates shuffle (Java Collections.shuffle).
            let mut i = self.act.len();
            while i > 1 {
                i -= 1;
                let j = (self.next_rand() % (i as u64 + 1)) as usize;
                self.act.swap(i, j);
            }
        }

        let act = std::mem::take(&mut self.act);
        let mut changed: Vec<SignalId> = Vec::new();
        let mut retriggered: Vec<NodeId> = Vec::new();
        if noise {
            // Java: shuffle, then each node reads and writes immediately.
            for &id in &act {
                let Some(mut node) = self.nodes[id].take() else {
                    continue;
                };
                let mut ctx = WriteCtx {
                    step,
                    changed: Vec::new(),
                    retrigger: false,
                    stop_requested: false,
                };
                let r = node
                    .read(&self.signals)
                    .and_then(|_| node.write(&mut self.signals, &mut ctx));
                self.nodes[id] = Some(node);
                changed.extend(ctx.changed);
                if ctx.retrigger {
                    retriggered.push(id);
                }
                if let Err(e) = r {
                    self.error_occurred(e);
                    return;
                }
                if ctx.stop_requested {
                    self.act = act;
                    self.close();
                    return;
                }
            }
        } else {
            // read phase: all nodes snapshot their inputs before any output is written
            for &id in &act {
                let Some(mut node) = self.nodes[id].take() else {
                    continue;
                };
                let r = node.read(&self.signals);
                self.nodes[id] = Some(node);
                if let Err(e) = r {
                    self.error_occurred(e);
                    return;
                }
            }
            // write phase
            for &id in &act {
                let Some(mut node) = self.nodes[id].take() else {
                    continue;
                };
                let mut ctx = WriteCtx {
                    step,
                    changed: Vec::new(),
                    retrigger: false,
                    stop_requested: false,
                };
                let r = node.write(&mut self.signals, &mut ctx);
                self.nodes[id] = Some(node);
                changed.extend(ctx.changed);
                if ctx.retrigger {
                    retriggered.push(id);
                }
                if let Err(e) = r {
                    self.error_occurred(e);
                    return;
                }
                if ctx.stop_requested {
                    self.act = act;
                    self.close();
                    return;
                }
            }
        }
        self.act = act;
        for id in retriggered {
            if self.node_version[id] != step {
                self.node_version[id] = step;
                self.next.push(id);
            }
        }

        self.notify_changed(changed, step);

        if self.next.is_empty() {
            self.bus_version += 1;
            if let Err(e) = self.check_burn() {
                self.error_occurred(e);
            } else if let Err(e) = self.run_stable_checks() {
                self.error_occurred(e);
            }
        }
    }

    fn next_rand(&mut self) -> u64 {
        if let Some(rng) = &mut self.noise_rng {
            return rng.next_u64();
        }
        // xorshift64* (default unseeded noise, seeded from the clock)
        let mut x = self.rng_state;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.rng_state = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    /// Fingerprint of the current signal values and the active node set,
    /// used to find the state repetition period during oscillation detection.
    fn state_hash(&self) -> u64 {
        let mut h = 0xcbf2_9ce4_8422_2325u64;
        for signal in &self.signals {
            let mixed =
                mix64(signal.value ^ signal.high_z.rotate_left(17) ^ ((signal.bits as u64) << 48));
            h ^= mixed;
            h = h.wrapping_mul(0x0000_0100_0000_01b3);
        }
        let mut nodes = 0u64;
        for &node in &self.next {
            nodes ^= mix64(node as u64 ^ 0x9E37_79B9_7F4A_7C15);
        }
        h ^ mix64(nodes ^ self.next.len() as u64)
    }

    fn build_oscillation_report(
        &self,
        oscillating: &[NodeId],
        step_nodes: &[Vec<NodeId>],
        step_hashes: &[u64],
        monotonic: &[MonoTracker],
    ) -> OscillationReport {
        let samples = step_nodes.len();
        let period = if samples >= 2 {
            (1..=samples / 2).find(|&p| {
                let start = samples - 2 * p;
                (start + p..samples).all(|i| step_hashes[i] == step_hashes[i - p])
            })
        } else {
            None
        };
        // Stable ring members: intersect the per-period active-node unions
        // (denoising nodes that only appear in some periods). Without a
        // detected period, intersect the active sets of all collecting steps.
        let mut cycle_nodes: Vec<NodeId> = match period {
            Some(p) if p > 0 => {
                let windows = samples / p;
                let mut acc: Option<Vec<NodeId>> = None;
                for window in 0..windows {
                    let mut union: Vec<NodeId> = Vec::new();
                    for nodes in &step_nodes[window * p..(window + 1) * p] {
                        for &node in nodes {
                            if !union.contains(&node) {
                                union.push(node);
                            }
                        }
                    }
                    acc = Some(match acc {
                        None => union,
                        Some(mut previous) => {
                            previous.retain(|node| union.contains(node));
                            previous
                        }
                    });
                }
                acc.unwrap_or_default()
            }
            _ => {
                let mut acc = step_nodes.first().cloned().unwrap_or_default();
                for nodes in step_nodes.iter().skip(1) {
                    acc.retain(|node| nodes.contains(node));
                }
                acc
            }
        };
        cycle_nodes.sort_unstable();
        cycle_nodes.dedup();

        let mut oscillating_nodes = oscillating.to_vec();
        oscillating_nodes.sort_unstable();
        oscillating_nodes.dedup();

        let mut growing_nodes = Vec::new();
        for &node in &oscillating_nodes {
            if cycle_nodes.contains(&node) {
                continue;
            }
            let first = step_nodes.iter().position(|nodes| nodes.contains(&node));
            let last = step_nodes.iter().rposition(|nodes| nodes.contains(&node));
            let count = step_nodes
                .iter()
                .filter(|nodes| nodes.contains(&node))
                .count();
            if let (Some(first), Some(last)) = (first, last)
                && first > 0
                && last + 1 == samples
                && count == samples - first
            {
                growing_nodes.push(node);
            }
        }

        let monotonic_signals: Vec<SignalId> = monotonic
            .iter()
            .enumerate()
            .filter(|(_, tracker)| tracker.is_monotonic())
            .map(|(index, _)| index)
            .collect();

        let mut last_values = Vec::new();
        for (id, signal) in self.signals.iter().enumerate() {
            let observed = signal
                .observers
                .iter()
                .any(|node| oscillating_nodes.contains(node));
            if !observed {
                continue;
            }
            last_values.push(SignalValueSummary {
                signal: id,
                name: signal.name.clone(),
                bits: signal.bits,
                value: signal.value,
                high_z: signal.high_z,
                formatted: signal.snapshot().format(),
            });
        }
        if last_values.is_empty() {
            for (id, signal) in self.signals.iter().enumerate() {
                last_values.push(SignalValueSummary {
                    signal: id,
                    name: signal.name.clone(),
                    bits: signal.bits,
                    value: signal.value,
                    high_z: signal.high_z,
                    formatted: signal.snapshot().format(),
                });
            }
        }

        OscillationReport {
            detection_counter: self.oscillation_detection_counter,
            samples: samples as u32,
            period: period.map(|p| p as u32),
            cycle_nodes,
            oscillating_nodes,
            growing_nodes,
            monotonic_signals,
            last_values,
        }
    }
}

/// Helper for nodes: test whether a signal is driven low/0.
pub fn bit_is_one(v: u64, i: u32) -> bool {
    (v >> i) & 1 != 0
}

/// Builds the error message of `NodeException` for a width mismatch.
pub fn wrong_bits_message(input_bits: u32, expected: u32) -> CoreError {
    CoreError::new(format!(
        "The number of bits does not match: found {input_bits}, expected {expected}"
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    struct NotNode {
        input: SignalId,
        output: SignalId,
        cached: u64,
    }
    impl Node for NotNode {
        fn read(&mut self, signals: &[Signal]) -> CoreResult<()> {
            self.cached = signals[self.input].get_value();
            Ok(())
        }
        fn write(&mut self, signals: &mut [Signal], ctx: &mut WriteCtx) -> CoreResult<()> {
            ctx.set(signals, self.output, !self.cached)
        }
    }

    #[test]
    fn propagates_and_stabilizes() {
        let mut m = Model::new();
        let a = m.new_signal("a", 1);
        let b = m.new_signal("b", 1);
        let out = m.new_signal("out", 1);
        let input = a;
        let output = b;
        let cached = 0;
        m.add_node(
            &[input],
            Box::new(NotNode {
                input,
                output,
                cached,
            }),
        );
        let input = b;
        let output = out;
        m.add_node(
            &[input],
            Box::new(NotNode {
                input,
                output,
                cached,
            }),
        );
        m.add_input(a, "a", None);
        m.signals[a].apply(1, 0).unwrap();
        m.init();
        assert_eq!(m.signals[out].get_value(), 1);
        assert_eq!(m.step_counter, 1);
    }

    #[test]
    fn oscillation_is_detected() {
        let mut m = Model::new();
        let a = m.new_signal("a", 1);
        let cached = 0;
        m.add_node(
            &[a],
            Box::new(NotNode {
                input: a,
                output: a,
                cached,
            }),
        );
        m.signals[a].apply(1, 0).unwrap();
        m.oscillation_detection_counter = 50;
        m.init_noise(false);
        assert!(m.error().is_some());
        assert_eq!(m.error().unwrap().message, "Logic seems to oscillate.");
    }

    #[test]
    fn async_info_queries() {
        let mut m = Model::new();
        assert!(m.async_infos().is_none());
        assert!(!m.has_async_clock());
        assert_eq!(m.async_frequency(), 0);
        assert!(!m.is_async_mode());
        m.set_async_infos(AsyncInfo {
            frequency: 0,
            run_real_time: false,
        });
        assert_eq!(
            m.async_infos(),
            Some(&AsyncInfo {
                frequency: 0,
                run_real_time: false
            })
        );
        assert!(!m.has_async_clock());
        m.set_async_infos(AsyncInfo {
            frequency: 1000,
            run_real_time: true,
        });
        assert_eq!(m.async_frequency(), 1000);
        assert!(m.has_async_clock());
        assert!(m.async_infos().unwrap().run_real_time);
        m.set_async_mode();
        assert!(m.is_async_mode());
    }

    struct GatedOscillator {
        reset: SignalId,
        a: SignalId,
        cached_reset: u64,
        cached_a: u64,
    }
    impl Node for GatedOscillator {
        fn read(&mut self, signals: &[Signal]) -> CoreResult<()> {
            self.cached_reset = signals[self.reset].get_value();
            self.cached_a = signals[self.a].get_value();
            Ok(())
        }
        fn write(&mut self, signals: &mut [Signal], ctx: &mut WriteCtx) -> CoreResult<()> {
            let v = if self.cached_reset != 0 {
                1 - self.cached_a
            } else {
                0
            };
            ctx.set(signals, self.a, v)
        }
    }

    fn gated_oscillator_model(async_mode: bool) -> Model {
        let mut m = Model::new();
        let r = m.new_signal("r", 1);
        let a = m.new_signal("a", 1);
        m.add_node(
            &[r, a],
            Box::new(GatedOscillator {
                reset: r,
                a,
                cached_reset: 0,
                cached_a: 0,
            }),
        );
        m.add_reset(r, true);
        m.oscillation_detection_counter = 50;
        if async_mode {
            m.set_async_mode();
        }
        m.init_noise(false);
        m
    }

    #[test]
    fn async_mode_releases_reset_with_one_micro_step() {
        let m = gated_oscillator_model(true);
        assert!(m.error().is_none(), "{:?}", m.error());
        assert_eq!(m.signals[1].get_value(), 1);
        assert_eq!(m.step_counter, 2);
    }

    #[test]
    fn sync_mode_releases_reset_with_full_step() {
        let m = gated_oscillator_model(false);
        assert_eq!(
            m.error().map(|e| e.message.as_str()),
            Some("Logic seems to oscillate.")
        );
    }

    #[test]
    fn bus_resolves_pull_and_reports_conflict() {
        let mut m = Model::new();
        let d1 = m.new_signal("d1", 1);
        let d2 = m.new_signal("d2", 1);
        let pu = m.new_signal("pu", 1);
        m.signals[pu].pull = Pull::PullUp;
        m.signals[pu].apply(0, u64::MAX).unwrap();
        m.signals[d1].apply(1, 0).unwrap();
        m.signals[d2].apply(0, u64::MAX).unwrap();
        let out = m.add_bus(vec![d1, d2, pu], "net").unwrap();
        assert_eq!(m.signals[out].get_value(), 1);
        // both drivers drive low while pulldown...
        let d3 = m.new_signal("d3", 1);
        let d4 = m.new_signal("d4", 1);
        m.signals[d3].apply(1, 0).unwrap();
        m.signals[d4].apply(0, 0).unwrap();
        m.add_bus(vec![d3, d4], "net2").unwrap();
        // burn check happens on init/doStep
        m.init_noise(false);
        assert!(m.error().is_some());
        assert!(m.error().unwrap().message.contains("short circuit"));
    }

    struct ToggleOnRisingNode {
        clk: SignalId,
        q: SignalId,
        last_clk: bool,
        cached_clk: bool,
        cached_q: bool,
    }

    impl Node for ToggleOnRisingNode {
        fn read(&mut self, signals: &[Signal]) -> CoreResult<()> {
            self.cached_clk = signals[self.clk].get_bool();
            self.cached_q = signals[self.q].get_bool();
            Ok(())
        }
        fn write(&mut self, signals: &mut [Signal], ctx: &mut WriteCtx) -> CoreResult<()> {
            if !self.last_clk && self.cached_clk {
                ctx.set(signals, self.q, u64::from(!self.cached_q))?;
            }
            self.last_clk = self.cached_clk;
            Ok(())
        }
    }

    fn break_model(cycles: u32, enabled: bool) -> Model {
        let mut m = Model::new();
        let clk = m.new_signal("clk", 1);
        let q = m.new_signal("q", 1);
        m.add_node(
            &[clk],
            Box::new(ToggleOnRisingNode {
                clk,
                q,
                last_clk: false,
                cached_clk: false,
                cached_q: false,
            }),
        );
        m.add_clock(clk, "C", None, 1000, true);
        m.add_break(q, "B1", cycles, enabled);
        m.init_noise(false);
        m
    }

    #[test]
    fn run_to_break_micro_detects_rising_edge_and_clears() {
        let mut m = break_model(100, true);
        assert!(m.is_run_to_break_allowed());
        let info = m.run_to_break_micro().expect("break detected");
        assert!(!info.is_timeout());
        assert_eq!(info.label(), Some("B1"));
        assert!(info.steps() >= 1);
        assert_eq!(m.signals[1].value, 1);
        // The detector cache is cleared after a hit; a second run waits for
        // the next rising edge.
        let info2 = m.run_to_break_micro().expect("second break detected");
        assert_eq!(info2.label(), Some("B1"));
        assert_eq!(m.signals[1].value, 1);
        assert!(m.error().is_none());
    }

    #[test]
    fn run_to_break_full_step_detects_rising_edge() {
        let mut m = break_model(100, true);
        let info = m.run_to_break().expect("break detected");
        assert_eq!(info.label(), Some("B1"));
        assert_eq!(info.steps(), 1);
        assert_eq!(m.signals[1].value, 1);
    }

    #[test]
    fn run_to_break_timeout_and_disabled_and_cleared() {
        // A break input that never rises times out after cycles * 2 checks.
        let mut m = break_model(1, true);
        let info = m.run_to_break_micro();
        assert!(info.is_none());
        assert_eq!(
            m.error().map(|e| e.message.as_str()),
            Some(
                "No break detected after 2 cycles at break point 'B1'.\n        Possibly the number of timeout cycles in the break component should be increased."
            )
        );
        assert!(!m.is_running());

        // Disabled breaks are not registered.
        let mut disabled = break_model(100, false);
        assert!(disabled.breaks.is_empty());
        assert!(!disabled.is_run_to_break_allowed());
        assert!(disabled.run_to_break_micro().is_none());
        assert!(disabled.error().is_none());

        // Clearing removes registered breaks and cached detectors.
        let mut cleared = break_model(100, true);
        assert!(!cleared.breaks.is_empty());
        cleared.clear_breaks();
        assert!(cleared.breaks.is_empty());
        assert!(!cleared.is_run_to_break_allowed());
        assert!(cleared.run_to_break_micro().is_none());
    }

    #[test]
    fn run_to_break_extra_breakpoints_are_detected() {
        let mut m = break_model(100, false);
        let q = 1;
        let extra = [BreakRef {
            input: q,
            label: "gui".into(),
            cycles: u32::MAX,
            enabled: true,
        }];
        let info = m
            .run_to_break_micro_extra(&extra, -1)
            .expect("extra break detected");
        assert_eq!(info.label(), Some("gui"));
        assert_eq!(m.signals[q].value, 1);
    }

    #[test]
    fn run_to_break_timeout_parameter_returns_timeout_info() {
        let mut m = Model::new();
        let clk = m.new_signal("clk", 1);
        let zero = m.new_signal("zero", 1);
        m.add_clock(clk, "C", None, 1000, true);
        m.add_break(zero, "B1", 100, true);
        m.init_noise(false);
        let info = m.run_to_break_micro_timeout(1).expect("timeout info");
        assert!(info.is_timeout());
        assert_eq!(info.steps(), 0);
        assert!(info.label().is_none());
        assert!(m.is_running());
    }

    #[test]
    fn max_step_count_closes_model_with_error() {
        let mut m = Model::new();
        let a = m.new_signal("a", 1);
        m.add_node(
            &[a],
            Box::new(NotNode {
                input: a,
                output: a,
                cached: 0,
            }),
        );
        m.signals[a].apply(1, 0).unwrap();
        m.oscillation_detection_counter = 1000;
        m.set_max_step_count(5);
        assert_eq!(m.max_step_count(), 5);
        m.init_noise(false);
        assert_eq!(
            m.error().map(|e| e.message.as_str()),
            Some("Maximum number of steps (5) exceeded.")
        );
        assert!(!m.is_running());

        // A stable model within the limit is unaffected.
        let mut ok = Model::new();
        let x = ok.new_signal("x", 1);
        let y = ok.new_signal("y", 1);
        ok.add_node(
            &[x],
            Box::new(NotNode {
                input: x,
                output: y,
                cached: 0,
            }),
        );
        ok.set_max_step_count(5);
        ok.init_noise(false);
        assert!(ok.error().is_none());
        assert_eq!(ok.signals[y].value, 1);
    }

    struct GlobalListener {
        seen: std::sync::Arc<Mutex<Vec<(String, u64)>>>,
    }

    impl GlobalValueListener for GlobalListener {
        fn value_created(&mut self, name: &str, value: &GlobalValue) {
            self.seen
                .lock()
                .unwrap()
                .push((name.to_string(), value.get_value()));
        }
    }

    #[test]
    fn global_values_register_refresh_and_listen() {
        let mut m = Model::new();
        let a = m.new_signal("a", 8);
        let name = format!("probe_{}", m.model_id());
        m.set_allow_global_values(true);
        assert!(m.allow_global_values());
        m.register_global_value(&name, a);
        assert_eq!(m.global_value_u64(&name), Some(0));
        assert_eq!(m.global_value_names(), vec![name.clone()]);
        m.drive(a, 0x2A, 0).unwrap();
        assert_eq!(m.global_value_u64(&name), Some(0x2A));
        let snap = m.global_value(&name).unwrap();
        assert_eq!(snap.bits, 8);
        assert_eq!(snap.value_high_z_zero(), 0x2A);
        assert!(!snap.is_high_z());
        assert_eq!(m.global_values().len(), 1);

        let seen = std::sync::Arc::new(Mutex::new(Vec::new()));
        let listener_id = global_values()
            .lock()
            .unwrap()
            .add_listener(Box::new(GlobalListener { seen: seen.clone() }));
        m.refresh_global_values();
        assert_eq!(
            global_values().lock().unwrap().value(&name),
            Some(0x2A),
            "refresh updates the process-wide registry"
        );
        let name2 = format!("probe2_{}", m.model_id());
        let b = m.new_signal("b", 4);
        m.register_global_value(&name2, b);
        assert_eq!(
            seen.lock().unwrap().last().cloned(),
            Some((name2.clone(), 0))
        );
        assert!(global_values().lock().unwrap().remove_listener(listener_id));
        global_values().lock().unwrap().clear_model(m.model_id());
        assert!(global_values().lock().unwrap().get(&name).is_none());
        assert!(global_values().lock().unwrap().get(&name2).is_none());
    }

    #[test]
    fn global_values_require_allow_flag() {
        let mut m = Model::new();
        let a = m.new_signal("a", 1);
        let name = format!("denied_{}", m.model_id());
        m.register_global_value(&name, a);
        assert!(m.global_value(&name).is_none());
        assert!(global_values().lock().unwrap().get(&name).is_none());
    }

    struct RecoverInverter {
        a: SignalId,
        stop: SignalId,
        wrote: std::rc::Rc<std::cell::Cell<bool>>,
        cached_a: u64,
        cached_stop: u64,
    }

    impl Node for RecoverInverter {
        fn read(&mut self, signals: &[Signal]) -> CoreResult<()> {
            self.wrote.set(false);
            self.cached_a = signals[self.a].get_value();
            self.cached_stop = signals[self.stop].get_value();
            Ok(())
        }
        fn write(&mut self, signals: &mut [Signal], ctx: &mut WriteCtx) -> CoreResult<()> {
            let v = if self.cached_stop != 0 {
                0
            } else {
                (!self.cached_a) & 1
            };
            ctx.set(signals, self.a, v)?;
            self.wrote.set(true);
            Ok(())
        }
    }

    struct RecoverBreaker {
        a: SignalId,
        stop: SignalId,
        wrote: std::rc::Rc<std::cell::Cell<bool>>,
        saw_write: bool,
        cached_stop: u64,
    }

    impl Node for RecoverBreaker {
        fn read(&mut self, signals: &[Signal]) -> CoreResult<()> {
            self.saw_write = self.wrote.get();
            self.cached_stop = signals[self.stop].get_value();
            Ok(())
        }
        fn write(&mut self, signals: &mut [Signal], ctx: &mut WriteCtx) -> CoreResult<()> {
            if self.cached_stop == 0 && self.saw_write {
                ctx.set(signals, self.stop, 1)?;
                ctx.set(signals, self.a, 0)?;
                self.wrote.set(false);
            }
            Ok(())
        }
    }

    fn recover_model(recover: bool) -> Model {
        let mut m = Model::new();
        let a = m.new_signal("a", 1);
        let stop = m.new_signal("stop", 1);
        let wrote = std::rc::Rc::new(std::cell::Cell::new(false));
        m.add_node(
            &[a, stop],
            Box::new(RecoverInverter {
                a,
                stop,
                wrote: wrote.clone(),
                cached_a: 0,
                cached_stop: 0,
            }),
        );
        m.add_node(
            &[a, stop],
            Box::new(RecoverBreaker {
                a,
                stop,
                wrote,
                saw_write: false,
                cached_stop: 0,
            }),
        );
        m.signals[a].apply(1, 0).unwrap();
        m.oscillation_detection_counter = 10;
        m.set_recover_from_oscillation(recover);
        m.set_noise_seed(Some(1));
        m.init_noise(false);
        m
    }

    #[test]
    fn recover_from_oscillation_uses_noise_and_stabilizes() {
        let recovered = recover_model(true);
        assert!(recovered.error().is_none(), "{:?}", recovered.error());
        assert!(recovered.recovered_from_oscillation());
        assert_eq!(recovered.signals[1].value, 1);
        assert!(recovered.is_running());

        let oscillating = recover_model(false);
        assert_eq!(
            oscillating.error().map(|e| e.message.as_str()),
            Some("Logic seems to oscillate.")
        );
        assert!(!oscillating.recovered_from_oscillation());
    }
}
