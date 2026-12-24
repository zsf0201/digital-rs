//! Waveform / data-plot view model and themed draw list (SUP-05).
//!
//! The module is UI-independent: it consumes a [`RecorderSnapshot`] from
//! `digital-core` and emits [`DrawCommand`] primitives in screen space using
//! the active [`Palette`]. Pure data helpers (time ticks, row layout, cursor
//! measurements, transition events and signal statistics) are public so the
//! UI layer and tests can use them without rendering.

use crate::draw::{DrawCommand, DrawList, TextAlign};
use crate::geom::{Rect, Vec2};
use crate::palette::Palette;
use digital_core::recorder::{RecorderSnapshot, Sample};

/// Layout and formatting options for the waveform view.
#[derive(Clone, Debug, PartialEq)]
pub struct WaveformOptions {
    /// Display time = raw timestamp * `time_scale` (e.g. `0.5` ns per step).
    pub time_scale: f64,
    /// Unit suffix used in time labels (empty for unitless).
    pub time_unit: String,
    pub row_height: f32,
    pub row_gap: f32,
    pub label_width: f32,
    pub axis_height: f32,
    pub font_size: f32,
    pub show_grid: bool,
    pub show_values: bool,
    /// Collect transition events in [`render_waveform`].
    pub collect_events: bool,
}

impl Default for WaveformOptions {
    fn default() -> Self {
        Self {
            time_scale: 1.0,
            time_unit: "ns".to_string(),
            row_height: 34.0,
            row_gap: 6.0,
            label_width: 132.0,
            axis_height: 28.0,
            font_size: 12.0,
            show_grid: true,
            show_values: true,
            collect_events: true,
        }
    }
}

impl WaveformOptions {
    fn scale(&self) -> f64 {
        if self.time_scale.is_finite() && self.time_scale > 0.0 {
            self.time_scale
        } else {
            1.0
        }
    }
}

/// Visible time range and screen-space plot rectangle.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WaveformView {
    /// Start of the visible time range (raw timestamp units).
    pub start: f64,
    /// End of the visible time range (raw timestamp units).
    pub end: f64,
    /// Screen-space rectangle of the waveform area (excluding labels/axis).
    pub plot: Rect,
    pub cursor_a: Option<f64>,
    pub cursor_b: Option<f64>,
}

impl WaveformView {
    /// Smallest allowed visible span.
    pub const MIN_SPAN: f64 = 1e-9;
    /// Largest allowed visible span.
    pub const MAX_SPAN: f64 = 1e15;

    pub fn new(start: f64, end: f64, plot: Rect) -> Self {
        let (start, end) = normalize_range(start, end);
        Self {
            start,
            end,
            plot,
            cursor_a: None,
            cursor_b: None,
        }
    }

    pub fn with_cursors(mut self, a: Option<f64>, b: Option<f64>) -> Self {
        self.cursor_a = a;
        self.cursor_b = b;
        self
    }

    pub fn span(&self) -> f64 {
        (self.end - self.start).max(Self::MIN_SPAN)
    }

    pub fn visible_range(&self) -> (f64, f64) {
        (self.start, self.end)
    }

    /// Maps a raw time to a screen x coordinate.
    pub fn time_to_x(&self, time: f64) -> f32 {
        if self.plot.w <= 0.0 || !time.is_finite() {
            return self.plot.x;
        }
        let t = (time - self.start) / self.span();
        self.plot.x + (t as f32) * self.plot.w
    }

    /// Maps a screen x coordinate to a raw time.
    pub fn x_to_time(&self, x: f32) -> f64 {
        if self.plot.w <= 0.0 || !x.is_finite() {
            return self.start;
        }
        let t = ((x - self.plot.x) / self.plot.w) as f64;
        self.start + t * self.span()
    }

    /// Zooms by `factor` keeping the time under screen x `x` fixed.
    pub fn zoom_at(&mut self, x: f32, factor: f64) {
        if !factor.is_finite() || factor <= 0.0 || !x.is_finite() {
            return;
        }
        let anchor = self.x_to_time(x);
        let span = self.span();
        let new_span = (span / factor).clamp(Self::MIN_SPAN, Self::MAX_SPAN);
        let ratio = (anchor - self.start) / span;
        self.start = anchor - ratio * new_span;
        self.end = self.start + new_span;
    }

    /// Pans by a pointer delta in screen pixels (content follows the pointer).
    pub fn pan_pixels(&mut self, dx: f32) {
        if self.plot.w <= 0.0 || !dx.is_finite() {
            return;
        }
        let dt = (dx as f64 / self.plot.w as f64) * self.span();
        self.start -= dt;
        self.end -= dt;
    }

    /// Fits `[min_time, max_time]` exactly into the view.
    pub fn fit(&mut self, min_time: f64, max_time: f64) {
        let (start, end) = normalize_range(min_time, max_time);
        self.start = start;
        self.end = end;
    }

    /// Fits `[min_time, max_time]` with `fraction` padding on both sides.
    pub fn fit_with_padding(&mut self, min_time: f64, max_time: f64, fraction: f64) {
        let (start, end) = normalize_range(min_time, max_time);
        let pad = ((end - start) * fraction.max(0.0)).max(0.0);
        self.start = start - pad;
        self.end = end + pad;
    }

