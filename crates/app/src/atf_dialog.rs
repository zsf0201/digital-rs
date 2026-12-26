//! ATF150x export dialog (ANALYSE-09 / EXT-03).
//!
//! Generates the CUPL / CHN / PL / TT2 files for an ATF1502/1504/1508 device
//! from a truth table, invokes the external fitter (`fit1502.exe` …) and
//! offers to start ATMISP with the generated `.chn` project.

use std::path::{Path, PathBuf};

use digital_analysis::{
    ATFDevice, BoolTable, BuilderInterface, Expression, FITTER_SUCCESS_MARKER, FitterConfig,
    FitterResult, QuineMcCluskey, TruthTable, create_chn, is_sequential_var, jed_file_for,
    jk_results, optimize_jk_results, run_fitter,
};
use digital_ui::widgets::{self, ButtonSize, ButtonVariant, ControlState, space};
use digital_ui::{Language, Theme, t};
use gpui::{
    Context, Div, Entity, EventEmitter, Focusable, FontWeight, KeyDownEvent, ParentElement, Render,
    SharedString, Subscription, Window, div, prelude::*, px,
};

use crate::skin;
use crate::text_input::{TextInput, TextInputEvent};

/// Dialog width as a fraction of `layout.palette_width`.
const ATF_DIALOG_SCALE: f32 = 0.95;

/// Files produced by [`AtfExportState::generate`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AtfGenerated {
    pub cupl: PathBuf,
    pub chn: PathBuf,
    pub pl: PathBuf,
    pub tt2: PathBuf,
    pub jed: PathBuf,
}

/// Configuration of one ATF150x export run.
#[derive(Clone, Debug, PartialEq)]
pub struct AtfExportState {
    pub device: ATFDevice,
    pub output_dir: PathBuf,
    pub project_name: String,
    pub username: String,
    pub date: Option<String>,
    /// Directory containing the fitter executables (`fit1502.exe` …).
    pub fitter_dir: Option<PathBuf>,
    /// Explicit fitter executable (overrides `fitter_dir`).
    pub fitter_executable: Option<PathBuf>,
    /// Path to `atmisp.exe` (EXT-03).
    pub atmisp_path: String,
    /// Use JK flip-flops instead of D flip-flops for sequential outputs.
    pub use_jk: bool,
}

impl AtfExportState {
    pub fn new(output_dir: impl Into<PathBuf>, project_name: impl Into<String>) -> Self {
        Self {
            device: ATFDevice::ATF1502PLCC44,
            output_dir: output_dir.into(),
            project_name: project_name.into(),
            username: "user".to_string(),
            date: None,
            fitter_dir: None,
            fitter_executable: None,
            atmisp_path: String::new(),
            use_jk: false,
        }
    }

    /// Fitter configuration derived from this state.
    pub fn fitter_config(&self) -> FitterConfig {
        let mut cfg = FitterConfig::new();
        if let Some(exe) = &self.fitter_executable {
            cfg = cfg.with_executable(exe.clone());
        } else if let Some(dir) = &self.fitter_dir {
            cfg = cfg.with_fitter_dir(dir.clone());
        }
        cfg
    }

    /// Minimises every result of `table` into an expression.
    pub fn expressions(table: &TruthTable) -> Result<Vec<(String, Expression)>, String> {
        let vars = table.get_var_names();
        let mut out = Vec::new();
        for i in 0..table.result_count() {
            let name = table.get_result_name(i).to_string();
            let values: Vec<u8> = table
                .get_result(i)
                .to_byte_array()
                .into_iter()
                .map(|v| v & 1)
                .collect();
            let expr = if vars.is_empty() {
                Expression::constant(values.first().copied().unwrap_or(0) != 0)
            } else {
                let mut q = QuineMcCluskey::new(vars.clone());
                q.fill_table_with(&BoolTable::ByteArray(values))
                    .map_err(|e| e.to_string())?;
                q.simplify_default().get_expression()
            };
            out.push((name, expr));
        }
        Ok(out)
    }

