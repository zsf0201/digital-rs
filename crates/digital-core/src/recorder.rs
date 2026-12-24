//! Columnar ring-buffer recorder for waveforms and data plots (SUP-04).
//!
//! The recorder stores one timestamp column plus one column per signal. Each
//! cell is an inline 64-bit value and high-Z mask; the signal width lives in
//! the column metadata. Samples are kept in fixed-size chunks (`CHUNK_SIZE`)
//! referenced through `Arc`, so:
//!
//! * appending is O(1), including when the ring is full (the oldest sample is
//!   dropped by advancing the front offset);
//! * [`Recorder::snapshot`] clones only chunk pointers (zero-copy of sample
//!   data) and is isolated from later writes: a chunk shared with a snapshot
//!   is cloned on first write (`Arc::make_mut`).
//!
//! Tracking and trigger filters are bitmasks over the signal columns and are
//! evaluated on the write path without allocating.

use crate::bits::{Value, mask};
use crate::data::DataValue;
use crate::model::{Model, Signal, SignalId};
use crate::testing_executor::ValueTable;
use std::collections::VecDeque;
use std::ops::Range;
use std::sync::Arc;

/// Number of samples stored in one chunk.
pub const CHUNK_SIZE: usize = 1024;

/// Metadata of one recorded signal column.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SignalSpec {
    pub name: String,
    pub bits: u32,
}

impl SignalSpec {
    pub fn new(name: impl Into<String>, bits: u32) -> Self {
        Self {
            name: name.into(),
            bits,
        }
    }

    pub fn from_signal(signal: &Signal) -> Self {
        Self {
            name: signal.name.clone(),
            bits: signal.bits,
        }
    }
}

/// One recorded cell: 64-bit value plus high-Z mask.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Sample {
    pub value: u64,
    pub high_z: u64,
}

impl Sample {
    pub const ZERO: Self = Self {
        value: 0,
        high_z: 0,
    };

    pub const fn new(value: u64, high_z: u64) -> Self {
        Self { value, high_z }
    }

    pub fn from_value(value: Value) -> Self {
        Self {
            value: value.value(),
            high_z: value.high_z(),
        }
    }

    pub fn from_signal(signal: &Signal) -> Self {
        Self {
            value: signal.value,
            high_z: signal.high_z,
        }
    }

    pub fn to_value(self, bits: u32) -> Value {
        Value::from_parts(self.value, self.high_z, bits)
    }

    pub fn is_high_z(self) -> bool {
        self.high_z != 0
    }

    /// Formats the cell like `Value::format` (`0`/`1`/`Z`/`1z10`/short hex).
    pub fn format(self, bits: u32) -> String {
        self.to_value(bits).format()
    }
}

/// Trigger condition evaluated on the boolean value of each selected signal.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TriggerMode {
    /// Record every sample.
    #[default]
    Always,
    /// Record while `(signals & mask) == (value & mask)`.
    Level,
    /// Record on a 0 -> 1 transition of any selected signal.
    Rising,
    /// Record on a 1 -> 0 transition of any selected signal.
    Falling,
    /// Record on any edge of any selected signal.
    BothEdges,
    /// Record when any selected signal changes (including high-Z changes).
    Change,
}

/// Trigger filter: `mask` selects signal columns (bit `i` = signal `i`),
/// `value` is the expected pattern for [`TriggerMode::Level`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Trigger {
    pub mode: TriggerMode,
    pub mask: u64,
    pub value: u64,
}

impl Default for Trigger {
    fn default() -> Self {
        Self::always()
    }
}

impl Trigger {
    pub const fn always() -> Self {
        Self {
            mode: TriggerMode::Always,
            mask: 0,
            value: 0,
        }
    }

    pub const fn level(mask: u64, value: u64) -> Self {
        Self {
            mode: TriggerMode::Level,
            mask,
            value,
        }
    }

    pub const fn rising(mask: u64) -> Self {
        Self {
            mode: TriggerMode::Rising,
            mask,
            value: 0,
        }
    }

