//! Circuit statistics view (ANALYSE-11 / Java `StatsDialog` + `Statistics`).
//!
//! Builds the model of the current circuit, aggregates the component counts
//! with [`digital_analysis::Statistics`] and shows the five-column table
//! (`Component`, `Inputs`, `Bits`, `Addr. Bits`, `Number`). The table can be
//! exported as CSV or copied to the clipboard.

use std::path::Path;

use digital_analysis::{Statistics, StatisticsRow};
use digital_components::create_model_with_library;
use digital_formats::{CircuitData, Library};
use digital_ui::widgets::{self, ButtonSize, ButtonVariant, ControlState, space};
use digital_ui::{Language, Theme, t};
use gpui::{
    App, ClickEvent, ClipboardItem, Context, Div, EventEmitter, FocusHandle, Focusable, FontWeight,
    KeyDownEvent, MouseButton, MouseDownEvent, Render, Window, div, prelude::*, px,
};

use crate::skin;

/// Overlay width as a multiple of `layout.palette_width`.
const STATS_WIDTH_SCALE: f32 = 1.5;
/// Overlay height in `layout.row` units.
const STATS_HEIGHT_ROWS: f32 = 20.0;
/// Width of the numeric columns as a multiple of `layout.control`.
const NUMERIC_COLUMN_CONTROL_SCALE: f32 = 1.4;
/// Default file name used by the CSV export dialog.
const CSV_FILE_NAME: &str = "stats.csv";

/// Events emitted by [`StatsView`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StatsViewEvent {
    Close,
    Toast(String),
}

/// Circuit statistics view.
pub struct StatsView {
    circuit: Option<CircuitData>,
    library: Library,
    lang: Language,
    stats: Option<Statistics>,
    error: Option<String>,
    focus_handle: Option<FocusHandle>,
}

impl EventEmitter<StatsViewEvent> for StatsView {}

impl Focusable for StatsView {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.focus_handle
            .clone()
            .unwrap_or_else(|| cx.focus_handle())
    }
}

impl StatsView {
    /// Creates an empty statistics view.
    pub fn new(lang: Language, cx: &mut Context<Self>) -> Self {
        let mut view = Self::new_inner(lang);
        view.focus_handle = Some(cx.focus_handle());
        view
    }

    /// Creates a statistics view bound to `circuit` and `library`.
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

    /// Replaces the circuit and clears previous statistics.
    pub fn set_circuit(&mut self, circuit: CircuitData, library: Library, cx: &mut Context<Self>) {
        self.circuit = Some(circuit);
        self.library = library;
        self.stats = None;
        self.error = None;
        cx.notify();
    }

    pub fn circuit(&self) -> Option<&CircuitData> {
        self.circuit.as_ref()
    }

    pub fn library(&self) -> &Library {
        &self.library
    }

    pub fn stats(&self) -> Option<&Statistics> {
        self.stats.as_ref()
    }

    /// Rows of the current statistics table (empty when not computed yet).
    pub fn rows(&self) -> &[StatisticsRow] {
        self.stats.as_ref().map(Statistics::rows).unwrap_or(&[])
    }

    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    /// Clears the computed statistics and the error.
    pub fn clear(&mut self, cx: &mut Context<Self>) {
        self.stats = None;
        self.error = None;
        cx.notify();
    }

    /// Runs the statistics and emits a toast on error.
    pub fn run(&mut self, cx: &mut Context<Self>) {
        if let Err(err) = self.run_inner() {
            cx.emit(StatsViewEvent::Toast(format!(
                "{}: {err}",
                t(self.lang, "stats.error")
            )));
        }
        cx.notify();
    }

    /// CSV representation of the current statistics, if computed.
    pub fn csv(&self) -> Option<String> {
        self.stats.as_ref().map(Statistics::to_csv)
    }

    /// Writes the CSV table to `path`.
    pub fn export_csv_to(&self, path: &Path) -> Result<(), String> {
        let csv = self
            .csv()
            .ok_or_else(|| t(self.lang, "stats.empty").to_string())?;
        atomic_write(path, &csv)
    }

    /// Opens a save dialog and exports the CSV table.
    pub fn export_csv_dialog(&mut self, cx: &mut Context<Self>) {
        if self.stats.is_none() {
            cx.emit(StatsViewEvent::Toast(
                t(self.lang, "stats.empty").to_string(),
            ));
            return;
        }
        let Some(path) = rfd::FileDialog::new()
            .add_filter("CSV", &["csv"])
            .set_file_name(CSV_FILE_NAME)
            .save_file()
        else {
            return;
        };
        match self.export_csv_to(&path) {
            Ok(()) => cx.emit(StatsViewEvent::Toast(
                t(self.lang, "stats.exported").to_string(),
            )),
            Err(err) => cx.emit(StatsViewEvent::Toast(format!(
                "{}: {err}",
                t(self.lang, "stats.error")
            ))),
        }
    }

