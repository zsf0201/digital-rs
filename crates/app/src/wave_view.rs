//! Waveform view controller (SIM-07 / PERIPH-08).
//!
//! Converts a [`RecorderSnapshot`] into waveform signals and wraps the
//! stateless [`digital_ui::views::waveform`] renderer with zoom, fit, cursor
//! and selection state.

use std::rc::Rc;

use digital_core::recorder::{RecorderSnapshot, Sample};
use digital_ui::views::waveform::{
    self as waveform, CursorId, CursorMoved, EventSelected, LogicLevel, OverviewScrub,
    PanRequested, SignalColor, SignalKind, SignalSelected, WaveSignal, WaveTransition, WaveValue,
    WaveformHandlers, WaveformLabels, WaveformProps, ZoomRequested, center_range, format_time,
    pan_range, zoom_range_at,
};
use digital_ui::widgets::{self, space};
use digital_ui::{Language, Theme, t};
use gpui::{
    ClickEvent, Context, Div, ElementId, EventEmitter, FontWeight, IntoElement, ParentElement,
    Render, Window, div, prelude::*, px,
};

/// Default time span when no samples have been recorded.
const DEFAULT_SPAN: f64 = 100.0;
/// Minimum visible time span while zooming.
const MIN_SPAN: f64 = 1.0;
/// Span multiplier for one zoom-in step.
const ZOOM_IN_FACTOR: f64 = 0.5;
/// Span multiplier for one zoom-out step.
const ZOOM_OUT_FACTOR: f64 = 2.0;
/// Maximum number of event rows shown by the waveform view.
const EVENT_LIMIT: usize = 8;

/// Events emitted by [`WaveView`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WaveViewEvent {
    /// The waveform view was closed.
    Close,
    /// Localized message for the shell toast.
    Toast(String),
}

/// Waveform view rendered in the central workspace area.
pub struct WaveView {
    lang: Language,
    signals: Vec<WaveSignal>,
    data_start: f64,
    data_end: f64,
    time_start: f64,
    time_end: f64,
    cursor_a: Option<f64>,
    cursor_b: Option<f64>,
    selected_signal: Option<usize>,
    sample_count: usize,
}

impl EventEmitter<WaveViewEvent> for WaveView {}

impl WaveView {
    pub fn new(lang: Language, _cx: &mut Context<Self>) -> Self {
        Self::empty(lang)
    }

    fn empty(lang: Language) -> Self {
        Self {
            lang,
            signals: Vec::new(),
            data_start: 0.0,
            data_end: DEFAULT_SPAN,
            time_start: 0.0,
            time_end: DEFAULT_SPAN,
            cursor_a: None,
            cursor_b: None,
            selected_signal: None,
            sample_count: 0,
        }
    }

    pub fn set_language(&mut self, lang: Language, cx: &mut Context<Self>) {
        self.lang = lang;
        cx.notify();
    }

    /// Replaces the displayed waveform with the samples in `snapshot`.
    pub fn set_snapshot(&mut self, snapshot: &RecorderSnapshot, cx: &mut Context<Self>) {
        self.apply_snapshot(snapshot);
        cx.notify();
    }

    fn apply_snapshot(&mut self, snapshot: &RecorderSnapshot) {
        self.signals = signals_from_snapshot(snapshot);
        self.sample_count = snapshot.len();
        if snapshot.is_empty() {
            self.data_start = 0.0;
            self.data_end = DEFAULT_SPAN;
        } else {
            let start = snapshot.timestamp(0).unwrap_or(0) as f64;
            let end = snapshot
                .timestamp(snapshot.len().saturating_sub(1))
                .unwrap_or(0) as f64;
            self.data_start = start;
            self.data_end = if end > start { end } else { start + MIN_SPAN };
        }
        self.time_start = self.data_start;
        self.time_end = self.data_end;
        self.cursor_a = None;
        self.cursor_b = None;
        self.selected_signal = None;
    }

    pub fn clear(&mut self, cx: &mut Context<Self>) {
        self.clear_state();
        cx.notify();
    }

    fn clear_state(&mut self) {
        self.signals.clear();
        self.data_start = 0.0;
        self.data_end = DEFAULT_SPAN;
        self.time_start = 0.0;
        self.time_end = DEFAULT_SPAN;
        self.cursor_a = None;
        self.cursor_b = None;
        self.selected_signal = None;
        self.sample_count = 0;
    }

