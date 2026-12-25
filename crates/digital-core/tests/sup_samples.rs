//! SUP-04 headless verification: 10M-sample columnar ring buffer, sampling
//! overhead relative to model steps, zero-copy/versioned snapshots and frame
//! read budgets.

use digital_core::model::{CoreResult, Model, Node, Signal, SignalId, WriteCtx};
use digital_core::recorder::{CHUNK_SIZE, Recorder, Sample, SignalSpec};
use std::time::{Duration, Instant};

fn specs() -> Vec<SignalSpec> {
    vec![
        SignalSpec::new("clk", 1),
        SignalSpec::new("bus", 8),
        SignalSpec::new("addr", 16),
        SignalSpec::new("data", 32),
    ]
}

fn sample_row(i: u64) -> [Sample; 4] {
    [
        Sample::new(i & 1, 0),
        Sample::new(i & 0xFF, 0),
        Sample::new(i & 0xFFFF, 0),
        Sample::new(i & 0xFFFF_FFFF, 0),
    ]
}

fn median(mut values: Vec<Duration>) -> Duration {
    values.sort();
    values[values.len() / 2]
}

fn max(values: &[Duration]) -> Duration {
    values.iter().copied().max().unwrap_or_default()
}

fn p95(values: &[Duration]) -> Duration {
    let mut sorted = values.to_vec();
    sorted.sort();
    let idx = (sorted.len() * 95 / 100).min(sorted.len().saturating_sub(1));
    sorted[idx]
}

fn frame_read(snap: &digital_core::recorder::RecorderSnapshot, window: usize) -> usize {
    let len = snap.len();
    let start = len.saturating_sub(window);
    let slice = snap.slice(start..len);
    let mut checksum = 0usize;
    for col in 0..snap.columns() {
        for (_, sample) in slice.column_iter(col) {
            checksum = checksum.wrapping_add(sample.value as usize);
        }
    }
    checksum
}