    pub const fn falling(mask: u64) -> Self {
        Self {
            mode: TriggerMode::Falling,
            mask,
            value: 0,
        }
    }

    pub const fn both_edges(mask: u64) -> Self {
        Self {
            mode: TriggerMode::BothEdges,
            mask,
            value: 0,
        }
    }

    pub const fn change(mask: u64) -> Self {
        Self {
            mode: TriggerMode::Change,
            mask,
            value: 0,
        }
    }

    pub fn is_always(&self) -> bool {
        self.mode == TriggerMode::Always
    }
}

#[inline]
fn bit_set(mask: u64, index: usize) -> bool {
    index < 64 && (mask >> index) & 1 != 0
}

fn all_bits(count: usize) -> u64 {
    if count >= 64 {
        u64::MAX
    } else {
        (1u64 << count) - 1
    }
}

#[derive(Clone, Debug)]
struct Chunk {
    timestamps: Vec<u64>,
    /// One column per signal; empty vectors are untracked columns.
    columns: Vec<Vec<Sample>>,
    len: usize,
}

impl Chunk {
    fn new(signals: &[SignalSpec], track_mask: u64) -> Self {
        let columns = (0..signals.len())
            .map(|col| {
                if bit_set(track_mask, col) {
                    vec![Sample::ZERO; CHUNK_SIZE]
                } else {
                    Vec::new()
                }
            })
            .collect();
        Self {
            timestamps: vec![0u64; CHUNK_SIZE],
            columns,
            len: 0,
        }
    }
}

/// Columnar ring-buffer recorder.
#[derive(Clone, Debug)]
pub struct Recorder {
    signals: Vec<SignalSpec>,
    max_size: usize,
    track_mask: u64,
    trigger: Trigger,
    chunks: VecDeque<Arc<Chunk>>,
    front_offset: usize,
    len: usize,
    next_seq: u64,
    version: u64,
    prev_trigger: Option<(u64, u64)>,
    prev_samples: Vec<Sample>,
}

impl Recorder {
    /// Creates a recorder for `signals` keeping at most `max_size` samples
    /// (`0` means unlimited). All signals are tracked and no trigger filter is
    /// active initially.
    pub fn new(signals: Vec<SignalSpec>, max_size: usize) -> Self {
        let track_mask = all_bits(signals.len());
        let prev_samples = vec![Sample::ZERO; signals.len()];
        Self {
            signals,
            max_size,
            track_mask,
            trigger: Trigger::always(),
            chunks: VecDeque::new(),
            front_offset: 0,
            len: 0,
            next_seq: 0,
            version: 0,
            prev_trigger: None,
            prev_samples,
        }
    }

    /// Creates a recorder whose columns are the given model signals.
    pub fn new_from_model(model: &Model, ids: &[SignalId], max_size: usize) -> Self {
        let signals = ids
            .iter()
            .map(|&id| SignalSpec::from_signal(&model.signals[id]))
            .collect();
        Self::new(signals, max_size)
    }

    pub fn signals(&self) -> &[SignalSpec] {
        &self.signals
    }

    pub fn columns(&self) -> usize {
        self.signals.len()
    }

    pub fn column_name(&self, col: usize) -> Option<&str> {
        self.signals.get(col).map(|s| s.name.as_str())
    }

    pub fn column_bits(&self, col: usize) -> Option<u32> {
        self.signals.get(col).map(|s| s.bits)
    }

    pub fn max_size(&self) -> usize {
        self.max_size
    }

    /// Changes the retention window. If the new limit is smaller than the
    /// current sample count, the oldest samples are dropped immediately.
    pub fn set_max_size(&mut self, max_size: usize) -> &mut Self {
        self.max_size = max_size;
        if max_size > 0 && self.len > max_size {
            let excess = self.len - max_size;
            self.drop_oldest(excess);
            self.version += 1;
        }
        self
    }

    pub fn track_mask(&self) -> u64 {
        self.track_mask
    }

    /// Selects which signal columns are recorded (bit `i` = signal `i`).
    /// Columns that are untracked at chunk creation time read back as zero.
    pub fn set_track_mask(&mut self, mask: u64) -> &mut Self {
        self.track_mask = mask;
        self.version += 1;
        self
    }

