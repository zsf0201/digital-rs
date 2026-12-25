//! Circuit analysis results view controller (ANALYSE-10 / ANALYSE-11 / SIM-09).
//!
//! Runs the speed test (`SpeedTest`), maximum path length
//! (`ModelAnalyser::calc_max_path_len`), dependency analysis
//! (`DependencyAnalyser`) and cycle detection (`CycleDetector`) on the
//! current circuit and displays the results.

use digital_analysis::{ModelAnalyser, SpeedTest, SpeedTestResult};
use digital_components::create_model_with_library;
use digital_formats::{CircuitData, Library};
use digital_ui::widgets::{self, ButtonSize, ButtonVariant, ControlState, SegmentSelected, space};
use digital_ui::{Language, Theme, format_placeholders, t};
use gpui::{
    App, ClickEvent, Context, Div, EventEmitter, FocusHandle, Focusable, FontWeight, KeyDownEvent,
    MouseButton, MouseDownEvent, Render, SharedString, Window, div, prelude::*, px,
};

use crate::skin;

/// Overlay width as a multiple of `layout.palette_width`.
const ANALYSIS_WIDTH_SCALE: f32 = 1.5;
/// Overlay height in `layout.row` units.
const ANALYSIS_HEIGHT_ROWS: f32 = 20.0;
/// Default speed-test duration in milliseconds (Java `SpeedTest` uses 1000 ms).
const SPEED_TEST_DURATION_MS: u64 = 1000;
/// Default speed-test loop counter (Java `SpeedTest.LOOPCOUNTER`).
const SPEED_TEST_LOOP_COUNTER: u32 = 10_000;
/// Output column width as a multiple of `layout.control`.
const OUTPUT_COLUMN_CONTROL_SCALE: f32 = 2.0;

/// One analysis available in the view.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AnalysisKind {
    SpeedTest,
    MaxPathLen,
    Dependency,
    Cycles,
}

impl AnalysisKind {
    pub const ALL: [AnalysisKind; 4] = [
        AnalysisKind::SpeedTest,
        AnalysisKind::MaxPathLen,
        AnalysisKind::Dependency,
        AnalysisKind::Cycles,
    ];

    pub fn index(self) -> usize {
        match self {
            AnalysisKind::SpeedTest => 0,
            AnalysisKind::MaxPathLen => 1,
            AnalysisKind::Dependency => 2,
            AnalysisKind::Cycles => 3,
        }
    }

    pub fn from_index(index: usize) -> Option<Self> {
        Self::ALL.get(index).copied()
    }

    pub fn label_key(self) -> &'static str {
        match self {
            AnalysisKind::SpeedTest => "analysis.speed_test",
            AnalysisKind::MaxPathLen => "analysis.max_path",
            AnalysisKind::Dependency => "analysis.dependency",
            AnalysisKind::Cycles => "analysis.cycles",
        }
    }
}

/// One output row of the dependency analysis.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DependencyRow {
    pub output: String,
    pub inputs: Vec<String>,
}

/// Result of `DependencyAnalyser` for the current circuit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DependencyReport {
    pub inputs: Vec<String>,
    pub outputs: Vec<String>,
    pub rows: Vec<DependencyRow>,
    pub required_steps: u64,
}

/// Events emitted by [`AnalysisView`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AnalysisViewEvent {
    Close,
    Toast(String),
    /// Emitted when an analysis run starts.
    Run(AnalysisKind),
}

/// Circuit analysis results view.
pub struct AnalysisView {
    circuit: Option<CircuitData>,
    library: Library,
    lang: Language,
    active: AnalysisKind,
    speed_result: Option<SpeedTestResult>,
    speed_error: Option<String>,
    max_path_len: Option<usize>,
    max_path_error: Option<String>,
    dependency_report: Option<DependencyReport>,
    dependency_error: Option<String>,
    cycle_result: Option<Result<(), String>>,
    error: Option<String>,
    focus_handle: Option<FocusHandle>,
}

impl EventEmitter<AnalysisViewEvent> for AnalysisView {}

impl Focusable for AnalysisView {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.focus_handle
            .clone()
            .unwrap_or_else(|| cx.focus_handle())
    }
}

impl AnalysisView {
    /// Creates an empty analysis view.
    pub fn new(lang: Language, cx: &mut Context<Self>) -> Self {
        let mut view = Self::new_inner(lang);
        view.focus_handle = Some(cx.focus_handle());
        view
    }

    /// Creates an analysis view bound to `circuit` and `library`.
    pub fn from_circuit(
        circuit: CircuitData,
        library: Library,
        lang: Language,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut view = Self::from_circuit_inner(circuit, library, lang);
        view.focus_handle = Some(cx.focus_handle());
        view
    }

