//! Measurement graph / oscilloscope view (SIM-07 / PERIPH-08).
//!
//! Renders the measurement [`ValueTable`] as a logic-analyzer style graph
//! (Java `GraphDialog` / `GraphComponent` / `DataPlotter`): one channel row
//! per signal, edge trigger selection (`ScopeTrigger`), zoom / fit, and two
//! cursors with per-channel readouts.

use std::cell::RefCell;
use std::rc::Rc;

use digital_core::ValueTable;
use digital_core::data::{ColumnInfo, DataValue, DataValueKind};
use digital_ui::widgets::{self, ButtonSize, ButtonVariant, ControlState, SegmentSelected, space};
use digital_ui::{Language, Theme, t};
use gpui::{
    App, BorderStyle, Bounds, ClickEvent, Context, Div, EventEmitter, FocusHandle, Focusable,
    KeyDownEvent, LineCap, LineJoin, MouseButton, MouseDownEvent, PathBuilder, PathStyle, Pixels,
    Render, Rgba, SharedString, StrokeOptions, TextRun, Window, canvas, div, font, point,
    prelude::*, px, quad,
};

use crate::skin;

/// Overlay width as a multiple of `layout.palette_width`.
const GRAPH_WIDTH_SCALE: f32 = 2.4;
/// Overlay maximum height in `layout.row` units.
const GRAPH_HEIGHT_ROWS: f32 = 26.0;
/// Label column width in `layout.control` multiples.
const LABEL_WIDTH_CONTROLS: f32 = 10.0;
/// Channel row height in `layout.row` multiples.
const CHANNEL_HEIGHT_ROWS: f32 = 2.4;
/// Minimum number of visible rows while zooming.
const MIN_VISIBLE_ROWS: usize = 4;
/// Maximum number of samples drawn per channel (downsampled above this).
const MAX_DRAW_ROWS: usize = 512;
/// Maximum number of channels shown in the cursor readout footer.
const READOUT_CHANNEL_LIMIT: usize = 8;

/// Edge trigger mode (Java `ScopeTrigger.Trigger`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum EdgeTrigger {
    /// No trigger (record every sample).
    #[default]
    Off,
    /// Trigger on a 0 -> 1 transition.
    Rising,
    /// Trigger on a 1 -> 0 transition.
    Falling,
    /// Trigger on any transition.
    Both,
}

impl EdgeTrigger {
    pub const ALL: [EdgeTrigger; 4] = [
        EdgeTrigger::Off,
        EdgeTrigger::Rising,
        EdgeTrigger::Falling,
        EdgeTrigger::Both,
    ];

    pub fn index(self) -> usize {
        match self {
            EdgeTrigger::Off => 0,
            EdgeTrigger::Rising => 1,
            EdgeTrigger::Falling => 2,
            EdgeTrigger::Both => 3,
        }
    }

    pub fn from_index(index: usize) -> Self {
        Self::ALL.get(index).copied().unwrap_or(EdgeTrigger::Off)
    }

    /// Whether `prev` -> `now` matches this edge mode.
    pub fn matches(self, prev: bool, now: bool) -> bool {
        match self {
            EdgeTrigger::Off => false,
            EdgeTrigger::Rising => !prev && now,
            EdgeTrigger::Falling => prev && !now,
            EdgeTrigger::Both => prev != now,
        }
    }

    pub fn label_key(self) -> &'static str {
        match self {
            EdgeTrigger::Off => "graph.trigger_off",
            EdgeTrigger::Rising => "graph.trigger_rising",
            EdgeTrigger::Falling => "graph.trigger_falling",
            EdgeTrigger::Both => "graph.trigger_both",
        }
    }
}

/// Stateful trigger detector mirroring Java `ScopeTrigger.readInputs`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ScopeTriggerState {
    pub mode: EdgeTrigger,
    pub last: bool,
    pub triggered: bool,
}

impl ScopeTriggerState {
    pub fn new(mode: EdgeTrigger) -> Self {
        Self {
            mode,
            last: false,
            triggered: false,
        }
    }

    /// Observes one clock value; returns whether the trigger condition fired.
    pub fn observe(&mut self, value: bool) -> bool {
        if value != self.last {
            self.triggered = match self.mode {
                EdgeTrigger::Off => false,
                EdgeTrigger::Rising => !self.last && value,
                EdgeTrigger::Falling => self.last && !value,
                EdgeTrigger::Both => true,
            };
        }
        self.last = value;
        self.triggered
    }

    /// Returns and clears the pending trigger flag.
    pub fn take_triggered(&mut self) -> bool {
        let t = self.triggered;
        self.triggered = false;
        t
    }
}

/// One graph channel (a measurement table column).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GraphChannel {
    pub name: String,
    pub bits: u32,
    pub values: Vec<DataValue>,
    pub max: u64,
}

impl GraphChannel {
    /// Value at `row`, if present.
    pub fn value(&self, row: usize) -> Option<DataValue> {
        self.values.get(row).copied()
    }

    /// Formatted value at `row` (`""` when out of range).
    pub fn formatted(&self, row: usize) -> String {
        self.value(row).map(|v| v.format()).unwrap_or_default()
    }

