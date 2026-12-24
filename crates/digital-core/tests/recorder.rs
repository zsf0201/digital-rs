use digital_core::bits::Value;
use digital_core::recorder::{CHUNK_SIZE, Recorder, Sample, SignalSpec, Trigger};
use std::time::Instant;

fn specs() -> Vec<SignalSpec> {
    vec![SignalSpec::new("clk", 1), SignalSpec::new("bus", 8)]
}

fn sample(clk: u64, bus: u64) -> [Sample; 2] {
    [Sample::new(clk, 0), Sample::new(bus, 0)]
}

#[test]
fn ring_overwrites_oldest_and_keeps_order() {
    let mut rec = Recorder::new(specs(), 10);
    for i in 0..25u64 {
        assert!(rec.record(i, &sample(i & 1, i)));
    }
    assert_eq!(rec.len(), 10);
    assert_eq!(rec.first_timestamp(), Some(15));
    assert_eq!(rec.last_timestamp(), Some(24));
    let snap = rec.snapshot();
    assert_eq!(snap.len(), 10);
    for row in 0..10usize {
        let expected = 15 + row as u64;
        assert_eq!(snap.timestamp(row), Some(expected));
        assert_eq!(snap.get(row, 0), Some(Sample::new(expected & 1, 0)));
        assert_eq!(snap.get(row, 1), Some(Sample::new(expected, 0)));
    }
    assert_eq!(snap.get(10, 0), None);
    assert_eq!(snap.timestamp(10), None);
}

#[test]
fn ring_spans_multiple_chunks() {
    let max_size = CHUNK_SIZE * 2 + 17;
    let mut rec = Recorder::new(specs(), max_size);
    let total = 5000u64;
    for i in 0..total {
        rec.record(i, &sample(i & 1, i));
    }
    assert_eq!(rec.len(), max_size);
    let snap = rec.snapshot();
    let first = total - max_size as u64;
    assert_eq!(snap.timestamp(0), Some(first));
    assert_eq!(snap.timestamp(max_size - 1), Some(total - 1));
    for row in 0..max_size {
        let expected = first + row as u64;
        assert_eq!(snap.timestamp(row), Some(expected));
        assert_eq!(snap.get(row, 1), Some(Sample::new(expected & 0xFF, 0)));
    }
    // Chunk views are contiguous and cover every row exactly once.
    let mut covered = 0usize;
    for (index, chunk) in snap.chunks().enumerate() {
        assert_eq!(chunk.start_row(), covered);
        assert_eq!(chunk.len(), chunk.timestamps().len());
        for i in 0..chunk.len() {
            let row = covered + i;
            assert_eq!(chunk.timestamp(i), snap.timestamp(row));
            assert_eq!(chunk.get(i, 1), snap.get(row, 1));
        }
        covered += chunk.len();
        assert!(index < snap.chunk_count());
    }
    assert_eq!(covered, max_size);
}

#[test]
fn snapshot_is_isolated_from_later_writes() {
    let mut rec = Recorder::new(specs(), 10);
    for i in 0..10u64 {
        rec.record(i, &sample(i & 1, i));
    }
    let version = rec.version();
    let old = rec.snapshot();
    assert_eq!(old.version(), version);

    // Overwrite the whole ring many times.
    for i in 10..5000u64 {
        rec.record(i, &sample(i & 1, i));
    }
    assert_eq!(old.len(), 10);
    assert_eq!(old.version(), version);
    for row in 0..10usize {
        assert_eq!(old.timestamp(row), Some(row as u64));
        assert_eq!(old.get(row, 1), Some(Sample::new(row as u64, 0)));
    }
    let new = rec.snapshot();
    assert_eq!(new.len(), 10);
    assert_eq!(new.timestamp(0), Some(4990));
    assert_eq!(new.get(9, 1), Some(Sample::new(4999 & 0xFF, 0)));
    assert!(new.version() > old.version());
}

