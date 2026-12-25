//! Waveform view: timeline ruler, signal rows, step waveforms, bus segments,
//! dual cursors A/B and an event table.
//!
//! The view is stateless and accepts simple data props ([`WaveformProps`]).
//! Pure layout / event helpers ([`time_to_x`], [`step_points`],
//! [`collect_events`], …) are unit tested; rendering uses GPUI's `canvas`
//! with colours resolved exclusively from [`Theme`].

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use gpui::{
    App, Bounds, CursorStyle, Div, ElementId, FontWeight, InteractiveElement, IntoElement,
    MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, ParentElement, Pixels, Rgba,
    ScrollDelta, ScrollEvent, SharedString, StatefulInteractiveElement, Styled, Window, canvas,
    div, point, px, size,
};

use super::Handler;
use super::paint::{self, STROKE_BUS, STROKE_CURSOR, STROKE_HAIRLINE, STROKE_WAVE, TextAnchor};
use crate::i18n::{Language, t};
use crate::theme::Theme;
use crate::tokens::ThemeTokens;
use crate::widgets::{self, space, transparent, with_alpha};

/// Ratio of waveform row height to `layout.row` (2 × 28 = 56 px).
const WAVE_ROW_RATIO: f32 = 2.0;
/// Vertical position of the high level inside a row.
const WAVE_HIGH_RATIO: f32 = 0.3;
/// Vertical position of the low level inside a row.
const WAVE_LOW_RATIO: f32 = 0.7;
/// Vertical position of the bus baseline inside a row.
const BUS_LINE_RATIO: f32 = 0.68;
/// Vertical position of the bus value label inside a row.
const BUS_TEXT_RATIO: f32 = 0.38;
/// Minor grid lines are drawn at `major / MINOR_TICK_DIVISOR`.
const MINOR_TICK_DIVISOR: f64 = 2.0;
/// Target number of major ticks on the ruler.
const TARGET_MAJOR_TICKS: usize = 10;
/// Event table time column width as a fraction of `layout.signalList`.
const EVENT_TIME_COL_RATIO: f32 = 0.5;
/// Alpha of the band between cursors A and B.
const CURSOR_BAND_ALPHA: f32 = 0.08;
/// Wheel zoom sensitivity (exponential factor per pixel of scroll delta).
const WHEEL_ZOOM_RATE: f32 = 0.0018;
/// Pixel equivalent of one line of scroll delta.
const LINE_SCROLL_PIXELS: f32 = 40.0;
/// Distance in pixels within which a click grabs an existing cursor line.
const CURSOR_HIT_PX: f32 = 6.0;
/// Alpha of the viewport band drawn on the overview strip.
const OVERVIEW_BAND_ALPHA: f32 = 0.14;
/// Fraction of the visible span panned per wheel notch with Shift held.
const WHEEL_PAN_FRACTION: f64 = 0.1;

/// A single-bit logic level.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LogicLevel {
    Low,
    High,
    HighZ,
    Unknown,
}

impl LogicLevel {
    pub fn label(self) -> &'static str {
        match self {
            LogicLevel::Low => "0",
            LogicLevel::High => "1",
            LogicLevel::HighZ => "Z",
            LogicLevel::Unknown => "X",
        }
    }

    pub fn is_high(self) -> bool {
        matches!(self, LogicLevel::High)
    }

    pub fn is_low(self) -> bool {
        matches!(self, LogicLevel::Low)
    }
}

/// Value carried by a waveform signal at a point in time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WaveValue {
    Bit(LogicLevel),
    Bus(u64),
}

impl WaveValue {
    /// Display label: `0/1/Z/X` for bits, uppercase hex for buses.
    pub fn label(self) -> String {
        match self {
            WaveValue::Bit(level) => level.label().to_owned(),
            WaveValue::Bus(value) => format!("{value:X}"),
        }
    }

    pub fn is_bit(self) -> bool {
        matches!(self, WaveValue::Bit(_))
    }

    pub fn level(self) -> Option<LogicLevel> {
        match self {
            WaveValue::Bit(level) => Some(level),
            WaveValue::Bus(_) => None,
        }
    }
}

/// One transition of a signal.
#[derive(Clone, Debug, PartialEq)]
pub struct WaveTransition {
    pub time: f64,
    pub value: WaveValue,
}

impl WaveTransition {
    pub fn new(time: f64, value: WaveValue) -> Self {
        Self { time, value }
    }

    pub fn bit(time: f64, level: LogicLevel) -> Self {
        Self {
            time,
            value: WaveValue::Bit(level),
        }
    }

    pub fn bus(time: f64, value: u64) -> Self {
        Self {
            time,
            value: WaveValue::Bus(value),
        }
    }
}

/// Signal display kind.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SignalKind {
    Bit,
    Bus,
}

/// Theme colour role for a signal trace.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SignalColor {
    Ink,
    Ink2,
    WireHi,
    WireLo,
    WireZ,
    WireX,
    Bus,
    Accent,
}

impl SignalColor {
    pub fn resolve(self, tokens: &ThemeTokens) -> Rgba {
        match self {
            SignalColor::Ink => tokens.ink,
            SignalColor::Ink2 => tokens.ink2,
            SignalColor::WireHi => tokens.wire_hi,
            SignalColor::WireLo => tokens.wire_lo,
            SignalColor::WireZ => tokens.wire_z,
            SignalColor::WireX => tokens.wire_x,
            SignalColor::Bus => tokens.bus,
            SignalColor::Accent => tokens.accent,
        }
    }
}

/// A signal row in the waveform view.
#[derive(Clone, Debug, PartialEq)]
pub struct WaveSignal {
    pub name: String,
    pub kind: SignalKind,
    pub color: SignalColor,
    pub transitions: Vec<WaveTransition>,
}

impl WaveSignal {
    pub fn bit(name: impl Into<String>, transitions: Vec<WaveTransition>) -> Self {
        Self {
            name: name.into(),
            kind: SignalKind::Bit,
            color: SignalColor::WireHi,
            transitions,
        }
    }

    pub fn bus(name: impl Into<String>, transitions: Vec<WaveTransition>) -> Self {
        Self {
            name: name.into(),
            kind: SignalKind::Bus,
            color: SignalColor::Bus,
            transitions,
        }
    }

    pub fn with_color(mut self, color: SignalColor) -> Self {
        self.color = color;
        self
    }

    pub fn value_at(&self, time: f64) -> Option<WaveValue> {
        value_at(&self.transitions, time).copied()
    }
}

/// Event kind derived from two consecutive signal values.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WaveEventKind {
    Rising,
    Falling,
    Change,
    BusChange,
}

/// One row of the event table.
#[derive(Clone, Debug, PartialEq)]
pub struct WaveEvent {
    pub time: f64,
    pub signal: String,
    pub kind: WaveEventKind,
    pub from: String,
    pub to: String,
}

/// Which cursor is being moved.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CursorId {
    A,
    B,
}

/// Emitted when the user clicks / drags on the plot to place a cursor.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CursorMoved {
    pub cursor: CursorId,
    pub time: f64,
}

/// Emitted when an event row is clicked.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EventSelected {
    pub index: usize,
    pub time: f64,
}

/// Emitted when a signal row is clicked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SignalSelected {
    pub index: usize,
}

/// Emitted when the mouse wheel requests a zoom around a time anchor.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ZoomRequested {
    /// Time under the cursor when the wheel event happened.
    pub anchor_time: f64,
    /// Span multiplier (`< 1` zooms in, `> 1` zooms out).
    pub factor: f64,
}

/// Emitted when the user pans the time window (middle-button drag or
/// Shift+wheel).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PanRequested {
    /// Signed time shift to apply to the visible window.
    pub delta_time: f64,
}

/// Emitted when the overview strip is clicked or dragged.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OverviewScrub {
    /// Time under the pointer in the full data range.
    pub time: f64,
}

/// Text labels for the waveform view. `from_lang` fills the keys that exist
/// in the shared i18n table; callers override the rest with their own copy.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WaveformLabels {
    pub title: String,
    pub empty: String,
    pub events_title: String,
    pub event_rising: String,
    pub event_falling: String,
    pub event_change: String,
    pub event_bus_change: String,
    pub cursor_a: String,
    pub cursor_b: String,
    pub delta: String,
    pub fit: String,
    pub time_unit: String,
}

impl WaveformLabels {
    pub fn from_lang(lang: Language) -> Self {
        Self {
            title: t(lang, "toolbar.waveform").to_owned(),
            empty: t(lang, "palette.empty").to_owned(),
            events_title: String::new(),
            event_rising: String::new(),
            event_falling: String::new(),
            event_change: String::new(),
            event_bus_change: String::new(),
            cursor_a: "A".to_owned(),
            cursor_b: "B".to_owned(),
            delta: "\u{0394}t".to_owned(),
            fit: String::new(),
            time_unit: String::new(),
        }
    }
}

/// Data props accepted by [`render`] / [`render_with_handlers`].
#[derive(Clone, Debug)]
pub struct WaveformProps {
    pub id: String,
    pub signals: Vec<WaveSignal>,
    pub time_start: f64,
    pub time_end: f64,
    /// Full recorded data range shown by the overview strip.
    pub data_start: f64,
    pub data_end: f64,
    pub cursor_a: Option<f64>,
    pub cursor_b: Option<f64>,
    pub selected_signal: Option<usize>,
    pub labels: WaveformLabels,
    pub show_overview: bool,
    pub event_limit: usize,
}