#[test]
fn ten_million_samples_full_and_rolling() {
    // Full retention: 10,000,000 samples x 4 columns.
    let mut rec = Recorder::new(specs(), 10_000_000);
    let start = Instant::now();
    for i in 0..10_000_000u64 {
        rec.record(i, &sample_row(i));
    }
    let record_elapsed = start.elapsed();
    let ns_per_sample = record_elapsed.as_secs_f64() * 1e9 / 10_000_000.0;
    assert_eq!(rec.len(), 10_000_000);
    assert_eq!(rec.first_timestamp(), Some(0));
    assert_eq!(rec.last_timestamp(), Some(9_999_999));
    let snap = rec.snapshot();
    assert_eq!(snap.len(), 10_000_000);
    assert_eq!(snap.chunk_count(), 10_000_000usize.div_ceil(CHUNK_SIZE));
    assert_eq!(snap.timestamp(0), Some(0));
    assert_eq!(snap.timestamp(9_999_999), Some(9_999_999));
    assert_eq!(
        snap.get(9_999_999, 3),
        Some(Sample::new(9_999_999 & 0xFFFF_FFFF, 0))
    );

    // Snapshot creation (zero-copy: only chunk pointers are cloned).
    let mut snapshot_times = Vec::new();
    for _ in 0..100 {
        let t = Instant::now();
        let s = rec.snapshot();
        snapshot_times.push(t.elapsed());
        assert_eq!(s.len(), 10_000_000);
    }
    let snapshot_max = max(&snapshot_times);
    let snapshot_p95 = p95(&snapshot_times);
    let snapshot_median = median(snapshot_times);

    // Frame read: 1920 visible samples across all 4 columns.
    let mut frame_times = Vec::new();
    for _ in 0..100 {
        let t = Instant::now();
        let checksum = frame_read(&snap, 1920);
        frame_times.push(t.elapsed());
        assert_ne!(checksum, 0);
    }
    let frame_max = max(&frame_times);
    let frame_p95 = p95(&frame_times);
    let frame_median = median(frame_times);

    eprintln!(
        "SUP-04 full 10M x 4: record {:.1} ms ({:.1} ns/sample), snapshot median {:.3} / p95 {:.3} / max {:.3} ms, frame(1920) median {:.3} / p95 {:.3} / max {:.3} ms",
        record_elapsed.as_secs_f64() * 1000.0,
        ns_per_sample,
        snapshot_median.as_secs_f64() * 1000.0,
        snapshot_p95.as_secs_f64() * 1000.0,
        snapshot_max.as_secs_f64() * 1000.0,
        frame_median.as_secs_f64() * 1000.0,
        frame_p95.as_secs_f64() * 1000.0,
        frame_max.as_secs_f64() * 1000.0,
    );
    assert!(
        snapshot_p95 < Duration::from_millis(16),
        "10M snapshot p95 took {snapshot_p95:?} (max {snapshot_max:?})"
    );
    assert!(
        frame_p95 < Duration::from_millis(16),
        "10M frame read p95 took {frame_p95:?} (max {frame_max:?})"
    );
    let per_sample_budget_ns = if cfg!(debug_assertions) {
        2000.0
    } else {
        500.0
    };
    assert!(
        ns_per_sample < per_sample_budget_ns,
        "10M sampling took {ns_per_sample:.1} ns/sample"
    );
    drop(snap);
    drop(rec);

    // Rolling window: 10,000,000 samples recorded into a 1,000,000-sample ring.
    let mut rolling = Recorder::new(specs(), 1_000_000);
    let start = Instant::now();
    for i in 0..10_000_000u64 {
        rolling.record(i, &sample_row(i));
    }
    let rolling_elapsed = start.elapsed();
    let rolling_ns = rolling_elapsed.as_secs_f64() * 1e9 / 10_000_000.0;
    assert_eq!(rolling.len(), 1_000_000);
    assert_eq!(rolling.first_timestamp(), Some(9_000_000));
    assert_eq!(rolling.last_timestamp(), Some(9_999_999));
    let snap = rolling.snapshot();
    assert_eq!(snap.len(), 1_000_000);
    assert_eq!(snap.timestamp(0), Some(9_000_000));
    assert_eq!(
        snap.get(999_999, 3),
        Some(Sample::new(9_999_999 & 0xFFFF_FFFF, 0))
    );
    let mut rolling_snapshot_times = Vec::new();
    let mut rolling_frame_times = Vec::new();
    for _ in 0..100 {
        let t = Instant::now();
        let s = rolling.snapshot();
        rolling_snapshot_times.push(t.elapsed());
        let t = Instant::now();
        let checksum = frame_read(&s, 1920);
        rolling_frame_times.push(t.elapsed());
        assert_ne!(checksum, 0);
    }
    let rolling_snapshot_max = max(&rolling_snapshot_times);
    let rolling_snapshot_p95 = p95(&rolling_snapshot_times);
    let rolling_frame_max = max(&rolling_frame_times);
    let rolling_frame_p95 = p95(&rolling_frame_times);
    eprintln!(
        "SUP-04 rolling 10M -> 1M x 4: record {:.1} ms ({:.1} ns/sample), snapshot p95 {:.3} / max {:.3} ms, frame(1920) p95 {:.3} / max {:.3} ms",
        rolling_elapsed.as_secs_f64() * 1000.0,
        rolling_ns,
        rolling_snapshot_p95.as_secs_f64() * 1000.0,
        rolling_snapshot_max.as_secs_f64() * 1000.0,
        rolling_frame_p95.as_secs_f64() * 1000.0,
        rolling_frame_max.as_secs_f64() * 1000.0,
    );
    assert!(
        rolling_snapshot_p95 < Duration::from_millis(16),
        "rolling snapshot p95 took {rolling_snapshot_p95:?} (max {rolling_snapshot_max:?})"
    );
    assert!(
        rolling_frame_p95 < Duration::from_millis(16),
        "rolling frame read p95 took {rolling_frame_p95:?} (max {rolling_frame_max:?})"
    );
    assert!(
        rolling_ns < per_sample_budget_ns,
        "rolling sampling took {rolling_ns:.1} ns/sample"
    );
}