    /// Boolean level at `row` (normal non-zero value).
    pub fn bool_at(&self, row: usize) -> bool {
        self.value(row)
            .is_some_and(|v| v.kind() == DataValueKind::Normal && v.value() != 0)
    }
}

/// Builds graph channels from a measurement table and its column info.
pub fn channels_from_table(table: &ValueTable, column_info: &[ColumnInfo]) -> Vec<GraphChannel> {
    let rows = table.get_table_rows();
    (0..table.get_columns())
        .map(|col| {
            let name = table.get_column_name(col).unwrap_or("?").to_string();
            let bits = column_info.get(col).map(|i| i.bits()).unwrap_or(1);
            let mut values = Vec::with_capacity(rows);
            let mut max = 0u64;
            for row in 0..rows {
                let value = table.get_data_value(row, col).unwrap_or_default();
                if value.kind() == DataValueKind::Normal && value.value() > max {
                    max = value.value();
                }
                values.push(value);
            }
            GraphChannel {
                name,
                bits,
                values,
                max,
            }
        })
        .collect()
}

/// Finds the first row where `channel` matches the edge trigger (Java
/// `ScopeTrigger` rising/falling/both semantics).
pub fn find_trigger(channel: &GraphChannel, mode: EdgeTrigger) -> Option<usize> {
    if mode == EdgeTrigger::Off {
        return None;
    }
    let mut prev = channel.bool_at(0);
    for row in 1..channel.values.len() {
        let now = channel.bool_at(row);
        if mode.matches(prev, now) {
            return Some(row);
        }
        prev = now;
    }
    None
}

/// Cursor identifier.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GraphCursor {
    A,
    B,
}

/// Events emitted by [`GraphView`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GraphViewEvent {
    Close,
    Toast(String),
}

/// Measurement graph overlay view.
pub struct GraphView {
    lang: Language,
    title: String,
    channels: Vec<GraphChannel>,
    rows: usize,
    first_row: usize,
    visible_rows: usize,
    trigger_channel: Option<usize>,
    trigger_mode: EdgeTrigger,
    trigger_row: Option<usize>,
    cursor_a: Option<usize>,
    cursor_b: Option<usize>,
    plot_bounds: Rc<RefCell<Option<Bounds<Pixels>>>>,
    focus_handle: Option<FocusHandle>,
}

impl EventEmitter<GraphViewEvent> for GraphView {}

impl Focusable for GraphView {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.focus_handle
            .clone()
            .unwrap_or_else(|| cx.focus_handle())
    }
}

impl GraphView {
    /// Creates an empty graph view.
    pub fn new(lang: Language, cx: &mut Context<Self>) -> Self {
        let mut view = Self::new_inner(lang);
        view.focus_handle = Some(cx.focus_handle());
        view
    }

    fn new_inner(lang: Language) -> Self {
        Self {
            lang,
            title: String::new(),
            channels: Vec::new(),
            rows: 0,
            first_row: 0,
            visible_rows: 1,
            trigger_channel: None,
            trigger_mode: EdgeTrigger::Off,
            trigger_row: None,
            cursor_a: None,
            cursor_b: None,
            plot_bounds: Rc::new(RefCell::new(None)),
            focus_handle: None,
        }
    }

    /// Updates the UI language.
    pub fn set_language(&mut self, lang: Language, cx: &mut Context<Self>) {
        self.lang = lang;
        cx.notify();
    }

    /// Sets the overlay title (empty uses `graph.title`).
    pub fn set_title(&mut self, title: impl Into<String>, cx: &mut Context<Self>) {
        self.title = title.into();
        cx.notify();
    }

    /// Replaces the graph data from a measurement table.
    pub fn set_table(
        &mut self,
        table: &ValueTable,
        column_info: &[ColumnInfo],
        cx: &mut Context<Self>,
    ) {
        let channels = channels_from_table(table, column_info);
        let rows = table.get_table_rows();
        self.apply_channels(channels, rows);
        cx.notify();
    }

    /// Replaces the graph channels directly.
    pub fn set_channels(
        &mut self,
        channels: Vec<GraphChannel>,
        rows: usize,
        cx: &mut Context<Self>,
    ) {
        self.apply_channels(channels, rows);
        cx.notify();
    }

    fn apply_channels(&mut self, channels: Vec<GraphChannel>, rows: usize) {
        self.channels = channels;
        self.rows = rows;
        self.first_row = 0;
        self.visible_rows = rows.max(1);
        self.trigger_channel = if self.channels.is_empty() {
            None
        } else {
            Some(0)
        };
        self.trigger_row = self.compute_trigger();
        self.cursor_a = None;
        self.cursor_b = None;
    }

    /// Clears all graph data.
    pub fn clear(&mut self, cx: &mut Context<Self>) {
        self.channels.clear();
        self.rows = 0;
        self.first_row = 0;
        self.visible_rows = 1;
        self.trigger_channel = None;
        self.trigger_row = None;
        self.cursor_a = None;
        self.cursor_b = None;
        cx.notify();
    }

    /// Channels currently displayed.
    pub fn channels(&self) -> &[GraphChannel] {
        &self.channels
    }

    /// Number of samples.
    pub fn row_count(&self) -> usize {
        self.rows
    }

