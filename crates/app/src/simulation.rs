//! Interactive simulation bridge for the schematic editor.
//!
//! Wraps a `digital_core` [`Model`] built together with [`ModelProbes`] so the
//! canvas and inspector can drive top-level `In` elements, step continuous
//! simulation, and read wire/pin logic levels without touching builder internals.

use std::collections::{BTreeSet, HashMap};
use std::fmt;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender, TryRecvError};
use std::thread::JoinHandle;
use std::time::Duration;

use digital_components::peripherals::{PeripheralInstance, collect_peripherals};
use digital_components::pins::{PinDir, custom_element_pins, element_pins, subcircuit_ports};
use digital_components::{ModelProbes, create_model_with_library_and_probes};
use digital_core::data::{ColumnInfo, DataValue, ValueFormat};
use digital_core::model::{BreakInfo, BreakRef, Model, SignalId};
use digital_core::recorder::{Recorder, RecorderSnapshot, SignalSpec};
use digital_core::testing_executor::ValueTable;
use digital_formats::{CircuitData, DigElement, Library};

/// Logic level of a wire or pin net, used by the canvas colouring convention.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum WireLogic {
    Low,
    High,
    HighZ,
    Unknown,
}

/// Classifies a model signal into a single [`WireLogic`].
///
/// Rules (all checks are restricted to the signal's bit mask `mask`):
/// - Every bit is high-Z (`high_z & mask == mask`, with `mask != 0`): [`WireLogic::HighZ`].
/// - Only *some* bits are high-Z (partial Z bus): [`WireLogic::Unknown`].
/// - No high-Z bits and masked value is `0`: [`WireLogic::Low`].
/// - No high-Z bits and masked value is non-zero: [`WireLogic::High`]
///   (single-bit signals are therefore strictly `Low`/`High`; multi-bit buses
///   with mixed values also report `High` ("active") while exact bus values
///   remain available through [`PinSnapshot::value`] and [`Simulation::signal_value`]).
///
/// Invalid signal indices return [`WireLogic::Unknown`] instead of panicking.
pub fn wire_logic_of(model: &Model, sig: SignalId) -> WireLogic {
    let Some(s) = model.signals.get(sig) else {
        return WireLogic::Unknown;
    };
    let mask = s.mask;
    let hz = s.high_z() & mask;
    if mask != 0 && hz == mask {
        WireLogic::HighZ
    } else if hz != 0 {
        WireLogic::Unknown
    } else if s.value_high_z_zero() & mask == 0 {
        WireLogic::Low
    } else {
        WireLogic::High
    }
}

/// Encodes a [`WireLogic`] for GUI colouring: `Low = 0`, `High = 1`, `HighZ = 2`,
/// `Unknown = 3`.
pub fn level_u8(l: WireLogic) -> u8 {
    match l {
        WireLogic::Low => 0,
        WireLogic::High => 1,
        WireLogic::HighZ => 2,
        WireLogic::Unknown => 3,
    }
}

/// Snapshot of one element pin for the inspector / pin badges.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PinSnapshot {
    /// Pin name (from `pins::element_pins` or `pins::custom_element_pins`), or
    /// `pin<N>` when the pin metadata is unavailable.
    pub name: String,
    /// Raw signal value (high-Z bits are not replaced by random data).
    pub value: u64,
    /// Signal bit width (`0` when the pin has no resolved signal).
    pub bits: u32,
    /// Resolved logic level, or `None` if the pin is not mapped to a signal.
    pub logic: Option<WireLogic>,
}

/// Metadata and cached value of a driveable top-level `In` element.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SimInputInfo {
    /// Index into `circuit.elements` / `probes.element_pins`.
    pub element_index: usize,
    /// Label of the `In` element (fallback: its pin name, `"out"`).
    pub name: String,
    /// Model signal driven for this input.
    pub signal: SignalId,
    /// Current value on the input signal.
    pub value: u64,
    /// Bit width of the input signal.
    pub bits: u32,
    /// High-Z mask currently applied to the input signal.
    pub high_z: u64,
}

/// Interactive simulation session for a single top-level circuit.
///
/// Step semantics (mirrors `digital_core::testing_executor`):
/// - `Model::do_step()` runs the full internal micro-step loop until the
///   network settles (or raises an oscillation/short error and closes).
/// - [`Simulation::set_input`] and [`Simulation::toggle_input`] call
///   `model.drive(...)` followed immediately by one settling `do_step()` so
///   combinational outputs (e.g. a FullAdder's sum/carry) are readable as soon
///   as the call returns. This implicit settling does **not** increment
///   `steps()`.
/// - [`Simulation::step`] and [`Simulation::tick`] perform explicit simulation
///   steps and increment `steps()`.
/// - [`Simulation::advance`] settles pending micro-steps via one `do_step()`
///   without incrementing `steps()` (useful after external `model_mut` drives).
pub struct Simulation {
    model: Model,
    probes: ModelProbes,
    library: Library,
    circuit: CircuitData,
    running: bool,
    steps: u64,
    /// Top-level driveable `In` elements in circuit order.
    pub inputs: Vec<SimInputInfo>,
    pin_names: Vec<Vec<String>>,
    init_error: Option<String>,
    recorder: Option<Recorder>,
    record_ids: Vec<SignalId>,
    record_specs: Vec<SignalSpec>,
    recording: bool,
    sample_time: u64,
    peripherals: Vec<PeripheralInstance>,
    async_interval_us: Option<u64>,
    async_accum_us: u64,
    breakpoints: BTreeSet<usize>,
    micro_mode: bool,
    measurement: ValueTable,
    measurement_ids: Vec<SignalId>,
    measurement_names: Vec<String>,
    measurement_bits: Vec<u32>,
    measurement_mode: MeasurementMode,
    measurement_max_size: usize,
    measurement_enabled: bool,
    real_time_drivers: Vec<RealTimeClockDriver>,
    real_time_accum_us: Vec<u64>,
    real_time_running: bool,
}

/// Maximum number of samples kept by the interactive waveform recorder.
pub const MAX_RECORD_SAMPLES: usize = 4096;
/// Maximum number of top-level signals recorded for the waveform view.
pub const MAX_RECORD_SIGNALS: usize = 64;
/// Maximum async-clock micro steps executed per [`Simulation::tick_async`] call.
pub const MAX_ASYNC_CATCHUP: usize = 64;
/// Maximum number of signals recorded by the measurement table.
pub const MAX_MEASURE_SIGNALS: usize = 64;
/// Default measurement table sample limit (Java `SETTINGS_MAX_STEP_COUNT`).
pub const DEFAULT_MEASURE_MAX_SIZE: usize = 1000;
/// Minimum measurement table sample limit (Java `SETTINGS_MAX_STEP_COUNT` min).
pub const MIN_MEASURE_MAX_SIZE: usize = 500;
/// Maximum real-time clock half-period steps executed per GUI poll.
pub const MAX_REAL_TIME_CATCHUP: usize = 64;
/// Java `err_moreThanOneFastClock`.
pub const ERR_MORE_THAN_ONE_FAST_CLOCK: &str =
    "Only one clock component with high frequency is allowed.";
/// Java `err_clocksNotAllowedInAsyncMode`.
pub const ERR_CLOCKS_NOT_ALLOWED_IN_ASYNC_MODE: &str =
    "Clock elements can not be used in asynchronous mode.";

/// Which model event the measurement table records (Java
/// `ValueTableObserver`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum MeasurementMode {
    /// Record once per settled full step (`ModelEvent.STEP`).
    #[default]
    Step,
    /// Record once per micro step (`ModelEvent.MICROSTEP`).
    MicroStep,
}

/// One selectable measurement signal (Java `Signal` in
/// `Model.getSignalsCopy()`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MeasurementSignal {
    pub signal: SignalId,
    pub name: String,
    pub bits: u32,
}

/// Outcome of [`Simulation::run_to_break`] / [`Simulation::fast_forward`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RunToBreakOutcome {
    /// A break point (or GUI breakpoint) was reached.
    Break(BreakInfo),
    /// The circuit stabilized without reaching a break point.
    Stable,
    /// The model closed due to an error (message from `error_message`).
    Error(String),
    /// No single clock is available for a full-step run.
    NoClock,
}

impl RunToBreakOutcome {
    pub fn is_break(&self) -> bool {
        matches!(self, RunToBreakOutcome::Break(_))
    }

    pub fn break_info(&self) -> Option<&BreakInfo> {
        match self {
            RunToBreakOutcome::Break(info) => Some(info),
            _ => None,
        }
    }
}

/// Metadata of one real-time `Clock` element (Java `RealTimeClock`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RealTimeClockInfo {
    pub signal: SignalId,
    pub label: String,
    pub frequency: u32,
    /// Half-period in microseconds (`500000 / frequency`; `0` = thread runner).
    pub interval_us: u64,
    /// True when `500000 / frequency < 1` (Java `isThreadRunner`).
    pub fast: bool,
}

/// Background tick source for one real-time clock (Java `RealTimeClock`).
struct RealTimeClockDriver {
    clock: SignalId,
    stop_tx: Option<Sender<()>>,
    tick_rx: Receiver<()>,
    handle: Option<JoinHandle<()>>,
}

impl RealTimeClockDriver {
    fn spawn(clock: SignalId, interval_us: u64) -> Self {
        let (stop_tx, stop_rx) = mpsc::channel::<()>();
        let (tick_tx, tick_rx) = mpsc::sync_channel::<()>(64);
        let fast = interval_us == 0;
        let handle = std::thread::Builder::new()
            .name(format!("digital-rtc-{clock}"))
            .spawn(move || {
                if fast {
                    loop {
                        match stop_rx.try_recv() {
                            Ok(()) | Err(TryRecvError::Disconnected) => break,
                            Err(TryRecvError::Empty) => {}
                        }
                        if tick_tx.try_send(()).is_err() {
                            match stop_rx.recv_timeout(Duration::from_micros(50)) {
                                Ok(()) | Err(RecvTimeoutError::Disconnected) => break,
                                Err(RecvTimeoutError::Timeout) => {}
                            }
                        }
                        std::thread::yield_now();
                    }
                } else {
                    let interval = Duration::from_micros(interval_us);
                    loop {
                        match stop_rx.recv_timeout(interval) {
                            Ok(()) | Err(RecvTimeoutError::Disconnected) => break,
                            Err(RecvTimeoutError::Timeout) => {
                                let _ = tick_tx.try_send(());
                            }
                        }
                    }
                }
            })
            .ok();
        Self {
            clock,
            stop_tx: Some(stop_tx),
            tick_rx,
            handle,
        }
    }

    fn stop(&mut self) {
        if let Some(tx) = self.stop_tx.take() {
            let _ = tx.send(());
        }
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }

    fn drain(&mut self, max: usize) -> usize {
        let mut n = 0;
        while n < max && self.tick_rx.try_recv().is_ok() {
            n += 1;
        }
        n
    }
}

impl Drop for RealTimeClockDriver {
    fn drop(&mut self) {
        self.stop();
    }
}

impl fmt::Debug for Simulation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Simulation")
            .field("running", &self.running)
            .field("steps", &self.steps)
            .field("inputs", &self.inputs.len())
            .field("wires", &self.circuit.wires.len())
            .finish()
    }
}

impl Drop for Simulation {
    fn drop(&mut self) {
        self.stop_real_time_drivers();
    }
}

/// Java `Main.createAndStartModel`: an `AsyncSeq` element switches the model
/// into async mode before `init()`; a real-time async clock is rejected when
/// regular `Clock` elements are present.
fn prepare_async_mode(model: &mut Model) -> Result<(), String> {
    if model.async_infos().is_some() {
        if model.has_async_clock() && !model.clocks.is_empty() {
            return Err(ERR_CLOCKS_NOT_ALLOWED_IN_ASYNC_MODE.to_string());
        }
        model.set_async_mode();
    }
    Ok(())
}