    pub fn has_data(&self) -> bool {
        self.sample_count > 0 && !self.signals.is_empty()
    }

    pub fn zoom_in(&mut self, cx: &mut Context<Self>) {
        self.zoom_in_state();
        cx.notify();
    }

    pub fn zoom_out(&mut self, cx: &mut Context<Self>) {
        self.zoom_out_state();
        cx.notify();
    }

    pub fn fit(&mut self, cx: &mut Context<Self>) {
        self.fit_state();
        cx.notify();
    }

    fn zoom_in_state(&mut self) {
        let (start, end) = zoom_range(
            self.time_start,
            self.time_end,
            self.data_start,
            self.data_end,
            ZOOM_IN_FACTOR,
        );
        self.time_start = start;
        self.time_end = end;
    }

    fn zoom_out_state(&mut self) {
        let (start, end) = zoom_range(
            self.time_start,
            self.time_end,
            self.data_start,
            self.data_end,
            ZOOM_OUT_FACTOR,
        );
        self.time_start = start;
        self.time_end = end;
    }

    fn zoom_at_state(&mut self, anchor_time: f64, factor: f64) {
        let (start, end) = zoom_range_at(
            self.time_start,
            self.time_end,
            self.data_start,
            self.data_end,
            anchor_time,
            factor,
            MIN_SPAN,
        );
        self.time_start = start;
        self.time_end = end;
    }

    fn pan_state(&mut self, delta_time: f64) {
        let (start, end) = pan_range(
            self.time_start,
            self.time_end,
            self.data_start,
            self.data_end,
            delta_time,
        );
        self.time_start = start;
        self.time_end = end;
    }

    fn center_on_state(&mut self, time: f64) {
        let (start, end) = center_range(
            self.time_start,
            self.time_end,
            self.data_start,
            self.data_end,
            time,
        );
        self.time_start = start;
        self.time_end = end;
    }

    fn fit_state(&mut self) {
        self.time_start = self.data_start;
        self.time_end = self.data_end;
    }

    pub fn set_cursor(&mut self, cursor: CursorId, time: f64, cx: &mut Context<Self>) {
        self.set_cursor_state(cursor, time);
        cx.notify();
    }

    fn set_cursor_state(&mut self, cursor: CursorId, time: f64) {
        let Some(time) = clamp_time(time, self.data_start, self.data_end) else {
            return;
        };
        match cursor {
            CursorId::A => self.cursor_a = Some(time),
            CursorId::B => self.cursor_b = Some(time),
        }
    }