    /// Visible row range `(first, end)` (end exclusive).
    pub fn visible_range(&self) -> (usize, usize) {
        let end = (self.first_row + self.visible_rows).min(self.rows);
        (self.first_row.min(self.rows), end)
    }

    /// Current trigger channel index.
    pub fn trigger_channel(&self) -> Option<usize> {
        self.trigger_channel
    }

    /// Current trigger mode.
    pub fn trigger_mode(&self) -> EdgeTrigger {
        self.trigger_mode
    }

    /// Row where the trigger condition first fires, if any.
    pub fn trigger_row(&self) -> Option<usize> {
        self.trigger_row
    }

    /// Cursor A row.
    pub fn cursor_a(&self) -> Option<usize> {
        self.cursor_a
    }

    /// Cursor B row.
    pub fn cursor_b(&self) -> Option<usize> {
        self.cursor_b
    }

    fn compute_trigger(&self) -> Option<usize> {
        let channel = self.channels.get(self.trigger_channel?)?;
        find_trigger(channel, self.trigger_mode)
    }

    /// Selects the trigger channel and recomputes the trigger row.
    pub fn set_trigger_channel(&mut self, channel: Option<usize>, cx: &mut Context<Self>) {
        self.set_trigger_channel_inner(channel);
        cx.notify();
    }

    /// Selects the trigger mode and recomputes the trigger row.
    pub fn set_trigger_mode(&mut self, mode: EdgeTrigger, cx: &mut Context<Self>) {
        self.set_trigger_mode_inner(mode);
        cx.notify();
    }

    fn cycle_trigger_channel(&mut self, cx: &mut Context<Self>) {
        if self.channels.is_empty() {
            return;
        }
        let next = match self.trigger_channel {
            Some(i) if i + 1 < self.channels.len() => Some(i + 1),
            _ => Some(0),
        };
        self.set_trigger_channel_inner(next);
        cx.notify();
    }

    /// Fits all samples into the view (Java `F1` / `fitInside`).
    pub fn fit(&mut self, cx: &mut Context<Self>) {
        self.fit_inner();
        cx.notify();
    }

    fn fit_inner(&mut self) {
        self.first_row = 0;
        self.visible_rows = self.rows.max(1);
    }

    /// Zooms in by halving the visible row count.
    pub fn zoom_in(&mut self, cx: &mut Context<Self>) {
        self.zoom_inner(0.5);
        cx.notify();
    }

    /// Zooms out by doubling the visible row count.
    pub fn zoom_out(&mut self, cx: &mut Context<Self>) {
        self.zoom_inner(2.0);
        cx.notify();
    }

    fn zoom_inner(&mut self, factor: f32) {
        if self.rows == 0 {
            return;
        }
        let center = self.first_row as f32 + self.visible_rows as f32 * 0.5;
        let min_visible = MIN_VISIBLE_ROWS.min(self.rows).max(1);
        let new_visible = ((self.visible_rows as f32 * factor).round() as usize)
            .clamp(min_visible, self.rows.max(1));
        self.visible_rows = new_visible;
        let first = (center - new_visible as f32 * 0.5).round() as isize;
        self.first_row = first.clamp(0, self.rows.saturating_sub(new_visible) as isize) as usize;
    }

    /// Pans the visible window by `delta` rows.
    pub fn pan(&mut self, delta: isize, cx: &mut Context<Self>) {
        self.pan_inner(delta);
        cx.notify();
    }

    fn pan_inner(&mut self, delta: isize) {
        let max_first = self.rows.saturating_sub(self.visible_rows) as isize;
        self.first_row = (self.first_row as isize + delta).clamp(0, max_first.max(0)) as usize;
    }

    /// Sets a cursor to `row` (clamped to the data).
    pub fn set_cursor(&mut self, cursor: GraphCursor, row: Option<usize>, cx: &mut Context<Self>) {
        self.set_cursor_inner(cursor, row);
        cx.notify();
    }

    fn set_cursor_inner(&mut self, cursor: GraphCursor, row: Option<usize>) {
        let row = row.map(|r| r.min(self.rows.saturating_sub(1)));
        let row = if self.rows == 0 { None } else { row };
        match cursor {
            GraphCursor::A => self.cursor_a = row,
            GraphCursor::B => self.cursor_b = row,
        }
    }

    /// Per-channel values at `row`: `(channel name, formatted value)`.
    pub fn cursor_readout(&self, row: usize) -> Vec<(String, String)> {
        self.channels
            .iter()
            .map(|ch| (ch.name.clone(), ch.formatted(row)))
            .collect()
    }

    /// Cursor distance `(abs rows, signed b - a)` when both cursors are set.
    pub fn cursor_delta(&self) -> Option<(usize, i64)> {
        let (a, b) = (self.cursor_a?, self.cursor_b?);
        Some((a.abs_diff(b), b as i64 - a as i64))
    }

    fn row_at_x(&self, x: f32, origin_x: f32, width: f32, label_w: f32) -> Option<usize> {
        if self.rows == 0 {
            return None;
        }
        let plot_w = (width - label_w).max(1.0);
        let rel = (x - origin_x - label_w) / plot_w;
        if !(0.0..=1.0).contains(&rel) {
            return None;
        }
        let row = self.first_row + (rel * self.visible_rows as f32).floor() as usize;
        Some(row.min(self.rows - 1))
    }