impl Default for WaveformProps {
    fn default() -> Self {
        Self {
            id: "waveform".to_owned(),
            signals: Vec::new(),
            time_start: 0.0,
            time_end: 100.0,
            data_start: 0.0,
            data_end: 100.0,
            cursor_a: None,
            cursor_b: None,
            selected_signal: None,
            labels: WaveformLabels::default(),
            show_overview: true,
            event_limit: 8,
        }
    }
}

/// Optional callbacks for the waveform view.
#[derive(Clone, Default)]
pub struct WaveformHandlers {
    pub on_cursor: Option<Handler<CursorMoved>>,
    pub on_event: Option<Handler<EventSelected>>,
    pub on_signal: Option<Handler<SignalSelected>>,
    pub on_zoom: Option<Handler<ZoomRequested>>,
    pub on_pan: Option<Handler<PanRequested>>,
    pub on_overview: Option<Handler<OverviewScrub>>,
}

/// A contiguous bus value interval.
#[derive(Clone, Debug, PartialEq)]
pub struct BusSegment {
    pub start: f64,
    pub end: f64,
    pub value: WaveValue,
}

// ---------------------------------------------------------------------------
// Pure layout / data helpers
// ---------------------------------------------------------------------------

/// Maps a time value to an x offset inside a plot of `width` pixels.
pub fn time_to_x(time: f64, start: f64, end: f64, width: f32) -> f32 {
    if !time.is_finite() || !start.is_finite() || !end.is_finite() || end <= start || width <= 0.0 {
        return 0.0;
    }
    let fraction = (time - start) / (end - start);
    (fraction as f32) * width
}

/// Maps an x offset inside a plot of `width` pixels back to a time value,
/// clamped to `[start, end]`.
pub fn x_to_time(x: f32, start: f64, end: f64, width: f32) -> f64 {
    if !start.is_finite() || !end.is_finite() || end <= start || width <= 0.0 {
        return start;
    }
    let fraction = (x / width).clamp(0.0, 1.0) as f64;
    start + fraction * (end - start)
}