/// Registers top-level `Break` elements on the model (Java
/// `Break.registerNodes` -> `Model.addBreak`).
fn register_breaks(circuit: &CircuitData, probes: &ModelProbes, model: &mut Model) {
    for (ei, el) in circuit.elements.iter().enumerate() {
        if el.element_name != "Break" {
            continue;
        }
        let Some(Some(sig)) = probes.element_pins.get(ei).and_then(|row| row.first()) else {
            continue;
        };
        let label = el.attributes.label();
        let cycles = el.attributes.int_or("Cycles", 100_000).max(0) as u32;
        let enabled = el.attributes.bool_or("enabled", true);
        model.add_break(*sig, &label, cycles, enabled);
    }
}

/// Publishes top-level `Probe` values as global values (Java
/// `Probe.registerNodes` -> `Model.registerGlobalValue`).
fn register_probes(circuit: &CircuitData, probes: &ModelProbes, model: &mut Model) {
    model.set_allow_global_values(true);
    for (ei, el) in circuit.elements.iter().enumerate() {
        if el.element_name != "Probe" {
            continue;
        }
        let label = el.attributes.label();
        if label.trim().is_empty() {
            continue;
        }
        let signal = model
            .test_outputs
            .iter()
            .find(|r| r.name == label)
            .map(|r| r.id)
            .or_else(|| {
                probes
                    .element_pins
                    .get(ei)
                    .and_then(|row| row.first())
                    .copied()
                    .flatten()
            });
        if let Some(sig) = signal {
            model.register_global_value(&label, sig);
        }
    }
}

/// Selectable measurement signals (Java `Model.getSignalsCopy()` filtered by
/// `showInGraph`), capped at [`MAX_MEASURE_SIGNALS`].
fn collect_measurement_signals(model: &Model) -> (Vec<SignalId>, Vec<String>, Vec<u32>) {
    let mut ids = Vec::new();
    let mut names = Vec::new();
    let mut bits = Vec::new();
    for reg in &model.registered_signals {
        if reg.id >= model.signals.len() || ids.contains(&reg.id) {
            continue;
        }
        let s = &model.signals[reg.id];
        if !s.show_in_graph {
            continue;
        }
        ids.push(reg.id);
        names.push(reg.name.clone());
        bits.push(s.bits);
        if ids.len() >= MAX_MEASURE_SIGNALS {
            break;
        }
    }
    (ids, names, bits)
}

/// Java `OrderMerger.order`: moves items listed in `old_ordering` to the
/// front in that order, keeping the relative order of the rest.
pub fn merge_ordering(old_ordering: &[String], items: &[String]) -> Vec<String> {
    let mut list: Vec<String> = items.to_vec();
    if old_ordering.is_empty() {
        return list;
    }
    let mut n = 0usize;
    for o in old_ordering {
        if let Some(found) = (n..list.len()).find(|&i| &list[i] == o) {
            let r = list.remove(found);
            list.insert(n, r);
            n += 1;
        }
    }
    list
}

/// Java `AsyncSequentialClock`: `max(100, 1_000_000 / max(1, frequency))` µs.
fn async_clock_interval_us(model: &Model) -> Option<u64> {
    if !model.has_async_clock() {
        return None;
    }
    let frequency = u64::from(model.async_frequency().max(1));
    Some((1_000_000 / frequency).max(100))
}

/// Settles the model: a full `do_step()` normally, or a single
/// `do_micro_step(false)` in async mode (which never reaches a stable state).
fn settle_model(model: &mut Model) {
    if model.is_async_mode() {
        model.do_micro_step(false);
    } else {
        model.do_step();
    }
}

fn build_model(
    circuit: &CircuitData,
    library: &Library,
) -> Result<(Model, ModelProbes, Option<String>, Vec<PeripheralInstance>), String> {
    let (built, peripherals) = collect_peripherals(|| {
        create_model_with_library_and_probes(circuit, library).map_err(|e| e.message)
    });
    let (mut model, probes) = built?;
    register_breaks(circuit, &probes, &mut model);
    register_probes(circuit, &probes, &mut model);
    prepare_async_mode(&mut model)?;
    model.init();
    let init_error = model.error().map(|e| e.message.clone());
    model.clear_init_error_notification();
    Ok((model, probes, init_error, peripherals))
}

fn pin_names_for_element(
    el: &DigElement,
    library: &Library,
    cache: &mut HashMap<String, Option<CircuitData>>,
) -> Vec<String> {
    if el.element_name.ends_with(".dig") || library.resolve(&el.element_name).is_some() {
        let child = cache
            .entry(el.element_name.clone())
            .or_insert_with(|| library.load(&el.element_name).ok());
        if let Some(child) = child
            && let Ok(ports) = subcircuit_ports(child)
            && let Ok(pins) = custom_element_pins(el, child, &ports)
        {
            return pins.into_iter().map(|p| p.name).collect();
        }
    }
    element_pins(el)
        .map(|ps| ps.into_iter().map(|p| p.name).collect())
        .unwrap_or_default()
}

fn compute_pin_names(circuit: &CircuitData, library: &Library) -> Vec<Vec<String>> {
    // Cache loaded subcircuits by element name: Conway.dig instantiates
    // `cellLUT.dig` 1,200 times, and re-reading it per instance dominated
    // `Simulation::new` (see round5_nfr_report.md §3.1).
    let mut cache: HashMap<String, Option<CircuitData>> = HashMap::new();
    circuit
        .elements
        .iter()
        .map(|el| pin_names_for_element(el, library, &mut cache))
        .collect()
}

fn collect_inputs(circuit: &CircuitData, probes: &ModelProbes, model: &Model) -> Vec<SimInputInfo> {
    let mut out = Vec::new();
    for (ei, el) in circuit.elements.iter().enumerate() {
        if el.element_name != "In" {
            continue;
        }
        let Some(Some(sig)) = probes.element_pins.get(ei).and_then(|row| row.first()) else {
            continue;
        };
        let Some(s) = model.signals.get(*sig) else {
            continue;
        };
        let label = el.attributes.label();
        let name = if label.trim().is_empty() {
            "out".to_string()
        } else {
            label
        };
        out.push(SimInputInfo {
            element_index: ei,
            name,
            signal: *sig,
            value: s.value_high_z_zero(),
            bits: s.bits,
            high_z: s.high_z(),
        });
    }
    out
}

fn collect_record_specs(
    circuit: &CircuitData,
    probes: &ModelProbes,
    model: &Model,
    pin_names: &[Vec<String>],
) -> (Vec<SignalId>, Vec<SignalSpec>) {
    let mut ids: Vec<SignalId> = Vec::new();
    let mut specs: Vec<SignalSpec> = Vec::new();
    for (ei, el) in circuit.elements.iter().enumerate() {
        let Some(row) = probes.element_pins.get(ei) else {
            continue;
        };
        let label = el.attributes.label();
        for (pi, sig) in row.iter().enumerate() {
            let Some(sig) = sig else {
                continue;
            };
            if *sig >= model.signals.len() || ids.contains(sig) {
                continue;
            }
            let pin = pin_names
                .get(ei)
                .and_then(|names| names.get(pi))
                .cloned()
                .unwrap_or_default();
            let name = match el.element_name.as_str() {
                "In" | "Out" | "LED" | "Probe" | "Clock" | "Const" | "Ground" | "VDD" => {
                    if label.is_empty() {
                        format!("{}.{}", el.element_name, pin)
                    } else {
                        label.clone()
                    }
                }
                _ => {
                    if label.is_empty() {
                        format!("{}.{}", el.element_name, pin)
                    } else {
                        format!("{}.{}", label, pin)
                    }
                }
            };
            ids.push(*sig);
            specs.push(SignalSpec::new(name, model.signals[*sig].bits));
            if ids.len() >= MAX_RECORD_SIGNALS {
                return (ids, specs);
            }
        }
    }
    (ids, specs)
}

impl Simulation {
    /// Builds a model and probes, runs `init()` (clearing init-phase error
    /// notifications like `testing_executor`) and prepares input/pin caches.
    pub fn new(circuit: &CircuitData, library: &Library) -> Result<Self, String> {
        let (model, probes, init_error, peripherals) = build_model(circuit, library)?;
        let async_interval_us = async_clock_interval_us(&model);
        let (measurement_ids, measurement_names, measurement_bits) =
            collect_measurement_signals(&model);
        let measurement =
            ValueTable::new(measurement_names.clone()).with_max_size(DEFAULT_MEASURE_MAX_SIZE);
        let mut sim = Self {
            inputs: collect_inputs(circuit, &probes, &model),
            pin_names: compute_pin_names(circuit, library),
            model,
            probes,
            library: library.clone(),
            circuit: circuit.clone(),
            running: false,
            steps: 0,
            init_error,
            recorder: None,
            record_ids: Vec::new(),
            record_specs: Vec::new(),
            recording: true,
            sample_time: 0,
            peripherals,
            async_interval_us,
            async_accum_us: 0,
            breakpoints: BTreeSet::new(),
            micro_mode: false,
            measurement,
            measurement_ids,
            measurement_names,
            measurement_bits,
            measurement_mode: MeasurementMode::Step,
            measurement_max_size: DEFAULT_MEASURE_MAX_SIZE,
            measurement_enabled: true,
            real_time_drivers: Vec::new(),
            real_time_accum_us: Vec::new(),
            real_time_running: false,
        };
        let (ids, specs) = collect_record_specs(circuit, &sim.probes, &sim.model, &sim.pin_names);
        sim.record_ids = ids;
        sim.record_specs = specs;
        sim.refresh_input_cache();
        sim.record_sample();
        Ok(sim)
    }

    /// Rebuilds the model and probes from the stored `circuit` and `library`,
    /// resetting `steps` to `0` and `running` to `false`. Previously driven
    /// `In` values (value and high-Z mask) are preserved and re-applied after
    /// `init()`, followed by one settling `do_step()` so combinational outputs
    /// immediately reflect the restored inputs (`steps` stays `0`).
    pub fn reset(&mut self) -> Result<(), String> {
        self.stop_real_time_drivers();
        self.real_time_running = false;
        self.real_time_accum_us.clear();
        self.micro_mode = false;
        let selected_names = self.measurement_names.clone();
        let saved: Vec<(usize, u64, u64)> = self
            .inputs
            .iter()
            .map(|i| (i.element_index, i.value, i.high_z))
            .collect();
        let (built, peripherals) = collect_peripherals(|| {
            create_model_with_library_and_probes(&self.circuit, &self.library)
                .map_err(|e| e.message)
        });
        let (mut model, probes) = built?;
        register_breaks(&self.circuit, &probes, &mut model);
        register_probes(&self.circuit, &probes, &mut model);
        prepare_async_mode(&mut model)?;
        model.init();
        let init_error = model.error().map(|e| e.message.clone());
        model.clear_init_error_notification();

        for (ei, val, hz) in saved {
            if let Some(Some(sig)) = probes.element_pins.get(ei).and_then(|row| row.first())
                && *sig < model.signals.len()
            {
                model.drive(*sig, val, hz).map_err(|e| e.message)?;
            }
        }
        if model.is_running() {
            settle_model(&mut model);
        }

        self.async_interval_us = async_clock_interval_us(&model);
        self.async_accum_us = 0;
        self.model = model;
        self.probes = probes;
        self.peripherals = peripherals;
        self.inputs = collect_inputs(&self.circuit, &self.probes, &self.model);
        self.running = false;
        self.steps = 0;
        self.init_error = init_error;
        let (ids, specs) =
            collect_record_specs(&self.circuit, &self.probes, &self.model, &self.pin_names);
        self.record_ids = ids;
        self.record_specs = specs;
        self.recorder = None;
        self.sample_time = 0;
        self.rebuild_measurement_selection(&selected_names);
        self.refresh_input_cache();
        self.record_sample();
        Ok(())
    }

    /// Marks continuous simulation as running (the GUI drives it via `tick`).
    pub fn run(&mut self) {
        self.stop_real_time_drivers();
        self.real_time_running = false;
        self.micro_mode = false;
        self.running = true;
    }

    /// Java `G` (single gate stepping): runs the model in micro-step mode.
    pub fn run_micro(&mut self) {
        self.stop_real_time_drivers();
        self.real_time_running = false;
        self.micro_mode = true;
        self.running = true;
    }