    fn on_mouse_down(&mut self, ev: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(handle) = &self.focus_handle {
            window.focus(handle, cx);
        }
        let bounds = *self.plot_bounds.borrow();
        let Some(bounds) = bounds else {
            return;
        };
        let y = ev.position.y.as_f32();
        if y < bounds.origin.y.as_f32()
            || y > bounds.origin.y.as_f32() + bounds.size.height.as_f32()
        {
            return;
        }
        let theme = Theme::of(cx).clone();
        let label_w = theme.layout.control * LABEL_WIDTH_CONTROLS;
        let Some(row) = self.row_at_x(
            ev.position.x.as_f32(),
            bounds.origin.x.as_f32(),
            bounds.size.width.as_f32(),
            label_w,
        ) else {
            return;
        };
        let cursor = if ev.button == MouseButton::Right {
            GraphCursor::B
        } else {
            GraphCursor::A
        };
        self.set_cursor_inner(cursor, Some(row));
        cx.notify();
    }

    fn on_key_down(&mut self, ev: &KeyDownEvent, _window: &mut Window, cx: &mut Context<Self>) {
        let key = ev.keystroke.key.as_str();
        let modifiers = ev.keystroke.modifiers;
        let ctrl = modifiers.control || modifiers.platform;
        match key {
            "escape" => {
                cx.stop_propagation();
                cx.emit(GraphViewEvent::Close);
            }
            "f1" => {
                cx.stop_propagation();
                self.fit_inner();
                cx.notify();
            }
            "=" | "+" | "add" if ctrl => {
                cx.stop_propagation();
                self.zoom_inner(0.5);
                cx.notify();
            }
            "-" | "subtract" if ctrl => {
                cx.stop_propagation();
                self.zoom_inner(2.0);
                cx.notify();
            }
            "left" => {
                cx.stop_propagation();
                self.pan_inner(-1);
                cx.notify();
            }
            "right" => {
                cx.stop_propagation();
                self.pan_inner(1);
                cx.notify();
            }
            _ => {}
        }
    }