    /// Updates the UI language.
    pub fn set_language(&mut self, lang: Language, cx: &mut Context<Self>) {
        self.lang = lang;
        cx.notify();
    }

    /// Replaces the circuit to analyse and clears previous results.
    pub fn set_circuit(&mut self, circuit: CircuitData, library: Library, cx: &mut Context<Self>) {
        self.circuit = Some(circuit);
        self.library = library;
        self.clear_results_inner();
        cx.notify();
    }

    pub fn circuit(&self) -> Option<&CircuitData> {
        self.circuit.as_ref()
    }

    pub fn library(&self) -> &Library {
        &self.library
    }

    pub fn active(&self) -> AnalysisKind {
        self.active
    }

    pub fn set_active(&mut self, kind: AnalysisKind, cx: &mut Context<Self>) {
        if self.active != kind {
            self.active = kind;
            cx.notify();
        }
    }

    pub fn speed_result(&self) -> Option<SpeedTestResult> {
        self.speed_result
    }

    pub fn speed_error(&self) -> Option<&str> {
        self.speed_error.as_deref()
    }

    pub fn max_path_len(&self) -> Option<usize> {
        self.max_path_len
    }

    pub fn max_path_error(&self) -> Option<&str> {
        self.max_path_error.as_deref()
    }

    pub fn dependency_report(&self) -> Option<&DependencyReport> {
        self.dependency_report.as_ref()
    }

    pub fn dependency_error(&self) -> Option<&str> {
        self.dependency_error.as_deref()
    }

    pub fn cycle_result(&self) -> Option<&Result<(), String>> {
        self.cycle_result.as_ref()
    }

    pub fn cycle_error(&self) -> Option<&str> {
        match &self.cycle_result {
            Some(Err(message)) => Some(message.as_str()),
            _ => None,
        }
    }

    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    /// Clears all stored results.
    pub fn clear_results(&mut self, cx: &mut Context<Self>) {
        self.clear_results_inner();
        cx.notify();
    }

    /// Runs one analysis and emits [`AnalysisViewEvent::Run`] plus a toast.
    pub fn run(&mut self, kind: AnalysisKind, cx: &mut Context<Self>) {
        self.run_inner(kind, SPEED_TEST_DURATION_MS, SPEED_TEST_LOOP_COUNTER, cx);
    }

    pub fn run_speed_test(&mut self, cx: &mut Context<Self>) {
        self.run(AnalysisKind::SpeedTest, cx);
    }

    pub fn run_max_path_len(&mut self, cx: &mut Context<Self>) {
        self.run(AnalysisKind::MaxPathLen, cx);
    }

    pub fn run_dependency(&mut self, cx: &mut Context<Self>) {
        self.run(AnalysisKind::Dependency, cx);
    }

    pub fn run_cycles(&mut self, cx: &mut Context<Self>) {
        self.run(AnalysisKind::Cycles, cx);
    }

    /// Runs every analysis in order and emits a single completion toast.
    pub fn run_all(&mut self, cx: &mut Context<Self>) {
        self.error = None;
        for kind in AnalysisKind::ALL {
            cx.emit(AnalysisViewEvent::Run(kind));
            match kind {
                AnalysisKind::SpeedTest => {
                    let _ =
                        self.run_speed_test_inner(SPEED_TEST_DURATION_MS, SPEED_TEST_LOOP_COUNTER);
                }
                AnalysisKind::MaxPathLen => {
                    let _ = self.run_max_path_inner();
                }
                AnalysisKind::Dependency => {
                    let _ = self.run_dependency_inner();
                }
                AnalysisKind::Cycles => {
                    let _ = self.run_cycles_inner();
                }
            }
        }
        self.error = self
            .speed_error
            .clone()
            .or_else(|| self.max_path_error.clone())
            .or_else(|| self.dependency_error.clone())
            .or_else(|| self.cycle_error().map(str::to_string));
        cx.emit(AnalysisViewEvent::Toast(
            t(self.lang, "analysis.done").to_string(),
        ));
        cx.notify();
    }

    fn new_inner(lang: Language) -> Self {
        Self {
            circuit: None,
            library: Library::empty(),
            lang,
            active: AnalysisKind::SpeedTest,
            speed_result: None,
            speed_error: None,
            max_path_len: None,
            max_path_error: None,
            dependency_report: None,
            dependency_error: None,
            cycle_result: None,
            error: None,
            focus_handle: None,
        }
    }

    fn from_circuit_inner(circuit: CircuitData, library: Library, lang: Language) -> Self {
        let mut view = Self::new_inner(lang);
        view.circuit = Some(circuit);
        view.library = library;
        view
    }