    /// Generates the CUPL, CHN, PL and TT2 files in `output_dir`.
    pub fn generate(&self, table: &TruthTable) -> Result<AtfGenerated, String> {
        if self.project_name.trim().is_empty() {
            return Err("project name must not be empty".to_string());
        }
        std::fs::create_dir_all(&self.output_dir).map_err(|e| e.to_string())?;
        let mut expressions = Self::expressions(table)?;
        if self.use_jk {
            let mut jk = Vec::new();
            for (name, expr) in expressions {
                jk.extend(jk_results(&name, &expr).map_err(|e| e.to_string())?);
            }
            expressions = optimize_jk_results(jk).map_err(|e| e.to_string())?;
        }

        let mut cupl = self
            .device
            .cupl_exporter(&self.username, self.date.as_deref());
        cupl.set_project_name(self.project_name.trim());
        let mut tt2 = self.device.tt2_exporter(self.project_name.trim());
        let pl = digital_analysis::PL::new();
        for (name, expr) in &expressions {
            if let Some(state) = is_sequential_var(name) {
                cupl.builder()
                    .add_sequential(&state, expr.clone())
                    .map_err(|e| e.to_string())?;
                tt2.builder()
                    .add_sequential(&state, expr.clone())
                    .map_err(|e| e.to_string())?;
            } else {
                cupl.builder()
                    .add_combinatorial(name, expr.clone())
                    .map_err(|e| e.to_string())?;
                tt2.builder()
                    .add_combinatorial(name, expr.clone())
                    .map_err(|e| e.to_string())?;
            }
        }
        let cupl_text = cupl.write_to_string().map_err(|e| e.to_string())?;
        let tt2_text = tt2.write_to_string().map_err(|e| e.to_string())?;
        let pl_text = pl
            .pins()
            .iter()
            .map(|p| p.to_string())
            .collect::<Vec<_>>()
            .join(",");

        let base = self.project_name.trim();
        let cupl_path = self.output_dir.join(format!("{base}.PLD"));
        let tt2_path = self.output_dir.join(format!("{base}.tt2"));
        let pl_path = self.output_dir.join(format!("{base}.pl"));
        let chn_path = self.output_dir.join(format!("{base}.chn"));
        let jed_path = jed_file_for(&tt2_path);
        std::fs::write(&cupl_path, cupl_text).map_err(|e| e.to_string())?;
        std::fs::write(&tt2_path, tt2_text).map_err(|e| e.to_string())?;
        std::fs::write(&pl_path, pl_text).map_err(|e| e.to_string())?;
        let chn_text = create_chn(self.device.package_name(), &jed_path.to_string_lossy());
        std::fs::write(&chn_path, chn_text).map_err(|e| e.to_string())?;
        Ok(AtfGenerated {
            cupl: cupl_path,
            chn: chn_path,
            pl: pl_path,
            tt2: tt2_path,
            jed: jed_path,
        })
    }

    /// Runs the external fitter on the generated TT2 file.
    pub fn run_fitter(&self, generated: &AtfGenerated) -> Result<FitterResult, String> {
        let cfg = self.fitter_config();
        run_fitter(self.device, &generated.tt2, &cfg).map_err(|e| e.to_string())
    }

    /// Command line used to start ATMISP with the generated CHN project.
    pub fn atmisp_command(
        &self,
        generated: &AtfGenerated,
    ) -> Result<(PathBuf, Vec<String>, PathBuf), String> {
        let atmisp = self.atmisp_path.trim();
        if atmisp.is_empty() {
            return Err("ATMISP path is not configured".to_string());
        }
        let program = PathBuf::from(atmisp);
        let file_name = generated
            .chn
            .file_name()
            .and_then(|n| n.to_str())
            .ok_or_else(|| "CHN file has no name".to_string())?
            .to_string();
        let working_dir = generated
            .chn
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_else(|| PathBuf::from("."));
        Ok((program, vec![file_name], working_dir))
    }

    /// True when the fitter succeeded and ATMISP can be started.
    pub fn can_start_atmisp(&self, result: &FitterResult) -> bool {
        result.fits_successfully
            && result.output.contains(FITTER_SUCCESS_MARKER)
            && !self.atmisp_path.trim().is_empty()
    }
}

/// Events emitted by [`AtfDialog`].
#[derive(Clone, Debug, PartialEq)]
pub enum AtfDialogEvent {
    Close,
    StartAtmisp {
        program: PathBuf,
        args: Vec<String>,
        working_dir: PathBuf,
    },
}

/// Modal ATF150x export dialog.
pub struct AtfDialog {
    lang: Language,
    state: AtfExportState,
    table: TruthTable,
    generated: Option<AtfGenerated>,
    fitter_result: Option<Result<FitterResult, String>>,
    status: Option<String>,
    project_input: Entity<TextInput>,
    dir_input: Entity<TextInput>,
    atmisp_input: Entity<TextInput>,
    _subs: Vec<Subscription>,
}

impl EventEmitter<AtfDialogEvent> for AtfDialog {}

impl Focusable for AtfDialog {
    fn focus_handle(&self, cx: &gpui::App) -> gpui::FocusHandle {
        self.project_input.read(cx).focus_handle(cx)
    }
}