/// Chooses a "nice" tick step (1, 2 or 5 × 10ⁿ) for a time span.
pub fn nice_step(span: f64, target_ticks: usize) -> f64 {
    if !span.is_finite() || span <= 0.0 || target_ticks == 0 {
        return 1.0;
    }
    let raw = span / target_ticks as f64;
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

/// Returns all multiples of `step` inside `[start, end]`.
pub fn ticks(start: f64, end: f64, step: f64) -> Vec<f64> {
    if !start.is_finite() || !end.is_finite() || end <= start || step <= 0.0 || !step.is_finite() {
        return Vec::new();
    }
    let first = (start / step).ceil() as i64;
    let last = (end / step).floor() as i64;
    if last < first {
        return Vec::new();
    }
    let decimals = (-step.log10().floor()).max(0.0) as i32 + 1;
    let factor = 10f64.powi(decimals);
    let mut out = Vec::new();
    for index in first..=last {
        let value = (index as f64 * step * factor).round() / factor;
        if value >= start - 1e-9 && value <= end + 1e-9 {
            out.push(if value == 0.0 { 0.0 } else { value });
        }
    }
    out
}

/// Value of a signal at `time`: the latest transition at or before `time`.
pub fn value_at(transitions: &[WaveTransition], time: f64) -> Option<&WaveValue> {
    let mut best: Option<&WaveTransition> = None;
    for transition in transitions {
        if transition.time <= time && best.is_none_or(|current| transition.time >= current.time) {
            best = Some(transition);
        }
    }
    best.map(|transition| &transition.value)
}

/// Like [`value_at`], but falls back to the first transition before the
/// signal's first edge.
pub fn value_at_or_first(transitions: &[WaveTransition], time: f64) -> Option<WaveValue> {
    value_at(transitions, time)
        .copied()
        .or_else(|| transitions.first().map(|transition| transition.value))
}

/// Vertical position of a logic level between `y_hi` and `y_lo`.
pub fn level_y(level: LogicLevel, y_hi: f32, y_lo: f32) -> f32 {
    match level {
        LogicLevel::High => y_hi,
        LogicLevel::Low => y_lo,
        LogicLevel::HighZ | LogicLevel::Unknown => (y_hi + y_lo) * 0.5,
    }
}

/// Builds the step-waveform polyline for a bit signal in `[start, end]`.
pub fn step_points(
    transitions: &[WaveTransition],
    start: f64,
    end: f64,
    x_of: impl Fn(f64) -> f32,
    y_hi: f32,
    y_lo: f32,
) -> Vec<(f32, f32)> {
    if transitions.is_empty() || end <= start {
        return Vec::new();
    }
    let mut points = Vec::new();
    let initial = value_at_or_first(transitions, start).unwrap_or(WaveValue::Bit(LogicLevel::Low));
    let mut y = level_y(initial.level().unwrap_or(LogicLevel::Unknown), y_hi, y_lo);
    points.push((x_of(start), y));
    let mut events: Vec<&WaveTransition> = transitions
        .iter()
        .filter(|transition| transition.time > start && transition.time <= end)
        .collect();
    events.sort_by(|a, b| {
        a.time
            .partial_cmp(&b.time)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    for transition in events {
        let x = x_of(transition.time);
        points.push((x, y));
        let next_y = level_y(
            transition.value.level().unwrap_or(LogicLevel::Unknown),
            y_hi,
            y_lo,
        );
        points.push((x, next_y));
        y = next_y;
    }
    points.push((x_of(end), y));
    points
}

/// Splits a bus signal into contiguous value segments clipped to `[start, end]`.
pub fn bus_segments(transitions: &[WaveTransition], start: f64, end: f64) -> Vec<BusSegment> {
    if transitions.is_empty() || end <= start {
        return Vec::new();
    }
    let mut current = value_at_or_first(transitions, start).unwrap_or(WaveValue::Bus(0));
    let mut seg_start = start;
    let mut events: Vec<&WaveTransition> = transitions
        .iter()
        .filter(|transition| transition.time > start && transition.time <= end)
        .collect();
    events.sort_by(|a, b| {
        a.time
            .partial_cmp(&b.time)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    let mut segments = Vec::new();
    for transition in events {
        if transition.value != current {
            if transition.time > seg_start {
                segments.push(BusSegment {
                    start: seg_start,
                    end: transition.time,
                    value: current,
                });
            }
            seg_start = transition.time;
            current = transition.value;
        }
    }
    if end > seg_start {
        segments.push(BusSegment {
            start: seg_start,
            end,
            value: current,
        });
    }
    segments
}

/// Collects all value-change events of all signals inside `[start, end]`.
pub fn collect_events(signals: &[WaveSignal], start: f64, end: f64) -> Vec<WaveEvent> {
    let mut events = Vec::new();
    for signal in signals {
        let mut sorted: Vec<&WaveTransition> = signal.transitions.iter().collect();
        sorted.sort_by(|a, b| {
            a.time
                .partial_cmp(&b.time)
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        let mut previous: Option<&WaveTransition> = None;
        for transition in sorted {
            if let Some(prev) = previous
                && prev.value != transition.value
                && transition.time >= start
                && transition.time <= end
            {
                let kind = match (prev.value, transition.value) {
                    (WaveValue::Bit(LogicLevel::Low), WaveValue::Bit(LogicLevel::High)) => {
                        WaveEventKind::Rising
                    }
                    (WaveValue::Bit(LogicLevel::High), WaveValue::Bit(LogicLevel::Low)) => {
                        WaveEventKind::Falling
                    }
                    (WaveValue::Bus(_), WaveValue::Bus(_)) => WaveEventKind::BusChange,
                    _ => WaveEventKind::Change,
                };
                events.push(WaveEvent {
                    time: transition.time,
                    signal: signal.name.clone(),
                    kind,
                    from: prev.value.label(),
                    to: transition.value.label(),
                });
            }
            previous = Some(transition);
        }
    }
    events.sort_by(|a, b| {
        a.time
            .partial_cmp(&b.time)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| a.signal.cmp(&b.signal))
    });
    events
}

/// Returns the `limit` events closest to `cursor` (nearest first).
pub fn events_near(events: &[WaveEvent], cursor: f64, limit: usize) -> Vec<WaveEvent> {
    if limit == 0 {
        return Vec::new();
    }
    let mut sorted = events.to_vec();
    sorted.sort_by(|a, b| {
        let da = (a.time - cursor).abs();
        let db = (b.time - cursor).abs();
        da.partial_cmp(&db)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| {
                a.time
                    .partial_cmp(&b.time)
                    .unwrap_or(std::cmp::Ordering::Equal)
            })
            .then_with(|| a.signal.cmp(&b.signal))
    });
    sorted.truncate(limit);
    sorted
}

/// Formats a time value with up to two decimals, trimming trailing zeros.
pub fn format_time(time: f64, unit: &str) -> String {
    if !time.is_finite() {
        return String::new();
    }
    let mut text = format!("{time:.2}");
    while text.ends_with('0') {
        text.pop();
    }
    if text.ends_with('.') {
        text.pop();
    }
    if text == "-0" {
        text = "0".to_owned();
    }
    if unit.is_empty() {
        text
    } else {
        format!("{text} {unit}")
    }
}

/// Formats `|b - a|` with the given unit.
pub fn format_delta(a: f64, b: f64, unit: &str) -> String {
    format_time((b - a).abs(), unit)
}

/// Absolute distance between two optional cursors.
pub fn cursor_delta(a: Option<f64>, b: Option<f64>) -> Option<f64> {
    match (a, b) {
        (Some(a), Some(b)) => Some((b - a).abs()),
        _ => None,
    }
}

/// Clamps `time` to `[start, end]` and snaps it to the nearest `step`.
pub fn snap_time(time: f64, start: f64, end: f64, step: f64) -> f64 {
    if !time.is_finite() || !start.is_finite() || !end.is_finite() || end <= start {
        return start;
    }
    let clamped = time.clamp(start, end);
    if step <= 0.0 || !step.is_finite() {
        return clamped;
    }
    let snapped = (clamped / step).round() * step;
    snapped.clamp(start, end)
}

/// Zooms the visible window `[start, end]` around `anchor` by `factor`,
/// keeping the anchor at the same relative screen position and clamping the
/// result to `[data_start, data_end]` with a minimum span of `min_span`.
pub fn zoom_range_at(
    start: f64,
    end: f64,
    data_start: f64,
    data_end: f64,
    anchor: f64,
    factor: f64,
    min_span: f64,
) -> (f64, f64) {
    if !start.is_finite()
        || !end.is_finite()
        || !data_start.is_finite()
        || !data_end.is_finite()
        || data_end <= data_start
        || end <= start
    {
        return (start, end);
    }
    let data_span = data_end - data_start;
    let min_span = min_span.max(f64::EPSILON).min(data_span);
    let current_span = (end - start).max(min_span);
    let factor = if factor.is_finite() && factor > 0.0 {
        factor
    } else {
        1.0
    };
    let new_span = (current_span * factor).clamp(min_span, data_span);
    let anchor = if anchor.is_finite() {
        anchor.clamp(start, end)
    } else {
        (start + end) * 0.5
    };
    let fraction = ((anchor - start) / (end - start)).clamp(0.0, 1.0);
    let mut new_start = anchor - fraction * new_span;
    let mut new_end = new_start + new_span;
    if new_start < data_start {
        new_end += data_start - new_start;
        new_start = data_start;
    }
    if new_end > data_end {
        new_start -= new_end - data_end;
        new_end = data_end;
    }
    new_start = new_start.max(data_start);
    new_end = new_end.min(data_end);
    (new_start, new_end)
}

/// Shifts the visible window by `delta` time units, clamping it inside
/// `[data_start, data_end]` while preserving its span.
pub fn pan_range(start: f64, end: f64, data_start: f64, data_end: f64, delta: f64) -> (f64, f64) {
    if !delta.is_finite()
        || !start.is_finite()
        || !end.is_finite()
        || !data_start.is_finite()
        || !data_end.is_finite()
        || data_end <= data_start
    {
        return (start, end);
    }
    let span = (end - start).clamp(0.0, data_end - data_start);
    let mut new_start = start + delta;
    let mut new_end = new_start + span;
    if new_start < data_start {
        new_end += data_start - new_start;
        new_start = data_start;
    }
    if new_end > data_end {
        new_start -= new_end - data_end;
        new_end = data_end;
    }
    (new_start.max(data_start), new_end.min(data_end))
}

/// Centers the visible window (preserving its span) on `center`, clamping it
/// inside `[data_start, data_end]`.
pub fn center_range(
    start: f64,
    end: f64,
    data_start: f64,
    data_end: f64,
    center: f64,
) -> (f64, f64) {
    if !center.is_finite()
        || !start.is_finite()
        || !end.is_finite()
        || !data_start.is_finite()
        || !data_end.is_finite()
        || data_end <= data_start
    {
        return (start, end);
    }
    let span = (end - start).clamp(0.0, data_end - data_start);
    let max_start = (data_end - span).max(data_start);
    let new_start = (center - span * 0.5).clamp(data_start, max_start);
    (new_start, new_start + span)
}

/// Theme colour for a value badge / trace.
pub fn value_color(tokens: &ThemeTokens, value: WaveValue) -> Rgba {
    match value {
        WaveValue::Bit(LogicLevel::Low) => tokens.wire_lo,
        WaveValue::Bit(LogicLevel::High) => tokens.wire_hi,
        WaveValue::Bit(LogicLevel::HighZ) => tokens.wire_z,
        WaveValue::Bit(LogicLevel::Unknown) => tokens.wire_x,
        WaveValue::Bus(_) => tokens.bus,
    }
}

/// Height of one signal row.
pub fn row_height(theme: &Theme) -> f32 {
    theme.layout.row * WAVE_ROW_RATIO
}

/// Height of the time ruler.
pub fn ruler_height(theme: &Theme) -> f32 {
    theme.layout.row
}

/// Height of the overview strip.
pub fn overview_height(theme: &Theme) -> f32 {
    theme.layout.row * WAVE_ROW_RATIO
}

/// Width of the signal label column.
pub fn label_width(theme: &Theme) -> f32 {
    theme.layout.signal_list
}

/// Total plot height for `rows` signals.
pub fn plot_height(theme: &Theme, rows: usize) -> f32 {
    ruler_height(theme) + rows as f32 * row_height(theme)
}

// ---------------------------------------------------------------------------
// Rendering
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, Default)]
struct PlotMetrics {
    origin_x: f32,
    width: f32,
}

#[derive(Clone)]
struct WavePaintData {
    theme: Theme,
    signals: Vec<WaveSignal>,
    time_start: f64,
    time_end: f64,
    data_start: f64,
    data_end: f64,
    cursor_a: Option<f64>,
    cursor_b: Option<f64>,
    selected_signal: Option<usize>,
    labels: WaveformLabels,
}

impl WavePaintData {
    fn from_props(theme: &Theme, props: &WaveformProps) -> Self {
        Self {
            theme: theme.clone(),
            signals: props.signals.clone(),
            time_start: props.time_start,
            time_end: props.time_end,
            data_start: props.data_start,
            data_end: props.data_end,
            cursor_a: props.cursor_a,
            cursor_b: props.cursor_b,
            selected_signal: props.selected_signal,
            labels: props.labels.clone(),
        }
    }
}

/// Renders the waveform view without callbacks.
pub fn render(theme: &Theme, props: &WaveformProps) -> Div {
    render_with_handlers(theme, props, WaveformHandlers::default())
}

/// Renders the waveform view with optional cursor / event / signal callbacks.
pub fn render_with_handlers(
    theme: &Theme,
    props: &WaveformProps,
    handlers: WaveformHandlers,
) -> Div {
    let tokens = &theme.tokens;
    let mut root = div()
        .flex()
        .flex_col()
        .size_full()
        .bg(tokens.bg)
        .text_color(tokens.ink)
        .child(render_header(theme, props));
    if props.signals.is_empty() {
        return root.child(div().flex_1().flex().items_center().justify_center().child(
            widgets::empty_state(theme, props.labels.empty.clone(), None),
        ));
    }
    root = root.child(render_body(theme, props, &handlers));
    if props.show_overview {
        root = root.child(render_overview(theme, props, handlers.on_overview.clone()));
    }
    root.child(render_events(theme, props, handlers.on_event.clone()))
}

fn render_header(theme: &Theme, props: &WaveformProps) -> Div {
    let tokens = &theme.tokens;
    let labels = &props.labels;
    let range = format!(
        "{} \u{2013} {}",
        format_time(props.time_start, &labels.time_unit),
        format_time(props.time_end, &labels.time_unit)
    );
    let mut right = div().flex().flex_row().items_center().gap(px(space::S2));
    if let Some(a) = props.cursor_a {
        right = right.child(cursor_chip(
            theme,
            &labels.cursor_a,
            &format_time(a, &labels.time_unit),
            tokens.accent,
        ));
    }
    if let Some(b) = props.cursor_b {
        right = right.child(cursor_chip(
            theme,
            &labels.cursor_b,
            &format_time(b, &labels.time_unit),
            tokens.info,
        ));
    }
    if cursor_delta(props.cursor_a, props.cursor_b).is_some() {
        right = right.child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(space::S1))
                .px(px(space::S2))
                .h(px(theme.layout.control - space::S1))
                .rounded(px(theme.radii.xs))
                .bg(tokens.raised)
                .border_1()
                .border_color(tokens.line)
                .font_family(theme.fonts.mono.clone())
                .text_size(px(theme.sizes.xs))
                .text_color(tokens.ink2)
                .child(labels.delta.clone())
                .child(div().text_color(tokens.ink).child(format_delta(
                    props.cursor_a.unwrap_or_default(),
                    props.cursor_b.unwrap_or_default(),
                    &labels.time_unit,
                ))),
        );
    }
    div()
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .gap(px(space::S3))
        .h(px(theme.layout.toolbar))
        .px(px(space::S3))
        .bg(tokens.surface)
        .border_b_1()
        .border_color(tokens.line)
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(space::S2))
                .min_w(px(0.))
                .child(
                    div()
                        .text_size(px(theme.sizes.sm))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(tokens.ink)
                        .whitespace_nowrap()
                        .child(labels.title.clone()),
                )
                .child(
                    div()
                        .font_family(theme.fonts.mono.clone())
                        .text_size(px(theme.sizes.xs))
                        .text_color(tokens.ink3)
                        .whitespace_nowrap()
                        .child(range),
                ),
        )
        .child(right)
}