    fn clear_results_inner(&mut self) {
        self.speed_result = None;
        self.speed_error = None;
        self.max_path_len = None;
        self.max_path_error = None;
        self.dependency_report = None;
        self.dependency_error = None;
        self.cycle_result = None;
        self.error = None;
    }

    fn run_inner(
        &mut self,
        kind: AnalysisKind,
        duration_ms: u64,
        loop_counter: u32,
        cx: &mut Context<Self>,
    ) {
        self.active = kind;
        self.error = None;
        cx.emit(AnalysisViewEvent::Run(kind));
        match kind {
            AnalysisKind::SpeedTest => match self.run_speed_test_inner(duration_ms, loop_counter) {
                Ok(result) => {
                    let khz = format_frequency_khz(result.frequency);
                    let message =
                        format_placeholders(t(self.lang, "analysis.speed_result"), &[&khz]);
                    cx.emit(AnalysisViewEvent::Toast(message));
                }
                Err(err) => {
                    self.error = Some(err.clone());
                    cx.emit(AnalysisViewEvent::Toast(format!(
                        "{}: {err}",
                        t(self.lang, "analysis.error")
                    )));
                }
            },
            AnalysisKind::MaxPathLen => match self.run_max_path_inner() {
                Ok(depth) => {
                    let depth_text = depth.to_string();
                    let message = format_placeholders(
                        t(self.lang, "analysis.max_path_result"),
                        &[&depth_text],
                    );
                    cx.emit(AnalysisViewEvent::Toast(message));
                }
                Err(err) => {
                    self.error = Some(err.clone());
                    cx.emit(AnalysisViewEvent::Toast(format!(
                        "{}: {err}",
                        t(self.lang, "analysis.error")
                    )));
                }
            },
            AnalysisKind::Dependency => match self.run_dependency_inner() {
                Ok(_) => {
                    cx.emit(AnalysisViewEvent::Toast(
                        t(self.lang, "analysis.dependency_done").to_string(),
                    ));
                }
                Err(err) => {
                    self.error = Some(err.clone());
                    cx.emit(AnalysisViewEvent::Toast(format!(
                        "{}: {err}",
                        t(self.lang, "analysis.error")
                    )));
                }
            },
            AnalysisKind::Cycles => match self.run_cycles_inner() {
                Ok(()) => {
                    cx.emit(AnalysisViewEvent::Toast(
                        t(self.lang, "analysis.no_cycles").to_string(),
                    ));
                }
                Err(err) => {
                    self.error = Some(err.clone());
                    cx.emit(AnalysisViewEvent::Toast(format!(
                        "{}: {err}",
                        t(self.lang, "analysis.cycles_found")
                    )));
                }
            },
        }
        cx.notify();
    }

    fn run_speed_test_inner(
        &mut self,
        duration_ms: u64,
        loop_counter: u32,
    ) -> Result<SpeedTestResult, String> {
        self.speed_result = None;
        self.speed_error = None;
        let result = (|| -> Result<SpeedTestResult, String> {
            let circuit = self
                .circuit
                .as_ref()
                .ok_or_else(|| t(self.lang, "analysis.no_circuit").to_string())?;
            let mut model =
                create_model_with_library(circuit, &self.library).map_err(|e| e.message)?;
            let mut test = SpeedTest::new(&mut model);
            test.calculate_for(duration_ms, loop_counter)
                .map_err(|e| e.message)
        })();
        match result {
            Ok(result) => {
                self.speed_result = Some(result);
                Ok(result)
            }
            Err(err) => {
                self.speed_error = Some(err.clone());
                Err(err)
            }
        }
    }

    fn run_max_path_inner(&mut self) -> Result<usize, String> {
        self.max_path_len = None;
        self.max_path_error = None;
        let result = (|| -> Result<usize, String> {
            let circuit = self
                .circuit
                .as_ref()
                .ok_or_else(|| t(self.lang, "analysis.no_circuit").to_string())?;
            let analyser = ModelAnalyser::new(circuit, &self.library).map_err(|e| e.message)?;
            analyser.calc_max_path_len().map_err(|e| e.message)
        })();
        match result {
            Ok(depth) => {
                self.max_path_len = Some(depth);
                Ok(depth)
            }
            Err(err) => {
                self.max_path_error = Some(err.clone());
                Err(err)
            }
        }
    }