#[test]
fn snapshot_is_zero_copy_and_versioned() {
    // 1,000,000 samples x 4 columns: snapshot must only clone chunk pointers,
    // while a full sample copy moves ~64 MB.
    let mut rec = Recorder::new(specs(), 1_000_000);
    for i in 0..1_000_000u64 {
        rec.record(i, &sample_row(i));
    }
    let version = rec.version();
    let start = Instant::now();
    let snap = rec.snapshot();
    let snapshot_time = start.elapsed();
    assert_eq!(snap.version(), version);
    assert_eq!(snap.len(), 1_000_000);

    // Full copy of all sample cells (what a legacy redraw clone would do).
    let start = Instant::now();
    let mut copied: Vec<Sample> = Vec::with_capacity(4_000_000);
    for chunk in snap.chunks() {
        for col in 0..snap.columns() {
            if let Some(column) = chunk.column(col) {
                copied.extend_from_slice(column);
            }
        }
    }
    let copy_time = start.elapsed();
    assert_eq!(copied.len(), 4_000_000);
    eprintln!(
        "SUP-04 zero-copy: snapshot(1M x 4) {:.3} ms vs full copy {:.1} ms ({:.0}x)",
        snapshot_time.as_secs_f64() * 1000.0,
        copy_time.as_secs_f64() * 1000.0,
        copy_time.as_secs_f64() / snapshot_time.as_secs_f64().max(1e-9)
    );
    assert!(
        snapshot_time * 10 < copy_time,
        "snapshot {snapshot_time:?} should be far cheaper than a full copy {copy_time:?}"
    );

    // Versioned isolation: appending into the shared tail chunk must not
    // mutate the snapshot (Arc::make_mut copies only that one chunk).
    let old_version = snap.version();
    let old_last = snap.timestamp(999_999);
    rec.record(1_000_000, &sample_row(1_000_000));
    assert_eq!(snap.len(), 1_000_000);
    assert_eq!(snap.version(), old_version);
    assert_eq!(snap.timestamp(999_999), old_last);
    let new_snap = rec.snapshot();
    assert!(new_snap.version() > old_version);
    assert_eq!(new_snap.len(), 1_000_000);
    assert_eq!(new_snap.timestamp(0), Some(1));
    assert_eq!(new_snap.timestamp(999_999), Some(1_000_000));

    // 100 redraws over a growing recording: every snapshot stays under 16 ms
    // and no snapshot clones the sample table.
    let mut redraw_times = Vec::new();
    for i in 0..100u64 {
        rec.record(1_000_001 + i, &sample_row(1_000_001 + i));
        let t = Instant::now();
        let s = rec.snapshot();
        redraw_times.push(t.elapsed());
        assert_eq!(s.len(), 1_000_000);
    }
    let redraw_max = max(&redraw_times);
    let redraw_p95 = p95(&redraw_times);
    eprintln!(
        "SUP-04 100 redraw snapshots: p95 {:.3} ms, max {:.3} ms, median {:.3} ms",
        redraw_p95.as_secs_f64() * 1000.0,
        redraw_max.as_secs_f64() * 1000.0,
        median(redraw_times).as_secs_f64() * 1000.0
    );
    assert!(
        redraw_p95 < Duration::from_millis(16),
        "redraw snapshot p95 took {redraw_p95:?} (max {redraw_max:?})"
    );
}

struct BufferNode {
    input: SignalId,
    output: SignalId,
    cached: u64,
}

impl Node for BufferNode {
    fn read(&mut self, signals: &[Signal]) -> CoreResult<()> {
        self.cached = signals[self.input].get_value();
        Ok(())
    }

    fn write(&mut self, signals: &mut [Signal], ctx: &mut WriteCtx) -> CoreResult<()> {
        ctx.set(signals, self.output, self.cached & 1)
    }
}