    fn render_header(&self, theme: &Theme, cx: &mut Context<Self>) -> Div {
        let tokens = &theme.tokens;
        let lang = self.lang;
        let title = if self.title.is_empty() {
            t(lang, "graph.title").to_owned()
        } else {
            self.title.clone()
        };
        let subtitle = format!(
            "{} {} \u{00b7} {} {}",
            self.rows,
            t(lang, "graph.samples"),
            self.channels.len(),
            t(lang, "graph.channels")
        );
        let close = widgets::button(
            theme,
            "graph-close",
            t(lang, "view.close"),
            ButtonVariant::Ghost,
            ButtonSize::Sm,
            ControlState::new(),
            None,
        )
        .on_click(cx.listener(|_, _: &ClickEvent, _window, cx| {
            cx.emit(GraphViewEvent::Close);
        }));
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
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(tokens.ink)
                            .whitespace_nowrap()
                            .child(title),
                    )
                    .child(
                        div()
                            .font_family(theme.fonts.mono.clone())
                            .text_size(px(theme.sizes.xs))
                            .text_color(tokens.ink3)
                            .whitespace_nowrap()
                            .child(subtitle),
                    ),
            )
            .child(close)
    }

    fn render_toolbar(&self, theme: &Theme, cx: &mut Context<Self>) -> Div {
        let tokens = &theme.tokens;
        let lang = self.lang;
        let has_data = self.rows > 0 && !self.channels.is_empty();
        let state = if has_data {
            ControlState::new()
        } else {
            ControlState::disabled()
        };
        let fit = widgets::button(
            theme,
            "graph-fit",
            t(lang, "graph.fit"),
            ButtonVariant::Ghost,
            ButtonSize::Sm,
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
            "graph-zoom-in",
            t(lang, "graph.zoom_in"),
            ButtonVariant::Ghost,
            ButtonSize::Sm,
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
            "graph-zoom-out",
            t(lang, "graph.zoom_out"),
            ButtonVariant::Ghost,
            ButtonSize::Sm,
            state,
            None,
        );
        let zoom_out = if has_data {
            zoom_out.on_click(cx.listener(|this, _: &ClickEvent, _window, cx| this.zoom_out(cx)))
        } else {
            zoom_out
        };
        let trigger_channel_label = match self.trigger_channel.and_then(|i| self.channels.get(i)) {
            Some(ch) => format!("{}: {}", t(lang, "graph.trigger_channel"), ch.name),
            None => format!("{}: -", t(lang, "graph.trigger_channel")),
        };
        let trigger_channel = widgets::button(
            theme,
            "graph-trigger-channel",
            trigger_channel_label,
            ButtonVariant::Ghost,
            ButtonSize::Sm,
            state,
            None,
        );
        let trigger_channel = if has_data {
            trigger_channel.on_click(
                cx.listener(|this, _: &ClickEvent, _window, cx| this.cycle_trigger_channel(cx)),
            )
        } else {
            trigger_channel
        };
        let trigger_labels: Vec<SharedString> = EdgeTrigger::ALL
            .iter()
            .map(|m| SharedString::from(t(lang, m.label_key())))
            .collect();
        let this_mode = cx.entity();
        let trigger_mode = widgets::segmented_control(
            theme,
            "graph-trigger-mode",
            &trigger_labels,
            self.trigger_mode.index(),
            state,
            None,
            move |event: &SegmentSelected, _window, cx| {
                let mode = EdgeTrigger::from_index(event.0);
                this_mode.update(cx, |view, cx| view.set_trigger_mode(mode, cx));
            },
        );
        let cursor_text = match (self.cursor_a, self.cursor_b) {
            (Some(a), Some(b)) => format!(
                "A: #{}  B: #{}  {}: {}",
                a,
                b,
                t(lang, "graph.delta"),
                b as i64 - a as i64
            ),
            (Some(a), None) => format!("A: #{}", a),
            (None, Some(b)) => format!("B: #{}", b),
            (None, None) => t(lang, "graph.cursor_hint").to_owned(),
        };
        div()
            .flex()
            .flex_row()
            .flex_wrap()
            .items_center()
            .gap(px(space::S2))
            .px(px(space::S3))
            .py(px(space::S2))
            .bg(tokens.surface)
            .border_b_1()
            .border_color(tokens.line)
            .child(fit)
            .child(zoom_in)
            .child(zoom_out)
            .child(trigger_channel)
            .child(trigger_mode)
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.))
                    .font_family(theme.fonts.mono.clone())
                    .text_size(px(theme.sizes.xs))
                    .text_color(tokens.ink3)
                    .text_right()
                    .whitespace_nowrap()
                    .child(cursor_text),
            )
    }

    fn render_footer(&self, theme: &Theme) -> Div {
        let tokens = &theme.tokens;
        let lang = self.lang;
        let mut row = div()
            .flex()
            .flex_row()
            .flex_wrap()
            .items_center()
            .gap(px(space::S3))
            .px(px(space::S3))
            .py(px(space::S1))
            .bg(tokens.surface)
            .border_t_1()
            .border_color(tokens.line)
            .text_size(px(theme.sizes.xs))
            .text_color(tokens.ink2);
        if self.cursor_a.is_none() && self.cursor_b.is_none() {
            return row.child(
                div()
                    .text_color(tokens.ink3)
                    .child(t(lang, "graph.cursor_hint")),
            );
        }
        for ch in self.channels.iter().take(READOUT_CHANNEL_LIMIT) {
            let a = self
                .cursor_a
                .map(|r| ch.formatted(r))
                .unwrap_or_else(|| "-".into());
            let b = self
                .cursor_b
                .map(|r| ch.formatted(r))
                .unwrap_or_else(|| "-".into());
            row = row.child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(space::S1))
                    .font_family(theme.fonts.mono.clone())
                    .child(div().text_color(tokens.ink).child(ch.name.clone()))
                    .child(div().text_color(tokens.accent).child(format!("A={a}")))
                    .child(div().text_color(tokens.ok).child(format!("B={b}"))),
            );
        }
        if self.channels.len() > READOUT_CHANNEL_LIMIT {
            row = row.child(
                div()
                    .text_color(tokens.ink3)
                    .child(format!("+{}", self.channels.len() - READOUT_CHANNEL_LIMIT)),
            );
        }
        row
    }
}

struct GraphPaintData {
    channels: Vec<GraphChannel>,
    rows: usize,
    first_row: usize,
    visible_rows: usize,
    cursor_a: Option<usize>,
    cursor_b: Option<usize>,
    trigger_row: Option<usize>,
    channel_colors: Vec<Rgba>,
    bg: Rgba,
    line: Rgba,
    ink: Rgba,
    ink3: Rgba,
    accent: Rgba,
    ok: Rgba,
    warn: Rgba,
    wire_z: Rgba,
    font_ui: String,
    font_mono: String,
    label_w: f32,
    channel_h: f32,
    font_size: f32,
    small_size: f32,
}

#[derive(Clone, Copy)]
enum TextAnchor {
    Start,
    End,
}