fn cursor_chip(theme: &Theme, label: &str, time: &str, color: Rgba) -> Div {
    let tokens = &theme.tokens;
    div()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(space::S1))
        .px(px(space::S2))
        .h(px(theme.layout.control - space::S1))
        .rounded(px(theme.radii.xs))
        .bg(tokens.raised)
        .border_1()
        .border_color(tokens.line)
        .font_family(theme.fonts.mono.clone())
        .text_size(px(theme.sizes.xs))
        .child(
            div()
                .size(px(space::S1 + space::S0))
                .rounded(px(space::S1))
                .bg(color),
        )
        .child(div().text_color(tokens.ink2).child(label.to_owned()))
        .child(div().text_color(tokens.ink).child(time.to_owned()))
}

fn render_body(
    theme: &Theme,
    props: &WaveformProps,
    handlers: &WaveformHandlers,
) -> impl IntoElement {
    let tokens = &theme.tokens;
    let row_h = row_height(theme);
    let ruler_h = ruler_height(theme);
    let total_h = plot_height(theme, props.signals.len());
    let label_w = label_width(theme);

    let mut labels_col = div()
        .flex()
        .flex_col()
        .flex_shrink_0()
        .w(px(label_w))
        .h(px(total_h))
        .bg(tokens.surface)
        .border_r_1()
        .border_color(tokens.line)
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .h(px(ruler_h))
                .px(px(space::S3))
                .border_b_1()
                .border_color(tokens.line)
                .child(
                    div()
                        .text_size(px(theme.sizes.xs))
                        .text_color(tokens.ink3)
                        .child(props.labels.title.clone()),
                )
                .child(
                    div()
                        .font_family(theme.fonts.mono.clone())
                        .text_size(px(theme.sizes.xs))
                        .text_color(tokens.ink3)
                        .child(props.signals.len().to_string()),
                ),
        );

    let cursor_time = props.cursor_a.or(props.cursor_b);
    for (index, signal) in props.signals.iter().enumerate() {
        let selected = props.selected_signal == Some(index);
        let clear = transparent(tokens.surface);
        let mut row = div()
            .id(ElementId::named_usize(
                SharedString::from(format!("{}-signal", props.id)),
                index,
            ))
            .flex()
            .flex_row()
            .items_center()
            .gap(px(space::S2))
            .h(px(row_h))
            .px(px(space::S3))
            .bg(if selected { tokens.accent_soft } else { clear })
            .border_l_2()
            .border_color(if selected { tokens.accent } else { clear })
            .cursor_pointer()
            .hover(|style| style.bg(tokens.hover))
            .child(
                div()
                    .flex_shrink_0()
                    .w(px(space::S1))
                    .h(px(space::S3))
                    .rounded(px(space::S0))
                    .bg(signal.color.resolve(tokens)),
            )
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.))
                    .font_family(theme.fonts.mono.clone())
                    .text_size(px(theme.sizes.xs))
                    .text_color(if selected { tokens.accent } else { tokens.ink })
                    .truncate()
                    .child(signal.name.clone()),
            );
        if let Some(value) = cursor_time.and_then(|time| signal.value_at(time)) {
            row = row.child(value_badge(theme, value));
        }
        if let Some(callback) = &handlers.on_signal {
            let callback = callback.clone();
            row = row.on_click(move |_, window, cx| {
                callback(&SignalSelected { index }, window, cx);
            });
        }
        labels_col = labels_col.child(div().border_b_1().border_color(tokens.line).child(row));
    }

    let metrics = Rc::new(RefCell::new(PlotMetrics::default()));
    let metrics_pre = metrics.clone();
    let paint_data = WavePaintData::from_props(theme, props);
    let prepaint = move |bounds: Bounds<Pixels>, _window: &mut Window, _cx: &mut App| {
        *metrics_pre.borrow_mut() = PlotMetrics {
            origin_x: bounds.origin.x.as_f32(),
            width: bounds.size.width.as_f32(),
        };
        paint_data
    };
    let paint =
        move |bounds: Bounds<Pixels>, data: WavePaintData, window: &mut Window, cx: &mut App| {
            paint_waveform(bounds, &data, window, cx);
        };

    let mut plot = div()
        .relative()
        .flex_1()
        .min_w(px(0.))
        .h(px(total_h))
        .cursor(CursorStyle::ResizeLeftRight)
        .child(
            canvas(prepaint, paint)
                .absolute()
                .top_0()
                .left_0()
                .size_full(),
        );

    let start = props.time_start;
    let end = props.time_end;
    let span = (end - start).max(f64::EPSILON);
    let active_cursor: Rc<Cell<Option<CursorId>>> = Rc::new(Cell::new(None));
    let pan_active: Rc<Cell<bool>> = Rc::new(Cell::new(false));
    let pan_last_x: Rc<Cell<f32>> = Rc::new(Cell::new(0.0));

    if let Some(callback) = &handlers.on_cursor {
        let callback_down = callback.clone();
        let callback_move = callback.clone();
        let metrics_down = metrics.clone();
        let metrics_move = metrics.clone();
        let active_down = active_cursor.clone();
        let active_move = active_cursor.clone();
        let cursor_a = props.cursor_a;
        let cursor_b = props.cursor_b;
        let active_up = active_cursor.clone();
        let active_out = active_cursor.clone();
        plot = plot
            .on_mouse_down(
                MouseButton::Left,
                move |event: &MouseDownEvent, window, cx| {
                    let m = *metrics_down.borrow();
                    if m.width <= 0.0 {
                        return;
                    }
                    let x = event.position.x.as_f32() - m.origin_x;
                    let time = x_to_time(x, start, end, m.width);
                    let near = |cursor_time: Option<f64>| {
                        cursor_time.is_some_and(|t| {
                            (time_to_x(t, start, end, m.width) - x).abs() <= CURSOR_HIT_PX
                        })
                    };
                    let cursor = if near(cursor_a) {
                        CursorId::A
                    } else if near(cursor_b) || event.modifiers.shift {
                        CursorId::B
                    } else {
                        CursorId::A
                    };
                    active_down.set(Some(cursor));
                    callback_down(&CursorMoved { cursor, time }, window, cx);
                },
            )
            .on_mouse_move(move |event: &MouseMoveEvent, window, cx| {
                if !event.dragging() {
                    return;
                }
                let m = *metrics_move.borrow();
                if m.width <= 0.0 {
                    return;
                }
                let x = event.position.x.as_f32() - m.origin_x;
                let time = x_to_time(x, start, end, m.width);
                let cursor = active_move.get().unwrap_or(if event.modifiers.shift {
                    CursorId::B
                } else {
                    CursorId::A
                });
                callback_move(&CursorMoved { cursor, time }, window, cx);
            })
            .on_mouse_up(MouseButton::Left, move |_: &MouseUpEvent, _window, _cx| {
                active_up.set(None);
            })
            .on_mouse_up_out(MouseButton::Left, move |_: &MouseUpEvent, _window, _cx| {
                active_out.set(None);
            });
    }

    if let Some(callback) = handlers.on_pan.clone() {
        let metrics_down = metrics.clone();
        let metrics_move = metrics.clone();
        let pan_active_down = pan_active.clone();
        let pan_active_move = pan_active.clone();
        let pan_last_down = pan_last_x.clone();
        let pan_last_move = pan_last_x.clone();
        let pan_active_up = pan_active.clone();
        let pan_active_out = pan_active.clone();
        plot = plot
            .on_mouse_down(
                MouseButton::Middle,
                move |event: &MouseDownEvent, _window, _cx| {
                    let m = *metrics_down.borrow();
                    pan_active_down.set(true);
                    pan_last_down.set(event.position.x.as_f32() - m.origin_x);
                },
            )
            .on_mouse_move(move |event: &MouseMoveEvent, window, cx| {
                if !pan_active_move.get() {
                    return;
                }
                let m = *metrics_move.borrow();
                if m.width <= 0.0 {
                    return;
                }
                let x = event.position.x.as_f32() - m.origin_x;
                let dx = x - pan_last_move.get();
                pan_last_move.set(x);
                let delta_time = -(dx as f64 / m.width as f64) * span;
                callback(&PanRequested { delta_time }, window, cx);
            })
            .on_mouse_up(
                MouseButton::Middle,
                move |_: &MouseUpEvent, _window, _cx| {
                    pan_active_up.set(false);
                },
            )
            .on_mouse_up_out(
                MouseButton::Middle,
                move |_: &MouseUpEvent, _window, _cx| {
                    pan_active_out.set(false);
                },
            );
    }

    if handlers.on_zoom.is_some() || handlers.on_pan.is_some() {
        let on_zoom = handlers.on_zoom.clone();
        let on_pan = handlers.on_pan.clone();
        let metrics_scroll = metrics.clone();
        plot = plot.on_scroll(move |event: &ScrollEvent, window, cx| {
            let m = *metrics_scroll.borrow();
            if m.width <= 0.0 {
                return;
            }
            let (dx, dy) = match event.delta {
                ScrollDelta::Pixels(p) => (p.x.as_f32(), p.y.as_f32()),
                ScrollDelta::Lines(p) => (p.x * LINE_SCROLL_PIXELS, p.y * LINE_SCROLL_PIXELS),
            };
            if event.modifiers.shift {
                if let Some(callback) = &on_pan {
                    let delta = if dy.abs() > f32::EPSILON { dy } else { dx };
                    let delta_time =
                        -(delta as f64 / LINE_SCROLL_PIXELS as f64) * span * WHEEL_PAN_FRACTION;
                    callback(&PanRequested { delta_time }, window, cx);
                }
                return;
            }
            let delta = if dy.abs() > f32::EPSILON { dy } else { dx };
            if delta.abs() <= f32::EPSILON {
                return;
            }
            if let Some(callback) = &on_zoom {
                let x = event.position.x.as_f32() - m.origin_x;
                let anchor_time = x_to_time(x, start, end, m.width);
                let factor = (-delta as f64 * WHEEL_ZOOM_RATE as f64).exp();
                callback(
                    &ZoomRequested {
                        anchor_time,
                        factor,
                    },
                    window,
                    cx,
                );
            }
        });
    }

    div()
        .id(ElementId::Name(SharedString::from(format!(
            "{}-scroll",
            props.id
        ))))
        .flex_1()
        .min_h(px(0.))
        .overflow_y_scroll()
        .child(
            div()
                .flex()
                .flex_row()
                .h(px(total_h))
                .child(labels_col)
                .child(plot),
        )
}