    /// Whether continuous micro-step mode (`G`) is active.
    pub fn is_micro_mode(&self) -> bool {
        self.micro_mode
    }

    /// Stops continuous simulation and any real-time clock drivers.
    pub fn stop(&mut self) {
        self.running = false;
        self.stop_real_time_drivers();
        self.real_time_running = false;
    }

    /// Toggles the continuous-run flag.
    pub fn toggle_run(&mut self) {
        if self.running {
            self.stop();
        } else {
            self.run();
        }
    }

    /// Whether the continuous-run flag is set.
    pub fn is_running(&self) -> bool {
        self.running
    }

    /// Performs one explicit step and increments `steps()`: `model.do_step()`
    /// normally, or one `do_micro_step(false)` in async mode. Returns `true`
    /// if a model error occurred.
    pub fn step(&mut self) -> bool {
        let async_mode = self.model.is_async_mode();
        settle_model(&mut self.model);
        self.steps += 1;
        self.refresh_input_cache();
        self.record_measurement(if async_mode {
            MeasurementMode::MicroStep
        } else {
            MeasurementMode::Step
        });
        self.record_sample();
        self.model.is_error_occurred()
    }

    /// Java `V` (gate step): performs one `do_micro_step(false)` and
    /// increments `steps()`. Returns `true` if a model error occurred.
    pub fn micro_step(&mut self) -> bool {
        if self.model.is_error_occurred() || !self.model.is_running() {
            return true;
        }
        self.model.do_micro_step(false);
        self.steps += 1;
        self.refresh_input_cache();
        self.record_measurement(MeasurementMode::MicroStep);
        self.record_sample();
        self.model.is_error_occurred()
    }

    /// Java `C` (doClock): toggles the single clock output. In micro-step
    /// mode a pending micro step is executed first; if none is pending the
    /// clock is toggled without stepping. In full-step mode the clock is
    /// toggled and the model is stepped. Returns `true` if anything happened.
    pub fn clock_step(&mut self) -> bool {
        if self.real_time_running || self.model.clocks.len() != 1 {
            return false;
        }
        let clk = self.model.clocks[0].id;
        if self.micro_mode && !self.model.is_error_occurred() && self.model.is_running() {
            return !self.micro_step();
        }
        let v = !self.model.signals[clk].get_bool();
        if self.model.drive(clk, u64::from(v), 0).is_err() {
            return false;
        }
        if self.micro_mode {
            self.refresh_input_cache();
            self.record_measurement(MeasurementMode::MicroStep);
            self.record_sample();
        } else {
            self.model.do_step();
            self.steps += 1;
            self.refresh_input_cache();
            self.record_measurement(MeasurementMode::Step);
            self.record_sample();
        }
        true
    }

    /// Runs up to `max_steps` steps while `running` is set. Returns the number
    /// of steps actually executed. Stops automatically when `running` was false,
    /// the model errors, or the underlying model closes (`!is_running()`).
    pub fn tick(&mut self, max_steps: usize) -> usize {
        if self.model.is_async_mode() || self.micro_mode {
            return self.tick_micro(max_steps);
        }
        let mut executed = 0;
        while executed < max_steps {
            if !self.running {
                break;
            }
            if self.model.is_error_occurred() || !self.model.is_running() {
                self.running = false;
                break;
            }
            self.model.do_step();
            self.steps += 1;
            executed += 1;
            self.record_measurement(MeasurementMode::Step);
        }
        if self.model.is_error_occurred() || !self.model.is_running() {
            self.running = false;
        }
        self.refresh_input_cache();
        if executed > 0 {
            self.record_sample();
        }
        executed
    }

    /// Runs up to `max_steps` single `do_micro_step(false)` calls while
    /// `running` is set (Java micro-step mode). Returns the number of micro
    /// steps actually executed.
    pub fn tick_micro(&mut self, max_steps: usize) -> usize {
        let mut executed = 0;
        while executed < max_steps {
            if !self.running {
                break;
            }
            if self.model.is_error_occurred() || !self.model.is_running() {
                self.running = false;
                break;
            }
            self.model.do_micro_step(false);
            self.steps += 1;
            executed += 1;
            self.record_measurement(MeasurementMode::MicroStep);
        }
        if self.model.is_error_occurred() || !self.model.is_running() {
            self.running = false;
        }
        self.refresh_input_cache();
        if executed > 0 {
            self.record_sample();
        }
        executed
    }

    /// Advances the `AsyncSeq` real-time clock by `elapsed` (Java
    /// `AsyncSequentialClock`): every [`Simulation::async_interval_us`] performs
    /// one `do_micro_step(false)`. Catch-up is capped at [`MAX_ASYNC_CATCHUP`]
    /// micro steps per call so a stalled frame cannot spiral. Returns the
    /// number of micro steps executed.
    pub fn tick_async(&mut self, elapsed: Duration) -> usize {
        let Some(interval) = self.async_interval_us else {
            return 0;
        };
        if !self.running {
            return 0;
        }
        if self.model.is_error_occurred() || !self.model.is_running() {
            self.running = false;
            return 0;
        }
        let elapsed_us = u64::try_from(elapsed.as_micros()).unwrap_or(u64::MAX);
        self.async_accum_us = self.async_accum_us.saturating_add(elapsed_us);
        let mut executed = 0;
        while self.async_accum_us >= interval && executed < MAX_ASYNC_CATCHUP {
            self.async_accum_us -= interval;
            self.model.do_micro_step(false);
            self.steps += 1;
            executed += 1;
            self.record_measurement(MeasurementMode::MicroStep);
            if self.model.is_error_occurred() || !self.model.is_running() {
                self.running = false;
                break;
            }
        }
        if self.async_accum_us >= interval {
            self.async_accum_us %= interval;
        }
        self.refresh_input_cache();
        if executed > 0 {
            self.record_sample();
        }
        executed
    }

    /// Whether the model is in async mode (Java `Model.asyncMode`).
    pub fn is_async_mode(&self) -> bool {
        self.model.is_async_mode()
    }

    /// Whether an `AsyncSeq` real-time clock drives the model.
    pub fn has_async_clock(&self) -> bool {
        self.async_interval_us.is_some()
    }

    /// Async clock interval in microseconds (`None` without a real-time clock).
    pub fn async_interval_us(&self) -> Option<u64> {
        self.async_interval_us
    }

    /// Toggles an interactive breakpoint on `element_index` (the element's
    /// first output signal, or the `brk` input for a `Break` element).
    /// Returns `true` when the breakpoint is now set.
    pub fn toggle_breakpoint(&mut self, element_index: usize) -> bool {
        if self.breakpoints.remove(&element_index) {
            return false;
        }
        if self.breakpoint_signal(element_index).is_some() {
            self.breakpoints.insert(element_index);
            true
        } else {
            false
        }
    }

    /// Whether `element_index` has an interactive breakpoint.
    pub fn is_breakpoint(&self, element_index: usize) -> bool {
        self.breakpoints.contains(&element_index)
    }

    /// All interactive breakpoint element indices in ascending order.
    pub fn breakpoints(&self) -> Vec<usize> {
        self.breakpoints.iter().copied().collect()
    }

    /// Removes all interactive breakpoints.
    pub fn clear_breakpoints(&mut self) {
        self.breakpoints.clear();
    }

    /// Signal watched by an interactive breakpoint on `element_index`.
    pub fn breakpoint_signal(&self, element_index: usize) -> Option<SignalId> {
        let el = self.circuit.elements.get(element_index)?;
        let row = self.probes.element_pins.get(element_index)?;
        if el.element_name == "Break" {
            return row.first().copied().flatten();
        }
        let dirs = self.element_pin_dirs(el);
        let pos = dirs
            .iter()
            .position(|d| matches!(d, PinDir::Output))
            .or_else(|| row.iter().position(|s| s.is_some()))?;
        row.get(pos).copied().flatten()
    }

    fn element_pin_dirs(&self, el: &DigElement) -> Vec<PinDir> {
        if (el.element_name.ends_with(".dig") || self.library.resolve(&el.element_name).is_some())
            && let Ok(child) = self.library.load(&el.element_name)
            && let Ok(ports) = subcircuit_ports(&child)
            && let Ok(pins) = custom_element_pins(el, &child, &ports)
        {
            return pins.into_iter().map(|p| p.dir).collect();
        }
        element_pins(el)
            .map(|ps| ps.into_iter().map(|p| p.dir).collect())
            .unwrap_or_default()
    }

    fn breakpoint_breaks(&self) -> Vec<BreakRef> {
        self.breakpoints
            .iter()
            .filter_map(|&ei| {
                let input = self.breakpoint_signal(ei)?;
                let label = self
                    .circuit
                    .elements
                    .get(ei)
                    .map(|el| {
                        let l = el.attributes.label();
                        if l.trim().is_empty() {
                            format!("{} #{ei}", el.element_name)
                        } else {
                            l
                        }
                    })
                    .unwrap_or_else(|| format!("#{ei}"));
                Some(BreakRef {
                    input,
                    label,
                    cycles: u32::MAX,
                    enabled: true,
                })
            })
            .collect()
    }

    /// Java `B` (run to break in single gate mode): micro steps until a
    /// `Break` element or an interactive breakpoint sees a rising edge.
    pub fn run_to_break(&mut self) -> RunToBreakOutcome {
        let extra = self.breakpoint_breaks();
        let has_breaks = !self.model.breaks.is_empty() || !extra.is_empty();
        let before = self.model.step_counter;
        let outcome = if !has_breaks {
            self.model.do_step();
            if self.model.is_error_occurred() || !self.model.is_running() {
                RunToBreakOutcome::Error(self.error_message().unwrap_or_default())
            } else {
                RunToBreakOutcome::Stable
            }
        } else {
            match self.model.run_to_break_micro_extra(&extra, -1) {
                Some(info) => RunToBreakOutcome::Break(info),
                None => {
                    if self.model.is_error_occurred() || !self.model.is_running() {
                        RunToBreakOutcome::Error(self.error_message().unwrap_or_default())
                    } else {
                        RunToBreakOutcome::Stable
                    }
                }
            }
        };
        let delta = self.model.step_counter.wrapping_sub(before) as u64;
        self.steps += delta;
        self.refresh_input_cache();
        self.record_measurement(MeasurementMode::MicroStep);
        self.record_sample();
        outcome
    }

    /// Java `F7` (run to break): full steps with the single clock toggled
    /// until a break point is reached, or until the circuit stabilizes when no
    /// break points are configured.
    pub fn fast_forward(&mut self) -> RunToBreakOutcome {
        let extra = self.breakpoint_breaks();
        let has_breaks = !self.model.breaks.is_empty() || !extra.is_empty();
        let before = self.model.step_counter;
        let outcome = if !has_breaks {
            self.model.do_step();
            if self.model.is_error_occurred() || !self.model.is_running() {
                RunToBreakOutcome::Error(self.error_message().unwrap_or_default())
            } else {
                RunToBreakOutcome::Stable
            }
        } else if self.model.clocks.len() != 1 {
            RunToBreakOutcome::NoClock
        } else {
            match self.model.run_to_break_extra(&extra, -1) {
                Some(info) => RunToBreakOutcome::Break(info),
                None => {
                    if self.model.is_error_occurred() || !self.model.is_running() {
                        RunToBreakOutcome::Error(self.error_message().unwrap_or_default())
                    } else {
                        RunToBreakOutcome::Stable
                    }
                }
            }
        };
        let delta = self.model.step_counter.wrapping_sub(before) as u64;
        self.steps += delta;
        self.refresh_input_cache();
        self.record_measurement(MeasurementMode::Step);
        self.record_sample();
        outcome
    }

    /// Real-time `Clock` elements (`runRealTime=true` and `frequency > 0`).
    pub fn real_time_clocks(&self) -> Vec<RealTimeClockInfo> {
        self.model
            .clocks
            .iter()
            .filter(|c| c.frequency > 0)
            .map(|c| {
                let interval_us = 500_000u64 / u64::from(c.frequency.max(1));
                RealTimeClockInfo {
                    signal: c.id,
                    label: c.label.clone(),
                    frequency: c.frequency,
                    interval_us,
                    fast: interval_us < 1,
                }
            })
            .collect()
    }