    fn render_toolbar(&self, theme: &Theme, cx: &mut Context<Self>) -> Div {
        let tokens = &theme.tokens;
        let lang = self.lang;
        let has_data = self.has_data();
        let state = widgets::ControlState::new().with_disabled(!has_data);
        let fit = widgets::button(
            theme,
            ElementId::Name("wave-view-fit".into()),
            t(lang, "wave.fit"),
            widgets::ButtonVariant::Ghost,
            widgets::ButtonSize::Sm,
            state,
            None,
        );
        let fit = if has_data {
            fit.on_click(cx.listener(|this, _: &ClickEvent, _window, cx| this.fit(cx)))
        } else {
            fit
        };
        let zoom_in = widgets::button(
            theme,
            ElementId::Name("wave-view-zoom-in".into()),
            t(lang, "wave.zoom_in"),
            widgets::ButtonVariant::Ghost,
            widgets::ButtonSize::Sm,
            state,
            None,
        );
        let zoom_in = if has_data {
            zoom_in.on_click(cx.listener(|this, _: &ClickEvent, _window, cx| this.zoom_in(cx)))
        } else {
            zoom_in
        };
        let zoom_out = widgets::button(
            theme,
            ElementId::Name("wave-view-zoom-out".into()),
            t(lang, "wave.zoom_out"),
            widgets::ButtonVariant::Ghost,
            widgets::ButtonSize::Sm,
            state,
            None,
        );
        let zoom_out = if has_data {
            zoom_out.on_click(cx.listener(|this, _: &ClickEvent, _window, cx| this.zoom_out(cx)))
        } else {
            zoom_out
        };
        let clear = widgets::button(
            theme,
            ElementId::Name("wave-view-clear".into()),
            t(lang, "wave.clear"),
            widgets::ButtonVariant::Ghost,
            widgets::ButtonSize::Sm,
            state,
            None,
        );
        let clear = if has_data {
            clear.on_click(cx.listener(|this, _: &ClickEvent, _window, cx| this.clear(cx)))
        } else {
            clear
        };
        let close = widgets::button(
            theme,
            ElementId::Name("wave-view-close".into()),
            t(lang, "view.close"),
            widgets::ButtonVariant::Ghost,
            widgets::ButtonSize::Sm,
            widgets::ControlState::new(),
            None,
        )
        .on_click(cx.listener(|_, _: &ClickEvent, _window, cx| {
            cx.emit(WaveViewEvent::Close);
        }));
        let samples = format!("{}: {}", t(lang, "wave.samples"), self.sample_count);
        let span = format!(
            "{}: {}",
            t(lang, "wave.span"),
            format_time((self.time_end - self.time_start).max(0.0), "")
        );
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
                            .child(t(lang, "wave.title")),
                    )
                    .child(
                        div()
                            .font_family(theme.fonts.mono.clone())
                            .text_size(px(theme.sizes.xs))
                            .text_color(tokens.ink3)
                            .whitespace_nowrap()
                            .child(samples),
                    )
                    .child(
                        div()
                            .font_family(theme.fonts.mono.clone())
                            .text_size(px(theme.sizes.xs))
                            .text_color(tokens.ink3)
                            .whitespace_nowrap()
                            .child(span),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(space::S1))
                    .child(fit)
                    .child(zoom_in)
                    .child(zoom_out)
                    .child(clear)
                    .child(close),
            )
    }
}

impl Render for WaveView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = Theme::of(cx).clone();
        let tokens = &theme.tokens;
        let root = div()
            .flex()
            .flex_col()
            .size_full()
            .bg(tokens.bg)
            .text_color(tokens.ink)
            .child(self.render_toolbar(&theme, cx));
        if !self.has_data() {
            return root.child(div().flex_1().flex().items_center().justify_center().child(
                widgets::empty_state(&theme, t(self.lang, "wave.no_data"), None),
            ));
        }
        let props = WaveformProps {
            id: "wave-view".to_owned(),
            signals: self.signals.clone(),
            time_start: self.time_start,
            time_end: self.time_end,
            data_start: self.data_start,
            data_end: self.data_end,
            cursor_a: self.cursor_a,
            cursor_b: self.cursor_b,
            selected_signal: self.selected_signal,
            labels: wave_labels(self.lang),
            show_overview: true,
            event_limit: EVENT_LIMIT,
        };
        let this = cx.entity();
        let this_cursor = this.clone();
        let this_event = this.clone();
        let this_signal = this.clone();
        let this_zoom = this.clone();
        let this_pan = this.clone();
        let this_overview = this;
        let handlers = WaveformHandlers {
            on_cursor: Some(Rc::new(move |ev: &CursorMoved, _window, cx| {
                let cursor = ev.cursor;
                let time = ev.time;
                this_cursor.update(cx, |view, cx| view.set_cursor(cursor, time, cx));
            })),
            on_event: Some(Rc::new(move |ev: &EventSelected, _window, cx| {
                let time = ev.time;
                this_event.update(cx, |view, cx| {
                    view.set_cursor_state(CursorId::A, time);
                    cx.notify();
                });
            })),
            on_signal: Some(Rc::new(move |ev: &SignalSelected, _window, cx| {
                let index = ev.index;
                this_signal.update(cx, |view, cx| {
                    view.selected_signal = Some(index);
                    cx.notify();
                });
            })),
            on_zoom: Some(Rc::new(move |ev: &ZoomRequested, _window, cx| {
                let anchor_time = ev.anchor_time;
                let factor = ev.factor;
                this_zoom.update(cx, |view, cx| {
                    view.zoom_at_state(anchor_time, factor);
                    cx.notify();
                });
            })),
            on_pan: Some(Rc::new(move |ev: &PanRequested, _window, cx| {
                let delta_time = ev.delta_time;
                this_pan.update(cx, |view, cx| {
                    view.pan_state(delta_time);
                    cx.notify();
                });
            })),
            on_overview: Some(Rc::new(move |ev: &OverviewScrub, _window, cx| {
                let time = ev.time;
                this_overview.update(cx, |view, cx| {
                    view.center_on_state(time);
                    cx.notify();
                });
            })),
        };
        root.child(
            div()
                .flex_1()
                .min_h(px(0.))
                .rounded(px(theme.radii.lg))
                .overflow_hidden()
                .child(waveform::render_with_handlers(&theme, &props, handlers)),
        )
    }
}