    pub fn is_tracked(&self, col: usize) -> bool {
        bit_set(self.track_mask, col)
    }

    pub fn trigger(&self) -> Trigger {
        self.trigger
    }

    /// Installs a trigger filter. Edge modes compare against the previous
    /// sample passed to [`Recorder::record`], so the first sample never
    /// triggers an edge.
    pub fn set_trigger(&mut self, trigger: Trigger) -> &mut Self {
        self.trigger = trigger;
        self.prev_trigger = None;
        self.prev_samples.fill(Sample::ZERO);
        self
    }

    pub fn len(&self) -> usize {
        self.len
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// Monotonic version counter bumped on every stored sample and on
    /// structural changes (clear, retention/tracking changes).
    pub fn version(&self) -> u64 {
        self.version
    }

    /// Sequence number of the next stored sample.
    pub fn next_seq(&self) -> u64 {
        self.next_seq
    }

    /// Sequence number of the oldest retained sample.
    pub fn start_seq(&self) -> u64 {
        self.next_seq - self.len as u64
    }

    pub fn first_timestamp(&self) -> Option<u64> {
        let front = self.chunks.front()?;
        front.timestamps.get(self.front_offset).copied()
    }

    pub fn last_timestamp(&self) -> Option<u64> {
        let back = self.chunks.back()?;
        back.len
            .checked_sub(1)
            .and_then(|i| back.timestamps.get(i).copied())
    }

    /// Drops all samples. The sequence counter keeps increasing so snapshots
    /// and versions remain comparable.
    pub fn clear(&mut self) {
        self.chunks.clear();
        self.front_offset = 0;
        self.len = 0;
        self.prev_trigger = None;
        self.prev_samples.fill(Sample::ZERO);
        self.version += 1;
    }

    fn drop_oldest(&mut self, mut count: usize) {
        while count > 0 && self.len > 0 {
            let Some(front) = self.chunks.front() else {
                break;
            };
            let available = front.len - self.front_offset;
            let take = count.min(available);
            self.front_offset += take;
            self.len -= take;
            count -= take;
            if self.front_offset >= front.len {
                self.chunks.pop_front();
                self.front_offset = 0;
            }
        }
    }

    fn make_room(&mut self) {
        if self.max_size > 0 && self.len >= self.max_size {
            let excess = self.len + 1 - self.max_size;
            self.drop_oldest(excess);
        }
    }

    fn trigger_matches<F: Fn(usize) -> Sample>(&mut self, get: &F) -> bool {
        let trigger = self.trigger;
        if trigger.mode == TriggerMode::Always {
            return true;
        }
        let mut cur_bits = 0u64;
        let mut cur_hz = 0u64;
        let mut changed_full = false;
        let mut current = [Sample::ZERO; 64];
        let limit = self.signals.len().min(64);
        for col in 0..limit {
            if !bit_set(trigger.mask, col) {
                continue;
            }
            let sample = get(col);
            let m = mask(self.signals[col].bits);
            let hz = sample.high_z & m;
            let normalized = Sample {
                value: sample.value & m & !hz,
                high_z: hz,
            };
            current[col] = normalized;
            if normalized != self.prev_samples[col] {
                changed_full = true;
            }
            if normalized.value != 0 {
                cur_bits |= 1u64 << col;
            }
            if normalized.high_z != 0 {
                cur_hz |= 1u64 << col;
            }
        }
        let previous = self.prev_trigger;
        self.prev_trigger = Some((cur_bits, cur_hz));
        for col in 0..limit {
            if bit_set(trigger.mask, col) {
                self.prev_samples[col] = current[col];
            }
        }
        let Some((prev_bits, _prev_hz)) = previous else {
            return trigger.mode == TriggerMode::Level
                && (cur_bits & trigger.mask) == (trigger.value & trigger.mask);
        };
        match trigger.mode {
            TriggerMode::Always => true,
            TriggerMode::Level => (cur_bits & trigger.mask) == (trigger.value & trigger.mask),
            TriggerMode::Rising => ((cur_bits & !prev_bits) & trigger.mask) != 0,
            TriggerMode::Falling => ((!cur_bits & prev_bits) & trigger.mask) != 0,
            TriggerMode::BothEdges => {
                (((cur_bits & !prev_bits) | (!cur_bits & prev_bits)) & trigger.mask) != 0
            }
            TriggerMode::Change => changed_full,
        }
    }

    fn record_with<F: Fn(usize) -> Sample>(&mut self, timestamp: u64, get: F) -> bool {
        if !self.trigger_matches(&get) {
            return false;
        }
        self.make_room();
        let need_new = match self.chunks.back() {
            Some(chunk) => chunk.len >= CHUNK_SIZE,
            None => true,
        };
        if need_new {
            self.chunks
                .push_back(Arc::new(Chunk::new(&self.signals, self.track_mask)));
        }
        let Some(back) = self.chunks.back_mut() else {
            return false;
        };
        let chunk = Arc::make_mut(back);
        let index = chunk.len;
        chunk.timestamps[index] = timestamp;
        for (col, spec) in self.signals.iter().enumerate() {
            if !bit_set(self.track_mask, col) {
                continue;
            }
            let sample = get(col);
            let m = mask(spec.bits);
            let hz = sample.high_z & m;
            chunk.columns[col][index] = Sample {
                value: sample.value & m & !hz,
                high_z: hz,
            };
        }
        chunk.len += 1;
        self.len += 1;
        self.next_seq += 1;
        self.version += 1;
        true
    }

    /// Records one sample. Returns `true` when the sample passed the trigger
    /// filter and was stored.
    pub fn record(&mut self, timestamp: u64, values: &[Sample]) -> bool {
        self.record_with(timestamp, |col| {
            values.get(col).copied().unwrap_or_default()
        })
    }

    /// Convenience wrapper around [`Recorder::record`] for [`Value`] slices.
    pub fn record_values(&mut self, timestamp: u64, values: &[Value]) -> bool {
        self.record_with(timestamp, |col| {
            values
                .get(col)
                .map(|v| Sample::from_value(*v))
                .unwrap_or_default()
        })
    }

    /// Records the current values of the given model signals without
    /// allocating.
    pub fn record_model(&mut self, timestamp: u64, model: &Model, ids: &[SignalId]) -> bool {
        self.record_with(timestamp, |col| {
            ids.get(col)
                .map(|&id| Sample::from_signal(&model.signals[id]))
                .unwrap_or_default()
        })
    }

    /// Creates a zero-copy, versioned snapshot of the retained samples.
    pub fn snapshot(&self) -> RecorderSnapshot {
        let mut chunks = Vec::with_capacity(self.chunks.len());
        let mut offsets = Vec::with_capacity(self.chunks.len());
        let mut row = 0usize;
        for (index, chunk) in self.chunks.iter().enumerate() {
            offsets.push(row);
            let valid = if index == 0 {
                chunk.len - self.front_offset
            } else {
                chunk.len
            };
            row += valid;
            chunks.push(Arc::clone(chunk));
        }
        debug_assert_eq!(row, self.len);
        RecorderSnapshot {
            version: self.version,
            start_seq: self.next_seq - self.len as u64,
            len: self.len,
            front_offset: self.front_offset,
            chunks,
            offsets,
            signals: self.signals.clone(),
            track_mask: self.track_mask,
        }
    }

    /// Converts the retained samples into a legacy [`ValueTable`].
    pub fn to_value_table(&self) -> ValueTable {
        self.snapshot().to_value_table()
    }
}

/// Zero-copy view of the samples retained at snapshot time.
#[derive(Clone, Debug)]
pub struct RecorderSnapshot {
    version: u64,
    start_seq: u64,
    len: usize,
    front_offset: usize,
    chunks: Vec<Arc<Chunk>>,
    offsets: Vec<usize>,
    signals: Vec<SignalSpec>,
    track_mask: u64,
}

impl RecorderSnapshot {
    pub fn version(&self) -> u64 {
        self.version
    }

