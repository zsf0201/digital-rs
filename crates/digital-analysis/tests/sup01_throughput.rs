//! SUP-01 kernel throughput measurement (headless, no GUI).
//!
//! Runs representative circuits for 200k steps while toggling their inputs /
//! clock, and reports node updates per second (`steps × nodes`). The assertion
//! is a low sanity floor so the test stays stable on slow CI machines; the
//! measured values are printed with `--nocapture` for the acceptance record.

use digital_components::create_model_with_library;
use digital_formats::{DigFile, Library};
use std::path::PathBuf;
use std::time::Instant;

fn analyze_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/resources/analyze")
}

fn measure(name: &str, steps: u32, toggle: impl Fn(&mut digital_core::model::Model, u32)) -> f64 {
    let dir = analyze_dir();
    let file = DigFile::read(&dir.join(name)).unwrap();
    let library = Library::scan(&dir);
    let mut model = create_model_with_library(&file.circuit(), &library).unwrap();
    model.init();
    let nodes = model.stats_entries.len().max(1);
    let start = Instant::now();
    for i in 0..steps {
        toggle(&mut model, i);
        model.do_step();
    }
    let elapsed = start.elapsed();
    let updates_per_sec = (steps as f64 * nodes as f64) / elapsed.as_secs_f64();
    eprintln!(
        "SUP-01 kernel throughput [{name}]: {:.2} M node updates/s ({} nodes, {} steps in {:.3} ms)",
        updates_per_sec / 1e6,
        nodes,
        steps,
        elapsed.as_secs_f64() * 1000.0
    );
    updates_per_sec
}

#[test]
fn kernel_throughput_sanity() {
    let steps = 200_000u32;
    let comb = measure("analyzeTest.dig", steps, |model, i| {
        let a = (i & 1) as u64;
        let b = ((i >> 1) & 1) as u64;
        assert!(model.set_signal_by_name("A", a, 0).unwrap());
        assert!(model.set_signal_by_name("B", b, 0).unwrap());
    });
    let counter = measure("analyzeTestCounter.dig", steps, |model, i| {
        let clock = model.clocks[0].id;
        model.drive(clock, (i & 1) as u64, 0).unwrap();
    });
    let mut best = comb.max(counter);
    let adder =
        PathBuf::from(r"D:/digital-ref/Digital-v0.31/Digital/examples/combinatorial/Adder8bit.dig");
    if adder.is_file() {
        let file = DigFile::read(&adder).unwrap();
        let library = Library::scan(adder.parent().unwrap());
        let mut model = create_model_with_library(&file.circuit(), &library).unwrap();
        model.init();
        let nodes = model.stats_entries.len().max(1);
        let start = Instant::now();
        for i in 0..steps {
            assert!(model.set_signal_by_name("A", (i & 0xFF) as u64, 0).unwrap());
            assert!(
                model
                    .set_signal_by_name("B", ((i >> 8) & 0xFF) as u64, 0)
                    .unwrap()
            );
            assert!(
                model
                    .set_signal_by_name("C_{i-1}", ((i >> 16) & 1) as u64, 0)
                    .unwrap()
            );
            model.do_step();
        }
        let elapsed = start.elapsed();
        let updates_per_sec = (steps as f64 * nodes as f64) / elapsed.as_secs_f64();
        eprintln!(
            "SUP-01 kernel throughput [Adder8bit.dig]: {:.2} M node updates/s ({} nodes, {} steps in {:.3} ms)",
            updates_per_sec / 1e6,
            nodes,
            steps,
            elapsed.as_secs_f64() * 1000.0
        );
        best = best.max(updates_per_sec);
    }
    assert!(
        best > 1_000_000.0,
        "kernel throughput too low: {best:.0} updates/s"
    );
}