fn wave_labels(lang: Language) -> WaveformLabels {
    WaveformLabels {
        title: t(lang, "wave.title").to_owned(),
        empty: t(lang, "wave.no_data").to_owned(),
        events_title: t(lang, "wave.events").to_owned(),
        event_rising: t(lang, "wave.event_rising").to_owned(),
        event_falling: t(lang, "wave.event_falling").to_owned(),
        event_change: t(lang, "wave.event_change").to_owned(),
        event_bus_change: t(lang, "wave.event_bus_change").to_owned(),
        cursor_a: t(lang, "wave.cursor_a").to_owned(),
        cursor_b: t(lang, "wave.cursor_b").to_owned(),
        delta: t(lang, "wave.delta").to_owned(),
        fit: t(lang, "wave.fit").to_owned(),
        time_unit: String::new(),
    }
}

fn signals_from_snapshot(snapshot: &RecorderSnapshot) -> Vec<WaveSignal> {
    let mut out = Vec::with_capacity(snapshot.columns());
    for col in 0..snapshot.columns() {
        let name = snapshot.column_name(col).unwrap_or("?").to_owned();
        let bits = snapshot.column_bits(col).unwrap_or(1);
        let mut transitions: Vec<WaveTransition> = Vec::new();
        let mut last: Option<WaveValue> = None;
        for row in 0..snapshot.len() {
            let Some(sample) = snapshot.get(row, col) else {
                continue;
            };
            let Some(timestamp) = snapshot.timestamp(row) else {
                continue;
            };
            let value = sample_to_value(sample, bits);
            if last != Some(value) {
                transitions.push(WaveTransition {
                    time: timestamp as f64,
                    value,
                });
                last = Some(value);
            }
        }
        let (kind, color) = if bits <= 1 {
            (SignalKind::Bit, SignalColor::WireHi)
        } else {
            (SignalKind::Bus, SignalColor::Bus)
        };
        out.push(WaveSignal {
            name,
            kind,
            color,
            transitions,
        });
    }
    out
}

fn sample_to_value(sample: Sample, bits: u32) -> WaveValue {
    if bits <= 1 {
        let level = if sample.is_high_z() {
            LogicLevel::HighZ
        } else if sample.value & 1 == 0 {
            LogicLevel::Low
        } else {
            LogicLevel::High
        };
        WaveValue::Bit(level)
    } else {
        let mask = if bits >= 64 {
            u64::MAX
        } else {
            (1u64 << bits) - 1
        };
        WaveValue::Bus(sample.value & mask)
    }
}