    fn run_dependency_inner(&mut self) -> Result<DependencyReport, String> {
        self.dependency_report = None;
        self.dependency_error = None;
        let result = (|| -> Result<DependencyReport, String> {
            let circuit = self
                .circuit
                .as_ref()
                .ok_or_else(|| t(self.lang, "analysis.no_circuit").to_string())?;
            let analyser = ModelAnalyser::new(circuit, &self.library).map_err(|e| e.message)?;
            let da = analyser.dependency_analyser();
            let input_pairs: Vec<_> = analyser
                .inputs()
                .iter()
                .map(|signal| (signal.id, signal.name.clone()))
                .collect();
            let output_pairs: Vec<_> = analyser
                .outputs()
                .iter()
                .map(|signal| (signal.id, ()))
                .collect();
            let rows: Vec<DependencyRow> = analyser
                .outputs()
                .iter()
                .map(|output| DependencyRow {
                    output: output.name.clone(),
                    inputs: da.get_inputs(output.id, &input_pairs),
                })
                .collect();
            let safe = rows.iter().all(|row| row.inputs.len() < 64);
            let required_steps = if safe {
                da.get_required_steps(&output_pairs)
            } else {
                rows.iter().fold(0u64, |acc, row| {
                    let add = if row.inputs.len() >= 64 {
                        u64::MAX
                    } else {
                        1u64 << row.inputs.len()
                    };
                    acc.saturating_add(add)
                })
            };
            Ok(DependencyReport {
                inputs: analyser
                    .inputs()
                    .iter()
                    .map(|signal| signal.name.clone())
                    .collect(),
                outputs: analyser
                    .outputs()
                    .iter()
                    .map(|signal| signal.name.clone())
                    .collect(),
                rows,
                required_steps,
            })
        })();
        match result {
            Ok(report) => {
                self.dependency_report = Some(report.clone());
                Ok(report)
            }
            Err(err) => {
                self.dependency_error = Some(err.clone());
                Err(err)
            }
        }
    }

    fn run_cycles_inner(&mut self) -> Result<(), String> {
        self.cycle_result = None;
        let result = (|| -> Result<(), String> {
            let circuit = self
                .circuit
                .as_ref()
                .ok_or_else(|| t(self.lang, "analysis.no_circuit").to_string())?;
            let analyser = ModelAnalyser::new(circuit, &self.library).map_err(|e| e.message)?;
            analyser.check_for_cycles().map_err(|e| e.message)
        })();
        match &result {
            Ok(()) => self.cycle_result = Some(Ok(())),
            Err(err) => self.cycle_result = Some(Err(err.clone())),
        }
        result
    }

    fn on_key_down(&mut self, ev: &KeyDownEvent, _window: &mut Window, cx: &mut Context<Self>) {
        if ev.keystroke.key == "escape" {
            cx.emit(AnalysisViewEvent::Close);
            cx.stop_propagation();
        }
    }

    fn render_active_panel(&self, theme: &Theme, lang: Language) -> Div {
        match self.active {
            AnalysisKind::SpeedTest => self.render_speed_panel(theme, lang),
            AnalysisKind::MaxPathLen => self.render_max_path_panel(theme, lang),
            AnalysisKind::Dependency => self.render_dependency_panel(theme, lang),
            AnalysisKind::Cycles => self.render_cycles_panel(theme, lang),
        }
    }

    fn render_speed_panel(&self, theme: &Theme, lang: Language) -> Div {
        let tokens = &theme.tokens;
        if let Some(err) = &self.speed_error {
            return error_line(theme, err);
        }
        let Some(result) = self.speed_result else {
            return hint_line(theme, t(lang, "analysis.speed_hint"));
        };
        let khz = format_frequency_khz(result.frequency);
        let headline = format_placeholders(t(lang, "analysis.speed_result"), &[&khz]);
        let time = format_placeholders(
            t(lang, "analysis.speed_time_value"),
            &[&format!("{:.3}", result.time_seconds)],
        );
        let body = div()
            .flex()
            .flex_col()
            .gap(px(space::S2))
            .child(
                div()
                    .font_family(theme.fonts.mono.clone())
                    .text_size(px(theme.sizes.xl))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(tokens.accent)
                    .child(headline),
            )
            .child(value_row(
                theme,
                t(lang, "analysis.speed_cycles"),
                &result.cycles.to_string(),
            ))
            .child(value_row(theme, t(lang, "analysis.speed_time"), &time))
            .child(value_row(
                theme,
                t(lang, "analysis.speed_hz"),
                &format!("{:.0}", result.frequency),
            ));
        result_card(theme, t(lang, "analysis.speed_test"), body)
    }

    fn render_max_path_panel(&self, theme: &Theme, lang: Language) -> Div {
        if let Some(err) = &self.max_path_error {
            return error_line(theme, err);
        }
        let Some(depth) = self.max_path_len else {
            return hint_line(theme, t(lang, "analysis.max_path_hint"));
        };
        let depth_text = depth.to_string();
        let headline = format_placeholders(t(lang, "analysis.max_path_result"), &[&depth_text]);
        let body = div().flex().flex_col().gap(px(space::S2)).child(
            div()
                .font_family(theme.fonts.mono.clone())
                .text_size(px(theme.sizes.xl))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(theme.tokens.accent)
                .child(headline),
        );
        result_card(theme, t(lang, "analysis.max_path"), body)
    }

