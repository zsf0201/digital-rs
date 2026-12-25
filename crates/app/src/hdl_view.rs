//! HDL export view controller (HDL-01/02/03/09).
//!
//! Shows the generated VHDL / Verilog source for a circuit, lets the user
//! switch language (regenerating from the stored circuit + library), copy the
//! code to the clipboard and save the file together with its test benches.

use std::path::{Path, PathBuf};
use std::rc::Rc;

use digital_formats::{CircuitData, Library};
use digital_ui::views::hdl::{
    HdlHandlers, HdlLabels, HdlLanguage, HdlProps, LineClicked, line_count, render_with_handlers,
};
use digital_ui::widgets::{self, ButtonSize, ButtonVariant, ControlState, SegmentSelected, space};
use digital_ui::{Language, Theme, t};
use gpui::{ClickEvent, Context, EventEmitter, Render, Window, div, prelude::*, px};

use crate::skin;

/// Overlay width as a multiple of `layout.palette_width`.
const HDL_WIDTH_SCALE: f32 = 1.8;
/// Overlay maximum height in `layout.row` units.
const HDL_HEIGHT_ROWS: f32 = 24.0;

/// Events emitted by [`HdlView`].
pub enum HdlViewEvent {
    Close,
    Toast(String),
}

/// HDL export view.
pub struct HdlView {
    source: String,
    language: HdlLanguage,
    circuit: Option<CircuitData>,
    library: Option<Library>,
    lang: Language,
    highlight_line: Option<usize>,
    error_lines: Vec<usize>,
    saved_path: Option<PathBuf>,
}

impl EventEmitter<HdlViewEvent> for HdlView {}

impl HdlView {
    /// Creates an empty HDL view defaulting to VHDL.
    pub fn new(lang: Language, _cx: &mut Context<Self>) -> Self {
        Self::new_inner(lang)
    }

    /// Replaces the displayed source and language without touching the stored
    /// circuit.
    pub fn set_source(&mut self, source: String, language: HdlLanguage, cx: &mut Context<Self>) {
        self.set_source_inner(source, language);
        cx.notify();
    }

    /// Current HDL source text.
    pub fn source(&self) -> &str {
        &self.source
    }

    /// Current HDL dialect.
    pub fn language(&self) -> HdlLanguage {
        self.language
    }

    /// Updates the UI language.
    pub fn set_language(&mut self, lang: Language, cx: &mut Context<Self>) {
        self.lang = lang;
        cx.notify();
    }

    /// Stores the circuit and library used to regenerate the source when the
    /// language is switched, and regenerates the source immediately.
    pub fn set_circuit(&mut self, circuit: CircuitData, library: Library, cx: &mut Context<Self>) {
        if let Err(err) = self.set_circuit_inner(circuit, library) {
            cx.emit(HdlViewEvent::Toast(format!(
                "{}: {err}",
                t(self.lang, "hdl.error")
            )));
        }
        cx.notify();
    }

    /// Optional highlighted line (0-based).
    pub fn highlight_line(&self) -> Option<usize> {
        self.highlight_line
    }

    /// Sets the highlighted line (0-based).
    pub fn set_highlight_line(&mut self, line: Option<usize>, cx: &mut Context<Self>) {
        self.highlight_line = line;
        cx.notify();
    }

    /// Lines flagged as errors (0-based).
    pub fn error_lines(&self) -> &[usize] {
        &self.error_lines
    }

    /// Sets the error lines (0-based).
    pub fn set_error_lines(&mut self, lines: Vec<usize>, cx: &mut Context<Self>) {
        self.error_lines = lines;
        cx.notify();
    }

    /// Writes the HDL file and its test benches to `path`.
    pub fn save_to(&mut self, path: &Path, cx: &mut Context<Self>) -> Result<Vec<PathBuf>, String> {
        let result = self.save_to_inner(path);
        cx.notify();
        result
    }

    /// Last path written by [`Self::save_to`], if any.
    pub fn saved_path(&self) -> Option<&Path> {
        self.saved_path.as_deref()
    }

    fn new_inner(lang: Language) -> Self {
        Self {
            source: String::new(),
            language: HdlLanguage::Vhdl,
            circuit: None,
            library: None,
            lang,
            highlight_line: None,
            error_lines: Vec::new(),
            saved_path: None,
        }
    }

