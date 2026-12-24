use digital_core::model::{CoreResult, Model, Node, SignalId, SplitMix64, WriteCtx};

struct NotNode {
    input: SignalId,
    output: SignalId,
    cached: u64,
}

impl Node for NotNode {
    fn read(&mut self, signals: &[digital_core::model::Signal]) -> CoreResult<()> {
        self.cached = signals[self.input].get_value();
        Ok(())
    }

    fn write(
        &mut self,
        signals: &mut [digital_core::model::Signal],
        ctx: &mut WriteCtx,
    ) -> CoreResult<()> {
        ctx.set(signals, self.output, (!self.cached) & 1)
    }
}

struct BufferNode {
    input: SignalId,
    output: SignalId,
    cached: u64,
}

impl Node for BufferNode {
    fn read(&mut self, signals: &[digital_core::model::Signal]) -> CoreResult<()> {
        self.cached = signals[self.input].get_value();
        Ok(())
    }

    fn write(
        &mut self,
        signals: &mut [digital_core::model::Signal],
        ctx: &mut WriteCtx,
    ) -> CoreResult<()> {
        ctx.set(signals, self.output, self.cached & 1)
    }
}

struct WriterNode {
    input: SignalId,
    output: SignalId,
    value: u64,
    cached: u64,
}

impl Node for WriterNode {
    fn read(&mut self, signals: &[digital_core::model::Signal]) -> CoreResult<()> {
        self.cached = signals[self.input].get_value();
        Ok(())
    }

    fn write(
        &mut self,
        signals: &mut [digital_core::model::Signal],
        ctx: &mut WriteCtx,
    ) -> CoreResult<()> {
        let _ = self.cached;
        ctx.set(signals, self.output, self.value)
    }
}

/// Toggles `output` every step once `count >= threshold`; used to make a
/// branch node join the active set late.
struct LateToggleNode {
    input: SignalId,
    output: SignalId,
    count: u32,
    threshold: u32,
    value: u64,
    cached: u64,
}

impl Node for LateToggleNode {
    fn read(&mut self, signals: &[digital_core::model::Signal]) -> CoreResult<()> {
        self.cached = signals[self.input].get_value();
        Ok(())
    }

    fn write(
        &mut self,
        signals: &mut [digital_core::model::Signal],
        ctx: &mut WriteCtx,
    ) -> CoreResult<()> {
        let _ = self.cached;
        self.count += 1;
        if self.count >= self.threshold {
            self.value ^= 1;
            ctx.set(signals, self.output, self.value)?;
        }
        Ok(())
    }
}

struct CounterNode {
    input: SignalId,
    output: SignalId,
    value: u64,
    cached: u64,
}

impl Node for CounterNode {
    fn read(&mut self, signals: &[digital_core::model::Signal]) -> CoreResult<()> {
        self.cached = signals[self.input].get_value();
        Ok(())
    }

    fn write(
        &mut self,
        signals: &mut [digital_core::model::Signal],
        ctx: &mut WriteCtx,
    ) -> CoreResult<()> {
        let _ = self.cached;
        self.value = self.value.wrapping_add(1);
        ctx.set(signals, self.output, self.value)
    }
}

#[test]
fn splitmix64_matches_reference_sequence() {
    let mut rng = SplitMix64::new(0);
    assert_eq!(rng.next_u64(), 0xE220_A839_7B1D_CDAF);
    assert_eq!(rng.next_u64(), 0x6E78_9E6A_A1B9_65F4);
    assert_eq!(rng.next_u64(), 0x06C4_5D18_8009_454F);
    assert_eq!(rng.next_u64(), 0xF88B_B8A8_724C_81EC);
    assert_eq!(rng.next_u64(), 0x1B39_896A_51A8_749B);
}

fn racing_model(seed: Option<u64>) -> Model {
    let mut m = Model::new();
    let clk = m.new_signal("clk", 1);
    let a = m.new_signal("a", 1);
    m.add_node(
        &[clk],
        Box::new(WriterNode {
            input: clk,
            output: a,
            value: 1,
            cached: 0,
        }),
    );
    m.add_node(
        &[clk],
        Box::new(WriterNode {
            input: clk,
            output: a,
            value: 0,
            cached: 0,
        }),
    );
    m.add_input(clk, "clk", None);
    m.set_noise_seed(seed);
    m
}

fn racing_sequence(seed: Option<u64>) -> Vec<u64> {
    let mut m = racing_model(seed);
    m.init_noise(true);
    let mut out = vec![m.signals[1].value];
    for step in 0..16 {
        m.drive(0, step & 1, 0).unwrap();
        while m.needs_update() {
            m.do_micro_step(true);
        }
        out.push(m.signals[1].value);
    }
    out
}