    /// Whether any `Clock` element runs in real time.
    pub fn has_real_time_clock(&self) -> bool {
        self.model.clocks.iter().any(|c| c.frequency > 0)
    }

    /// Number of clocks with `500000 / frequency < 1` (Java thread runners).
    pub fn fast_clock_count(&self) -> usize {
        self.model
            .clocks
            .iter()
            .filter(|c| c.frequency > 0 && 500_000u64 / u64::from(c.frequency) < 1)
            .count()
    }

    /// Java `err_moreThanOneFastClock`: more than one clock above 500 kHz is
    /// rejected when starting real-time simulation.
    pub fn validate_real_time_clocks(&self) -> Result<(), String> {
        if self.fast_clock_count() > 1 {
            Err(ERR_MORE_THAN_ONE_FAST_CLOCK.to_string())
        } else {
            Ok(())
        }
    }

    /// Starts real-time clock drivers (Java `Main.createAndStartModel` with
    /// `globalRunClock=true`). Returns `Err(err_moreThanOneFastClock)` when
    /// more than one high-frequency clock is present.
    pub fn start_real_time(&mut self) -> Result<(), String> {
        self.validate_real_time_clocks()?;
        self.stop_real_time_drivers();
        let clocks = self.real_time_clocks();
        for c in &clocks {
            self.real_time_drivers
                .push(RealTimeClockDriver::spawn(c.signal, c.interval_us));
        }
        self.real_time_accum_us = vec![0; clocks.len()];
        self.real_time_running = !clocks.is_empty();
        self.micro_mode = false;
        self.running = true;
        Ok(())
    }

    /// Stops real-time clock drivers and joins their threads.
    pub fn stop_real_time(&mut self) {
        self.stop_real_time_drivers();
        self.real_time_running = false;
        self.running = false;
    }

    /// Whether real-time clock drivers are running.
    pub fn is_real_time_running(&self) -> bool {
        self.real_time_running
    }

    fn stop_real_time_drivers(&mut self) {
        for driver in &mut self.real_time_drivers {
            driver.stop();
        }
        self.real_time_drivers.clear();
    }

    /// Drains pending ticks from the real-time clock threads and toggles the
    /// corresponding clock signals (each toggle followed by `do_step()`).
    /// Returns the number of steps executed.
    pub fn poll_real_time(&mut self) -> usize {
        if !self.running || self.real_time_drivers.is_empty() {
            return 0;
        }
        let mut pending: Vec<SignalId> = Vec::new();
        for driver in &mut self.real_time_drivers {
            let n = driver.drain(MAX_REAL_TIME_CATCHUP);
            for _ in 0..n {
                pending.push(driver.clock);
            }
        }
        let mut executed = 0;
        for clock in pending {
            if executed >= MAX_REAL_TIME_CATCHUP {
                break;
            }
            if self.model.is_error_occurred() || !self.model.is_running() {
                self.running = false;
                break;
            }
            let cur = self.model.signals[clock].get_bool();
            let _ = self.model.drive(clock, u64::from(!cur), 0);
            self.record_measurement(MeasurementMode::MicroStep);
            self.model.do_step();
            self.steps += 1;
            executed += 1;
            self.record_measurement(MeasurementMode::Step);
        }
        if self.model.is_error_occurred() || !self.model.is_running() {
            self.running = false;
            self.stop_real_time_drivers();
            self.real_time_running = false;
        }
        self.refresh_input_cache();
        if executed > 0 {
            self.record_sample();
        }
        executed
    }

    /// Elapsed-time driven real-time clock (GPUI timer style): toggles each
    /// real-time clock every `500000 / frequency` µs and runs `do_step()`.
    /// Returns the number of steps executed.
    pub fn tick_real_time(&mut self, elapsed: Duration) -> usize {
        if !self.running {
            return 0;
        }
        if self.model.is_error_occurred() || !self.model.is_running() {
            self.running = false;
            return 0;
        }
        let clocks = self.real_time_clocks();
        if clocks.is_empty() {
            return 0;
        }
        if self.real_time_accum_us.len() != clocks.len() {
            self.real_time_accum_us = vec![0; clocks.len()];
        }
        let elapsed_us = u64::try_from(elapsed.as_micros()).unwrap_or(u64::MAX);
        let mut executed = 0;
        for (i, c) in clocks.iter().enumerate() {
            if executed >= MAX_REAL_TIME_CATCHUP {
                break;
            }
            let interval = c.interval_us.max(1);
            let mut due = if c.fast {
                1
            } else {
                self.real_time_accum_us[i] = self.real_time_accum_us[i].saturating_add(elapsed_us);
                let n = self.real_time_accum_us[i] / interval;
                self.real_time_accum_us[i] %= interval;
                n
            };
            while due > 0 && executed < MAX_REAL_TIME_CATCHUP {
                due -= 1;
                if self.model.is_error_occurred() || !self.model.is_running() {
                    self.running = false;
                    break;
                }
                let cur = self.model.signals[c.signal].get_bool();
                let _ = self.model.drive(c.signal, u64::from(!cur), 0);
                self.record_measurement(MeasurementMode::MicroStep);
                self.model.do_step();
                self.steps += 1;
                executed += 1;
                self.record_measurement(MeasurementMode::Step);
            }
            if !self.running {
                break;
            }
        }
        if self.model.is_error_occurred() || !self.model.is_running() {
            self.running = false;
            self.stop_real_time_drivers();
            self.real_time_running = false;
        }
        self.refresh_input_cache();
        if executed > 0 {
            self.record_sample();
        }
        executed
    }

    /// All signals selectable for measurement (Java `Model.getSignalsCopy()`
    /// filtered by `showInGraph`).
    pub fn measurement_signals(&self) -> Vec<MeasurementSignal> {
        let mut out: Vec<MeasurementSignal> = Vec::new();
        for reg in &self.model.registered_signals {
            if reg.id >= self.model.signals.len() || out.iter().any(|s| s.signal == reg.id) {
                continue;
            }
            let s = &self.model.signals[reg.id];
            if !s.show_in_graph {
                continue;
            }
            out.push(MeasurementSignal {
                signal: reg.id,
                name: reg.name.clone(),
                bits: s.bits,
            });
        }
        out
    }

    /// Names of all selectable measurement signals.
    pub fn measurement_signal_names(&self) -> Vec<String> {
        self.measurement_signals()
            .into_iter()
            .map(|s| s.name)
            .collect()
    }

    /// Currently selected measurement signal names (column order).
    pub fn measurement_column_names(&self) -> Vec<String> {
        self.measurement_names.clone()
    }

    /// Currently selected measurement signal ids (column order).
    pub fn measurement_signal_ids(&self) -> Vec<SignalId> {
        self.measurement_ids.clone()
    }

    /// Column formatting info for the current measurement selection (Java
    /// `GraphDialog.createColumnsInfo`).
    pub fn measurement_columns_info(&self) -> Vec<ColumnInfo> {
        self.measurement_bits
            .iter()
            .map(|&bits| ColumnInfo::new(Some(ValueFormat::Default), bits))
            .collect()
    }

    /// Selects measurement signals by name (order = column order). Clears the
    /// recorded table. Returns the number of selected signals.
    pub fn set_measurement_signals(&mut self, names: &[String]) -> usize {
        let available = self.measurement_signals();
        let mut ids = Vec::new();
        let mut selected_names = Vec::new();
        let mut bits = Vec::new();
        for name in names {
            let Some(sig) = available.iter().find(|s| &s.name == name) else {
                continue;
            };
            if ids.contains(&sig.signal) {
                continue;
            }
            ids.push(sig.signal);
            selected_names.push(sig.name.clone());
            bits.push(sig.bits);
            if ids.len() >= MAX_MEASURE_SIGNALS {
                break;
            }
        }
        self.measurement_ids = ids;
        self.measurement_names = selected_names;
        self.measurement_bits = bits;
        self.measurement = ValueTable::new(self.measurement_names.clone())
            .with_max_size(self.measurement_max_size);
        self.measurement_ids.len()
    }

    /// Selects measurement signals by model signal id (order = column order).
    pub fn set_measurement_signal_ids(&mut self, ids: &[SignalId]) -> usize {
        let available = self.measurement_signals();
        let mut names = Vec::new();
        for id in ids {
            if let Some(sig) = available.iter().find(|s| s.signal == *id) {
                names.push(sig.name.clone());
            }
        }
        self.set_measurement_signals(&names)
    }

    /// Applies a persisted ordering (Java `OrderMerger`) to the current
    /// selection and clears the table. Returns the new column names.
    pub fn apply_measurement_ordering(&mut self, ordering: &[String]) -> Vec<String> {
        let ordered = merge_ordering(ordering, &self.measurement_names);
        self.set_measurement_signals(&ordered);
        self.measurement_names.clone()
    }

    /// Reorders the current selection by moving column `from` to `to` (drag
    /// and drop). Clears the table. Returns the new column names.
    pub fn reorder_measurement_column(&mut self, from: usize, to: usize) -> Vec<String> {
        let mut names = self.measurement_names.clone();
        if from < names.len() && to < names.len() && from != to {
            let name = names.remove(from);
            names.insert(to, name);
            self.set_measurement_signals(&names);
        }
        self.measurement_names.clone()
    }

    /// Current measurement mode (STEP / MICROSTEP).
    pub fn measurement_mode(&self) -> MeasurementMode {
        self.measurement_mode
    }

    /// Changes the measurement mode and clears the table.
    pub fn set_measurement_mode(&mut self, mode: MeasurementMode) {
        if self.measurement_mode != mode {
            self.measurement_mode = mode;
            self.measurement.clear();
        }
    }

    /// Maximum number of rows kept by the measurement table.
    pub fn measurement_max_size(&self) -> usize {
        self.measurement_max_size
    }

    /// Sets the measurement table row limit (Java `SETTINGS_MAX_STEP_COUNT`).
    pub fn set_measurement_max_size(&mut self, max: usize) {
        self.measurement_max_size = max.max(1);
        self.measurement.set_max_size(self.measurement_max_size);
    }

    /// Whether measurement sampling is enabled.
    pub fn measurement_enabled(&self) -> bool {
        self.measurement_enabled
    }

    /// Enables or disables measurement sampling.
    pub fn set_measurement_enabled(&mut self, on: bool) {
        self.measurement_enabled = on;
    }

    /// The recorded measurement table (Java `ValueTableObserver.getLogData`).
    pub fn measurement_table(&self) -> &ValueTable {
        &self.measurement
    }

    /// Number of recorded measurement rows.
    pub fn measurement_rows(&self) -> usize {
        self.measurement.get_table_rows()
    }

    /// Number of measurement columns.
    pub fn measurement_columns(&self) -> usize {
        self.measurement.get_columns()
    }

    /// CSV export of the measurement table (Java `ValueTable.saveCSV`).
    pub fn measurement_save_csv(&self) -> String {
        let info = self.measurement_columns_info();
        self.measurement.save_csv(Some(&info))
    }

    /// Clears all recorded measurement rows.
    pub fn clear_measurement(&mut self) {
        self.measurement.clear();
    }

    fn rebuild_measurement_selection(&mut self, preferred: &[String]) {
        let available = self.measurement_signals();
        let mut names: Vec<String> = Vec::new();
        for name in preferred {
            if available.iter().any(|s| &s.name == name) && !names.contains(name) {
                names.push(name.clone());
            }
        }
        if names.is_empty() {
            names = available.iter().map(|s| s.name.clone()).collect();
        }
        self.set_measurement_signals(&names);
    }

    fn record_measurement(&mut self, mode: MeasurementMode) {
        if !self.measurement_enabled
            || self.measurement_mode != mode
            || self.measurement_ids.is_empty()
        {
            return;
        }
        let values: Vec<DataValue> = self
            .measurement_ids
            .iter()
            .map(|&id| {
                let s = &self.model.signals[id];
                DataValue::from_parts(s.value_high_z_zero(), s.high_z(), s.bits)
            })
            .collect();
        self.measurement.add_values(&values, "");
    }