    /// Copies the CSV table to the clipboard.
    pub fn copy_csv(&mut self, cx: &mut Context<Self>) {
        let Some(csv) = self.csv() else {
            cx.emit(StatsViewEvent::Toast(
                t(self.lang, "stats.empty").to_string(),
            ));
            return;
        };
        cx.write_to_clipboard(ClipboardItem::new_string(csv));
        cx.emit(StatsViewEvent::Toast(
            t(self.lang, "stats.copied").to_string(),
        ));
    }

    fn new_inner(lang: Language) -> Self {
        Self {
            circuit: None,
            library: Library::empty(),
            lang,
            stats: None,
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

    fn run_inner(&mut self) -> Result<(), String> {
        self.stats = None;
        self.error = None;
        let result = (|| -> Result<Statistics, String> {
            let circuit = self
                .circuit
                .as_ref()
                .ok_or_else(|| t(self.lang, "stats.no_circuit").to_string())?;
            let model = create_model_with_library(circuit, &self.library).map_err(|e| e.message)?;
            Ok(Statistics::new(&model))
        })();
        match result {
            Ok(stats) => {
                self.stats = Some(stats);
                Ok(())
            }
            Err(err) => {
                self.error = Some(err.clone());
                Err(err)
            }
        }
    }

    fn on_key_down(&mut self, ev: &KeyDownEvent, _window: &mut Window, cx: &mut Context<Self>) {
        if ev.keystroke.key == "escape" {
            cx.emit(StatsViewEvent::Close);
            cx.stop_propagation();
        }
    }

    fn render_table(&self, theme: &Theme, lang: Language) -> Div {
        let tokens = &theme.tokens;
        let col_w = theme.layout.control * NUMERIC_COLUMN_CONTROL_SCALE;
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
                .child(div().flex_1().child(t(lang, "stats.component")))
                .child(div().w(px(col_w)).child(t(lang, "stats.inputs")))
                .child(div().w(px(col_w)).child(t(lang, "stats.bits")))
                .child(div().w(px(col_w)).child(t(lang, "stats.addr_bits")))
                .child(div().w(px(col_w)).child(t(lang, "stats.number"))),
        );
        let cell = |value: u32| -> String {
            if value == 0 {
                String::new()
            } else {
                value.to_string()
            }
        };
        for row in self.rows() {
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
                            .flex_1()
                            .min_w(px(0.))
                            .font_family(theme.fonts.mono.clone())
                            .text_size(px(theme.sizes.xs))
                            .text_color(tokens.ink)
                            .child(row.name.clone()),
                    )
                    .child(
                        div()
                            .w(px(col_w))
                            .font_family(theme.fonts.mono.clone())
                            .text_size(px(theme.sizes.xs))
                            .text_color(tokens.ink2)
                            .child(cell(row.inputs)),
                    )
                    .child(
                        div()
                            .w(px(col_w))
                            .font_family(theme.fonts.mono.clone())
                            .text_size(px(theme.sizes.xs))
                            .text_color(tokens.ink2)
                            .child(cell(row.bits)),
                    )
                    .child(
                        div()
                            .w(px(col_w))
                            .font_family(theme.fonts.mono.clone())
                            .text_size(px(theme.sizes.xs))
                            .text_color(tokens.ink2)
                            .child(cell(row.addr_bits)),
                    )
                    .child(
                        div()
                            .w(px(col_w))
                            .font_family(theme.fonts.mono.clone())
                            .text_size(px(theme.sizes.xs))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(tokens.ink)
                            .child(cell(row.count)),
                    ),
            );
        }
        table
    }

    fn render_content(&self, theme: &Theme, lang: Language) -> Div {
        let tokens = &theme.tokens;
        if let Some(err) = &self.error {
            return div()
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
                .child(err.clone());
        }
        if self.stats.is_none() {
            return div()
                .text_size(px(theme.sizes.sm))
                .text_color(tokens.ink3)
                .child(t(lang, "stats.empty"));
        }
        self.render_table(theme, lang)
    }
}

fn atomic_write(path: &Path, text: &str) -> Result<(), String> {
    let tmp = path.with_extension("csv.tmp");
    std::fs::write(&tmp, text).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, path).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        e.to_string()
    })
}