    fn render_dependency_panel(&self, theme: &Theme, lang: Language) -> Div {
        let tokens = &theme.tokens;
        if let Some(err) = &self.dependency_error {
            return error_line(theme, err);
        }
        let Some(report) = &self.dependency_report else {
            return hint_line(theme, t(lang, "analysis.dependency_hint"));
        };
        let mut body = div()
            .flex()
            .flex_col()
            .gap(px(space::S2))
            .child(value_row(
                theme,
                t(lang, "analysis.dependency_inputs_count"),
                &report.inputs.len().to_string(),
            ))
            .child(value_row(
                theme,
                t(lang, "analysis.dependency_outputs_count"),
                &report.outputs.len().to_string(),
            ))
            .child(value_row(
                theme,
                t(lang, "analysis.dependency_steps"),
                &report.required_steps.to_string(),
            ));
        let mut table = div()
            .flex()
            .flex_col()
            .border_1()
            .border_color(tokens.line)
            .rounded(px(theme.radii.sm))
            .overflow_hidden();
        table = table.child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(space::S2))
                .px(px(space::S2))
                .py(px(space::S1))
                .bg(tokens.surface)
                .border_b_1()
                .border_color(tokens.line)
                .text_size(px(theme.sizes.xs))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(tokens.ink2)
                .child(
                    div()
                        .w(px(theme.layout.control * OUTPUT_COLUMN_CONTROL_SCALE))
                        .child(t(lang, "analysis.dependency_output")),
                )
                .child(div().flex_1().child(t(lang, "analysis.dependency_inputs"))),
        );
        for row in &report.rows {
            let inputs = if row.inputs.is_empty() {
                t(lang, "analysis.dependency_none").to_string()
            } else {
                row.inputs.join(", ")
            };
            table = table.child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(space::S2))
                    .px(px(space::S2))
                    .py(px(space::S1))
                    .border_b_1()
                    .border_color(tokens.line)
                    .child(
                        div()
                            .w(px(theme.layout.control * OUTPUT_COLUMN_CONTROL_SCALE))
                            .font_family(theme.fonts.mono.clone())
                            .text_size(px(theme.sizes.xs))
                            .text_color(tokens.ink)
                            .child(row.output.clone()),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.))
                            .font_family(theme.fonts.mono.clone())
                            .text_size(px(theme.sizes.xs))
                            .text_color(if row.inputs.is_empty() {
                                tokens.ink3
                            } else {
                                tokens.ink2
                            })
                            .child(inputs),
                    ),
            );
        }
        body = body.child(table);
        result_card(theme, t(lang, "analysis.dependency"), body)
    }

    fn render_cycles_panel(&self, theme: &Theme, lang: Language) -> Div {
        let tokens = &theme.tokens;
        match &self.cycle_result {
            None => hint_line(theme, t(lang, "analysis.cycles_hint")),
            Some(Ok(())) => {
                let body = div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(space::S2))
                    .child(
                        div()
                            .text_size(px(theme.sizes.lg))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(tokens.ok)
                            .child("\u{2713}"),
                    )
                    .child(
                        div()
                            .text_size(px(theme.sizes.sm))
                            .text_color(tokens.ink)
                            .child(t(lang, "analysis.no_cycles")),
                    );
                result_card(theme, t(lang, "analysis.cycles"), body)
            }
            Some(Err(message)) => {
                let body = div()
                    .flex()
                    .flex_col()
                    .gap(px(space::S2))
                    .child(
                        div()
                            .text_size(px(theme.sizes.sm))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(tokens.err)
                            .child(t(lang, "analysis.cycles_found")),
                    )
                    .child(
                        div()
                            .font_family(theme.fonts.mono.clone())
                            .text_size(px(theme.sizes.xs))
                            .text_color(tokens.err)
                            .child(message.clone()),
                    );
                result_card(theme, t(lang, "analysis.cycles"), body)
            }
        }
    }
}

/// Formats a frequency in Hz as kHz with one decimal (Java
/// `DecimalFormat("0.0")` on `frequency / 1000`).
pub fn format_frequency_khz(frequency: f64) -> String {
    format!("{:.1}", frequency / 1000.0)
}

/// Formats a duration in seconds with millisecond precision.
pub fn format_seconds(seconds: f64) -> String {
    format!("{seconds:.3}")
}

fn result_card(theme: &Theme, title: &str, body: Div) -> Div {
    let tokens = &theme.tokens;
    div()
        .flex()
        .flex_col()
        .gap(px(space::S2))
        .p(px(space::S3))
        .bg(tokens.raised)
        .border_1()
        .border_color(tokens.line)
        .rounded(px(theme.radii.md))
        .child(
            div()
                .text_size(px(theme.sizes.xs))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(tokens.ink2)
                .child(title.to_string()),
        )
        .child(body)
}