impl AtfDialog {
    pub fn new(
        lang: Language,
        table: TruthTable,
        state: AtfExportState,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut subs = Vec::new();
        let project_input = Self::text_field(
            cx,
            &mut subs,
            t(lang, "atf.project"),
            &state.project_name,
            |this, text| this.state.project_name = text.to_string(),
        );
        let dir_input = Self::text_field(
            cx,
            &mut subs,
            t(lang, "atf.output_dir"),
            &state.output_dir.to_string_lossy(),
            |this, text| this.state.output_dir = PathBuf::from(text),
        );
        let atmisp_input = Self::text_field(
            cx,
            &mut subs,
            t(lang, "atf.atmisp"),
            &state.atmisp_path,
            |this, text| this.state.atmisp_path = text.to_string(),
        );
        cx.notify();
        Self {
            lang,
            state,
            table,
            generated: None,
            fitter_result: None,
            status: None,
            project_input,
            dir_input,
            atmisp_input,
            _subs: subs,
        }
    }

    fn text_field(
        cx: &mut Context<Self>,
        subs: &mut Vec<Subscription>,
        placeholder: &str,
        initial: &str,
        set: fn(&mut Self, &str),
    ) -> Entity<TextInput> {
        let placeholder = placeholder.to_string();
        let initial = initial.to_string();
        let input = cx.new(|cx| {
            let mut input = TextInput::new(placeholder, cx);
            input.set_value(&initial, cx);
            input
        });
        let sub = cx.subscribe(
            &input,
            move |this: &mut Self, _input, event: &TextInputEvent, cx| {
                if let TextInputEvent::Changed(text) = event {
                    set(this, text);
                    cx.notify();
                }
            },
        );
        subs.push(sub);
        input
    }

    pub fn state(&self) -> &AtfExportState {
        &self.state
    }

    pub fn generated(&self) -> Option<&AtfGenerated> {
        self.generated.as_ref()
    }

    pub fn fitter_result(&self) -> Option<&Result<FitterResult, String>> {
        self.fitter_result.as_ref()
    }

    pub fn status(&self) -> Option<&str> {
        self.status.as_deref()
    }

    pub fn set_device(&mut self, device: ATFDevice, cx: &mut Context<Self>) {
        self.state.device = device;
        cx.notify();
    }

    pub fn set_language(&mut self, lang: Language, cx: &mut Context<Self>) {
        self.lang = lang;
        cx.notify();
    }

    /// Generates the CUPL/CHN/PL/TT2 files.
    pub fn generate(&mut self, cx: &mut Context<Self>) {
        match self.state.generate(&self.table) {
            Ok(generated) => {
                self.status = Some(t(self.lang, "atf.generated").to_string());
                self.generated = Some(generated);
                self.fitter_result = None;
            }
            Err(err) => {
                self.status = Some(err);
                self.generated = None;
                self.fitter_result = None;
            }
        }
        cx.notify();
    }

    /// Runs the external fitter on the generated files.
    pub fn run_fitter(&mut self, cx: &mut Context<Self>) {
        let Some(generated) = self.generated.clone() else {
            self.status = Some(t(self.lang, "atf.generate_first").to_string());
            cx.notify();
            return;
        };
        match self.state.run_fitter(&generated) {
            Ok(result) => {
                self.status = Some(if result.fits_successfully {
                    t(self.lang, "atf.fits").to_string()
                } else {
                    t(self.lang, "atf.does_not_fit").to_string()
                });
                self.fitter_result = Some(Ok(result));
            }
            Err(err) => {
                self.status = Some(err.clone());
                self.fitter_result = Some(Err(err));
            }
        }
        cx.notify();
    }

    /// Emits [`AtfDialogEvent::StartAtmisp`] when the fitter succeeded.
    pub fn start_atmisp(&mut self, cx: &mut Context<Self>) {
        let Some(generated) = self.generated.clone() else {
            return;
        };
        let Some(Ok(result)) = self.fitter_result.as_ref() else {
            return;
        };
        if !self.state.can_start_atmisp(result) {
            self.status = Some(t(self.lang, "atf.atmisp_not_ready").to_string());
            cx.notify();
            return;
        }
        match self.state.atmisp_command(&generated) {
            Ok((program, args, working_dir)) => {
                cx.emit(AtfDialogEvent::StartAtmisp {
                    program,
                    args,
                    working_dir,
                });
            }
            Err(err) => self.status = Some(err),
        }
        cx.notify();
    }

    fn on_key_down(&mut self, event: &KeyDownEvent, _window: &mut Window, cx: &mut Context<Self>) {
        if event.keystroke.key.as_str() == "escape" {
            cx.stop_propagation();
            cx.emit(AtfDialogEvent::Close);
        }
    }