    pub fn start_seq(&self) -> u64 {
        self.start_seq
    }

    pub fn len(&self) -> usize {
        self.len
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    pub fn signals(&self) -> &[SignalSpec] {
        &self.signals
    }

    pub fn columns(&self) -> usize {
        self.signals.len()
    }

    pub fn column_name(&self, col: usize) -> Option<&str> {
        self.signals.get(col).map(|s| s.name.as_str())
    }

    pub fn column_bits(&self, col: usize) -> Option<u32> {
        self.signals.get(col).map(|s| s.bits)
    }

    pub fn track_mask(&self) -> u64 {
        self.track_mask
    }

    pub fn is_tracked(&self, col: usize) -> bool {
        bit_set(self.track_mask, col)
    }

    fn locate(&self, row: usize) -> Option<(usize, usize)> {
        if row >= self.len {
            return None;
        }
        let chunk_index = self.offsets.partition_point(|&offset| offset <= row) - 1;
        let local = row - self.offsets[chunk_index];
        let index = if chunk_index == 0 {
            self.front_offset + local
        } else {
            local
        };
        Some((chunk_index, index))
    }

    pub fn timestamp(&self, row: usize) -> Option<u64> {
        let (chunk_index, index) = self.locate(row)?;
        self.chunks[chunk_index].timestamps.get(index).copied()
    }

    pub fn get(&self, row: usize, col: usize) -> Option<Sample> {
        let (chunk_index, index) = self.locate(row)?;
        if col >= self.signals.len() {
            return None;
        }
        let column = &self.chunks[chunk_index].columns[col];
        if column.is_empty() {
            Some(Sample::ZERO)
        } else {
            column.get(index).copied()
        }
    }

    pub fn chunk_count(&self) -> usize {
        self.chunks.len()
    }

    /// Zero-copy view of chunk `index` (contiguous timestamp and column
    /// slices).
    pub fn chunk(&self, index: usize) -> Option<ChunkView<'_>> {
        let chunk = self.chunks.get(index)?;
        let start = if index == 0 { self.front_offset } else { 0 };
        let valid = chunk.len - start;
        Some(ChunkView {
            start_row: self.offsets[index],
            timestamps: &chunk.timestamps[start..start + valid],
            columns: &chunk.columns,
            col_start: start,
            col_len: valid,
        })
    }