    fn set_source_inner(&mut self, source: String, language: HdlLanguage) {
        self.source = source;
        self.language = language;
        self.highlight_line = None;
        self.error_lines.clear();
    }

    fn regenerate_inner(&mut self) -> Result<(), String> {
        if self.circuit.is_none() || self.library.is_none() {
            self.source.clear();
            return Err(t(self.lang, "hdl.empty").to_string());
        }
        let result = {
            let circuit = self.circuit.as_ref().expect("checked above");
            let library = self.library.as_ref().expect("checked above");
            match self.language {
                HdlLanguage::Vhdl => digital_hdl::export_vhdl(circuit, library),
                HdlLanguage::Verilog => digital_hdl::export_verilog(circuit, library),
                HdlLanguage::Generic => return Ok(()),
            }
        };
        match result {
            Ok(source) => {
                self.source = source;
                self.highlight_line = None;
                self.error_lines.clear();
                Ok(())
            }
            Err(err) => {
                self.source.clear();
                Err(err.to_string())
            }
        }
    }

    fn switch_language_inner(&mut self, language: HdlLanguage) -> Result<(), String> {
        if self.language == language {
            return Ok(());
        }
        self.language = language;
        self.regenerate_inner()
    }

    fn switch_language(&mut self, language: HdlLanguage, cx: &mut Context<Self>) {
        if self.language == language {
            return;
        }
        if let Err(err) = self.switch_language_inner(language) {
            let message = if self.circuit.is_none() || self.library.is_none() {
                t(self.lang, "hdl.empty").to_string()
            } else {
                format!("{}: {err}", t(self.lang, "hdl.error"))
            };
            cx.emit(HdlViewEvent::Toast(message));
        }
        cx.notify();
    }

    fn set_circuit_inner(&mut self, circuit: CircuitData, library: Library) -> Result<(), String> {
        self.circuit = Some(circuit);
        self.library = Some(library);
        self.regenerate_inner()
    }

    fn save_to_inner(&mut self, path: &Path) -> Result<Vec<PathBuf>, String> {
        if self.circuit.is_none() || self.library.is_none() {
            return Err(t(self.lang, "hdl.empty").to_string());
        }
        let result = {
            let circuit = self.circuit.as_ref().expect("checked above");
            let library = self.library.as_ref().expect("checked above");
            match self.language {
                HdlLanguage::Vhdl => digital_hdl::write_vhdl(circuit, library, path),
                HdlLanguage::Verilog => digital_hdl::write_verilog(circuit, library, path),
                HdlLanguage::Generic => return Err(t(self.lang, "hdl.empty").to_string()),
            }
        };
        match result {
            Ok(benches) => {
                self.saved_path = Some(path.to_path_buf());
                Ok(benches)
            }
            Err(err) => Err(err.to_string()),
        }
    }

    fn save_dialog(&mut self, cx: &mut Context<Self>) {
        if self.circuit.is_none() {
            cx.emit(HdlViewEvent::Toast(t(self.lang, "hdl.empty").to_string()));
            return;
        }
        let (filter_name, extensions, default_name): (&str, &[&str], &str) = match self.language {
            HdlLanguage::Verilog => ("Verilog", &["v"], "circuit.v"),
            _ => ("VHDL", &["vhdl", "vhd"], "circuit.vhdl"),
        };
        let Some(path) = rfd::FileDialog::new()
            .add_filter(filter_name, extensions)
            .set_file_name(default_name)
            .save_file()
        else {
            return;
        };
        match self.save_to_inner(&path) {
            Ok(_) => cx.emit(HdlViewEvent::Toast(t(self.lang, "hdl.saved").to_string())),
            Err(err) => cx.emit(HdlViewEvent::Toast(format!(
                "{}: {err}",
                t(self.lang, "hdl.error")
            ))),
        }
        cx.notify();
    }

    fn copy_action(&mut self, cx: &mut Context<Self>) {
        if self.source.is_empty() {
            cx.emit(HdlViewEvent::Toast(t(self.lang, "hdl.empty").to_string()));
            return;
        }
        cx.write_to_clipboard(gpui::ClipboardItem::new_string(self.source.clone()));
        cx.emit(HdlViewEvent::Toast(t(self.lang, "hdl.copied").to_string()));
    }
}