#[test]
fn snapshot_isolated_while_sharing_a_chunk() {
    let mut rec = Recorder::new(specs(), 0);
    for i in 0..10u64 {
        rec.record(i, &sample(i & 1, i));
    }
    let snap = rec.snapshot();
    // Appending into the same chunk must copy it on write (Arc::make_mut).
    for i in 10..500u64 {
        rec.record(i, &sample(i & 1, i));
    }
    assert_eq!(snap.len(), 10);
    assert_eq!(snap.chunk_count(), 1);
    for row in 0..10usize {
        assert_eq!(snap.timestamp(row), Some(row as u64));
        assert_eq!(snap.get(row, 1), Some(Sample::new(row as u64, 0)));
    }
    assert_eq!(rec.len(), 500);
    assert_eq!(rec.snapshot().timestamp(499), Some(499));
}

#[test]
fn slice_and_column_iterators() {
    let mut rec = Recorder::new(specs(), 0);
    for i in 0..20u64 {
        rec.record(i * 10, &sample(i & 1, i));
    }
    let snap = rec.snapshot();
    let slice = snap.slice(5..15);
    assert_eq!(slice.len(), 10);
    assert_eq!(slice.timestamp(0), Some(50));
    assert_eq!(slice.get(9, 1), Some(Sample::new(14, 0)));
    assert_eq!(slice.get(10, 0), None);
    let collected: Vec<(u64, Sample)> = slice.column_iter(1).collect();
    assert_eq!(collected.len(), 10);
    assert_eq!(collected[0], (50, Sample::new(5, 0)));
    assert_eq!(collected[9], (140, Sample::new(14, 0)));

    // Out-of-range slices clamp instead of panicking.
    let empty = snap.slice(30..40);
    assert!(empty.is_empty());
    let clamped = snap.slice(15..100);
    assert_eq!(clamped.len(), 5);

    assert_eq!(snap.index_at_or_before(0), Some(0));
    assert_eq!(snap.index_at_or_before(55), Some(5));
    assert_eq!(snap.index_at_or_before(190), Some(19));
    assert_eq!(snap.index_at_or_before(200), Some(19));
    assert_eq!(snap.index_at_or_before_f64(55.5), Some(5));
    assert_eq!(snap.index_at_or_before_f64(-1.0), None);
    assert_eq!(snap.index_at_or_after(50), Some(5));
    assert_eq!(snap.index_at_or_after(51), Some(6));
    assert_eq!(snap.index_at_or_after(200), None);
}

#[test]
fn trigger_modes_and_tracking() {
    let mut rec = Recorder::new(specs(), 0);
    rec.set_trigger(Trigger::level(0b01, 0b01));
    assert!(!rec.record(0, &sample(0, 0)));
    assert!(rec.record(1, &sample(1, 0)));
    assert!(rec.record(2, &sample(1, 0)));
    assert!(!rec.record(3, &sample(0, 0)));
    assert_eq!(rec.len(), 2);

    let mut rec = Recorder::new(specs(), 0);
    rec.set_trigger(Trigger::falling(0b01));
    assert!(!rec.record(0, &sample(1, 0)));
    assert!(!rec.record(1, &sample(1, 0)));
    assert!(rec.record(2, &sample(0, 0)));
    assert!(!rec.record(3, &sample(0, 0)));
    assert_eq!(rec.len(), 1);
    assert_eq!(rec.snapshot().timestamp(0), Some(2));

    let mut rec = Recorder::new(specs(), 0);
    rec.set_trigger(Trigger::both_edges(0b01));
    for (t, clk) in [(0, 0), (1, 1), (2, 1), (3, 0), (4, 0), (5, 1)] {
        rec.record(t, &sample(clk, 0));
    }
    let times: Vec<u64> = rec.snapshot().column_iter(0).map(|(t, _)| t).collect();
    assert_eq!(times, vec![1, 3, 5]);

    let mut rec = Recorder::new(specs(), 0);
    rec.set_trigger(Trigger::change(0b10));
    rec.record(0, &sample(0, 0));
    rec.record(1, &sample(0, 0));
    rec.record(2, &sample(0, 1));
    rec.record(3, &sample(1, 1));
    rec.record(4, &sample(1, 2));
    let times: Vec<u64> = rec.snapshot().column_iter(0).map(|(t, _)| t).collect();
    assert_eq!(times, vec![2, 4]);

    // Tracking mask: only the bus column is stored.
    let mut rec = Recorder::new(specs(), 0);
    rec.set_track_mask(0b10);
    rec.record(0, &sample(1, 0x42));
    let snap = rec.snapshot();
    assert!(!snap.is_tracked(0));
    assert!(snap.is_tracked(1));
    assert_eq!(snap.get(0, 0), Some(Sample::ZERO));
    assert_eq!(snap.get(0, 1), Some(Sample::new(0x42, 0)));
    assert!(snap.chunk(0).unwrap().column(0).is_none());
    assert_eq!(snap.chunk(0).unwrap().column(1).unwrap().len(), 1);
}