    /// Iterates over all chunks in row order.
    pub fn chunks(&self) -> ChunkIter<'_> {
        ChunkIter {
            snapshot: self,
            next: 0,
        }
    }

    /// Index of the last row whose timestamp is `<= timestamp` (requires
    /// non-decreasing timestamps).
    pub fn index_at_or_before(&self, timestamp: u64) -> Option<usize> {
        let mut lo = 0usize;
        let mut hi = self.len;
        while lo < hi {
            let mid = lo + (hi - lo) / 2;
            if self.timestamp(mid)? <= timestamp {
                lo = mid + 1;
            } else {
                hi = mid;
            }
        }
        lo.checked_sub(1)
    }

    /// Like [`Self::index_at_or_before`] for a floating-point time.
    pub fn index_at_or_before_f64(&self, time: f64) -> Option<usize> {
        if time.is_nan() || time < 0.0 {
            return None;
        }
        if time == f64::INFINITY {
            return self.len.checked_sub(1);
        }
        let mut lo = 0usize;
        let mut hi = self.len;
        while lo < hi {
            let mid = lo + (hi - lo) / 2;
            if (self.timestamp(mid)? as f64) <= time {
                lo = mid + 1;
            } else {
                hi = mid;
            }
        }
        lo.checked_sub(1)
    }

    /// Index of the first row whose timestamp is `>= timestamp`.
    pub fn index_at_or_after(&self, timestamp: u64) -> Option<usize> {
        let mut lo = 0usize;
        let mut hi = self.len;
        while lo < hi {
            let mid = lo + (hi - lo) / 2;
            if self.timestamp(mid)? < timestamp {
                lo = mid + 1;
            } else {
                hi = mid;
            }
        }
        (lo < self.len).then_some(lo)
    }