fn value_badge(theme: &Theme, value: WaveValue) -> Div {
    let tokens = &theme.tokens;
    div()
        .flex_shrink_0()
        .px(px(space::S1))
        .rounded(px(theme.radii.xs))
        .bg(tokens.raised)
        .border_1()
        .border_color(tokens.line)
        .font_family(theme.fonts.mono.clone())
        .text_size(px(theme.sizes.xs))
        .text_color(value_color(tokens, value))
        .child(value.label())
}

fn paint_waveform(bounds: Bounds<Pixels>, data: &WavePaintData, window: &mut Window, cx: &mut App) {
    let theme = &data.theme;
    let tokens = &theme.tokens;
    let origin = bounds.origin;
    let width = bounds.size.width.as_f32();
    let height = bounds.size.height.as_f32();
    if width <= 0.0 || height <= 0.0 {
        return;
    }
    paint::rect(window, bounds, Some(tokens.bg), None, 0.0);

    let row_h = row_height(theme);
    let ruler_h = ruler_height(theme);
    let start = data.time_start;
    let end = data.time_end;
    let span = end - start;
    let major_step = nice_step(span, TARGET_MAJOR_TICKS);
    let minor_step = major_step / MINOR_TICK_DIVISOR;

    // Vertical grid lines.
    for tick in ticks(start, end, minor_step) {
        let x = origin.x.as_f32() + time_to_x(tick, start, end, width);
        let is_major = (tick / major_step).fract().abs() < 1e-6;
        let color = if is_major {
            tokens.line
        } else {
            with_alpha(tokens.line, 0.5)
        };
        paint::line(
            window,
            point(px(x), px(origin.y.as_f32() + ruler_h)),
            point(px(x), px(origin.y.as_f32() + height)),
            color,
            STROKE_HAIRLINE,
        );
    }

    // Horizontal row separators.
    for index in 0..=data.signals.len() {
        let y = origin.y.as_f32() + ruler_h + index as f32 * row_h;
        if y > origin.y.as_f32() + height + 0.5 {
            break;
        }
        let color = if index == 0 {
            tokens.line_strong
        } else {
            tokens.line
        };
        paint::line(
            window,
            point(px(origin.x.as_f32()), px(y)),
            point(px(origin.x.as_f32() + width), px(y)),
            color,
            STROKE_HAIRLINE,
        );
    }

    // Ruler ticks and labels.
    for tick in ticks(start, end, minor_step) {
        let x = time_to_x(tick, start, end, width);
        let is_major = (tick / major_step).fract().abs() < 1e-6;
        let tick_len = if is_major { space::S2 } else { space::S1 };
        paint::line(
            window,
            point(
                px(origin.x.as_f32() + x),
                px(origin.y.as_f32() + ruler_h - tick_len),
            ),
            point(px(origin.x.as_f32() + x), px(origin.y.as_f32() + ruler_h)),
            tokens.line_strong,
            STROKE_HAIRLINE,
        );
        if is_major {
            let label = format_time(tick, "");
            let (anchor, dx) = if tick <= start + 1e-9 {
                (TextAnchor::Start, space::S1)
            } else if tick >= end - 1e-9 {
                (TextAnchor::End, -space::S1)
            } else {
                (TextAnchor::Middle, 0.0)
            };
            paint::text(
                window,
                cx,
                &label,
                origin.x.as_f32() + x + dx,
                origin.y.as_f32() + ruler_h * 0.45,
                theme.sizes.xs,
                tokens.ink3,
                &theme.fonts.mono,
                FontWeight::MEDIUM,
                anchor,
            );
        }
    }

    // Traces.
    for (index, signal) in data.signals.iter().enumerate() {
        let y0 = origin.y.as_f32() + ruler_h + index as f32 * row_h;
        if data.selected_signal == Some(index) {
            paint::rect(
                window,
                Bounds::new(
                    point(px(origin.x.as_f32()), px(y0)),
                    size(px(width), px(row_h)),
                ),
                Some(tokens.accent_soft),
                None,
                0.0,
            );
        }
        let color = signal.color.resolve(tokens);
        match signal.kind {
            SignalKind::Bus => {
                let y_line = y0 + row_h * BUS_LINE_RATIO;
                let y_text = y0 + row_h * BUS_TEXT_RATIO;
                for segment in bus_segments(&signal.transitions, start, end) {
                    let x0 = origin.x.as_f32() + time_to_x(segment.start, start, end, width);
                    let x1 = origin.x.as_f32() + time_to_x(segment.end, start, end, width);
                    let pad = if segment.start > start + 1e-9 {
                        space::S1
                    } else {
                        0.0
                    };
                    let right_pad = if segment.end < end - 1e-9 {
                        space::S1
                    } else {
                        0.0
                    };
                    paint::line(
                        window,
                        point(px(x0 + pad), px(y_line)),
                        point(px((x1 - right_pad).max(x0 + pad)), px(y_line)),
                        color,
                        STROKE_BUS,
                    );
                    if segment.start > start + 1e-9 {
                        paint::line(
                            window,
                            point(px(x0 - space::S1), px(y_line + space::S1)),
                            point(px(x0 + space::S1), px(y_line - space::S1)),
                            color,
                            STROKE_WAVE,
                        );
                    }
                    let label = segment.value.label();
                    paint::text(
                        window,
                        cx,
                        &label,
                        (x0 + x1) * 0.5,
                        y_text,
                        theme.sizes.xs,
                        tokens.ink,
                        &theme.fonts.mono,
                        FontWeight::MEDIUM,
                        TextAnchor::Middle,
                    );
                }
            }
            SignalKind::Bit => {
                let y_hi = y0 + row_h * WAVE_HIGH_RATIO;
                let y_lo = y0 + row_h * WAVE_LOW_RATIO;
                let points = step_points(
                    &signal.transitions,
                    start,
                    end,
                    |time| origin.x.as_f32() + time_to_x(time, start, end, width),
                    y_hi,
                    y_lo,
                );
                let pixels: Vec<gpui::Point<Pixels>> = points
                    .into_iter()
                    .map(|(x, y)| point(px(x), px(y)))
                    .collect();
                paint::polyline(window, &pixels, color, STROKE_WAVE);
            }
        }
    }

    // Cursor band between A and B.
    if let (Some(a), Some(b)) = (data.cursor_a, data.cursor_b) {
        let xa = origin.x.as_f32() + time_to_x(a, start, end, width);
        let xb = origin.x.as_f32() + time_to_x(b, start, end, width);
        let left = xa.min(xb);
        let right = xa.max(xb);
        paint::rect(
            window,
            Bounds::new(
                point(px(left), px(origin.y.as_f32() + ruler_h)),
                size(px((right - left).max(0.0)), px(height - ruler_h)),
            ),
            Some(with_alpha(tokens.accent, CURSOR_BAND_ALPHA)),
            None,
            0.0,
        );
    }

    // Cursors.
    let both = data.cursor_a.is_some() && data.cursor_b.is_some();
    if let Some(a) = data.cursor_a {
        paint_cursor(
            window,
            cx,
            theme,
            origin,
            width,
            ruler_h,
            height,
            a,
            start,
            end,
            tokens.accent,
            if both { &data.labels.cursor_a } else { "" },
            &data.labels.time_unit,
        );
    }
    if let Some(b) = data.cursor_b {
        paint_cursor(
            window,
            cx,
            theme,
            origin,
            width,
            ruler_h,
            height,
            b,
            start,
            end,
            tokens.info,
            if both { &data.labels.cursor_b } else { "" },
            &data.labels.time_unit,
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn paint_cursor(
    window: &mut Window,
    cx: &mut App,
    theme: &Theme,
    origin: gpui::Point<Pixels>,
    width: f32,
    ruler_h: f32,
    height: f32,
    time: f64,
    start: f64,
    end: f64,
    color: Rgba,
    prefix: &str,
    unit: &str,
) {
    let tokens = &theme.tokens;
    let x = origin.x.as_f32() + time_to_x(time, start, end, width);
    paint::line(
        window,
        point(px(x), px(origin.y.as_f32() + ruler_h)),
        point(px(x), px(origin.y.as_f32() + height)),
        color,
        STROKE_CURSOR,
    );
    let time_text = format_time(time, unit);
    let tag_text = if prefix.is_empty() {
        time_text
    } else {
        format!("{prefix} {time_text}")
    };
    let tag_w = paint::measure_text(
        window,
        &tag_text,
        theme.sizes.xs,
        tokens.accent_ink,
        &theme.fonts.mono,
        FontWeight::SEMIBOLD,
    ) + 2.0 * space::S2;
    let tag_h = theme.sizes.xs + 2.0 * space::S1;
    let tag_y = origin.y.as_f32() + space::S1;
    let tag_x = (x - tag_w * 0.5).clamp(
        origin.x.as_f32(),
        (origin.x.as_f32() + width - tag_w).max(origin.x.as_f32()),
    );
    paint::rect(
        window,
        Bounds::new(point(px(tag_x), px(tag_y)), size(px(tag_w), px(tag_h))),
        Some(color),
        None,
        theme.radii.xs,
    );
    paint::text(
        window,
        cx,
        &tag_text,
        tag_x + tag_w * 0.5,
        tag_y + tag_h * 0.5,
        theme.sizes.xs,
        tokens.accent_ink,
        &theme.fonts.mono,
        FontWeight::SEMIBOLD,
        TextAnchor::Middle,
    );
    paint::triangle(
        window,
        point(px(x - space::S1), px(tag_y + tag_h)),
        point(px(x + space::S1), px(tag_y + tag_h)),
        point(px(x), px(tag_y + tag_h + space::S1)),
        color,
    );
}

#[derive(Clone, Copy, Debug, Default)]
struct OverviewMetrics {
    origin_x: f32,
    width: f32,
}

fn overview_time_at(
    x: f32,
    metrics: &OverviewMetrics,
    data_start: f64,
    data_end: f64,
) -> Option<f64> {
    if metrics.width <= 0.0 {
        return None;
    }
    let pad_x = space::S3;
    let plot_w = (metrics.width - 2.0 * pad_x).max(1.0);
    Some(x_to_time(x - pad_x, data_start, data_end, plot_w))
}

fn render_overview(
    theme: &Theme,
    props: &WaveformProps,
    on_overview: Option<Handler<OverviewScrub>>,
) -> Div {
    let tokens = &theme.tokens;
    let height = overview_height(theme);
    let data = WavePaintData::from_props(theme, props);
    let metrics = Rc::new(RefCell::new(OverviewMetrics::default()));
    let metrics_pre = metrics.clone();
    let prepaint = move |bounds: Bounds<Pixels>, _window: &mut Window, _cx: &mut App| {
        *metrics_pre.borrow_mut() = OverviewMetrics {
            origin_x: bounds.origin.x.as_f32(),
            width: bounds.size.width.as_f32(),
        };
        data
    };
    let paint =
        move |bounds: Bounds<Pixels>, data: WavePaintData, window: &mut Window, cx: &mut App| {
            paint_overview(bounds, &data, window, cx);
        };
    let mut overview = div()
        .relative()
        .h(px(height))
        .flex_shrink_0()
        .border_t_1()
        .border_color(tokens.line)
        .bg(tokens.surface)
        .child(
            canvas(prepaint, paint)
                .absolute()
                .top_0()
                .left_0()
                .size_full(),
        );
    if let Some(callback) = on_overview {
        let data_start = props.data_start;
        let data_end = props.data_end;
        let metrics_down = metrics.clone();
        let metrics_move = metrics.clone();
        let callback_down = callback.clone();
        overview = overview
            .cursor(CursorStyle::PointingHand)
            .on_mouse_down(
                MouseButton::Left,
                move |event: &MouseDownEvent, window, cx| {
                    let m = *metrics_down.borrow();
                    let x = event.position.x.as_f32() - m.origin_x;
                    if let Some(time) = overview_time_at(x, &m, data_start, data_end) {
                        callback_down(&OverviewScrub { time }, window, cx);
                    }
                },
            )
            .on_mouse_move(move |event: &MouseMoveEvent, window, cx| {
                if !event.dragging() {
                    return;
                }
                let m = *metrics_move.borrow();
                let x = event.position.x.as_f32() - m.origin_x;
                if let Some(time) = overview_time_at(x, &m, data_start, data_end) {
                    callback(&OverviewScrub { time }, window, cx);
                }
            });
    }
    overview
}

fn paint_overview(bounds: Bounds<Pixels>, data: &WavePaintData, window: &mut Window, cx: &mut App) {
    let theme = &data.theme;
    let tokens = &theme.tokens;
    let origin = bounds.origin;
    let width = bounds.size.width.as_f32();
    let height = bounds.size.height.as_f32();
    if width <= 0.0 || height <= 0.0 || data.signals.is_empty() {
        return;
    }
    paint::rect(window, bounds, Some(tokens.surface), None, 0.0);
    let pad_x = space::S3;
    let pad_y = space::S2;
    let plot_w = (width - 2.0 * pad_x).max(1.0);
    let plot_h = (height - 2.0 * pad_y).max(1.0);
    let start = data.data_start;
    let end = data.data_end;
    let view_start = data.time_start.clamp(start, end);
    let view_end = data.time_end.clamp(start, end);
    let view_x0 = origin.x.as_f32() + pad_x + time_to_x(view_start, start, end, plot_w);
    let view_x1 = origin.x.as_f32() + pad_x + time_to_x(view_end, start, end, plot_w);
    paint::rect(
        window,
        Bounds::new(
            point(px(view_x0), px(origin.y.as_f32() + pad_y)),
            size(px((view_x1 - view_x0).max(1.0)), px(plot_h)),
        ),
        Some(with_alpha(tokens.accent, OVERVIEW_BAND_ALPHA)),
        None,
        theme.radii.xs,
    );
    let band_h = plot_h / data.signals.len() as f32;
    for (index, signal) in data.signals.iter().enumerate() {
        let y0 = origin.y.as_f32() + pad_y + index as f32 * band_h;
        let y_hi = y0 + band_h * WAVE_HIGH_RATIO;
        let y_lo = y0 + band_h * WAVE_LOW_RATIO;
        let color = signal.color.resolve(tokens);
        match signal.kind {
            SignalKind::Bus => {
                let y_line = y0 + band_h * BUS_LINE_RATIO;
                paint::line(
                    window,
                    point(px(origin.x.as_f32() + pad_x), px(y_line)),
                    point(px(origin.x.as_f32() + pad_x + plot_w), px(y_line)),
                    color,
                    STROKE_BUS,
                );
            }
            SignalKind::Bit => {
                let points = step_points(
                    &signal.transitions,
                    start,
                    end,
                    |time| origin.x.as_f32() + pad_x + time_to_x(time, start, end, plot_w),
                    y_hi,
                    y_lo,
                );
                let pixels: Vec<gpui::Point<Pixels>> = points
                    .into_iter()
                    .map(|(x, y)| point(px(x), px(y)))
                    .collect();
                paint::polyline(window, &pixels, color, STROKE_WAVE);
            }
        }
    }
    for x in [view_x0, view_x1] {
        paint::line(
            window,
            point(px(x), px(origin.y.as_f32() + pad_y)),
            point(px(x), px(origin.y.as_f32() + height - pad_y)),
            tokens.accent,
            STROKE_CURSOR,
        );
    }
    for (time, color) in [(data.cursor_a, tokens.accent), (data.cursor_b, tokens.info)] {
        if let Some(time) = time {
            let x = origin.x.as_f32() + pad_x + time_to_x(time, start, end, plot_w);
            paint::line(
                window,
                point(px(x), px(origin.y.as_f32() + pad_y)),
                point(px(x), px(origin.y.as_f32() + height - pad_y)),
                color,
                STROKE_CURSOR,
            );
        }
    }
    let start_label = format_time(start, &data.labels.time_unit);
    let end_label = format_time(end, &data.labels.time_unit);
    paint::text(
        window,
        cx,
        &start_label,
        origin.x.as_f32() + pad_x,
        origin.y.as_f32() + height - pad_y * 0.5,
        theme.sizes.xs,
        tokens.ink3,
        &theme.fonts.mono,
        FontWeight::MEDIUM,
        TextAnchor::Start,
    );
    paint::text(
        window,
        cx,
        &end_label,
        origin.x.as_f32() + width - pad_x,
        origin.y.as_f32() + height - pad_y * 0.5,
        theme.sizes.xs,
        tokens.ink3,
        &theme.fonts.mono,
        FontWeight::MEDIUM,
        TextAnchor::End,
    );
}

fn render_events(
    theme: &Theme,
    props: &WaveformProps,
    on_event: Option<Handler<EventSelected>>,
) -> Div {
    let tokens = &theme.tokens;
    let row_h = theme.layout.row;
    let events = collect_events(&props.signals, props.time_start, props.time_end);
    let cursor = props
        .cursor_a
        .or(props.cursor_b)
        .unwrap_or(props.time_start);
    let near = events_near(&events, cursor, props.event_limit);
    let time_col = theme.layout.signal_list * EVENT_TIME_COL_RATIO;
    let signal_col = theme.layout.signal_list;

    let mut header = div()
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .gap(px(space::S2))
        .h(px(row_h))
        .px(px(space::S3))
        .bg(tokens.surface)
        .border_b_1()
        .border_color(tokens.line);
    let mut left = div().flex().flex_row().items_center().gap(px(space::S2));
    if !props.labels.events_title.is_empty() {
        left = left.child(
            div()
                .text_size(px(theme.sizes.xs))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(tokens.ink2)
                .child(props.labels.events_title.clone()),
        );
    }
    left = left.child(
        div()
            .font_family(theme.fonts.mono.clone())
            .text_size(px(theme.sizes.xs))
            .text_color(tokens.ink3)
            .child(near.len().to_string()),
    );
    header = header.child(left).child(
        div()
            .font_family(theme.fonts.mono.clone())
            .text_size(px(theme.sizes.xs))
            .text_color(tokens.ink3)
            .child(format_time(cursor, &props.labels.time_unit)),
    );

    let mut list = div().flex().flex_col();
    if near.is_empty() {
        list = list.child(
            div()
                .px(px(space::S3))
                .py(px(space::S2))
                .text_size(px(theme.sizes.xs))
                .text_color(tokens.ink3)
                .child(props.labels.empty.clone()),
        );
    }
    for (index, event) in near.iter().enumerate() {
        let hot = index == 0;
        let clear = transparent(tokens.surface);
        let mut row = div()
            .id(ElementId::named_usize(
                SharedString::from(format!("{}-event", props.id)),
                index,
            ))
            .flex()
            .flex_row()
            .items_center()
            .gap(px(space::S2))
            .h(px(row_h))
            .px(px(space::S3))
            .bg(if hot { tokens.accent_soft } else { clear })
            .border_b_1()
            .border_color(tokens.line)
            .cursor_pointer()
            .hover(|style| style.bg(tokens.hover))
            .child(
                div()
                    .w(px(time_col))
                    .flex_shrink_0()
                    .font_family(theme.fonts.mono.clone())
                    .text_size(px(theme.sizes.xs))
                    .text_color(if hot { tokens.accent } else { tokens.ink2 })
                    .child(format_time(event.time, &props.labels.time_unit)),
            )
            .child(
                div()
                    .w(px(signal_col))
                    .flex_shrink_0()
                    .font_family(theme.fonts.mono.clone())
                    .text_size(px(theme.sizes.xs))
                    .text_color(tokens.ink)
                    .truncate()
                    .child(event.signal.clone()),
            )
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.))
                    .text_size(px(theme.sizes.xs))
                    .text_color(tokens.ink2)
                    .truncate()
                    .child(event_kind_label(event.kind, &props.labels)),
            )
            .child(
                div()
                    .font_family(theme.fonts.mono.clone())
                    .text_size(px(theme.sizes.xs))
                    .text_color(tokens.ink)
                    .whitespace_nowrap()
                    .child(format!("{} \u{2192} {}", event.from, event.to)),
            );
        if let Some(callback) = &on_event {
            let callback = callback.clone();
            let time = event.time;
            row = row.on_click(move |_, window, cx| {
                callback(&EventSelected { index, time }, window, cx);
            });
        }
        list = list.child(row);
    }

    div()
        .flex()
        .flex_col()
        .flex_shrink_0()
        .border_t_1()
        .border_color(tokens.line)
        .child(header)
        .child(list)
}