    /// Measures the two cursors against the snapshot.
    pub fn cursor_measurement(
        &self,
        snapshot: &RecorderSnapshot,
        options: &WaveformOptions,
    ) -> Option<CursorMeasurement> {
        Some(measure_cursors(
            snapshot,
            self.cursor_a?,
            self.cursor_b?,
            options,
        ))
    }
}

fn normalize_range(start: f64, end: f64) -> (f64, f64) {
    if !start.is_finite() || !end.is_finite() || end <= start {
        if start.is_finite() {
            (start, start + 1.0)
        } else {
            (0.0, 1.0)
        }
    } else {
        (start, end)
    }
}

/// One time-axis tick.
#[derive(Clone, Debug, PartialEq)]
pub struct TimeTick {
    pub time: f64,
    pub x: f32,
    pub label: String,
    pub major: bool,
}

fn nice_step(raw: f64) -> f64 {
    if !raw.is_finite() || raw <= 0.0 {
        return 1.0;
    }
    let exponent = raw.log10().floor();
    let base = 10f64.powf(exponent);
    let fraction = raw / base;
    let nice = if fraction <= 1.0 {
        1.0
    } else if fraction <= 2.0 {
        2.0
    } else if fraction <= 5.0 {
        5.0
    } else {
        10.0
    };
    nice * base
}

/// Formats a display time value without trailing zeros.
pub fn format_time_value(value: f64) -> String {
    if !value.is_finite() {
        return "—".to_string();
    }
    let rounded = (value * 1e6).round() / 1e6;
    if rounded == 0.0 {
        return "0".to_string();
    }
    if rounded.fract() == 0.0 && rounded.abs() < 1e15 {
        format!("{}", rounded as i64)
    } else {
        format!("{rounded}")
    }
}

/// Formats a raw time with the configured scale and unit.
pub fn format_time(time: f64, options: &WaveformOptions) -> String {
    let display = time * options.scale();
    let value = format_time_value(display);
    if options.time_unit.is_empty() {
        value
    } else {
        format!("{value} {}", options.time_unit)
    }
}

/// Computes major and minor time-axis ticks for the visible range.
pub fn time_ticks(view: &WaveformView, options: &WaveformOptions, target_px: f32) -> Vec<TimeTick> {
    if view.plot.w <= 0.0 || !view.start.is_finite() || !view.end.is_finite() {
        return Vec::new();
    }
    let scale = options.scale();
    let display_span = view.span() * scale;
    let target_count = (view.plot.w / target_px.max(1.0)).max(1.0) as f64;
    let major_display_step = nice_step(display_span / target_count);
    let major_raw_step = major_display_step / scale;
    if !major_raw_step.is_finite() || major_raw_step <= 0.0 {
        return Vec::new();
    }
    let minor_raw_step = major_raw_step / 5.0;
    let first = (view.start / minor_raw_step).ceil() as i64;
    let last = (view.end / minor_raw_step).floor() as i64;
    if last < first || last.saturating_sub(first) > 10_000 {
        return Vec::new();
    }
    let mut ticks = Vec::with_capacity((last - first + 1) as usize);
    for index in first..=last {
        let time = index as f64 * minor_raw_step;
        let major = index.rem_euclid(5) == 0;
        ticks.push(TimeTick {
            time,
            x: view.time_to_x(time),
            label: if major {
                format_time(time, options)
            } else {
                String::new()
            },
            major,
        });
    }
    ticks
}

/// Screen-space layout of one signal row.
#[derive(Clone, Debug, PartialEq)]
pub struct WaveformRow {
    pub signal: usize,
    pub name: String,
    pub bits: u32,
    pub y: f32,
    pub height: f32,
    pub high_y: f32,
    pub low_y: f32,
    pub mid_y: f32,
    pub color: u32,
}

/// Computes the row layout for all snapshot columns.
pub fn layout_rows(
    snapshot: &RecorderSnapshot,
    view: &WaveformView,
    options: &WaveformOptions,
    palette: &Palette,
) -> Vec<WaveformRow> {
    let height = options.row_height.max(8.0);
    let gap = options.row_gap.max(0.0);
    let inset = (height * 0.18).max(3.0);
    let mut y = view.plot.y;
    let mut rows = Vec::with_capacity(snapshot.columns());
    for col in 0..snapshot.columns() {
        let bits = snapshot.column_bits(col).unwrap_or(1);
        rows.push(WaveformRow {
            signal: col,
            name: snapshot.column_name(col).unwrap_or("").to_string(),
            bits,
            y,
            height,
            high_y: y + inset,
            low_y: y + height - inset,
            mid_y: y + height * 0.5,
            color: if bits > 1 {
                palette.bus
            } else {
                palette.wire_high
            },
        });
        y += height + gap;
    }
    rows
}

/// Returns the signal index of the row containing screen y.
pub fn row_at_y(rows: &[WaveformRow], y: f32) -> Option<usize> {
    rows.iter()
        .find(|row| y >= row.y && y < row.y + row.height)
        .map(|row| row.signal)
}