fn chain_model(len: usize) -> (Model, Vec<SignalId>) {
    let mut m = Model::new();
    let mut ids = Vec::with_capacity(len + 1);
    for i in 0..=len {
        ids.push(m.new_signal(&format!("s{i}"), 1));
    }
    for i in 0..len {
        m.add_node(
            &[ids[i]],
            Box::new(BufferNode {
                input: ids[i],
                output: ids[i + 1],
                cached: 0,
            }),
        );
    }
    m.init_noise(false);
    (m, ids)
}

fn run_chain_steps(
    m: &mut Model,
    input: SignalId,
    steps: u64,
    mut rec: Option<&mut Recorder>,
    rec_ids: &[SignalId],
) {
    for step in 0..steps {
        m.drive(input, step & 1, 0).unwrap();
        m.do_step();
        if let Some(r) = rec.as_deref_mut() {
            r.record_model(step, m, rec_ids);
        }
    }
}

#[test]
fn sampling_overhead_relative_to_model_steps() {
    const LEN: usize = 64;
    const STEPS: u64 = 20_000;
    let (mut model, ids) = chain_model(LEN);
    let rec_ids = [ids[0], ids[LEN / 2], ids[LEN]];
    let rec_specs = || {
        vec![
            SignalSpec::new("in", 1),
            SignalSpec::new("mid", 1),
            SignalSpec::new("out", 1),
        ]
    };

    // Warm up both paths.
    run_chain_steps(&mut model, ids[0], 1000, None, &rec_ids);
    let mut warm = Recorder::new(rec_specs(), 0);
    run_chain_steps(&mut model, ids[0], 1000, Some(&mut warm), &rec_ids);

    // Best of three runs for each path; the shared build machine can be busy,
    // so the minimum is the least noisy estimate of the intrinsic cost.
    let mut step_best = Duration::MAX;
    for _ in 0..3 {
        let start = Instant::now();
        run_chain_steps(&mut model, ids[0], STEPS, None, &rec_ids);
        step_best = step_best.min(start.elapsed());
    }
    let mut rec_best = Duration::MAX;
    for _ in 0..3 {
        let mut rec = Recorder::new(rec_specs(), 0);
        let start = Instant::now();
        for step in 0..STEPS {
            rec.record_model(step, &model, &rec_ids);
        }
        rec_best = rec_best.min(start.elapsed());
        assert_eq!(rec.len(), STEPS as usize);
    }
    let mut with_best = Duration::MAX;
    for _ in 0..3 {
        let mut rec = Recorder::new(rec_specs(), 0);
        let start = Instant::now();
        run_chain_steps(&mut model, ids[0], STEPS, Some(&mut rec), &rec_ids);
        with_best = with_best.min(start.elapsed());
        assert_eq!(rec.len(), STEPS as usize);
    }
    let overhead = rec_best.as_secs_f64() / step_best.as_secs_f64();
    let end_to_end = (with_best.as_secs_f64() - step_best.as_secs_f64()) / step_best.as_secs_f64();
    eprintln!(
        "SUP-04 sampling overhead: {STEPS} steps x {LEN}-node chain: step {:.1} ms, 3-column record_model {:.3} ms, isolated overhead {:.2}%, end-to-end with recorder {:.1} ms ({:+.2}%)",
        step_best.as_secs_f64() * 1000.0,
        rec_best.as_secs_f64() * 1000.0,
        overhead * 100.0,
        with_best.as_secs_f64() * 1000.0,
        end_to_end * 100.0
    );
    // SUP-04 target: recording overhead relative to simulation steps < 5%.
    assert!(
        overhead < 0.05,
        "isolated recording overhead {:.2}% exceeded 5%",
        overhead * 100.0
    );
    // End-to-end sanity bound (noisy on a shared machine, so generous).
    assert!(
        end_to_end < 1.0,
        "end-to-end recording overhead {:.2}% exceeded 100%",
        end_to_end * 100.0
    );
}