fn event_kind_label(kind: WaveEventKind, labels: &WaveformLabels) -> String {
    let (symbol, text) = match kind {
        WaveEventKind::Rising => ("\u{2191}", &labels.event_rising),
        WaveEventKind::Falling => ("\u{2193}", &labels.event_falling),
        WaveEventKind::Change => ("\u{2194}", &labels.event_change),
        WaveEventKind::BusChange => ("\u{2261}", &labels.event_bus_change),
    };
    if text.is_empty() {
        symbol.to_owned()
    } else {
        format!("{symbol} {text}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tokens::ThemeId;

    fn theme() -> Theme {
        Theme::from_id(ThemeId::ClearLight)
    }

    fn clk() -> WaveSignal {
        WaveSignal::bit(
            "CLK",
            vec![
                WaveTransition::bit(0.0, LogicLevel::Low),
                WaveTransition::bit(2.5, LogicLevel::High),
                WaveTransition::bit(5.0, LogicLevel::Low),
                WaveTransition::bit(7.5, LogicLevel::High),
            ],
        )
    }

    fn count() -> WaveSignal {
        WaveSignal::bus(
            "count",
            vec![
                WaveTransition::bus(0.0, 0),
                WaveTransition::bus(2.5, 1),
                WaveTransition::bus(5.0, 2),
                WaveTransition::bus(7.5, 0xA),
            ],
        )
    }

    #[test]
    fn time_and_x_mapping_round_trip() {
        assert_eq!(time_to_x(0.0, 0.0, 100.0, 500.0), 0.0);
        assert_eq!(time_to_x(50.0, 0.0, 100.0, 500.0), 250.0);
        assert_eq!(time_to_x(100.0, 0.0, 100.0, 500.0), 500.0);
        assert_eq!(time_to_x(10.0, 0.0, 0.0, 500.0), 0.0);
        assert!((x_to_time(250.0, 0.0, 100.0, 500.0) - 50.0).abs() < 1e-9);
        assert_eq!(x_to_time(-10.0, 0.0, 100.0, 500.0), 0.0);
        assert_eq!(x_to_time(999.0, 0.0, 100.0, 500.0), 100.0);
        assert_eq!(x_to_time(10.0, 5.0, 5.0, 500.0), 5.0);
    }

    #[test]
    fn nice_steps_and_ticks() {
        assert_eq!(nice_step(100.0, 10), 10.0);
        assert_eq!(nice_step(20.0, 4), 5.0);
        assert!((nice_step(1.0, 5) - 0.2).abs() < 1e-12);
        assert_eq!(nice_step(0.0, 10), 1.0);
        assert_eq!(nice_step(10.0, 0), 1.0);
        let t = ticks(0.0, 100.0, 10.0);
        assert_eq!(t.len(), 11);
        assert_eq!(t[0], 0.0);
        assert_eq!(t[10], 100.0);
        let t = ticks(0.3, 1.0, 0.2);
        assert_eq!(t, vec![0.4, 0.6, 0.8, 1.0]);
        assert!(ticks(5.0, 5.0, 1.0).is_empty());
        assert!(ticks(0.0, 1.0, 0.0).is_empty());
    }

    #[test]
    fn value_lookup_and_labels() {
        let transitions = vec![
            WaveTransition::bit(0.0, LogicLevel::Low),
            WaveTransition::bit(2.5, LogicLevel::High),
            WaveTransition::bit(5.0, LogicLevel::HighZ),
        ];
        assert_eq!(value_at(&transitions, -1.0), None);
        assert_eq!(
            value_at(&transitions, 0.0),
            Some(&WaveValue::Bit(LogicLevel::Low))
        );
        assert_eq!(
            value_at(&transitions, 2.5),
            Some(&WaveValue::Bit(LogicLevel::High))
        );
        assert_eq!(
            value_at(&transitions, 4.9),
            Some(&WaveValue::Bit(LogicLevel::High))
        );
        assert_eq!(
            value_at(&transitions, 9.0),
            Some(&WaveValue::Bit(LogicLevel::HighZ))
        );
        assert_eq!(
            value_at_or_first(&transitions, -1.0),
            Some(WaveValue::Bit(LogicLevel::Low))
        );
        assert_eq!(WaveValue::Bit(LogicLevel::Low).label(), "0");
        assert_eq!(WaveValue::Bit(LogicLevel::High).label(), "1");
        assert_eq!(WaveValue::Bit(LogicLevel::HighZ).label(), "Z");
        assert_eq!(WaveValue::Bit(LogicLevel::Unknown).label(), "X");
        assert_eq!(WaveValue::Bus(0x1F).label(), "1F");
        assert!(WaveValue::Bus(1).level().is_none());
    }

    #[test]
    fn step_points_form_a_staircase() {
        let transitions = vec![
            WaveTransition::bit(0.0, LogicLevel::Low),
            WaveTransition::bit(2.5, LogicLevel::High),
            WaveTransition::bit(5.0, LogicLevel::Low),
        ];
        let points = step_points(&transitions, 0.0, 10.0, |t| (t * 10.0) as f32, 10.0, 30.0);
        assert_eq!(
            points,
            vec![
                (0.0, 30.0),
                (25.0, 30.0),
                (25.0, 10.0),
                (50.0, 10.0),
                (50.0, 30.0),
                (100.0, 30.0),
            ]
        );
        // Clipping a window in the middle of a level starts at that level.
        let points = step_points(&transitions, 3.0, 6.0, |t| t as f32, 0.0, 10.0);
        assert_eq!(
            points,
            vec![(3.0, 0.0), (5.0, 0.0), (5.0, 10.0), (6.0, 10.0)]
        );
        assert!(step_points(&[], 0.0, 10.0, |t| t as f32, 0.0, 1.0).is_empty());
        assert!(step_points(&transitions, 5.0, 5.0, |t| t as f32, 0.0, 1.0).is_empty());
    }

    #[test]
    fn step_points_map_high_z_and_unknown_to_mid() {
        let transitions = vec![
            WaveTransition::bit(0.0, LogicLevel::HighZ),
            WaveTransition::bit(1.0, LogicLevel::Unknown),
        ];
        let points = step_points(&transitions, 0.0, 2.0, |t| t as f32, 0.0, 10.0);
        assert_eq!(points, vec![(0.0, 5.0), (1.0, 5.0), (1.0, 5.0), (2.0, 5.0)]);
    }

    #[test]
    fn bus_segments_clip_and_merge() {
        let transitions = vec![
            WaveTransition::bus(0.0, 0),
            WaveTransition::bus(2.5, 1),
            WaveTransition::bus(5.0, 1),
            WaveTransition::bus(7.5, 2),
        ];
        let segs = bus_segments(&transitions, 0.0, 10.0);
        assert_eq!(
            segs,
            vec![
                BusSegment {
                    start: 0.0,
                    end: 2.5,
                    value: WaveValue::Bus(0)
                },
                BusSegment {
                    start: 2.5,
                    end: 7.5,
                    value: WaveValue::Bus(1)
                },
                BusSegment {
                    start: 7.5,
                    end: 10.0,
                    value: WaveValue::Bus(2)
                },
            ]
        );
        let clipped = bus_segments(&transitions, 3.0, 6.0);
        assert_eq!(
            clipped,
            vec![BusSegment {
                start: 3.0,
                end: 6.0,
                value: WaveValue::Bus(1)
            }]
        );
        assert!(bus_segments(&[], 0.0, 10.0).is_empty());
    }

    #[test]
    fn events_are_classified_and_sorted() {
        let signals = vec![clk(), count()];
        let events = collect_events(&signals, 0.0, 10.0);
        assert_eq!(events.len(), 6);
        assert_eq!(events[0].time, 2.5);
        assert!(events.iter().any(|e| e.signal == "CLK"
            && e.kind == WaveEventKind::Rising
            && e.from == "0"
            && e.to == "1"));
        assert!(events.iter().any(|e| e.signal == "CLK"
            && e.kind == WaveEventKind::Falling
            && e.from == "1"
            && e.to == "0"));
        assert!(
            events
                .iter()
                .any(|e| e.signal == "count" && e.kind == WaveEventKind::BusChange && e.to == "A")
        );
        // Events outside the window are excluded.
        let narrow = collect_events(&signals, 0.0, 3.0);
        assert_eq!(narrow.len(), 2);
        assert!(narrow.iter().all(|e| e.time <= 3.0));
    }

    #[test]
    fn events_near_sorts_by_distance_and_limits() {
        let events = collect_events(&[clk(), count()], 0.0, 10.0);
        let near = events_near(&events, 4.9, 3);
        assert_eq!(near.len(), 3);
        assert_eq!(near[0].time, 5.0);
        assert_eq!(near[1].time, 5.0);
        assert_eq!(near[2].time, 2.5);
        assert!(events_near(&events, 4.9, 0).is_empty());
        assert_eq!(events_near(&events, 4.9, 100).len(), events.len());
    }

    #[test]
    fn time_formatting_and_delta() {
        assert_eq!(format_time(31.5, "ns"), "31.5 ns");
        assert_eq!(format_time(100.0, ""), "100");
        assert_eq!(format_time(0.25, "ns"), "0.25 ns");
        assert_eq!(format_time(0.0, "ns"), "0 ns");
        assert_eq!(format_time(-0.0, ""), "0");
        assert_eq!(format_time(f64::NAN, "ns"), "");
        assert_eq!(format_delta(10.0, 41.5, "ns"), "31.5 ns");
        assert_eq!(cursor_delta(Some(10.0), Some(41.5)), Some(31.5));
        assert_eq!(cursor_delta(Some(10.0), None), None);
    }

    #[test]
    fn snapping_clamps_to_window() {
        assert_eq!(snap_time(31.4, 0.0, 100.0, 0.5), 31.5);
        assert_eq!(snap_time(-5.0, 0.0, 100.0, 0.5), 0.0);
        assert_eq!(snap_time(105.0, 0.0, 100.0, 0.5), 100.0);
        assert_eq!(snap_time(31.4, 0.0, 100.0, 0.0), 31.4);
        assert_eq!(snap_time(10.0, 5.0, 5.0, 1.0), 5.0);
    }

    #[test]
    fn value_colors_follow_signal_tokens() {
        let t = theme();
        let tokens = &t.tokens;
        assert_eq!(
            value_color(tokens, WaveValue::Bit(LogicLevel::High)),
            tokens.wire_hi
        );
        assert_eq!(
            value_color(tokens, WaveValue::Bit(LogicLevel::Low)),
            tokens.wire_lo
        );
        assert_eq!(
            value_color(tokens, WaveValue::Bit(LogicLevel::HighZ)),
            tokens.wire_z
        );
        assert_eq!(
            value_color(tokens, WaveValue::Bit(LogicLevel::Unknown)),
            tokens.wire_x
        );
        assert_eq!(value_color(tokens, WaveValue::Bus(3)), tokens.bus);
        assert_eq!(SignalColor::Accent.resolve(tokens), tokens.accent);
    }

    #[test]
    fn layout_metrics_derive_from_theme() {
        let t = theme();
        assert_eq!(row_height(&t), t.layout.row * 2.0);
        assert_eq!(ruler_height(&t), t.layout.row);
        assert_eq!(overview_height(&t), t.layout.row * 2.0);
        assert_eq!(label_width(&t), t.layout.signal_list);
        assert_eq!(plot_height(&t, 3), t.layout.row + 3.0 * t.layout.row * 2.0);
        assert_eq!(plot_height(&t, 0), t.layout.row);
    }

    #[test]
    fn labels_default_to_i18n_keys() {
        let zh = WaveformLabels::from_lang(Language::Zh);
        assert_eq!(zh.title, t(Language::Zh, "toolbar.waveform"));
        assert_eq!(zh.empty, t(Language::Zh, "palette.empty"));
        let en = WaveformLabels::from_lang(Language::En);
        assert_eq!(en.title, t(Language::En, "toolbar.waveform"));
    }

    #[test]
    fn anchored_zoom_keeps_anchor_fixed_and_clamps() {
        let (start, end) = zoom_range_at(0.0, 100.0, 0.0, 100.0, 25.0, 0.5, 1.0);
        assert_eq!((start, end), (12.5, 62.5));
        // The anchor keeps the same relative position inside the window.
        let before = (25.0 - 0.0) / 100.0;
        let after = (25.0 - start) / (end - start);
        assert!((before - after).abs() < 1e-9);
        // Clamped to the data bounds when zooming out.
        let (start, end) = zoom_range_at(10.0, 20.0, 0.0, 100.0, 15.0, 100.0, 1.0);
        assert_eq!((start, end), (0.0, 100.0));
        // Minimum span is respected.
        let (start, end) = zoom_range_at(0.0, 100.0, 0.0, 100.0, 50.0, 0.0001, 2.0);
        assert!((end - start - 2.0).abs() < 1e-9);
        // Invalid inputs are returned unchanged.
        assert_eq!(
            zoom_range_at(0.0, 100.0, 0.0, 100.0, 50.0, f64::NAN, 1.0),
            (0.0, 100.0)
        );
        assert_eq!(
            zoom_range_at(0.0, 100.0, 10.0, 10.0, 50.0, 0.5, 1.0),
            (0.0, 100.0)
        );
    }

    #[test]
    fn pan_and_center_clamp_to_data_range() {
        assert_eq!(pan_range(20.0, 40.0, 0.0, 100.0, 10.0), (30.0, 50.0));
        assert_eq!(pan_range(20.0, 40.0, 0.0, 100.0, -100.0), (0.0, 20.0));
        assert_eq!(pan_range(80.0, 100.0, 0.0, 100.0, 50.0), (80.0, 100.0));
        assert_eq!(pan_range(20.0, 40.0, 0.0, 100.0, f64::NAN), (20.0, 40.0));
        assert_eq!(center_range(0.0, 20.0, 0.0, 100.0, 50.0), (40.0, 60.0));
        assert_eq!(center_range(0.0, 20.0, 0.0, 100.0, 0.0), (0.0, 20.0));
        assert_eq!(center_range(0.0, 20.0, 0.0, 100.0, 100.0), (80.0, 100.0));
        assert_eq!(center_range(0.0, 20.0, 0.0, 100.0, f64::NAN), (0.0, 20.0));
    }

    #[test]
    fn overview_time_maps_plot_area() {
        let metrics = OverviewMetrics {
            origin_x: 0.0,
            width: 2.0 * space::S3 + 100.0,
        };
        assert_eq!(overview_time_at(space::S3, &metrics, 0.0, 100.0), Some(0.0));
        assert_eq!(
            overview_time_at(space::S3 + 50.0, &metrics, 0.0, 100.0),
            Some(50.0)
        );
        assert_eq!(
            overview_time_at(space::S3 + 100.0, &metrics, 0.0, 100.0),
            Some(100.0)
        );
        assert_eq!(
            overview_time_at(0.0, &OverviewMetrics::default(), 0.0, 100.0),
            None
        );
    }
}