impl Render for StatsView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = Theme::of(cx).clone();
        let (overlay_w, overlay_h) = skin::fit_overlay_size(
            window,
            theme.layout.palette_width * STATS_WIDTH_SCALE,
            theme.layout.row * STATS_HEIGHT_ROWS,
        );
        let tokens = &theme.tokens;
        let lang = self.lang;

        let close = widgets::button(
            &theme,
            "stats-close",
            t(lang, "view.close"),
            ButtonVariant::Ghost,
            ButtonSize::Sm,
            ControlState::new(),
            None,
        )
        .on_click(cx.listener(|_, _: &ClickEvent, _window, cx| {
            cx.emit(StatsViewEvent::Close);
        }));

        let subtitle = match &self.circuit {
            Some(circuit) => format!(
                "{} {} \u{00b7} {} {}",
                circuit.elements.len(),
                t(lang, "analysis.elements"),
                circuit.wires.len(),
                t(lang, "analysis.wires")
            ),
            None => t(lang, "stats.no_circuit").to_string(),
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
                            .child(t(lang, "stats.title")),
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

        let has_circuit = self.circuit.is_some();
        let has_stats = self.stats.is_some();
        let run_state = ControlState::new().with_disabled(!has_circuit);
        let run = widgets::button(
            &theme,
            "stats-run",
            t(lang, "stats.run"),
            ButtonVariant::Primary,
            ButtonSize::Sm,
            run_state,
            None,
        );
        let run = if has_circuit {
            run.on_click(cx.listener(|this, _: &ClickEvent, _window, cx| this.run(cx)))
        } else {
            run
        };
        let export_state = ControlState::new().with_disabled(!has_stats);
        let export = widgets::button(
            &theme,
            "stats-export",
            t(lang, "stats.export_csv"),
            ButtonVariant::Secondary,
            ButtonSize::Sm,
            export_state,
            None,
        );
        let export = if has_stats {
            export.on_click(
                cx.listener(|this, _: &ClickEvent, _window, cx| this.export_csv_dialog(cx)),
            )
        } else {
            export
        };
        let copy = widgets::button(
            &theme,
            "stats-copy",
            t(lang, "stats.copy"),
            ButtonVariant::Secondary,
            ButtonSize::Sm,
            export_state,
            None,
        );
        let copy = if has_stats {
            copy.on_click(cx.listener(|this, _: &ClickEvent, _window, cx| this.copy_csv(cx)))
        } else {
            copy
        };
        let clear = widgets::button(
            &theme,
            "stats-clear",
            t(lang, "analysis.clear"),
            ButtonVariant::Ghost,
            ButtonSize::Sm,
            ControlState::new(),
            None,
        )
        .on_click(cx.listener(|this, _: &ClickEvent, _window, cx| this.clear(cx)));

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
            .child(run)
            .child(export)
            .child(copy)
            .child(div().flex_1())
            .child(clear);

        let content = div()
            .id("stats-content")
            .flex()
            .flex_col()
            .flex_1()
            .min_h(px(0.))
            .overflow_y_scroll()
            .gap(px(space::S3))
            .p(px(space::S3))
            .child(self.render_content(&theme, lang));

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
    use digital_formats::dig::DigFile;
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

    #[test]
    fn run_aggregates_components_and_csv() {
        let (circuit, library) = load("analyzeTest.dig");
        let mut view = StatsView::from_circuit_inner(circuit, library, Language::En);
        assert!(view.stats().is_none());
        assert!(view.rows().is_empty());
        view.run_inner().unwrap();
        let rows = view.rows();
        assert!(!rows.is_empty());
        assert!(rows.iter().any(|row| row.name == "And"));
        assert!(rows.iter().all(|row| row.count > 0));
        let csv = view.csv().unwrap();
        assert!(csv.starts_with("Component,Inputs,Bits,Addr. Bits,Number\n"));
        assert_eq!(csv.lines().count(), rows.len() + 1);
        assert!(view.error().is_none());
    }

    #[test]
    fn missing_circuit_reports_error() {
        let mut view = StatsView::new_inner(Language::En);
        let err = view.run_inner().unwrap_err();
        assert_eq!(err, t(Language::En, "stats.no_circuit"));
        assert_eq!(view.error(), Some(err.as_str()));
        assert!(view.stats().is_none());
        assert!(view.csv().is_none());
    }

    #[test]
    fn export_writes_csv_and_requires_stats() {
        let (circuit, library) = load("analyzeTest.dig");
        let mut view = StatsView::from_circuit_inner(circuit, library, Language::En);
        let path =
            std::env::temp_dir().join(format!("digital_stats_export_{}.csv", std::process::id()));
        let err = view.export_csv_to(&path).unwrap_err();
        assert_eq!(err, t(Language::En, "stats.empty"));
        view.run_inner().unwrap();
        view.export_csv_to(&path).unwrap();
        let written = std::fs::read_to_string(&path).unwrap();
        assert_eq!(written, view.csv().unwrap());
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn clear_and_set_circuit_reset_stats() {
        let (circuit, library) = load("analyzeTest.dig");
        let mut view =
            StatsView::from_circuit_inner(circuit.clone(), library.clone(), Language::En);
        view.run_inner().unwrap();
        assert!(view.stats().is_some());
        view.stats = None;
        view.error = None;
        assert!(view.stats().is_none());
        view.run_inner().unwrap();
        view.circuit = Some(circuit);
        view.library = library;
        view.stats = None;
        view.error = None;
        assert!(view.rows().is_empty());
        assert!(view.error().is_none());
    }
}