impl Render for GraphView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = Theme::of(cx).clone();
        let (overlay_w, overlay_h) = skin::fit_overlay_size(
            window,
            theme.layout.palette_width * GRAPH_WIDTH_SCALE,
            theme.layout.row * GRAPH_HEIGHT_ROWS,
        );
        let tokens = &theme.tokens;
        let mut root = skin::glass_overlay(&theme)
            .flex()
            .flex_col()
            .w(px(overlay_w))
            .h(px(overlay_h))
            .overflow_hidden();
        if let Some(handle) = &self.focus_handle {
            root = root.track_focus(handle);
        }
        let root = root
            .on_key_down(cx.listener(Self::on_key_down))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::on_mouse_down))
            .on_mouse_down(MouseButton::Right, cx.listener(Self::on_mouse_down))
            .child(self.render_header(&theme, cx))
            .child(self.render_toolbar(&theme, cx));

        let entity = cx.entity();
        let plot_bounds = self.plot_bounds.clone();
        let label_w = theme.layout.control * LABEL_WIDTH_CONTROLS;
        let channel_h = theme.layout.row * CHANNEL_HEIGHT_ROWS;
        let font_ui = theme.fonts.ui.clone();
        let font_mono = theme.fonts.mono.clone();
        let font_size = theme.sizes.xs;
        let small_size = theme.sizes.xs;
        let palette = [
            tokens.wire_hi,
            tokens.bus,
            tokens.accent,
            tokens.ok,
            tokens.warn,
            tokens.info,
            tokens.wire_z,
            tokens.wire_x,
        ];
        let bg = tokens.bg;
        let line = tokens.line;
        let ink = tokens.ink;
        let ink3 = tokens.ink3;
        let accent = tokens.accent;
        let ok = tokens.ok;
        let warn = tokens.warn;
        let wire_z = tokens.wire_z;

        let prepaint =
            move |bounds: Bounds<Pixels>, _window: &mut Window, cx: &mut App| -> GraphPaintData {
                *plot_bounds.borrow_mut() = Some(bounds);
                let this = entity.read(cx);
                let channel_colors = (0..this.channels.len())
                    .map(|i| palette[i % palette.len()])
                    .collect();
                GraphPaintData {
                    channels: this.channels.clone(),
                    rows: this.rows,
                    first_row: this.first_row,
                    visible_rows: this.visible_rows.max(1),
                    cursor_a: this.cursor_a,
                    cursor_b: this.cursor_b,
                    trigger_row: this.trigger_row,
                    channel_colors,
                    bg,
                    line,
                    ink,
                    ink3,
                    accent,
                    ok,
                    warn,
                    wire_z,
                    font_ui: font_ui.clone(),
                    font_mono: font_mono.clone(),
                    label_w,
                    channel_h,
                    font_size,
                    small_size,
                }
            };
        let paint = move |bounds: Bounds<Pixels>,
                          data: GraphPaintData,
                          window: &mut Window,
                          cx: &mut App| {
            paint_graph(bounds, &data, window, cx);
        };

        let graph_area = if self.channels.is_empty() || self.rows == 0 {
            div()
                .flex_1()
                .min_h(px(0.))
                .flex()
                .items_center()
                .justify_center()
                .child(widgets::empty_state(
                    &theme,
                    t(self.lang, "graph.empty"),
                    None,
                ))
        } else {
            div()
                .relative()
                .flex_1()
                .min_h(px(0.))
                .overflow_hidden()
                .child(
                    canvas(prepaint, paint)
                        .absolute()
                        .top_0()
                        .left_0()
                        .size_full(),
                )
        };
        root.child(graph_area).child(self.render_footer(&theme))
    }
}

fn paint_line(window: &mut Window, x1: f32, y1: f32, x2: f32, y2: f32, color: Rgba, width: f32) {
    let mut pb =
        PathBuilder::stroke(px(width.max(0.5))).with_style(PathStyle::Stroke(StrokeOptions {
            line_width: width.max(0.5),
            line_cap: LineCap::Butt,
            line_join: LineJoin::Miter,
            miter_limit: 4.0,
        }));
    pb.move_to(point(px(x1), px(y1)));
    pb.line_to(point(px(x2), px(y2)));
    if let Ok(path) = pb.build() {
        window.paint_path(path, color);
    }
}

struct TextSpec<'a> {
    text: &'a str,
    x: f32,
    y: f32,
    size: f32,
    color: Rgba,
    font_name: &'a str,
    anchor: TextAnchor,
}