    /// Zero-copy sub-range of rows.
    pub fn slice(&self, range: Range<usize>) -> SnapshotSlice<'_> {
        let start = range.start.min(self.len);
        let end = range.end.min(self.len).max(start);
        SnapshotSlice {
            snapshot: self,
            start,
            end,
        }
    }

    pub fn column_iter(&self, col: usize) -> ColumnIter<'_> {
        ColumnIter {
            snapshot: self,
            col,
            row: 0,
            end: self.len,
        }
    }

    /// Converts the snapshot into a legacy [`ValueTable`] (one row per
    /// sample, formatted like `ValueTableObserver` / `ScopeTrigger`).
    pub fn to_value_table(&self) -> ValueTable {
        let names = self.signals.iter().map(|s| s.name.clone()).collect();
        let mut table = ValueTable::new(names);
        let mut values = Vec::with_capacity(self.signals.len());
        for row in 0..self.len {
            values.clear();
            for (col, spec) in self.signals.iter().enumerate() {
                let sample = self.get(row, col).unwrap_or_default();
                values.push(DataValue::from_parts(
                    sample.value,
                    sample.high_z,
                    spec.bits,
                ));
            }
            table.add_values(&values, "");
        }
        table
    }
}

/// Contiguous zero-copy view of one chunk inside a [`RecorderSnapshot`].
#[derive(Clone, Copy, Debug)]
pub struct ChunkView<'a> {
    start_row: usize,
    timestamps: &'a [u64],
    columns: &'a [Vec<Sample>],
    col_start: usize,
    col_len: usize,
}

impl<'a> ChunkView<'a> {
    pub fn start_row(&self) -> usize {
        self.start_row
    }

    pub fn len(&self) -> usize {
        self.timestamps.len()
    }

    pub fn is_empty(&self) -> bool {
        self.timestamps.is_empty()
    }

    pub fn timestamps(&self) -> &'a [u64] {
        self.timestamps
    }

    pub fn timestamp(&self, index: usize) -> Option<u64> {
        self.timestamps.get(index).copied()
    }

    /// Contiguous slice of column `col`, or `None` when the column is
    /// untracked or out of range.
    pub fn column(&self, col: usize) -> Option<&'a [Sample]> {
        let column = self.columns.get(col)?;
        if column.is_empty() {
            None
        } else {
            Some(&column[self.col_start..self.col_start + self.col_len])
        }
    }

    pub fn get(&self, index: usize, col: usize) -> Option<Sample> {
        if index >= self.len() || col >= self.columns.len() {
            return None;
        }
        let column = &self.columns[col];
        if column.is_empty() {
            Some(Sample::ZERO)
        } else {
            column.get(self.col_start + index).copied()
        }
    }
}

/// Iterator over the chunks of a [`RecorderSnapshot`].
#[derive(Clone, Debug)]
pub struct ChunkIter<'a> {
    snapshot: &'a RecorderSnapshot,
    next: usize,
}

impl<'a> Iterator for ChunkIter<'a> {
    type Item = ChunkView<'a>;

    fn next(&mut self) -> Option<Self::Item> {
        let view = self.snapshot.chunk(self.next)?;
        self.next += 1;
        Some(view)
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        let remaining = self.snapshot.chunk_count() - self.next;
        (remaining, Some(remaining))
    }
}

impl ExactSizeIterator for ChunkIter<'_> {}

/// Zero-copy sub-range of a [`RecorderSnapshot`].
#[derive(Clone, Copy, Debug)]
pub struct SnapshotSlice<'a> {
    snapshot: &'a RecorderSnapshot,
    start: usize,
    end: usize,
}

impl<'a> SnapshotSlice<'a> {
    pub fn len(&self) -> usize {
        self.end - self.start
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn start(&self) -> usize {
        self.start
    }

    pub fn end(&self) -> usize {
        self.end
    }

    pub fn timestamp(&self, index: usize) -> Option<u64> {
        if index < self.len() {
            self.snapshot.timestamp(self.start + index)
        } else {
            None
        }
    }

    pub fn get(&self, index: usize, col: usize) -> Option<Sample> {
        if index < self.len() {
            self.snapshot.get(self.start + index, col)
        } else {
            None
        }
    }

    pub fn column_iter(&self, col: usize) -> ColumnIter<'_> {
        ColumnIter {
            snapshot: self.snapshot,
            col,
            row: self.start,
            end: self.end,
        }
    }
}