fn hint_line(theme: &Theme, text: &str) -> Div {
    div()
        .text_size(px(theme.sizes.sm))
        .text_color(theme.tokens.ink3)
        .child(text.to_string())
}

fn error_line(theme: &Theme, text: &str) -> Div {
    let tokens = &theme.tokens;
    div()
        .flex()
        .flex_row()
        .items_start()
        .gap(px(space::S2))
        .p(px(space::S3))
        .bg(tokens.raised)
        .border_1()
        .border_color(tokens.err)
        .rounded(px(theme.radii.md))
        .text_size(px(theme.sizes.sm))
        .text_color(tokens.err)
        .child(text.to_string())
}

fn value_row(theme: &Theme, label: &str, value: &str) -> Div {
    let tokens = &theme.tokens;
    div()
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .gap(px(space::S3))
        .child(
            div()
                .text_size(px(theme.sizes.xs))
                .text_color(tokens.ink3)
                .child(label.to_string()),
        )
        .child(
            div()
                .font_family(theme.fonts.mono.clone())
                .text_size(px(theme.sizes.sm))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(tokens.ink)
                .child(value.to_string()),
        )
}

impl Render for AnalysisView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = Theme::of(cx).clone();
        let (overlay_w, overlay_h) = skin::fit_overlay_size(
            window,
            theme.layout.palette_width * ANALYSIS_WIDTH_SCALE,
            theme.layout.row * ANALYSIS_HEIGHT_ROWS,
        );
        let tokens = &theme.tokens;
        let lang = self.lang;

        let close = widgets::button(
            &theme,
            "analysis-close",
            t(lang, "view.close"),
            ButtonVariant::Ghost,
            ButtonSize::Sm,
            ControlState::new(),
            None,
        )
        .on_click(cx.listener(|_, _: &ClickEvent, _window, cx| {
            cx.emit(AnalysisViewEvent::Close);
        }));

        let subtitle = match &self.circuit {
            Some(circuit) => format!(
                "{} {} \u{00b7} {} {}",
                circuit.elements.len(),
                t(lang, "analysis.elements"),
                circuit.wires.len(),
                t(lang, "analysis.wires")
            ),
            None => t(lang, "analysis.no_circuit").to_string(),
        };
        let header = div()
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
                    .child(
                        div()
                            .text_size(px(theme.sizes.sm))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(tokens.ink)
                            .child(t(lang, "analysis.title")),
                    )
                    .child(
                        div()
                            .font_family(theme.fonts.mono.clone())
                            .text_size(px(theme.sizes.xs))
                            .text_color(tokens.ink3)
                            .child(subtitle),
                    ),
            )
            .child(close);

        let tab_labels: Vec<SharedString> = AnalysisKind::ALL
            .iter()
            .map(|kind| SharedString::from(t(lang, kind.label_key())))
            .collect();
        let this_tabs = cx.entity();
        let tabs = widgets::segmented_control(
            &theme,
            "analysis-tabs",
            &tab_labels,
            self.active.index(),
            ControlState::new(),
            None,
            move |event: &SegmentSelected, _window, cx| {
                if let Some(kind) = AnalysisKind::from_index(event.0) {
                    this_tabs.update(cx, |view, cx| view.set_active(kind, cx));
                }
            },
        );

        let has_circuit = self.circuit.is_some();
        let run_state = ControlState::new().with_disabled(!has_circuit);
        let run = widgets::button(
            &theme,
            "analysis-run",
            t(lang, "analysis.run"),
            ButtonVariant::Primary,
            ButtonSize::Sm,
            run_state,
            None,
        );
        let run = if has_circuit {
            run.on_click(cx.listener(|this, _: &ClickEvent, _window, cx| {
                let kind = this.active;
                this.run(kind, cx);
            }))
        } else {
            run
        };
        let run_all = widgets::button(
            &theme,
            "analysis-run-all",
            t(lang, "analysis.run_all"),
            ButtonVariant::Secondary,
            ButtonSize::Sm,
            run_state,
            None,
        );
        let run_all = if has_circuit {
            run_all.on_click(cx.listener(|this, _: &ClickEvent, _window, cx| this.run_all(cx)))
        } else {
            run_all
        };
        let clear = widgets::button(
            &theme,
            "analysis-clear",
            t(lang, "analysis.clear"),
            ButtonVariant::Ghost,
            ButtonSize::Sm,
            ControlState::new(),
            None,
        )
        .on_click(cx.listener(|this, _: &ClickEvent, _window, cx| this.clear_results(cx)));

        let toolbar = div()
            .flex()
            .flex_row()
            .flex_wrap()
            .items_center()
            .gap(px(space::S2))
            .px(px(space::S3))
            .py(px(space::S1))
            .bg(tokens.surface)
            .border_b_1()
            .border_color(tokens.line)
            .child(tabs)
            .child(div().flex_1())
            .child(run)
            .child(run_all)
            .child(clear);

        let content = div()
            .id("analysis-content")
            .flex()
            .flex_col()
            .flex_1()
            .min_h(px(0.))
            .overflow_y_scroll()
            .gap(px(space::S3))
            .p(px(space::S3))
            .child(self.render_active_panel(&theme, lang));

        let mut root = skin::glass_overlay(&theme)
            .flex()
            .flex_col()
            .w(px(overlay_w))
            .h(px(overlay_h))
            .overflow_hidden();
        if let Some(handle) = &self.focus_handle {
            root = root.track_focus(handle);
        }
        root.on_key_down(cx.listener(Self::on_key_down))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _: &MouseDownEvent, window, cx| {
                    if let Some(handle) = &this.focus_handle {
                        window.focus(handle, cx);
                    }
                }),
            )
            .child(header)
            .child(toolbar)
            .child(content)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use digital_analysis::builder::CircuitBuilder;
    use digital_analysis::expression::Expression;
    use digital_components::pins::element_pins;
    use digital_core::attrs::{AttrValue, Attrs};
    use digital_formats::dig::DigFile;
    use digital_formats::{DigElement, DigWire};
    use std::path::PathBuf;

    fn analyze_dir() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../digital-analysis/tests/resources/analyze")
    }

    fn load(name: &str) -> (CircuitData, Library) {
        let dir = analyze_dir();
        let file = DigFile::read(&dir.join(name)).unwrap();
        (file.circuit(), Library::scan(&dir))
    }

    fn pin_pos(pins: &[digital_components::pins::ElemPin], name: &str) -> (i64, i64) {
        pins.iter().find(|p| p.name == name).unwrap().pos
    }

    fn cycle_circuit() -> CircuitData {
        let mut in_attrs = Attrs::new();
        in_attrs.insert("Label", AttrValue::text("A"));
        let in_el = DigElement {
            element_name: "In".to_string(),
            attributes: in_attrs,
            pos: (0, 0),
        };
        let mut and_attrs = Attrs::new();
        and_attrs.insert("Inputs", AttrValue::text("2"));
        let and_el = DigElement {
            element_name: "And".to_string(),
            attributes: and_attrs,
            pos: (200, 0),
        };
        let mut out_attrs = Attrs::new();
        out_attrs.insert("Label", AttrValue::text("Y"));
        let out_el = DigElement {
            element_name: "Out".to_string(),
            attributes: out_attrs,
            pos: (400, 0),
        };
        let in_pins = element_pins(&in_el).unwrap();
        let and_pins = element_pins(&and_el).unwrap();
        let out_pins = element_pins(&out_el).unwrap();
        let a_out = in_pins[0].pos;
        let in1 = pin_pos(&and_pins, "In_1");
        let in2 = pin_pos(&and_pins, "In_2");
        let and_out = pin_pos(&and_pins, "out");
        let y_in = out_pins[0].pos;
        CircuitData {
            version: "1".to_string(),
            attributes: Attrs::new(),
            elements: vec![in_el, and_el, out_el],
            wires: vec![
                DigWire { p1: a_out, p2: in1 },
                DigWire {
                    p1: and_out,
                    p2: y_in,
                },
                DigWire {
                    p1: and_out,
                    p2: in2,
                },
            ],
            origin: None,
        }
    }

    #[test]
    fn speed_test_runs_on_clocked_circuit() {
        let (circuit, library) = load("analyzeTestDFF.dig");
        let mut view = AnalysisView::from_circuit_inner(circuit, library, Language::En);
        let result = view.run_speed_test_inner(20, 100).unwrap();
        assert!(result.cycles > 0);
        assert!(result.time_seconds > 0.0);
        assert!(result.frequency > 0.0);
        assert_eq!(view.speed_result(), Some(result));
        assert!(view.speed_error().is_none());
    }

    #[test]
    fn speed_test_reports_missing_clock() {
        let (circuit, library) = load("analyzeTest.dig");
        let mut view = AnalysisView::from_circuit_inner(circuit, library, Language::En);
        let err = view.run_speed_test_inner(10, 10).unwrap_err();
        assert_eq!("No clock found in logic", err);
        assert_eq!(view.speed_error(), Some("No clock found in logic"));
        assert!(view.speed_result().is_none());
    }

    #[test]
    fn max_path_len_matches_analyser() {
        let (circuit, library) = load("analyzeTest.dig");
        let mut view = AnalysisView::from_circuit_inner(circuit, library, Language::En);
        assert_eq!(view.run_max_path_inner().unwrap(), 3);
        assert_eq!(view.max_path_len(), Some(3));
        assert!(view.max_path_error().is_none());
    }

    #[test]
    fn dependency_report_lists_inputs_and_steps() {
        let (circuit, library) = load("analyzeBacktrack.dig");
        let mut view = AnalysisView::from_circuit_inner(circuit, library, Language::En);
        let report = view.run_dependency_inner().unwrap();
        assert_eq!(report.required_steps, 20);
        let row = |name: &str| {
            report
                .rows
                .iter()
                .find(|row| row.output == name)
                .unwrap_or_else(|| panic!("missing output {name}"))
        };
        assert_eq!(row("1Y").inputs, vec!["1A", "1B"]);
        assert_eq!(row("2Y").inputs, vec!["2A", "2B"]);
        assert_eq!(row("3Y").inputs, vec!["3A", "3B"]);
        assert_eq!(row("4Y").inputs, vec!["4A", "4B", "4C"]);
        assert_eq!(view.dependency_report(), Some(&report));
        assert!(view.dependency_error().is_none());
    }

    #[test]
    fn cycle_detection_reports_ok_and_cycles() {
        let (circuit, library) = load("analyzeTest.dig");
        let mut view = AnalysisView::from_circuit_inner(circuit, library, Language::En);
        assert_eq!(view.run_cycles_inner(), Ok(()));
        assert_eq!(view.cycle_result(), Some(&Ok(())));
        assert!(view.cycle_error().is_none());

        let mut view =
            AnalysisView::from_circuit_inner(cycle_circuit(), Library::empty(), Language::En);
        let err = view.run_cycles_inner().unwrap_err();
        assert_eq!(
            "The circuit contains cycles. It's not possible to analyze such a circuit.",
            err
        );
        assert_eq!(view.cycle_error(), Some(err.as_str()));
    }

    #[test]
    fn missing_circuit_reports_error() {
        let mut view = AnalysisView::new_inner(Language::En);
        assert!(view.run_speed_test_inner(10, 10).is_err());
        assert!(view.run_max_path_inner().is_err());
        assert!(view.run_dependency_inner().is_err());
        assert!(view.run_cycles_inner().is_err());
        let expected = t(view.lang, "analysis.no_circuit");
        assert_eq!(view.speed_error(), Some(expected));
        assert_eq!(view.max_path_error(), Some(expected));
        assert_eq!(view.dependency_error(), Some(expected));
        assert_eq!(view.cycle_error(), Some(expected));
    }

    #[test]
    fn clear_results_and_active_defaults() {
        let (circuit, library) = load("analyzeTest.dig");
        let mut view =
            AnalysisView::from_circuit_inner(circuit.clone(), library.clone(), Language::En);
        assert_eq!(view.active(), AnalysisKind::SpeedTest);
        assert_eq!(view.run_max_path_inner().unwrap(), 3);
        assert_eq!(view.max_path_len(), Some(3));
        view.active = AnalysisKind::Dependency;
        assert_eq!(view.active(), AnalysisKind::Dependency);
        view.circuit = Some(circuit);
        view.library = library;
        view.clear_results_inner();
        assert!(view.max_path_len().is_none());
        assert!(view.speed_result().is_none());
        assert!(view.dependency_report().is_none());
        assert!(view.cycle_result().is_none());
    }

    #[test]
    fn frequency_and_seconds_formatting() {
        assert_eq!(format_frequency_khz(12_345.0), "12.3");
        assert_eq!(format_frequency_khz(1_000.0), "1.0");
        assert_eq!(format_frequency_khz(0.0), "0.0");
        assert_eq!(format_seconds(1.23456), "1.235");
        assert_eq!(format_seconds(0.0), "0.000");
    }

    #[test]
    fn builder_circuit_can_be_analysed() {
        let mut builder = CircuitBuilder::new();
        let a = Expression::variable("a");
        let b = Expression::variable("b");
        let y = Expression::and([a, b]).unwrap();
        builder.add_combinatorial("y", y).unwrap();
        let circuit = builder.create_circuit().unwrap();
        let mut view = AnalysisView::from_circuit_inner(circuit, Library::empty(), Language::En);
        assert_eq!(view.run_max_path_inner().unwrap(), 1);
        let report = view.run_dependency_inner().unwrap();
        assert_eq!(report.rows.len(), 1);
        assert_eq!(report.rows[0].output, "y");
        assert_eq!(report.rows[0].inputs, vec!["a", "b"]);
        assert_eq!(report.required_steps, 4);
        assert_eq!(view.run_cycles_inner(), Ok(()));
    }
}