#[test]
fn seeded_noise_is_reproducible() {
    let first = racing_sequence(Some(0x1234_5678_9ABC_DEF0));
    for _ in 0..10 {
        assert_eq!(racing_sequence(Some(0x1234_5678_9ABC_DEF0)), first);
    }
    let mut distinct = std::collections::BTreeSet::new();
    for seed in 0..32u64 {
        distinct.insert(racing_sequence(Some(seed)));
    }
    assert!(
        distinct.len() > 1,
        "different seeds should produce different shuffle orders"
    );
    // Default (unseeded) mode still runs and exposes no configured seed.
    let mut m = racing_model(None);
    assert_eq!(m.noise_seed(), None);
    m.init_noise(true);
    assert!(m.error().is_none());
}

#[test]
fn inverter_ring_report_has_period_and_cycle() {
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
    m.signals[a].set_value_hz(1, 0).unwrap();
    m.oscillation_detection_counter = 20;
    m.init_noise(false);
    assert_eq!(m.error().unwrap().message, "Logic seems to oscillate.");
    let report = m.oscillation_report().expect("oscillation report");
    assert_eq!(report.detection_counter, 20);
    assert_eq!(report.samples, 99);
    assert_eq!(report.period, Some(2));
    assert_eq!(report.cycle_nodes, vec![0]);
    assert_eq!(report.oscillating_nodes, vec![0]);
    assert!(report.growing_nodes.is_empty());
    assert!(report.monotonic_signals.is_empty());
    let summary = report
        .last_values
        .iter()
        .find(|s| s.signal == a)
        .expect("signal a summary");
    assert_eq!(summary.name, "a");
    assert_eq!(summary.bits, 1);
    assert!(summary.formatted == "0" || summary.formatted == "1");
}

#[test]
fn two_node_odd_ring_report_has_period_four() {
    let mut m = Model::new();
    let a = m.new_signal("a", 1);
    let b = m.new_signal("b", 1);
    m.add_node(
        &[b],
        Box::new(NotNode {
            input: b,
            output: a,
            cached: 0,
        }),
    );
    m.add_node(
        &[a],
        Box::new(BufferNode {
            input: a,
            output: b,
            cached: 0,
        }),
    );
    m.oscillation_detection_counter = 10;
    m.init_noise(false);
    assert_eq!(m.error().unwrap().message, "Logic seems to oscillate.");
    let report = m.oscillation_report().expect("oscillation report");
    assert_eq!(report.period, Some(4));
    assert_eq!(report.cycle_nodes, vec![0, 1]);
    assert_eq!(report.oscillating_nodes, vec![0, 1]);
    assert!(report.growing_nodes.is_empty());
    assert_eq!(report.last_values.len(), 2);
}

#[test]
fn branch_that_joins_late_is_reported_as_growing() {
    let mut m = Model::new();
    let a = m.new_signal("a", 1);
    let b = m.new_signal("b", 1);
    let c = m.new_signal("c", 1);
    // Node 0: inverter ring (a = !a).
    m.add_node(
        &[a],
        Box::new(NotNode {
            input: a,
            output: a,
            cached: 0,
        }),
    );
    // Node 1: observes the ring and starts toggling b after 20 steps.
    m.add_node(
        &[a],
        Box::new(LateToggleNode {
            input: a,
            output: b,
            count: 0,
            threshold: 20,
            value: 0,
            cached: 0,
        }),
    );
    // Node 2: branch observing b; joins the active set once b starts toggling.
    m.add_node(
        &[b],
        Box::new(BufferNode {
            input: b,
            output: c,
            cached: 0,
        }),
    );
    m.oscillation_detection_counter = 10;
    m.init_noise(false);
    assert_eq!(m.error().unwrap().message, "Logic seems to oscillate.");
    let report = m.oscillation_report().expect("oscillation report");
    assert_eq!(report.period, Some(2));
    assert_eq!(report.oscillating_nodes, vec![0, 1, 2]);
    assert_eq!(report.cycle_nodes, vec![0, 1]);
    assert_eq!(report.growing_nodes, vec![2]);
}

#[test]
fn monotonic_counter_is_reported() {
    let mut m = Model::new();
    let a = m.new_signal("a", 1);
    let count = m.new_signal("count", 8);
    m.add_node(
        &[a],
        Box::new(NotNode {
            input: a,
            output: a,
            cached: 0,
        }),
    );
    m.add_node(
        &[a],
        Box::new(CounterNode {
            input: a,
            output: count,
            value: 0,
            cached: 0,
        }),
    );
    m.oscillation_detection_counter = 10;
    m.init_noise(false);
    assert_eq!(m.error().unwrap().message, "Logic seems to oscillate.");
    let report = m.oscillation_report().expect("oscillation report");
    assert_eq!(report.period, None);
    assert!(report.monotonic_signals.contains(&count));
    assert!(report.last_values.iter().any(|s| s.signal == a));
}