    /// Settles pending internal micro-steps with one `do_step()` without
    /// advancing the explicit `steps()` counter. Returns whether a model error
    /// is present.
    pub fn advance(&mut self) -> bool {
        self.record_measurement(MeasurementMode::MicroStep);
        let async_mode = self.model.is_async_mode();
        settle_model(&mut self.model);
        self.refresh_input_cache();
        self.record_measurement(if async_mode {
            MeasurementMode::MicroStep
        } else {
            MeasurementMode::Step
        });
        self.record_sample();
        self.model.is_error_occurred()
    }

    /// Drives a top-level `In` element's output signal with `value` / `high_z`
    /// and immediately settles the network (`do_step()`), so downstream
    /// combinational pins/wires are up to date on return. Does not change
    /// `steps()` or the `running` flag.
    pub fn set_input(
        &mut self,
        element_index: usize,
        value: u64,
        high_z: u64,
    ) -> Result<(), String> {
        let sig = self.input_signal(element_index)?;
        self.model
            .drive(sig, value, high_z)
            .map_err(|e| e.message)?;
        self.record_measurement(MeasurementMode::MicroStep);
        let async_mode = self.model.is_async_mode();
        if self.model.is_running() {
            settle_model(&mut self.model);
        }
        self.refresh_input_cache();
        self.record_measurement(if async_mode {
            MeasurementMode::MicroStep
        } else {
            MeasurementMode::Step
        });
        self.record_sample();
        Ok(())
    }

    /// Flips the least significant bit of a top-level `In` element (driving
    /// `high_z = 0`, so a high-Z input becomes actively driven) and settles the
    /// network like [`Simulation::set_input`].
    pub fn toggle_input(&mut self, element_index: usize) -> Result<(), String> {
        let sig = self.input_signal(element_index)?;
        let cur = self.model.signal(sig).value_high_z_zero();
        let next = cur ^ 1;
        self.set_input(element_index, next, 0)
    }

    /// Current logic level per top-level `circuit.wires` entry, in wire order
    /// (`None` when the wire has no model signal). Always has length
    /// `circuit.wires.len()`.
    /// Bit width of the signal connected to each wire (`None` when the wire
    /// is not connected to a signal).
    pub fn wire_widths(&self) -> Vec<Option<u32>> {
        (0..self.circuit.wires.len())
            .map(|i| {
                self.probes
                    .wires
                    .get(i)
                    .copied()
                    .flatten()
                    .filter(|sig| *sig < self.model.signals.len())
                    .map(|sig| self.model.signals[sig].bits)
            })
            .collect()
    }

    pub fn wire_states(&self) -> Vec<Option<WireLogic>> {
        (0..self.circuit.wires.len())
            .map(|i| {
                self.probes
                    .wires
                    .get(i)
                    .copied()
                    .flatten()
                    .filter(|sig| *sig < self.model.signals.len())
                    .map(|sig| wire_logic_of(&self.model, sig))
            })
            .collect()
    }

    /// Snapshot of every pin of `element_index` (empty for out-of-range
    /// indices). Pin order matches `probes.element_pins[element_index]`.
    pub fn element_pin_snapshot(&self, element_index: usize) -> Vec<PinSnapshot> {
        let Some(row) = self.probes.element_pins.get(element_index) else {
            return Vec::new();
        };
        row.iter()
            .enumerate()
            .map(|(pi, sig)| {
                let name = self
                    .pin_names
                    .get(element_index)
                    .and_then(|names| names.get(pi))
                    .cloned()
                    .unwrap_or_else(|| format!("pin{pi}"));
                match sig.filter(|s| *s < self.model.signals.len()) {
                    Some(id) => {
                        let s = self.model.signal(id);
                        PinSnapshot {
                            name,
                            value: s.value_high_z_zero(),
                            bits: s.bits,
                            logic: Some(wire_logic_of(&self.model, id)),
                        }
                    }
                    None => PinSnapshot {
                        name,
                        value: 0,
                        bits: 0,
                        logic: None,
                    },
                }
            })
            .collect()
    }

    /// Reads `(value, high_z)` of the named pin on `element_index`.
    /// `pin_name` matches the pin name (`"in"`/`"out"`/`"In_1"`...) or, as a
    /// convenience, the element's `Label`. Returns `None` if not found or the
    /// pin is not connected to a signal.
    pub fn element_output_value(&self, element_index: usize, pin_name: &str) -> Option<(u64, u64)> {
        let row = self.probes.element_pins.get(element_index)?;
        let names = self.pin_names.get(element_index);
        let pos = names
            .and_then(|ns| ns.iter().position(|n| n == pin_name))
            .or_else(|| {
                let el = self.circuit.elements.get(element_index)?;
                let label = el.attributes.label();
                if !label.is_empty() && label == pin_name {
                    Some(0)
                } else {
                    None
                }
            })?;
        let sig = (*row.get(pos)?)?;
        let s = self.model.signals.get(sig)?;
        Some((s.value_high_z_zero(), s.high_z()))
    }

    /// Reads `(value, high_z)` of a model signal, or `None` for an invalid id.
    pub fn signal_value(&self, sig: SignalId) -> Option<(u64, u64)> {
        let s = self.model.signals.get(sig)?;
        Some((s.value_high_z_zero(), s.high_z()))
    }

    /// Per top-level element index logic level of its first pin (used for the
    /// lit LED state and `In` value badges). `None` when the pin has no signal.
    pub fn element_levels(&self) -> Vec<Option<u8>> {
        (0..self.circuit.elements.len())
            .map(|i| {
                self.element_pin_snapshot(i)
                    .into_iter()
                    .next()
                    .and_then(|p| p.logic)
                    .map(level_u8)
            })
            .collect()
    }

    /// Convenience readout for an `LED`/`Out` element (its input pin's logic
    /// level), or `None` for other/out-of-range elements.
    pub fn led_value(&self, element_index: usize) -> Option<WireLogic> {
        let el = self.circuit.elements.get(element_index)?;
        if !matches!(el.element_name.as_str(), "LED" | "Out") {
            return None;
        }
        self.element_pin_snapshot(element_index)
            .into_iter()
            .next()
            .and_then(|p| p.logic)
    }

    /// Lists all driveable top-level `In` inputs as `(element_index, name,
    /// current_value, bits)` with fresh values from the model.
    pub fn input_signals(&self) -> Vec<(usize, String, u64, u32)> {
        self.inputs
            .iter()
            .map(|i| {
                let (value, bits) = self
                    .model
                    .signals
                    .get(i.signal)
                    .map(|s| (s.value_high_z_zero(), s.bits))
                    .unwrap_or((i.value, i.bits));
                (i.element_index, i.name.clone(), value, bits)
            })
            .collect()
    }

    /// Model error message, if a runtime error occurred (or an init-phase
    /// error closed the model).
    pub fn error_message(&self) -> Option<String> {
        self.model
            .error()
            .map(|e| e.message.clone())
            .or_else(|| self.init_error.clone())
    }

    /// Number of explicit steps executed via `step` / `tick`.
    pub fn steps(&self) -> u64 {
        self.steps
    }

    /// Read-only access to the underlying model (e.g. `inputs`/`outputs`).
    pub fn model(&self) -> &Model {
        &self.model
    }

    /// Mutable access to the underlying model for advanced inspector tooling.
    /// Call [`Simulation::advance`] after driving signals through it.
    /// Peripheral instances collected while the current model was built.
    pub fn peripherals(&self) -> &[PeripheralInstance] {
        &self.peripherals
    }

    pub fn model_mut(&mut self) -> &mut Model {
        &mut self.model
    }

    /// Access to the top-level element/wire signal probes.
    pub fn probes(&self) -> &ModelProbes {
        &self.probes
    }

    /// Zero-copy snapshot of the recorded waveform samples, or `None` when
    /// nothing has been recorded yet.
    pub fn recorder_snapshot(&self) -> Option<RecorderSnapshot> {
        self.recorder.as_ref().map(|r| r.snapshot())
    }

    /// Clears the recorded waveform samples (the next sample restarts at 0).
    pub fn clear_recorder(&mut self) {
        if let Some(r) = &mut self.recorder {
            r.clear();
        }
        self.sample_time = 0;
    }

    /// Whether new samples are recorded into the waveform buffer.
    pub fn recording(&self) -> bool {
        self.recording
    }

    /// Enables or disables waveform recording.
    pub fn set_recording(&mut self, on: bool) {
        self.recording = on;
    }

    /// Number of signal columns recorded for the waveform view.
    pub fn recorded_signal_count(&self) -> usize {
        self.record_ids.len()
    }

    fn record_sample(&mut self) {
        if !self.recording || self.record_ids.is_empty() {
            return;
        }
        if self.recorder.is_none() {
            if self.record_specs.len() != self.record_ids.len() {
                return;
            }
            self.recorder = Some(Recorder::new(self.record_specs.clone(), MAX_RECORD_SAMPLES));
        }
        self.sample_time += 1;
        let time = self.sample_time;
        let Self {
            recorder,
            model,
            record_ids,
            ..
        } = self;
        if let Some(r) = recorder {
            r.record_model(time, model, record_ids);
        }
    }

    fn input_signal(&self, element_index: usize) -> Result<SignalId, String> {
        self.inputs
            .iter()
            .find(|i| i.element_index == element_index)
            .map(|i| i.signal)
            .ok_or_else(|| format!("Element {element_index} is not a driveable top-level In input"))
    }