fn zoom_range(start: f64, end: f64, data_start: f64, data_end: f64, factor: f64) -> (f64, f64) {
    let data_span = (data_end - data_start).max(f64::EPSILON);
    let min_span = MIN_SPAN.min(data_span);
    let current_span = (end - start).max(min_span);
    let new_span = (current_span * factor).clamp(min_span, data_span);
    let mid = (start + end) * 0.5;
    let mut new_start = mid - new_span * 0.5;
    let mut new_end = mid + new_span * 0.5;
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

fn clamp_time(time: f64, start: f64, end: f64) -> Option<f64> {
    if !time.is_finite() {
        return None;
    }
    let (lo, hi) = if start <= end {
        (start, end)
    } else {
        (end, start)
    };
    Some(time.clamp(lo, hi))
}

#[cfg(test)]
mod tests {
    use super::*;
    use digital_core::recorder::{Recorder, SignalSpec};

    #[test]
    fn snapshot_converts_to_wave_signals() {
        let mut recorder = Recorder::new(
            vec![SignalSpec::new("clk", 1), SignalSpec::new("bus", 4)],
            0,
        );
        assert!(recorder.record(0, &[Sample::new(0, 0), Sample::new(0, 0)]));
        assert!(recorder.record(10, &[Sample::new(1, 0), Sample::new(5, 0)]));
        assert!(recorder.record(20, &[Sample::new(1, 0), Sample::new(5, 0)]));
        assert!(recorder.record(30, &[Sample::new(0, 0), Sample::new(0xA, 0)]));
        let snapshot = recorder.snapshot();
        let signals = signals_from_snapshot(&snapshot);
        assert_eq!(signals.len(), 2);
        assert_eq!(signals[0].name, "clk");
        assert_eq!(signals[0].kind, SignalKind::Bit);
        assert_eq!(signals[0].color, SignalColor::WireHi);
        assert_eq!(
            signals[0].transitions,
            vec![
                WaveTransition::bit(0.0, LogicLevel::Low),
                WaveTransition::bit(10.0, LogicLevel::High),
                WaveTransition::bit(30.0, LogicLevel::Low),
            ]
        );
        assert_eq!(signals[1].name, "bus");
        assert_eq!(signals[1].kind, SignalKind::Bus);
        assert_eq!(signals[1].color, SignalColor::Bus);
        assert_eq!(
            signals[1].transitions,
            vec![
                WaveTransition::bus(0.0, 0),
                WaveTransition::bus(10.0, 5),
                WaveTransition::bus(30.0, 0xA),
            ]
        );
    }

    #[test]
    fn high_z_samples_map_to_high_z() {
        let mut recorder = Recorder::new(vec![SignalSpec::new("tri", 1)], 0);
        assert!(recorder.record(0, &[Sample::new(0, 0)]));
        assert!(recorder.record(5, &[Sample::new(0, 1)]));
        assert!(recorder.record(10, &[Sample::new(1, 0)]));
        let snapshot = recorder.snapshot();
        let signals = signals_from_snapshot(&snapshot);
        assert_eq!(
            signals[0].transitions,
            vec![
                WaveTransition::bit(0.0, LogicLevel::Low),
                WaveTransition::bit(5.0, LogicLevel::HighZ),
                WaveTransition::bit(10.0, LogicLevel::High),
            ]
        );
    }

    #[test]
    fn sample_values_are_masked_to_width() {
        assert_eq!(
            sample_to_value(Sample::new(0xFF, 0), 4),
            WaveValue::Bus(0xF)
        );
        assert_eq!(
            sample_to_value(Sample::new(0, 0), 1),
            WaveValue::Bit(LogicLevel::Low)
        );
        assert_eq!(
            sample_to_value(Sample::new(1, 0), 1),
            WaveValue::Bit(LogicLevel::High)
        );
        assert_eq!(
            sample_to_value(Sample::new(1, 1), 1),
            WaveValue::Bit(LogicLevel::HighZ)
        );
        assert_eq!(
            sample_to_value(Sample::new(u64::MAX, 0), 64),
            WaveValue::Bus(u64::MAX)
        );
    }

    #[test]
    fn snapshot_sets_time_range_and_clears_state() {
        let mut view = WaveView::empty(Language::En);
        assert!(!view.has_data());
        let mut recorder = Recorder::new(vec![SignalSpec::new("clk", 1)], 0);
        assert!(recorder.record(100, &[Sample::new(0, 0)]));
        assert!(recorder.record(150, &[Sample::new(1, 0)]));
        let snapshot = recorder.snapshot();
        view.apply_snapshot(&snapshot);
        assert!(view.has_data());
        assert_eq!(view.sample_count, 2);
        assert_eq!(view.data_start, 100.0);
        assert_eq!(view.data_end, 150.0);
        assert_eq!(view.time_start, 100.0);
        assert_eq!(view.time_end, 150.0);
        assert_eq!(view.cursor_a, None);
        assert_eq!(view.cursor_b, None);
        view.set_cursor_state(CursorId::A, 120.0);
        assert_eq!(view.cursor_a, Some(120.0));
        view.clear_state();
        assert!(!view.has_data());
        assert_eq!(view.time_start, 0.0);
        assert_eq!(view.time_end, 100.0);
        assert_eq!(view.cursor_a, None);
    }

    #[test]
    fn empty_snapshot_uses_default_range() {
        let recorder = Recorder::new(vec![SignalSpec::new("clk", 1)], 0);
        let snapshot = recorder.snapshot();
        let mut view = WaveView::empty(Language::En);
        view.apply_snapshot(&snapshot);
        assert!(!view.has_data());
        assert_eq!(view.data_start, 0.0);
        assert_eq!(view.data_end, 100.0);
        assert_eq!(view.time_start, 0.0);
        assert_eq!(view.time_end, 100.0);
    }

    #[test]
    fn zoom_and_fit_keep_range_in_data_bounds() {
        let mut view = WaveView::empty(Language::En);
        view.zoom_in_state();
        assert_eq!((view.time_start, view.time_end), (25.0, 75.0));
        view.zoom_in_state();
        assert_eq!((view.time_start, view.time_end), (37.5, 62.5));
        view.zoom_out_state();
        assert_eq!((view.time_start, view.time_end), (25.0, 75.0));
        view.zoom_out_state();
        assert_eq!((view.time_start, view.time_end), (0.0, 100.0));
        view.zoom_out_state();
        assert_eq!((view.time_start, view.time_end), (0.0, 100.0));
        for _ in 0..20 {
            view.zoom_in_state();
        }
        assert!((view.time_end - view.time_start - MIN_SPAN).abs() < 1e-9);
        assert!(view.time_start >= 0.0);
        assert!(view.time_end <= 100.0);
        view.time_start = 40.0;
        view.time_end = 60.0;
        view.fit_state();
        assert_eq!((view.time_start, view.time_end), (0.0, 100.0));
    }

    #[test]
    fn zoom_at_pan_and_center_follow_data_bounds() {
        let mut view = WaveView::empty(Language::En);
        view.zoom_at_state(25.0, 0.5);
        assert_eq!((view.time_start, view.time_end), (12.5, 62.5));
        view.pan_state(10.0);
        assert_eq!((view.time_start, view.time_end), (22.5, 72.5));
        view.pan_state(1000.0);
        assert_eq!((view.time_start, view.time_end), (50.0, 100.0));
        view.center_on_state(25.0);
        assert_eq!((view.time_start, view.time_end), (0.0, 50.0));
        view.center_on_state(90.0);
        assert_eq!((view.time_start, view.time_end), (50.0, 100.0));
        view.fit_state();
        assert_eq!((view.time_start, view.time_end), (0.0, 100.0));
        view.data_start = 10.0;
        view.data_end = 20.0;
        view.time_start = 10.0;
        view.time_end = 20.0;
        view.zoom_at_state(15.0, 0.5);
        assert_eq!((view.time_start, view.time_end), (12.5, 17.5));
        view.pan_state(-100.0);
        assert_eq!((view.time_start, view.time_end), (10.0, 15.0));
    }

    #[test]
    fn cursor_is_clamped_to_data_range() {
        let mut view = WaveView::empty(Language::En);
        view.data_start = 10.0;
        view.data_end = 20.0;
        view.time_start = 10.0;
        view.time_end = 20.0;
        view.set_cursor_state(CursorId::A, 5.0);
        assert_eq!(view.cursor_a, Some(10.0));
        view.set_cursor_state(CursorId::B, 25.0);
        assert_eq!(view.cursor_b, Some(20.0));
        view.set_cursor_state(CursorId::A, 15.0);
        assert_eq!(view.cursor_a, Some(15.0));
        view.set_cursor_state(CursorId::A, f64::NAN);
        assert_eq!(view.cursor_a, Some(15.0));
    }

    #[test]
    fn labels_use_i18n_keys() {
        let labels = wave_labels(Language::En);
        assert_eq!(labels.title, t(Language::En, "wave.title"));
        assert_eq!(labels.empty, t(Language::En, "wave.no_data"));
        assert_eq!(labels.events_title, t(Language::En, "wave.events"));
        assert_eq!(labels.event_rising, t(Language::En, "wave.event_rising"));
        assert_eq!(labels.event_falling, t(Language::En, "wave.event_falling"));
        assert_eq!(labels.event_change, t(Language::En, "wave.event_change"));
        assert_eq!(
            labels.event_bus_change,
            t(Language::En, "wave.event_bus_change")
        );
        assert_eq!(labels.cursor_a, t(Language::En, "wave.cursor_a"));
        assert_eq!(labels.cursor_b, t(Language::En, "wave.cursor_b"));
        assert_eq!(labels.delta, t(Language::En, "wave.delta"));
        assert_eq!(labels.fit, t(Language::En, "wave.fit"));
    }
}