#[test]
fn record_values_and_high_z() {
    let mut rec = Recorder::new(vec![SignalSpec::new("a", 4)], 0);
    rec.record_values(0, &[Value::from_parts(0b1010, 0b0100, 4)]);
    let snap = rec.snapshot();
    assert_eq!(snap.get(0, 0), Some(Sample::new(0b1010, 0b0100)));
    assert_eq!(snap.get(0, 0).unwrap().format(4), "1z10");
}

#[test]
fn clear_resets_samples_but_not_sequence() {
    let mut rec = Recorder::new(specs(), 0);
    rec.record(0, &sample(0, 0));
    rec.record(1, &sample(1, 1));
    let before = rec.next_seq();
    rec.clear();
    assert_eq!(rec.len(), 0);
    assert!(rec.is_empty());
    assert_eq!(rec.next_seq(), before);
    assert_eq!(rec.start_seq(), before);
    assert_eq!(rec.first_timestamp(), None);
    rec.record(2, &sample(0, 2));
    let snap = rec.snapshot();
    assert_eq!(snap.len(), 1);
    assert_eq!(snap.start_seq(), before);
    assert_eq!(snap.timestamp(0), Some(2));
}

#[test]
fn set_max_size_truncates_existing_samples() {
    let mut rec = Recorder::new(specs(), 0);
    for i in 0..100u64 {
        rec.record(i, &sample(i & 1, i));
    }
    rec.set_max_size(10);
    assert_eq!(rec.len(), 10);
    let snap = rec.snapshot();
    assert_eq!(snap.timestamp(0), Some(90));
    assert_eq!(snap.get(9, 1), Some(Sample::new(99, 0)));
}

#[test]
fn million_samples_sanity() {
    // Full retention: 1,000,000 samples with two columns.
    let mut rec = Recorder::new(specs(), 1_000_000);
    let start = Instant::now();
    for i in 0..1_000_000u64 {
        rec.record(i, &sample(i & 1, i & 0xFF));
    }
    let elapsed = start.elapsed();
    assert_eq!(rec.len(), 1_000_000);
    let snap = rec.snapshot();
    assert_eq!(snap.len(), 1_000_000);
    assert_eq!(snap.chunk_count(), 1_000_000usize.div_ceil(CHUNK_SIZE));
    assert_eq!(snap.timestamp(0), Some(0));
    assert_eq!(snap.timestamp(999_999), Some(999_999));
    assert_eq!(snap.get(999_999, 1), Some(Sample::new(999_999 & 0xFF, 0)));
    assert!(
        elapsed.as_secs_f64() < 5.0,
        "recording 1M samples took {elapsed:?}"
    );

    // Rolling window: overwriting must stay O(1) per sample.
    let mut rolling = Recorder::new(specs(), 4096);
    let start = Instant::now();
    for i in 0..1_000_000u64 {
        rolling.record(i, &sample(i & 1, i & 0xFF));
    }
    let elapsed = start.elapsed();
    assert_eq!(rolling.len(), 4096);
    let snap = rolling.snapshot();
    assert_eq!(snap.timestamp(0), Some(1_000_000 - 4096));
    assert_eq!(snap.timestamp(4095), Some(999_999));
    assert_eq!(snap.get(4095, 1), Some(Sample::new(999_999 & 0xFF, 0)));
    assert!(
        elapsed.as_secs_f64() < 5.0,
        "rolling 1M samples took {elapsed:?}"
    );
}
