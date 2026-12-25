//! Interactive simulation bridge for the schematic editor.
//!
//! Wraps a `digital_core` [`Model`] built together with [`ModelProbes`] so the
//! canvas and inspector can drive top-level `In` elements, step continuous
//! simulation, and read wire/pin logic levels without touching builder internals.

use std::collections::HashMap;
use std::fmt;
use std::time::Duration;

use digital_components::peripherals::{PeripheralInstance, collect_peripherals};
use digital_components::pins::{custom_element_pins, element_pins, subcircuit_ports};
use digital_components::{ModelProbes, create_model_with_library_and_probes};
use digital_core::model::{Model, SignalId};
use digital_core::recorder::{Recorder, RecorderSnapshot, SignalSpec};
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
}

/// Maximum number of samples kept by the interactive waveform recorder.
pub const MAX_RECORD_SAMPLES: usize = 4096;
/// Maximum number of top-level signals recorded for the waveform view.
pub const MAX_RECORD_SIGNALS: usize = 64;
/// Maximum async-clock micro steps executed per [`Simulation::tick_async`] call.
pub const MAX_ASYNC_CATCHUP: usize = 64;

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

/// Java `Main.createAndStartModel`: an `AsyncSeq` element switches the model
/// into async mode before `init()`; a real-time async clock is rejected when
/// regular `Clock` elements are present.
fn prepare_async_mode(model: &mut Model) -> Result<(), String> {
    if model.async_infos().is_some() {
        if model.has_async_clock() && !model.clocks.is_empty() {
            return Err("Clock elements can not be used in asynchronous mode.".to_string());
        }
        model.set_async_mode();
    }
    Ok(())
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
        self.refresh_input_cache();
        self.record_sample();
        Ok(())
    }

    /// Marks continuous simulation as running (the GUI drives it via `tick`).
    pub fn run(&mut self) {
        self.running = true;
    }

    /// Stops continuous simulation.
    pub fn stop(&mut self) {
        self.running = false;
    }

    /// Toggles the continuous-run flag.
    pub fn toggle_run(&mut self) {
        self.running = !self.running;
    }

    /// Whether the continuous-run flag is set.
    pub fn is_running(&self) -> bool {
        self.running
    }

    /// Performs one explicit step and increments `steps()`: `model.do_step()`
    /// normally, or one `do_micro_step(false)` in async mode. Returns `true`
    /// if a model error occurred.
    pub fn step(&mut self) -> bool {
        settle_model(&mut self.model);
        self.steps += 1;
        self.refresh_input_cache();
        self.record_sample();
        self.model.is_error_occurred()
    }

    /// Runs up to `max_steps` steps while `running` is set. Returns the number
    /// of steps actually executed. Stops automatically when `running` was false,
    /// the model errors, or the underlying model closes (`!is_running()`).
    pub fn tick(&mut self, max_steps: usize) -> usize {
        if self.model.is_async_mode() {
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

    /// Settles pending internal micro-steps with one `do_step()` without
    /// advancing the explicit `steps()` counter. Returns whether a model error
    /// is present.
    pub fn advance(&mut self) -> bool {
        settle_model(&mut self.model);
        self.refresh_input_cache();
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
        if self.model.is_running() {
            settle_model(&mut self.model);
        }
        self.refresh_input_cache();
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
    struct CircuitSpec {
        elements: Vec<(String, String, i64, i64)>,
    }

    impl CircuitSpec {
        fn new() -> Self {
            Self {
                elements: Vec::new(),
            }
        }

        fn add(&mut self, name: &str, label: &str, x: i64, y: i64) -> usize {
            let idx = self.elements.len();
            self.elements
                .push((name.to_string(), label.to_string(), x, y));
            idx
        }

        fn build(&self, links: &[(usize, &str, usize, &str)]) -> CircuitData {
            let mut xml =
                String::from("<circuit><version>1</version><attributes/><visualElements>");
            for (name, label, x, y) in &self.elements {
                xml.push_str("<visualElement><elementName>");
                xml.push_str(name);
                xml.push_str("</elementName>");
                if label.is_empty() {
                    xml.push_str("<elementAttributes/>");
                } else {
                    xml.push_str(&format!(
                        "<elementAttributes><entry><string>Label</string><string>{label}</string></entry></elementAttributes>"
                    ));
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
}