impl Render for HdlView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = Theme::of(cx).clone();
        let tokens = &theme.tokens;
        let lang = self.lang;

        let selected_language = match self.language {
            HdlLanguage::Verilog => 1,
            _ => 0,
        };
        let language_labels = [
            gpui::SharedString::from(t(lang, "hdl.vhdl")),
            gpui::SharedString::from(t(lang, "hdl.verilog")),
        ];
        let this = cx.entity();
        let language_control = widgets::segmented_control(
            &theme,
            "hdl-language",
            &language_labels,
            selected_language,
            ControlState::new(),
            None,
            move |event: &SegmentSelected, _window, cx| {
                let language = if event.0 == 0 {
                    HdlLanguage::Vhdl
                } else {
                    HdlLanguage::Verilog
                };
                this.update(cx, |view, cx| view.switch_language(language, cx));
            },
        );

        let save = widgets::button(
            &theme,
            "hdl-save",
            t(lang, "hdl.save"),
            ButtonVariant::Primary,
            ButtonSize::Sm,
            ControlState::new(),
            None,
        )
        .on_click(cx.listener(|this, _: &ClickEvent, _window, cx| this.save_dialog(cx)));
        let copy = widgets::button(
            &theme,
            "hdl-copy",
            t(lang, "hdl.copy"),
            ButtonVariant::Secondary,
            ButtonSize::Sm,
            ControlState::new(),
            None,
        )
        .on_click(cx.listener(|this, _: &ClickEvent, _window, cx| this.copy_action(cx)));
        let close = widgets::button(
            &theme,
            "hdl-close",
            t(lang, "view.close"),
            ButtonVariant::Ghost,
            ButtonSize::Sm,
            ControlState::new(),
            None,
        )
        .on_click(cx.listener(|_, _: &ClickEvent, _window, cx| {
            cx.emit(HdlViewEvent::Close);
        }));

        let subtitle = format!(
            "{} \u{00b7} {} {}",
            self.language.label(),
            line_count(&self.source),
            t(lang, "hdl.lines")
        );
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
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(tokens.ink)
                            .child(t(lang, "hdl.title")),
                    )
                    .child(
                        div()
                            .font_family(theme.fonts.mono.clone())
                            .text_size(px(theme.sizes.xs))
                            .text_color(tokens.ink3)
                            .child(subtitle),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(space::S2))
                    .child(language_control)
                    .child(save)
                    .child(copy)
                    .child(close),
            );

        let mut labels = HdlLabels::from_lang(lang);
        labels.empty = t(lang, "hdl.empty").to_owned();
        labels.lines = t(lang, "hdl.lines").to_owned();
        labels.copy = t(lang, "hdl.copy").to_owned();
        let props = HdlProps {
            id: "hdl-view".to_owned(),
            source: self.source.clone(),
            language: self.language,
            first_line: 1,
            highlight_line: self.highlight_line,
            error_lines: self.error_lines.clone(),
            visible_lines: None,
            labels,
            show_header: true,
        };
        let this = cx.entity();
        let handlers = HdlHandlers {
            on_line: Some(Rc::new(move |event: &LineClicked, _window, cx| {
                let index = event.index;
                this.update(cx, |view, cx| {
                    view.highlight_line = Some(index);
                    cx.notify();
                });
            })),
        };
        let code = div()
            .flex_1()
            .min_h(px(0.))
            .rounded(px(theme.radii.md))
            .border_1()
            .border_color(tokens.line)
            .overflow_hidden()
            .child(render_with_handlers(&theme, &props, handlers));

        skin::glass_overlay(&theme)
            .flex()
            .flex_col()
            .w(px(theme.layout.palette_width * HDL_WIDTH_SCALE))
            .h(px(theme.layout.row * HDL_HEIGHT_ROWS))
            .overflow_hidden()
            .child(header)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h(px(0.))
                    .p(px(space::S3))
                    .child(code),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    struct TempDirGuard(PathBuf);

    impl TempDirGuard {
        fn new(tag: &str) -> Self {
            let stamp = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0);
            let dir = std::env::temp_dir().join(format!(
                "digital-rs-hdl-{tag}-{}-{stamp}",
                std::process::id()
            ));
            std::fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }
    }

    impl Drop for TempDirGuard {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn full_adder() -> CircuitData {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("digital-hdl")
            .join("tests")
            .join("data")
            .join("FullAdder.dig");
        digital_formats::DigFile::read(&path).unwrap().circuit()
    }

    #[test]
    fn new_view_defaults_to_empty_vhdl() {
        let view = HdlView::new_inner(Language::En);
        assert!(view.source().is_empty());
        assert_eq!(view.language(), HdlLanguage::Vhdl);
        assert!(view.highlight_line().is_none());
        assert!(view.error_lines().is_empty());
    }

    #[test]
    fn set_source_updates_source_and_language() {
        let mut view = HdlView::new_inner(Language::En);
        view.set_source_inner("module top; endmodule".to_string(), HdlLanguage::Verilog);
        assert_eq!(view.source(), "module top; endmodule");
        assert_eq!(view.language(), HdlLanguage::Verilog);
        view.set_source_inner("entity top is end entity;".to_string(), HdlLanguage::Vhdl);
        assert_eq!(view.language(), HdlLanguage::Vhdl);
        assert!(view.source().contains("entity"));
    }

    #[test]
    fn regenerate_without_circuit_clears_source_and_errors() {
        let mut view = HdlView::new_inner(Language::En);
        view.set_source_inner("stale".to_string(), HdlLanguage::Vhdl);
        assert!(view.regenerate_inner().is_err());
        assert!(view.source().is_empty());
        assert!(view.switch_language_inner(HdlLanguage::Verilog).is_err());
        assert_eq!(view.language(), HdlLanguage::Verilog);
        assert!(view.source().is_empty());
        assert!(view.save_to_inner(Path::new("unused.vhdl")).is_err());
    }

    #[test]
    fn circuit_regenerates_on_language_switch() {
        let mut view = HdlView::new_inner(Language::En);
        view.set_circuit_inner(full_adder(), Library::empty())
            .unwrap();
        assert_eq!(view.language(), HdlLanguage::Vhdl);
        assert!(view.source().contains("entity"), "{}", view.source());
        assert!(view.source().contains("architecture"));

        view.switch_language_inner(HdlLanguage::Verilog).unwrap();
        assert_eq!(view.language(), HdlLanguage::Verilog);
        assert!(view.source().contains("module"), "{}", view.source());
        assert!(view.source().contains("endmodule"));

        view.switch_language_inner(HdlLanguage::Vhdl).unwrap();
        assert!(view.source().contains("entity"));
    }

    #[test]
    fn save_writes_main_file_and_testbench() {
        let dir = TempDirGuard::new("save");
        let mut view = HdlView::new_inner(Language::En);
        view.set_circuit_inner(full_adder(), Library::empty())
            .unwrap();

        let vhdl_path = dir.0.join("FullAdder.vhdl");
        let benches = view.save_to_inner(&vhdl_path).unwrap();
        assert!(vhdl_path.exists());
        let text = std::fs::read_to_string(&vhdl_path).unwrap();
        assert!(text.contains("entity"));
        assert!(!benches.is_empty());
        for bench in &benches {
            assert!(bench.exists());
        }

        view.switch_language_inner(HdlLanguage::Verilog).unwrap();
        let verilog_path = dir.0.join("FullAdder.v");
        let benches = view.save_to_inner(&verilog_path).unwrap();
        assert!(verilog_path.exists());
        let text = std::fs::read_to_string(&verilog_path).unwrap();
        assert!(text.contains("module"));
        assert!(!benches.is_empty());
    }

    #[test]
    fn empty_circuit_does_not_panic() {
        let mut view = HdlView::new_inner(Language::En);
        let circuit = CircuitData {
            version: "1".to_string(),
            attributes: Default::default(),
            elements: Vec::new(),
            wires: Vec::new(),
            origin: None,
        };
        let result = view.set_circuit_inner(circuit, Library::empty());
        if result.is_err() {
            assert!(view.source().is_empty());
        }
    }
}