/// Sample value at `time` (the latest sample at or before `time`).
pub fn value_at_time(snapshot: &RecorderSnapshot, col: usize, time: f64) -> Option<Sample> {
    let row = snapshot.index_at_or_before_f64(time)?;
    snapshot.get(row, col)
}

/// Per-signal cursor values.
#[derive(Clone, Debug, PartialEq)]
pub struct SignalCursorValue {
    pub signal: usize,
    pub name: String,
    pub bits: u32,
    pub value_a: Option<Sample>,
    pub value_b: Option<Sample>,
    pub text_a: String,
    pub text_b: String,
    pub delta: Option<i128>,
    pub delta_text: String,
}

/// Dual-cursor measurement (A/B, Δt and per-signal values).
#[derive(Clone, Debug, PartialEq)]
pub struct CursorMeasurement {
    pub a: f64,
    pub b: f64,
    /// Raw time difference `b - a`.
    pub delta: f64,
    /// Display time difference (`delta * time_scale`).
    pub delta_display: f64,
    pub delta_text: String,
    pub signals: Vec<SignalCursorValue>,
}

/// Measures cursors A and B against every signal column.
pub fn measure_cursors(
    snapshot: &RecorderSnapshot,
    a: f64,
    b: f64,
    options: &WaveformOptions,
) -> CursorMeasurement {
    let delta = b - a;
    let delta_display = delta * options.scale();
    let mut signals = Vec::with_capacity(snapshot.columns());
    for col in 0..snapshot.columns() {
        let bits = snapshot.column_bits(col).unwrap_or(1);
        let value_a = value_at_time(snapshot, col, a);
        let value_b = value_at_time(snapshot, col, b);
        let text_a = value_a
            .map(|s| s.format(bits))
            .unwrap_or_else(|| "—".to_string());
        let text_b = value_b
            .map(|s| s.format(bits))
            .unwrap_or_else(|| "—".to_string());
        let delta = match (value_a, value_b) {
            (Some(sa), Some(sb)) if !sa.is_high_z() && !sb.is_high_z() => {
                Some(sb.value as i128 - sa.value as i128)
            }
            _ => None,
        };
        let delta_text = match delta {
            Some(d) => d.to_string(),
            None if value_a.is_none() || value_b.is_none() => "—".to_string(),
            None => "Z".to_string(),
        };
        signals.push(SignalCursorValue {
            signal: col,
            name: snapshot.column_name(col).unwrap_or("").to_string(),
            bits,
            value_a,
            value_b,
            text_a,
            text_b,
            delta,
            delta_text,
        });
    }
    CursorMeasurement {
        a,
        b,
        delta,
        delta_display,
        delta_text: format_time(delta, options),
        signals,
    }
}

/// Single-signal readout: edges, period/frequency and duty cycle.
#[derive(Clone, Debug, PartialEq)]
pub struct SignalStats {
    pub signal: usize,
    pub name: String,
    pub bits: u32,
    pub edges: usize,
    pub rising_edges: usize,
    pub falling_edges: usize,
    /// Average raw time between rising edges.
    pub period: Option<f64>,
    /// `1 / (period * time_scale)` in display units.
    pub frequency: Option<f64>,
    /// Fraction of time the signal is high (1-bit signals only).
    pub duty_cycle: Option<f64>,
    pub min_value: Option<u64>,
    pub max_value: Option<u64>,
}

/// Computes edge/period/duty statistics for one signal column.
pub fn signal_stats(
    snapshot: &RecorderSnapshot,
    col: usize,
    range: Option<(f64, f64)>,
    options: &WaveformOptions,
) -> SignalStats {
    let bits = snapshot.column_bits(col).unwrap_or(1);
    let name = snapshot.column_name(col).unwrap_or("").to_string();
    let mut stats = SignalStats {
        signal: col,
        name,
        bits,
        edges: 0,
        rising_edges: 0,
        falling_edges: 0,
        period: None,
        frequency: None,
        duty_cycle: None,
        min_value: None,
        max_value: None,
    };
    if snapshot.is_empty() || col >= snapshot.columns() {
        return stats;
    }
    let start_row = match range {
        Some((start, _)) => snapshot.index_at_or_before_f64(start).unwrap_or(0),
        None => 0,
    };
    let end_row = match range {
        Some((_, end)) => snapshot
            .index_at_or_before_f64(end)
            .map(|i| i + 1)
            .unwrap_or(0),
        None => snapshot.len(),
    };
    if start_row >= end_row {
        return stats;
    }
    let end_time = range.map(|(_, end)| end);
    let mut previous: Option<Sample> = if start_row > 0 {
        snapshot.get(start_row - 1, col)
    } else {
        None
    };
    let mut rising_times: Vec<f64> = Vec::new();
    let mut high_time = 0.0f64;
    let mut total_time = 0.0f64;
    for row in start_row..end_row {
        let Some(sample) = snapshot.get(row, col) else {
            continue;
        };
        let Some(time) = snapshot.timestamp(row) else {
            continue;
        };
        let time = time as f64;
        let next_time = if row + 1 < end_row {
            snapshot
                .timestamp(row + 1)
                .map(|t| t as f64)
                .unwrap_or(time)
        } else {
            end_time.unwrap_or(time)
        };
        let duration = (next_time - time).max(0.0);
        if bits == 1 {
            total_time += duration;
            if !sample.is_high_z() && sample.value != 0 {
                high_time += duration;
            }
        }
        if !sample.is_high_z() {
            stats.min_value = Some(
                stats
                    .min_value
                    .map_or(sample.value, |v| v.min(sample.value)),
            );
            stats.max_value = Some(
                stats
                    .max_value
                    .map_or(sample.value, |v| v.max(sample.value)),
            );
        }
        if let Some(prev) = previous
            && (prev.value != sample.value || prev.high_z != sample.high_z)
        {
            stats.edges += 1;
            let prev_bit = !prev.is_high_z() && prev.value != 0;
            let cur_bit = !sample.is_high_z() && sample.value != 0;
            if bits == 1 {
                if !prev_bit && cur_bit {
                    stats.rising_edges += 1;
                    rising_times.push(time);
                } else if prev_bit && !cur_bit {
                    stats.falling_edges += 1;
                }
            } else if !prev.is_high_z() && !sample.is_high_z() {
                if sample.value > prev.value {
                    stats.rising_edges += 1;
                    rising_times.push(time);
                } else if sample.value < prev.value {
                    stats.falling_edges += 1;
                }
            }
        }
        previous = Some(sample);
    }
    if rising_times.len() >= 2 {
        let period = (rising_times[rising_times.len() - 1] - rising_times[0])
            / (rising_times.len() - 1) as f64;
        if period > 0.0 {
            stats.period = Some(period);
            stats.frequency = Some(1.0 / (period * options.scale()));
        }
    }
    if bits == 1 && total_time > 0.0 {
        stats.duty_cycle = Some(high_time / total_time);
    }
    stats
}