/// Iterator over `(timestamp, sample)` pairs of one column.
#[derive(Clone, Debug)]
pub struct ColumnIter<'a> {
    snapshot: &'a RecorderSnapshot,
    col: usize,
    row: usize,
    end: usize,
}

impl Iterator for ColumnIter<'_> {
    type Item = (u64, Sample);

    fn next(&mut self) -> Option<Self::Item> {
        if self.row >= self.end {
            return None;
        }
        let row = self.row;
        self.row += 1;
        Some((
            self.snapshot.timestamp(row)?,
            self.snapshot.get(row, self.col)?,
        ))
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        let remaining = self.end.saturating_sub(self.row);
        (remaining, Some(remaining))
    }
}

impl ExactSizeIterator for ColumnIter<'_> {}

#[cfg(test)]
mod tests {
    use super::*;

    fn specs() -> Vec<SignalSpec> {
        vec![SignalSpec::new("a", 1), SignalSpec::new("bus", 8)]
    }

    #[test]
    fn records_and_reads_back() {
        let mut rec = Recorder::new(specs(), 0);
        assert!(rec.record(0, &[Sample::new(0, 0), Sample::new(0x12, 0)]));
        assert!(rec.record(10, &[Sample::new(1, 0), Sample::new(0x34, 0)]));
        assert_eq!(rec.len(), 2);
        let snap = rec.snapshot();
        assert_eq!(snap.len(), 2);
        assert_eq!(snap.timestamp(0), Some(0));
        assert_eq!(snap.timestamp(1), Some(10));
        assert_eq!(snap.get(1, 0), Some(Sample::new(1, 0)));
        assert_eq!(snap.get(1, 1), Some(Sample::new(0x34, 0)));
        assert_eq!(snap.get(2, 0), None);
        assert_eq!(snap.get(0, 2), None);
    }

    #[test]
    fn masks_values_and_high_z() {
        let mut rec = Recorder::new(vec![SignalSpec::new("x", 8)], 0);
        rec.record(0, &[Sample::new(0xFF, 0x0F)]);
        let snap = rec.snapshot();
        assert_eq!(snap.get(0, 0), Some(Sample::new(0xF0, 0x0F)));
        assert_eq!(snap.get(0, 0).unwrap().format(8), "1111zzzz");
    }

    #[test]
    fn trigger_filters_samples() {
        let mut rec = Recorder::new(specs(), 0);
        rec.set_trigger(Trigger::rising(1));
        assert!(!rec.record(0, &[Sample::new(0, 0), Sample::new(0, 0)]));
        assert!(rec.record(1, &[Sample::new(1, 0), Sample::new(1, 0)]));
        assert!(!rec.record(2, &[Sample::new(1, 0), Sample::new(2, 0)]));
        assert!(!rec.record(3, &[Sample::new(0, 0), Sample::new(3, 0)]));
        assert!(rec.record(4, &[Sample::new(1, 0), Sample::new(4, 0)]));
        assert_eq!(rec.len(), 2);
        let snap = rec.snapshot();
        assert_eq!(snap.timestamp(0), Some(1));
        assert_eq!(snap.timestamp(1), Some(4));
    }

    #[test]
    fn track_mask_skips_columns() {
        let mut rec = Recorder::new(specs(), 0);
        rec.set_track_mask(0b10);
        rec.record(0, &[Sample::new(1, 0), Sample::new(0x42, 0)]);
        let snap = rec.snapshot();
        assert_eq!(snap.get(0, 0), Some(Sample::ZERO));
        assert_eq!(snap.get(0, 1), Some(Sample::new(0x42, 0)));
        assert!(snap.chunk(0).unwrap().column(0).is_none());
        assert!(snap.chunk(0).unwrap().column(1).is_some());
    }
}