    fn render_device_row(&self, theme: &Theme, cx: &mut Context<Self>) -> Div {
        let tokens = &theme.tokens;
        let mut row = div().flex().flex_row().flex_wrap().gap(px(space::S1));
        for device in ATFDevice::all() {
            let selected = self.state.device == *device;
            let button = widgets::button(
                theme,
                SharedString::from(format!("atf-device-{}", device.device_number())),
                device.menu_name(),
                ButtonVariant::Pill,
                ButtonSize::Sm,
                ControlState {
                    disabled: false,
                    selected,
                },
                None,
            )
            .on_click(cx.listener(move |this, _, _window, cx| {
                this.set_device(*device, cx);
            }));
            row = row.child(button);
        }
        div()
            .flex()
            .flex_col()
            .gap(px(space::S1))
            .child(
                div()
                    .text_size(px(theme.sizes.xs))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(tokens.ink3)
                    .child(t(self.lang, "atf.device")),
            )
            .child(row)
    }

    fn render_field(&self, theme: &Theme, label: &str, input: Entity<TextInput>) -> Div {
        let tokens = &theme.tokens;
        div()
            .flex()
            .flex_col()
            .gap(px(space::S1))
            .child(
                div()
                    .text_size(px(theme.sizes.xs))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(tokens.ink3)
                    .child(label.to_string()),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .h(px(theme.layout.control))
                    .px(px(space::S2))
                    .rounded(px(theme.radii.sm))
                    .border_1()
                    .border_color(tokens.line_control)
                    .bg(tokens.surface)
                    .child(input),
            )
    }
}

impl Render for AtfDialog {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = Theme::of(cx).clone();
        let tokens = &theme.tokens;

        let close = widgets::button(
            &theme,
            "atf-close",
            t(self.lang, "dialog.close"),
            ButtonVariant::Ghost,
            ButtonSize::Sm,
            ControlState::new(),
            None,
        )
        .on_click(cx.listener(|_, _, _window, cx| {
            cx.emit(AtfDialogEvent::Close);
        }));

        let generate = widgets::button(
            &theme,
            "atf-generate",
            t(self.lang, "atf.generate"),
            ButtonVariant::Secondary,
            ButtonSize::Sm,
            ControlState::new(),
            None,
        )
        .on_click(cx.listener(|this, _, _window, cx| this.generate(cx)));

        let can_fit = self.generated.is_some();
        let fit = widgets::button(
            &theme,
            "atf-fit",
            t(self.lang, "atf.run_fitter"),
            ButtonVariant::Secondary,
            ButtonSize::Sm,
            ControlState {
                disabled: !can_fit,
                selected: false,
            },
            None,
        )
        .on_click(cx.listener(|this, _, _window, cx| this.run_fitter(cx)));

        let can_atmisp = matches!(
            (&self.generated, &self.fitter_result),
            (Some(_), Some(Ok(result))) if self.state.can_start_atmisp(result)
        );
        let atmisp = widgets::button(
            &theme,
            "atf-atmisp",
            t(self.lang, "atf.start_atmisp"),
            ButtonVariant::Primary,
            ButtonSize::Sm,
            ControlState {
                disabled: !can_atmisp,
                selected: false,
            },
            None,
        )
        .on_click(cx.listener(|this, _, _window, cx| this.start_atmisp(cx)));