/// One signal transition in the event table.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TransitionEvent {
    pub time: u64,
    pub signal: usize,
    pub signal_name: String,
    pub bits: u32,
    pub old_value: u64,
    pub old_high_z: u64,
    pub new_value: u64,
    pub new_high_z: u64,
    pub old_text: String,
    pub new_text: String,
}

/// Lists all signal transitions, optionally restricted to `[start, end)`.
pub fn transition_events(
    snapshot: &RecorderSnapshot,
    range: Option<(u64, u64)>,
) -> Vec<TransitionEvent> {
    let mut events = Vec::new();
    if snapshot.is_empty() {
        return events;
    }
    let start_row = match range {
        Some((start, _)) => snapshot.index_at_or_after(start).unwrap_or(snapshot.len()),
        None => 0,
    };
    for row in start_row..snapshot.len() {
        let Some(time) = snapshot.timestamp(row) else {
            continue;
        };
        if let Some((_, end)) = range
            && time >= end
        {
            break;
        }
        if row == 0 {
            continue;
        }
        for col in 0..snapshot.columns() {
            if !snapshot.is_tracked(col) {
                continue;
            }
            let Some(new) = snapshot.get(row, col) else {
                continue;
            };
            let Some(old) = snapshot.get(row - 1, col) else {
                continue;
            };
            if new == old {
                continue;
            }
            let bits = snapshot.column_bits(col).unwrap_or(1);
            events.push(TransitionEvent {
                time,
                signal: col,
                signal_name: snapshot.column_name(col).unwrap_or("").to_string(),
                bits,
                old_value: old.value,
                old_high_z: old.high_z,
                new_value: new.value,
                new_high_z: new.high_z,
                old_text: old.format(bits),
                new_text: new.format(bits),
            });
        }
    }
    events
}

/// Complete render result: draw list plus pure layout/measurement data.
#[derive(Clone, Debug)]
pub struct WaveformRender {
    pub draw_list: DrawList,
    pub rows: Vec<WaveformRow>,
    pub ticks: Vec<TimeTick>,
    pub measurement: Option<CursorMeasurement>,
    pub events: Vec<TransitionEvent>,
}

/// Renders the waveform and returns the draw list together with layout,
/// cursor measurement and event data.
pub fn render_waveform(
    snapshot: &RecorderSnapshot,
    view: &WaveformView,
    palette: &Palette,
    options: &WaveformOptions,
) -> WaveformRender {
    let rows = layout_rows(snapshot, view, options, palette);
    let ticks = time_ticks(view, options, 80.0);
    let draw_list = draw_waveform(snapshot, view, palette, options, &rows, &ticks);
    let measurement = view.cursor_measurement(snapshot, options);
    let events = if options.collect_events {
        let start = view.start.max(0.0).floor() as u64;
        let end = view.end.max(0.0).ceil() as u64;
        if end > start {
            transition_events(snapshot, Some((start, end)))
        } else {
            Vec::new()
        }
    } else {
        Vec::new()
    };
    WaveformRender {
        draw_list,
        rows,
        ticks,
        measurement,
        events,
    }
}

/// Builds only the themed draw list for the waveform view.
pub fn build_waveform_draw_list(
    snapshot: &RecorderSnapshot,
    view: &WaveformView,
    palette: &Palette,
    options: &WaveformOptions,
) -> DrawList {
    let rows = layout_rows(snapshot, view, options, palette);
    let ticks = time_ticks(view, options, 80.0);
    draw_waveform(snapshot, view, palette, options, &rows, &ticks)
}