fn paint_text(window: &mut Window, cx: &mut App, spec: &TextSpec<'_>) {
    if spec.text.is_empty() {
        return;
    }
    let run = TextRun {
        len: spec.text.len(),
        font: font(spec.font_name.to_string()),
        color: spec.color.into(),
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    let line = window.text_system().shape_line(
        SharedString::from(spec.text.to_string()),
        px(spec.size),
        &[run],
        None,
    );
    let w = line.width().as_f32();
    let dx = match spec.anchor {
        TextAnchor::Start => 0.0,
        TextAnchor::End => -w,
    };
    let p = point(px(spec.x + dx), px(spec.y - spec.size * 0.85));
    let _ = line.paint(
        p,
        px(spec.size * 1.25),
        gpui::TextAlign::Left,
        None,
        window,
        cx,
    );
}

fn paint_graph(bounds: Bounds<Pixels>, data: &GraphPaintData, window: &mut Window, cx: &mut App) {
    let origin = bounds.origin;
    let w = bounds.size.width.as_f32();
    let h = bounds.size.height.as_f32();
    window.paint_quad(quad(
        bounds,
        px(0.),
        data.bg,
        px(0.),
        data.bg,
        BorderStyle::Solid,
    ));
    if data.channels.is_empty() || data.rows == 0 {
        return;
    }
    let label_w = data.label_w;
    let plot_left = origin.x.as_f32() + label_w;
    let plot_w = (w - label_w).max(1.0);
    let channel_h = data.channel_h;
    let total_h = (channel_h * data.channels.len() as f32).min(h);
    let visible_rows = data.visible_rows.max(1);
    let row_w = plot_w / visible_rows as f32;
    let stride = (visible_rows / MAX_DRAW_ROWS).max(1);
    let end = (data.first_row + visible_rows).min(data.rows);

    for (ci, ch) in data.channels.iter().enumerate() {
        let top = origin.y.as_f32() + ci as f32 * channel_h;
        if top > origin.y.as_f32() + h {
            break;
        }
        let bottom = top + channel_h;
        paint_line(
            window,
            origin.x.as_f32(),
            bottom,
            origin.x.as_f32() + w,
            bottom,
            data.line,
            1.0,
        );
        let color = data.channel_colors.get(ci).copied().unwrap_or(data.ink);
        let last_value = ch
            .values
            .get(end.saturating_sub(1))
            .map(|v| v.format())
            .unwrap_or_default();
        paint_text(
            window,
            cx,
            &TextSpec {
                text: &ch.name,
                x: origin.x.as_f32() + space::S2,
                y: top + channel_h * 0.5,
                size: data.font_size,
                color: data.ink,
                font_name: &data.font_ui,
                anchor: TextAnchor::Start,
            },
        );
        paint_text(
            window,
            cx,
            &TextSpec {
                text: &last_value,
                x: origin.x.as_f32() + label_w - space::S2,
                y: top + channel_h * 0.5,
                size: data.small_size,
                color: data.ink3,
                font_name: &data.font_mono,
                anchor: TextAnchor::End,
            },
        );

        let pad = channel_h * 0.2;
        let y_hi = top + pad;
        let y_lo = bottom - pad;
        let mut prev_y: Option<f32> = None;
        let mut prev_value: Option<DataValue> = None;
        let mut row = data.first_row;
        while row < end {
            let Some(value) = ch.values.get(row).copied() else {
                row += stride;
                continue;
            };
            let x0 = plot_left + (row - data.first_row) as f32 * row_w;
            let x1 = (x0 + row_w * stride as f32).min(plot_left + plot_w);
            let y = if ch.bits <= 1 {
                if value.is_high_z() {
                    (y_hi + y_lo) * 0.5
                } else if value.value() != 0 {
                    y_hi
                } else {
                    y_lo
                }
            } else {
                let max = ch.max.max(1) as f32;
                let frac = (value.value() as f32 / max).clamp(0.0, 1.0);
                y_lo - frac * (y_lo - y_hi)
            };
            let line_color = if value.is_high_z() {
                data.wire_z
            } else {
                color
            };
            if let Some(py) = prev_y
                && (py - y).abs() > 0.5
            {
                paint_line(window, x0, py, x0, y, line_color, 1.2);
            }
            paint_line(
                window,
                x0,
                y,
                x1,
                y,
                line_color,
                if ch.bits <= 1 { 1.8 } else { 2.4 },
            );
            let changed = prev_value
                .map(|p| p.value() != value.value() || p.kind() != value.kind())
                .unwrap_or(true);
            if ch.bits > 1 && row_w * stride as f32 >= 18.0 && changed {
                paint_text(
                    window,
                    cx,
                    &TextSpec {
                        text: &value.format(),
                        x: x0 + 2.0,
                        y: y - 4.0,
                        size: data.small_size,
                        color: data.ink3,
                        font_name: &data.font_mono,
                        anchor: TextAnchor::Start,
                    },
                );
            }
            prev_y = Some(y);
            prev_value = Some(value);
            row += stride;
        }
    }

    if let Some(trigger) = data.trigger_row
        && trigger >= data.first_row
        && trigger < data.first_row + visible_rows
    {
        let x = plot_left + (trigger - data.first_row) as f32 * row_w;
        paint_line(
            window,
            x,
            origin.y.as_f32(),
            x,
            origin.y.as_f32() + total_h,
            data.warn,
            1.4,
        );
        paint_text(
            window,
            cx,
            &TextSpec {
                text: "T",
                x: x + 3.0,
                y: origin.y.as_f32() + data.small_size,
                size: data.small_size,
                color: data.warn,
                font_name: &data.font_mono,
                anchor: TextAnchor::Start,
            },
        );
    }

    for (label, cursor, color) in [
        ("A", data.cursor_a, data.accent),
        ("B", data.cursor_b, data.ok),
    ] {
        if let Some(row) = cursor
            && row >= data.first_row
            && row < data.first_row + visible_rows
        {
            let x = plot_left + (row - data.first_row) as f32 * row_w;
            paint_line(
                window,
                x,
                origin.y.as_f32(),
                x,
                origin.y.as_f32() + total_h,
                color,
                1.2,
            );
            paint_text(
                window,
                cx,
                &TextSpec {
                    text: label,
                    x: x + 3.0,
                    y: origin.y.as_f32() + data.small_size,
                    size: data.small_size,
                    color,
                    font_name: &data.font_mono,
                    anchor: TextAnchor::Start,
                },
            );
        }
    }
}

impl GraphView {
    fn set_trigger_mode_inner(&mut self, mode: EdgeTrigger) {
        self.trigger_mode = mode;
        self.trigger_row = self.compute_trigger();
    }

    fn set_trigger_channel_inner(&mut self, channel: Option<usize>) {
        self.trigger_channel = channel.filter(|&i| i < self.channels.len());
        self.trigger_row = self.compute_trigger();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use digital_core::data::ValueFormat;

    fn table() -> (ValueTable, Vec<ColumnInfo>) {
        let mut table = ValueTable::new(vec!["clk".into(), "bus".into()]);
        table.add_values(&[DataValue::normal(0), DataValue::normal(0)], "");
        table.add_values(&[DataValue::normal(1), DataValue::normal(2)], "");
        table.add_values(&[DataValue::normal(0), DataValue::normal(4)], "");
        table.add_values(&[DataValue::normal(1), DataValue::normal(8)], "");
        let info = vec![
            ColumnInfo::new(Some(ValueFormat::Default), 1),
            ColumnInfo::new(Some(ValueFormat::Hex), 8),
        ];
        (table, info)
    }

    #[test]
    fn channels_from_table_and_trigger_detection() {
        let (table, info) = table();
        let channels = channels_from_table(&table, &info);
        assert_eq!(channels.len(), 2);
        assert_eq!(channels[0].name, "clk");
        assert_eq!(channels[0].bits, 1);
        assert_eq!(channels[0].max, 1);
        assert_eq!(channels[1].name, "bus");
        assert_eq!(channels[1].bits, 8);
        assert_eq!(channels[1].max, 8);
        assert_eq!(channels[0].formatted(1), "1");
        assert_eq!(channels[1].formatted(3), "8");

        assert_eq!(find_trigger(&channels[0], EdgeTrigger::Off), None);
        assert_eq!(find_trigger(&channels[0], EdgeTrigger::Rising), Some(1));
        assert_eq!(find_trigger(&channels[0], EdgeTrigger::Falling), Some(2));
        assert_eq!(find_trigger(&channels[0], EdgeTrigger::Both), Some(1));
        // The bus channel is non-zero from row 1 on: rising at row 1.
        assert_eq!(find_trigger(&channels[1], EdgeTrigger::Rising), Some(1));
    }

    #[test]
    fn scope_trigger_state_matches_java_semantics() {
        let mut state = ScopeTriggerState::new(EdgeTrigger::Rising);
        assert!(!state.observe(false));
        assert!(state.observe(true));
        assert!(state.take_triggered());
        assert!(!state.take_triggered());
        assert!(!state.observe(true));
        assert!(!state.observe(false));
        assert!(state.observe(true));

        let mut falling = ScopeTriggerState::new(EdgeTrigger::Falling);
        assert!(!falling.observe(true));
        assert!(falling.observe(false));
        let mut both = ScopeTriggerState::new(EdgeTrigger::Both);
        assert!(both.observe(true));
        assert!(both.observe(false));
        let mut off = ScopeTriggerState::new(EdgeTrigger::Off);
        assert!(!off.observe(true));
    }

    #[test]
    fn zoom_fit_pan_and_cursors() {
        let (table, info) = table();
        let channels = channels_from_table(&table, &info);
        let mut view = GraphView::new_inner(Language::En);
        view.apply_channels(channels, 4);
        assert_eq!(view.visible_range(), (0, 4));
        assert_eq!(view.trigger_channel(), Some(0));
        assert_eq!(view.trigger_row(), None);

        view.set_trigger_mode_inner(EdgeTrigger::Rising);
        assert_eq!(view.trigger_row(), Some(1));
        view.set_trigger_channel_inner(Some(1));
        assert_eq!(view.trigger_row(), Some(1));

        view.zoom_inner(0.5);
        assert_eq!(view.visible_rows, 4);
        view.zoom_inner(0.5);
        assert_eq!(view.visible_rows, 4);
        view.pan_inner(1);
        assert_eq!(view.first_row, 0);

        view.set_cursor_inner(GraphCursor::A, Some(1));
        view.set_cursor_inner(GraphCursor::B, Some(3));
        assert_eq!(view.cursor_a(), Some(1));
        assert_eq!(view.cursor_b(), Some(3));
        assert_eq!(view.cursor_delta(), Some((2, 2)));
        let readout = view.cursor_readout(3);
        assert_eq!(readout[0], ("clk".to_string(), "1".to_string()));
        assert_eq!(readout[1], ("bus".to_string(), "8".to_string()));
        view.set_cursor_inner(GraphCursor::A, Some(99));
        assert_eq!(view.cursor_a(), Some(3));

        view.fit_inner();
        assert_eq!(view.visible_range(), (0, 4));
    }

    #[test]
    fn row_at_x_maps_plot_coordinates() {
        let (table, info) = table();
        let channels = channels_from_table(&table, &info);
        let mut view = GraphView::new_inner(Language::En);
        view.apply_channels(channels, 4);
        view.visible_rows = 2;
        view.first_row = 1;
        // label width 100, plot width 200 -> 100 px per row.
        assert_eq!(view.row_at_x(100.0, 0.0, 300.0, 100.0), Some(1));
        assert_eq!(view.row_at_x(199.0, 0.0, 300.0, 100.0), Some(1));
        assert_eq!(view.row_at_x(200.0, 0.0, 300.0, 100.0), Some(2));
        assert_eq!(view.row_at_x(299.0, 0.0, 300.0, 100.0), Some(2));
        assert_eq!(view.row_at_x(50.0, 0.0, 300.0, 100.0), None);
        assert_eq!(view.row_at_x(350.0, 0.0, 300.0, 100.0), None);
    }
}