        let mut body = div()
            .flex()
            .flex_col()
            .gap(px(theme.radii.md))
            .child(self.render_device_row(&theme, cx))
            .child(self.render_field(
                &theme,
                t(self.lang, "atf.project"),
                self.project_input.clone(),
            ))
            .child(self.render_field(
                &theme,
                t(self.lang, "atf.output_dir"),
                self.dir_input.clone(),
            ))
            .child(self.render_field(
                &theme,
                t(self.lang, "atf.atmisp"),
                self.atmisp_input.clone(),
            ));
        if let Some(status) = &self.status {
            body = body.child(
                div()
                    .text_size(px(theme.sizes.xs))
                    .text_color(tokens.ink2)
                    .child(status.clone()),
            );
        }
        if let Some(Ok(result)) = &self.fitter_result {
            body = body.child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(space::S1))
                    .p(px(space::S2))
                    .rounded(px(theme.radii.sm))
                    .bg(tokens.surface)
                    .text_size(px(theme.sizes.xs))
                    .font_family(theme.fonts.mono.clone())
                    .text_color(tokens.ink2)
                    .child(result.output.clone()),
            );
        }

        skin::glass_overlay(&theme)
            .flex()
            .flex_col()
            .w(px(theme.layout.palette_width * ATF_DIALOG_SCALE))
            .overflow_hidden()
            .on_key_down(cx.listener(Self::on_key_down))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(theme.radii.md))
                    .p(px(theme.sizes.lg))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(px(theme.radii.sm))
                            .child(
                                div()
                                    .text_size(px(theme.sizes.md))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(tokens.ink)
                                    .child(t(self.lang, "atf.title")),
                            )
                            .child(close),
                    )
                    .child(body)
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_end()
                            .gap(px(theme.radii.sm))
                            .child(generate)
                            .child(fit)
                            .child(atmisp),
                    ),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn table() -> TruthTable {
        let mut tt = TruthTable::new_combinatorial(2);
        tt.get_result_mut(0).set(0, 0);
        tt.get_result_mut(0).set(1, 0);
        tt.get_result_mut(0).set(2, 0);
        tt.get_result_mut(0).set(3, 1);
        tt
    }

    fn temp_dir(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("digital-rs-atf-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn expressions_minimise_each_result() {
        let tt = table();
        let exprs = AtfExportState::expressions(&tt).unwrap();
        assert_eq!(exprs.len(), 1);
        assert_eq!(exprs[0].0, "Y");
        let text =
            digital_analysis::expression::format::FormatToExpression::Java.format(&exprs[0].1);
        assert!(
            text.contains('&') || text.contains(' '),
            "unexpected expression {text}"
        );
    }

    #[test]
    fn generate_writes_cupl_chn_pl_and_tt2() {
        let dir = temp_dir("generate");
        let mut state = AtfExportState::new(&dir, "demo");
        state.device = ATFDevice::ATF1502PLCC44;
        let generated = state.generate(&table()).unwrap();
        assert!(generated.cupl.exists());
        assert!(generated.chn.exists());
        assert!(generated.pl.exists());
        assert!(generated.tt2.exists());
        assert_eq!(generated.jed, dir.join("demo.jed"));
        let cupl = std::fs::read_to_string(&generated.cupl).unwrap();
        assert!(cupl.contains("Name     demo"));
        let chn = std::fs::read_to_string(&generated.chn).unwrap();
        assert!(chn.contains("demo.jed"));
        let tt2 = std::fs::read_to_string(&generated.tt2).unwrap();
        assert!(tt2.contains("f1502ispplcc44"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn generate_rejects_empty_project_name() {
        let dir = temp_dir("empty-name");
        let state = AtfExportState::new(&dir, "   ");
        assert!(state.generate(&table()).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn atmisp_command_requires_path_and_uses_chn_file_name() {
        let dir = temp_dir("atmisp");
        let mut state = AtfExportState::new(&dir, "demo");
        let generated = state.generate(&table()).unwrap();
        assert!(state.atmisp_command(&generated).is_err());
        state.atmisp_path = "C:/ATMISP/atmisp.exe".to_string();
        let (program, args, working_dir) = state.atmisp_command(&generated).unwrap();
        assert_eq!(program, PathBuf::from("C:/ATMISP/atmisp.exe"));
        assert_eq!(args, vec!["demo.chn".to_string()]);
        assert_eq!(working_dir, dir);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn can_start_atmisp_requires_successful_fit_and_path() {
        let dir = temp_dir("can-start");
        let mut state = AtfExportState::new(&dir, "demo");
        let generated = state.generate(&table()).unwrap();
        let ok = FitterResult {
            output: format!("{FITTER_SUCCESS_MARKER}\n"),
            exit_code: Some(0),
            jed_file: generated.jed.clone(),
            fits_successfully: true,
        };
        assert!(!state.can_start_atmisp(&ok));
        state.atmisp_path = "C:/ATMISP/atmisp.exe".to_string();
        assert!(state.can_start_atmisp(&ok));
        let failed = FitterResult {
            output: "does not fit".to_string(),
            exit_code: Some(1),
            jed_file: generated.jed.clone(),
            fits_successfully: false,
        };
        assert!(!state.can_start_atmisp(&failed));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn fitter_config_prefers_explicit_executable() {
        let mut state = AtfExportState::new("out", "demo");
        state.fitter_dir = Some(PathBuf::from("C:/fit"));
        let cfg = state.fitter_config();
        assert_eq!(cfg.fitter_dir, Some(PathBuf::from("C:/fit")));
        assert_eq!(cfg.executable, None);
        state.fitter_executable = Some(PathBuf::from("C:/fit/fit1502.exe"));
        let cfg = state.fitter_config();
        assert_eq!(cfg.executable, Some(PathBuf::from("C:/fit/fit1502.exe")));
    }
}