    fn refresh_input_cache(&mut self) {
        for info in &mut self.inputs {
            if let Some(s) = self.model.signals.get(info.signal) {
                info.value = s.value_high_z_zero();
                info.bits = s.bits;
                info.high_z = s.high_z();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use digital_components::pins::PinDir;
    use digital_formats::DigFile;
    use std::path::Path;

    /// Helper that builds inline `.dig` XML using absolute pin coordinates
    /// computed by `pins::element_pins`, so wires always land on real pins.
    type SpecElement = (String, String, i64, i64, Vec<(String, String)>);

    struct CircuitSpec {
        elements: Vec<SpecElement>,
    }

    impl CircuitSpec {
        fn new() -> Self {
            Self {
                elements: Vec::new(),
            }
        }

        fn add(&mut self, name: &str, label: &str, x: i64, y: i64) -> usize {
            self.add_attrs(name, label, x, y, &[])
        }

        fn add_attrs(
            &mut self,
            name: &str,
            label: &str,
            x: i64,
            y: i64,
            attrs: &[(&str, &str)],
        ) -> usize {
            let idx = self.elements.len();
            self.elements.push((
                name.to_string(),
                label.to_string(),
                x,
                y,
                attrs
                    .iter()
                    .map(|(k, v)| (k.to_string(), v.to_string()))
                    .collect(),
            ));
            idx
        }

        fn build(&self, links: &[(usize, &str, usize, &str)]) -> CircuitData {
            let mut xml =
                String::from("<circuit><version>1</version><attributes/><visualElements>");
            for (name, label, x, y, attrs) in &self.elements {
                xml.push_str("<visualElement><elementName>");
                xml.push_str(name);
                xml.push_str("</elementName>");
                if label.is_empty() && attrs.is_empty() {
                    xml.push_str("<elementAttributes/>");
                } else {
                    xml.push_str("<elementAttributes>");
                    if !label.is_empty() {
                        xml.push_str(&format!(
                            "<entry><string>Label</string><string>{label}</string></entry>"
                        ));
                    }
                    for (k, v) in attrs {
                        xml.push_str(&format!(
                            "<entry><string>{k}</string><string>{v}</string></entry>"
                        ));
                    }
                    xml.push_str("</elementAttributes>");
                }
                xml.push_str(&format!("<pos x=\"{x}\" y=\"{y}\"/></visualElement>"));
            }
            xml.push_str("</visualElements><wires>");

            let bare = format!("{xml}</wires></circuit>");
            let parsed = DigFile::parse(&bare, None).unwrap().circuit();
            let pin_pos = |ei: usize, pin_name: &str| -> (i64, i64) {
                let el = &parsed.elements[ei];
                let pins = element_pins(el).unwrap();
                let p = pins
                    .iter()
                    .find(|p| p.name == pin_name)
                    .unwrap_or_else(|| panic!("pin {pin_name} missing on {}", el.element_name));
                assert!(matches!(
                    p.dir,
                    PinDir::Input | PinDir::Output | PinDir::Both
                ));
                p.pos
            };

            for &(fe, fp, te, tp) in links {
                let (x1, y1) = pin_pos(fe, fp);
                let (x2, y2) = pin_pos(te, tp);
                // Axis-aligned L route (skipping zero-length legs) with an
                // explicit shared corner endpoint so both legs join one net.
                let (cx, cy) = (x2, y1);
                if (x1, y1) != (cx, cy) {
                    xml.push_str(&format!(
                        "<wire><p1 x=\"{x1}\" y=\"{y1}\"/><p2 x=\"{cx}\" y=\"{cy}\"/></wire>"
                    ));
                }
                if (cx, cy) != (x2, y2) {
                    xml.push_str(&format!(
                        "<wire><p1 x=\"{cx}\" y=\"{cy}\"/><p2 x=\"{x2}\" y=\"{y2}\"/></wire>"
                    ));
                }
            }
            xml.push_str("</wires></circuit>");
            DigFile::parse(&xml, None).unwrap().circuit()
        }
    }

    fn full_adder_circuit() -> CircuitData {
        let mut s = CircuitSpec::new();
        // 0: A, 1: B, 2: Cin, 3: XOr1, 4: And1, 5: XOr2(Sum), 6: And2, 7: Or(Carry), 8: Out Sum, 9: Out Carry
        s.add("In", "A", 0, 0);
        s.add("In", "B", 0, 100);
        s.add("In", "Cin", 0, 200);
        s.add("XOr", "", 200, 0);
        s.add("And", "", 200, 120);
        s.add("XOr", "", 440, 20);
        s.add("And", "", 440, 160);
        s.add("Or", "", 680, 120);
        s.add("Out", "Sum", 920, 40);
        s.add("Out", "Carry", 920, 140);

        let links = [
            (0, "out", 3, "In_1"),
            (1, "out", 3, "In_2"),
            (3, "out", 5, "In_1"),
            (2, "out", 5, "In_2"),
            (0, "out", 4, "In_1"),
            (1, "out", 4, "In_2"),
            (3, "out", 6, "In_1"),
            (2, "out", 6, "In_2"),
            (4, "out", 7, "In_1"),
            (6, "out", 7, "In_2"),
            (5, "out", 8, "in"),
            (7, "out", 9, "in"),
        ];
        s.build(&links)
    }

    fn sum_idx() -> usize {
        8
    }

    fn carry_idx() -> usize {
        9
    }

    #[test]
    fn wire_logic_and_level_codes() {
        let mut m = Model::new();
        let id = m.add_signal(digital_core::model::Signal::new("t", 1));
        m.drive(id, 0, 0).unwrap();
        assert_eq!(wire_logic_of(&m, id), WireLogic::Low);
        assert_eq!(level_u8(WireLogic::Low), 0);
        m.drive(id, 1, 0).unwrap();
        assert_eq!(wire_logic_of(&m, id), WireLogic::High);
        assert_eq!(level_u8(WireLogic::High), 1);
        m.drive(id, 0, 1).unwrap();
        assert_eq!(wire_logic_of(&m, id), WireLogic::HighZ);
        assert_eq!(level_u8(WireLogic::HighZ), 2);
        assert_eq!(level_u8(WireLogic::Unknown), 3);
        assert_eq!(wire_logic_of(&m, 9999), WireLogic::Unknown);

        // Multi-bit partial high-Z is Unknown, full high-Z is HighZ.
        let bus = m.add_signal(digital_core::model::Signal::new("bus", 4));
        m.drive(bus, 5, 0b0010).unwrap();
        assert_eq!(wire_logic_of(&m, bus), WireLogic::Unknown);
        m.drive(bus, 0, 0b1111).unwrap();
        assert_eq!(wire_logic_of(&m, bus), WireLogic::HighZ);
        m.drive(bus, 0b0010, 0).unwrap();
        assert_eq!(wire_logic_of(&m, bus), WireLogic::High);
    }

    #[test]
    fn full_adder_initial_inputs_and_set_input_truth_table() {
        let circuit = full_adder_circuit();
        let mut sim = Simulation::new(&circuit, &Library::empty()).unwrap();
        assert_eq!(sim.inputs.len(), 3);
        assert!(!sim.is_running());
        assert_eq!(sim.steps(), 0);

        for a in 0..=1u64 {
            for b in 0..=1u64 {
                for c in 0..=1u64 {
                    sim.set_input(0, a, 0).unwrap();
                    sim.set_input(1, b, 0).unwrap();
                    sim.set_input(2, c, 0).unwrap();
                    let total = a + b + c;
                    let sum = sim.element_output_value(sum_idx(), "in").unwrap();
                    let carry = sim.element_output_value(carry_idx(), "in").unwrap();
                    assert_eq!(sum.0, total & 1, "Sum for a={a} b={b} c={c}");
                    assert_eq!(sum.1, 0);
                    assert_eq!(carry.0, (total >> 1) & 1, "Carry for a={a} b={b} c={c}");
                    assert_eq!(
                        sim.led_value(sum_idx()),
                        if total & 1 == 1 {
                            Some(WireLogic::High)
                        } else {
                            Some(WireLogic::Low)
                        }
                    );
                }
            }
        }
        // Element Label lookup and Out inspector fields also work.
        // After the loops above, inputs are A=1, B=1, Cin=1 -> Sum=1, Carry=1.
        assert_eq!(sim.element_output_value(sum_idx(), "Sum"), Some((1, 0)));
        let snap = sim.element_pin_snapshot(sum_idx());
        assert_eq!(snap.len(), 1);
        assert_eq!(snap[0].name, "in");
        assert_eq!(snap[0].bits, 1);
        assert_eq!(snap[0].value, 1);
        assert_eq!(snap[0].logic, Some(WireLogic::High));
    }

    #[test]
    fn full_adder_toggle_and_input_signals() {
        let circuit = full_adder_circuit();
        let mut sim = Simulation::new(&circuit, &Library::empty()).unwrap();

        // 0,0,0 -> 0,0
        assert_eq!(sim.element_output_value(sum_idx(), "in"), Some((0, 0)));
        assert_eq!(sim.element_output_value(carry_idx(), "in"), Some((0, 0)));

        sim.toggle_input(0).unwrap(); // A=1
        assert_eq!(sim.element_output_value(sum_idx(), "in"), Some((1, 0)));
        sim.toggle_input(1).unwrap(); // B=1 -> sum 0 carry 1
        assert_eq!(sim.element_output_value(sum_idx(), "in"), Some((0, 0)));
        assert_eq!(sim.element_output_value(carry_idx(), "in"), Some((1, 0)));
        sim.toggle_input(1).unwrap(); // B=0 -> sum 1 carry 0
        assert_eq!(sim.element_output_value(sum_idx(), "in"), Some((1, 0)));
        sim.toggle_input(0).unwrap(); // back to 0,0,0
        assert_eq!(sim.element_output_value(sum_idx(), "in"), Some((0, 0)));

        let listed = sim.input_signals();
        assert_eq!(listed.len(), 3);
        assert_eq!(listed[0].0, 0);
        assert_eq!(listed[0].1, "A");
        assert_eq!(listed[0].2, 0);
        assert_eq!(listed[0].3, 1);

        // Full truth table by toggling from 0,0,0 state.
        let mut state = (0u64, 0u64, 0u64);
        for target in 0..8u64 {
            let want = (target & 1, (target >> 1) & 1, (target >> 2) & 1);
            while state.0 != want.0 {
                sim.toggle_input(0).unwrap();
                state.0 ^= 1;
            }
            while state.1 != want.1 {
                sim.toggle_input(1).unwrap();
                state.1 ^= 1;
            }
            while state.2 != want.2 {
                sim.toggle_input(2).unwrap();
                state.2 ^= 1;
            }
            let s = sim.element_output_value(sum_idx(), "in").unwrap().0;
            let c = sim.element_output_value(carry_idx(), "in").unwrap().0;
            assert_eq!(s + 2 * c, want.0 + want.1 + want.2, "target={target}");
        }
    }

    #[test]
    fn wire_states_match_levels_and_wire_order() {
        let circuit = full_adder_circuit();
        let mut sim = Simulation::new(&circuit, &Library::empty()).unwrap();
        let states = sim.wire_states();
        assert_eq!(states.len(), circuit.wires.len());
        assert_eq!(sim.probes().wires.len(), circuit.wires.len());

        sim.set_input(0, 1, 0).unwrap();
        sim.set_input(1, 0, 0).unwrap();
        sim.set_input(2, 0, 0).unwrap();
        // Wires on the A net carry High; wires on the Sum output net carry High.
        let a_sig = sim.probes().element_pins[0][0].unwrap();
        let sum_sig = sim.probes().element_pins[sum_idx()][0].unwrap();
        let a_wires: Vec<usize> = (0..circuit.wires.len())
            .filter(|&i| sim.probes().wires[i] == Some(a_sig))
            .collect();
        let sum_wires: Vec<usize> = (0..circuit.wires.len())
            .filter(|&i| sim.probes().wires[i] == Some(sum_sig))
            .collect();
        assert!(!a_wires.is_empty() && !sum_wires.is_empty());
        for &wi in a_wires.iter().chain(sum_wires.iter()) {
            assert_eq!(sim.wire_states()[wi], Some(WireLogic::High));
        }

        sim.set_input(0, 0, 0).unwrap();
        for &wi in &a_wires {
            assert_eq!(sim.wire_states()[wi], Some(WireLogic::Low));
        }
        assert_eq!(sim.wire_states().len(), circuit.wires.len());
    }

    #[test]
    fn run_tick_stop_and_step_counts() {
        let circuit = full_adder_circuit();
        let mut sim = Simulation::new(&circuit, &Library::empty()).unwrap();
        assert_eq!(sim.tick(10), 0);
        assert_eq!(sim.steps(), 0);

        sim.run();
        assert!(sim.is_running());
        assert_eq!(sim.tick(25), 25);
        assert_eq!(sim.steps(), 25);
        assert_eq!(sim.tick(0), 0);
        assert_eq!(sim.steps(), 25);

        sim.stop();
        assert!(!sim.is_running());
        assert_eq!(sim.tick(10), 0);
        assert_eq!(sim.steps(), 25);

        assert!(!sim.step());
        assert_eq!(sim.steps(), 26);

        sim.toggle_run();
        assert!(sim.is_running());
        sim.toggle_run();
        assert!(!sim.is_running());
    }

    #[test]
    fn reset_preserves_inputs_resets_steps_and_allows_reinput() {
        let circuit = full_adder_circuit();
        let mut sim = Simulation::new(&circuit, &Library::empty()).unwrap();
        sim.set_input(0, 1, 0).unwrap();
        sim.set_input(1, 1, 0).unwrap();
        sim.run();
        sim.tick(12);
        assert_eq!(sim.steps(), 12);
        assert_eq!(sim.element_output_value(carry_idx(), "in"), Some((1, 0)));

        sim.reset().unwrap();
        assert_eq!(sim.steps(), 0);
        assert!(!sim.is_running());
        // Preserved A=1, B=1, Cin=0 -> sum=0, carry=1 immediately after reset.
        assert_eq!(sim.element_output_value(sum_idx(), "in"), Some((0, 0)));
        assert_eq!(sim.element_output_value(carry_idx(), "in"), Some((1, 0)));
        assert_eq!(sim.input_signals()[0].2, 1);

        // Can drive again after reset.
        sim.set_input(1, 0, 0).unwrap();
        assert_eq!(sim.element_output_value(sum_idx(), "in"), Some((1, 0)));
        sim.run();
        assert_eq!(sim.tick(5), 5);
        assert_eq!(sim.steps(), 5);
    }

    #[test]
    fn high_z_drive_and_set_input_errors() {
        let circuit = full_adder_circuit();
        let mut sim = Simulation::new(&circuit, &Library::empty()).unwrap();
        assert!(sim.set_input(999, 1, 0).is_err());
        assert!(sim.toggle_input(999).is_err());
        assert!(sim.set_input(3, 1, 0).is_err()); // XOr gate is not an In input
        assert_eq!(sim.element_output_value(999, "in"), None);
        assert!(sim.element_pin_snapshot(999).is_empty());
        assert_eq!(sim.element_pin_snapshot(3).len(), 3);
        assert_eq!(sim.signal_value(99999), None);

        // Bidirectional high-Z In drives HighZ on its net and wire.
        let src = r#"<circuit><version>1</version><attributes/><visualElements>
<visualElement><elementName>In</elementName><elementAttributes><entry><string>Label</string><string>A</string></entry><entry><string>isHighZ</string><boolean>true</boolean></entry></elementAttributes><pos x="0" y="0"/></visualElement>
<visualElement><elementName>Not</elementName><elementAttributes/><pos x="100" y="0"/></visualElement>
</visualElements><wires><wire><p1 x="0" y="0"/><p2 x="100" y="0"/></wire></wires></circuit>"#;
        let c = DigFile::parse(src, None).unwrap().circuit();
        let mut s2 = Simulation::new(&c, &Library::empty()).unwrap();
        s2.set_input(0, 0, u64::MAX).unwrap();
        assert_eq!(s2.wire_states()[0], Some(WireLogic::HighZ));
        s2.toggle_input(0).unwrap(); // drives value 1, hz 0
        assert_eq!(s2.wire_states()[0], Some(WireLogic::High));
    }

    #[test]
    fn oscillation_or_runtime_error_is_handled_without_panic() {
        // Single Not feeding its output back to its input oscillates; init or
        // stepping must fail cleanly without panicking.
        let src = r#"<circuit><version>1</version><attributes/><visualElements>
<visualElement><elementName>Not</elementName><elementAttributes/><pos x="0" y="0"/></visualElement>
</visualElements><wires>
<wire><p1 x="40" y="0"/><p2 x="0" y="0"/></wire>
</wires></circuit>"#;
        let mut sim = Simulation::new(
            &DigFile::parse(src, None).unwrap().circuit(),
            &Library::empty(),
        )
        .unwrap();
        sim.run();
        sim.tick(10);
        sim.reset().unwrap();
        assert!(!sim.is_running());
        assert_eq!(sim.steps(), 0);
        // An oscillating Not loop may also close the model asynchronously via error_occurred.
        if sim.model().is_running() {
            assert!(!sim.model().is_error_occurred());
        }

        // Inject a runtime model error and verify error_message / tick auto-stop.
        let c = full_adder_circuit();
        let mut s3 = Simulation::new(&c, &Library::empty()).unwrap();
        s3.model_mut()
            .error_occurred(digital_core::model::CoreError::new("boom"));
        assert_eq!(s3.error_message().as_deref(), Some("boom"));
        assert!(s3.step());
        s3.run();
        assert_eq!(s3.tick(5), 0);
        assert!(!s3.is_running());
    }

    #[test]
    fn subcircuit_pins_have_names_and_snapshots() {
        // Reference bundled v0.31 example only when present on disk.
        let fa_path =
            Path::new("D:/digital-ref/Digital-v0.31/Digital/examples/combinatorial/FullAdder.dig");
        if !fa_path.exists() {
            return;
        }
        let text = std::fs::read_to_string(fa_path).unwrap();
        let circuit = DigFile::parse(&text, Some(fa_path)).unwrap().circuit();
        let dir = fa_path.parent().unwrap();
        let mut lib = Library::scan(dir);
        let bundled = Path::new("D:/digital-ref/Digital-v0.31/Digital/lib");
        if bundled.exists() {
            lib.merge(Library::scan(bundled));
        }
        let mut sim = Simulation::new(&circuit, &lib).unwrap();
        assert_eq!(sim.wire_states().len(), circuit.wires.len());
        assert_eq!(sim.inputs.len(), 3);
        assert_eq!(sim.input_signals().len(), 3);

        // Find Out elements by their label and verify FullAdder truth table.
        let sum_el = circuit
            .elements
            .iter()
            .position(|e| e.element_name == "Out" && e.attributes.label() == "S_i")
            .expect("S_i output");
        let carry_el = circuit
            .elements
            .iter()
            .position(|e| e.element_name == "Out" && e.attributes.label() == "C_i")
            .expect("C_i output");

        // Map input labels to their circuit element indices (In elements are
        // interleaved with gates in the example file).
        let input_el = |label: &str| {
            sim.inputs
                .iter()
                .find(|i| i.name == label)
                .unwrap_or_else(|| panic!("input {label} missing"))
                .element_index
        };
        let (ia, ib, ic) = (input_el("A_i"), input_el("B_i"), input_el("C_{i-1}"));
        for a in 0..=1u64 {
            for b in 0..=1u64 {
                for c in 0..=1u64 {
                    sim.set_input(ia, a, 0).unwrap();
                    sim.set_input(ib, b, 0).unwrap();
                    sim.set_input(ic, c, 0).unwrap();
                    let sum = sim.element_output_value(sum_el, "in").unwrap().0;
                    let carry = sim.element_output_value(carry_el, "in").unwrap().0;
                    assert_eq!(sum + 2 * carry, a + b + c, "external FA a={a} b={b} c={c}");
                }
            }
        }
        // Subcircuit instance (if any) or gate pins all produce named snapshots.
        for ei in 0..circuit.elements.len() {
            let snaps = sim.element_pin_snapshot(ei);
            assert_eq!(snaps.len(), sim.probes().element_pins[ei].len());
            assert!(snaps.iter().all(|p| !p.name.is_empty()));
        }
    }

    fn async_circuit(run_real_time: bool, frequency: u32, with_clock: bool) -> CircuitData {
        let mut xml = String::from("<circuit><version>1</version><attributes/><visualElements>");
        xml.push_str(&format!(
            "<visualElement><elementName>AsyncSeq</elementName><elementAttributes><entry><string>runRealTime</string><boolean>{run_real_time}</boolean></entry><entry><string>Frequency</string><int>{frequency}</int></entry></elementAttributes><pos x=\"0\" y=\"0\"/></visualElement>"
        ));
        if with_clock {
            xml.push_str("<visualElement><elementName>Clock</elementName><elementAttributes/><pos x=\"0\" y=\"100\"/></visualElement>");
        }
        xml.push_str("</visualElements><wires></wires></circuit>");
        DigFile::parse(&xml, None).unwrap().circuit()
    }

    #[test]
    fn async_seq_enables_async_mode_and_clock_interval() {
        let circuit = async_circuit(true, 1000, false);
        let mut sim = Simulation::new(&circuit, &Library::empty()).unwrap();
        assert!(sim.is_async_mode());
        assert!(sim.has_async_clock());
        assert_eq!(sim.async_interval_us(), Some(1000));

        // 1000 Hz -> 1000 us per micro step; 5 ms elapsed = 5 micro steps.
        assert_eq!(sim.tick_async(Duration::from_millis(5)), 0);
        sim.run();
        assert_eq!(sim.tick_async(Duration::from_millis(5)), 5);
        assert_eq!(sim.steps(), 5);
        assert_eq!(sim.tick_async(Duration::from_micros(500)), 0);
        assert_eq!(sim.tick_async(Duration::from_micros(500)), 1);
        assert_eq!(sim.steps(), 6);

        // Catch-up is capped per call.
        assert_eq!(sim.tick_async(Duration::from_secs(1)), MAX_ASYNC_CATCHUP);
        assert_eq!(sim.steps(), 6 + MAX_ASYNC_CATCHUP as u64);

        // Reset keeps async mode and clears the accumulator.
        sim.reset().unwrap();
        assert!(sim.is_async_mode());
        assert!(sim.has_async_clock());
        assert_eq!(sim.async_interval_us(), Some(1000));
        sim.run();
        assert_eq!(sim.tick_async(Duration::from_millis(2)), 2);
    }

    #[test]
    fn async_seq_interval_clamps_to_100us() {
        let circuit = async_circuit(true, 20_000, false);
        let sim = Simulation::new(&circuit, &Library::empty()).unwrap();
        assert_eq!(sim.async_interval_us(), Some(100));
    }

    #[test]
    fn async_seq_without_real_time_runs_micro_steps() {
        let circuit = async_circuit(false, 10, false);
        let mut sim = Simulation::new(&circuit, &Library::empty()).unwrap();
        assert!(sim.is_async_mode());
        assert!(!sim.has_async_clock());
        assert_eq!(sim.async_interval_us(), None);
        assert_eq!(sim.tick_async(Duration::from_millis(10)), 0);
        sim.run();
        assert_eq!(sim.tick(3), 3);
        assert_eq!(sim.steps(), 3);
        assert!(!sim.step());
        assert_eq!(sim.steps(), 4);
    }

    #[test]
    fn async_clock_rejects_clock_elements() {
        let circuit = async_circuit(true, 1000, true);
        let err = Simulation::new(&circuit, &Library::empty()).unwrap_err();
        assert_eq!(err, "Clock elements can not be used in asynchronous mode.");
    }

    fn clock_tff_circuit(frequency: u32, run_real_time: bool) -> CircuitData {
        let mut s = CircuitSpec::new();
        // 0: VDD (T=1), 1: Clock, 2: T_FF, 3: Out Q
        s.add("VDD", "", 0, 0);
        s.add_attrs(
            "Clock",
            "C",
            0,
            100,
            &[
                ("runRealTime", if run_real_time { "true" } else { "false" }),
                ("Frequency", &frequency.to_string()),
            ],
        );
        s.add("T_FF", "", 200, 0);
        s.add("Out", "Q", 400, 0);
        let links = [(0, "out", 2, "T"), (1, "C", 2, "C"), (2, "Q", 3, "in")];
        s.build(&links)
    }

    fn clock_tff_break_circuit(cycles: u32) -> CircuitData {
        let mut s = CircuitSpec::new();
        // 0: VDD, 1: Clock, 2: T_FF, 3: Out Q, 4: Break
        s.add("VDD", "", 0, 0);
        s.add_attrs(
            "Clock",
            "C",
            0,
            100,
            &[("runRealTime", "false"), ("Frequency", "1000")],
        );
        s.add("T_FF", "", 200, 0);
        s.add("Out", "Q", 400, 0);
        s.add_attrs("Break", "B1", 400, 100, &[("Cycles", &cycles.to_string())]);
        let links = [
            (0, "out", 2, "T"),
            (1, "C", 2, "C"),
            (2, "Q", 3, "in"),
            (2, "Q", 4, "brk"),
        ];
        s.build(&links)
    }

    #[test]
    fn breakpoint_toggle_run_to_break_and_clear() {
        let circuit = clock_tff_circuit(1000, false);
        let mut sim = Simulation::new(&circuit, &Library::empty()).unwrap();
        assert_eq!(sim.element_output_value(3, "in"), Some((0, 0)));
        assert!(!sim.is_breakpoint(2));
        assert!(sim.toggle_breakpoint(2));
        assert!(sim.is_breakpoint(2));
        assert_eq!(sim.breakpoints(), vec![2]);
        assert!(!sim.toggle_breakpoint(999));

        let outcome = sim.run_to_break();
        assert!(outcome.is_break(), "{outcome:?}");
        let info = outcome.break_info().unwrap();
        assert!(!info.is_timeout());
        assert!(info.steps() >= 1);
        assert_eq!(sim.element_output_value(3, "in"), Some((1, 0)));
        assert!(sim.steps() > 0);

        // Toggling off clears the breakpoint; running without breakpoints
        // stabilizes instead of hitting a break.
        assert!(!sim.toggle_breakpoint(2));
        assert!(!sim.is_breakpoint(2));
        assert!(sim.breakpoints().is_empty());
        assert_eq!(sim.run_to_break(), RunToBreakOutcome::Stable);
        assert_eq!(sim.fast_forward(), RunToBreakOutcome::Stable);

        // Clear removes all breakpoints.
        assert!(sim.toggle_breakpoint(2));
        sim.clear_breakpoints();
        assert!(sim.breakpoints().is_empty());
    }

    #[test]
    fn fast_forward_hits_breakpoint_and_break_element() {
        let circuit = clock_tff_circuit(1000, false);
        let mut sim = Simulation::new(&circuit, &Library::empty()).unwrap();
        assert!(sim.toggle_breakpoint(2));
        let outcome = sim.fast_forward();
        assert!(outcome.is_break(), "{outcome:?}");
        assert_eq!(sim.element_output_value(3, "in"), Some((1, 0)));

        // A `Break` element is registered on the model and reports its label.
        let circuit = clock_tff_break_circuit(100);
        let mut sim = Simulation::new(&circuit, &Library::empty()).unwrap();
        assert!(sim.model().is_run_to_break_allowed());
        let outcome = sim.run_to_break();
        assert_eq!(outcome.break_info().and_then(|i| i.label()), Some("B1"));
        let outcome = sim.fast_forward();
        assert_eq!(outcome.break_info().and_then(|i| i.label()), Some("B1"));

        // Timeout cycles are enforced by the model.
        let circuit = clock_tff_break_circuit(1);
        let mut sim = Simulation::new(&circuit, &Library::empty()).unwrap();
        let outcome = sim.run_to_break();
        assert!(
            matches!(outcome, RunToBreakOutcome::Error(_)),
            "{outcome:?}"
        );
        assert!(sim.error_message().is_some());
    }

    #[test]
    fn probe_registers_global_value_and_fast_forward_needs_clock() {
        let mut s = CircuitSpec::new();
        s.add("In", "A", 0, 0);
        s.add("Probe", "P", 200, 0);
        let circuit = s.build(&[(0, "out", 1, "in")]);
        let mut sim = Simulation::new(&circuit, &Library::empty()).unwrap();
        assert!(sim.model().allow_global_values());
        assert_eq!(sim.model().global_value_names(), vec!["P".to_string()]);
        assert_eq!(sim.model().global_value_u64("P"), Some(0));
        sim.set_input(0, 1, 0).unwrap();
        assert_eq!(sim.model().global_value_u64("P"), Some(1));
        let gv = sim.model().global_value("P").unwrap();
        assert_eq!(gv.name, "P");
        assert_eq!(gv.bits, 1);
        assert_eq!(gv.value, 1);
        assert_eq!(gv.get_value(), 1);

        // A break without any clock cannot be fast-forwarded.
        let mut s = CircuitSpec::new();
        s.add("In", "A", 0, 0);
        s.add("Break", "B1", 200, 0);
        let circuit = s.build(&[(0, "out", 1, "brk")]);
        let mut sim = Simulation::new(&circuit, &Library::empty()).unwrap();
        assert_eq!(sim.fast_forward(), RunToBreakOutcome::NoClock);
    }

    #[test]
    fn run_micro_mode_runs_micro_steps() {
        let circuit = full_adder_circuit();
        let mut sim = Simulation::new(&circuit, &Library::empty()).unwrap();
        sim.run_micro();
        assert!(sim.is_micro_mode());
        assert!(sim.is_running());
        assert_eq!(sim.tick(3), 3);
        assert_eq!(sim.steps(), 3);
        assert!(!sim.micro_step());
        assert_eq!(sim.steps(), 4);
        sim.stop();
        assert!(!sim.is_running());
    }

    #[test]
    fn clock_step_toggles_single_clock_in_full_and_micro_mode() {
        let circuit = clock_tff_circuit(1000, false);
        let mut sim = Simulation::new(&circuit, &Library::empty()).unwrap();
        sim.run();
        assert!(sim.clock_step());
        assert_eq!(sim.element_output_value(3, "in"), Some((1, 0)));
        assert_eq!(sim.steps(), 1);
        assert!(sim.clock_step());
        assert_eq!(sim.element_output_value(3, "in"), Some((1, 0)));
        assert_eq!(sim.steps(), 2);
        assert!(sim.clock_step());
        assert_eq!(sim.element_output_value(3, "in"), Some((0, 0)));
        assert_eq!(sim.steps(), 3);

        // Micro mode: one micro step is executed instead of a full step.
        sim.run_micro();
        let before = sim.steps();
        assert!(sim.clock_step());
        assert_eq!(sim.steps(), before + 1);

        // Real-time running blocks the manual clock shortcut.
        let circuit = clock_tff_circuit(1000, true);
        let mut sim = Simulation::new(&circuit, &Library::empty()).unwrap();
        sim.start_real_time().unwrap();
        assert!(!sim.clock_step());
        sim.stop();

        // Without a single clock the shortcut does nothing.
        let circuit = full_adder_circuit();
        let mut sim = Simulation::new(&circuit, &Library::empty()).unwrap();
        sim.run();
        assert!(!sim.clock_step());
        assert_eq!(sim.steps(), 0);
    }

    #[test]
    fn real_time_clock_interval_and_elapsed_ticks() {
        let circuit = clock_tff_circuit(1000, true);
        let mut sim = Simulation::new(&circuit, &Library::empty()).unwrap();
        assert!(sim.has_real_time_clock());
        let clocks = sim.real_time_clocks();
        assert_eq!(clocks.len(), 1);
        assert_eq!(clocks[0].frequency, 1000);
        assert_eq!(clocks[0].interval_us, 500);
        assert!(!clocks[0].fast);
        assert_eq!(sim.fast_clock_count(), 0);
        assert!(sim.validate_real_time_clocks().is_ok());

        sim.run();
        assert_eq!(sim.tick_real_time(Duration::from_micros(499)), 0);
        assert_eq!(sim.tick_real_time(Duration::from_micros(1)), 1);
        assert_eq!(sim.element_output_value(3, "in"), Some((1, 0)));
        // 1 ms = two half periods: clock 1->0 (no edge), then 0->1 (Q toggles).
        assert_eq!(sim.tick_real_time(Duration::from_millis(1)), 2);
        assert_eq!(sim.element_output_value(3, "in"), Some((0, 0)));
        assert_eq!(sim.steps(), 3);
    }

    #[test]
    fn real_time_clock_thread_driver_starts_and_stops() {
        let circuit = clock_tff_circuit(1000, true);
        let mut sim = Simulation::new(&circuit, &Library::empty()).unwrap();
        sim.start_real_time().unwrap();
        assert!(sim.is_real_time_running());
        assert!(sim.is_running());
        let deadline = std::time::Instant::now() + Duration::from_secs(2);
        let mut n = 0;
        while n == 0 && std::time::Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(5));
            n = sim.poll_real_time();
        }
        assert!(n > 0, "real-time driver produced no ticks");
        assert!(sim.steps() > 0);
        // Starting again replaces the drivers without leaking threads.
        sim.start_real_time().unwrap();
        std::thread::sleep(Duration::from_millis(5));
        let _ = sim.poll_real_time();
        sim.stop_real_time();
        assert!(!sim.is_real_time_running());
        assert!(!sim.is_running());
        assert_eq!(sim.poll_real_time(), 0);
    }

    #[test]
    fn more_than_one_fast_clock_is_rejected() {
        let mut s = CircuitSpec::new();
        s.add_attrs(
            "Clock",
            "C1",
            0,
            0,
            &[("runRealTime", "true"), ("Frequency", "1000000")],
        );
        s.add_attrs(
            "Clock",
            "C2",
            0,
            100,
            &[("runRealTime", "true"), ("Frequency", "1000000")],
        );
        let circuit = s.build(&[]);
        let mut sim = Simulation::new(&circuit, &Library::empty()).unwrap();
        assert_eq!(sim.fast_clock_count(), 2);
        assert_eq!(
            sim.validate_real_time_clocks().unwrap_err(),
            ERR_MORE_THAN_ONE_FAST_CLOCK
        );
        assert_eq!(
            sim.start_real_time().unwrap_err(),
            ERR_MORE_THAN_ONE_FAST_CLOCK
        );
        assert!(!sim.is_running());

        // A single fast clock is allowed and uses the thread runner.
        let mut one = CircuitSpec::new();
        one.add_attrs(
            "Clock",
            "C1",
            0,
            0,
            &[("runRealTime", "true"), ("Frequency", "1000000")],
        );
        let circuit = one.build(&[]);
        let mut sim = Simulation::new(&circuit, &Library::empty()).unwrap();
        assert_eq!(sim.fast_clock_count(), 1);
        assert!(sim.real_time_clocks()[0].fast);
        assert_eq!(sim.real_time_clocks()[0].interval_us, 0);
        sim.start_real_time().unwrap();
        std::thread::sleep(Duration::from_millis(3));
        let _ = sim.poll_real_time();
        sim.stop_real_time();
        assert!(!sim.is_real_time_running());
    }

    #[test]
    fn measurement_records_step_and_microstep_values() {
        let circuit = full_adder_circuit();
        let mut sim = Simulation::new(&circuit, &Library::empty()).unwrap();
        let names = sim.measurement_column_names();
        assert!(names.contains(&"A".to_string()));
        assert!(names.contains(&"Sum".to_string()));
        assert_eq!(sim.measurement_rows(), 0);
        let col = |name: &str| names.iter().position(|n| n == name).unwrap();

        sim.set_input(0, 1, 0).unwrap();
        assert_eq!(sim.measurement_rows(), 1);
        let sum_col = col("Sum");
        let a_col = col("A");
        assert_eq!(
            sim.measurement_table().get_table_value(0, sum_col),
            Some("1")
        );
        assert_eq!(sim.measurement_table().get_table_value(0, a_col), Some("1"));
        sim.step();
        assert_eq!(sim.measurement_rows(), 2);
        sim.run();
        assert_eq!(sim.tick(3), 3);
        assert_eq!(sim.measurement_rows(), 5);

        // Micro-step mode records one row per micro step.
        sim.set_measurement_mode(MeasurementMode::MicroStep);
        assert_eq!(sim.measurement_rows(), 0);
        sim.micro_step();
        assert_eq!(sim.measurement_rows(), 1);
        sim.run_micro();
        assert_eq!(sim.tick(2), 2);
        assert_eq!(sim.measurement_rows(), 3);

        // Selection and column ordering.
        sim.set_measurement_mode(MeasurementMode::Step);
        assert_eq!(sim.set_measurement_signals(&["Sum".into(), "A".into()]), 2);
        assert_eq!(sim.measurement_column_names(), vec!["Sum", "A"]);
        sim.step();
        assert_eq!(sim.measurement_rows(), 1);
        let csv = sim.measurement_save_csv();
        assert!(csv.starts_with("\"step\",\"Sum\",\"A\"\n"), "{csv}");
        assert_eq!(
            sim.reorder_measurement_column(0, 1),
            vec!["A".to_string(), "Sum".to_string()]
        );
        assert_eq!(
            sim.apply_measurement_ordering(&["Sum".into()]),
            vec!["Sum".to_string(), "A".to_string()]
        );

        // Row limit drops the oldest samples.
        sim.set_measurement_max_size(2);
        sim.step();
        sim.step();
        sim.step();
        assert_eq!(sim.measurement_rows(), 2);

        // Disabled sampling records nothing.
        sim.set_measurement_enabled(false);
        sim.step();
        assert_eq!(sim.measurement_rows(), 2);
        sim.set_measurement_enabled(true);

        // Reset clears rows but keeps the selected columns.
        sim.reset().unwrap();
        assert_eq!(sim.measurement_rows(), 0);
        assert_eq!(sim.measurement_column_names(), vec!["Sum", "A"]);
    }

    #[test]
    fn merge_ordering_matches_java_order_merger() {
        let old = vec!["B".to_string(), "A".to_string()];
        let items = vec!["A".to_string(), "B".to_string(), "C".to_string()];
        assert_eq!(merge_ordering(&old, &items), vec!["B", "A", "C"]);
        assert_eq!(merge_ordering(&[], &items), items);
        let old = vec!["X".to_string(), "C".to_string()];
        assert_eq!(merge_ordering(&old, &items), vec!["C", "A", "B"]);
    }
}