struct DrawCtx<'a> {
    snapshot: &'a RecorderSnapshot,
    view: &'a WaveformView,
    palette: &'a Palette,
    options: &'a WaveformOptions,
    rows: &'a [WaveformRow],
    ticks: &'a [TimeTick],
    out: DrawList,
}

fn draw_waveform(
    snapshot: &RecorderSnapshot,
    view: &WaveformView,
    palette: &Palette,
    options: &WaveformOptions,
    rows: &[WaveformRow],
    ticks: &[TimeTick],
) -> DrawList {
    let mut ctx = DrawCtx {
        snapshot,
        view,
        palette,
        options,
        rows,
        ticks,
        out: Vec::new(),
    };
    ctx.draw_background();
    ctx.draw_grid();
    ctx.draw_axis();
    ctx.draw_rows();
    ctx.draw_cursors();
    ctx.out
}

impl DrawCtx<'_> {
    fn draw_background(&mut self) {
        let plot = self.view.plot;
        let region = Rect::new(
            plot.x - self.options.label_width,
            plot.y - self.options.axis_height,
            plot.w + self.options.label_width,
            plot.h + self.options.axis_height,
        );
        self.out.push(DrawCommand::Rect {
            rect: region,
            fill: Some(self.palette.canvas_bg),
            stroke: None,
            width: 0.0,
        });
    }

    fn draw_grid(&mut self) {
        if !self.options.show_grid {
            return;
        }
        let plot = self.view.plot;
        for tick in self.ticks {
            if tick.x < plot.x || tick.x > plot.right() {
                continue;
            }
            self.out.push(DrawCommand::Line {
                from: Vec2::new(tick.x, plot.y),
                to: Vec2::new(tick.x, plot.bottom()),
                color: if tick.major {
                    self.palette.grid_major
                } else {
                    self.palette.grid_minor
                },
                width: 1.0,
            });
        }
        for row in self.rows {
            let y = row.y + row.height + self.options.row_gap * 0.5;
            self.out.push(DrawCommand::Line {
                from: Vec2::new(plot.x, y),
                to: Vec2::new(plot.right(), y),
                color: self.palette.grid_minor,
                width: 1.0,
            });
        }
    }

    fn draw_axis(&mut self) {
        let plot = self.view.plot;
        self.out.push(DrawCommand::Line {
            from: Vec2::new(plot.x, plot.y),
            to: Vec2::new(plot.right(), plot.y),
            color: self.palette.grid_major,
            width: 1.0,
        });
        for tick in self.ticks {
            if tick.x < plot.x || tick.x > plot.right() {
                continue;
            }
            let length = if tick.major { 5.0 } else { 2.5 };
            self.out.push(DrawCommand::Line {
                from: Vec2::new(tick.x, plot.y - length),
                to: Vec2::new(tick.x, plot.y),
                color: self.palette.grid_major,
                width: 1.0,
            });
            if tick.major && !tick.label.is_empty() {
                self.out.push(DrawCommand::Text {
                    text: tick.label.clone(),
                    position: Vec2::new(tick.x, plot.y - 8.0),
                    size: self.options.font_size,
                    color: self.palette.label_muted,
                    align: TextAlign::Center,
                });
            }
        }
    }

    fn draw_rows(&mut self) {
        let plot = self.view.plot;
        let rows = self.rows.to_vec();
        for row in &rows {
            let name_y = row.y + row.height * 0.42;
            self.out.push(DrawCommand::Text {
                text: row.name.clone(),
                position: Vec2::new(plot.x - 8.0, name_y),
                size: self.options.font_size,
                color: self.palette.label,
                align: TextAlign::Right,
            });
            let current = if self.snapshot.is_tracked(row.signal) {
                value_at_time(self.snapshot, row.signal, self.view.end)
                    .map(|s| s.format(row.bits))
                    .unwrap_or_else(|| "—".to_string())
            } else {
                "—".to_string()
            };
            self.out.push(DrawCommand::Text {
                text: current,
                position: Vec2::new(plot.x - 8.0, name_y + self.options.font_size + 2.0),
                size: self.options.font_size,
                color: self.palette.label_muted,
                align: TextAlign::Right,
            });
            self.draw_row_waveform(row);
        }
    }

    fn draw_row_waveform(&mut self, row: &WaveformRow) {
        let plot = self.view.plot;
        if plot.w <= 0.0 || self.snapshot.is_empty() || !self.snapshot.is_tracked(row.signal) {
            return;
        }
        let start_row = self
            .snapshot
            .index_at_or_before_f64(self.view.start)
            .unwrap_or(0);
        let end_row = self
            .snapshot
            .index_at_or_before_f64(self.view.end)
            .map(|i| i + 1)
            .unwrap_or(0);
        if start_row >= end_row {
            return;
        }
        let mut prev: Option<PrevState> = None;
        for chunk_index in 0..self.snapshot.chunk_count() {
            let Some(chunk) = self.snapshot.chunk(chunk_index) else {
                continue;
            };
            let chunk_start = chunk.start_row();
            let chunk_end = chunk_start + chunk.len();
            let visible_start = start_row.max(chunk_start);
            let visible_end = end_row.min(chunk_end);
            if visible_start < visible_end {
                let next_chunk_first = self
                    .snapshot
                    .chunk(chunk_index + 1)
                    .and_then(|next| next.timestamp(0));
                let column = chunk.column(row.signal);
                for global_row in visible_start..visible_end {
                    let local = global_row - chunk_start;
                    let sample = column
                        .and_then(|col| col.get(local).copied())
                        .unwrap_or_default();
                    let Some(t0) = chunk.timestamp(local) else {
                        continue;
                    };
                    let t1 = chunk
                        .timestamp(local + 1)
                        .or(next_chunk_first)
                        .map(|t| t as f64)
                        .unwrap_or(self.view.end);
                    let seg_start = (t0 as f64).max(self.view.start);
                    let seg_end = t1.min(self.view.end);
                    if seg_end < seg_start {
                        continue;
                    }
                    let x0 = self.view.time_to_x(seg_start).clamp(plot.x, plot.right());
                    let x1 = self.view.time_to_x(seg_end).clamp(plot.x, plot.right());
                    let x1 = x1.max(x0 + 1.0).min(plot.right());
                    self.draw_segment(row, sample, x0, x1, &mut prev);
                }
            }
            if chunk_end >= end_row {
                break;
            }
        }
    }

    fn draw_segment(
        &mut self,
        row: &WaveformRow,
        sample: Sample,
        x0: f32,
        x1: f32,
        prev: &mut Option<PrevState>,
    ) {
        let palette = self.palette;
        if row.bits <= 1 {
            let (y, color, high_z) = if sample.is_high_z() {
                (row.mid_y, palette.wire_z, true)
            } else if sample.value != 0 {
                (row.high_y, palette.wire_high, false)
            } else {
                (row.low_y, palette.wire_low, false)
            };
            if let Some(previous) = *prev
                && (previous.y - y).abs() > 0.01
            {
                self.out.push(DrawCommand::Line {
                    from: Vec2::new(x0, previous.y),
                    to: Vec2::new(x0, y),
                    color,
                    width: 1.6,
                });
            }
            self.out.push(DrawCommand::Line {
                from: Vec2::new(x0, y),
                to: Vec2::new(x1, y),
                color,
                width: 1.6,
            });
            if high_z && x1 - x0 > 24.0 {
                self.out.push(DrawCommand::Text {
                    text: "Z".to_string(),
                    position: Vec2::new((x0 + x1) * 0.5, row.mid_y + self.options.font_size * 0.35),
                    size: self.options.font_size,
                    color: palette.wire_z,
                    align: TextAlign::Center,
                });
            }
            *prev = Some(PrevState {
                y,
                high_z,
                is_bus: false,
            });
            return;
        }
        if sample.is_high_z() {
            if let Some(previous) = *prev {
                if previous.is_bus && !previous.high_z {
                    self.out.push(DrawCommand::Line {
                        from: Vec2::new(x0, row.high_y),
                        to: Vec2::new(x0, row.mid_y),
                        color: palette.wire_z,
                        width: 1.4,
                    });
                    self.out.push(DrawCommand::Line {
                        from: Vec2::new(x0, row.low_y),
                        to: Vec2::new(x0, row.mid_y),
                        color: palette.wire_z,
                        width: 1.4,
                    });
                } else if (previous.y - row.mid_y).abs() > 0.01 {
                    self.out.push(DrawCommand::Line {
                        from: Vec2::new(x0, previous.y),
                        to: Vec2::new(x0, row.mid_y),
                        color: palette.wire_z,
                        width: 1.4,
                    });
                }
            }
            self.out.push(DrawCommand::Line {
                from: Vec2::new(x0, row.mid_y),
                to: Vec2::new(x1, row.mid_y),
                color: palette.wire_z,
                width: 1.4,
            });
            if x1 - x0 > 24.0 {
                self.out.push(DrawCommand::Text {
                    text: "Z".to_string(),
                    position: Vec2::new((x0 + x1) * 0.5, row.mid_y + self.options.font_size * 0.35),
                    size: self.options.font_size,
                    color: palette.wire_z,
                    align: TextAlign::Center,
                });
            }
            *prev = Some(PrevState {
                y: row.mid_y,
                high_z: true,
                is_bus: true,
            });
            return;
        }
        let color = palette.bus;
        self.out.push(DrawCommand::Line {
            from: Vec2::new(x0, row.high_y),
            to: Vec2::new(x1, row.high_y),
            color,
            width: 1.4,
        });
        self.out.push(DrawCommand::Line {
            from: Vec2::new(x0, row.low_y),
            to: Vec2::new(x1, row.low_y),
            color,
            width: 1.4,
        });
        if let Some(previous) = *prev {
            if previous.high_z {
                self.out.push(DrawCommand::Line {
                    from: Vec2::new(x0, row.mid_y),
                    to: Vec2::new(x0, row.high_y),
                    color,
                    width: 1.4,
                });
                self.out.push(DrawCommand::Line {
                    from: Vec2::new(x0, row.mid_y),
                    to: Vec2::new(x0, row.low_y),
                    color,
                    width: 1.4,
                });
            } else if previous.is_bus {
                let half = 2.0f32.min((x1 - x0) * 0.5);
                let left = (x0 - half).max(self.view.plot.x);
                let right = (x0 + half).min(self.view.plot.right());
                self.out.push(DrawCommand::Line {
                    from: Vec2::new(left, row.high_y),
                    to: Vec2::new(right, row.low_y),
                    color,
                    width: 1.4,
                });
                self.out.push(DrawCommand::Line {
                    from: Vec2::new(left, row.low_y),
                    to: Vec2::new(right, row.high_y),
                    color,
                    width: 1.4,
                });
            }
        }
        if self.options.show_values && x1 - x0 > 20.0 {
            let text = sample.format(row.bits);
            let estimated = text.chars().count() as f32 * self.options.font_size * 0.6;
            if estimated < x1 - x0 - 4.0 {
                self.out.push(DrawCommand::Text {
                    text,
                    position: Vec2::new((x0 + x1) * 0.5, row.mid_y + self.options.font_size * 0.35),
                    size: self.options.font_size,
                    color: palette.label,
                    align: TextAlign::Center,
                });
            }
        }
        *prev = Some(PrevState {
            y: row.mid_y,
            high_z: false,
            is_bus: true,
        });
    }

    fn draw_cursors(&mut self) {
        let plot = self.view.plot;
        let palette = self.palette;
        let mut positions = [None, None];
        for (slot, cursor) in [self.view.cursor_a, self.view.cursor_b]
            .into_iter()
            .enumerate()
        {
            let Some(time) = cursor else {
                continue;
            };
            if time < self.view.start || time > self.view.end {
                continue;
            }
            let x = self.view.time_to_x(time).clamp(plot.x, plot.right());
            positions[slot] = Some(x);
            self.out.push(DrawCommand::Line {
                from: Vec2::new(x, plot.y),
                to: Vec2::new(x, plot.bottom()),
                color: palette.accent,
                width: if slot == 0 { 1.5 } else { 1.0 },
            });
            self.out.push(DrawCommand::Circle {
                center: Vec2::new(x, plot.y),
                radius: 3.0,
                fill: Some(palette.accent),
                stroke: None,
                width: 0.0,
            });
            self.out.push(DrawCommand::Text {
                text: if slot == 0 { "A" } else { "B" }.to_string(),
                position: Vec2::new(x + 4.0, plot.y + self.options.font_size + 2.0),
                size: self.options.font_size,
                color: palette.accent,
                align: TextAlign::Left,
            });
        }
        if let (Some(xa), Some(xb)) = (positions[0], positions[1]) {
            let delta = self.view.cursor_b.unwrap_or(0.0) - self.view.cursor_a.unwrap_or(0.0);
            let label = format!("Δt = {}", format_time(delta, self.options));
            self.out.push(DrawCommand::Text {
                text: label,
                position: Vec2::new((xa + xb) * 0.5, plot.y + self.options.font_size * 2.0 + 6.0),
                size: self.options.font_size,
                color: palette.accent,
                align: TextAlign::Center,
            });
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct PrevState {
    y: f32,
    high_z: bool,
    is_bus: bool,
}

#[cfg(test)]
mod tests {
    use super::*;
    use digital_core::recorder::{Recorder, SignalSpec};

    fn snapshot() -> RecorderSnapshot {
        let mut rec = Recorder::new(
            vec![
                SignalSpec::new("clk", 1),
                SignalSpec::new("bus", 4),
                SignalSpec::new("z", 1),
            ],
            0,
        );
        rec.record(
            0,
            &[Sample::new(0, 0), Sample::new(0, 0), Sample::new(0, 0)],
        );
        rec.record(
            10,
            &[Sample::new(1, 0), Sample::new(0xA, 0), Sample::new(0, 1)],
        );
        rec.record(
            20,
            &[Sample::new(0, 0), Sample::new(0xB, 0), Sample::new(0, 0)],
        );
        rec.record(
            30,
            &[Sample::new(1, 0), Sample::new(0xC, 0), Sample::new(0, 0)],
        );
        rec.snapshot()
    }

    #[test]
    fn ticks_and_layout() {
        let snap = snapshot();
        let plot = Rect::new(140.0, 40.0, 800.0, 300.0);
        let view = WaveformView::new(0.0, 100.0, plot);
        let options = WaveformOptions::default();
        let ticks = time_ticks(&view, &options, 80.0);
        let major: Vec<&TimeTick> = ticks.iter().filter(|t| t.major).collect();
        assert_eq!(major.len(), 11);
        assert_eq!(major[0].label, "0 ns");
        assert_eq!(major[1].label, "10 ns");
        assert_eq!(major[10].label, "100 ns");
        assert!((major[1].x - 220.0).abs() < 1e-3);
        assert!(ticks.iter().any(|t| !t.major));

        let palette = Palette::default();
        let rows = layout_rows(&snap, &view, &options, &palette);
        assert_eq!(rows.len(), 3);
        assert_eq!(rows[0].name, "clk");
        assert_eq!(rows[1].bits, 4);
        assert_eq!(rows[1].color, palette.bus);
        assert_eq!(rows[0].color, palette.wire_high);
        assert_eq!(row_at_y(&rows, rows[1].mid_y), Some(1));
        assert_eq!(row_at_y(&rows, 0.0), None);
    }

    #[test]
    fn zoom_pan_and_fit() {
        let plot = Rect::new(100.0, 20.0, 800.0, 200.0);
        let mut view = WaveformView::new(0.0, 100.0, plot);
        let anchor_x = 500.0;
        let anchor_time = view.x_to_time(anchor_x);
        view.zoom_at(anchor_x, 2.0);
        assert!((view.span() - 50.0).abs() < 1e-9);
        assert!((view.x_to_time(anchor_x) - anchor_time).abs() < 1e-9);
        view.pan_pixels(80.0);
        assert!((view.span() - 50.0).abs() < 1e-9);
        assert!(view.start < anchor_time - 25.0);
        view.fit(10.0, 20.0);
        assert_eq!(view.visible_range(), (10.0, 20.0));
        view.fit_with_padding(10.0, 20.0, 0.1);
        assert!((view.start - 9.0).abs() < 1e-9);
        assert!((view.end - 21.0).abs() < 1e-9);
    }

    #[test]
    fn cursor_measurement_and_events() {
        let snap = snapshot();
        let options = WaveformOptions::default();
        let m = measure_cursors(&snap, 10.0, 41.5, &options);
        assert!((m.delta - 31.5).abs() < 1e-9);
        assert_eq!(m.delta_text, "31.5 ns");
        assert_eq!(m.signals[0].text_a, "1");
        assert_eq!(m.signals[0].text_b, "1");
        assert_eq!(m.signals[1].text_a, "A");
        assert_eq!(m.signals[1].text_b, "C");
        assert_eq!(m.signals[1].delta, Some(2));
        assert_eq!(m.signals[2].text_a, "Z");
        assert_eq!(m.signals[2].delta, None);
        assert_eq!(m.signals[2].delta_text, "Z");

        let events = transition_events(&snap, None);
        assert_eq!(events.len(), 8);
        assert_eq!(events[0].time, 10);
        assert_eq!(events[0].signal, 0);
        assert_eq!(events[0].old_text, "0");
        assert_eq!(events[0].new_text, "1");
        let ranged = transition_events(&snap, Some((20, 30)));
        assert_eq!(ranged.len(), 3);
        assert!(ranged.iter().all(|e| e.time == 20));
    }

    #[test]
    fn signal_stats_square_wave() {
        let mut rec = Recorder::new(vec![SignalSpec::new("clk", 1)], 0);
        for (i, v) in [0u64, 1, 0, 1, 0].into_iter().enumerate() {
            rec.record(i as u64 * 10, &[Sample::new(v, 0)]);
        }
        let snap = rec.snapshot();
        let options = WaveformOptions::default();
        let stats = signal_stats(&snap, 0, Some((0.0, 50.0)), &options);
        assert_eq!(stats.edges, 4);
        assert_eq!(stats.rising_edges, 2);
        assert_eq!(stats.falling_edges, 2);
        assert_eq!(stats.period, Some(20.0));
        assert_eq!(stats.frequency, Some(0.05));
        assert!((stats.duty_cycle.unwrap() - 0.4).abs() < 1e-9);
        assert_eq!(stats.min_value, Some(0));
        assert_eq!(stats.max_value, Some(1));
    }

    #[test]
    fn draw_list_uses_palette_and_cursors() {
        let snap = snapshot();
        let palette = Palette::default();
        let plot = Rect::new(140.0, 40.0, 800.0, 300.0);
        let view = WaveformView::new(0.0, 100.0, plot).with_cursors(Some(10.0), Some(41.5));
        let options = WaveformOptions::default();
        let render = render_waveform(&snap, &view, &palette, &options);
        assert!(!render.draw_list.is_empty());
        assert!(render.measurement.is_some());
        assert!(!render.events.is_empty());
        assert!(render.draw_list.iter().any(|cmd| matches!(
            cmd,
            DrawCommand::Rect { fill: Some(c), .. } if *c == palette.canvas_bg
        )));
        assert!(render.draw_list.iter().any(|cmd| matches!(
            cmd,
            DrawCommand::Line { color, .. } if *color == palette.wire_high
        )));
        assert!(render.draw_list.iter().any(|cmd| matches!(
            cmd,
            DrawCommand::Line { color, .. } if *color == palette.wire_low
        )));
        assert!(render.draw_list.iter().any(|cmd| matches!(
            cmd,
            DrawCommand::Line { color, .. } if *color == palette.wire_z
        )));
        assert!(render.draw_list.iter().any(|cmd| matches!(
            cmd,
            DrawCommand::Line { color, .. } if *color == palette.bus
        )));
        assert!(render.draw_list.iter().any(|cmd| matches!(
            cmd,
            DrawCommand::Line { color, .. } if *color == palette.accent
        )));
        assert!(render.draw_list.iter().any(|cmd| matches!(
            cmd,
            DrawCommand::Text { text, .. } if text == "Δt = 31.5 ns"
        )));
    }
}
